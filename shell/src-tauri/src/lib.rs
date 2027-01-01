//! 原生外壳的宿主命令：资料读取、资料包导入、存档持久化、冒烟测试。
//! 业务层（crates/ekd5*、web/ 游戏代码）不依赖 Tauri；只有 web/host.js 调用这里。

use serde::Serialize;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_fs::{FilePath as PickedFilePath, FsExt, OpenOptions as FsOpenOptions};
use zip::result::ZipError;
use zip::ZipArchive;

const REQUIRED_FILES: &[&str] = &["DATA.E5", "FONT.E5", "FACE.E5", "IMSG.E5"];
const MAX_FILE_BYTES: u64 = 300 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 900 * 1024 * 1024;
/// 素材包（data/hd）限制：单个图片/清单、解压后总大小、压缩包条目数。
const MAX_MATERIAL_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_MATERIAL_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
const MAX_MATERIAL_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
/// 加密资料包未指定密码时默认先尝试的密码。
const DEFAULT_ZIP_PASSWORD: &str = "neo-ai";

/// 已选中、等待输入密码的加密资料包路径；输错密码重试时不必重新选文件。
static PENDING_ZIP: Mutex<Option<PathBuf>> = Mutex::new(None);

fn set_pending_zip(path: Option<PathBuf>) {
    if let Ok(mut g) = PENDING_ZIP.lock() {
        *g = path;
    }
}

fn pending_zip() -> Option<PathBuf> {
    PENDING_ZIP.lock().ok().and_then(|g| g.clone())
}

/// 清掉等待输入密码的资料包记录；如果是安卓选择器复制到私有目录的临时副本，一并删除。
fn clear_pending_zip(app: &AppHandle) {
    if let Some(p) = pending_zip() {
        if let Ok(root) = data_root(app) {
            let dir = root.join(".picked");
            if p.starts_with(&dir) {
                let _ = fs::remove_dir_all(&dir);
            }
        }
    }
    set_pending_zip(None);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HostInit {
    data_ready: bool,
    saves: String,
    platform: String,
    can_pick_folder: bool,
    smoke: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    smoke_save: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportResult {
    ok: bool,
    cancelled: bool,
    count: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    need_password: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

impl ImportResult {
    fn imported(count: usize) -> Self {
        ImportResult { ok: true, cancelled: false, count, need_password: false, message: None }
    }
    fn cancelled() -> Self {
        ImportResult { ok: false, cancelled: true, count: 0, need_password: false, message: None }
    }
    fn need_password(message: &str) -> Self {
        ImportResult { ok: false, cancelled: false, count: 0, need_password: true, message: Some(message.into()) }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MaterialStatus {
    loaded: bool,
    files: usize,
    faces: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MaterialResult {
    ok: bool,
    cancelled: bool,
    count: usize,
    bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

#[derive(Debug)]
struct MaterialManifest {
    face_count: usize,
    required: Vec<String>,
    all_refs: Vec<String>,
}

/// 导入进度事件名：前端 host.js 监听并刷新导入遮罩上的进度与阶段提示。
const IMPORT_PROGRESS_EVENT: &str = "ekd5-import-progress";
/// 素材设置进度事件名：前端设置面板实时显示加载/卸载进度。
const MATERIAL_PROGRESS_EVENT: &str = "ekd5-material-progress";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportProgress {
    /// 阶段：copying（安卓 SAF 复制/桌面文件夹复制）、extracting、validating、installing、done
    stage: &'static str,
    done: u64,
    total: u64,
    count: usize,
}

impl ImportProgress {
    fn stage(stage: &'static str) -> Self {
        ImportProgress { stage, done: 0, total: 0, count: 0 }
    }
}

type ImportProgressSink = Arc<dyn Fn(ImportProgress) + Send + Sync>;

fn report_progress(progress: Option<&ImportProgressSink>, p: ImportProgress) {
    if let Some(f) = progress {
        f(p);
    }
}

/// 生成带节流的进度上报闭包：阶段变化或距上次上报超过 100ms 才发送事件，避免刷屏。
fn make_progress(app: &AppHandle) -> ImportProgressSink {
    make_event_progress(app, IMPORT_PROGRESS_EVENT)
}

fn make_event_progress(app: &AppHandle, event: &'static str) -> ImportProgressSink {
    let app = app.clone();
    let last = Mutex::new((Instant::now() - Duration::from_secs(1), String::new()));
    Arc::new(move |p: ImportProgress| {
        let fire = match last.lock() {
            Ok(mut g) => {
                let fire = g.1 != p.stage || g.0.elapsed() >= Duration::from_millis(100);
                if fire {
                    *g = (Instant::now(), p.stage.to_string());
                }
                fire
            }
            Err(_) => true,
        };
        if fire {
            let _ = app.emit(event, p);
        }
    })
}

/// 解压/导入失败分类：加密包需要密码、密码错误、其他明确错误。
#[derive(Debug)]
enum ZipImportError {
    NeedPassword,
    WrongPassword,
    Message(String),
}

fn data_root(app: &AppHandle) -> Result<PathBuf, String> {
    // 测试/冒烟可用环境变量隔离数据目录，避免污染真实存档
    let dir = match std::env::var_os("EKD5_APP_DATA_DIR") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => app.path().app_data_dir().map_err(|e| format!("无法定位应用数据目录：{e}"))?,
    };
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建应用数据目录：{e}"))?;
    Ok(dir)
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(data_root(app)?.join("data"))
}

fn saves_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(data_root(app)?.join("saves.json"))
}

fn platform_name() -> String {
    if cfg!(target_os = "android") { "android".into() }
    else if cfg!(target_os = "ios") { "ios".into() }
    else if cfg!(target_os = "macos") { "macos".into() }
    else if cfg!(target_os = "windows") { "windows".into() }
    else { "linux".into() }
}

fn is_desktop() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows", target_os = "linux"))
}

fn is_smoke() -> bool {
    std::env::var("EKD5_SMOKE").ok().as_deref() == Some("1")
        || std::env::args().any(|a| a == "--smoke-test")
        || option_env!("EKD5_SMOKE_BUILD").is_some()
}

fn json_error<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// 原版资料使用扁平文件名，头像包只允许清单及指定目录中的图片。
fn portrait_asset(name: &str) -> bool {
    if name == "hd/manifest.json" {
        return true;
    }
    let Some(file) = name.strip_prefix("hd/ai/face/").or_else(|| name.strip_prefix("hd/face/")) else {
        return false;
    };
    let Some((id, extension)) = file.split_once('.') else { return false };
    id.len() <= 3 && id.bytes().all(|b| b.is_ascii_digit())
        && id.parse::<u16>().is_ok_and(|n| n < 228)
        && matches!(extension.to_ascii_lowercase().as_str(), "webp" | "png" | "jpeg" | "jpg")
}

fn safe_asset_name(name: &str) -> Result<String, String> {
    if name.is_empty() || name.len() > 128 {
        return Err("非法文件名".into());
    }
    if portrait_asset(name) {
        return Ok(name.to_string());
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") || name.starts_with('.') {
        return Err("非法文件名".into());
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) {
        return Err("非法文件名".into());
    }
    Ok(name.to_string())
}

fn count_files(dir: &Path) -> usize {
    fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).filter(|e| e.path().is_file()).count())
        .unwrap_or(0)
}

fn data_ready(dir: &Path) -> bool {
    REQUIRED_FILES.iter().all(|f| dir.join(f).is_file())
}

fn validate_data_dir(dir: &Path) -> Result<usize, String> {
    let missing: Vec<&str> = REQUIRED_FILES.iter().copied().filter(|f| !dir.join(f).is_file()).collect();
    if !missing.is_empty() {
        return Err(format!("资料包不完整：缺少必需文件 {}", missing.join("、")));
    }
    let count = count_files(dir);
    if count < 20 {
        return Err(format!("资料文件过少（{count} 个），可能不是完整的资料包"));
    }
    Ok(count)
}

fn find_data_source(raw: &Path) -> Result<PathBuf, String> {
    // 兼容：平铺的 data、任意层嵌套目录、整个游戏目录一起打包、混入 __MACOSX/隐藏文件。
    // 优先选择必需文件齐全且直接文件最多的目录；都不齐全时选匹配必需文件最多的目录用于报缺。
    let mut best_complete: Option<(usize, usize, PathBuf)> = None;
    let mut best_partial: Option<(usize, usize, PathBuf)> = None;
    let mut stack = vec![(raw.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if !dir.is_dir() {
            continue;
        }
        let missing: Vec<&str> = REQUIRED_FILES.iter().copied().filter(|f| !dir.join(f).is_file()).collect();
        let matched = REQUIRED_FILES.len() - missing.len();
        if missing.is_empty() {
            let count = count_files(&dir);
            let better = match &best_complete {
                None => true,
                Some((bc, bd, bp)) => count > *bc || (count == *bc && depth < *bd) || (count == *bc && depth == *bd && dir < *bp),
            };
            if better {
                best_complete = Some((count, depth, dir.clone()));
            }
        } else if matched > 0 {
            let better = match &best_partial {
                None => true,
                Some((bm, bd, bp)) => matched > *bm || (matched == *bm && depth < *bd) || (matched == *bm && depth == *bd && dir < *bp),
            };
            if better {
                best_partial = Some((matched, depth, dir.clone()));
            }
        }
        if depth >= 64 {
            continue;
        }
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.filter_map(|e| e.ok()) {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') || name.eq_ignore_ascii_case("__MACOSX") {
                    continue;
                }
                if p.is_dir() {
                    stack.push((p, depth + 1));
                }
            }
        }
    }
    if let Some((_, _, dir)) = best_complete {
        return Ok(dir);
    }
    let rel_display = |p: &Path| {
        p.strip_prefix(raw).ok().map(|x| {
            if x.as_os_str().is_empty() { "压缩包根目录".to_string() } else { x.display().to_string() }
        }).unwrap_or_else(|| p.display().to_string())
    };
    if let Some((_, _, dir)) = best_partial {
        let missing: Vec<&str> = REQUIRED_FILES.iter().copied().filter(|f| !dir.join(f).is_file()).collect();
        return Err(format!("资料包不完整：缺少必需文件 {}（在 {} 中找到部分资料）", missing.join("、"), rel_display(&dir)));
    }
    Err(format!("资料包里没有找到游戏资料：缺少必需文件 {}（压缩包内可以平铺，也可以套一层或多层目录）", REQUIRED_FILES.join("、")))
}

/// 原子切换资料目录：旧目录先挪开，新目录 rename 到位，失败则恢复旧目录。
fn install_data_dir(data_dir: &Path, src: &Path) -> Result<(), String> {
    let parent = data_dir.parent().ok_or("资料目录无父目录")?;
    let old = parent.join(".data-old");
    let _ = fs::remove_dir_all(&old);
    let had_old = data_dir.exists();
    if had_old {
        fs::rename(data_dir, &old).map_err(|e| format!("暂存旧资料失败：{e}"))?;
    }
    match fs::rename(src, data_dir) {
        Ok(_) => {
            let _ = fs::remove_dir_all(&old);
            Ok(())
        }
        Err(e) => {
            if had_old {
                let _ = fs::rename(&old, data_dir);
            }
            Err(format!("替换资料目录失败：{e}"))
        }
    }
}

fn extract_zip_into(
    zip_path: &Path,
    raw: &Path,
    password: Option<&str>,
    progress: Option<&ImportProgressSink>,
) -> Result<usize, ZipImportError> {
    let file = File::open(zip_path).map_err(|e| ZipImportError::Message(format!("无法打开压缩包：{e}")))?;
    let mut archive = ZipArchive::new(file).map_err(|e| ZipImportError::Message(format!("不是有效的 zip 文件：{e}")))?;
    if archive.len() > 4000 {
        return Err(ZipImportError::Message("压缩包条目过多".into()));
    }
    // 先从中央目录判断有没有加密条目：未给密码时 zip 库不会拦截 ZipCrypto 条目，
    // 而是按明文读出乱码，必须提前识别才能走“默认密码 / 提示输入密码”的流程。
    let mut encrypted = false;
    let mut total_size: u64 = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i).map_err(|e| ZipImportError::Message(format!("读取压缩包失败：{e}")))?;
        if entry.encrypted() {
            encrypted = true;
        }
        if !entry.is_dir() {
            total_size = total_size.saturating_add(entry.size());
        }
    }
    if encrypted && password.is_none() {
        return Err(ZipImportError::NeedPassword);
    }
    fs::create_dir_all(raw).map_err(|e| ZipImportError::Message(e.to_string()))?;
    let mut total: u64 = 0;
    let mut reported: u64 = 0;
    let mut count = 0usize;
    let mut seen: HashSet<String> = HashSet::new();
    report_progress(progress, ImportProgress { stage: "extracting", done: 0, total: total_size, count: 0 });
    for i in 0..archive.len() {
        let mut entry = match password {
            Some(pw) => match archive.by_index_decrypt(i, pw.as_bytes()) {
                Ok(entry) => entry,
                Err(ZipError::InvalidPassword) => return Err(ZipImportError::WrongPassword),
                Err(e) => return Err(ZipImportError::Message(format!("读取压缩包失败：{e}"))),
            },
            None => archive.by_index(i).map_err(|e| ZipImportError::Message(format!("读取压缩包失败：{e}")))?,
        };
        let entry_encrypted = entry.encrypted();
        let raw_name = entry.name().replace('\\', "/");
        if raw_name.ends_with('/') {
            continue;
        }
        let Some(rel) = archive_entry_rel(&raw_name)? else {
            continue;
        };
        if let Some(mode) = entry.unix_mode() {
            if mode & 0o170000 == 0o120000 {
                return Err(ZipImportError::Message("压缩包内不允许符号链接".into()));
            }
        }
        let key = rel.to_string_lossy().to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(ZipImportError::Message(format!("压缩包内存在重名文件（忽略大小写）：{}", rel.display())));
        }
        let size = entry.size();
        if size > MAX_FILE_BYTES {
            return Err(ZipImportError::Message(format!("文件过大：{}", rel.display())));
        }
        let out_path = raw.join(&rel);
        if let Some(p) = out_path.parent() {
            fs::create_dir_all(p).map_err(|e| ZipImportError::Message(e.to_string()))?;
        }
        let mut out = File::create(&out_path).map_err(|e| ZipImportError::Message(format!("写入失败：{e}")))?;
        let mut written: u64 = 0;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = match entry.read(&mut buf) {
                Ok(n) => n,
                // 加密条目读出来的数据校验失败，说明密码不对（ZipCrypto 有 1/256 概率晚到校验才暴露）
                Err(_) if entry_encrypted && password.is_some() => return Err(ZipImportError::WrongPassword),
                Err(e) => return Err(ZipImportError::Message(format!("解压失败：{e}"))),
            };
            if n == 0 {
                break;
            }
            written += n as u64;
            total += n as u64;
            if written > MAX_FILE_BYTES || total > MAX_TOTAL_BYTES {
                return Err(ZipImportError::Message("压缩包解压后大小超出限制".into()));
            }
            if total - reported >= 4 * 1024 * 1024 {
                reported = total;
                report_progress(progress, ImportProgress { stage: "extracting", done: total, total: total_size, count });
            }
            out.write_all(&buf[..n]).map_err(|e| ZipImportError::Message(format!("写入失败：{e}")))?;
        }
        count += 1;
    }
    report_progress(progress, ImportProgress { stage: "extracting", done: total, total: total_size, count });
    Ok(count)
}

/// 校验压缩包条目路径：隐藏文件 / __MACOSX 静默跳过（Ok(None)）；绝对路径、上跳等返回错误。
fn archive_entry_rel(raw_name: &str) -> Result<Option<PathBuf>, ZipImportError> {
    let mut rel = PathBuf::new();
    for comp in Path::new(raw_name).components() {
        match comp {
            Component::Normal(s) => {
                let s = s.to_string_lossy().to_string();
                if s.starts_with('.') || s.eq_ignore_ascii_case("__MACOSX") {
                    return Ok(None);
                }
                rel.push(s);
            }
            Component::CurDir => {}
            _ => return Err(ZipImportError::Message(format!("压缩包包含非法路径：{raw_name}"))),
        }
    }
    if rel.as_os_str().is_empty() {
        return Err(ZipImportError::Message(format!("压缩包包含非法路径：{raw_name}")));
    }
    Ok(Some(rel))
}

const SEVENZ_MAGIC: [u8; 6] = [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C];

fn is_7z_archive(path: &Path) -> Result<bool, ZipImportError> {
    let mut f = File::open(path).map_err(|e| ZipImportError::Message(format!("无法打开压缩包：{e}")))?;
    let mut magic = [0u8; 6];
    let n = f.read(&mut magic).map_err(|e| ZipImportError::Message(format!("读取压缩包失败：{e}")))?;
    if n == 6 && magic == SEVENZ_MAGIC {
        return Ok(true);
    }
    if n >= 2 && magic[0] == b'P' && magic[1] == b'K' {
        return Ok(false);
    }
    Err(ZipImportError::Message("不是有效的资料压缩包（支持 .zip / .7z）".into()))
}

fn sz_error(msg: impl Into<std::borrow::Cow<'static, str>>) -> sevenz_rust2::Error {
    sevenz_rust2::Error::Other(msg.into())
}

fn map_sevenz_error(e: sevenz_rust2::Error, had_password: bool) -> ZipImportError {
    use sevenz_rust2::Error as E;
    match e {
        E::PasswordRequired | E::MaybeBadPassword(_) => {
            if had_password { ZipImportError::WrongPassword } else { ZipImportError::NeedPassword }
        }
        E::ChecksumVerificationFailed | E::NextHeaderCrcMismatch if had_password => ZipImportError::WrongPassword,
        E::Other(m) => ZipImportError::Message(m.into_owned()),
        E::Io(err, ctx) => ZipImportError::Message(if ctx.is_empty() { format!("解压失败：{err}") } else { format!("{ctx}：{err}") }),
        E::FileOpen(err, name) => ZipImportError::Message(format!("无法打开 {name}：{err}")),
        E::UnsupportedCompressionMethod(m) => ZipImportError::Message(format!("不支持的 7z 压缩方式：{m}")),
        E::Unsupported(m) => ZipImportError::Message(format!("不支持的 7z 特性：{m}")),
        E::EntryLimitExceeded { .. } => ZipImportError::Message("压缩包条目过多".into()),
        E::TotalSizeLimitExceeded { .. } => ZipImportError::Message("压缩包解压后大小超出限制".into()),
        E::MaxMemLimited { .. } => ZipImportError::Message("压缩包解压所需内存超出限制".into()),
        E::BadSignature(_) => ZipImportError::Message("不是有效的 7z 文件".into()),
        other => ZipImportError::Message(format!("解压失败：{other}")),
    }
}

/// 7z 解压：支持 AES-256 加密内容和加密的文件头（文件名、大小等信息都不可见）。
fn extract_7z_into(
    archive_path: &Path,
    raw: &Path,
    password: Option<&str>,
    progress: Option<&ImportProgressSink>,
) -> Result<usize, ZipImportError> {
    let had_password = password.is_some();
    let file = File::open(archive_path).map_err(|e| ZipImportError::Message(format!("无法打开压缩包：{e}")))?;
    let pw = match password {
        Some(p) => sevenz_rust2::Password::from(p),
        None => sevenz_rust2::Password::empty(),
    };
    fs::create_dir_all(raw).map_err(|e| ZipImportError::Message(e.to_string()))?;
    let limits = sevenz_rust2::ExtractLimits::new()
        .max_entries(4000)
        .max_total_size(MAX_TOTAL_BYTES);
    let mut seen: HashSet<String> = HashSet::new();
    let mut total: u64 = 0;
    let mut reported: u64 = 0;
    let mut count = 0usize;
    report_progress(progress, ImportProgress::stage("extracting"));
    let result = sevenz_rust2::decompress_with_extract_fn_password_and_limits(
        file,
        raw,
        pw,
        limits,
        |entry, reader, _dest_path| {
            if !entry.has_stream || entry.is_directory() || entry.is_anti_item() {
                return Ok(true);
            }
            let raw_name = entry.name.replace('\\', "/");
            let rel = match archive_entry_rel(&raw_name) {
                Ok(Some(rel)) => rel,
                Ok(None) => return Ok(true),
                Err(ZipImportError::Message(m)) => return Err(sz_error(m)),
                Err(_) => return Err(sz_error("压缩包包含非法路径")),
            };
            let key = rel.to_string_lossy().to_ascii_lowercase();
            if !seen.insert(key) {
                return Err(sz_error(format!("压缩包内存在重名文件（忽略大小写）：{}", rel.display())));
            }
            if entry.size > MAX_FILE_BYTES {
                return Err(sz_error(format!("文件过大：{}", rel.display())));
            }
            let out_path = raw.join(&rel);
            if let Some(p) = out_path.parent() {
                fs::create_dir_all(p).map_err(|e| sz_error(format!("创建目录失败：{e}")))?;
            }
            let mut out = File::create(&out_path).map_err(|e| sz_error(format!("写入失败：{e}")))?;
            let mut written: u64 = 0;
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = match reader.read(&mut buf) {
                    Ok(n) => n,
                    Err(e) => return Err(sevenz_rust2::Error::MaybeBadPassword(e)),
                };
                if n == 0 {
                    break;
                }
                written += n as u64;
                total += n as u64;
                if written > MAX_FILE_BYTES || total > MAX_TOTAL_BYTES {
                    return Err(sz_error("压缩包解压后大小超出限制"));
                }
                if total - reported >= 4 * 1024 * 1024 {
                    reported = total;
                    report_progress(progress, ImportProgress { stage: "extracting", done: total, total: 0, count });
                }
                out.write_all(&buf[..n]).map_err(|e| sz_error(format!("写入失败：{e}")))?;
            }
            count += 1;
            Ok(true)
        },
    );
    match result {
        Ok(()) => {
            report_progress(progress, ImportProgress { stage: "extracting", done: total, total: 0, count });
            Ok(count)
        }
        Err(e) => Err(map_sevenz_error(e, had_password)),
    }
}

fn extract_archive_into(
    path: &Path,
    raw: &Path,
    password: Option<&str>,
    progress: Option<&ImportProgressSink>,
) -> Result<usize, ZipImportError> {
    if is_7z_archive(path)? {
        extract_7z_into(path, raw, password, progress)
    } else {
        extract_zip_into(path, raw, password, progress)
    }
}

fn copy_tree_into(src: &Path, dst: &Path, progress: Option<&ImportProgressSink>) -> Result<usize, String> {
    fs::create_dir_all(dst).map_err(json_error)?;
    let mut total: u64 = 0;
    let mut reported: u64 = 0;
    let mut count = 0usize;
    report_progress(progress, ImportProgress::stage("copying"));
    let mut stack = vec![(src.to_path_buf(), dst.to_path_buf())];
    while let Some((s, d)) = stack.pop() {
        for e in fs::read_dir(&s).map_err(|e| format!("读取目录失败：{e}"))?.filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let sp = e.path();
            let dp = d.join(&name);
            let ft = e.file_type().map_err(json_error)?;
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                fs::create_dir_all(&dp).map_err(json_error)?;
                stack.push((sp, dp));
            } else if ft.is_file() {
                let size = fs::metadata(&sp).map(|m| m.len()).unwrap_or(0);
                if size > MAX_FILE_BYTES {
                    return Err(format!("文件过大：{name}"));
                }
                total += size;
                if total > MAX_TOTAL_BYTES {
                    return Err("资料总大小超出限制".into());
                }
                fs::copy(&sp, &dp).map_err(|e| format!("复制失败 {name}：{e}"))?;
                count += 1;
                if total - reported >= 4 * 1024 * 1024 {
                    reported = total;
                    report_progress(progress, ImportProgress { stage: "copying", done: total, total: 0, count });
                }
            }
        }
    }
    report_progress(progress, ImportProgress { stage: "copying", done: total, total: 0, count });
    Ok(count)
}

/// 把系统选择器返回的 content://（安卓 SAF）等 URI 复制到应用私有目录，
/// 返回后续解压可直接使用的本地文件路径。
fn copy_picked_uri(app: &AppHandle, uri: &str, progress: Option<&ImportProgressSink>) -> Result<PathBuf, String> {
    use std::str::FromStr;
    let root = data_root(app)?;
    let dir = root.join(".picked");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建临时目录：{e}"))?;
    let dest = dir.join("picked");
    let parsed = PickedFilePath::from_str(uri).map_err(|e| format!("无法解析所选文件地址：{e}"))?;
    let mut open_opts = FsOpenOptions::new();
    open_opts.read(true);
    let mut src = app
        .fs()
        .open(parsed, open_opts)
        .map_err(|e| format!("无法读取所选文件：{e}"))?;
    let mut out = File::create(&dest).map_err(|e| format!("无法写入临时文件：{e}"))?;
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    let mut reported: u64 = 0;
    report_progress(progress, ImportProgress::stage("copying"));
    loop {
        let n = src.read(&mut buf).map_err(|e| format!("读取所选文件失败：{e}"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_TOTAL_BYTES {
            let _ = fs::remove_dir_all(&dir);
            return Err("资料压缩包过大".into());
        }
        if total - reported >= 4 * 1024 * 1024 {
            reported = total;
            report_progress(progress, ImportProgress { stage: "copying", done: total, total: 0, count: 0 });
        }
        out.write_all(&buf[..n]).map_err(|e| format!("写入临时文件失败：{e}"))?;
    }
    report_progress(progress, ImportProgress { stage: "copying", done: total, total: 0, count: 0 });
    Ok(dest)
}

async fn pick_file(
    app: &AppHandle,
    exts: &[&str],
    progress: Option<&ImportProgressSink>,
    label: &str,
) -> Result<Option<PathBuf>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let dialog = app.dialog().file();
    // 安卓 SAF 的文件类型过滤依赖系统 MimeTypeMap：.7z 在某些机型没有对应 MIME，
    // 会被置灰无法选中。移动端不限制后缀，选完后再按文件内容（魔数）校验。
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let dialog = {
        let _ = exts;
        dialog
    };
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let dialog = dialog.add_filter(label, exts);
    dialog.pick_file(move |p| {
        let _ = tx.send(p);
    });
    let Some(picked) = (match rx.await {
        Ok(Some(p)) => Some(p),
        _ => None,
    }) else {
        return Ok(None);
    };
    match picked {
        PickedFilePath::Path(p) => Ok(Some(p)),
        PickedFilePath::Url(url) => {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            if let Ok(p) = url.to_file_path() {
                return Ok(Some(p));
            }
            // 安卓 SAF 返回 content:// URI，不能当作文件路径打开；移动端统一经 fs 插件复制到私有目录。
            let app2 = app.clone();
            let uri = url.as_str().to_string();
            let prog = progress.cloned();
            let dest = tauri::async_runtime::spawn_blocking(move || copy_picked_uri(&app2, &uri, prog.as_ref()))
                .await
                .map_err(|e| format!("读取所选文件失败：{e}"))??;
            Ok(Some(dest))
        }
    }
}

async fn pick_folder(app: &AppHandle) -> Option<PathBuf> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        None
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        app.dialog().file().pick_folder(move |p| {
            let _ = tx.send(p);
        });
        match rx.await {
            Ok(Some(p)) => p.into_path().ok(),
            _ => None,
        }
    }
}

fn cleanup_work(work: &Path) {
    let _ = fs::remove_dir_all(work);
}

#[tauri::command]
fn host_init(app: AppHandle) -> Result<HostInit, String> {
    let dir = data_dir(&app)?;
    let saves = fs::read_to_string(saves_path(&app)?).unwrap_or_else(|_| "{}".into());
    let ready = data_ready(&dir);
    let smoke = is_smoke();
    let smoke_save = if smoke {
        std::env::var("EKD5_SMOKE_SAVE").ok().and_then(|p| fs::read_to_string(p).ok())
    } else {
        None
    };
    eprintln!("[host_init] data_ready={ready} platform={} smoke={smoke}", platform_name());
    Ok(HostInit {
        data_ready: ready,
        saves,
        platform: platform_name(),
        can_pick_folder: is_desktop(),
        smoke,
        smoke_save,
    })
}

#[tauri::command]
fn client_log(app: AppHandle, msg: String) {
    eprintln!("[client] {msg}");
    if let Ok(root) = data_root(&app) {
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(root.join("client.log")) {
            let _ = writeln!(f, "{msg}");
        }
    }
}

#[tauri::command]
async fn read_asset(app: AppHandle, name: String) -> Result<tauri::ipc::Response, String> {
    let safe = safe_asset_name(&name)?;
    let dir = data_dir(&app)?;
    if portrait_asset(&safe) {
        let path = dir.join(&safe);
        let canonical = path.canonicalize().map_err(|e| e.to_string())?;
        let root = dir.canonicalize().map_err(|e| e.to_string())?;
        if !canonical.starts_with(&root) || canonical != root.join(&safe) {
            return Err("非法头像路径".into());
        }
        let bytes = fs::read(canonical).map_err(|e| e.to_string())?;
        return Ok(tauri::ipc::Response::new(bytes));
    }
    let mut last_err: Option<std::io::Error> = None;
    let mut candidates = vec![safe.clone()];
    let upper = safe.to_ascii_uppercase();
    if upper != safe {
        candidates.push(upper);
    }
    for cand in candidates {
        let path = dir.join(&cand);
        match fs::read(&path) {
            Ok(bytes) => return Ok(tauri::ipc::Response::new(bytes)),
            Err(e) => last_err = Some(e),
        }
    }
    Err(format!("资料文件不存在：{name}（{:?}）", last_err.map(|e| e.kind())))
}

#[tauri::command]
async fn store_save(app: AppHandle, json: String) -> Result<(), String> {
    if json.len() > 64 * 1024 * 1024 {
        return Err("存档体积超出限制".into());
    }
    // 只接受 JSON 对象，避免写坏存档文件
    let _: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&json).map_err(|e| format!("存档格式无效：{e}"))?;
    let path = saves_path(&app)?;
    let tmp = path.with_extension("json.tmp");
    let mut f = File::create(&tmp).map_err(|e| format!("写入暂存存档失败：{e}"))?;
    f.write_all(json.as_bytes()).map_err(|e| format!("写入存档失败：{e}"))?;
    f.sync_all().ok();
    drop(f);
    fs::rename(&tmp, &path).map_err(|e| format!("替换存档失败：{e}"))?;
    Ok(())
}

fn b64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let n = ((chunk[0] as u32) << 16) | ((chunk.get(1).copied().unwrap_or(0) as u32) << 8) | chunk.get(2).copied().unwrap_or(0) as u32;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for ch in s.bytes() {
        if matches!(ch, b'=' | b'\n' | b'\r' | b' ' | b'\t') {
            continue;
        }
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("存档数据编码无效".into()),
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

#[derive(serde::Serialize)]
struct PickedSaveFile {
    name: String,
    data: String,
}

fn picked_file_name(fp: &PickedFilePath) -> String {
    match fp {
        PickedFilePath::Path(p) => p.file_name().and_then(|n| n.to_str()).unwrap_or("save").to_string(),
        PickedFilePath::Url(u) => {
            let last = u.path_segments().and_then(|mut s| s.next_back()).unwrap_or("save");
            let name = last.rsplit('/').next().unwrap_or(last);
            if name.is_empty() { "save".to_string() } else { name.to_string() }
        }
    }
}

fn read_picked_bytes(app: &AppHandle, fp: PickedFilePath) -> Result<Vec<u8>, String> {
    match fp {
        PickedFilePath::Path(path) => fs::read(&path).map_err(|e| format!("读取失败：{e}")),
        fp @ PickedFilePath::Url(_) => {
            let mut opts = FsOpenOptions::new();
            opts.read(true);
            let mut f = app.fs().open(fp, opts).map_err(|e| format!("读取失败：{e}"))?;
            let mut bytes = Vec::new();
            f.read_to_end(&mut bytes).map_err(|e| format!("读取失败：{e}"))?;
            Ok(bytes)
        }
    }
}

#[tauri::command]
async fn save_save_file(app: AppHandle, name: String, data: String, mime: String) -> Result<Option<String>, String> {
    let _ = mime;
    let bytes = b64_decode(&data)?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("存档文件过大".into());
    }
    let safe: String = name
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    let file_name = if safe.trim().is_empty() { "ekd5-save.json".to_string() } else { safe };
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().set_file_name(&file_name).add_filter("存档文件", &["json", "zip"]).save_file(move |p| {
        let _ = tx.send(p);
    });
    let picked = match rx.await {
        Ok(Some(p)) => p,
        _ => return Ok(None),
    };
    match picked {
        PickedFilePath::Path(path) => {
            fs::write(&path, &bytes).map_err(|e| format!("保存失败：{e}"))?;
            Ok(Some(path.display().to_string()))
        }
        fp @ PickedFilePath::Url(_) => {
            let label = picked_file_name(&fp);
            let mut opts = FsOpenOptions::new();
            opts.write(true).create(true).truncate(true);
            let mut f = app.fs().open(fp, opts).map_err(|e| format!("保存失败：{e}"))?;
            f.write_all(&bytes).map_err(|e| format!("保存失败：{e}"))?;
            let _ = f.sync_all();
            Ok(Some(label))
        }
    }
}

#[tauri::command]
async fn pick_save_files(app: AppHandle) -> Result<Vec<PickedSaveFile>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let dialog = app.dialog().file();
    // 移动端不按 MIME 过滤，避免部分机型把 .json/.zip 置灰
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let dialog = dialog.add_filter("存档文件", &["json", "zip"]);
    dialog.pick_files(move |ps| {
        let _ = tx.send(ps);
    });
    let picked = match rx.await {
        Ok(Some(v)) => v,
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for fp in picked {
        let name = picked_file_name(&fp);
        let Ok(bytes) = read_picked_bytes(&app, fp) else { continue };
        if bytes.len() > 64 * 1024 * 1024 {
            continue;
        }
        out.push(PickedSaveFile { name, data: b64_encode(&bytes) });
    }
    Ok(out)
}

fn import_zip_path(
    app: &AppHandle,
    zip_path: &Path,
    password: Option<&str>,
    progress: Option<&ImportProgressSink>,
) -> Result<ImportResult, ZipImportError> {
    let root = data_root(app).map_err(ZipImportError::Message)?;
    let work = root.join(".import");
    cleanup_work(&work);
    let raw = work.join("raw");
    let result = (|| -> Result<ImportResult, ZipImportError> {
        extract_archive_into(zip_path, &raw, password, progress)?;
        report_progress(progress, ImportProgress::stage("validating"));
        let src = find_data_source(&raw).map_err(ZipImportError::Message)?;
        let count = validate_data_dir(&src).map_err(ZipImportError::Message)?;
        report_progress(progress, ImportProgress { stage: "installing", done: 0, total: 0, count });
        let dest = data_dir(app).map_err(ZipImportError::Message)?;
        install_data_dir(&dest, &src).map_err(ZipImportError::Message)?;
        report_progress(progress, ImportProgress { stage: "done", done: 0, total: 0, count });
        Ok(ImportResult::imported(count))
    })();
    cleanup_work(&work);
    result
}

/// 在阻塞线程池中执行解压/校验/安装，避免长耗时导入卡住异步运行时。
async fn run_zip_import(
    app: AppHandle,
    zip_path: PathBuf,
    password: Option<String>,
) -> Result<ImportResult, ZipImportError> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let progress = make_progress(&app2);
        import_zip_path(&app2, &zip_path, password.as_deref(), Some(&progress))
    })
    .await
    .map_err(|e| ZipImportError::Message(format!("导入任务异常：{e}")))?
}

#[tauri::command]
async fn import_data_zip(app: AppHandle, password: Option<String>) -> Result<ImportResult, String> {
    let progress = make_progress(&app);
    // 带密码重试：沿用已选中的加密包，不重新弹文件选择器
    if let Some(pw) = password {
        let Some(zip_path) = pending_zip() else {
            return Err("没有等待输入密码的资料包，请重新选择文件".into());
        };
        return match run_zip_import(app.clone(), zip_path, Some(pw)).await {
            Ok(r) => {
                clear_pending_zip(&app);
                Ok(r)
            }
            Err(ZipImportError::NeedPassword) | Err(ZipImportError::WrongPassword) => {
                Ok(ImportResult::need_password("密码错误，请重试"))
            }
            Err(ZipImportError::Message(m)) => {
                clear_pending_zip(&app);
                Err(m)
            }
        };
    }
    let Some(zip_path) = pick_file(&app, &["zip", "7z"], Some(&progress), "资料压缩包").await? else {
        clear_pending_zip(&app);
        return Ok(ImportResult::cancelled());
    };
    set_pending_zip(Some(zip_path.clone()));
    match run_zip_import(app.clone(), zip_path.clone(), None).await {
        Ok(r) => {
            clear_pending_zip(&app);
            Ok(r)
        }
        Err(ZipImportError::NeedPassword) => {
            // 加密资料包：默认先尝试内置密码，失败再让用户输入
            match run_zip_import(app.clone(), zip_path, Some(DEFAULT_ZIP_PASSWORD.to_string())).await {
                Ok(r) => {
                    clear_pending_zip(&app);
                    Ok(r)
                }
                Err(ZipImportError::NeedPassword) | Err(ZipImportError::WrongPassword) => {
                    Ok(ImportResult::need_password("资料包已加密，默认密码无效，请输入密码"))
                }
                Err(ZipImportError::Message(m)) => {
                    clear_pending_zip(&app);
                    Err(m)
                }
            }
        }
        Err(ZipImportError::WrongPassword) => {
            clear_pending_zip(&app);
            Err("密码错误".into())
        }
        Err(ZipImportError::Message(m)) => {
            clear_pending_zip(&app);
            Err(m)
        }
    }
}

#[tauri::command]
fn cancel_pending_import(app: AppHandle) {
    clear_pending_zip(&app);
}

#[tauri::command]
async fn import_data_dir(app: AppHandle) -> Result<ImportResult, String> {
    if !is_desktop() {
        return Err("当前平台不支持选择文件夹，请改用 .zip 资料包".into());
    }
    let Some(src_dir) = pick_folder(&app).await else {
        return Ok(ImportResult::cancelled());
    };
    let progress = make_progress(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let root = data_root(&app)?;
        let work = root.join(".import");
        cleanup_work(&work);
        let raw = work.join("raw");
        let result = (|| -> Result<ImportResult, String> {
            copy_tree_into(&src_dir, &raw, Some(&progress))?;
            report_progress(Some(&progress), ImportProgress::stage("validating"));
            let src = find_data_source(&raw)?;
            let count = validate_data_dir(&src)?;
            report_progress(Some(&progress), ImportProgress { stage: "installing", done: 0, total: 0, count });
            install_data_dir(&data_dir(&app)?, &src)?;
            report_progress(Some(&progress), ImportProgress { stage: "done", done: 0, total: 0, count });
            Ok(ImportResult::imported(count))
        })();
        cleanup_work(&work);
        result
    })
    .await
    .map_err(|e| format!("导入任务异常：{e}"))?
}

fn face_material_rel(rel: &str) -> bool {
    let Some(file) = rel.strip_prefix("ai/face/").or_else(|| rel.strip_prefix("face/")) else {
        return false;
    };
    let Some((id, ext)) = file.split_once('.') else { return false; };
    !id.is_empty()
        && id.len() <= 3
        && id.bytes().all(|b| b.is_ascii_digit())
        && id.parse::<u16>().is_ok_and(|n| n < 228)
        && matches!(ext.to_ascii_lowercase().as_str(), "webp" | "png" | "jpeg" | "jpg")
}

fn safe_material_rel(rel: &str) -> bool {
    if rel.is_empty() || rel.len() > 160 || rel.contains('\\') || rel.starts_with('/') || rel.contains("..") {
        return false;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.is_empty() {
        return false;
    }
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() || *part == "." || part.starts_with('.') {
            return false;
        }
        if i + 1 == parts.len() {
            let Some((stem, ext)) = part.rsplit_once('.') else { return false; };
            if stem.is_empty() || !stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                return false;
            }
            if !matches!(ext.to_ascii_lowercase().as_str(), "webp" | "png" | "jpg" | "jpeg") {
                return false;
            }
        } else if !part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return false;
        }
    }
    true
}

fn parse_material_manifest(text: &str) -> Result<MaterialManifest, String> {
    let root: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("素材清单不是有效的 JSON：{e}"))?;
    let obj = root.as_object().ok_or("素材清单格式无效")?;
    if obj.get("version").and_then(|v| v.as_u64()) != Some(1) {
        return Err("素材清单版本无效（需要 version=1）".into());
    }
    let assets = obj.get("assets").and_then(|v| v.as_object()).ok_or("素材清单缺少 assets")?;
    let mut face_count = 0usize;
    let mut required: Vec<String> = Vec::new();
    let mut all_refs: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (key, value) in assets {
        let entry = value.as_object().ok_or_else(|| format!("素材清单项无效：{key}"))?;
        let files = entry
            .get("files")
            .and_then(|v| v.as_array())
            .ok_or_else(|| format!("素材清单项缺少 files：{key}"))?;
        if files.is_empty() {
            return Err(format!("素材清单项缺少 files：{key}"));
        }
        let is_face = key.starts_with("face/");
        if is_face {
            let id = key.strip_prefix("face/").unwrap_or("");
            if id.is_empty()
                || id.len() > 3
                || !id.bytes().all(|b| b.is_ascii_digit())
                || !id.parse::<u16>().is_ok_and(|n| n < 228)
            {
                return Err(format!("素材清单头像编号无效：{key}"));
            }
            let w = entry.get("w").and_then(|v| v.as_u64());
            let h = entry.get("h").and_then(|v| v.as_u64());
            if w != Some(64) || h != Some(80) {
                return Err(format!("头像素材声明尺寸无效：{key}（应为 64×80）"));
            }
        }
        let mut first_face: Option<String> = None;
        for (idx, f) in files.iter().enumerate() {
            let file = f
                .as_object()
                .and_then(|o| o.get("file"))
                .and_then(|v| v.as_str())
                .ok_or_else(|| format!("素材清单文件项无效：{key}"))?;
            if !safe_material_rel(file) {
                return Err(format!("素材清单包含非法文件路径：{file}"));
            }
            if is_face && !face_material_rel(file) {
                return Err(format!("头像文件路径无效：{file}"));
            }
            if is_face && idx == 0 {
                first_face = Some(file.to_string());
            }
            if seen.insert(file.to_string()) {
                all_refs.push(file.to_string());
            }
        }
        if is_face {
            let Some(req) = first_face else { return Err(format!("头像素材缺少文件：{key}")); };
            required.push(req);
            face_count += 1;
        }
    }
    if face_count == 0 {
        return Err("素材包不包含任何头像素材（face/*）".into());
    }
    Ok(MaterialManifest { face_count, required, all_refs })
}

/// 校验 hd 目录并返回（头像数、需要安装的文件清单、总字节数）。
fn validate_material_tree(hd: &Path) -> Result<(usize, Vec<String>, u64), String> {
    let manifest_path = hd.join("manifest.json");
    let meta = fs::symlink_metadata(&manifest_path).map_err(|_| "素材包缺少 hd/manifest.json".to_string())?;
    if !meta.file_type().is_file() {
        return Err("hd/manifest.json 不是普通文件".into());
    }
    if meta.len() > MAX_MATERIAL_MANIFEST_BYTES {
        return Err("hd/manifest.json 过大".into());
    }
    let text = fs::read_to_string(&manifest_path).map_err(|e| format!("读取素材清单失败：{e}"))?;
    let parsed = parse_material_manifest(&text)?;
    let required: HashSet<&str> = parsed.required.iter().map(|s| s.as_str()).collect();
    let mut files: Vec<String> = vec!["manifest.json".into()];
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert("manifest.json".into());
    let mut total: u64 = meta.len();
    for rel in parsed.required.iter().chain(parsed.all_refs.iter()) {
        if seen.contains(rel) {
            continue;
        }
        let is_required = required.contains(rel.as_str());
        let m = match fs::symlink_metadata(hd.join(rel)) {
            Ok(m) => m,
            Err(_) if !is_required => continue,
            Err(_) => return Err(format!("素材包缺少清单引用的文件：{rel}")),
        };
        if !m.file_type().is_file() {
            if is_required {
                return Err(format!("素材文件不是普通文件：{rel}"));
            }
            continue;
        }
        if m.len() > MAX_MATERIAL_FILE_BYTES {
            return Err(format!("素材文件过大：{rel}"));
        }
        total = total.checked_add(m.len()).ok_or("素材总大小超出限制")?;
        if total > MAX_MATERIAL_TOTAL_BYTES {
            return Err("素材总大小超出限制".into());
        }
        seen.insert(rel.clone());
        files.push(rel.clone());
    }
    Ok((parsed.face_count, files, total))
}

/// 素材包 = 完整的游戏素材目录（基础资料 + 可选 hd 高清素材），查找方式与导入资料一致。
fn find_material_source(raw: &Path) -> Result<PathBuf, String> {
    find_data_source(raw).map_err(|e| e.replace("资料包", "素材包").replace("游戏资料", "游戏素材"))
}

/// 校验素材目录并返回（文件总数、高清头像数、总字节数）。
fn validate_material_dir(dir: &Path) -> Result<(usize, usize, u64), String> {
    validate_data_dir(dir)?;
    let hd = dir.join("hd");
    let faces = match fs::symlink_metadata(&hd) {
        Ok(m) if m.file_type().is_dir() => validate_material_tree(&hd)?.0,
        Ok(m) if m.file_type().is_symlink() => return Err("hd 目录不允许是符号链接".into()),
        Ok(_) => return Err("hd 不是目录".into()),
        Err(_) => 0,
    };
    let (files, bytes) = dir_stats(dir);
    if bytes > MAX_MATERIAL_TOTAL_BYTES {
        return Err("素材总大小超出限制".into());
    }
    Ok((files, faces, bytes))
}

fn install_material_archive(
    root: &Path,
    data_dir: &Path,
    archive: &Path,
    progress: Option<&ImportProgressSink>,
) -> Result<MaterialResult, String> {
    let work = root.join(".material");
    cleanup_work(&work);
    let raw = work.join("raw");
    let result = (|| -> Result<MaterialResult, String> {
        match extract_archive_into(archive, &raw, None, progress) {
            Ok(_) => {}
            Err(ZipImportError::NeedPassword) | Err(ZipImportError::WrongPassword) => {
                return Err("素材包已加密，请使用未加密的素材包（.zip / .7z）".into());
            }
            Err(ZipImportError::Message(m)) => return Err(m),
        }
        report_progress(progress, ImportProgress::stage("validating"));
        let src = find_material_source(&raw)?;
        let (count, _faces, total) = validate_material_dir(&src)?;
        report_progress(progress, ImportProgress { stage: "installing", done: 0, total, count });
        // 完整素材目录原子替换旧素材目录：旧素材（含基础资料与 hd）整体移除，新素材完整覆盖。
        install_data_dir(data_dir, &src)?;
        report_progress(progress, ImportProgress { stage: "installing", done: total, total, count });
        report_progress(progress, ImportProgress { stage: "done", done: 0, total: 0, count });
        Ok(MaterialResult { ok: true, cancelled: false, count, bytes: total, message: None })
    })();
    cleanup_work(&work);
    result
}

fn dir_stats(dir: &Path) -> (usize, u64) {
    let mut count = 0usize;
    let mut bytes = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue; };
        for e in rd.filter_map(|e| e.ok()) {
            let Ok(ft) = e.file_type() else { continue; };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if ft.is_file() {
                count += 1;
                bytes += fs::metadata(e.path()).map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    (count, bytes)
}

/// 卸载全部素材：删除整个资料目录（基础资料与 hd 高清素材全部移除）。
fn uninstall_material_dir(data_dir: &Path, progress: Option<&ImportProgressSink>) -> Result<(usize, u64), String> {
    let parent = data_dir.parent().ok_or("资料目录无父目录")?;
    let _ = fs::remove_dir_all(parent.join(".material"));
    let _ = fs::remove_dir_all(parent.join(".data-old"));
    if !data_dir.exists() {
        return Ok((0, 0));
    }
    let (count, bytes) = dir_stats(data_dir);
    report_progress(progress, ImportProgress { stage: "removing", done: 0, total: bytes, count });
    let old = parent.join(".data-removed");
    let _ = fs::remove_dir_all(&old);
    fs::rename(data_dir, &old).map_err(|e| format!("卸载素材失败：{e}"))?;
    if let Err(e) = fs::remove_dir_all(&old) {
        return Err(format!("删除素材文件失败：{e}"));
    }
    report_progress(progress, ImportProgress { stage: "removing", done: bytes, total: bytes, count });
    Ok((count, bytes))
}

fn material_status_dir(data_dir: &Path) -> MaterialStatus {
    if !data_dir.is_dir() {
        return MaterialStatus { loaded: false, files: 0, faces: 0, message: None };
    }
    let (files, _bytes) = dir_stats(data_dir);
    if !data_ready(data_dir) {
        let missing: Vec<&str> = REQUIRED_FILES.iter().copied().filter(|f| !data_dir.join(f).is_file()).collect();
        let message = if files == 0 { None } else { Some(format!("素材不完整：缺少 {}", missing.join("、"))) };
        return MaterialStatus { loaded: false, files, faces: 0, message };
    }
    let hd = data_dir.join("hd");
    let (faces, message) = if hd.is_dir() {
        match validate_material_tree(&hd) {
            Ok((faces, _, _)) => (faces, None),
            Err(e) => (0, Some(format!("高清素材异常：{e}"))),
        }
    } else {
        (0, None)
    };
    MaterialStatus { loaded: true, files, faces, message }
}

#[tauri::command]
async fn material_status(app: AppHandle) -> Result<MaterialStatus, String> {
    let dir = data_dir(&app)?;
    Ok(material_status_dir(&dir))
}

#[tauri::command]
async fn install_material_zip(app: AppHandle) -> Result<MaterialResult, String> {
    let progress = make_event_progress(&app, MATERIAL_PROGRESS_EVENT);
    report_progress(Some(&progress), ImportProgress::stage("picking"));
    let Some(path) = pick_file(&app, &["zip", "7z"], Some(&progress), "素材包").await? else {
        return Ok(MaterialResult { ok: false, cancelled: true, count: 0, bytes: 0, message: None });
    };
    let app2 = app.clone();
    let prog = progress.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let root = data_root(&app2)?;
        let dir = data_dir(&app2)?;
        install_material_archive(&root, &dir, &path, Some(&prog))
    })
    .await
    .map_err(|e| format!("素材安装任务异常：{e}"))?
}

#[tauri::command]
async fn uninstall_materials(app: AppHandle) -> Result<MaterialResult, String> {
    let progress = make_event_progress(&app, MATERIAL_PROGRESS_EVENT);
    tauri::async_runtime::spawn_blocking(move || {
        let dir = data_dir(&app)?;
        report_progress(Some(&progress), ImportProgress::stage("removing"));
        let (count, bytes) = uninstall_material_dir(&dir, Some(&progress))?;
        report_progress(Some(&progress), ImportProgress { stage: "done", done: 0, total: 0, count });
        Ok(MaterialResult { ok: true, cancelled: false, count, bytes, message: None })
    })
    .await
    .map_err(|e| format!("素材卸载任务异常：{e}"))?
}

#[tauri::command]
fn smoke_report(app: AppHandle, ok: bool, detail: String) -> Result<(), String> {
    let root = data_root(&app).unwrap_or_else(|_| std::env::temp_dir());
    let out = std::env::var("EKD5_SMOKE_OUT").map(PathBuf::from).unwrap_or_else(|_| root.join("smoke-result.json"));
    if let Some(p) = out.parent() {
        let _ = fs::create_dir_all(p);
    }
    let body = format!("{{\"ok\":{},\"detail\":{}}}", ok, serde_json::to_string(&detail).unwrap_or_else(|_| "\"\"".into()));
    // 桌面端写文件；Android 的 stdout 会进入 logcat，iOS 模拟器从控制台抓取
    println!("[EKD5_SMOKE] {} {}", if ok { "OK" } else { "FAIL" }, body);
    eprintln!("[EKD5_SMOKE] {} {}", if ok { "OK" } else { "FAIL" }, body);
    let _ = fs::write(&out, &body);
    let code = if ok { 0 } else { 1 };
    app.exit(code);
    Ok(())
}

/// 封面「马放南山」确认退出：直接结束进程。
/// 不走前端 window.close()：Tauri 2 的 window.close 需要 core:window:allow-close 权限，
/// 当前能力配置未开放，调用会被拒绝并落到 about:blank 的兜底，表现为窗口空白但不退出。
#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .invoke_handler(tauri::generate_handler![
            host_init,
            read_asset,
            store_save,
            save_save_file,
            pick_save_files,
            import_data_zip,
            import_data_dir,
            cancel_pending_import,
            material_status,
            install_material_zip,
            uninstall_materials,
            smoke_report,
            quit_app,
            client_log
        ])
        .setup(|app| {
            // 自动化测试/CI：可指定资料包在启动时静默导入（仍走与界面导入相同的校验与原子切换）
            if let Ok(zip) = std::env::var("EKD5_IMPORT_ZIP") {
                let handle = app.handle().clone();
                let path = Path::new(&zip);
                let env_pw = std::env::var("EKD5_IMPORT_ZIP_PASSWORD").ok();
                let mut result = import_zip_path(&handle, path, None, None);
                if matches!(&result, Err(ZipImportError::NeedPassword)) {
                    // 加密包：优先用环境变量指定的密码，失败再试默认密码
                    result = match env_pw.as_deref() {
                        Some(pw) => import_zip_path(&handle, path, Some(pw), None),
                        None => Err(ZipImportError::NeedPassword),
                    };
                    if matches!(&result, Err(ZipImportError::NeedPassword) | Err(ZipImportError::WrongPassword)) {
                        result = import_zip_path(&handle, path, Some(DEFAULT_ZIP_PASSWORD), None);
                    }
                }
                match result {
                    Ok(r) => eprintln!("[auto-import] imported {} files from {zip}", r.count),
                    Err(ZipImportError::NeedPassword) | Err(ZipImportError::WrongPassword) => {
                        eprintln!("[auto-import] failed: 资料包已加密，密码不正确（可用 EKD5_IMPORT_ZIP_PASSWORD 指定密码）")
                    }
                    Err(ZipImportError::Message(e)) => eprintln!("[auto-import] failed: {e}"),
                }
            }
            // 冒烟测试：后台/无窗口会话中 WebView 定时器会被系统挂起，
            // 由 Rust 侧定期 eval 泵动一帧，保证测试稳定拿到结果。
            if is_smoke() {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    for _ in 0..160 {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        if let Some(win) = handle.get_webview_window("main") {
                            let _ = win.eval("window.__ekd5SmokePump && window.__ekd5SmokePump()");
                        }
                    }
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("启动 ekd5 外壳失败");
}

#[cfg(test)]
mod import_tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ekd5-import-test-{}-{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }
    fn touch(path: &Path) {
        if let Some(parent) = path.parent() { fs::create_dir_all(parent).unwrap(); }
        fs::write(path, b"x").unwrap();
    }
    fn fill_data(dir: &Path, extra: usize) {
        for f in REQUIRED_FILES { touch(&dir.join(f)); }
        for i in 0..extra { touch(&dir.join(format!("EXTRA{i:02}.E5"))); }
    }

    #[test]
    fn finds_flat_data_at_root() {
        let raw = temp_root("flat");
        fill_data(&raw, 20);
        assert_eq!(find_data_source(&raw).unwrap(), raw);
        let _ = fs::remove_dir_all(&raw);
    }

    #[test]
    fn finds_deeply_nested_data_with_arbitrary_folder_names() {
        let raw = temp_root("deep");
        let data = raw.join("我的游戏合集").join("曹操传").join("安装包").join("data");
        fill_data(&data, 20);
        touch(&raw.join("我的游戏合集").join("曹操传").join("曹操传.exe"));
        touch(&raw.join("README.txt"));
        assert_eq!(find_data_source(&raw).unwrap(), data);
        let _ = fs::remove_dir_all(&raw);
    }

    #[test]
    fn prefers_complete_nested_over_partial_outer() {
        let raw = temp_root("partial-outer");
        touch(&raw.join("DATA.E5"));
        let data = raw.join("outer").join("inner").join("data");
        fill_data(&data, 20);
        assert_eq!(find_data_source(&raw).unwrap(), data);
        let _ = fs::remove_dir_all(&raw);
    }

    #[test]
    fn portrait_paths_are_limited_to_the_manifest_and_face_files() {
        for name in ["hd/manifest.json", "hd/ai/face/0.webp", "hd/face/227.png", "FACE.E5"] {
            assert!(safe_asset_name(name).is_ok(), "{name}");
        }
        for name in ["hd/../DATA.E5", "hd/ai/face/../0.webp", "hd/ai/face/228.webp",
                     "hd/ai/face/1.webp/2.webp", "hd/face/3.json", r"hd/ai/face/3\4.webp"] {
            assert!(safe_asset_name(name).is_err(), "{name}");
        }
    }

    #[test]
    fn ignores_macos_metadata_directories() {
        let raw = temp_root("macosx");
        let junk = raw.join("__MACOSX").join("data");
        touch(&junk.join("DATA.E5"));
        let data = raw.join("游戏资料");
        fill_data(&data, 20);
        assert_eq!(find_data_source(&raw).unwrap(), data);
        let _ = fs::remove_dir_all(&raw);
    }

    #[test]
    fn reports_specific_missing_files() {
        let raw = temp_root("missing");
        touch(&raw.join("DATA.E5"));
        touch(&raw.join("FONT.E5"));
        let err = find_data_source(&raw).unwrap_err();
        assert!(err.contains("FACE.E5") && err.contains("IMSG.E5"), "{err}");
        assert!(!err.contains("缺少必需文件 DATA.E5"), "{err}");
        let _ = fs::remove_dir_all(&raw);
    }

    #[test]
    fn reports_when_nothing_found_at_all() {
        let raw = temp_root("nothing");
        touch(&raw.join("random").join("file.txt"));
        let err = find_data_source(&raw).unwrap_err();
        assert!(err.contains("DATA.E5") && err.contains("IMSG.E5"), "{err}");
        let _ = fs::remove_dir_all(&raw);
    }

    fn write_test_zip(path: &Path, name: &str, body: &[u8], password: Option<&str>) {
        use zip::write::SimpleFileOptions;
        use zip::{AesMode, CompressionMethod, ZipWriter};
        let mut w = ZipWriter::new(File::create(path).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        match password {
            Some(pw) => w.start_file(name, options.with_aes_encryption(AesMode::Aes256, pw)).unwrap(),
            None => w.start_file(name, options).unwrap(),
        }
        w.write_all(body).unwrap();
        w.finish().unwrap();
    }

    #[test]
    fn extracts_unencrypted_zip_without_password() {
        let dir = temp_root("plain-zip");
        let zip_path = dir.join("plain.zip");
        write_test_zip(&zip_path, "a.txt", b"hello", None);
        let out = dir.join("out");
        assert_eq!(extract_zip_into(&zip_path, &out, None, None).unwrap(), 1);
        assert_eq!(fs::read(out.join("a.txt")).unwrap(), b"hello");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn aes_zip_requires_password_then_decrypts_with_default() {
        let dir = temp_root("aes-zip");
        let zip_path = dir.join("aes.zip");
        write_test_zip(&zip_path, "a.txt", b"secret", Some(DEFAULT_ZIP_PASSWORD));
        let out = dir.join("out");
        assert!(matches!(extract_zip_into(&zip_path, &out, None, None), Err(ZipImportError::NeedPassword)));
        assert!(matches!(extract_zip_into(&zip_path, &out, Some("wrong"), None), Err(ZipImportError::WrongPassword)));
        assert_eq!(extract_zip_into(&zip_path, &out, Some(DEFAULT_ZIP_PASSWORD), None).unwrap(), 1);
        assert_eq!(fs::read(out.join("a.txt")).unwrap(), b"secret");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zipcrypto_pack_requires_password_then_decrypts_with_default() {
        // tests/fixtures/zipcrypto-neo-ai.zip：由 `zip -P neo-ai` 生成的小包（条目 sample.txt）
        let dir = temp_root("zipcrypto-zip");
        let zip_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/zipcrypto-neo-ai.zip");
        let out = dir.join("out");
        assert!(matches!(extract_zip_into(&zip_path, &out, None, None), Err(ZipImportError::NeedPassword)));
        assert!(matches!(extract_zip_into(&zip_path, &out, Some("wrong"), None), Err(ZipImportError::WrongPassword)));
        assert_eq!(extract_zip_into(&zip_path, &out, Some(DEFAULT_ZIP_PASSWORD), None).unwrap(), 1);
        assert_eq!(fs::read_to_string(out.join("sample.txt")).unwrap().trim_end(), "zipcrypto fixture");
        let _ = fs::remove_dir_all(&dir);
    }

    fn write_test_7z(path: &Path, name: &str, body: &[u8], password: Option<&str>, encrypt_header: bool) {
        use sevenz_rust2::encoder_options::{AesEncoderOptions, Lzma2Options};
        use sevenz_rust2::{ArchiveWriter, Password};
        let src = path.with_extension("src");
        let _ = fs::remove_dir_all(&src);
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join(name), body).unwrap();
        let mut w = ArchiveWriter::create(path).unwrap();
        if let Some(pw) = password {
            w.set_content_methods(vec![
                AesEncoderOptions::new(Password::from(pw)).into(),
                Lzma2Options::from_level(1).into(),
            ]);
            w.set_encrypt_header(encrypt_header);
        }
        w.push_source_path(&src, |_| true).unwrap();
        w.finish().unwrap();
        let _ = fs::remove_dir_all(&src);
    }

    #[test]
    fn extracts_unencrypted_7z_without_password() {
        let dir = temp_root("plain-7z");
        let archive = dir.join("plain.7z");
        write_test_7z(&archive, "a.txt", b"hello7z", None, false);
        let out = dir.join("out");
        assert_eq!(extract_7z_into(&archive, &out, None, None).unwrap(), 1);
        assert_eq!(fs::read(out.join("a.txt")).unwrap(), b"hello7z");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn encrypted_header_7z_requires_password_then_decrypts() {
        let dir = temp_root("aes-header-7z");
        let archive = dir.join("header.7z");
        write_test_7z(&archive, "a.txt", b"secret7z", Some(DEFAULT_ZIP_PASSWORD), true);
        // 加密头：没有密码连中央目录都读不出来
        let raw = fs::read(&archive).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"a.txt"));
        let out = dir.join("out");
        assert!(matches!(extract_7z_into(&archive, &out, None, None), Err(ZipImportError::NeedPassword)));
        assert!(matches!(extract_7z_into(&archive, &out, Some("wrong"), None), Err(ZipImportError::WrongPassword)));
        assert_eq!(extract_7z_into(&archive, &out, Some(DEFAULT_ZIP_PASSWORD), None).unwrap(), 1);
        assert_eq!(fs::read(out.join("a.txt")).unwrap(), b"secret7z");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn encrypted_content_only_7z_requires_password_then_decrypts() {
        let dir = temp_root("aes-content-7z");
        let archive = dir.join("content.7z");
        write_test_7z(&archive, "a.txt", b"secret7z", Some(DEFAULT_ZIP_PASSWORD), false);
        let out = dir.join("out");
        assert!(matches!(extract_7z_into(&archive, &out, None, None), Err(ZipImportError::NeedPassword)));
        assert!(matches!(extract_7z_into(&archive, &out, Some("wrong"), None), Err(ZipImportError::WrongPassword)));
        assert_eq!(extract_7z_into(&archive, &out, Some(DEFAULT_ZIP_PASSWORD), None).unwrap(), 1);
        assert_eq!(fs::read(out.join("a.txt")).unwrap(), b"secret7z");
        let _ = fs::remove_dir_all(&dir);
    }

    fn manifest_json(version: u32, file: &str) -> String {
        format!(
            r#"{{"version":{version},"assets":{{"face/0":{{"w":64,"h":80,"files":[{{"scale":8.0,"w":512,"h":640,"file":"{file}"}}]}}}}}}"#
        )
    }

    fn write_test_zip_entries(path: &Path, entries: &[(&str, &[u8])]) {
        use zip::write::SimpleFileOptions;
        use zip::{CompressionMethod, ZipWriter};
        let mut w = ZipWriter::new(File::create(path).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, body) in entries {
            w.start_file(*name, options).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn material_manifest_validation_rejects_bad_packages() {
        assert!(parse_material_manifest(&manifest_json(1, "ai/face/0.webp")).is_ok());
        assert!(parse_material_manifest(&manifest_json(2, "ai/face/0.webp")).unwrap_err().contains("版本"));
        assert!(parse_material_manifest(&manifest_json(1, "../evil.webp")).unwrap_err().contains("非法"));
        assert!(parse_material_manifest(&manifest_json(1, "ai/face/0.txt")).unwrap_err().contains("非法"));
        assert!(parse_material_manifest(&manifest_json(1, "other/0.webp")).unwrap_err().contains("头像文件路径无效"));
        assert!(parse_material_manifest(r#"{"version":1,"assets":{"face/228":{"w":64,"h":80,"files":[{"file":"ai/face/0.webp"}]}}}"#)
            .unwrap_err()
            .contains("编号无效"));
        assert!(parse_material_manifest(r#"{"version":1,"assets":{"face/0":{"w":32,"h":40,"files":[{"file":"ai/face/0.webp"}]}}}"#)
            .unwrap_err()
            .contains("尺寸"));
        assert!(parse_material_manifest(r#"{"version":1,"assets":{"other/0":{"w":64,"h":80,"files":[{"file":"other/0.webp"}]}}}"#)
            .unwrap_err()
            .contains("不包含任何头像"));
    }

    fn write_zip_owned(path: &Path, entries: &[(String, Vec<u8>)]) {
        let refs: Vec<(&str, &[u8])> = entries.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        write_test_zip_entries(path, &refs);
    }

    /// 完整素材包：20 个基础资料文件（含 4 个必需文件）+ hd 高清清单与头像。
    fn complete_material_entries(base: &[u8], manifest: &str, face: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut out: Vec<(String, Vec<u8>)> = Vec::new();
        for f in REQUIRED_FILES {
            out.push((format!("data/{f}"), base.to_vec()));
        }
        for i in 0..16 {
            out.push((format!("data/EXTRA{i:02}.E5"), b"extra".to_vec()));
        }
        out.push(("data/hd/manifest.json".into(), manifest.as_bytes().to_vec()));
        out.push(("data/hd/ai/face/0.webp".into(), face.to_vec()));
        out
    }

    fn fill_base(dir: &Path, extra: usize) {
        for f in REQUIRED_FILES {
            touch(&dir.join(f));
        }
        for i in 0..extra {
            touch(&dir.join(format!("EXTRA{i:02}.E5")));
        }
    }

    #[test]
    fn install_material_replaces_all_data() {
        let root = temp_root("mat-install");
        let data = root.join("data");
        fs::create_dir_all(data.join("hd/ai/face")).unwrap();
        fs::write(data.join("DATA.E5"), b"old-data").unwrap();
        fs::write(data.join("OLD_ONLY.E5"), b"old-only").unwrap();
        fs::write(data.join("hd/manifest.json"), manifest_json(1, "ai/face/0.webp")).unwrap();
        fs::write(data.join("hd/ai/face/0.webp"), b"OLDFACE").unwrap();
        fs::write(data.join("hd/old.webp"), b"old-extra").unwrap();
        let zip_path = root.join("material.zip");
        let entries = complete_material_entries(b"NEWBASE", &manifest_json(1, "ai/face/0.webp"), b"NEWFACE");
        write_zip_owned(&zip_path, &entries);
        let result = install_material_archive(&root, &data, &zip_path, None).unwrap();
        assert!(result.ok && !result.cancelled);
        assert_eq!(result.count, 22);
        assert_eq!(fs::read(data.join("DATA.E5")).unwrap(), b"NEWBASE");
        assert_eq!(fs::read(data.join("hd/ai/face/0.webp")).unwrap(), b"NEWFACE");
        assert!(!data.join("hd/old.webp").exists());
        assert!(!data.join("OLD_ONLY.E5").exists(), "旧素材文件未随完整覆盖移除");
        assert!(!root.join(".material").exists());
        let status = material_status_dir(&data);
        assert!(status.loaded);
        assert_eq!(status.files, 22);
        assert_eq!(status.faces, 1);
        assert!(status.message.is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn failed_material_install_keeps_previous_material() {
        let root = temp_root("mat-fail");
        let data = root.join("data");
        fs::create_dir_all(data.join("hd/ai/face")).unwrap();
        fill_base(&data, 20);
        fs::write(data.join("DATA.E5"), b"base-data").unwrap();
        fs::write(data.join("hd/manifest.json"), manifest_json(1, "ai/face/0.webp")).unwrap();
        fs::write(data.join("hd/ai/face/0.webp"), b"OLDGOOD").unwrap();
        let old_manifest = fs::read(data.join("hd/manifest.json")).unwrap();
        // 清单版本非法
        let bad_ver = root.join("bad-version.zip");
        write_zip_owned(
            &bad_ver,
            &complete_material_entries(b"NEW", &manifest_json(2, "ai/face/0.webp"), b"NEW"),
        );
        assert!(install_material_archive(&root, &data, &bad_ver, None).unwrap_err().contains("版本"));
        // 清单引用的头像缺失
        let missing = root.join("missing-face.zip");
        let mut missing_entries = complete_material_entries(b"NEW", &manifest_json(1, "ai/face/0.webp"), b"NEW");
        missing_entries.pop();
        write_zip_owned(&missing, &missing_entries);
        assert!(install_material_archive(&root, &data, &missing, None).unwrap_err().contains("缺少清单引用"));
        // 只有高清素材、没有基础资料的包不再被接受
        let hd_only = root.join("hd-only.zip");
        write_test_zip_entries(
            &hd_only,
            &[
                ("hd/manifest.json", manifest_json(1, "ai/face/0.webp").as_bytes()),
                ("hd/ai/face/0.webp", b"NEW"),
            ],
        );
        assert!(install_material_archive(&root, &data, &hd_only, None).unwrap_err().contains("素材包"));
        // 路径穿越条目
        let traversal = root.join("traversal.zip");
        write_test_zip_entries(&traversal, &[("../evil.txt", b"evil")]);
        assert!(install_material_archive(&root, &data, &traversal, None).is_err());
        assert!(!root.join("evil.txt").exists());
        // 旧素材保持不变
        assert_eq!(fs::read(data.join("hd/manifest.json")).unwrap(), old_manifest);
        assert_eq!(fs::read(data.join("hd/ai/face/0.webp")).unwrap(), b"OLDGOOD");
        assert_eq!(fs::read(data.join("DATA.E5")).unwrap(), b"base-data");
        assert!(!root.join(".data-old").exists());
        assert!(!root.join(".material").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn uninstall_material_removes_all_data() {
        let root = temp_root("mat-uninstall");
        let data = root.join("data");
        fs::create_dir_all(data.join("hd/ai/face")).unwrap();
        fill_base(&data, 20);
        fs::write(data.join("hd/manifest.json"), manifest_json(1, "ai/face/0.webp")).unwrap();
        fs::write(data.join("hd/ai/face/0.webp"), b"FACE").unwrap();
        assert!(material_status_dir(&data).loaded);
        let (count, bytes) = uninstall_material_dir(&data, None).unwrap();
        assert_eq!(count, 26);
        assert!(bytes > 0);
        assert!(!data.exists());
        assert!(!data.join("DATA.E5").exists());
        assert!(!data.join("hd").exists());
        let status = material_status_dir(&data);
        assert!(!status.loaded && status.files == 0 && status.faces == 0);
        assert_eq!(uninstall_material_dir(&data, None).unwrap(), (0, 0));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn install_material_from_7z_archive() {
        use sevenz_rust2::ArchiveWriter;
        let root = temp_root("mat-7z");
        let data = root.join("data");
        let src = root.join("src");
        fill_base(&src, 20);
        fs::create_dir_all(src.join("hd/ai/face")).unwrap();
        fs::write(src.join("hd/manifest.json"), manifest_json(1, "ai/face/0.webp")).unwrap();
        fs::write(src.join("hd/ai/face/0.webp"), b"SEVENFACE").unwrap();
        let archive = root.join("material.7z");
        let mut w = ArchiveWriter::create(&archive).unwrap();
        w.push_source_path(&src, |_| true).unwrap();
        w.finish().unwrap();
        let result = install_material_archive(&root, &data, &archive, None).unwrap();
        assert!(result.ok && result.count == 26);
        assert_eq!(fs::read(data.join("hd/ai/face/0.webp")).unwrap(), b"SEVENFACE");
        let status = material_status_dir(&data);
        assert!(status.loaded && status.faces == 1 && status.files == 26);
        let _ = fs::remove_dir_all(&root);
    }
}
