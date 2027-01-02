//! 选择出击武将（原作对话框 236“武将选择”，FUN_004606b3 / FUN_0045e119 / FUN_0046087d）。
//! 左上：候选板（U_SELECT.E5[3] 400×296）— 7 列，格 56×72，部队图 UNIT_MOV 第 6 帧，等级·姓名。
//!   已选武将半透明（FUN_0043230a 11/6），必须出击者变暗（FUN_00432a30 6）。
//!   右下两个排序按钮 (300,244)/(300,266) 88×16：“按部队属性” / “<等级>”→攻击力→精神力→防御力（每次按下切换）。
//! 中央：“出击武将  - n/max”。左下：出击板（U_SELECT.E5[4] 400×128）— 8 列 50×64，位置标记 U_SELECT[0..2]
//!   （必须出击位置为 2，最少人数（最大值的 2/3）以内为 1，其余为 0）。
//! 右侧：武将信息（头像、姓名、部队属性、Lv、武力·智力·统率力·敏捷性·运气、HP/MP/Exp/攻击力/精神力/防御力/爆发力/士气条、移动力）。
//! 决定：已选数量达到最大的 2/3 以上时才可（FUN_0045e0ee）。取消：清空已选（仅保留必须出击者）。
//! 原作使用 9pt Windows 字体，因此为适配 16px 字体，右侧信息栏布局略有不同。

use super::camp::SortieRule;
use super::screen::{Pic, Screen};
use super::story::{draw_text, draw_text_outlined, frame_box, text_width};
use super::{key, Assets, Engine, Pending};
use crate::palette::nearest;
use std::collections::HashMap;

/// 画面位置（对话框底图内部）
const LIST: (i32, i32) = (12, 26);
const PICK: (i32, i32) = (12, 344);
const COUNT_Y: i32 = 326;
const TABS: [(i32, i32); 2] = [(300, 244), (300, 266)];
const PAGE_SIZE: usize = 21;
const PAGE_BTN: [(i32, i32, i32, i32); 2] = [(24, 278, 64, 26), (184, 278, 64, 26)];
const OK_BTN: (i32, i32, i32, i32) = (436, 446, 88, 24);
const CANCEL_BTN: (i32, i32, i32, i32) = (532, 446, 88, 24);
const INFO_X: i32 = 420;

#[derive(Clone)]
pub struct SortieUi {
    /// 候选（原作顺序：必须出击者在前）
    pub pids: Vec<usize>,
    /// 显示顺序（候选编号）
    order: Vec<usize>,
    pub chosen: Vec<usize>,
    pub rule: SortieRule,
    /// 必须出击数量（候选前部）
    forced: usize,
    /// 信息栏显示的候选 / 键盘光标（显示格，候选数 = 决定，+1 = 取消）
    info: usize,
    cursor: usize,
    /// 排序（1 部队属性，2 等级，3 攻击力，4 精神力，5 防御力），第二个按钮指向的排序
    sort: u8,
    sort2: u8,
    bg: Option<Vec<Pic>>,
    sprites: HashMap<usize, Pic>,
    faces: HashMap<usize, Pic>,
    /// 若从本阵打开，则为出击块（正文, 节）
    pub depart: Option<(usize, usize)>,
    /// 键盘焦点在排序按钮区（0 按部队属性 / 1 第二个排序按钮）
    sort_focus: Option<u8>,
}

impl SortieUi {
    fn page_start(&self) -> usize {
        self.cursor.min(self.pids.len().saturating_sub(1)) / PAGE_SIZE * PAGE_SIZE
    }

    fn visible_slots(&self) -> std::ops::Range<usize> {
        let start = self.page_start();
        start..(start + PAGE_SIZE).min(self.pids.len())
    }
}

impl<A: Assets> Engine<A> {
    /// 出击候选与必须出击数量（原作 FUN_0041aac4）：曹操若不在不可列表中则必须出击，
    /// 接着是必须出击列表中已加入的武将，然后是未禁止且已加入的武将。最大 = max(规则最大值, 必须数)
    fn sortie_candidates(&self, rule: &SortieRule) -> (Vec<usize>, usize, usize) {
        let roster = if self.roster.is_empty() { vec![0] } else { self.roster.clone() };
        let mut pids = Vec::new();
        if !rule.excluded.contains(&0) && roster.contains(&0) {
            pids.push(0);
        }
        for &p in &rule.forced {
            if roster.contains(&p) && !pids.contains(&p) {
                pids.push(p);
            }
        }
        let forced = pids.len();
        for &p in &roster {
            if !pids[..forced].contains(&p) && !rule.excluded.contains(&p) {
                pids.push(p);
            }
        }
        (pids, forced, rule.max.max(forced).min(15))
    }

    /// 不选直接决定（测试自动推进·无画面）：必须出击 + 从前往后直到最大值
    pub fn auto_sortie(&self, rule: &SortieRule) -> Vec<usize> {
        let (pids, _, max) = self.sortie_candidates(rule);
        pids.into_iter().take(max).collect()
    }

    /// 打开出击选择。没有可选择项时（必须出击 = 最大值）直接返回 Some(出击武将)
    /// depart = 本阵出击块（正文, 节）：决定后执行，取消则回本阵（原作 FUN_0041aac4 返回假 → 保持本阵）
    pub fn open_sortie(&mut self, rule: SortieRule, depart: Option<(usize, usize)>) -> Option<Vec<usize>> {
        let (pids, forced, max) = self.sortie_candidates(&rule);
        if forced >= max {
            return Some(pids[..forced].to_vec());
        }
        let chosen: Vec<usize> = pids[..forced].to_vec();
        let mut rule = rule;
        // 候选少于最大值时，以候选数为最大值（FUN_0045e119）
        rule.max = max.min(pids.len()).min(15);
        let mut ui = SortieUi {
            order: (0..pids.len()).collect(),
            pids,
            chosen,
            rule,
            forced,
            info: 0,
            cursor: 0,
            sort: self.sortie_sort.0,
            sort2: self.sortie_sort.1,
            bg: None,
            sprites: HashMap::new(),
            faces: HashMap::new(),
            depart,
            sort_focus: None,
        };
        self.sort_sortie(&mut ui);
        self.sortie_ui = Some(ui);
        None
    }

    /// 排序（原作 FUN_0045fe9c → FUN_0045ddc3 插入排序，大值在前）
    fn sort_sortie(&mut self, ui: &mut SortieUi) {
        let keys: Vec<i32> = ui
            .pids
            .iter()
            .map(|&p| {
                let o = self.officer(p);
                match ui.sort {
                    // FUN_00407c62：兵种表（0x48F430）越靠前越大，同兵种按职业阶段
                    1 => {
                        const ORDER: [u8; 27] = [25, 0, 18, 13, 3, 4, 1, 2, 7, 15, 14, 6, 12, 16, 17, 5, 11, 8, 10, 9, 19, 20, 23, 24, 21, 22, 26];
                        let g = if o.job < 0x27 { o.job / 3 } else if o.job < 0x35 { o.job - 0x1a } else { 0x1b };
                        let pos = ORDER.iter().position(|&x| x == g).unwrap_or(27) as i32;
                        (27 - pos) * 3 + if o.job < 0x27 { (o.job % 3) as i32 } else { 0 }
                    }
                    2 => o.level as i32,
                    3 => o.value(&self.items, 0) as i32,
                    4 => o.value(&self.items, 2) as i32,
                    5 => o.value(&self.items, 1) as i32,
                    _ => -(p as i32),
                }
            })
            .collect();
        let mut order: Vec<usize> = (0..ui.pids.len()).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(keys[i]));
        ui.order = order;
    }

    /// 读取图片（U_SELECT、部队图、头像）。尚未就绪则 Err
    fn load_sortie(&mut self, ui: &mut SortieUi) -> Result<(), Pending> {
        if ui.bg.is_none() {
            let sizes = [(50, 50), (50, 50), (50, 50), (400, 296), (400, 128)];
            let mut v = Vec::new();
            for (i, (w, h)) in sizes.into_iter().enumerate() {
                v.push(Pic::new(w, h, self.packs.get(&mut self.assets, "U_SELECT.E5", i)?.unwrap_or_default()));
            }
            ui.bg = Some(v);
        }
        let visible = ui.visible_slots().map(|slot| ui.pids[ui.order[slot]]);
        for p in visible.chain(ui.chosen.iter().copied()) {
            if !ui.sprites.contains_key(&p) {
                let o = self.officer(p);
                let idx = super::battle::sprite_index(p, o.job, super::battle::Side::Player);
                let d = self.packs.get(&mut self.assets, "UNIT_MOV.E5", idx)?.unwrap_or_default();
                let frame = d.get(0x3600..0x3600 + 0x900).map(|f| f.to_vec()).unwrap_or_default();
                ui.sprites.insert(p, Pic::new(48, 48, frame));
            }
        }
        let p = ui.pids.get(ui.info).copied().unwrap_or(0);
        if !ui.faces.contains_key(&p) {
            let face = self.face_of(p);
            let d = self.packs.get(&mut self.assets, "FACE.E5", face as usize)?.unwrap_or_default();
            ui.faces.insert(p, Pic::face(face, d));
        }
        Ok(())
    }

    fn can_depart(ui: &SortieUi) -> bool {
        ui.chosen.len() >= ui.rule.max * 2 / 3
    }

    fn toggle_sortie(&mut self, ui: &mut SortieUi, k: usize) {
        let p = ui.pids[k];
        ui.info = k;
        if k < ui.forced {
            return;
        }
        if ui.chosen.contains(&p) {
            ui.chosen.retain(|&x| x != p);
            self.sounds.push(super::Sound::Effect("SE01.WAV".into()));
        } else if ui.chosen.len() < ui.rule.max {
            ui.chosen.push(p);
            self.sounds.push(super::Sound::Effect("SE02.WAV".into()));
        }
    }

    /// 出击选择输入。决定 Some(Some(所选武将)), 取消 Some(None)（仅从本阵打开时）
    pub fn update_sortie(&mut self) -> Option<Option<Vec<usize>>> {
        let mut ui = self.sortie_ui.take()?;
        let start = ui.page_start();
        let inp = self.input.clone();
        let n = ui.pids.len();
        let cell = |slot: usize| (LIST.0 + (slot % 7) as i32 * 56 + 8, LIST.1 + (slot / 7) as i32 * 72 + 8);
        let inside = |(mx, my): (i32, i32), (x, y, w, h): (i32, i32, i32, i32)| mx >= x && mx < x + w && my >= y && my < y + h;
        if let Some(m) = super::ui::hover_selection(&inp) {
            for slot in ui.visible_slots() {
                let (x, y) = cell(slot - start);
                if inside(m, (x, y, 56, 64)) {
                    ui.cursor = slot;
                    ui.info = ui.order[slot];
                }
            }
        }
        let mut done = None;
        let mut cancelled = false;
        let mut act = |eng: &mut Self, ui: &mut SortieUi, target: usize| {
            if target < n {
                eng.toggle_sortie(ui, ui.order[target]);
            } else if target == n {
                if Self::can_depart(ui) {
                    eng.sounds.push(super::Sound::Effect("SE02.WAV".into()));
                    done = Some(ui.chosen.clone());
                }
            } else {
                // 取消（原作 FUN_0045f7f4：清空已选并关闭 → 本阵）。从本阵之外打开时仅清空已选
                ui.chosen.truncate(ui.forced);
                eng.sounds.push(super::Sound::Effect("SE01.WAV".into()));
                if ui.depart.is_some() {
                    cancelled = true;
                }
            }
        };
        if inp.tap {
            if let Some(m) = inp.mouse {
                for slot in ui.visible_slots() {
                    let (x, y) = cell(slot - start);
                    if inside(m, (x, y, 56, 64)) {
                        act(self, &mut ui, slot);
                    }
                }
                if n > PAGE_SIZE {
                    if inside(m, PAGE_BTN[0]) {
                        ui.cursor = start.saturating_sub(PAGE_SIZE);
                    } else if inside(m, PAGE_BTN[1]) && start + PAGE_SIZE < n {
                        ui.cursor = start + PAGE_SIZE;
                    }
                }
                // 出击板：点击则移除
                for i in 0..ui.chosen.len() {
                    let (x, y) = (PICK.0 + (i % 8) as i32 * 50, PICK.1 + (i / 8) as i32 * 64);
                    if inside(m, (x, y, 50, 64)) {
                        if let Some(k) = ui.pids.iter().position(|&p| p == ui.chosen[i]) {
                            self.toggle_sortie(&mut ui, k);
                        }
                        break;
                    }
                }
                // 排序按钮（原作 FUN_00460063：第二个按钮若已选中则切到下一个排序）
                for (t, &(tx, ty)) in TABS.iter().enumerate() {
                    if inside(m, (LIST.0 + tx, LIST.1 + ty, 88, 16)) {
                        if t == 1 && (2..6).contains(&ui.sort) {
                            ui.sort2 = if ui.sort2 >= 5 { 2 } else { ui.sort2 + 1 };
                        }
                        ui.sort = if t == 0 { 1 } else { ui.sort2 };
                        self.sortie_sort = (ui.sort, ui.sort2);
                        self.sort_sortie(&mut ui);
                        self.sounds.push(super::Sound::Effect("SE02.WAV".into()));
                    }
                }
                if inside(m, OK_BTN) {
                    act(self, &mut ui, n);
                } else if inside(m, CANCEL_BTN) {
                    act(self, &mut ui, n + 1);
                }
            }
        } else {
            // 键盘：格移动（最后一行下方 = 决定·取消）；Tab 切到排序按钮区
            let total = n + 2;
            let p = inp.pressed;
            if p & key::TAB != 0 {
                ui.sort_focus = match ui.sort_focus { None => Some(0), Some(0) => Some(1), _ => None };
            } else if let Some(sf) = ui.sort_focus {
                if p & (key::LEFT | key::RIGHT) != 0 {
                    ui.sort_focus = Some((sf + 1) % 2);
                }
                if p & key::DECIDE != 0 {
                    let t = sf as usize;
                    if t == 1 && (2..6).contains(&ui.sort) {
                        ui.sort2 = if ui.sort2 >= 5 { 2 } else { ui.sort2 + 1 };
                    }
                    ui.sort = if t == 0 { 1 } else { ui.sort2 };
                    self.sortie_sort = (ui.sort, ui.sort2);
                    self.sort_sortie(&mut ui);
                    self.sounds.push(super::Sound::Effect("SE02.WAV".into()));
                }
                if p & key::CANCEL != 0 {
                    ui.sort_focus = None;
                }
            } else {
                if p & key::PAGEUP != 0 {
                    ui.cursor = start.saturating_sub(PAGE_SIZE);
                }
                if p & key::PAGEDOWN != 0 && start + PAGE_SIZE < n {
                    ui.cursor = start + PAGE_SIZE;
                }
                if p & key::RIGHT != 0 {
                    ui.cursor = (ui.cursor + 1) % total;
                }
                if p & key::LEFT != 0 {
                    ui.cursor = (ui.cursor + total - 1) % total;
                }
                if p & key::DOWN != 0 {
                    ui.cursor = if ui.cursor + 7 < n { ui.cursor + 7 } else if ui.cursor < n { n } else { ui.cursor };
                }
                if p & key::UP != 0 {
                    ui.cursor = if ui.cursor >= n { n.saturating_sub(1) } else { ui.cursor.saturating_sub(7) };
                }
                if ui.cursor < n {
                    ui.info = ui.order[ui.cursor];
                }
                if p & key::DECIDE != 0 {
                    let c = ui.cursor;
                    act(self, &mut ui, c);
                }
                if p & key::CANCEL != 0 {
                    act(self, &mut ui, n + 1);
                }
            }
        }
        if done.is_some() {
            return Some(done);
        }
        if cancelled {
            return Some(None);
        }
        if ui.cursor < n {
            ui.info = ui.order[ui.cursor];
        }
        let _ = self.load_sortie(&mut ui);
        self.sortie_ui = Some(ui);
        None
    }

    pub fn render_sortie(&mut self) {
        let Some(ui) = self.sortie_ui.as_ref() else { return };
        let Some(f) = self.font.as_ref() else { return };
        let Some(bg) = &ui.bg else { return };
        let mark = self.mark_data.clone();
        let items = self.items.clone();
        let jobs = self.jobs.clone();
        let inp = self.input.clone();
        let hover_m = super::ui::hover_mouse(&inp);
        let pal = self.screen.pal;
        let hit = |(mx, my): (i32, i32), (x, y, w, h): (i32, i32, i32, i32)| mx >= x && mx < x + w && my >= y && my < y + h;
        let hover_tab = hover_m.and_then(|m| TABS.iter().position(|&(tx, ty)| hit(m, (LIST.0 + tx, LIST.1 + ty, 88, 16))));
        let hover_ok = hover_m.is_some_and(|m| hit(m, OK_BTN));
        let hover_cancel = hover_m.is_some_and(|m| hit(m, CANCEL_BTN));
        let scr = &mut self.screen;
        let white = nearest(&pal, [255, 255, 255]);
        let black = nearest(&pal, [0, 0, 0]);
        let gray = nearest(&pal, [192, 192, 192]);
        let dark = nearest(&pal, [96, 96, 96]);
        let title = nearest(&pal, [0, 0, 128]);
        // 底窗与标题带
        frame_box(scr, 4, 2, 632, 476);
        scr.fill(6, 4, 628, 20, title);
        draw_text(scr, f, 14, 6, "武将选择", white);
        // 候选板
        scr.blit(&bg[3], LIST.0, LIST.1, None);
        // 变暗（原作 FUN_00432a30 6：每通道 4 位 −6）
        let darken: Vec<u8> = (0..256usize).map(|c| if c == 0 { 0 } else { nearest(&pal, [pal[c][0].saturating_sub(96), pal[c][1].saturating_sub(96), pal[c][2].saturating_sub(96)]) }).collect();
        for (slot, index) in ui.visible_slots().enumerate() {
            let k = ui.order[index];
            let p = ui.pids[k];
            let (x, y) = (LIST.0 + (slot % 7) as i32 * 56 + 8, LIST.1 + (slot / 7) as i32 * 72 + 8);
            let chosen = ui.chosen.contains(&p);
            if let Some(sp) = ui.sprites.get(&p) {
                for yy in 0..48 {
                    for xx in 0..48 {
                        let mut c = sp.px[yy * 48 + xx];
                        if c == 0 {
                            continue;
                        }
                        if k < ui.forced {
                            c = darken[c as usize];
                        }
                        let (dx, dy) = (x + xx as i32, y + yy as i32);
                        if chosen {
                            // 半透明（原作 FUN_0043230a：亮度 l，u = 11·(256 − 6l)/16，底·u + 图·(256 − 10u/16) / 256，4 位）
                            let bgc = scr.px[(dy as usize) * 640 + dx as usize];
                            let (s, b) = (pal[c as usize], pal[bgc as usize]);
                            let l = (s[0] as u32 / 16 + s[1] as u32 / 16 + s[2] as u32 / 16) / 3;
                            let u = 11 * (256 - l * 6) >> 4;
                            let mix = |i: usize| (((b[i] as u32 / 16) * u + (s[i] as u32 / 16) * (256 - (u * 10 >> 4))) >> 8).min(15) as u8 * 17;
                            c = nearest(&pal, [mix(0), mix(1), mix(2)]);
                        }
                        scr.fill(dx, dy, 1, 1, c);
                    }
                }
            }
            // 等级（边框色：未选 0x3A，必须 0x28，已选 0x1F）与姓名（以 48px 部队图居中）
            let o = self.officers.get(&p).cloned();
            let lv = o.as_ref().map_or(1, |o| o.level);
            let edge = if !chosen { 0x3A } else if k < ui.forced { 0x28 } else { 0x1F };
            draw_text_outlined(scr, f, x, y + 28, &format!("{lv}"), 0x12, edge);
            let name: String = self.persons.get(p).map_or("", |x| x.name.as_str()).chars().filter(|c| !c.is_ascii_digit()).collect();
            let name = if text_width(&name) > 56 { name.chars().take(3).collect() } else { name };
            let w = text_width(&name);
            draw_text_outlined(scr, f, x + (48 - w) / 2, y + 48, &name, 0x12, black);
        }
        if ui.pids.len() > PAGE_SIZE {
            let page = ui.page_start() / PAGE_SIZE + 1;
            let pages = ui.pids.len().div_ceil(PAGE_SIZE);
            draw_text(scr, f, 106, 283, &format!("{page}/{pages}"), white);
            for (i, &(x, y, w, h)) in PAGE_BTN.iter().enumerate() {
                let enabled = if i == 0 { page > 1 } else { page < pages };
                etched(scr, x, y, w, h, white, dark);
                draw_text(scr, f, x + 8, y + 5, ["上页", "下页"][i], if enabled { white } else { gray });
            }
        }
        // 排序按钮
        let labels = ["按部队属性", "<等级>", "<攻击力>", "<精神力>", "<防御力>"];
        for (t, &(tx, ty)) in TABS.iter().enumerate() {
            let (x, y) = (LIST.0 + tx, LIST.1 + ty);
            for yy in 0..16 {
                for xx in 0..88 {
                    let i = ((y + yy) as usize) * 640 + (x + xx) as usize;
                    scr.set_index(i, darken[scr.px[i] as usize]);
                }
            }
            let (label, mode) = if t == 0 { (labels[0], 1) } else { (labels[(ui.sort2 as usize).clamp(2, 5) - 1], ui.sort2) };
            let col = if ui.sort == mode { 0x12 } else { 0x18 };
            draw_text(scr, f, x + 4, y, label, col);
            if hover_tab == Some(t) {
                super::ui::hover_frame(scr, x + 1, y + 1, 86, 14, nearest(&pal, [174, 182, 192]));
            }
        }
        // 出击数
        draw_text(scr, f, PICK.0, COUNT_Y, &format!("出击武将  - {:2}/{:2}", ui.chosen.len(), ui.rule.max), super::story::TEXT);
        // 出击板与位置标记
        scr.blit(&bg[4], PICK.0, PICK.1, None);
        for i in 0..ui.rule.max {
            let img = if i < ui.forced { 2 } else if i < ui.rule.max * 2 / 3 { 1 } else { 0 };
            scr.blit(&bg[img], PICK.0 + (i % 8) as i32 * 50, PICK.1 + (i / 8) as i32 * 64 + 13, Some(0));
        }
        for (i, p) in ui.chosen.iter().enumerate() {
            if let Some(sp) = ui.sprites.get(p) {
                scr.blit(sp, PICK.0 + (i % 8) as i32 * 50 + 1, PICK.1 + (i / 8) as i32 * 64 + 1, Some(0));
            }
        }
        // 键盘光标
        let n = ui.pids.len();
        if ui.cursor < n {
            let slot = ui.cursor - ui.page_start();
            let (x, y) = (LIST.0 + (slot % 7) as i32 * 56 + 8, LIST.1 + (slot / 7) as i32 * 72 + 8);
            rect(scr, x - 2, y - 2, 52, 68, white);
        }
        // 武将信息
        let p = ui.pids.get(ui.info).copied().unwrap_or(0);
        let o = self.officers.get(&p).cloned().unwrap_or_else(|| crate::officer::Officer::from_data(p, &[0; 32]));
        let x0 = INFO_X;
        etched(scr, x0, 30, 212, 408, white, dark);
        scr.fill(x0 + 8, 22, 80, 16, gray);
        draw_text(scr, f, x0 + 10, 22, "武将情报", super::story::TEXT);
        if let Some(face) = ui.faces.get(&p) {
            scr.blit(face, x0 + 8, 44, None);
        }
        let name = self.persons.get(p).map(|x| x.name.clone()).unwrap_or_default();
        draw_text(scr, f, x0 + 80, 46, &name, super::story::NAME);
        draw_text(scr, f, x0 + 80, 68, self.job_names.get(o.job as usize).map_or("", |s| s.as_str()), super::story::TEXT);
        draw_text(scr, f, x0 + 80, 90, &format!("Lv {}", o.level), super::story::TEXT);
        // 武力·智力·统率·敏捷·运气以武将当前基础值（已计果实）的 2 倍显示（原作 FUN_0040743a 参数 1 — 出击 FUN_0047a5e3）
        let ps = o.base;
        // 武力·智力·统率力 / 敏捷性·运气（原作 +18 武力，+19 统率，+20 智力，+21 敏捷，+22 运气）
        for (i, (label, v)) in [("武力", ps[0]), ("智力", ps[2]), ("统率", ps[1]), ("敏捷", ps[3]), ("运气", ps[4])].map(|(l, v)| (l, v as u32 * 2)).into_iter().enumerate() {
            let (x, y) = (x0 + 8 + (i / 3) as i32 * 104, 130 + (i % 3) as i32 * 18);
            draw_text(scr, f, x, y, label, super::story::TEXT);
            draw_text(scr, f, x + 40, y, &format!("{v:3}"), super::story::TEXT);
        }
        // 条（原作 FUN_0046342f：HP 花纹 0x80 /500，MP 0x40 /250，Exp 0x140 /100，其余 0xC0 /400）
        let mv = jobs.get(o.job as usize * 27).copied().unwrap_or(0) as u16 + o.equip_bonus(&items, 7);
        let rows: [(&str, Option<usize>, i32, i32, String); 9] = [
            ("HP", Some(0x80), o.hp_max(&items) as i32, 500, format!("{}", o.hp_max(&items))),
            ("MP", Some(0x40), o.mp_max(&items) as i32, 250, format!("{}", o.mp_max(&items))),
            ("Exp", Some(0x140), o.exp as i32, 100, if o.exp == 0xFF { "MAX".into() } else { format!("{}", o.exp) }),
            ("攻击力", Some(0xC0), o.value(&items, 0) as i32, 400, format!("{}", o.value(&items, 0))),
            ("精神力", Some(0xC0), o.value(&items, 2) as i32, 400, format!("{}", o.value(&items, 2))),
            ("防御力", Some(0xC0), o.value(&items, 1) as i32, 400, format!("{}", o.value(&items, 1))),
            ("爆发力", Some(0xC0), o.value(&items, 3) as i32, 400, format!("{}", o.value(&items, 3))),
            ("士气", Some(0xC0), o.value(&items, 4) as i32, 400, format!("{}", o.value(&items, 4))),
            ("移动力", None, 0, 0, format!("{mv}")),
        ];
        for (i, (label, pat, v, max, text)) in rows.iter().enumerate() {
            let y = 188 + i as i32 * 26;
            draw_text(scr, f, x0 + 8, y, label, super::story::TEXT);
            if let Some(pat) = pat {
                let (bx, by, bw) = (x0 + 64, y + 4, 100);
                scr.fill(bx, by, bw, 9, gray);
                rect(scr, bx - 1, by - 1, bw + 2, 11, dark);
                let w = (bw * (*v).clamp(0, *max) / (*max).max(1)).min(bw);
                for yy in 0..9 {
                    for xx in 0..w {
                        let c = mark.get(pat + (yy as usize % 8) * 8 + (xx as usize % 8)).copied().unwrap_or(0x12);
                        scr.fill(bx + xx, by + yy, 1, 1, if c == 0 { gray } else { c });
                    }
                }
            }
            let tw = text.chars().count() as i32 * 8;
            draw_text(scr, f, x0 + 204 - tw, y, text, super::story::TEXT);
        }
        // 决定（不足则变灰）· 取消
        let ok = Self::can_depart(ui);
        for (b, label, on, focus) in [(OK_BTN, "确认", ok, ui.cursor == n), (CANCEL_BTN, "取消", true, ui.cursor == n + 1)] {
            frame_box(scr, b.0, b.1, b.2, b.3);
            let hov = on && if b == OK_BTN { hover_ok } else { hover_cancel };
            if hov {
                super::ui::hover_frame(scr, b.0 + 1, b.1 + 1, b.2 - 2, b.3 - 2, nearest(&pal, [154, 158, 164]));
            }
            if focus {
                rect(scr, b.0 + 2, b.1 + 2, b.2 - 4, b.3 - 4, white);
            }
            draw_text(scr, f, b.0 + (b.2 - 32) / 2, b.1 + 4, label, if on { super::story::TEXT } else { dark });
        }
    }
}

pub(super) fn rect(scr: &mut Screen, x: i32, y: i32, w: i32, h: i32, c: u8) {
    scr.fill(x, y, w, 1, c);
    scr.fill(x, y + h - 1, w, 1, c);
    scr.fill(x, y, 1, h, c);
    scr.fill(x + w - 1, y, 1, h, c);
}

/// Windows 组合框边框（内凹双线）
pub(super) fn etched(scr: &mut Screen, x: i32, y: i32, w: i32, h: i32, light: u8, dark: u8) {
    rect(scr, x + 1, y + 1, w - 1, h - 1, light);
    rect(scr, x, y, w - 1, h - 1, dark);
}
