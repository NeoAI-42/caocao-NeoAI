//! AI 玩家接口：把游戏当作「屏幕 + 输入」的本地 HTTP 服务。
//! 只暴露人能看到的东西（画面截图 + 画面上可见的文字）和人能做的操作（触摸/鼠标/键盘/系统按钮）。
//! 不读取、不输出任何隐藏状态（关卡编号、敌军数据、旗标、脚本变量等）。
//!
//! 用法：ekd5 serve <data> [--host 127.0.0.1] [--port 8090] [--saves agent-saves] [--seed N] [--load <存档文件>]

use ekd5::engine::assets::DirAssets;
use ekd5::engine::{key, Engine};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_micros(33_333);
const LONG_PRESS_MS: u64 = 450;
const SPEEDS: [f32; 8] = [1.0, 1.5, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0];

pub struct ServeOpts {
    pub data: PathBuf,
    pub host: String,
    pub port: u16,
    pub saves: PathBuf,
    pub seed: u32,
    pub load: Option<PathBuf>,
    pub guide: Option<PathBuf>,
}

struct HttpReq {
    method: String,
    path: String,
    query: String,
    body: Vec<u8>,
}

struct Reply {
    status: u16,
    ctype: &'static str,
    body: Vec<u8>,
}

enum Cmd {
    Http { req: HttpReq, resp: Sender<Reply> },
}

fn reply(status: u16, ctype: &'static str, body: Vec<u8>) -> Reply {
    Reply { status, ctype, body }
}

fn json_reply(v: Value) -> Reply {
    reply(200, "application/json; charset=utf-8", serde_json::to_vec(&v).unwrap_or_default())
}

fn err_reply(status: u16, msg: &str) -> Reply {
    reply(status, "application/json; charset=utf-8", serde_json::to_vec(&json!({ "ok": false, "error": msg })).unwrap_or_default())
}

fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn read_http(stream: &mut TcpStream) -> Option<HttpReq> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut head_end = None;
    while head_end.is_none() {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 { return None; }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > 1 << 20 { return None; }
        head_end = find_sub(&buf, b"\r\n\r\n");
    }
    let he = head_end?;
    let head = String::from_utf8_lossy(&buf[..he]).to_string();
    let mut lines = head.split("\r\n");
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };
    let mut clen = 0usize;
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") { clen = v.trim().parse().unwrap_or(0); }
        }
    }
    if clen > 8 << 20 { return None; }
    let mut body = buf[he + 4..].to_vec();
    while body.len() < clen {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 { break; }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(clen);
    Some(HttpReq { method, path, query, body })
}

fn write_reply(stream: &mut TcpStream, r: Reply) {
    let reason = match r.status { 200 => "OK", 204 => "No Content", 400 => "Bad Request", 404 => "Not Found", 409 => "Conflict", _ => "Error" };
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\n\r\n",
        r.status, reason, r.ctype, r.body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&r.body);
    let _ = stream.flush();
}

fn handle_conn(mut stream: TcpStream, tx: Sender<Cmd>) {
    let Some(req) = read_http(&mut stream) else { return };
    if req.method == "OPTIONS" {
        write_reply(&mut stream, reply(204, "text/plain", Vec::new()));
        return;
    }
    let (rtx, rrx) = mpsc::channel();
    if tx.send(Cmd::Http { req, resp: rtx }).is_err() { return; }
    if let Ok(r) = rrx.recv_timeout(Duration::from_secs(30)) { write_reply(&mut stream, r); }
}

/// 画面上可见的一行文字（由引擎导出的可见字形拼接）
#[derive(Clone, Copy)]
struct Glyph {
    // (小结构，按值复制即可)
    x: i32,
    y: i32,
    w: i32,
    ch: char,
}

fn extract_lines(text_out: &[u8]) -> Vec<Value> {
    let mut glyphs: Vec<Glyph> = Vec::new();
    for r in text_out.chunks_exact(16) {
        let x = i16::from_le_bytes([r[0], r[1]]) as i32;
        let y = i16::from_le_bytes([r[2], r[3]]) as i32;
        let w = r[4] as i32;
        let Some(ch) = char::from_u32(u32::from_le_bytes([r[12], r[13], r[14], r[15]])) else { continue };
        glyphs.push(Glyph { x, y, w, ch });
    }
    glyphs.sort_by(|a, b| a.y.cmp(&b.y).then(a.x.cmp(&b.x)));
    let mut rows: Vec<(i32, Vec<Glyph>)> = Vec::new();
    for g in glyphs {
        let mut placed = false;
        if let Some((ry, list)) = rows.last_mut() {
            if (g.y - *ry).abs() <= 4 {
                list.push(g);
                placed = true;
            }
        }
        if !placed {
            let y = g.y;
            rows.push((y, vec![g]));
        }
    }
    let mut out: Vec<Value> = Vec::new();
    for (ry, mut list) in rows {
        list.sort_by(|a, b| a.x.cmp(&b.x));
        let mut runs: Vec<(i32, String)> = Vec::new();
        let mut cur_x = list[0].x;
        let mut text = String::new();
        let mut prev_end: Option<i32> = None;
        for g in &list {
            if let Some(end) = prev_end {
                let gap = g.x - end;
                if gap > 24 {
                    runs.push((cur_x, text.clone()));
                    text.clear();
                    cur_x = g.x;
                } else if gap >= 4 {
                    text.push(' ');
                }
            }
            text.push(g.ch);
            prev_end = Some(g.x + g.w.max(1));
        }
        if !text.trim().is_empty() { runs.push((cur_x, text)); }
        for (x, t) in runs {
            out.push(json!({ "x": x, "y": ry, "text": t }));
        }
    }
    out
}

fn extract_big(big_out: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for ln in big_out.lines() {
        let f: Vec<&str> = ln.split('\t').collect();
        if f.len() < 7 { continue; }
        let x: i32 = f[0].parse().unwrap_or(0);
        let y: i32 = f[1].parse().unwrap_or(0);
        out.push(json!({ "x": x, "y": y, "text": f[6] }));
    }
    out
}

struct Frame {
    tick: u32,
    w: usize,
    h: usize,
    text_out: Vec<u8>,
    big_out: String,
}

struct KeyHold {
    action: String,
    bit: u32,
    repeat: bool,
    next_repeat: Option<Instant>,
}

struct DragAnim {
    from: (i32, i32),
    to: (i32, i32),
    start: Instant,
    dur: Duration,
}

/// 与 web/ekd5.js 相同的输入状态机：触摸/鼠标/键盘/长按/拖动/滚轮/倍速/自动推进对话
struct Controller {
    held: u32,
    pulse: u32,
    pulse_ticks: u32,
    key_pulse: u32,
    key_pulse_ticks: u32,
    mouse: Option<(i32, i32)>,
    hover: bool,
    click: bool,
    alt: bool,
    ptr_down: u32,
    pointer_active: bool,
    pointer_moved: bool,
    pointer_long: bool,
    down: (i32, i32),
    tap_pending: bool,
    cancel_pending: bool,
    clear_mouse: bool,
    long_deadline: Option<Instant>,
    release_at: Option<Instant>,
    drag: Option<DragAnim>,
    keys: Vec<KeyHold>,
    key_releases: Vec<(Instant, String)>,
    speed: f32,
    auto_dialog: String,
    auto_next: Instant,
    auto_waiting: bool,
    skip_held: bool,
    skip_next: Instant,
    wheel_acc: f64,
    wheel_steps: i32,
    wheel_gap: bool,
}

impl Controller {
    fn new(now: Instant) -> Self {
        Self {
            held: 0, pulse: 0, pulse_ticks: 0, key_pulse: 0, key_pulse_ticks: 0,
            mouse: None, hover: false, click: false, alt: false, ptr_down: 0,
            pointer_active: false, pointer_moved: false, pointer_long: false, down: (0, 0),
            tap_pending: false, cancel_pending: false, clear_mouse: false,
            long_deadline: None, release_at: None, drag: None,
            keys: Vec::new(), key_releases: Vec::new(),
            speed: 1.0, auto_dialog: "game".to_string(), auto_next: now, auto_waiting: false,
            skip_held: false, skip_next: now,
            wheel_acc: 0.0, wheel_steps: 0, wheel_gap: false,
        }
    }

    fn release_inputs(&mut self) {
        self.held = 0; self.click = false; self.ptr_down = 0; self.pulse = 0; self.pulse_ticks = 0;
        self.key_pulse = 0; self.key_pulse_ticks = 0; self.tap_pending = false;
        self.cancel_pending = self.cancel_pending || self.pointer_active;
        self.alt = false; self.pointer_active = false; self.long_deadline = None; self.release_at = None;
        self.drag = None; self.keys.clear(); self.key_releases.clear(); self.skip_held = false;
    }

    fn auto_interval(&self) -> Duration {
        let f = if self.auto_dialog == "game" { self.speed } else { self.auto_dialog.parse::<f32>().unwrap_or(1.0) };
        let ms = 1500.0 / f.max(0.5);
        Duration::from_secs_f64((ms as f64) / 1000.0)
    }

    fn pointer_press(&mut self, eng: &mut Engine<DirAssets>, x: i32, y: i32, now: Instant, hold: Duration) {
        self.mouse = Some((x, y));
        self.hover = false;
        self.cancel_pending = false;
        self.pointer_active = true;
        self.pointer_moved = false;
        self.pointer_long = false;
        self.down = (x, y);
        self.ptr_down = key::DRAG;
        self.click = true;
        self.long_deadline = Some(now + Duration::from_millis(LONG_PRESS_MS));
        self.release_at = Some(now + hold);
        self.drag = None;
        eng.drag_begin(x, y);
    }

    fn pointer_up(&mut self) {
        if self.pointer_active {
            if !self.pointer_moved && !self.pointer_long && !self.cancel_pending { self.tap_pending = true; }
            self.pointer_active = false;
        }
        self.ptr_down = 0;
        self.long_deadline = None;
        self.release_at = None;
    }

    fn key_down(&mut self, eng: &mut Engine<DirAssets>, action: &str, now: Instant) -> Result<(), String> {
        if let Some((bit, repeat)) = key_bit(action) {
            // 与网页一致：键盘操作接管时清掉指针悬停位置（否则菜单的确认键会被判为鼠标操作）
            if self.ptr_down == 0 { self.mouse = None; self.hover = false; self.clear_mouse = false; }
            self.key_pulse |= bit;
            self.key_pulse_ticks = self.key_pulse_ticks.max(2);
            if !self.keys.iter().any(|k| k.action == action) {
                if repeat {
                    self.keys.push(KeyHold { action: action.to_string(), bit, repeat: true, next_repeat: Some(now + Duration::from_millis(330)) });
                } else {
                    self.held |= bit;
                    self.keys.push(KeyHold { action: action.to_string(), bit, repeat: false, next_repeat: None });
                }
            }
            return Ok(());
        }
        match action {
            "menu" => { if eng.can_open_menu() { eng.open_menu(); } }
            "map" => { if eng.can_toggle_map() { eng.minimap_on = !eng.minimap_on; } }
            "speed" => {
                let i = SPEEDS.iter().position(|s| (*s - self.speed).abs() < 0.01).unwrap_or(0);
                self.speed = SPEEDS[(i + 1) % SPEEDS.len()];
                self.auto_waiting = false;
                self.auto_next = now;
            }
            "skip" => { self.skip_held = true; self.skip_next = now; }
            "save" | "load" | "settings" => {
                return Err(format!("系统热键 {action} 对应网页弹窗；接口里请用 /api/save、/api/load、/api/settings"));
            }
            _ => return Err(format!("未知按键动作: {action}")),
        }
        Ok(())
    }

    fn key_up(&mut self, action: &str) {
        if let Some((bit, repeat)) = key_bit(action) {
            self.keys.retain(|k| k.action != action);
            if !repeat { self.held &= !bit; }
        } else if action == "skip" {
            self.skip_held = false;
        }
    }

    fn step(&mut self, eng: &mut Engine<DirAssets>, now: Instant) {
        // 按键定时的自动抬起
        let mut due_actions: Vec<String> = Vec::new();
        self.key_releases.retain(|(t, a)| { if *t <= now { due_actions.push(a.clone()); false } else { true } });
        for a in due_actions { self.key_up(&a); }
        // 按住方向键的自动重复（330ms 延迟，之后每 100ms 一次）
        let mut repeat_bits = 0u32;
        for k in self.keys.iter_mut() {
            if let Some(nr) = k.next_repeat {
                if now >= nr {
                    repeat_bits |= k.bit;
                    k.next_repeat = Some(nr + Duration::from_millis(100));
                }
            }
        }
        self.key_pulse |= repeat_bits;
        if repeat_bits != 0 { self.key_pulse_ticks = self.key_pulse_ticks.max(2); }
        // 本 tick 的按下脉冲（先取值再递减，与网页主循环一致）
        let pulse_bits = (if self.pulse_ticks > 0 { self.pulse } else { 0 })
            | (if self.key_pulse_ticks > 0 { self.key_pulse } else { 0 });
        if self.pulse_ticks > 0 { self.pulse_ticks -= 1; }
        if self.key_pulse_ticks > 0 {
            self.key_pulse_ticks -= 1;
            if self.key_pulse_ticks == 0 { self.key_pulse = 0; }
        }
        // 长按 0.45 秒 = 查看信息（右键同样效果）
        if let Some(dl) = self.long_deadline {
            if now >= dl && self.pointer_active && !self.pointer_moved && !self.pointer_long {
                self.alt = true;
                self.pointer_long = true;
            }
        }
        // 拖动动画（每 tick 更新一次坐标并即时平移战场）
        let mut drag_pos: Option<(i32, i32)> = None;
        let mut drag_end = false;
        if let Some(d) = &self.drag {
            let probe = ((now.saturating_duration_since(d.start)).as_secs_f64() / d.dur.as_secs_f64().max(0.001)).clamp(0.0, 1.0);
            let x = (d.from.0 as f64 + (d.to.0 - d.from.0) as f64 * probe).round() as i32;
            let y = (d.from.1 as f64 + (d.to.1 - d.from.1) as f64 * probe).round() as i32;
            drag_pos = Some((x, y));
            if probe >= 1.0 { drag_end = true; }
        }
        if let Some((x, y)) = drag_pos {
            self.mouse = Some((x, y));
            if self.pointer_active {
                let dx = (x - self.down.0) as f64;
                let dy = (y - self.down.1) as f64;
                if (dx * dx + dy * dy).sqrt() > 8.0 {
                    self.pointer_moved = true;
                    self.long_deadline = None;
                }
            }
            eng.drag_update(x, y);
        }
        if drag_end {
            self.drag = None;
            if self.pointer_active { self.pointer_moved = true; }
            self.pointer_up();
        }
        // 松开定时
        if self.pointer_active {
            if let Some(rt) = self.release_at {
                if now >= rt { self.pointer_up(); }
            }
        }
        // 按住快进 / 自动推进对话（只在等待文本时按确认键）
        let waiting = eng.waiting_text();
        if !waiting || self.auto_dialog == "off" { self.auto_waiting = false; }
        else if !self.auto_waiting { self.auto_waiting = true; self.auto_next = now + self.auto_interval(); }
        let mut auto = 0u32;
        if self.skip_held && waiting {
            if now >= self.skip_next { auto = key::DECIDE; self.skip_next = now + Duration::from_millis(140); self.auto_next = now + self.auto_interval(); }
        } else if waiting && self.auto_dialog != "off" && self.auto_waiting && now >= self.auto_next {
            auto = key::DECIDE;
            self.auto_next = now + self.auto_interval();
        }
        // 滚轮上下：列表滚动方向步进
        let mut wheel_bit = 0u32;
        if self.wheel_steps != 0 {
            if !self.wheel_gap {
                wheel_bit = if self.wheel_steps > 0 { key::DOWN } else { key::UP };
                let s = if self.wheel_steps > 0 { 1 } else { -1 };
                self.wheel_steps -= s;
                self.wheel_gap = true;
            } else {
                self.wheel_gap = false;
            }
        } else {
            self.wheel_gap = false;
        }
        let m = self.mouse.unwrap_or((0, 0));
        eng.set_input(
            self.held | pulse_bits | self.ptr_down | auto | wheel_bit,
            if self.mouse.is_some() { Some(m) } else { None },
            self.click,
        );
        eng.set_pointer_kind(self.alt, self.mouse.is_some() && self.hover);
        eng.set_pointer_events(self.tap_pending, self.cancel_pending);
        eng.tick();
        self.click = false;
        self.alt = false;
        self.tap_pending = false;
        self.cancel_pending = false;
        if self.clear_mouse { self.mouse = None; self.hover = false; self.clear_mouse = false; }
    }
}

fn key_bit(action: &str) -> Option<(u32, bool)> {
    Some(match action {
        "up" => (key::UP, true),
        "down" => (key::DOWN, true),
        "left" => (key::LEFT, true),
        "right" => (key::RIGHT, true),
        "confirm" => (key::DECIDE, false),
        "cancel" => (key::CANCEL, false),
        "info" => (key::INFO, false),
        "region" => (key::TAB, false),
        "pageUp" => (key::PAGEUP, false),
        "pageDown" => (key::PAGEDOWN, false),
        _ => return None,
    })
}

fn norm_action(s: &str) -> String {
    match s.to_ascii_lowercase().as_str() {
        "pageup" | "page_up" => "pageUp".to_string(),
        "pagedown" | "page_down" => "pageDown".to_string(),
        "tab" => "region".to_string(),
        "enter" | "decide" => "confirm".to_string(),
        "esc" | "escape" => "cancel".to_string(),
        "arrowup" => "up".to_string(),
        "arrowdown" => "down".to_string(),
        "arrowleft" => "left".to_string(),
        "arrowright" => "right".to_string(),
        other => other.to_string(),
    }
}

struct Agent {
    data: PathBuf,
    saves: PathBuf,
    seed: u32,
    guide: Option<PathBuf>,
    guide_data: Option<GuideData>,
    guide_error: Option<String>,
    eng: Engine<DirAssets>,
    ctl: Controller,
    frame: Frame,
}

#[derive(Clone)]
struct GuideSection {
    key: String,
    kind: String,
    title: String,
    text: String,
}

struct GuideData {
    title: String,
    sections: Vec<GuideSection>,
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = (b[i + 1] as char).to_digit(16);
            let l = (b[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (h, l) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        if b[i] == b'+' { out.push(b' '); } else { out.push(b[i]); }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == key { return Some(pct_decode(v)); }
    }
    None
}

fn load_guide(path: Option<&PathBuf>) -> (Option<GuideData>, Option<String>) {
    let Some(path) = path else {
        return (None, Some("未配置攻略文件（启动时使用 --guide，或把攻略放到 design/guide/walkthrough.md / walkthrough.md）".into()));
    };
    if !path.is_file() {
        return (None, Some(format!("攻略文件不存在：{}", path.display())));
    }
    let sidecar = path.with_extension("sections.json");
    if let Ok(raw) = std::fs::read_to_string(&sidecar) {
        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
            if let Some(arr) = v.get("sections").and_then(|x| x.as_array()) {
                let sections: Vec<GuideSection> = arr.iter().filter_map(|s| {
                    Some(GuideSection {
                        key: s.get("key")?.as_str()?.to_string(),
                        kind: s.get("kind")?.as_str()?.to_string(),
                        title: s.get("title")?.as_str()?.to_string(),
                        text: s.get("text")?.as_str()?.to_string(),
                    })
                }).collect();
                if !sections.is_empty() {
                    let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("攻略").to_string();
                    return (Some(GuideData { title, sections }), None);
                }
            }
        }
    }
    // 兼容只有 Markdown、没有分段索引的情况：整份攻略作为一段。
    match std::fs::read_to_string(path) {
        Ok(text) => (Some(GuideData {
            title: "攻略".into(),
            sections: vec![GuideSection { key: "doc".into(), kind: "doc".into(), title: "完整攻略".into(), text }],
        }), Some(format!("缺少分段索引 {}，已回退为整份攻略", sidecar.display()))),
        Err(e) => (None, Some(format!("攻略文件不可读：{e}"))),
    }
}

fn j_f64(v: &Value, k: &str) -> Option<f64> { v.get(k).and_then(|x| x.as_f64()) }
fn j_i32(v: &Value, k: &str) -> Option<i32> { v.get(k).and_then(|x| x.as_f64()).map(|f| f.round() as i32) }
fn j_str<'a>(v: &'a Value, k: &str) -> Option<&'a str> { v.get(k).and_then(|x| x.as_str()) }

impl Agent {
    fn new(data: PathBuf, saves: PathBuf, seed: u32, load: Option<&PathBuf>, guide: Option<PathBuf>) -> Self {
        let mut eng = Engine::new(DirAssets::new(&data));
        eng.merit_default = std::env::var("EKD5_MERIT").is_ok();
        eng.trainer_pref = std::env::var("EKD5_TRAINER").is_ok_and(|v| v == "1");
        eng.screen.hires = true;
        let seed_v = if seed == 0 {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32 ^ d.subsec_nanos()).unwrap_or(1) | 1
        } else { seed };
        eng.entropy = seed_v.max(1);
        let _ = std::fs::create_dir_all(&saves);
        if let Ok(c) = std::fs::read_to_string(saves.join("common.txt")) { eng.set_common(&c); }
        if let Some(lf) = load {
            if let Ok(s) = std::fs::read_to_string(lf) {
                let ok = if s.starts_with('{') { eng.quick_restore(&s) } else { eng.restore(&s) };
                if ok { eng.start_loaded(); }
            }
        }
        let frame = Frame { tick: 0, w: 640, h: 480, text_out: Vec::new(), big_out: String::new() };
        let (guide_data, guide_error) = load_guide(guide.as_ref());
        Self { data, saves, seed: seed_v.max(1), guide, guide_data, guide_error, eng, ctl: Controller::new(Instant::now()), frame }
    }

    fn persist_outputs(&mut self) {
        if let Some(s) = self.eng.save_out.take() {
            let p = self.saves.join("autosave.json");
            if s.is_empty() { let _ = std::fs::remove_file(&p); } else { let _ = std::fs::write(&p, s); }
        }
        if let Some(c) = self.eng.common_out.take() { let _ = std::fs::write(self.saves.join("common.txt"), c); }
        if let Some(c) = self.eng.carry_out.take() { let _ = std::fs::write(self.saves.join("carry.txt"), c); }
        if let Some(b) = self.eng.branch_out.take() { let _ = std::fs::write(self.saves.join("branch.txt"), b); }
        let _ = self.eng.turn_save_out.take();
    }

    fn step(&mut self, now: Instant) {
        self.ctl.step(&mut self.eng, now);
        self.persist_outputs();
        self.eng.log.clear();
        let _ = self.eng.take_sounds();
    }

    /// 取当前画面上的可见文字（只渲染一次拿文字，不输出图片）
    fn refresh_text(&mut self) {
        let _ = self.eng.render();
        self.frame = Frame {
            tick: self.eng.tick,
            w: self.eng.screen.w,
            h: self.eng.screen.h,
            text_out: self.eng.screen.text_out.clone(),
            big_out: self.eng.screen.big_out.clone(),
        };
    }

    fn observe_json(&mut self) -> Value {
        self.refresh_text();
        let lines = extract_lines(&self.frame.text_out);
        let bigs = extract_big(&self.frame.big_out);
        let mut v = json!({
            "ok": true,
            "tick": self.frame.tick,
            "width": self.frame.w,
            "height": self.frame.h,
            "lines": lines,
            "big_texts": bigs,
        });
        if let Value::Object(map) = &mut v {
            if let Value::Object(obs) = self.eng.observe() {
                for (k, val) in obs { map.insert(k, val); }
            }
        }
        v
    }

    fn reset_for_load(&mut self, raw: &str, slot: bool) -> bool {
        let turn_autosave = self.eng.turn_autosave;
        let terrain_pct = self.eng.terrain_pct_on;
        let merit_default = self.eng.merit_default;
        let trainer_pref = self.eng.trainer_pref;
        let mut next = Engine::new(DirAssets::new(&self.data));
        next.screen.hires = true;
        next.entropy = self.seed.max(1);
        next.turn_autosave = turn_autosave;
        next.terrain_pct_on = terrain_pct;
        next.merit_default = merit_default;
        next.trainer_pref = trainer_pref;
        if let Ok(c) = std::fs::read_to_string(self.saves.join("common.txt")) { next.set_common(&c); }
        if let Ok(a) = std::fs::read_to_string(self.saves.join("autosave.json")) { next.set_regroup(&a); }
        if !(if slot { next.quick_restore(raw) } else { next.restore(raw) }) {
            return false;
        }
        next.start_loaded();
        self.eng = next;
        let now = Instant::now();
        self.ctl.release_inputs();
        self.ctl.mouse = None; self.ctl.hover = false; self.ctl.clear_mouse = false;
        self.ctl.auto_waiting = false; self.ctl.auto_next = now;
        true
    }

    fn do_save(&mut self, slot: &str) -> Reply {
        if slot.is_empty() || !slot.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return err_reply(400, "slot 只能是字母数字");
        }
        let Some(s) = self.eng.quick_save() else {
            return err_reply(409, "现在无法保存（战斗中我方回合 · 本阵可保存）");
        };
        let p = self.saves.join(format!("slot-{slot}.json"));
        match std::fs::write(&p, &s) {
            Ok(_) => json_reply(json!({ "ok": true, "slot": slot, "bytes": s.len() })),
            Err(e) => err_reply(500, &format!("保存失败: {e}")),
        }
    }

    fn do_load(&mut self, slot: &str) -> Reply {
        let (path, kind) = if slot == "auto" { (self.saves.join("autosave.json"), "restore") } else { (self.saves.join(format!("slot-{slot}.json")), "slot") };
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return err_reply(404, "读取失败：该存档不存在");
        };
        if !self.reset_for_load(&raw, kind == "slot") {
            return err_reply(400, "读取失败：存档无效或版本不兼容");
        }
        json_reply(json!({ "ok": true, "slot": slot }))
    }

    fn action(&mut self, a: &Value, now: Instant) -> Reply {
        let Some(ty) = j_str(a, "type") else { return err_reply(400, "缺少 type") };
        match ty {
            "tap" | "long_press" => {
                let (Some(x), Some(y)) = (j_i32(a, "x"), j_i32(a, "y")) else { return err_reply(400, "缺少 x,y") };
                let x = x.clamp(0, self.frame.w.saturating_sub(1) as i32);
                let y = y.clamp(0, self.frame.h.saturating_sub(1) as i32);
                let hold = if ty == "long_press" { 520.0 } else { j_f64(a, "hold_ms").unwrap_or(90.0) };
                let hold = Duration::from_millis(hold.max(0.0).min(5000.0).round() as u64);
                self.ctl.pointer_press(&mut self.eng, x, y, now, hold);
                json_reply(json!({ "ok": true }))
            }
            "right_click" => {
                let (Some(x), Some(y)) = (j_i32(a, "x"), j_i32(a, "y")) else { return err_reply(400, "缺少 x,y") };
                let x = x.clamp(0, self.frame.w.saturating_sub(1) as i32);
                let y = y.clamp(0, self.frame.h.saturating_sub(1) as i32);
                self.ctl.mouse = Some((x, y));
                self.ctl.hover = true;
                self.ctl.pulse = key::CANCEL;
                self.ctl.pulse_ticks = 3;
                self.ctl.alt = true;
                self.ctl.pointer_active = false;
                self.ctl.ptr_down = 0;
                json_reply(json!({ "ok": true }))
            }
            "move" => {
                let (Some(x), Some(y)) = (j_i32(a, "x"), j_i32(a, "y")) else { return err_reply(400, "缺少 x,y") };
                let x = x.clamp(0, self.frame.w.saturating_sub(1) as i32);
                let y = y.clamp(0, self.frame.h.saturating_sub(1) as i32);
                self.ctl.mouse = Some((x, y));
                self.ctl.hover = true;
                if self.ctl.pointer_active {
                    let dx = x - self.ctl.down.0;
                    let dy = y - self.ctl.down.1;
                    if ((dx * dx + dy * dy) as f64).sqrt() > 8.0 { self.ctl.pointer_moved = true; self.ctl.long_deadline = None; }
                    self.eng.drag_update(x, y);
                }
                json_reply(json!({ "ok": true }))
            }
            "drag" => {
                let pair = |k: &str| -> Option<(i32, i32)> {
                    let arr = a.get(k)?.as_array()?;
                    if arr.len() < 2 { return None; }
                    Some((arr[0].as_f64()?.round() as i32, arr[1].as_f64()?.round() as i32))
                };
                let (Some(from), Some(to)) = (pair("from"), pair("to")) else { return err_reply(400, "需要 from:[x,y] 和 to:[x,y]") };
                let dur = Duration::from_millis(j_f64(a, "duration_ms").unwrap_or(350.0).max(16.0).min(5000.0).round() as u64);
                self.ctl.pointer_press(&mut self.eng, from.0, from.1, now, Duration::from_millis(0));
                self.ctl.release_at = None;
                self.ctl.drag = Some(DragAnim { from, to, start: now, dur });
                json_reply(json!({ "ok": true }))
            }
            "key" => {
                let Some(raw) = j_str(a, "action") else { return err_reply(400, "缺少 action") };
                let action = norm_action(raw);
                match j_str(a, "state").unwrap_or("press") {
                    "down" => match self.ctl.key_down(&mut self.eng, &action, now) {
                        Ok(()) => json_reply(json!({ "ok": true })),
                        Err(e) => err_reply(400, &e),
                    },
                    "up" => { self.ctl.key_up(&action); json_reply(json!({ "ok": true })) }
                    _ => {
                        if let Err(e) = self.ctl.key_down(&mut self.eng, &action, now) { return err_reply(400, &e); }
                        let hold = j_f64(a, "hold_ms").unwrap_or(90.0).max(10.0).min(5000.0);
                        self.ctl.key_releases.push((now + Duration::from_millis(hold.round() as u64), action));
                        json_reply(json!({ "ok": true }))
                    }
                }
            }
            "wheel" => {
                let dx = j_i32(a, "dx").unwrap_or(0);
                let dy = j_i32(a, "dy").unwrap_or(0);
                if dx == 0 && dy == 0 { return err_reply(400, "dx/dy 不能都为 0"); }
                if !self.eng.wheel_pan(dx, dy) {
                    self.ctl.wheel_acc += dy as f64;
                    while self.ctl.wheel_acc.abs() >= 32.0 {
                        let s = if self.ctl.wheel_acc > 0.0 { 1 } else { -1 };
                        self.ctl.wheel_acc -= s as f64 * 32.0;
                        self.ctl.wheel_steps = (self.ctl.wheel_steps + s).clamp(-16, 16);
                    }
                }
                json_reply(json!({ "ok": true }))
            }
            "settings" => {
                if let Some(v) = j_f64(a, "speed") {
                    if !(v.is_finite() && v > 0.0) { return err_reply(400, "speed 必须是正数（如 1 / 8 / 32 / 64，可任意大，实际跑到多快看 CPU）"); }
                    let v = (v as f32).clamp(0.25, 1000.0);
                    self.ctl.speed = v; self.ctl.auto_waiting = false; self.ctl.auto_next = now;
                }
                if let Some(v) = j_str(a, "auto_dialog") {
                    if !matches!(v, "off" | "1" | "1.5" | "2" | "4" | "8" | "game") { return err_reply(400, "auto_dialog 只能是 off/1/1.5/2/4/8/game"); }
                    self.ctl.auto_dialog = v.to_string(); self.ctl.auto_waiting = false; self.ctl.auto_next = now;
                }
                if let Some(v) = a.get("trainer_pref").and_then(|x| x.as_bool()) {
                    self.eng.trainer_pref = v;
                }
                json_reply(json!({ "ok": true, "speed": self.ctl.speed, "auto_dialog": self.ctl.auto_dialog, "trainer_pref": self.eng.trainer_pref }))
            }
            "save" => self.do_save(j_str(a, "slot").unwrap_or("1")),
            "load" => self.do_load(j_str(a, "slot").unwrap_or("auto")),
            _ => err_reply(400, &format!("未知操作 type: {ty}")),
        }
    }

    fn handle(&mut self, req: HttpReq, now: Instant) -> Reply {
        let route = format!("{} {}", req.method, req.path);
        if req.method == "GET" && req.path.starts_with("/api/guide/section/") {
            let key = pct_decode(&req.path["/api/guide/section/".len()..]);
            return match &self.guide_data {
                Some(g) => match g.sections.iter().find(|s| s.key == key) {
                    Some(s) => reply(200, "text/markdown; charset=utf-8", s.text.clone().into_bytes()),
                    None => err_reply(404, &format!("攻略片段不存在：{key}")),
                },
                None => err_reply(404, self.guide_error.as_deref().unwrap_or("攻略未配置")),
            };
        }
        match route.as_str() {
            "GET /health" => json_reply(json!({ "ok": true, "tick": self.eng.tick, "speed": self.ctl.speed })),
            "GET /api/screen" | "GET /api/observe" => json_reply(self.observe_json()),
            "GET /api/guide" => match &self.guide_data {
                Some(g) => {
                    let mut counts = std::collections::BTreeMap::<String, usize>::new();
                    for s in &g.sections { *counts.entry(s.kind.clone()).or_insert(0) += 1; }
                    let list: Vec<Value> = g.sections.iter().map(|s| json!({ "key": s.key, "kind": s.kind, "title": s.title })).collect();
                    json_reply(json!({
                        "ok": true, "title": g.title, "count": g.sections.len(), "counts": counts,
                        "sections": list,
                        "usage": "GET /api/guide/search?q=关键词 或 GET /api/guide/section/<key> 获取单个片段；GET /api/guide/full 获取完整 Markdown"
                    }))
                },
                None => err_reply(404, self.guide_error.as_deref().unwrap_or("攻略未配置")),
            },
            "GET /api/guide/full" => match &self.guide {
                Some(path) => match std::fs::read_to_string(path) {
                    Ok(text) => reply(200, "text/markdown; charset=utf-8", text.into_bytes()),
                    Err(e) => err_reply(404, &format!("攻略文件不可用：{e}")),
                },
                None => err_reply(404, self.guide_error.as_deref().unwrap_or("攻略未配置")),
            },
            "GET /api/guide/search" => {
                let q = query_param(&req.query, "q").unwrap_or_default();
                if q.trim().is_empty() { return err_reply(400, "缺少搜索关键词 q"); }
                let ql = q.to_lowercase();
                match &self.guide_data {
                    Some(g) => {
                        let results: Vec<Value> = g.sections.iter()
                            .filter(|s| s.title.to_lowercase().contains(&ql) || s.text.to_lowercase().contains(&ql))
                            .take(20)
                            .map(|s| json!({ "key": s.key, "kind": s.kind, "title": s.title }))
                            .collect();
                        json_reply(json!({ "ok": true, "query": q, "count": results.len(), "results": results }))
                    },
                    None => err_reply(404, self.guide_error.as_deref().unwrap_or("攻略未配置")),
                }
            }
            "POST /api/action" => {
                let Ok(v) = serde_json::from_slice::<Value>(&req.body) else { return err_reply(400, "请求体不是合法 JSON") };
                self.action(&v, now)
            }
            "POST /api/tap" | "POST /api/long_press" | "POST /api/right_click" | "POST /api/move" | "POST /api/drag" | "POST /api/key" | "POST /api/wheel" | "POST /api/settings" | "POST /api/save" | "POST /api/load" => {
                let Ok(mut v) = serde_json::from_slice::<Value>(&req.body) else { return err_reply(400, "请求体不是合法 JSON") };
                let ty = req.path.trim_start_matches("/api/").to_string();
                if let Value::Object(map) = &mut v { map.insert("type".to_string(), Value::String(ty)); self.action(&v, now) } else { err_reply(400, "需要 JSON 对象") }
            }
            "GET /" => reply(200, "text/plain; charset=utf-8", 
                "ekd5 AI 接口: GET /api/observe（人能看到的数据文字版）, GET /api/guide（文字攻略）, POST /api/action {type:...}; 详见 docs/18-ai-agent-api.md\n".as_bytes().to_vec()),
            _ => err_reply(404, "未知接口"),
        }
    }

    fn handle_cmd(&mut self, cmd: Cmd, now: Instant) {
        match cmd {
            Cmd::Http { req, resp } => { let r = self.handle(req, now); let _ = resp.send(r); }
        }
    }
}

fn resolve_guide(explicit: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(p);
    }
    for cand in ["design/guide/walkthrough.md", "walkthrough.md"] {
        let p = PathBuf::from(cand);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn serve(opts: ServeOpts) {
    let addr = format!("{}:{}", opts.host, opts.port);
    let listener = TcpListener::bind(&addr).unwrap_or_else(|e| { eprintln!("无法监听 {addr}: {e}"); std::process::exit(2) });
    let _ = listener.set_nonblocking(true);
    let (tx, rx) = mpsc::channel::<Cmd>();
    let accept_tx = tx.clone();
    thread::spawn(move || {
        loop {
            match listener.accept() {
                Ok((stream, _)) => { let _ = stream.set_nonblocking(false); let tx = accept_tx.clone(); thread::spawn(move || handle_conn(stream, tx)); }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(5)),
                Err(_) => thread::sleep(Duration::from_millis(20)),
            }
        }
    });
    let guide = resolve_guide(opts.guide.clone());
    let mut agent = Agent::new(opts.data.clone(), opts.saves.clone(), opts.seed, opts.load.as_ref(), guide.clone());
    let guide_info = match &agent.guide_data {
        Some(g) => format!("{}（{} 段）", guide.as_ref().map(|p| p.display().to_string()).unwrap_or_default(), g.sections.len()),
        None => agent.guide_error.clone().unwrap_or_else(|| "未配置".into()),
    };
    println!("ekd5 AI 接口监听 http://{} （数据 {}，存档 {}，攻略 {}）", addr, opts.data.display(), opts.saves.display(), guide_info);
    // 累计时间步进：每次唤醒把积压的 tick 补上（上限 250ms），系统定时器唤醒抖动也不影响平均速度。
    // 倍速 = 逻辑 tick 每秒推进 30×speed 次（与网页一致，可设任意正数，如 64）。
    let mut acc = Duration::ZERO;
    let mut last = Instant::now();
    loop {
        let now = Instant::now();
        acc += (now - last).min(Duration::from_millis(250));
        last = now;
        while let Ok(cmd) = rx.try_recv() {
            agent.handle_cmd(cmd, Instant::now());
        }
        let tick = Duration::from_secs_f64(TICK.as_secs_f64() / agent.ctl.speed.max(0.25) as f64);
        while acc >= tick {
            agent.step(Instant::now());
            acc -= tick;
        }
        let wait = tick.saturating_sub(acc).min(Duration::from_millis(8));
        match rx.recv_timeout(wait) {
            Ok(cmd) => agent.handle_cmd(cmd, Instant::now()),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}
