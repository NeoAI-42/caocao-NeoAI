//! 浏览器用 WASM 入口。仅使用原始 export（JS 胶水：web/ekd5.js）。
//! JS 用 `alloc` 分配内存并复制文件 → `provide` / `missing`。引擎所需的文件通过 `take_requests`（换行分隔）。
//! 每 tick 调用 `tick(输入)` → `frame()` 的 RGBA（逻辑尺寸 × frame_scale） → `take_events()`（JSON 行）。

use ekd5::engine::assets::{Asset, Assets};
use ekd5::engine::{Engine, Sound};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

#[derive(Default)]
struct WebAssets {
    files: HashMap<String, Rc<Vec<u8>>>,
    missing: HashSet<String>,
    requested: BTreeSet<String>,
    sent: HashSet<String>,
}

impl Assets for WebAssets {
    fn get(&mut self, name: &str) -> Asset {
        let key = name.to_ascii_uppercase();
        if let Some(d) = self.files.get(&key) {
            return Asset::Ready(d.clone());
        }
        if self.missing.contains(&key) {
            return Asset::Missing;
        }
        if !self.sent.contains(&key) {
            self.requested.insert(key);
        }
        Asset::Pending
    }
}

struct App {
    engine: Engine<WebAssets>,
    out: Vec<u8>,
}

#[cfg(target_arch = "wasm32")]
fn raster_glyph(ch: char, width: usize, height: usize, small: bool, mask: &mut [u8]) {
    #[link(wasm_import_module = "host")]
    extern "C" {
        fn glyph(code: u32, width: usize, height: usize, small: u32, dest: *mut u8);
    }
    // 宿主只填充本次调用的单个字形覆盖率，长度为 width * height。
    unsafe { glyph(ch as u32, width, height, small as u32, mask.as_mut_ptr()) };
}

thread_local! {
    static APP: RefCell<App> = {
        let app = App { engine: Engine::new(WebAssets::default()), out: Vec::new() };
        #[cfg(target_arch = "wasm32")]
        let app = {
            let mut app = app;
            app.engine.screen.use_raster(raster_glyph);
            app
        };
        RefCell::new(app)
    };
}

fn with<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| f(&mut a.borrow_mut()))
}

unsafe fn take_vec(ptr: *mut u8, len: usize) -> Vec<u8> {
    Vec::from_raw_parts(ptr, len, len)
}

unsafe fn str_at(ptr: *const u8, len: usize) -> String {
    String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).to_string()
}

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// 仅限通过 `alloc` 获得的指针
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    drop(take_vec(ptr, len));
}

/// # Safety
/// 指针为通过 `alloc` 获得者
#[no_mangle]
pub unsafe extern "C" fn provide(name_ptr: *const u8, name_len: usize, data_ptr: *mut u8, data_len: usize) {
    let name = str_at(name_ptr, name_len).to_ascii_uppercase();
    let data = take_vec(data_ptr, data_len);
    with(|app| {
        let a = &mut app.engine.assets;
        a.requested.remove(&name);
        a.files.insert(name, Rc::new(data));
    });
}

/// # Safety
/// 有效的 UTF-8 指针
#[no_mangle]
pub unsafe extern "C" fn missing(name_ptr: *const u8, name_len: usize) {
    let name = str_at(name_ptr, name_len).to_ascii_uppercase();
    with(|app| {
        let a = &mut app.engine.assets;
        a.requested.remove(&name);
        a.missing.insert(name);
    });
}

#[no_mangle]
pub extern "C" fn take_requests() -> *const u8 {
    with(|app| {
        let a = &mut app.engine.assets;
        let list: Vec<String> = std::mem::take(&mut a.requested).into_iter().collect();
        for n in &list {
            a.sent.insert(n.clone());
        }
        app.out = list.join("\n").into_bytes();
        app.out.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn out_len() -> usize {
    with(|app| app.out.len())
}

#[no_mangle]
pub extern "C" fn tick(held: u32, mx: i32, my: i32, has_mouse: i32, click: i32) {
    with(|app| {
        // has_mouse：1 触摸·笔，2 鼠标（可悬停）。click：1 按下，2 查看信息（右键·长按）
        app.engine.set_input(held, if has_mouse != 0 { Some((mx, my)) } else { None }, click & 1 != 0);
        app.engine.set_pointer_kind(click & 2 != 0, has_mouse == 2);
        // bit2 = 指针抬手轻触，bit3 = 系统取消指针手势
        app.engine.set_pointer_events(click & 4 != 0, click & 8 != 0);
        app.engine.tick();
    })
}

#[no_mangle]
pub extern "C" fn frame() -> *const u8 {
    with(|app| app.engine.render().as_ptr())
}

/// 当前帧逻辑尺寸（非战斗场景固定 640×480，战场按窗口可扩展）
#[no_mangle]
pub extern "C" fn frame_w() -> i32 {
    with(|app| app.engine.screen.w as i32)
}

#[no_mangle]
pub extern "C" fn frame_h() -> i32 {
    with(|app| app.engine.screen.h as i32)
}

/// 当前帧的上下黑带高度（剧情 640×400 画面为 40，其余为 0）
#[no_mangle]
pub extern "C" fn frame_letterbox() -> i32 {
    with(|app| app.engine.letterbox())
}

/// 拖动时立即平移战场相机（x,y 为游戏逻辑坐标）
#[no_mangle]
pub extern "C" fn drag_update(x: i32, y: i32) -> i32 {
    with(|app| app.engine.drag_update(x, y) as i32)
}

/// 新一次指针按下：重置战场拖动起点
#[no_mangle]
pub extern "C" fn drag_begin(x: i32, y: i32) {
    with(|app| app.engine.drag_begin(x, y))
}

/// 设置战场逻辑视口尺寸（窗口大小变化时由 JS 调用）
#[no_mangle]
pub extern "C" fn set_viewport(w: i32, h: i32) {
    with(|app| app.engine.set_viewport(w, h))
}

/// 战场滚轮平移（像素）。返回 1 表示地图已消费，0 表示交给列表/菜单滚动。
#[no_mangle]
pub extern "C" fn wheel_pan(dx: i32, dy: i32) -> i32 {
    with(|app| app.engine.wheel_pan(dx, dy) as i32)
}

/// 每帧传入真实时间（毫秒）供界面闪烁使用（不受倍速与刷新率影响）
#[no_mangle]
pub extern "C" fn set_ui_time(ms: f64) {
    with(|app| app.engine.ui_time_ms = ms)
}

/// 选择系统字形或原版位图字体
#[no_mangle]
pub extern "C" fn set_hires(on: i32) {
    with(|app| app.engine.screen.hires = on != 0)
}

#[no_mangle]
pub extern "C" fn frame_scale() -> usize {
    with(|app| app.engine.screen.output_scale())
}

#[no_mangle]
pub extern "C" fn set_portraits(enabled: i32) {
    with(|app| app.engine.screen.use_textures(enabled != 0));
}

#[no_mangle]
pub extern "C" fn take_portrait_requests() -> *const u8 {
    with(|app| {
        app.out.clear();
        for id in app.engine.screen.take_face_requests() {
            app.out.extend_from_slice(&id.to_le_bytes());
        }
        app.out.as_ptr()
    })
}

/// # Safety
/// ptr 由 alloc(len) 分配，调用后所有权转移给引擎。
#[no_mangle]
pub unsafe extern "C" fn provide_portrait(id: u16, width: usize, height: usize, ptr: *mut u8, len: usize) -> bool {
    let rgba = take_vec(ptr, len);
    with(|app| app.engine.screen.provide_face(id, width, height, &rgba))
}

/// 读取周目通用记录（结局·宝物图鉴）
/// # Safety
/// 有效的 UTF-8 指针
#[no_mangle]
pub unsafe extern "C" fn set_common(ptr: *const u8, len: usize) {
    let s = str_at(ptr, len);
    with(|app| app.engine.set_common(&s))
}

/// 随机数种子（时间）
#[no_mangle]
pub extern "C" fn seed(v: u32) {
    with(|app| app.engine.entropy = v.max(1))
}

/// 通知可播放视频 / 播放结束
#[no_mangle]
pub extern "C" fn enable_movies() {
    with(|app| app.engine.movies = true)
}

#[no_mangle]
pub extern "C" fn movie_done() {
    with(|app| app.engine.movie_done())
}

/// 打开或关闭全景地图
#[no_mangle]
pub extern "C" fn toggle_minimap() -> i32 {
    with(|app| {
        app.engine.minimap_on = !app.engine.minimap_on;
        app.engine.minimap_on as i32
    })
}

/// 打开或关闭移动范围格子的地形适性百分比显示
#[no_mangle]
pub extern "C" fn set_terrain_pct(on: i32) {
    with(|app| app.engine.terrain_pct_on = on != 0)
}

/// 新游戏默认是否启用功勋模式（只影响新开局；存档自身保存模式）
#[no_mangle]
pub extern "C" fn set_merit_mode_pref(on: i32) {
    with(|app| app.engine.merit_default = on != 0)
}

/// 0 隐藏，1 确认，2 编辑，3 搜索。
#[no_mangle]
pub extern "C" fn trainer_state() -> i32 {
    with(|app| match app.engine.trainer_ui.as_ref() {
        None => 0,
        Some(ui) if ui.confirm => 1,
        Some(ui) if ui.searching => 3,
        Some(_) => 2,
    })
}

#[no_mangle]
pub extern "C" fn trainer_page() -> i32 {
    with(|app| app.engine.trainer_ui.as_ref().map_or(-1, |ui| ui.page as i32))
}

#[no_mangle]
pub extern "C" fn trainer_search_open() {
    with(|app| {
        if let Some(ui) = app.engine.trainer_ui.as_mut().filter(|ui| !ui.confirm) {
            ui.searching = true;
        }
    });
}

/// # Safety
/// ptr 和 len 指向有效的 UTF-8 查询词。
#[no_mangle]
pub unsafe extern "C" fn trainer_search(ptr: *const u8, len: usize) -> *const u8 {
    let query = str_at(ptr, len);
    with(|app| {
        let rows = app.engine.trainer_search(&query);
        app.out = rows.iter().map(|(id, name)| format!("[{id},{}]", jstr(name)))
            .collect::<Vec<_>>().join(",").into_bytes();
        app.out.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn trainer_search_finish(id: i32) {
    with(|app| app.engine.trainer_search_finish(usize::try_from(id).ok()));
}

/// 金手指入口偏好（默认关；仅用于在未修改存档中开放本阵入口，已修改存档始终自动可用）
#[no_mangle]
pub extern "C" fn set_trainer_pref(on: i32) {
    with(|app| app.engine.trainer_pref = on != 0)
}

/// 中途保存：将 JSON 写入 out（无法保存则长度为 0）
#[no_mangle]
pub extern "C" fn quick_save() -> *const u8 {
    with(|app| {
        app.out = app.engine.quick_save().unwrap_or_default().into_bytes();
        app.out.as_ptr()
    })
}

/// 读取中途保存（在标题画面之前）。成功 1
/// # Safety
/// 有效的 UTF-8 指针
#[no_mangle]
pub unsafe extern "C" fn quick_restore(ptr: *const u8, len: usize) -> i32 {
    let s = str_at(ptr, len);
    with(|app| app.engine.quick_restore(&s) as i32)
}

#[no_mangle]
pub extern "C" fn start_loaded() {
    with(|app| app.engine.start_loaded())
}

/// 在同一个 WASM 实例内重置引擎（保留已加载的资料缓存与宿主设置），供游戏内读档使用。
/// 调用方随后 restore/quick_restore 并 start_loaded，无需刷新页面或重新读取资料。
#[no_mangle]
pub extern "C" fn reset_engine() {
    with(|app| {
        let old = &mut app.engine;
        let assets = std::mem::take(&mut old.assets);
        let mut next = Engine::new(assets);
        next.screen.inherit_renderer(&mut old.screen);
        next.entropy = old.entropy;
        next.viewport = old.viewport;
        next.movies = old.movies;
        next.terrain_pct_on = old.terrain_pct_on;
        next.merit_default = old.merit_default;
        next.trainer_pref = old.trainer_pref;
        next.turn_autosave = old.turn_autosave;
        app.engine = next;
        app.out.clear();
    })
}

/// 每回合自动存档开关（1 开 / 0 关）
#[no_mangle]
pub extern "C" fn set_turn_autosave(on: i32) {
    with(|app| app.engine.turn_autosave = on != 0);
}

/// 打开战斗菜单
#[no_mangle]
pub extern "C" fn open_menu() {
    with(|app| app.engine.open_menu())
}

/// 右侧栏按钮可用状态（Web 按当前状态置灰不可用的按钮）
#[no_mangle]
pub extern "C" fn can_save() -> i32 {
    with(|app| app.engine.can_quick_save() as i32)
}

#[no_mangle]
pub extern "C" fn can_menu() -> i32 {
    with(|app| app.engine.can_open_menu() as i32)
}

#[no_mangle]
pub extern "C" fn can_map() -> i32 {
    with(|app| app.engine.can_toggle_map() as i32)
}

#[no_mangle]
pub extern "C" fn can_cancel() -> i32 {
    with(|app| app.engine.can_cancel() as i32)
}

/// 等待台词中（快进）
#[no_mangle]
pub extern "C" fn waiting_text() -> i32 {
    with(|app| app.engine.waiting_text() as i32)
}

/// 名声槽颜色（将 72 字节写入 out）
#[no_mangle]
pub extern "C" fn gauge_colors() -> *const u8 {
    with(|app| {
        app.out = app.engine.gauge_colors();
        app.out.as_ptr()
    })
}

/// 名声（0..100，原作状态栏槽）
#[no_mangle]
pub extern "C" fn fame() -> i32 {
    with(|app| app.engine.fame)
}

/// 把字符串编码为合法 JSON 字符串（Rust Debug 会产出 \u{...}，不是合法 JSON）
fn jstr(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\u{08}' => o.push_str("\\b"),
            '\u{0C}' => o.push_str("\\f"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// 事件（每行一条 JSON）：{"effect":"x"} {"log":"..."}
#[no_mangle]
pub extern "C" fn take_events() -> *const u8 {
    with(|app| {
        let mut lines = Vec::new();
        for s in app.engine.take_sounds() {
            match s {
                Sound::Effect(f) => lines.push(format!("{{\"effect\":{}}}", jstr(&f))),
                Sound::EffectLoop(f) => lines.push(format!("{{\"loop\":{}}}", jstr(&f))),
                Sound::EffectStop => lines.push("{\"loop\":\"\"}".to_string()),
                Sound::Movie(f) => lines.push(format!("{{\"movie\":{}}}", jstr(&f))),
                Sound::Ending(n) => lines.push(format!("{{\"ending\":{n}}}")),
                Sound::Music(n) => lines.push(format!("{{\"music\":{}}}", n.unwrap_or(-1))),
            }
        }
        if let Some(c) = app.engine.common_out.take() {
            lines.push(format!("{{\"common\":{}}}", jstr(&c)));
        }
        if let Some(c) = app.engine.carry_out.take() {
            lines.push(format!("{{\"carry\":{}}}", jstr(&c)));
        }
        if let Some(b) = app.engine.branch_out.take() {
            lines.push(format!("{{\"branch\":{}}}", jstr(&b)));
        }
        if let Some(sv) = app.engine.save_out.take() {
            lines.push(format!("{{\"save\":{}}}", jstr(&sv)));
        }
        if let Some(sv) = app.engine.turn_save_out.take() {
            lines.push(format!("{{\"turn_save\":{}}}", jstr(&sv)));
        }
        if let Some(sv) = app.engine.trainer_backup_out.take() {
            lines.push(format!("{{\"trainer_backup\":{}}}", jstr(&sv)));
        }
        if let Some(e) = &app.engine.error {
            lines.push(format!("{{\"error\":{}}}", jstr(e)));
        }
        for l in app.engine.log.drain(..) {
            lines.push(format!("{{\"log\":{}}}", jstr(&l)));
        }
        app.out = lines.join("\n").into_bytes();
        app.out.as_ptr()
    })
}

/// 将自动存档（出击前的本阵）作为重新整备存档（读取后调用）
/// # Safety
/// 有效的 UTF-8 指针
#[no_mangle]
pub unsafe extern "C" fn set_regroup(ptr: *const u8, len: usize) {
    let s = str_at(ptr, len);
    with(|app| app.engine.set_regroup(&s));
}

/// 周目继续资料（在分歧点存档 restore 后调用）。成功 1
/// # Safety
/// 有效的 UTF-8 指针
#[no_mangle]
pub unsafe extern "C" fn set_carry(ptr: *const u8, len: usize) -> i32 {
    let s = str_at(ptr, len);
    with(|app| app.engine.set_carry(&s) as i32)
}

/// 用存档字符串继续（在标题画面之前调用）。成功 1
/// # Safety
/// 有效的 UTF-8 指针
#[no_mangle]
pub unsafe extern "C" fn restore(ptr: *const u8, len: usize) -> i32 {
    let s = str_at(ptr, len);
    with(|app| app.engine.restore(&s) as i32)
}
