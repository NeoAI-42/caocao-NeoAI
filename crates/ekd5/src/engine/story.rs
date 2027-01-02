//! 剧情场景（原作场景种类 2 = FUN_0042af27 / FUN_0040c017 / FUN_0042c994 / FUN_0042fa65）。
//! 背景：MMAP[编号+40]（8×8 图块 80×50，FUN_00429dc3），调色板 PMPALET[编号+40]，画面 y=40 处 640×400。
//! 人物：PMAPOBJ[2s] 正面 / [2s+1] 背面（48×64 × 20 帧），含左右镜像共 4 方向（FUN_0042933a）。
//! 坐标（原作 FUN_00429995）：sx = (x−y)·8 − 8 + 宽·4 − 滚动x·8，sy = (x+y)·4 − 8z − (滚动y·8 − 8)，画面 y += 40。

use super::assets::Assets;
use super::screen::{Pic, Screen};
use super::{Input, Packs, Pending};
use crate::font::{self, Font};
use crate::palette::{self, Palette};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub struct Page {
    pub person: Option<usize>,
    pub face: Option<u16>,
    pub name: String,
    pub lines: Vec<String>,
}

pub struct Actor {
    pub id: usize,
    /// 图编号（PMAPOBJ）
    pub sprite: u16,
    pub x: f32,
    pub y: f32,
    pub dir: i32,
    pub pose: i32,
    pub target: Option<(f32, f32)>,
    /// 走完后面向的方向（脚本指定）
    pub end_dir: i32,
    pub step: u32,
    pub images: Rc<[Pic; 4]>,
}

pub struct Story {
    pub bg: Option<Pic>,
    pub map_w: i32,
    pub scroll: (i32, i32),
    pub actors: Vec<Actor>,
    pub sprites: HashMap<u16, Rc<[Pic; 4]>>,
    pub pages: Vec<Page>,
    pub page: usize,
    pub face: Option<Pic>,
    /// 每页头像（多人连续说话时每页切换）
    pub faces: Vec<Option<Pic>>,
    /// 战斗：每页说话部队（格, 画面 y）— 气泡指向该部队
    pub page_cells: Vec<Option<((i32, i32), i32)>>,
    pub left: bool,
    pub last_speaker: Option<usize>,
    pub choices: Vec<String>,
    pub choice_sel: usize,
    /// 旁白窗口（无头像/姓名，居中）
    pub narration: bool,
    /// 地图字幕行
    pub caption: Vec<String>,
    pub caption_clear_after: bool,
    /// 地图标记（人物, x, y, 头像, 姓名）
    pub markers: Vec<(usize, i32, i32, Option<Pic>, String)>,
    pub place_name: String,
    pub chapter_name: String,
    pub title_timer: u32,
    pub card: Option<String>,
    /// 点击后清除的字幕（op69）
    pub card_key: bool,
    /// 章节标题卡（op67，原作 FUN_0040bd20）：黑屏中央大字
    pub big_card: Option<super::duel::Mask>,
    /// 战斗中说话部队的画面 y（决定窗口位置）
    pub speaker_y: Option<i32>,
    /// 战斗中说话部队的格 — 窗口贴在其旁并用箭头指向（原作 FUN_0042efde）
    pub speaker_cell: Option<(i32, i32)>,
    /// 战斗画面位置（战斗绘制时填入）
    pub cam: (i32, i32),
    /// 气泡箭头 16×16（MARK.E5 0x197C0 纵向，0x196C0 横向；1998 中文版比旧偏移多 0x300）
    pub arrows: Option<Rc<(Vec<u8>, Vec<u8>)>>,
    /// MARK.E5（剧情场景气泡标记）
    pub mark: Rc<Vec<u8>>,
    /// 当前逻辑视口尺寸（战斗扩大视口时由 Battle 设置；剧情为 640×480）
    pub view: (i32, i32),
}

impl Default for Story {
    fn default() -> Self {
        Self {
            bg: None,
            map_w: 200,
            scroll: (0x3C, 0x19),
            actors: Vec::new(),
            sprites: HashMap::new(),
            pages: Vec::new(),
            page: 0,
            face: None,
            faces: Vec::new(),
            page_cells: Vec::new(),
            left: false,
            last_speaker: None,
            choices: Vec::new(),
            choice_sel: 0,
            narration: false,
            caption: Vec::new(),
            caption_clear_after: false,
            markers: Vec::new(),
            place_name: String::new(),
            chapter_name: String::new(),
            title_timer: 0,
            card: None,
            card_key: false,
            big_card: None,
            speaker_y: None,
            speaker_cell: None,
            cam: (0, 0),
            arrows: None,
            mark: Rc::new(Vec::new()),
            view: (640, 480),
        }
    }
}

/// 8×8 图块 80×50 → 640×400
fn untile(d: &[u8]) -> Pic {
    let mut px = vec![0u8; 640 * 400];
    for t in 0..4000 {
        let (tx, ty) = (t % 80, t / 80);
        for y in 0..8 {
            let s = t * 64 + y * 8;
            let o = (ty * 8 + y) * 640 + tx * 8;
            if let Some(src) = d.get(s..s + 8) {
                px[o..o + 8].copy_from_slice(src);
            }
        }
    }
    Pic::new(640, 400, px)
}

fn flip(p: &Pic) -> Pic {
    let mut px = vec![0u8; p.w * p.h];
    for y in 0..p.h {
        for x in 0..p.w {
            px[y * p.w + x] = p.px[y * p.w + (p.w - 1 - x)];
        }
    }
    Pic::new(p.w, p.h, px)
}

/// 从 48×1280 纵向带中取帧 f
fn frame_strip(mut d: Vec<u8>) -> Pic {
    // 物件图（旗帜等，PMAPOBJ 189~191）未使用的帧被单色 (31) 填满 → 作为空帧（不这样会画出黑方块）
    for fr in d.chunks_mut(48 * 64) {
        if fr.len() == 48 * 64 && fr[0] != 0 && fr.iter().all(|&c| c == fr[0]) {
            fr.fill(0);
        }
    }
    Pic::new(48, 1280, d)
}

impl Story {
    /// 加载场景图。返回：新调色板
    pub fn load_map<A: Assets>(&mut self, packs: &mut Packs, assets: &mut A, mode: i32, v: i32) -> Result<Option<Palette>, Pending> {
        let idx = match mode {
            0 => v,
            1 => v + 0x72,
            _ => v + 0x28,
        } as usize;
        let img = packs.get(assets, "MMAP.E5", idx)?;
        let pal = packs.get(assets, "PMPALET.E5", idx)?;
        if mode == 2 {
            if let Some(pm) = packs.get(assets, "PMAP.E5", v as usize)? {
                self.map_w = u16::from_le_bytes([pm[8], pm[9]]) as i32;
            }
        }
        self.bg = img.map(|d| if mode == 2 { untile(&d) } else { Pic::new(640, 400, d) });
        self.actors.clear();
        self.markers.clear();
        self.caption.clear();
        self.card = None;
        Ok(pal.map(|p| palette::from_bytes(&p)))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn place<A: Assets>(&mut self, packs: &mut Packs, assets: &mut A, id: usize, sprite: u16, x: i32, y: i32, dir: i32, pose: i32) -> Result<(), Pending> {
        let images = match self.sprites.get(&sprite) {
            Some(i) => i.clone(),
            None => {
                let front = packs.get(assets, "PMAPOBJ.E5", sprite as usize * 2)?.unwrap_or_default();
                let back = packs.get(assets, "PMAPOBJ.E5", sprite as usize * 2 + 1)?.unwrap_or_default();
                let (f, b) = (frame_strip(front), frame_strip(back));
                let imgs = Rc::new([b.clone(), flip(&f), f, flip(&b)]);
                self.sprites.insert(sprite, imgs.clone());
                imgs
            }
        };
        let d = if (0..4).contains(&dir) { dir } else { 0 };
        self.actors.retain(|a| a.id != id);
        self.actors.push(Actor { id, x: x as f32, y: y as f32, dir: d, pose: pose.clamp(0, 19), target: None, end_dir: d, step: 0, sprite, images });
        Ok(())
    }

    pub fn walk(&mut self, id: usize, x: i32, y: i32, dir: i32) {
        if let Some(a) = self.actors.iter_mut().find(|a| a.id == id) {
            a.target = Some((x as f32, y as f32));
            a.end_dir = if (0..4).contains(&dir) { dir } else { 0 };
            a.pose = 0;
        }
    }

    pub fn turn(&mut self, id: usize, dir: i32) {
        if let Some(a) = self.actors.iter_mut().find(|a| a.id == id) {
            a.target = None;
            if (0..4).contains(&dir) {
                a.dir = dir;
            }
        }
    }

    pub fn pose(&mut self, id: usize, pose: i32) {
        if let Some(a) = self.actors.iter_mut().find(|a| a.id == id) {
            a.target = None;
            a.pose = pose.clamp(0, 19);
        }
    }

    pub fn moving(&self) -> bool {
        self.actors.iter().any(|a| a.target.is_some())
    }

    pub fn update(&mut self) {
        self.title_timer = self.title_timer.saturating_sub(1);
        const SPEED: f32 = 0.34;
        for a in &mut self.actors {
            if let Some((tx, ty)) = a.target {
                // 原作按格沿横纵轴行走，并面向行进方向（脚本统计：x+ 1, x− 3, y+ 2, y− 0）。
                // 走完后转向脚本指定方向
                let (dx, dy) = (tx - a.x, ty - a.y);
                a.step += 1;
                if dx.abs() > 0.001 {
                    a.dir = if dx > 0.0 { 1 } else { 3 };
                    a.x += dx.signum() * SPEED.min(dx.abs());
                } else if dy.abs() > 0.001 {
                    a.dir = if dy > 0.0 { 2 } else { 0 };
                    a.y += dy.signum() * SPEED.min(dy.abs());
                } else {
                    a.x = tx;
                    a.y = ty;
                    a.target = None;
                    a.step = 0;
                    a.dir = a.end_dir;
                }
            }
        }
    }

    pub fn show_narration(&mut self, lines: Vec<String>) {
        let wrapped = wrap_lines(&lines, 320);
        self.pages = wrapped
            .chunks(6)
            .map(|c| Page { person: None, face: None, name: String::new(), lines: c.to_vec() })
            .collect();
        if self.pages.is_empty() {
            self.pages.push(Page { person: None, face: None, name: String::new(), lines: Vec::new() });
        }
        self.faces.clear();
        self.page_cells.clear();
        self.face = None;
        self.page = 0;
        self.narration = true;
    }

    pub fn show_dialog<A: Assets>(&mut self, packs: &mut Packs, assets: &mut A, pages: Vec<Page>) -> Result<(), Pending> {
        let pages = wrap_dialog_pages(pages, self.narration);
        // 预先获取头像
        for p in &pages {
            if let Some(f) = p.face {
                packs.get(assets, "FACE.E5", f as usize)?;
            }
        }
        self.faces = pages.iter().map(|p| p.face.and_then(|f| packs.get(assets, "FACE.E5", f as usize).ok().flatten().map(|d| Pic::face(f as u16, d)))).collect();
        self.page_cells.clear();
        self.pages = pages;
        self.page = 0;
        self.open_page(packs, assets);
        Ok(())
    }

    fn open_page<A: Assets>(&mut self, packs: &mut Packs, assets: &mut A) {
        let Some(p) = self.pages.get(self.page) else { return };
        self.face = match self.faces.get(self.page) {
            Some(f) => f.clone(),
            None => p.face.and_then(|f| packs.get(assets, "FACE.E5", f as usize).ok().flatten().map(|d| Pic::face(f as u16, d))),
        };
        // 说话人变化时窗口左右交替（曹操始终在左）
        if p.person != self.last_speaker {
            self.left = !self.left;
            self.last_speaker = p.person;
        }
        if p.person == Some(0) {
            self.left = true;
        }
    }

    /// 下一页。结束则 true
    pub fn next_page(&mut self) -> bool {
        self.page += 1;
        if self.page >= self.pages.len() {
            self.pages.clear();
            self.faces.clear();
            self.page_cells.clear();
            self.face = None;
            self.narration = false;
            return true;
        }
        // 每页显示该人物头像，战斗中气泡也指向该部队
        self.face = self.faces.get(self.page).cloned().flatten();
        if let Some(&pc) = self.page_cells.get(self.page) {
            self.speaker_cell = pc.map(|c| c.0);
            self.speaker_y = pc.map(|c| c.1);
        }
        let p = &self.pages[self.page];
        if p.person != self.last_speaker {
            self.left = !self.left;
            self.last_speaker = p.person;
        }
        if p.person == Some(0) {
            self.left = true;
        }
        false
    }

    /// 选择选项 → 从 1 开始
    pub fn choose(&mut self, inp: &Input) -> Option<i32> {
        let n = self.choices.len().max(1);
        if inp.pressed & super::key::DOWN != 0 {
            self.choice_sel = (self.choice_sel + 1) % n;
        }
        if inp.pressed & super::key::UP != 0 {
            self.choice_sel = (self.choice_sel + n - 1) % n;
        }
        let (x0, y0, w) = self.choice_box();
        let mut hit = None;
        if let Some((mx, my)) = inp.mouse {
            if mx >= x0 && mx < x0 + w && my >= y0 + 12 && my < y0 + 12 + n as i32 * 24 {
                let k = ((my - y0 - 12) / 24) as usize;
                if k < n {
                    hit = Some(k);
                }
            }
        }
        if let Some(k) = super::ui::hover_selection(inp).and(hit) {
            self.choice_sel = k;
        }
        // 指针按下只移动高亮；抬手仍在选项行内才确认（框外·拖动·长按·pointercancel 都不选择）
        if inp.tap {
            return hit.map(|k| k as i32 + 1);
        }
        if inp.click {
            return None;
        }
        if inp.pressed & super::key::DECIDE != 0 {
            return Some(self.choice_sel as i32 + 1);
        }
        None
    }

    fn choice_box(&self) -> (i32, i32, i32) {
        let n = self.choices.len();
        let max_c = self.choices.iter().enumerate().map(|(i, c)| text_width(&format!("{}. {c}", i + 1))).max().unwrap_or(0);
        let w = (max_c + 32).clamp(360, 608);
        (self.view.0 / 2 - w / 2, self.view.1 / 2 - 40 - n as i32 * 12, w)
    }

    pub fn screen_pos(&self, x: f32, y: f32) -> (i32, i32) {
        let sx = (x - y) * 8.0 - 8.0 + (self.map_w * 4) as f32 - self.scroll.0 as f32 * 8.0;
        let sy = (x + y) * 4.0 - (self.scroll.1 * 8 - 8) as f32;
        (sx as i32, sy as i32 + 40)
    }

    pub fn render(&mut self, scr: &mut Screen, font: Option<&Font>, tick: u32, full_frame: bool) {
        scr.clear(0);
        if let Some(m) = &self.big_card {
            // 大字层（原作 FUN_004212a8 偏移 2·1 格为 0x18·0x15，上方 0x12）— 画面上 40 下方居中
            scr.big_text(m, 320 - m.w / 2, (40 + 480) / 2 - m.h / 2, &[(2, 0x18), (1, 0x15), (0, 0x12)]);
            return;
        }
        if let Some(bg) = &self.bg {
            scr.blit(bg, 0, 40, None);
        }
        let mut order: Vec<usize> = (0..self.actors.len()).collect();
        order.sort_by(|&a, &b| {
            let (pa, pb) = (&self.actors[a], &self.actors[b]);
            (pa.x + pa.y).partial_cmp(&(pb.x + pb.y)).unwrap_or(std::cmp::Ordering::Equal)
        });
        for i in order {
            let a = &self.actors[i];
            let (sx, sy) = self.screen_pos(a.x, a.y);
            let frame = if a.target.is_some() { [1, 0, 2, 0][((a.step / 4) % 4) as usize] } else { a.pose };
            let img = &a.images[a.dir as usize & 3];
            scr.blit_rect(img, 0, frame * 64, 48, 64, sx, sy - 64, Some(0));
        }
        // 全屏面板外露的上下边缘延续场景背景，保留原地图的比例和人物坐标。
        if let Some(bg) = self.bg.as_ref().filter(|_| full_frame) {
            for y in 0..40 {
                scr.blit_rect(bg, 0, 39 - y, 640, 1, 0, y, None);
                scr.blit_rect(bg, 0, 399 - y, 640, 1, 0, 440 + y, None);
            }
        } else {
            scr.fill(0, 0, 640, 40, 0);
            scr.fill(0, 440, 640, 40, 0);
        }
        self.render_overlay(scr, font, tick);
    }

    /// 仅窗口（对话/旁白/选项/字幕/标记）
    pub fn render_overlay(&mut self, scr: &mut Screen, font: Option<&Font>, tick: u32) {
        self.view = (scr.w as i32, scr.h as i32);
        let (vw, vh) = self.view;
        if let Some(f) = font {
            for (_, x, y, face, name) in &self.markers {
                // 剧情画面上下各裁 40px 后，靠近顶部的标记框也要夹在可见区域内，避免被裁掉上半部。
                let (x, y) = (*x, (*y + 40).clamp(84, 380));
                frame_box(scr, x - 36, y - 44, 72, 104);
                if let Some(face) = face {
                    scr.blit(face, x - 32, y - 40, None);
                }
                draw_text(scr, f, x - name.chars().count() as i32 * 8, y + 42, name, TEXT);
            }
            if !self.caption.is_empty() {
                let h = self.caption.len() as i32 * 18 + 12;
                let cy = (vh - 44 - h).max(44);
                let cx = (vw - 560) / 2;
                frame_box(scr, cx, cy, 560, h);
                for (i, l) in self.caption.iter().enumerate() {
                    draw_text(scr, f, cx + 16, cy + 6 + i as i32 * 18, l, TEXT);
                }
            }
            if self.title_timer > 0 {
                if !self.chapter_name.is_empty() {
                    draw_text(scr, f, 16, 48, &self.chapter_name, 251);
                }
                if !self.place_name.is_empty() {
                    draw_text(scr, f, vw - 16 - self.place_name.chars().count() as i32 * 16, 48, &self.place_name, 18);
                }
            }
            if let Some(c) = &self.card {
                // 原作 FUN_00431a4d：居中（剧情 y 160），宽 = 按字数适配的 32 单位，高 48，文字 0xAC
                let n = encoding_rs::GBK.encode(c).0.len();
                let chars = n.div_ceil(2);
                let (units, pad) = if chars % 2 == 0 { ((chars / 2 + 1).max(2), 16) } else { ((chars / 2 + 2).max(2), 24) };
                let x = vw / 2 - units as i32 * 16;
                frame_box(scr, x, vh / 2 - 80, units as i32 * 32, 48);
                draw_text(scr, f, x + pad, vh / 2 - 64, c, 0xAC);
            }
            if let Some(p) = self.pages.get(self.page) {
                if self.narration {
                    let h = 144;
                    frame_box(scr, vw / 2 - 176, vh / 2 - h / 2, 352, h);
                    for (i, l) in p.lines.iter().enumerate() {
                        draw_text(scr, f, vw / 2 - 160, vh / 2 - h / 2 + 16 + i as i32 * 20, l, TEXT);
                    }
                } else {
                    self.draw_window(scr, f, p, tick);
                }
            }
            if !self.choices.is_empty() {
                let n = self.choices.len();
                let (x0, y0, w) = self.choice_box();
                frame_box(scr, x0, y0, w, n as i32 * 24 + 24);
                for (i, c) in self.choices.iter().enumerate() {
                    let y = y0 + 12 + i as i32 * 24;
                    if i == self.choice_sel {
                        scr.fill(x0 + 8, y, w - 16, 22, 24);
                    }
                    draw_text(scr, f, x0 + 16, y + 3, &format!("{}. {c}", i + 1), TEXT);
                }
            }
        }
    }

    /// 战斗气泡位置（原作 FUN_0042efde）：窗口 (x, y)，箭头 (x, y, 方向 0 下方窗口/1 左侧窗口/2 上方窗口/3 右侧窗口)
    /// 以画面 13×10 格为基准。部队位于左右两端 2 格时贴在侧旁，否则贴在上方·下方
    fn bubble_pos(&self) -> Option<(i32, i32, i32, i32, u8)> {
        let (cx, cy) = self.speaker_cell?;
        let (sx, sy) = (cx * 48 - self.cam.0, cy * 48 - self.cam.1);
        let (vw, vh) = self.view;
        if !(0..vw).contains(&sx) || !(0..vh).contains(&sy) {
            return None;
        }
        let (cols, half_rows) = (vw / 48, vh / 48 / 2);
        if sx < 2 * 48 || sx >= (cols - 2) * 48 {
            let (bx, ax, dir) = if sx < 2 * 48 { (sx + 48 + 16, sx + 48, 3) } else { (sx - 0x1d0, sx - 16, 1) };
            let by = if sy < half_rows * 48 { sy + 8 } else { sy + 48 - 0x68 };
            Some((bx, by, ax, sy + 16, dir))
        } else {
            let bx = if sx < 0xd0 {
                sx - 48 + 8
            } else if sx + 48 + 0xd0 < vw {
                sx - 0xc0
            } else {
                (cols - 1) * 48 - 0x1c8
            };
            if sy < half_rows * 48 {
                Some((bx, sy + 48 + 16, sx + 16, sy + 48, 0))
            } else {
                Some((bx, sy - 0x70, sx + 16, sy - 16, 2))
            }
        }
    }

    fn draw_window(&self, scr: &mut Screen, f: &Font, p: &Page, _tick: u32) {
        let bubble = self.bubble_pos();
        let (x, y) = self.dialog_pos(p);
        // 剧情场景：在说话人物头部旁显示气泡标记（原作 FUN_0042fa65 → FUN_0042b139：人物方向 0·1 为 MARK 0x840
        // 图左 +40，2·3 为 0xA80 偏移 −16，图顶端 −16 处 24×24）
        if bubble.is_none() && self.speaker_y.is_none() {
            if let Some(a) = p.person.and_then(|id| self.actors.iter().find(|a| a.id == id)) {
                let (sx, sy) = self.screen_pos(a.x, a.y);
                let (off, mx) = if a.dir < 2 { (0x840, sx + 40) } else { (0xA80, sx - 16) };
                let my = sy - 64 - 16;
                if let Some(m) = self.mark.get(off..off + 576) {
                    for (k, &c) in m.iter().enumerate() {
                        if c != 0 {
                            scr.fill(mx + (k % 24) as i32, my + (k / 24) as i32, 1, 1, c);
                        }
                    }
                }
            }
        }
        frame_box(scr, x, y, 448, 96);
        let has_face = self.face.is_some() || p.face.is_some();
        let (fx, tx) = if !has_face {
            (x + 8, x + 0x18)
        } else if self.left {
            (x + 8, x + 0x70)
        } else {
            (x + 0x178, x + 0x20)
        };
        if let Some(face) = &self.face {
            scr.blit(face, fx, y + 8, None);
        }
        draw_text(scr, f, tx - 0x10, y + 6, &p.name, NAME);
        for (i, l) in p.lines.iter().take(4).enumerate() {
            draw_text(scr, f, tx, y + 0x1A + i as i32 * 16, l, TEXT);
        }
        // 下一页提示：常显的黑色向下箭头（不闪烁）
        let (ax, ay) = (x + 448 - 21, y + 96 - 13);
        for (i, w) in [9, 7, 5, 3, 1].iter().enumerate() {
            scr.fill(ax + i as i32, ay + i as i32, *w, 1, TEXT);
        }
        // 气泡箭头（纵向图：2 原样·0 上下翻转 / 横向图：3 原样·1 左右翻转）
        if let (Some((_, _, ax, ay, dir)), Some(ar)) = (bubble, &self.arrows) {
            let src = if dir % 2 == 0 { &ar.0 } else { &ar.1 };
            for yy in 0..16 {
                for xx in 0..16 {
                    let (u, v) = match dir {
                        0 => (xx, 15 - yy),
                        1 => (15 - xx, yy),
                        _ => (xx, yy),
                    };
                    let c = src.get((v * 16 + u) as usize).copied().unwrap_or(0);
                    if c != 0 {
                        scr.fill(ax + xx, ay + yy, 1, 1, c);
                    }
                }
            }
        }
    }

    /// 对话框位置：优先照原作“说话人在上→窗口在下 / 说话人在下→窗口在上”，
    /// 但若首选位置会盖住场景里的人物立绘、另一侧不会，则换到另一侧，避免人物像“消失”了一样。
    fn dialog_pos(&self, p: &Page) -> (i32, i32) {
        if let Some((bx, by, ..)) = self.bubble_pos() {
            return (bx, by);
        }
        let (vw, vh) = self.view;
        let x = (if self.left { 16 } else { 176 }) + (vw - 640) / 2;
        // 原作 FUN_0042b0c8 → 人物 +0x20 = 脚 − 64，图顶端：> (480 − 40) / 2 = 220 为下方人物
        let speaker_low = if let Some(y) = self.speaker_y {
            y > 240
        } else {
            p.person.and_then(|id| self.actors.iter().find(|a| a.id == id))
                .map(|a| self.screen_pos(a.x, a.y).1 - 64 > 220).unwrap_or(false)
        };
        let (top, bottom) = (56, vh - 162);
        let pref = if speaker_low { top } else { bottom };
        let alt = if speaker_low { bottom } else { top };
        let covers_actor = |wy: i32| self.actors.iter().any(|a| {
            let (sx, sy) = self.screen_pos(a.x, a.y);
            let (ax, ay) = (sx, sy - 64);
            ax < x + 448 && ax + 48 > x && ay < wy + 96 && ay + 64 > wy
        });
        if covers_actor(pref) && !covers_actor(alt) { (x, alt) } else { (x, pref) }
    }
}

/// 窗口底纹（高清重置）：48×48 飞鸟云纹，三档灰；'0' 底、'1' 暗纹、'2' 高光
pub const WINDOW_TILE: [&str; 48] = [
    "000000000000000000022222222220000000000000000000",
    "000000000100000222200000000002211000002000010000",
    "000001112100022000002222222200000110002111210000",
    "000021022102200022220000000022210001102200200000",
    "000221000220002200000000000000001100010000222210",
    "001111002000220000000000000000000011001100111210",
    "001000020022000000000000000000000000110010000210",
    "001200200200000000000000000000000000001001021210",
    "000202002000000000000000000000000000000100122010",
    "011102020000000000000000000000000000000010111110",
    "000020021000000000000000000000000000002210010000",
    "000200202100000000000000000000000000021101010000",
    "000202002110000000000000000000000002211100101000",
    "002002000201000000000000000000000221112110101000",
    "002020000210100000000000000000022110121100010100",
    "002020000201010000000000000000211001211000010100",
    "020020000200110000000000000022101122100210010010",
    "020200000201011000000000002211011210022100001010",
    "020200000020101000000000221110112100201000001010",
    "200200000020011000000002110101011001010000001001",
    "202000000020101000000021101010000010100000000101",
    "202000000020011000000211010100000001100000000101",
    "202000000002001100002110101010100000010000000101",
    "202000000002000100002101010000000001100000000101",
    "202000000000200100021010101010100010000000000101",
    "202000000022222200021101010000000100000000000101",
    "202000022200000220211010101010011000000000000101",
    "202000000100000002211101010000000100000000000101",
    "200200001100000000211110101000001000000000001001",
    "020200000011000000000111010000010000000000001010",
    "020200000010101010000011100000110000000000001010",
    "020020000001010100000000110001000000000000010010",
    "002020000000111110000000000010000000000000010100",
    "002020000000111101000000001100022000000000010100",
    "002002000000011110100010110022000000000000100100",
    "000202000000011101010101011100110112000000101000",
    "000200200000001110111110111111111011000001001000",
    "000020200000000011111111111100011111000010010000",
    "022202020000000001200011111000000111000100122210",
    "001202002000000002011110000000000000001001111210",
    "001000200220000020100000000000000000010010000210",
    "001000020002000002010000000000000000100100000210",
    "002221001100220000000000000000000011001100222210",
    "011021022110001110000000000000011100012100200110",
    "000001012101100001110000000011100001102100200000",
    "000002222100011100001111111100001110002222210000",
    "000011111100000011100000000001110000001111110000",
    "000000000000000000011111111110000000000000000000",
];
/// 飞鸟云纹目标色（参考 6.5 新引擎默认底纹）：亮底 240、暗纹 224，高光与底同色形成轻对比
const WINDOW_TILE_COLORS: [[u8; 3]; 3] = [[240, 240, 240], [224, 224, 224], [240, 240, 240]];

fn window_pattern(scr: &Screen) -> Pic {
    let tones = WINDOW_TILE_COLORS.map(|c| palette::nearest(&scr.pal, c));
    let mut px = Vec::with_capacity(48 * 48);
    for row in WINDOW_TILE {
        for ch in row.bytes() {
            px.push(tones[(ch - b'0') as usize]);
        }
    }
    Pic::new(48, 48, px)
}

/// 窗口（原作 FUN_004752f2 为 32×48 底纹）：平铺 48×48 飞鸟云纹，右·下 3px 灰色阴影，上·左 1px 亮边
pub fn frame_box(scr: &mut Screen, x: i32, y: i32, w: i32, h: i32) {
    let tile = window_pattern(scr);
    let mut ty = y;
    while ty < y + h {
        let mut tx = x;
        while tx < x + w {
            scr.blit_rect(&tile, 0, 0, (x + w - tx).min(48), (y + h - ty).min(48), tx, ty, None);
            tx += 48;
        }
        ty += 48;
    }
    for k in 0..3 {
        let c = 24 + k as u8 * 2; // 灰阶阴影：144 / 112 / 80
        scr.fill(x + k, y + h + k, w, 1, c);
        scr.fill(x + w + k, y + k, 1, h + 2, c);
    }
    scr.fill(x, y - 1, w, 1, 18);
    scr.fill(x - 1, y - 1, 1, h + 1, 18);
}

/// 窗口文字颜色（原作 0x1f = 黑色），姓名颜色（深红）
pub const TEXT: u8 = 0x1F;
pub const NAME: u8 = 62;

/// 绘制文字（EUC-KR）。col = 调色板编号（非窗口文字色则带阴影）
/// 放大 k 倍书写的文字（边框 col_edge）
pub fn draw_text_big(scr: &mut Screen, f: &Font, x: i32, y: i32, s: &str, k: i32, col: u8, col_edge: u8) {
    let (b, _, _) = encoding_rs::GBK.encode(s);
    for (dx, dy, c) in [(-2, 0, col_edge), (2, 0, col_edge), (0, -2, col_edge), (0, 2, col_edge), (0, 0, col)] {
        let mut cx = x;
        for code in font::codes(&b) {
            if let Some((w, rows)) = f.glyph(code) {
                for (r, bits) in rows.iter().enumerate() {
                    for bx in 0..w {
                        if bits & (0x8000 >> bx) != 0 {
                            scr.fill(cx + bx * k + dx, y + r as i32 * k + dy, k, k, c);
                        }
                    }
                }
                cx += w * k;
            } else {
                cx += if code >= 0x100 { 16 * k } else { 8 * k };
            }
        }
    }
}

fn char_width(c: char) -> i32 {
    match c {
        '−' | '\n' | '\r' | '\t' => 8,
        c if c.is_ascii() => 8,
        _ => 16,
    }
}

/// 文字宽度（英数字 8，全角·韩文 16）
pub fn text_width(s: &str) -> i32 {
    s.chars().map(char_width).sum()
}

/// 紧凑小号文字宽度（模式 4：英数字 6，全角 16）
pub fn text_width_compact(s: &str) -> i32 {
    s.chars().map(|c| if c.is_ascii() { 6 } else { char_width(c) }).sum()
}

fn is_closing_punct(c: char) -> bool {
    matches!(c, '.' | ',' | '!' | '?' | ':' | ';' | ')' | ']' | '}' | '。' | '，' | '！' | '？' | '…' | '』' | '」' | '】' | '〉' | '》')
}

fn ends_sentence(s: &str) -> bool {
    s.trim_end()
        .chars()
        .last()
        .is_some_and(|c| matches!(c, '.' | '!' | '?' | '。' | '！' | '？' | '…' | '~' | ':' | ')' | '"' | '\'' | '』' | '」' | '】'))
}

fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_sp = false;
    for c in s.trim().chars() {
        let sp = c == ' ' || c == '\u{3000}';
        if sp {
            if !prev_sp {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
        prev_sp = sp;
    }
    out
}

/// 对话·旁白·字幕换行：若所有行已不超过 max_w 则保持原换行，
/// 仅当存在超出时才按词组（空格）·标点禁则自动换行到 max_w 内
pub fn wrap_lines(lines: &[String], max_w: i32) -> Vec<String> {
    if lines.iter().all(|l| text_width(l) <= max_w) {
        return lines.to_vec();
    }
    let mut paras: Vec<String> = Vec::new();
    let mut join_next = false;
    for raw in lines {
        let clean = collapse_spaces(raw);
        if clean.is_empty() {
            join_next = false;
            continue;
        }
        let was_long = text_width(raw) > max_w;
        if join_next {
            if let Some(last) = paras.last_mut() {
                last.push(' ');
                last.push_str(&clean);
            }
        } else {
            paras.push(clean);
        }
        join_next = was_long && !ends_sentence(raw);
    }

    let mut out = Vec::new();
    for para in paras {
        if text_width(&para) <= max_w {
            out.push(para);
            continue;
        }
        let mut cur = String::new();
        let mut cur_w = 0;
        for ch in para.chars() {
            if cur.is_empty() && ch == ' ' {
                continue;
            }
            let cw = char_width(ch);
            if cur_w + cw > max_w && !cur.is_empty() {
                if ch == ' ' {
                    out.push(std::mem::take(&mut cur));
                    cur_w = 0;
                    continue;
                }
                let sp_split = cur.rfind(' ').filter(|&idx| text_width(&cur[..idx]) >= max_w / 3);
                if let Some(idx) = sp_split {
                    let head = cur[..idx].trim_end().to_string();
                    let tail = cur[idx + 1..].trim_start().to_string();
                    out.push(head);
                    cur = tail;
                    cur.push(ch);
                    cur_w = text_width(&cur);
                } else if is_closing_punct(ch) && cur.chars().count() >= 2 {
                    let prev = cur.pop().unwrap();
                    out.push(std::mem::take(&mut cur));
                    cur.push(prev);
                    cur.push(ch);
                    cur_w = text_width(&cur);
                } else {
                    out.push(std::mem::take(&mut cur));
                    cur.push(ch);
                    cur_w = cw;
                }
            } else {
                cur.push(ch);
                cur_w += cw;
            }
        }
        if !cur.trim().is_empty() {
            out.push(cur.trim_end().to_string());
        }
    }
    out
}

pub fn wrap_dialog_pages(pages: Vec<Page>, narration: bool) -> Vec<Page> {
    let mut out = Vec::with_capacity(pages.len());
    for p in pages {
        let (max_w, max_lines) = if narration {
            (320, 6)
        } else if p.face.is_some() || p.person.is_some() {
            (320, 4)
        } else {
            (384, 4)
        };
        let wrapped = wrap_lines(&p.lines, max_w);
        if wrapped.is_empty() {
            out.push(p);
        } else {
            for chunk in wrapped.chunks(max_lines) {
                out.push(Page {
                    person: p.person,
                    face: p.face,
                    name: p.name.clone(),
                    lines: chunk.to_vec(),
                });
            }
        }
    }
    out
}

fn draw_text_fx(scr: &mut Screen, f: &Font, x: i32, y: i32, s: &str, col: u8, fx: Option<(u8, u8)>) {
    let compact = matches!(fx, Some((4, _)));
    let mut cx = x;
    for raw in s.chars() {
        let ch = match raw {
            '−' => '-',
            '\n' | '\r' | '\t' => ' ',
            c => c,
        };
        if ch == ' ' || ch == '\u{3000}' {
            cx += if ch == ' ' { if compact { 6 } else { 8 } } else { 16 };
            continue;
        }
        let code = if ch.is_ascii() {
            Some(ch as u16)
        } else {
            let mut buf = [0u8; 4];
            let (b, _, had_err) = encoding_rs::GBK.encode(ch.encode_utf8(&mut buf));
            if !had_err && b.len() == 2 {
                Some(((b[0] as u16) << 8) | b[1] as u16)
            } else {
                None
            }
        };
        let adv = if ch.is_ascii() { if compact { 6 } else { 8 } } else { 16 };
        let bitmap = code.and_then(|c| f.glyph(c));
        if (scr.hires || bitmap.is_none()) && scr.draw_glyph(ch, cx, y, adv, col, fx) {
            cx += adv;
            continue;
        }
        let Some((w, rows)) = bitmap else {
            let w = adv;
            // 无位图字体时，CLI 清晰文字模式仍导出字符信息
            if scr.hires {
                let id = scr.text_begin(cx, y, w, ch, col, fx);
                scr.text_ghost(id, cx, y);
            }
            cx += w;
            continue;
        };
        // CLI 导出紧凑小号文字时保留紧凑格宽，避免位图 8px 字宽重叠
        if compact && scr.hires {
            let id = scr.text_begin(cx, y, adv, ch, col, fx);
            scr.text_ghost(id, cx, y);
            cx += adv;
            continue;
        }
        let id = scr.text_begin(cx, y, w, ch, col, fx);
        if let Some((2, edge)) = fx {
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                for (r, bits) in rows.iter().enumerate() {
                    for bx in 0..w {
                        if bits & (0x8000 >> bx) != 0 {
                            scr.text_px(id, cx + bx + dx, y + r as i32 + dy, edge);
                        }
                    }
                }
            }
        }
        for (r, bits) in rows.iter().enumerate() {
            for bx in 0..w {
                if bits & (0x8000 >> bx) != 0 {
                    let (px, py) = (cx + bx, y + r as i32);
                    if let Some((1, scol)) = fx {
                        scr.text_px(id, px + 1, py + 1, scol);
                    }
                    scr.text_px(id, px, py, col);
                }
            }
        }
        cx += if compact { adv } else { w };
    }
}

pub fn draw_text(scr: &mut Screen, f: &Font, x: i32, y: i32, s: &str, col: u8) {
    // 仅在暗色地图·顶部标题带上的亮色文字使用阴影（避免明亮对话框上的灰·蓝·红·深蓝文字叠加黑色阴影）
    let shadow = matches!(col, 0x12 | 251 | 0x45);
    draw_text_fx(scr, f, x, y, s, col, shadow.then_some((1, 31)));
}

/// 描边文字（原作 FUN_004110a1(1)：按单字记录，使清晰文字模式下也不会重叠晕开）
pub fn draw_text_outlined(scr: &mut Screen, f: &Font, x: i32, y: i32, s: &str, col: u8, edge: u8) {
    draw_text_fx(scr, f, x, y, s, col, Some((2, edge)));
}

/// 小号文字：Web 清晰文字模式按 mode 3 画成约 9px 细字 + 轻阴影（战场格子角落的辅助数字用）
pub fn draw_text_small(scr: &mut Screen, f: &Font, x: i32, y: i32, s: &str, col: u8, shadow: u8) {
    // 清晰文字模式使用更紧凑的 6px 英数格宽（模式 4），原版位图模式保持原格宽避免字形重叠
    if scr.hires {
        draw_text_fx(scr, f, x, y, s, col, Some((4, shadow)));
    } else {
        draw_text_fx(scr, f, x, y, s, col, Some((3, shadow)));
    }
}

#[cfg(test)]
mod tests {
    use super::super::key;
    use super::*;

    #[test]
    fn choice_pointer_confirms_only_tap_inside() {
        let mut st = Story::default();
        st.choices = vec!["甲".into(), "乙".into()];
        st.choice_sel = 0;
        let (x0, y0, _) = st.choice_box();
        let outside = (x0 - 10, y0 + 12);
        let second = (x0 + 12, y0 + 12 + 24 + 6);
        let mut mouse = Input { mouse: Some(second), hover: true, mouse_moved: true, ..Default::default() };
        assert_eq!(st.choose(&mouse), None);
        assert_eq!(st.choice_sel, 1);
        mouse.mouse_moved = false;
        mouse.pressed = key::UP;
        st.choose(&mouse);
        mouse.pressed = 0;
        st.choose(&mouse);
        assert_eq!(st.choice_sel, 0);
        assert_eq!(st.choose(&Input { mouse: Some(outside), click: true, ..Default::default() }), None);
        assert_eq!(st.choose(&Input { mouse: Some(second), click: true, ..Default::default() }), None);
        // 抬手仍在框外：不选择
        assert_eq!(st.choose(&Input { mouse: Some(outside), tap: true, ..Default::default() }), None);
        // 系统取消手势：不选择
        assert_eq!(st.choose(&Input { mouse: Some(second), click: true, cancel: true, ..Default::default() }), None);
        // 抬手在第二项：选择 2
        assert_eq!(st.choose(&Input { mouse: Some(second), tap: true, ..Default::default() }), Some(2));
        // 键盘确认使用当前高亮
        st.choice_sel = 0;
        assert_eq!(st.choose(&Input { pressed: key::DECIDE, ..Default::default() }), Some(1));
    }

    #[test]
    fn dialog_moves_to_free_side_when_it_would_cover_story_actor() {
        let mut st = Story::default();
        st.view = (640, 480);
        st.map_w = 0;
        st.scroll = (0, 0);
        st.left = true;
        let page = Page { person: None, face: None, name: String::new(), lines: vec!["…".into()] };
        // 没有人物在下方时，按原作非下方说话人 → 窗口在下方。
        assert_eq!(st.dialog_pos(&page), (16, 318));
        let pic = Pic::new(48, 64, vec![1; 48 * 64]);
        let images = Rc::new([pic.clone(), pic.clone(), pic.clone(), pic]);
        st.actors.push(Actor { id: 7, sprite: 0, x: 43.0, y: 40.0, dir: 0, pose: 0, target: None, end_dir: 0, step: 0, images });
        let (sx, sy) = st.screen_pos(43.0, 40.0);
        assert!(sx < 16 + 448 && sx + 48 > 16 && sy - 64 < 318 + 96 && sy > 318, "测试人物应被下方窗口覆盖 {sx},{sy}");
        // 下方窗口会盖住人物、上方不会 → 自动移到上方，人物不会像消失一样。
        assert_eq!(st.dialog_pos(&page), (16, 56));
    }

    #[test]
    fn window_tile_is_48x48_three_tone_and_maps_to_palette() {
        assert_eq!(WINDOW_TILE.len(), 48);
        for row in WINDOW_TILE {
            assert_eq!(row.len(), 48);
            assert!(row.bytes().all(|b| (b'0'..=b'2').contains(&b)));
        }
        let mut scr = Screen::default();
        scr.pal[10] = [240, 240, 240];
        scr.pal[11] = [224, 224, 224];
        frame_box(&mut scr, 10, 20, 96, 48);
        assert_eq!(scr.px[20 * 640 + 10], 10, "底色应取最接近 240 的调色板色");
        let (row, col) = WINDOW_TILE.iter().enumerate()
            .find_map(|(y, r)| r.bytes().position(|b| b == b'1').map(|x| (y, x)))
            .expect("底纹应包含暗纹");
        assert_eq!(scr.px[(20 + row) * 640 + 10 + col], 11, "暗纹应取最接近 224 的调色板色");
        assert_eq!(scr.px[20 * 640 + 10 + 48], 10, "底纹应按 48px 平铺");
    }
}
