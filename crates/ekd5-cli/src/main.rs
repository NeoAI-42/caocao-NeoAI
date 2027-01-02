//! 开发工具：extract(原版 → data/)、unpack(Ls12 条目 → png/bin)、shots(无头画面保存)
use ekd5::engine::{assets::DirAssets, Engine};
use std::fs;
use std::path::{Path, PathBuf};

mod play;
mod item_test;
mod camp_baseline;
mod agent;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(|s| s.as_str()) {
        Some("extract") if a.len() >= 3 => extract(Path::new(&a[1]), Path::new(&a[2])),
        Some("shots") if a.len() >= 4 => shots(PathBuf::from(&a[1]), PathBuf::from(&a[2]), a[3].parse().unwrap(), a.get(4).and_then(|s| s.parse().ok()).unwrap_or(30)),
        Some("play") if a.len() >= 4 => {
            let max = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(3_000_000);
            if !play::run_play(Path::new(&a[1]), Path::new(&a[2]), &a[3], max) {
                std::process::exit(1);
            }
        }
        Some("play-all") if a.len() >= 3 => {
            let max = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(3_000_000);
            if !play::run_all(Path::new(&a[1]), Path::new(&a[2]), max) {
                std::process::exit(1);
            }
        }
        Some("item-test") if a.len() >= 2 => {
            if !item_test::run_item_tests(Path::new(&a[1]), a.get(2).map(Path::new)) {
                std::process::exit(1);
            }
        }
        Some("camp-baseline") if a.len() >= 3 => {
            if !camp_baseline::run(Path::new(&a[1]), Path::new(&a[2])) {
                std::process::exit(1);
            }
        }
        Some("serve") if a.len() >= 3 => {
            let mut data: Option<PathBuf> = None;
            let mut host = "127.0.0.1".to_string();
            let mut port = 8090u16;
            let mut saves: Option<PathBuf> = None;
            let mut seed = 0u32;
            let mut load: Option<PathBuf> = None;
            let mut guide: Option<PathBuf> = None;
            let mut i = 1;
            while i < a.len() {
                match a[i].as_str() {
                    "--host" => { i += 1; if let Some(v) = a.get(i) { host = v.clone(); } }
                    "--port" => { i += 1; if let Some(v) = a.get(i).and_then(|s| s.parse().ok()) { port = v; } }
                    "--saves" => { i += 1; if let Some(v) = a.get(i) { saves = Some(PathBuf::from(v)); } }
                    "--seed" => { i += 1; if let Some(v) = a.get(i).and_then(|s| s.parse().ok()) { seed = v; } }
                    "--load" => { i += 1; if let Some(v) = a.get(i) { load = Some(PathBuf::from(v)); } }
                    "--guide" => { i += 1; if let Some(v) = a.get(i) { guide = Some(PathBuf::from(v)); } }
                    s if !s.starts_with("--") && data.is_none() => data = Some(PathBuf::from(s)),
                    _ => {}
                }
                i += 1;
            }
            let Some(data) = data else { eprintln!("用法: ekd5 serve <data> [--host 127.0.0.1] [--port 8090] [--saves agent-saves] [--seed N] [--load <存档文件>] [--guide <攻略文件>]"); std::process::exit(2); };
            let saves = saves.unwrap_or_else(|| PathBuf::from("agent-saves"));
            agent::serve(agent::ServeOpts { data, host, port, saves, seed, load, guide });
        }
        _ => eprintln!("用法: ekd5 extract <原版文件夹> <data>\n      ekd5 shots <data> <输出文件夹> <帧数> [间隔]\n      ekd5 play <data> <输出文件夹> <history-high|history-low|fantasy> [最大tick]\n      ekd5 play-all <data> <输出文件夹> [最大tick]\n      ekd5 item-test <data> [报告.json]\n      ekd5 serve <data> [--host 127.0.0.1] [--port 8090] [--saves agent-saves] [--seed N] [--load <存档文件>] [--guide <攻略文件>]"),
    }
}

/// 原版教程(FUN_004354f9) 台词地址：(分组名, [(地址, 说话者)])。0x9D = 相面老者，0 = 曹操，0xFFFF = 选项
const TUTOR: &[(&str, &[(u32, u16)])] = &[
    ("intro", &[(0x496cf0, 0x9d), (0x496d0c, 0)]),
    ("first", &[(0x496d44, 0x9d), (0x496d88, 0x9d)]),
    ("again", &[(0x496de4, 0x9d), (0x496e18, 0x9d), (0x496e50, 0x9d)]),
    ("ask", &[(0x496e94, 0xffff)]),
    ("yes", &[(0x496eb8, 0)]),
    ("no", &[(0x496ee0, 0), (0x496f30, 0x9d)]),
    ("more", &[(0x496cb0, 0x9d), (0x496ccc, 0xffff)]),
    ("s1", &[(0x496ffc, 0x9d), (0x497018, 0x9d), (0x49703c, 0x9d), (0x497094, 0x9d), (0x4970d4, 0x9d), (0x4970f8, 0x9d), (0x497130, 0x9d), (0x49716c, 0x9d), (0x4971b0, 0x9d), (0x4971f8, 0x9d)]),
    ("s2", &[(0x497210, 0x9d), (0x497234, 0x9d), (0x497264, 0x9d), (0x4972a0, 0x9d), (0x4972dc, 0x9d), (0x497320, 0x9d), (0x49735c, 0x9d), (0x497388, 0x9d), (0x4973d8, 0x9d), (0x497428, 0x9d), (0x497470, 0x9d), (0x4974a0, 0x9d), (0x4974fc, 0x9d), (0x497538, 0x9d), (0x497578, 0x9d), (0x4975d8, 0x9d)]),
    ("s3", &[(0x497600, 0x9d), (0x49765c, 0x9d), (0x497690, 0x9d), (0x4976a4, 0x9d), (0x4976f0, 0x9d), (0x497740, 0x9d), (0x497780, 0x9d), (0x4977ac, 0x9d), (0x4977ec, 0x9d), (0x497834, 0x9d), (0x497864, 0x9d), (0x4978a4, 0x9d), (0x4978f8, 0x9d), (0x497920, 0x9d), (0x497948, 0x9d), (0x4979a0, 0x9d), (0x497a08, 0x9d)]),
    ("s4", &[(0x497a2c, 0x9d), (0x497a58, 0x9d), (0x497a7c, 0x9d), (0x497ac8, 0x9d), (0x497b10, 0x9d), (0x497b50, 0x9d), (0x497b64, 0x9d), (0x497b9c, 0x9d), (0x497c00, 0x9d), (0x497c60, 0x9d), (0x497ca4, 0x9d), (0x497cf4, 0x9d), (0x497d38, 0x9d), (0x497d84, 0x9d), (0x497dbc, 0x9d), (0x497df8, 0x9d), (0x497e1c, 0x9d), (0x497e54, 0x9d), (0x497ea8, 0x9d), (0x497efc, 0x9d), (0x497f20, 0x9d), (0x497f68, 0x9d), (0x497fac, 0x9d), (0x497fec, 0x9d), (0x498034, 0x9d)]),
    ("end", &[(0x496f7c, 0), (0x496fa0, 0x9d)]),
    ("ng1", &[(0x498078, 0x9d), (0x4980a4, 0x9d), (0x4980d0, 0x9d), (0x4980fc, 0xffff)]),
    ("ng1y", &[(0x498120, 0), (0x498140, 0x9d)]),
    ("ng1n", &[(0x49815c, 0), (0x498198, 0x9d)]),
    ("ng2", &[(0x4981e4, 0x9d), (0x49821c, 0x9d), (0x498248, 0x9d), (0x498274, 0xffff)]),
    ("ng2y", &[(0x498298, 0), (0x4982b8, 0x9d)]),
    ("ng2n", &[(0x4982d4, 0), (0x498310, 0x9d)]),
    ("ng3", &[(0x49835c, 0x9d), (0x498398, 0x9d), (0x4983c0, 0x9d), (0x4983f0, 0xffff)]),
    ("ng3y", &[(0x49842c, 0), (0x49844c, 0x9d)]),
    ("ng3n", &[(0x498468, 0), (0x4984a4, 0x9d)]),
    ("ngend", &[(0x4984f0, 0x9d)]),
    ("book", &[(0x498534, 0x9d), (0x498564, 0x9d), (0x49859c, 0x9d), (0x4985d8, 0x9d), (0x49860c, 0x9d), (0x498638, 0xffff)]),
    ("booky", &[(0x498660, 0), (0x498674, 0x9d)]),
    ("bookn", &[(0x4986d0, 0), (0x49870c, 0x9d)]),
    ("bye", &[(0x496c90, 0x9d)]),
];

/// 地形名称：从文件位置 0x94120 起 4 字节对齐的 C 字符串 30 个（平地·草原·森林 …）
fn terrain_names(exe: &[u8]) -> String {
    let mut o = 0x94120;
    let mut out = Vec::new();
    while out.len() < 30 && o < exe.len() {
        let e = exe[o..].iter().position(|&b| b == 0).unwrap_or(0);
        if e > 0 {
            out.push(encoding_rs::GBK.decode(&exe[o..o + e]).0.to_string());
        }
        o = (o + e + 1 + 3) & !3;
    }
    out.join("\n")
}

/// 职业名称（原版表 0x496200：u32 地址 × 53）
fn job_names(exe: &[u8]) -> String {
    let u16at = |o: usize| u16::from_le_bytes([exe[o], exe[o + 1]]) as usize;
    let u32at = |o: usize| u32::from_le_bytes([exe[o], exe[o + 1], exe[o + 2], exe[o + 3]]) as usize;
    let pe = u32at(0x3c);
    let (n, opt) = (u16at(pe + 6), u16at(pe + 20));
    let base = u32at(pe + 52);
    let secs: Vec<(usize, usize, usize)> = (0..n).map(|i| {
        let o = pe + 24 + opt + i * 40;
        (u32at(o + 12) + base, u32at(o + 8).max(u32at(o + 16)), u32at(o + 20))
    }).collect();
    let off = |va: usize| secs.iter().find(|&&(v, sz, _)| va >= v && va < v + sz).map(|&(v, _, ro)| ro + va - v);
    let Some(t) = off(0x496200) else { return String::new() };
    (0..53).map(|k| {
        let p = u32at(t + k * 4);
        off(p).map(|o| {
            let e = exe[o..].iter().position(|&b| b == 0).unwrap_or(0);
            encoding_rs::GBK.decode(&exe[o..o + e]).0.to_string()
        }).unwrap_or_default()
    }).collect::<Vec<_>>().join("\n")
}

/// PE 虚拟地址的 C 字符串（EUC-KR → UTF-8，换行表示为 \n 两个字符）
fn tutor_text(exe: &[u8]) -> String {
    let u16at = |o: usize| u16::from_le_bytes([exe[o], exe[o + 1]]) as usize;
    let u32at = |o: usize| u32::from_le_bytes([exe[o], exe[o + 1], exe[o + 2], exe[o + 3]]) as usize;
    let pe = u32at(0x3c);
    let (n, opt) = (u16at(pe + 6), u16at(pe + 20));
    let base = u32at(pe + 52);
    let secs: Vec<(usize, usize, usize)> = (0..n).map(|i| {
        let o = pe + 24 + opt + i * 40;
        (u32at(o + 12) + base, u32at(o + 8).max(u32at(o + 16)), u32at(o + 20))
    }).collect();
    let off = |va: usize| secs.iter().find(|&&(v, sz, _)| va >= v && va < v + sz).map(|&(v, _, ro)| ro + va - v);
    let mut out = String::new();
    for (key, list) in TUTOR {
        for &(va, who) in *list {
            let Some(o) = off(va as usize) else { continue };
            let e = exe[o..].iter().position(|&b| b == 0).unwrap_or(0);
            let (t, _, _) = encoding_rs::GBK.decode(&exe[o..o + e]);
            out.push_str(&format!("{key}|{who}|{}\n", t.replace('\n', "\\n")));
        }
    }
    out
}

/// PE 资源中的位图（8 位 DIB）按编号顺序：(宽, 高, 调色板 RGB 768, 自上而下像素)
fn dll_bitmaps(d: &[u8]) -> Vec<(usize, usize, usize, Vec<u8>, Vec<u8>)> {
    let u16at = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]) as usize;
    let u32at = |o: usize| u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]) as usize;
    let pe = u32at(0x3c);
    let (n, opt) = (u16at(pe + 6), u16at(pe + 20));
    let rsrc = u32at(pe + 24 + 96 + 16);
    let secs: Vec<(usize, usize, usize)> = (0..n).map(|i| {
        let o = pe + 24 + opt + i * 40;
        (u32at(o + 12), u32at(o + 8).max(u32at(o + 16)), u32at(o + 20))
    }).collect();
    let off = |va: usize| secs.iter().find(|&&(v, sz, _)| va >= v && va < v + sz).map(|&(v, _, ro)| ro + va - v);
    let Some(base) = off(rsrc) else { return Vec::new() };
    let mut out = Vec::new();
    // 类型 → 编号 → 语言 → 数据
    let entries = |o: usize| -> Vec<(usize, usize)> { (0..u16at(o + 12) + u16at(o + 14)).map(|k| (u32at(o + 16 + k * 8), u32at(o + 20 + k * 8))).collect() };
    for (ty, t_off) in entries(base) {
        if ty != 2 || t_off & 0x8000_0000 == 0 {
            continue;
        }
        let mut ids = entries(base + (t_off & 0x7fff_ffff));
        ids.sort();
        for (id, i_off) in ids {
            let langs = entries(base + (i_off & 0x7fff_ffff));
            let Some(&(_, l_off)) = langs.first() else { continue };
            let (drva, dsz) = (u32at(base + l_off), u32at(base + l_off + 4));
            let Some(o) = off(drva) else { continue };
            let b = &d[o..o + dsz];
            let (w, h) = (u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize, i32::from_le_bytes([b[8], b[9], b[10], b[11]]));
            let used = u32::from_le_bytes([b[32], b[33], b[34], b[35]]) as usize;
            let nc = if used == 0 { 256 } else { used };
            let mut pal = vec![0u8; 768];
            for c in 0..nc.min(256) {
                let q = &b[40 + c * 4..44 + c * 4];
                pal[c * 3..c * 3 + 3].copy_from_slice(&[q[2], q[1], q[0]]);
            }
            let (ha, stride) = (h.unsigned_abs() as usize, (w + 3) & !3);
            let src = &b[40 + nc * 4..];
            let mut px = vec![0u8; w * ha];
            for y in 0..ha {
                let sy = if h > 0 { ha - 1 - y } else { y };
                if let Some(row) = src.get(sy * stride..sy * stride + w) {
                    px[y * w..y * w + w].copy_from_slice(row);
                }
            }
            out.push((id, w, ha, pal, px));
        }
    }
    out
}

/// 只从原文件夹复制游戏数据文件（大写文件名）+ index.txt
fn extract(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    let mut names = Vec::new();
    for e in fs::read_dir(src).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        let up = n.to_ascii_uppercase();
        let keep = [".E5", ".EEX", ".WAV", ".16P", ".DAT"].iter().any(|x| up.ends_with(x)) && !up.starts_with("SETUP");
        if keep && e.path().is_file() {
            fs::copy(e.path(), dst.join(&up)).unwrap();
            names.push(up);
        }
    }
    // 图标 DLL 的位图 → ICONS.BIN（原版 ItemIcon/MgcIcon/CmdIcon/MapAtr.dll）
    let mut icons = b"ICON".to_vec();
    for dll in ["ITEMICON.DLL", "MGCICON.DLL", "CMDICON.DLL", "MAPATR.DLL"] {
        let bmps = fs::read(src.join(dll)).map(|d| dll_bitmaps(&d)).unwrap_or_default();
        icons.extend((bmps.len() as u16).to_le_bytes());
        for (_, w, h, pal, px) in bmps {
            icons.extend((w as u16).to_le_bytes());
            icons.extend((h as u16).to_le_bytes());
            icons.extend(pal);
            icons.extend(px);
        }
    }
    // 分组 4：本阵按钮（可执行文件位图 0x155 出阵，0x156 出售，0x157 购买，0x158 装备 —— 原版 FUN_0041c2b2）
    let camp: Vec<_> = fs::read(src.join("EKD5.EXE")).map(|d| dll_bitmaps(&d)).unwrap_or_default().into_iter().filter(|b| (0x155..=0x158).contains(&b.0)).collect();
    icons.extend((camp.len() as u16).to_le_bytes());
    for (_, w, h, pal, px) in camp {
        icons.extend((w as u16).to_le_bytes());
        icons.extend((h as u16).to_le_bytes());
        icons.extend(pal);
        icons.extend(px);
    }
    fs::write(dst.join("ICONS.BIN"), icons).unwrap();
    names.push("ICONS.BIN".into());
    // 可执行文件中的教程台词（op10，相面老者）→ TUTOR.TXT
    if let Ok(exe) = fs::read(src.join("EKD5.EXE")) {
        fs::write(dst.join("TUTOR.TXT"), tutor_text(&exe)).unwrap();
        names.push("TUTOR.TXT".into());
        // 职业名称表（原版 0x496200 的字符串地址 53 个）→ JOBS.TXT
        fs::write(dst.join("JOBS.TXT"), job_names(&exe)).unwrap();
        names.push("JOBS.TXT".into());
        // 地形名称 30 个（原版 0x494120 起连续的字符串，4 字节对齐）→ TERRAIN.TXT
        fs::write(dst.join("TERRAIN.TXT"), terrain_names(&exe)).unwrap();
        names.push("TERRAIN.TXT".into());
    }
    names.sort();
    fs::write(dst.join("index.txt"), names.join("\n")).unwrap();
    println!("{} 个文件 → {}", names.len(), dst.display());
}

fn shots(data: PathBuf, out: PathBuf, ticks: u32, every: u32) {
    fs::create_dir_all(&out).unwrap();
    let mut eng = Engine::new(DirAssets::new(data));
    // 试验: EKD5_HIRES=1 —— 清晰文字模式（每张截图同时写出文字列表 tNNNNN.txt，位图中会被擦除）
    eng.screen.hires = std::env::var("EKD5_HIRES").is_ok();
    eng.autoplay = std::env::var("EKD5_AUTOPLAY").is_ok();
    eng.cheat = std::env::var("EKD5_CHEAT").is_ok();
    eng.turn_autosave = std::env::var("EKD5_TURN_AUTOSAVE").is_ok();
    eng.merit_default = std::env::var("EKD5_MERIT").is_ok();
    eng.trainer_pref = std::env::var("EKD5_TRAINER").is_ok_and(|v| v == "1");
    eng.minimap_on = std::env::var("EKD5_MINIMAP").is_ok();
    // 试验: EKD5_VIEWPORT=宽x高 —— 战场扩展视口（窗口更大时显示更多地图）
    if let Some((w, h)) = std::env::var("EKD5_VIEWPORT").ok().and_then(|v| {
        let (a, b) = v.split_once('x')?;
        Some((a.parse::<i32>().ok()?, b.parse::<i32>().ok()?))
    }) {
        eng.set_viewport(w, h);
    }
    if let Some(n) = std::env::var("EKD5_STAGE").ok().and_then(|v| v.parse().ok()) {
        eng.stage = n;
    }
    // 试验: 从存档字符串开始 (EKD5_RESTORE)，每阶段输出存档字符串 (EKD5_SNAP)
    if let Ok(r) = std::env::var("EKD5_RESTORE") {
        eng.restore(&r);
    }
    let snap = std::env::var("EKD5_SNAP").is_ok();
    let mut overlap_seen: std::collections::HashSet<(u32, usize, usize)> = std::collections::HashSet::new();
    let shot_from: u32 = std::env::var("EKD5_SHOT_FROM").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    // 试验: 读取中间存档 (EKD5_QLOAD=文件)，在该帧写入中间存档 (EKD5_QSAVE=帧:文件)
    if let Ok(f) = std::env::var("EKD5_QLOAD") {
        let s = fs::read_to_string(&f).unwrap();
        println!("读取中间存档 {}", eng.quick_restore(&s));
    }
    // 试验: EKD5_CARRY=文件 —— 轮次续玩数据（用 EKD5_RESTORE 打开分歧存档后）
    if let Ok(f) = std::env::var("EKD5_CARRY") {
        println!("续玩数据 {}", eng.set_carry(&fs::read_to_string(f).unwrap_or_default()));
    }
    // 试验: EKD5_REGROUP=文件 —— 用网页启动时传入的自动存档（出阵前本阵）代替整备存档
    if let Ok(f) = std::env::var("EKD5_REGROUP") {
        eng.set_regroup(&fs::read_to_string(f).unwrap_or_default());
    }
    let qsave: Option<(u32, String)> = std::env::var("EKD5_QSAVE").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse().ok()?, b.to_string())) });
    // 试验: 起始标志 (EKD5_FLAGS="0,100")
    for f in std::env::var("EKD5_FLAGS").unwrap_or_default().split(',').filter_map(|v| v.parse::<usize>().ok()) {
        if f < eng.flags.len() {
            eng.flags[f] = true;
        }
    }
    let press: Vec<(u32, u32)> = std::env::var("EKD5_PRESS").unwrap_or_default().split(',').filter_map(|s| {
        let (t, b) = s.split_once(':')?;
        Some((t.parse().ok()?, u32::from_str_radix(b, 16).ok()?))
    }).collect();
    let mut choice_i = 0usize;
    for t in 1..=ticks {
        // 自动: 每 30 帧按一次确认键
        let auto = std::env::var("EKD5_AUTO").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let auto_end = std::env::var("EKD5_AUTO_END").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(u32::MAX);
        // EKD5_AUTO_RESUME=帧: 在 AUTO_END 之后从该帧起再次自动按确认键
        let auto_resume = std::env::var("EKD5_AUTO_RESUME").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(u32::MAX);
        let held = press.iter().filter(|p| p.0 == t).fold(0, |a, p| a | p.1) | if auto > 0 && t % auto == 0 && (t < auto_end || t >= auto_resume) { 0x20 } else { 0 };
        // 点击: EKD5_TAPS="帧:x:y,..."（在该帧按下，下一帧抬起）
        let taps: Vec<(u32, i32, i32)> = std::env::var("EKD5_TAPS").unwrap_or_default().split(',').filter_map(|s| {
            let v: Vec<&str> = s.split(':').collect();
            Some((v.first()?.parse().ok()?, v.get(1)?.parse().ok()?, v.get(2)?.parse().ok()?))
        }).collect();
        let tap = taps.iter().find(|p| p.0 == t || p.0 + 1 == t);
        match tap {
            Some(&(tt, x, y)) => {
                eng.set_input(if tt == t { held | 0x10000 } else { held & !0x10000 }, Some((x, y)), tt == t);
                if tt + 1 == t {
                    // 指针抬手（轻触）——选项/按钮等以松开位置为准
                    eng.set_pointer_events(true, false);
                }
            }
            None => eng.set_input(held, None, false),
        }
        // 查看信息（右键·长按）: EKD5_ALT="帧:x:y,..."
        if let Some(&(_, x, y)) = std::env::var("EKD5_ALT").unwrap_or_default().split(',').filter_map(|s| {
            let v: Vec<&str> = s.split(':').collect();
            Some((v.first()?.parse::<u32>().ok()?, v.get(1)?.parse::<i32>().ok()?, v.get(2)?.parse::<i32>().ok()?))
        }).collect::<Vec<_>>().iter().find(|p| p.0 == t) {
            eng.set_input(held, Some((x, y)), false);
            eng.set_pointer_kind(true, false);
        }
        // 试验: EKD5_GIVE=帧:道具:等级 —— 在该帧向仓库放入道具
        if let Some((gt, gid, glv)) = std::env::var("EKD5_GIVE").ok().and_then(|v| { let x: Vec<u32> = v.split(':').filter_map(|s| s.parse().ok()).collect(); (x.len() == 3).then(|| (x[0], x[1] as u8, x[2] as u8)) }) {
            if gt == t {
                eng.inventory.insert(0, (gid, glv));
            }
        }
        // 试验: EKD5_CHOICE=n,n,… —— 每次出现选项时依次选择该编号（从 1 起）
        if let Ok(v) = std::env::var("EKD5_CHOICE") {
            let picks: Vec<i32> = v.split(',').filter_map(|x| x.parse().ok()).collect();
            if let Some(&n) = picks.get(choice_i) {
                if eng.force_choice(n) {
                    println!("[{t:6}] 选择 {n}");
                    choice_i += 1;
                }
            }
        }
        // 试验: EKD5_ACTORS=帧 —— 剧情场景人物（编号、坐标、屏幕位置）
        if std::env::var("EKD5_ACTORS").ok().and_then(|v| v.parse::<u32>().ok()) == Some(t) {
            if let ekd5::engine::Scene::Story(st) = &eng.scene {
                for a in &st.actors {
                    println!("人物 {} @({},{}) 屏幕 {:?} 图像 {}", a.id, a.x, a.y, st.screen_pos(a.x, a.y), a.sprite);
                }
                println!("滚动 {:?}", st.scroll);
            }
        }
        // 试验: EKD5_LIMIT=回合 —— 将战斗回合限制设为该值（测试超过回合限制撤退）
        if let Some(n) = std::env::var("EKD5_LIMIT").ok().and_then(|v| v.parse::<i32>().ok()) {
            if let ekd5::engine::Scene::Battle(b) = &mut eng.scene {
                if b.started && b.turn_limit > n {
                    b.turn_limit = n;
                }
            }
        }
        // 试验: EKD5_CAST="帧:计策" —— 在该帧第一个曹操军部队对最近的敌人使用该计策（检查演出）
        if let Some((ct, sid)) = std::env::var("EKD5_CAST").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse::<u32>().ok()?, b.parse::<u8>().ok()?)) }) {
            if ct == t {
                if let ekd5::engine::Scene::Battle(b) = &mut eng.scene {
                    use ekd5::engine::battle::Side;
                    let u = b.units.iter().position(|u| u.visible && u.hp > 0 && u.side == Side::Player);
                    if let Some(u) = u {
                        let (x, y) = (b.units[u].x, b.units[u].y);
                        let e = b.units.iter().filter(|e| e.visible && e.hp > 0 && e.side == Side::Enemy).min_by_key(|e| (e.x - x).abs() + (e.y - y).abs()).map(|e| (e.x, e.y));
                        let ally = matches!(sid, 39..=57 | 61..=63 | 67);
                        let cell = if ally { Some((x, y)) } else { e };
                        if let Some(cell) = cell {
                            b.units[u].mp = 999;
                            println!("计策试验: 部队 {u} 计策 {sid} → {cell:?}");
                            b.phase = ekd5::engine::battle::Phase::Cast { unit: u, sid, cell, t: 0 };
                        }
                    }
                }
            }
        }
        // 试验: EKD5_CAMPINFO="帧:道具" —— 该帧之后首次打开本阵时停止自动推进并显示道具信息窗口
        if let Some((ct, id)) = std::env::var("EKD5_CAMPINFO").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse::<u32>().ok()?, b.parse::<u8>().ok()?)) }) {
            if t >= ct && eng.autoplay {
                if let Some(c) = eng.camp.as_mut() {
                    c.info = Some((id, 1, Some(0)));
                    eng.autoplay = false;
                    println!("[{t:>6}] 本阵道具信息试验 {id}");
                }
            }
        }
        // 试验: EKD5_UNLOCK=帧 —— 该帧之后首次打开本阵时停止自动推进并执行菜单"宝物解锁"
        if let Some(ut) = std::env::var("EKD5_UNLOCK").ok().and_then(|v| v.parse::<u32>().ok()) {
            if t >= ut && eng.autoplay && !eng.waiting_text() && eng.camp.as_ref().is_some_and(|c| matches!(c.view, ekd5::engine::camp::CampView::Field | ekd5::engine::camp::CampView::Menu(_))) {
                if let Some(mut c) = eng.camp.take() {
                    let ok = eng.camp_unlock(&mut c);
                    eng.camp = Some(c);
                    if ok {
                        eng.autoplay = false;
                        println!("[{t:>6}] 宝物解锁试验");
                    }
                }
            }
            // 若指定 EKD5_UNLOCK_GO，则在领取后本阵再次空闲时继续自动推进（用于比较敌方等级）
            if std::env::var("EKD5_UNLOCK_GO").is_ok() && !eng.autoplay && eng.hard && !eng.waiting_text() && eng.camp.as_ref().is_some_and(|c| matches!(c.view, ekd5::engine::camp::CampView::Field)) {
                eng.autoplay = true;
            }
        }
        // 试验: EKD5_INFO="帧:标签" —— 在该帧显示第一个曹操军部队的武将信息窗口（标签 0 能力 1 装备 2 计策 3 列传 4 部队特性，9 = 查看说明）
        if let Some((it, tab)) = std::env::var("EKD5_INFO").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse::<u32>().ok()?, b.parse::<u8>().ok()?)) }) {
            if it == t {
                let list: Vec<ekd5::engine::info::Who> = match &eng.scene {
                    ekd5::engine::Scene::Battle(b) => (0..b.units.len()).filter(|&i| b.units[i].visible && b.units[i].hp > 0 && b.units[i].side == ekd5::engine::battle::Side::Player).map(ekd5::engine::info::Who::Unit).collect(),
                    _ => eng.roster.iter().map(|&p| ekd5::engine::info::Who::Person(p)).collect(),
                };
                if tab != 9 {
                    eng.hints |= 2;
                }
                eng.open_info(list, 0);
                if let Some(ui) = eng.info_ui.as_mut() {
                    ui.tab = tab.min(4);
                    ui.strat_sel = Some(0);
                }
                println!("[{t:>6}] 武将信息试验 标签 {tab}");
            }
        }
        // 试验: EKD5_UNITS=帧 —— 在该帧列出战斗部队（阵营·人物·位置·可见）
        if std::env::var("EKD5_UNITS").ok().and_then(|v| v.parse::<u32>().ok()) == Some(t) {
            if let ekd5::engine::Scene::Battle(b) = &eng.scene {
                println!("[{t:>6}] 部队 {} 已开始 {} 镜头 {:?}", b.units.len(), b.started, b.cam);
                for (i, u) in b.units.iter().enumerate() {
                    println!("    {i} {:?} 人物 {} @{},{} 可见 {} hp {}", u.side, u.person, u.x, u.y, u.visible, u.hp);
                }
            }
        }
        // 试验: EKD5_REWARD=1 —— 每场战斗第一回合打印"战斗奖励"窗口的各行（流程不变）。=阶段编号则在该战斗打开窗口并停止自动推进
        if std::env::var("EKD5_REWARD").is_ok() {
            static SEEN: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
            let st = eng.stage as u32;
            let fresh = matches!(&eng.scene, ekd5::engine::Scene::Battle(b) if b.started && b.turn == 1) && !SEEN.lock().unwrap().contains(&st);
            if fresh {
                SEEN.lock().unwrap().push(st);
                if let Some(p) = eng.reward_view() {
                    if let ekd5::engine::battle::Phase::Sys { list, .. } = &p {
                        println!("[{t:>6}] 战斗奖励 (阶段 {st})");
                        for r in &list.rows {
                            println!("    {} {}", r.0, r.1);
                        }
                    }
                }
            }
            // 若为该阶段，则在曹操军回合时打开窗口并停止
            if std::env::var("EKD5_REWARD").ok().and_then(|v| v.parse::<u32>().ok()) == Some(st) && eng.autoplay {
                let mine = matches!(&eng.scene, ekd5::engine::Scene::Battle(b) if matches!(b.phase, ekd5::engine::battle::Phase::Ai { side: ekd5::engine::battle::Side::Player, idx: 0, stage: 0 } | ekd5::engine::battle::Phase::PlayerIdle));
                if mine && !eng.vm.as_ref().is_some_and(|v| v.running) {
                    if let Some(p) = eng.reward_view() {
                        eng.autoplay = false;
                        if let ekd5::engine::Scene::Battle(b) = &mut eng.scene {
                            b.phase = p;
                        }
                        println!("[{t:>6}] 战斗奖励窗口已打开");
                    }
                }
            }
        }
        // 试验: EKD5_MISSED=帧 —— 该帧之后首次打开本阵时停止自动推进并显示漏掉的宝物列表
        if let Some(mt) = std::env::var("EKD5_MISSED").ok().and_then(|v| v.parse::<u32>().ok()) {
            if t >= mt && eng.autoplay && !eng.waiting_text() && eng.camp.as_ref().is_some_and(|c| matches!(c.view, ekd5::engine::camp::CampView::Field | ekd5::engine::camp::CampView::Menu(_))) {
                eng.autoplay = false;
                eng.open_missed();
                println!("[{t:>6}] 漏掉的宝物试验 (阶段 {})", eng.stage);
            }
        }
        // 试验: EKD5_EQUIP=帧 —— 该帧之后首次打开本阵时停止自动推进并显示装备画面（含首次指引）
        if let Some(et) = std::env::var("EKD5_EQUIP").ok().and_then(|v| v.parse::<u32>().ok()) {
            if t >= et && eng.autoplay && eng.camp.is_some() {
                eng.autoplay = false;
                eng.open_equip();
                println!("[{t:>6}] 装备画面试验");
            }
        }
        // 试验: EKD5_PEEK=帧 —— 在该帧查看画面中央最近的敌人的移动范围
        if std::env::var("EKD5_PEEK").ok().and_then(|v| v.parse::<u32>().ok()) == Some(t) {
            if let ekd5::engine::Scene::Battle(b) = &mut eng.scene {
                let (cx, cy) = ((b.cam.0 + 320) / 48, (b.cam.1 + 240) / 48);
                let e = (0..b.units.len()).filter(|&i| b.units[i].visible && b.units[i].hp > 0 && b.units[i].side == ekd5::engine::battle::Side::Enemy).min_by_key(|&i| (b.units[i].x - cx).abs() + (b.units[i].y - cy).abs());
                if let Some(u) = e {
                    let cells = b.reachable(u);
                    b.phase = ekd5::engine::battle::Phase::Peek { unit: u, cells };
                    println!("[{t:>6}] 查看移动范围试验 部队 {u}");
                }
            }
        }
        // 试验: EKD5_FAME="帧:值" —— 在该帧将史实计量条设为该值（幻想分支试验）
        if let Some((ft, v)) = std::env::var("EKD5_FAME").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse::<u32>().ok()?, b.parse::<i32>().ok()?)) }) {
            if ft == t {
                eng.fame = v;
            }
        }
        // 试验: EKD5_REACH=帧 —— 在该帧对每个曹操军部队输出可到达格数与周围地形
        if std::env::var("EKD5_REACH").ok().and_then(|v| v.parse::<u32>().ok()) == Some(t) {
            if let ekd5::engine::Scene::Battle(b) = &eng.scene {
                for u in 0..b.units.len() {
                    if b.units[u].side == ekd5::engine::battle::Side::Player && b.units[u].visible {
                        let (x, y) = (b.units[u].x, b.units[u].y);
                        let around: Vec<String> = [(0, -1), (1, 0), (0, 1), (-1, 0)].iter().map(|d| format!("{:#x}", b.terrain.get(((y + d.1) * b.cols + x + d.0) as usize).copied().unwrap_or(0xFF))).collect();
                        println!("[{t}] 部队 {u} 人物 {} @{x},{y} 可达格 {} 周围地形 {:?} acted {} st {}", b.units[u].person, b.reachable(u).len(), around, b.units[u].acted, b.units[u].status);
                    }
                }
            }
        }
        // 印绶晋升试验: 帧:使用印绶的等级 —— 对第一个曹操军部队以该等级使用印绶
        if let Some((pt, lv)) = std::env::var("EKD5_PROMOTE").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse::<u32>().ok()?, b.parse::<u8>().ok()?)) }) {
            if t == pt {
                if let ekd5::engine::Scene::Battle(b) = &mut eng.scene {
                    let u = (0..b.units.len()).find(|&i| b.units[i].side == ekd5::engine::battle::Side::Player && b.units[i].visible && b.units[i].hp > 0 && b.units[i].job % 3 != 2 && b.units[i].job < 0x27 && b.units[i].x * 48 >= b.cam.0 && b.units[i].x * 48 < b.cam.0 + 590 && b.units[i].y * 48 >= b.cam.1 && b.units[i].y * 48 < b.cam.1 + 280);
                    if let Some(u) = u {
                        println!("[{t:>6}] 晋升试验 人物 {} ({}, {}) 兵种 {}", b.units[u].person, b.units[u].x, b.units[u].y, b.units[u].job);
                        b.units[u].off.level = lv;
                        b.units[u].level = lv as i32;
                        b.inventory.push((0x61, 1));
                        let inv = b.inventory.len() - 1;
                        b.phase = ekd5::engine::battle::Phase::ToolUse { unit: u, target: u, inv, t: 0 };
                    }
                }
            }
        }
        // 试验: EKD5_CAMTOP=帧 —— 在该帧将镜头移到地图最上行（检查是否被顶部条遮挡）
        if std::env::var("EKD5_CAMTOP").ok().and_then(|v| v.parse::<u32>().ok()) == Some(t) {
            if let ekd5::engine::Scene::Battle(b) = &mut eng.scene {
                let x = b.cam.0 / 48 + 6;
                b.focus(x, 0);
            }
        }
        // 试验: EKD5_OVERLAP=1 —— 可见部队重叠在同一格时（非移动中）首次各提示一次
        if std::env::var("EKD5_OVERLAP").is_ok() {
            if let ekd5::engine::Scene::Battle(b) = &eng.scene {
                let idle = matches!(b.phase, ekd5::engine::battle::Phase::PlayerIdle | ekd5::engine::battle::Phase::TurnBanner { .. });
                let live: Vec<usize> = (0..b.units.len()).filter(|&i| b.units[i].visible && (idle || b.units[i].path.is_empty()) && b.units[i].leave.is_none()).collect();
                for (k, &i) in live.iter().enumerate() {
                    for &j in &live[k + 1..] {
                        let vis = |k: usize| ((b.units[k].px / 48.0).round() as i32, (b.units[k].py / 48.0).round() as i32);
                        if (b.units[i].x, b.units[i].y) == (b.units[j].x, b.units[j].y) || vis(i) == vis(j) {
                            let key = (eng.stage, b.units[i].person, b.units[j].person);
                            if overlap_seen.insert(key) {
                                println!("[{t:>6}] 重叠 阶段 {} 回合 {} {:?}{}@{},{} 图像{:?} · {:?}{}@{},{} 图像{:?}", eng.stage, b.turn, b.units[i].side, b.units[i].person, b.units[i].x, b.units[i].y, vis(i), b.units[j].side, b.units[j].person, b.units[j].x, b.units[j].y, vis(j));
                            }
                        }
                    }
                }
            }
        }
        // 试验: EKD5_AIM="帧:计策" —— 在该帧第一个曹操军部队选择该计策目标，在最近敌人格显示范围
        if let Some((at, sid)) = std::env::var("EKD5_AIM").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse::<u32>().ok()?, b.parse::<u8>().ok()?)) }) {
            if at == t {
                if let ekd5::engine::Scene::Battle(b) = &mut eng.scene {
                    use ekd5::engine::battle::{Phase, Side};
                    if let Some(u) = b.units.iter().position(|u| u.visible && u.hp > 0 && u.side == Side::Player) {
                        let (x, y) = (b.units[u].x, b.units[u].y);
                        let e = b.units.iter().filter(|e| e.visible && e.hp > 0 && e.side == Side::Enemy).min_by_key(|e| (e.x - x).abs() + (e.y - y).abs()).map(|e| (e.x, e.y));
                        let cells = b.strat_cells(u, sid);
                        b.strat_aim = e;
                        if let Some(c) = e { b.focus(c.0, c.1); }
                        b.phase = Phase::StratTarget { unit: u, from: (x, y), sid, cells };
                    }
                }
            }
        }
        // 试验: EKD5_TOOL=帧 —— 在该帧第一个曹操军部队对自己使用第一个消耗品（工具使用演出）
        if std::env::var("EKD5_TOOL").ok().and_then(|v| v.parse::<u32>().ok()) == Some(t) {
            let items = eng.items.clone();
            if let ekd5::engine::Scene::Battle(b) = &mut eng.scene {
                let u = b.units.iter().position(|u| u.visible && u.hp > 0 && u.side == ekd5::engine::battle::Side::Player);
                if !b.inventory.iter().any(|&(id, _)| items.get(id as usize * 25 + 17).is_some_and(|&t| t >= 0x3F)) {
                    b.inventory.push((87, 1));
                }
                let inv = b.inventory.iter().position(|&(id, _)| items.get(id as usize * 25 + 17).is_some_and(|&t| t >= 0x3F));
                if let (Some(u), Some(inv)) = (u, inv) {
                    b.units[u].hp = (b.units[u].hp / 2).max(1);
                    let (x, y) = (b.units[u].x, b.units[u].y);
                    b.focus(x, y);
                    println!("道具试验: 部队 {u} 物品 {inv}");
                    b.phase = ekd5::engine::battle::Phase::ToolUse { unit: u, target: u, inv, t: 0 };
                }
            }
        }
        // 试验: EKD5_FX="帧:演出编号" —— 在该帧于画面中央播放演出
        if let Some((ft, id)) = std::env::var("EKD5_FX").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse::<u32>().ok()?, b.parse::<u8>().ok()?)) }) {
            if let ekd5::engine::Scene::Battle(b) = &mut eng.scene {
                if ft == t {
                    b.fx_req = Some((id, vec![(b.cam.0 + 320, b.cam.1 + 240)]));
                } else if t > ft && b.fx.as_mut().is_some_and(|f| f.advance()) {
                    b.fx = None;
                }
            }
        }
        // 试验: EKD5_AUTOPLAY_FROM=帧 —— 从该帧起自动推进（本阵按人类方式处理后再继续）
        if std::env::var("EKD5_AUTOPLAY_FROM").ok().and_then(|v| v.parse::<u32>().ok()) == Some(t) {
            eng.autoplay = true;
        }
        if let Some(e) = std::env::var("EKD5_AUTOPLAY_END").ok().and_then(|v| v.parse::<u32>().ok()) {
            if t == e {
                eng.autoplay = false;
            }
        }
        // 试验: EKD5_FORCE=帧:块（从该帧起无条件执行第 1 节的该事件块）
        if let Some((ft, fb)) = std::env::var("EKD5_FORCE").ok().and_then(|v| { let (a, b) = v.split_once(':')?; Some((a.parse::<u32>().ok()?, b.parse::<usize>().ok()?)) }) {
            if t == ft {
                eng.force_block = Some(fb);
            }
        }
        eng.tick();
        if let Some(q) = eng.turn_save_out.take() {
            println!("[{t:>6}] 回合自动存档 {}字节", q.len());
        }
        if let Some((qt, qf)) = &qsave {
            if t >= *qt && !Path::new(qf).exists() {
                if let Some(s) = eng.quick_save() {
                    fs::write(qf, s).unwrap();
                    println!("[{t:>6}] 中间存档 → {qf}");
                }
            }
        }
        if let Some(c) = eng.carry_out.take() {
            if snap {
                println!("[{t:>6}] CARRY {c}");
            }
        }
        if let Some(b) = eng.branch_out.take() {
            if snap {
                println!("[{t:>6}] BRANCH {b}");
            }
        }
        if let Some(sv) = eng.save_out.take() {
            if snap && !sv.is_empty() {
                println!("[{t:>6}] SNAP {sv}");
            }
        }
        for l in eng.log.drain(..) {
            println!("[{t:>6}] {l}");
        }
        if let Some(e) = &eng.error {
            println!("[{t:>6}] 错误 {e}");
            let rgba = eng.render().to_vec();
            write_png(&out.join(format!("t{t:05}.png")), 640, 480, &rgba);
            break;
        }
        // 试验: EKD5_SHOT_FROM=帧 —— 仅从该帧起截图
        if t % every == 0 && t >= shot_from {
            let rgba = eng.render().to_vec();
            let (w, h) = (eng.screen.w, eng.screen.h);
            write_png(&out.join(format!("t{t:05}.png")), w, h, &rgba);
            if eng.screen.hires {
                let _ = fs::write(out.join(format!("t{t:05}.txt")), &eng.screen.text_out);
                let _ = fs::write(out.join(format!("t{t:05}.big")), &eng.screen.big_out);
            }
        }
    }
}

fn write_png(path: &Path, w: usize, h: usize, rgba: &[u8]) {
    let f = fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(rgba).unwrap();
}
