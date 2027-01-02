//! 金手指（可选修改器）：默认关闭；任何实际修改后自动开启并随存档持久化。
//! 未修改时不会改变原版数据、存档形状或任何原版规则；已修改存档读档后自动可用。

use super::assets::Assets;
use super::battle::Side;
use super::equip::STORE_MAX;
use super::screen::Screen;
use super::story::{draw_text, frame_box, TEXT};
use super::ui::{self, hover_frame};
use super::{key, Engine, Scene, Sound};
use crate::font::Font;
use crate::officer::{item_cat, item_name, Officer};
use crate::palette::nearest;
use std::rc::Rc;

pub const MAX_BASE: u8 = 50;
pub const MAX_STAT: u16 = 255;
pub const MIN_LEVEL: u8 = 1;
pub const MAX_LEVEL: u8 = 50;
pub const MAX_HP: u16 = 500;
pub const MAX_MP: u16 = 250;
pub const MAX_GOLD: i32 = 999_999;
pub const MAX_STAT_GROWTH: u8 = 4;
pub const MAX_HP_GROWTH: u8 = 10;
pub const MAX_MP_GROWTH: u8 = 10;
pub const MIN_MOVE: u8 = 1;
pub const MAX_MOVE: u8 = 10;
pub const MAX_TERRAIN_EFFECT: u8 = 20;
pub const MAX_TERRAIN_COST: u8 = 10;
pub const ITEM_COUNT: usize = 0x68;
pub const PERSON_LIMIT: usize = 512;
pub(super) const JOB_COUNT: usize = 53;
pub(super) const MOVE_ROWS: usize = 27;
pub const OFFICER_FIELDS: usize = 14;
pub const JOB_FIELDS: usize = 8;

pub const PAGE_OFFICER: usize = 0;
pub const PAGE_ITEM: usize = 1;
pub const PAGE_JOB: usize = 2;
pub const PAGE_TERRAIN: usize = 3;
pub const PAGE_JOIN: usize = 4;
pub const PAGE_COUNT: usize = 5;
const PAGE_LABELS: [&str; PAGE_COUNT] = ["武将", "道具", "兵种", "地形", "加入"];
const OFFICER_LABELS: [&str; OFFICER_FIELDS] = [
    "基础武力", "基础统率", "基础智力", "基础敏捷", "基础运气",
    "有效武力", "有效统率", "有效智力", "有效敏捷", "有效运气",
    "等级", "兵种", "最大HP", "最大MP",
];
const JOB_LABELS: [&str; JOB_FIELDS] = ["武力成长", "统率成长", "智力成长", "敏捷成长", "运气成长", "HP成长", "MP成长", "移动力"];

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}

pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    if b.len() % 2 != 0 {
        return None;
    }
    let val = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(b.len() / 2);
    for pair in b.chunks_exact(2) {
        out.push((val(pair[0])? << 4) | val(pair[1])?);
    }
    Some(out)
}

#[derive(Clone, Debug, Default)]
pub struct TrainerUi {
    /// 首次打开前的确认警告弹窗
    pub confirm: bool,
    /// 确认弹窗选择：0=确认打开，1=取消（默认取消）
    pub confirm_sel: usize,
    pub page: usize,
    pub searching: bool,
    pub officer_sel: usize,
    pub officer_row: usize,
    pub item_id: usize,
    pub item_lv: u8,
    pub inv_sel: usize,
    pub job_sel: usize,
    pub job_row: usize,
    pub terrain_row: usize,
    pub terrain_sel: usize,
    pub terrain_field: usize,
    pub join_sel: usize,
    pub message: String,
}

const WIN: (i32, i32, i32, i32) = (40, 14, 560, 456);
const TAB_X0: i32 = 52;
const TAB_Y: i32 = 44;
const TAB_W: i32 = 98;
const TAB_H: i32 = 24;
const SEARCH: (i32, i32, i32, i32) = (542, TAB_Y, 48, TAB_H);
const LIST_X: i32 = 52;
const LIST_W: i32 = 160;
const ITEM_LIST_W: i32 = 210;
const INV_X: i32 = 276;
const INV_W: i32 = 308;
const TERRAIN_LIST_X: i32 = 206;
const TERRAIN_LIST_W: i32 = 380;
const RX: i32 = 226;
const RW: i32 = 360;
const ROW_Y: i32 = 90;
const ROW_H: i32 = 21;
const LIST_ROWS: usize = 13;
const ADJ_Y: i32 = 408;
const ADJ_H: i32 = 26;
const ADJ_W: i32 = 80;
const ADJ_GAP: i32 = 6;
const ACT_Y: i32 = 440;
const ACT_H: i32 = 26;
const MSG_Y: i32 = 388;
const CONFIRM: (i32, i32, i32, i32) = (WIN.0 + 20, WIN.1 + 38, WIN.2 - 40, WIN.3 - 72);
const CONFIRM_LINES: [&str; 7] = [
    "打开金手指会严重影响游戏体验，请谨慎打开。",
    "· 首次实际修改数据时，会自动备份打开前的当前存档；",
    "  可在「读取存档」→「金手指备份」恢复。",
    "· 实际修改后，自动标记为已修改并锁定开启，无法关闭。",
    "· 修改后的存档使用新版格式，旧版本游戏无法读取（不兼容）。",
    "· 仅打开窗口但未修改时，关闭窗口仍保持原版状态。",
    "确认要打开金手指吗？",
];

fn inside((mx, my): (i32, i32), (rx, ry, rw, rh): (i32, i32, i32, i32)) -> bool {
    mx >= rx && mx < rx + rw && my >= ry && my < ry + rh
}

fn text_w(s: &str) -> i32 {
    s.chars().map(|c| if c.is_ascii() { 8 } else { 16 }).sum()
}

fn close_rect() -> (i32, i32, i32, i32) {
    (WIN.0 + WIN.2 - 104, ACT_Y, 80, ACT_H)
}

fn adj_rect(i: usize) -> (i32, i32, i32, i32) {
    (RX + i as i32 * (ADJ_W + ADJ_GAP), ADJ_Y, ADJ_W, ADJ_H)
}

fn act_rect(i: usize) -> (i32, i32, i32, i32) {
    (RX + i as i32 * 96, ACT_Y, 90, ACT_H)
}

fn confirm_rect(i: usize) -> (i32, i32, i32, i32) {
    let w = 132;
    let h = 28;
    let y = CONFIRM.1 + CONFIRM.3 - 40;
    let x1 = CONFIRM.0 + CONFIRM.2 - 14 - w;
    if i == 0 { (x1 - 12 - w, y, w, h) } else { (x1, y, w, h) }
}

fn top_of(sel: usize, len: usize, rows: usize) -> usize {
    if len <= rows {
        return 0;
    }
    let page = (sel / rows) * rows;
    page.min(len.saturating_sub(rows))
}

fn draw_button(scr: &mut Screen, f: &Font, r: (i32, i32, i32, i32), label: &str, enabled: bool, hover: bool, hc: u8) {
    frame_box(scr, r.0, r.1, r.2, r.3);
    if hover && enabled {
        hover_frame(scr, r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2, hc);
    }
    let c = if enabled { TEXT } else { 27 };
    draw_text(scr, f, r.0 + (r.2 - text_w(label)) / 2, r.1 + (r.3 - 16) / 2, label, c);
}

// DATA.E5 的 53 个兵种、27 组地形。拒绝整行截断和空表，避免读档后跳过原表加载。
pub(super) fn decode_tables(jobs: &str, terrain: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    if jobs.len() != JOB_COUNT * 27 * 2 || terrain.len() != MOVE_ROWS * 60 * 2 {
        return None;
    }
    Some((hex_decode(jobs)?, hex_decode(terrain)?))
}

fn terrain_cost_step(cur: u8, delta: i32) -> u8 {
    // 合法移动消耗：1..=10，以及 0xFF（不可通行）；按顺序循环
    let pos = if cur == 0xFF { 10 } else { (cur.clamp(1, MAX_TERRAIN_COST) as i32 - 1) as i32 };
    let n = (pos + delta.rem_euclid(11)).rem_euclid(11);
    if n == 10 { 0xFF } else { (n + 1) as u8 }
}

impl<A: Assets> Engine<A> {
    /// 金手指入口是否可用：已修改存档始终可用；未修改存档仅本次已打开或宿主偏好开启时可用
    pub fn trainer_available(&self) -> bool {
        self.trainer_on || self.trainer_open || self.trainer_pref
    }

    pub fn trainer_job_count(&self) -> usize {
        (self.jobs.len() / 27).min(JOB_COUNT)
    }

    pub fn trainer_move_rows(&self) -> usize {
        (self.terrain_tab.len() / 60).min(MOVE_ROWS)
    }

    pub fn trainer_person_limit(&self) -> usize {
        self.persons.len().min(PERSON_LIMIT)
    }

    /// 可编辑的武将：已加入的顺序 + 已存在但不在 roster 的武将
    pub fn trainer_officer_ids(&self) -> Vec<usize> {
        let mut v = self.roster.clone();
        if self.officers.len() == v.len() && v.iter().all(|p| self.officers.contains_key(p)) {
            return v;
        }
        let joined: std::collections::HashSet<_> = v.iter().copied().collect();
        let mut extra: Vec<usize> = self.officers.keys().copied().filter(|p| !joined.contains(p)).collect();
        extra.sort_unstable();
        v.extend(extra);
        v
    }

    /// 搜索结果用实际编号，武将页的列表下标与人物编号可能不同。
    pub fn trainer_search(&self, query: &str) -> Vec<(usize, String)> {
        let Some(ui) = self.trainer_ui.as_ref().filter(|ui| ui.searching) else {
            return Vec::new();
        };
        let query = query.trim();
        let number = query.parse::<usize>().ok();
        let ids = match ui.page {
            PAGE_OFFICER => self.trainer_officer_ids(),
            PAGE_ITEM => (0..ITEM_COUNT).collect(),
            PAGE_JOB => (0..self.trainer_job_count()).collect(),
            PAGE_TERRAIN => (0..30).collect(),
            PAGE_JOIN => (0..self.trainer_person_limit()).collect(),
            _ => return Vec::new(),
        };
        ids.into_iter().filter_map(|id| {
            let name = match ui.page {
                PAGE_OFFICER | PAGE_JOIN => self.persons.get(id).map(|p| p.name.clone()).unwrap_or_default(),
                PAGE_ITEM => item_name(&self.items, id as u8),
                PAGE_JOB => self.job_names.get(id).cloned().unwrap_or_else(|| format!("兵种{id}")),
                _ => self.terrain_names.get(id).cloned().unwrap_or_else(|| format!("地形{id}")),
            };
            (number == Some(id) || (number.is_none() && name.contains(query))).then_some((id, name))
        }).collect()
    }

    pub fn trainer_search_finish(&mut self, selected: Option<usize>) {
        let Some(mut ui) = self.trainer_ui.take() else { return };
        if ui.searching {
            ui.searching = false;
            if let Some(id) = selected {
                match ui.page {
                    PAGE_OFFICER => {
                        if let Some(index) = self.trainer_officer_ids().iter().position(|&p| p == id) {
                            ui.officer_sel = index;
                        }
                    }
                    PAGE_ITEM if id < ITEM_COUNT => {
                        ui.item_id = id;
                        ui.item_lv = ui.item_lv.clamp(1, self.trainer_item_max_level(id as u8));
                    }
                    PAGE_JOB if id < self.trainer_job_count() => ui.job_sel = id,
                    PAGE_TERRAIN if id < 30 => ui.terrain_sel = id,
                    PAGE_JOIN if id < self.trainer_person_limit() => ui.join_sel = id,
                    _ => {}
                }
                ui.message.clear();
            }
        }
        self.trainer_ui = Some(ui);
    }

    fn trainer_mark(&mut self, msg: &str) -> bool {
        // 重整存档在首次进入本阵时生成。编辑后让下一次本阵更新重新捕获，
        // 避免战败重整回到未修改的旧存档或丢掉本次编辑。
        if self.camp.is_some() {
            self.camp_snap = None;
        }
        if !self.trainer_on {
            self.trainer_on = true;
            self.trainer_open = false;
            if let Some(b) = self.trainer_pending_backup.take() {
                self.trainer_backup_out = Some(b);
            }
            self.log.push("金手指：已修改（自动开启）".into());
        }
        self.log.push(format!("金手指 {msg}"));
        true
    }

    /// 打开金手指窗口（本阵菜单调用；未启用入口时不打开）。
    /// 未修改存档首次打开时先显示确认警告；此时暂存一份修改前的完整中途存档，
    /// 只有第一次实际修改发生时才交给宿主保存为“金手指备份”。
    pub fn open_trainer(&mut self) {
        if !self.trainer_available() || self.trainer_ui.is_some() {
            return;
        }
        if !self.trainer_on && !self.trainer_open {
            self.trainer_pending_backup = self.quick_save();
            self.trainer_ui = Some(TrainerUi { confirm: true, confirm_sel: 1, ..Default::default() });
        } else {
            self.trainer_ui = Some(TrainerUi::default());
        }
        self.sounds.push(Sound::Effect("SE00.WAV".into()));
    }

    /// 新游戏 / 周目继承时清除金手指状态并恢复原始数据表
    pub fn reset_trainer(&mut self) {
        self.trainer_ui = None;
        self.trainer_open = false;
        self.trainer_pending_backup = None;
        self.trainer_backup_out = None;
        if self.trainer_on {
            self.trainer_on = false;
            self.jobs = Rc::new(Vec::new());
            self.terrain_tab = Rc::new(Vec::new());
        }
    }

    fn trainer_sync_unit(&mut self, person: usize) {
        let Some(o) = self.officers.get(&person) else { return };
        if let Scene::Battle(b) = &mut self.scene {
            for u in &mut b.units {
                if u.person != person || u.side != Side::Player {
                    continue;
                }
                let full_hp = u.hp >= u.max_hp;
                let full_mp = u.mp >= u.off.mp_max(&self.items) as i32;
                if u.job != o.job {
                    u.sprite_idx = super::battle::sprite_index(person, o.job, u.side);
                    (u.sprite, u.atk, u.spc) = (None, None, None);
                }
                u.off = o.clone();
                u.job = o.job;
                u.level = o.level as i32;
                u.max_hp = o.hp_max(&self.items) as i32;
                u.hp = if full_hp { u.max_hp } else { u.hp.min(u.max_hp) };
                let max_mp = o.mp_max(&self.items) as i32;
                u.mp = if full_mp { max_mp } else { u.mp.min(max_mp) };
            }
        }
    }

    pub fn trainer_set_officer_base(&mut self, person: usize, stat: usize, value: i32) -> bool {
        if stat >= 5 || (!self.roster.contains(&person) && !self.officers.contains_key(&person)) {
            return false;
        }
        let value = value.clamp(0, MAX_BASE as i32) as u8;
        let mut o = self.officer(person);
        if o.base[stat] == value {
            return false;
        }
        let previous = o.base[stat];
        o.base[stat] = value;
        if self.merit_mode {
            o.recalc_full(&self.jobs);
        } else {
            // 原版保留历史成长和手动调整，只应用基础值的变化。
            o.stats[stat] = (o.stats[stat] as i32 + value as i32 - previous as i32).clamp(0, 255) as u16;
        }
        self.officers.insert(person, o);
        self.trainer_sync_unit(person);
        self.trainer_mark(&format!("人物{person} 基础{} = {value}", stat))
    }

    pub fn trainer_set_officer_stat(&mut self, person: usize, stat: usize, value: i32) -> bool {
        if stat >= 5 || (!self.roster.contains(&person) && !self.officers.contains_key(&person)) {
            return false;
        }
        let value = value.clamp(0, MAX_STAT as i32) as u16;
        let mut o = self.officer(person);
        if o.stats[stat] == value {
            return false;
        }
        o.stats[stat] = value;
        self.officers.insert(person, o);
        self.trainer_sync_unit(person);
        self.trainer_mark(&format!("人物{person} 有效{} = {value}", stat))
    }

    pub fn trainer_set_officer_level(&mut self, person: usize, value: i32) -> bool {
        if !self.roster.contains(&person) && !self.officers.contains_key(&person) {
            return false;
        }
        let value = value.clamp(MIN_LEVEL as i32, MAX_LEVEL as i32) as u8;
        let mut o = self.officer(person);
        if o.level == value {
            return false;
        }
        o.level = value;
        if self.merit_mode {
            o.recalc_full(&self.jobs);
        }
        self.officers.insert(person, o);
        self.trainer_sync_unit(person);
        self.trainer_mark(&format!("人物{person} 等级 = {value}"))
    }

    pub fn trainer_set_officer_job(&mut self, person: usize, value: i32) -> bool {
        if !self.roster.contains(&person) && !self.officers.contains_key(&person) {
            return false;
        }
        let n = self.trainer_job_count();
        if n == 0 {
            return false;
        }
        let value = value.clamp(0, n as i32 - 1) as u8;
        let mut o = self.officer(person);
        if o.job == value {
            return false;
        }
        o.job = value;
        if self.merit_mode {
            o.recalc_full(&self.jobs);
        }
        self.officers.insert(person, o);
        self.trainer_sync_unit(person);
        self.trainer_mark(&format!("人物{person} 兵种 = {value}"))
    }

    pub fn trainer_set_officer_max_hp(&mut self, person: usize, value: i32) -> bool {
        if !self.roster.contains(&person) && !self.officers.contains_key(&person) {
            return false;
        }
        let target = value.clamp(1, MAX_HP as i32) as u16;
        let mut o = self.officer(person);
        if o.max_hp == target {
            return false;
        }
        if self.merit_mode {
            let growth = self.jobs.get(o.job as usize * 27 + 7).copied().unwrap_or(0) as u16;
            let base = o.level as u16 * growth;
            let mut cand = o.clone();
            cand.raw_hp = target.saturating_sub(base);
            let jobs = self.jobs.clone();
            cand.recalc_full(&jobs);
            if cand.max_hp == o.max_hp {
                return false;
            }
            self.officers.insert(person, cand);
            self.trainer_sync_unit(person);
            let got = self.officers.get(&person).map_or(0, |x| x.max_hp);
            return self.trainer_mark(&format!("人物{person} 最大HP = {got}"));
        }
        o.max_hp = target;
        o.raw_hp = target;
        self.officers.insert(person, o);
        self.trainer_sync_unit(person);
        self.trainer_mark(&format!("人物{person} 最大HP = {target}"))
    }

    pub fn trainer_set_officer_max_mp(&mut self, person: usize, value: i32) -> bool {
        if !self.roster.contains(&person) && !self.officers.contains_key(&person) {
            return false;
        }
        let target = value.clamp(0, MAX_MP as i32) as u16;
        let mut o = self.officer(person);
        if o.max_mp == target {
            return false;
        }
        if self.merit_mode {
            let growth = self.jobs.get(o.job as usize * 27 + 8).copied().unwrap_or(0) as u16;
            let base = o.level as u16 * growth;
            let mut cand = o.clone();
            cand.raw_mp = target.saturating_sub(base);
            let jobs = self.jobs.clone();
            cand.recalc_full(&jobs);
            if cand.max_mp == o.max_mp {
                return false;
            }
            self.officers.insert(person, cand);
            self.trainer_sync_unit(person);
            let got = self.officers.get(&person).map_or(0, |x| x.max_mp);
            return self.trainer_mark(&format!("人物{person} 最大MP = {got}"));
        }
        o.max_mp = target;
        o.raw_mp = target;
        self.officers.insert(person, o);
        self.trainer_sync_unit(person);
        self.trainer_mark(&format!("人物{person} 最大MP = {target}"))
    }

    pub fn trainer_adjust_officer_field(&mut self, person: usize, field: usize, delta: i32) -> bool {
        if !self.roster.contains(&person) && !self.officers.contains_key(&person) {
            return false;
        }
        let o = self.officer(person);
        match field {
            0..=4 => self.trainer_set_officer_base(person, field, (o.base[field] as i32).saturating_add(delta)),
            5..=9 => self.trainer_set_officer_stat(person, field - 5, (o.stats[field - 5] as i32).saturating_add(delta)),
            10 => self.trainer_set_officer_level(person, (o.level as i32).saturating_add(delta)),
            11 => self.trainer_set_officer_job(person, (o.job as i32).saturating_add(delta)),
            12 => self.trainer_set_officer_max_hp(person, (o.max_hp as i32).saturating_add(delta)),
            13 => self.trainer_set_officer_max_mp(person, (o.max_mp as i32).saturating_add(delta)),
            _ => false,
        }
    }

    /// 兵种字段：0..4 五维成长，5 HP 成长，6 MP 成长，7 移动力
    pub fn trainer_set_job_field(&mut self, job: usize, field: usize, value: i32) -> bool {
        if job >= self.trainer_job_count() || field >= JOB_FIELDS {
            return false;
        }
        let (lo, hi) = match field {
            0..=4 => (0, MAX_STAT_GROWTH as i32),
            5 => (0, MAX_HP_GROWTH as i32),
            6 => (0, MAX_MP_GROWTH as i32),
            _ => (MIN_MOVE as i32, MAX_MOVE as i32),
        };
        let off = match field {
            0..=4 => 2 + field,
            5 => 7,
            6 => 8,
            _ => 0,
        };
        let idx = job * 27 + off;
        let Some(&cur) = self.jobs.get(idx) else { return false };
        if value == cur as i32 {
            return false;
        }
        let value = value.clamp(lo, hi) as u8;
        if cur == value {
            return false;
        }
        Rc::make_mut(&mut self.jobs)[idx] = value;
        if let Scene::Battle(b) = &mut self.scene {
            b.jobs = self.jobs.clone();
        }
        if self.merit_mode && field != 7 {
            let jobs = self.jobs.clone();
            for p in self.roster.clone() {
                if let Some(o) = self.officers.get_mut(&p).filter(|o| o.job as usize == job) {
                    o.recalc_full(&jobs);
                    self.trainer_sync_unit(p);
                }
            }
        }
        self.trainer_mark(&format!("兵种{job} 字段{field} = {value}"))
    }

    pub fn trainer_adjust_job_field(&mut self, job: usize, field: usize, delta: i32) -> bool {
        if job >= self.trainer_job_count() || field >= JOB_FIELDS {
            return false;
        }
        let off = match field {
            0..=4 => 2 + field,
            5 => 7,
            6 => 8,
            _ => 0,
        };
        let cur = self.jobs.get(job * 27 + off).copied().unwrap_or(0) as i32;
        self.trainer_set_job_field(job, field, cur.saturating_add(delta))
    }

    /// 地形字段：0 地形效果（存储值×10%，0..=20），1 移动消耗（1..=10 或 0xFF 不可通行）
    pub fn trainer_set_terrain_field(&mut self, row: usize, terr: usize, field: usize, value: i32) -> bool {
        if row >= self.trainer_move_rows() || terr >= 30 || field >= 2 {
            return false;
        }
        let idx = row * 60 + if field == 0 { terr } else { 30 + terr };
        let Some(&cur) = self.terrain_tab.get(idx) else { return false };
        if value == cur as i32 {
            return false;
        }
        let value = if field == 0 {
            value.clamp(0, MAX_TERRAIN_EFFECT as i32) as u8
        } else if value == 0xFF {
            0xFF
        } else {
            value.clamp(1, MAX_TERRAIN_COST as i32) as u8
        };
        if cur == value {
            return false;
        }
        Rc::make_mut(&mut self.terrain_tab)[idx] = value;
        if let Scene::Battle(b) = &mut self.scene {
            b.terrain_tab = self.terrain_tab.clone();
        }
        self.trainer_mark(&format!("地形 类型{row} 地形{terr} 字段{field} = {value}"))
    }

    pub fn trainer_adjust_terrain_field(&mut self, row: usize, terr: usize, field: usize, delta: i32) -> bool {
        if row >= self.trainer_move_rows() || terr >= 30 || field >= 2 {
            return false;
        }
        let idx = row * 60 + if field == 0 { terr } else { 30 + terr };
        let cur = self.terrain_tab.get(idx).copied().unwrap_or(if field == 0 { 10 } else { 1 });
        if delta == 0 {
            return false;
        }
        let value = if field == 0 { (cur as i32).saturating_add(delta) } else { terrain_cost_step(cur, delta) as i32 };
        self.trainer_set_terrain_field(row, terr, field, value)
    }

    pub fn trainer_item_max_level(&self, id: u8) -> u8 {
        if id as usize >= ITEM_COUNT {
            return 1;
        }
        let t = self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
        if t < 0x12 {
            crate::officer::Officer::gear_max(&self.items, id)
        } else {
            1
        }
    }

    pub fn trainer_add_item(&mut self, id: u8, lv: u8) -> bool {
        if id as usize >= ITEM_COUNT || self.items.len() < id as usize * 25 + 25 || self.inventory.len() >= STORE_MAX {
            return false;
        }
        if item_name(&self.items, id).trim().is_empty() || self.items[id as usize * 25 + 17] == 0xFF {
            return false;
        }
        if self.is_treasure(id) && !self.missing_treasures().contains(&id) {
            return false;
        }
        let lv = lv.clamp(1, self.trainer_item_max_level(id));
        self.inventory.push((id, lv));
        if let Scene::Battle(b) = &mut self.scene {
            b.inventory.push((id, lv));
        }
        self.note_treasures();
        self.trainer_mark(&format!("获得道具 {} Lv{lv}", id))
    }

    pub fn trainer_remove_item(&mut self, index: usize) -> bool {
        if index >= self.inventory.len() {
            return false;
        }
        let (id, lv) = self.inventory.remove(index);
        if let Scene::Battle(b) = &mut self.scene {
            if let Some(i) = b.inventory.iter().position(|x| *x == (id, lv)) {
                b.inventory.remove(i);
            }
        }
        self.trainer_mark(&format!("移除道具 {} Lv{lv}", id))
    }

    pub fn trainer_set_gold(&mut self, value: i32) -> bool {
        let v = value.clamp(0, MAX_GOLD);
        if self.gold == v {
            return false;
        }
        self.gold = v;
        self.trainer_mark(&format!("金钱 = {v}"))
    }

    pub fn trainer_adjust_gold(&mut self, delta: i32) -> bool {
        self.trainer_set_gold(self.gold.saturating_add(delta))
    }

    /// 加入任意有效人物（0..min(512,人数)）；已在队伍中则不做任何改变
    pub fn trainer_join_person(&mut self, p: usize) -> bool {
        if p >= self.trainer_person_limit() || self.roster.contains(&p) {
            return false;
        }
        let Some(r) = self.person_data.get(p * 32..p * 32 + 32) else { return false };
        if self.persons[p].name.trim().is_empty() || r[0] == 0 || r[26] as usize >= self.trainer_job_count() || r[23..25] == [0, 0] {
            return false;
        }
        self.join_officer(p, 0);
        if let Some(o) = self.officers.get_mut(&p) {
            o.trainer_exp = true;
            if o.weapon.is_some_and(|(id, _)| !o.can_equip(&self.items, &self.jobs, id)) {
                o.weapon = None;
            }
            if o.armor.is_some_and(|(id, _)| !o.can_equip(&self.items, &self.jobs, id)) {
                o.armor = None;
            }
            if o.acc.is_some_and(|id| !o.can_equip(&self.items, &self.jobs, id)) {
                o.acc = None;
            }
        }
        self.note_treasures();
        let name = self.persons.get(p).map(|x| x.name.clone()).unwrap_or_default();
        self.trainer_mark(&format!("加入人物 {p} {name}"))
    }

    fn trainer_officer_msg(&mut self, ui: &mut TrainerUi, delta: i32) {
        let ids = self.trainer_officer_ids();
        if ids.is_empty() {
            ui.message = "没有可编辑的武将".into();
            self.sounds.push(Sound::Effect("SE00.WAV".into()));
            return;
        }
        ui.officer_sel = ui.officer_sel.min(ids.len() - 1);
        ui.officer_row = ui.officer_row.min(OFFICER_FIELDS - 1);
        let person = ids[ui.officer_sel];
        let ok = self.trainer_adjust_officer_field(person, ui.officer_row, delta);
        self.sounds.push(Sound::Effect(if ok { "SE02.WAV" } else { "SE00.WAV" }.into()));
        ui.message = if ok {
            format!("人物{person} {} 已调整", OFFICER_LABELS[ui.officer_row])
        } else {
            "已到上下限或数值未改变".into()
        };
    }

    fn trainer_job_msg(&mut self, ui: &mut TrainerUi, delta: i32) {
        let n = self.trainer_job_count();
        if n == 0 {
            ui.message = "兵种表尚未载入".into();
            self.sounds.push(Sound::Effect("SE00.WAV".into()));
            return;
        }
        ui.job_sel = ui.job_sel.min(n - 1);
        ui.job_row = ui.job_row.min(JOB_FIELDS - 1);
        let (job, field) = (ui.job_sel, ui.job_row);
        let ok = self.trainer_adjust_job_field(job, field, delta);
        self.sounds.push(Sound::Effect(if ok { "SE02.WAV" } else { "SE00.WAV" }.into()));
        ui.message = if ok {
            format!("兵种{job} {} 已调整", JOB_LABELS[field])
        } else {
            "已到上下限或数值未改变".into()
        };
    }

    fn trainer_terrain_msg(&mut self, ui: &mut TrainerUi, delta: i32) {
        let rows = self.trainer_move_rows();
        if rows == 0 {
            ui.message = "地形表尚未载入".into();
            self.sounds.push(Sound::Effect("SE00.WAV".into()));
            return;
        }
        ui.terrain_row = ui.terrain_row.min(rows - 1);
        ui.terrain_sel = ui.terrain_sel.min(29);
        ui.terrain_field = ui.terrain_field.min(1);
        let (row, terr, field) = (ui.terrain_row, ui.terrain_sel, ui.terrain_field);
        let ok = self.trainer_adjust_terrain_field(row, terr, field, delta);
        self.sounds.push(Sound::Effect(if ok { "SE02.WAV" } else { "SE00.WAV" }.into()));
        ui.message = if ok {
            format!("类型{row} 地形{terr} {} 已调整", if field == 0 { "效果" } else { "移动消耗" })
        } else {
            "已到上下限或数值未改变".into()
        };
    }

    fn trainer_item_add_msg(&mut self, ui: &mut TrainerUi) {
        let id = ui.item_id.min(ITEM_COUNT - 1) as u8;
        let max = self.trainer_item_max_level(id);
        ui.item_lv = ui.item_lv.clamp(1, max.max(1));
        let lv = ui.item_lv;
        let name = item_name(&self.items, id);
        if self.trainer_add_item(id, lv) {
            self.sounds.push(Sound::Effect("SE02.WAV".into()));
            ui.message = format!("已添加 {name} Lv{lv}");
        } else {
            self.sounds.push(Sound::Effect("SE00.WAV".into()));
            ui.message = if self.inventory.len() >= STORE_MAX { "仓库已满（200）".into() } else { "无法添加该道具".into() };
        }
    }

    fn trainer_item_remove_msg(&mut self, ui: &mut TrainerUi) {
        if self.inventory.is_empty() {
            ui.message = "仓库为空".into();
            self.sounds.push(Sound::Effect("SE00.WAV".into()));
            return;
        }
        ui.inv_sel = ui.inv_sel.min(self.inventory.len() - 1);
        let (id, lv) = self.inventory[ui.inv_sel];
        let name = item_name(&self.items, id);
        if self.trainer_remove_item(ui.inv_sel) {
            ui.inv_sel = ui.inv_sel.min(self.inventory.len().saturating_sub(1));
            self.sounds.push(Sound::Effect("SE02.WAV".into()));
            ui.message = format!("已删除 {name} Lv{lv}");
        } else {
            self.sounds.push(Sound::Effect("SE00.WAV".into()));
            ui.message = "无法删除".into();
        }
    }

    fn trainer_join_msg(&mut self, ui: &mut TrainerUi) {
        let limit = self.trainer_person_limit();
        if limit == 0 {
            ui.message = "人物资料尚未载入".into();
            self.sounds.push(Sound::Effect("SE00.WAV".into()));
            return;
        }
        ui.join_sel = ui.join_sel.min(limit - 1);
        let p = ui.join_sel;
        let name = self.persons.get(p).map(|x| x.name.clone()).unwrap_or_default();
        if self.trainer_join_person(p) {
            self.sounds.push(Sound::Effect("SE02.WAV".into()));
            ui.message = format!("已加入 {p} {name}");
        } else {
            self.sounds.push(Sound::Effect("SE00.WAV".into()));
            ui.message = if self.roster.contains(&p) { format!("{name} 已在队伍中（未改变）") } else { "无法加入".into() };
        }
    }

    fn trainer_adjust_item_level(&mut self, ui: &mut TrainerUi, delta: i32) {
        let id = ui.item_id.min(ITEM_COUNT - 1) as u8;
        let max = self.trainer_item_max_level(id).max(1);
        let cur = ui.item_lv.clamp(1, max) as i32;
        let next = (cur.saturating_add(delta)).clamp(1, max as i32) as u8;
        ui.item_lv = next;
        self.sounds.push(Sound::Effect(if next as i32 != cur { "SE02.WAV" } else { "SE00.WAV" }.into()));
        ui.message = format!("等级 {} / {}", next, max);
    }

    fn trainer_gold_msg(&mut self, ui: &mut TrainerUi, delta: i32) {
        let ok = self.trainer_adjust_gold(delta);
        self.sounds.push(Sound::Effect(if ok { "SE02.WAV" } else { "SE00.WAV" }.into()));
        ui.message = if ok { format!("金钱 = {}", self.gold) } else { "金钱已到上下限".into() };
    }

    /// 本阵金手指窗口输入
    pub fn update_trainer(&mut self) {
        let Some(mut ui) = self.trainer_ui.take() else { return };
        if ui.searching {
            self.trainer_ui = Some(ui);
            return;
        }
        if !self.trainer_available() {
            self.trainer_open = false;
            self.trainer_pending_backup = None;
            return;
        }
        let inp = self.input.clone();
        if ui.confirm {
            // 菜单派发时 camp 暂时被取出，首个确认帧再捕获完整本阵状态。
            if self.trainer_pending_backup.is_none() {
                self.trainer_pending_backup = self.quick_save();
            }
            if inp.cancel || inp.alt || inp.pressed & key::CANCEL != 0 {
                self.trainer_pending_backup = None;
                self.sounds.push(Sound::Effect("SE01.WAV".into()));
                return;
            }
            let pr = inp.pressed;
            let mut action: Option<bool> = None;
            if inp.tap {
                if let Some((mx, my)) = inp.mouse {
                    if inside((mx, my), confirm_rect(0)) {
                        action = Some(true);
                    } else if inside((mx, my), confirm_rect(1)) {
                        action = Some(false);
                    }
                }
            } else {
                if pr & key::LEFT != 0 {
                    ui.confirm_sel = 0;
                }
                if pr & key::RIGHT != 0 {
                    ui.confirm_sel = 1;
                }
                let decide = pr & key::DECIDE != 0 && !inp.click;
                if decide {
                    action = Some(ui.confirm_sel == 0);
                }
            }
            match action {
                Some(true) => {
                    if self.trainer_pending_backup.is_none() {
                        self.sounds.push(Sound::Effect("SE00.WAV".into()));
                        self.trainer_ui = Some(ui);
                        return;
                    }
                    self.trainer_open = true;
                    ui.confirm = false;
                    ui.confirm_sel = 1;
                    self.trainer_ui = Some(ui);
                    self.sounds.push(Sound::Effect("SE02.WAV".into()));
                }
                Some(false) => {
                    self.trainer_pending_backup = None;
                    self.sounds.push(Sound::Effect("SE01.WAV".into()));
                }
                None => self.trainer_ui = Some(ui),
            }
            return;
        }
        if inp.cancel || inp.alt || inp.pressed & key::CANCEL != 0 {
            self.trainer_open = false;
            self.trainer_pending_backup = None;
            self.sounds.push(Sound::Effect("SE01.WAV".into()));
            return;
        }
        if inp.tap {
            let Some((mx, my)) = inp.mouse else {
                self.trainer_ui = Some(ui);
                return;
            };
            if !inside((mx, my), WIN) || inside((mx, my), close_rect()) {
                self.trainer_open = false;
                self.trainer_pending_backup = None;
                self.sounds.push(Sound::Effect("SE01.WAV".into()));
                return;
            }
            if inside((mx, my), SEARCH) {
                ui.searching = true;
                self.trainer_ui = Some(ui);
                return;
            }
            if my >= TAB_Y && my < TAB_Y + TAB_H {
                for i in 0..PAGE_COUNT {
                    if mx >= TAB_X0 + i as i32 * TAB_W && mx < TAB_X0 + (i + 1) as i32 * TAB_W {
                        ui.page = i;
                        ui.message.clear();
                        self.sounds.push(Sound::Effect("SE00.WAV".into()));
                        break;
                    }
                }
                self.trainer_ui = Some(ui);
                return;
            }
            if my >= ADJ_Y && my < ADJ_Y + ADJ_H {
                for i in 0..4 {
                    if inside((mx, my), adj_rect(i)) {
                        match ui.page {
                            PAGE_OFFICER => {
                                let d = [-5, -1, 1, 5][i];
                                self.trainer_officer_msg(&mut ui, d);
                            }
                            PAGE_ITEM => match i {
                                0 => self.trainer_adjust_item_level(&mut ui, -1),
                                1 => self.trainer_adjust_item_level(&mut ui, 1),
                                2 => self.trainer_gold_msg(&mut ui, -1000),
                                _ => self.trainer_gold_msg(&mut ui, 1000),
                            },
                            PAGE_JOB => {
                                let d = [-5, -1, 1, 5][i];
                                self.trainer_job_msg(&mut ui, d);
                            }
                            PAGE_TERRAIN => {
                                let d = [-5, -1, 1, 5][i];
                                self.trainer_terrain_msg(&mut ui, d);
                            }
                            _ => {}
                        }
                        self.trainer_ui = Some(ui);
                        return;
                    }
                }
            }
            if my >= ACT_Y && my < ACT_Y + ACT_H {
                let hit = |r: (i32, i32, i32, i32)| inside((mx, my), r);
                match ui.page {
                    PAGE_ITEM => {
                        if hit(act_rect(0)) {
                            self.trainer_item_add_msg(&mut ui);
                            self.trainer_ui = Some(ui);
                            return;
                        }
                        if hit(act_rect(1)) {
                            self.trainer_item_remove_msg(&mut ui);
                            self.trainer_ui = Some(ui);
                            return;
                        }
                    }
                    PAGE_JOIN => {
                        if hit(act_rect(0)) {
                            self.trainer_join_msg(&mut ui);
                            self.trainer_ui = Some(ui);
                            return;
                        }
                    }
                    PAGE_TERRAIN => {
                        if hit(act_rect(0)) {
                            ui.terrain_field ^= 1;
                            self.sounds.push(Sound::Effect("SE00.WAV".into()));
                            self.trainer_ui = Some(ui);
                            return;
                        }
                    }
                    _ => {}
                }
            }
            // 页面内容点击
            if my >= ROW_Y {
                match ui.page {
                    PAGE_OFFICER => {
                        let ids = self.trainer_officer_ids();
                        let row = ((my - ROW_Y) / ROW_H) as usize;
                        if mx >= LIST_X && mx < LIST_X + LIST_W && row < LIST_ROWS {
                            let top = top_of(ui.officer_sel.min(ids.len().saturating_sub(1)), ids.len(), LIST_ROWS);
                            if top + row < ids.len() {
                                ui.officer_sel = top + row;
                                self.sounds.push(Sound::Effect("SE00.WAV".into()));
                            }
                        } else if mx >= RX && mx < RX + RW && row < OFFICER_FIELDS {
                            ui.officer_row = row;
                            self.sounds.push(Sound::Effect("SE00.WAV".into()));
                        }
                    }
                    PAGE_ITEM => {
                        let row = ((my - ROW_Y) / ROW_H) as usize;
                        if mx >= LIST_X && mx < LIST_X + ITEM_LIST_W && row < LIST_ROWS {
                            let top = top_of(ui.item_id.min(ITEM_COUNT - 1), ITEM_COUNT, LIST_ROWS);
                            if top + row < ITEM_COUNT {
                                ui.item_id = top + row;
                                let max = self.trainer_item_max_level(ui.item_id as u8).max(1);
                                ui.item_lv = ui.item_lv.clamp(1, max);
                                self.sounds.push(Sound::Effect("SE00.WAV".into()));
                            }
                        } else if mx >= INV_X && mx < INV_X + INV_W && row < LIST_ROWS {
                            let n = self.inventory.len();
                            if n > 0 {
                                let top = top_of(ui.inv_sel.min(n - 1), n, LIST_ROWS);
                                if top + row < n {
                                    ui.inv_sel = top + row;
                                    self.sounds.push(Sound::Effect("SE00.WAV".into()));
                                }
                            }
                        }
                    }
                    PAGE_JOB => {
                        let n = self.trainer_job_count();
                        let row = ((my - ROW_Y) / ROW_H) as usize;
                        if mx >= LIST_X && mx < LIST_X + LIST_W && row < LIST_ROWS && n > 0 {
                            let top = top_of(ui.job_sel.min(n - 1), n, LIST_ROWS);
                            if top + row < n {
                                ui.job_sel = top + row;
                                self.sounds.push(Sound::Effect("SE00.WAV".into()));
                            }
                        } else if mx >= RX && mx < RX + RW && row < JOB_FIELDS {
                            ui.job_row = row;
                            self.sounds.push(Sound::Effect("SE00.WAV".into()));
                        }
                    }
                    PAGE_TERRAIN => {
                        let rows = self.trainer_move_rows();
                        let row = ((my - ROW_Y) / ROW_H) as usize;
                        if mx >= LIST_X && mx < LIST_X + LIST_W && row < LIST_ROWS && rows > 0 {
                            let top = top_of(ui.terrain_row.min(rows - 1), rows, LIST_ROWS);
                            if top + row < rows {
                                ui.terrain_row = top + row;
                                self.sounds.push(Sound::Effect("SE00.WAV".into()));
                            }
                        } else if mx >= TERRAIN_LIST_X && mx < TERRAIN_LIST_X + TERRAIN_LIST_W && row < LIST_ROWS {
                            let top = top_of(ui.terrain_sel.min(29), 30, LIST_ROWS);
                            if top + row < 30 {
                                ui.terrain_sel = top + row;
                                if mx >= TERRAIN_LIST_X + 300 {
                                    ui.terrain_field = 1;
                                } else if mx >= TERRAIN_LIST_X + 190 {
                                    ui.terrain_field = 0;
                                }
                                self.sounds.push(Sound::Effect("SE00.WAV".into()));
                            }
                        }
                    }
                    PAGE_JOIN => {
                        let limit = self.trainer_person_limit();
                        let row = ((my - ROW_Y) / ROW_H) as usize;
                        if mx >= LIST_X && mx < LIST_X + 480 && row < LIST_ROWS && limit > 0 {
                            let top = top_of(ui.join_sel.min(limit - 1), limit, LIST_ROWS);
                            if top + row < limit {
                                ui.join_sel = top + row;
                                self.sounds.push(Sound::Effect("SE00.WAV".into()));
                            }
                        }
                    }
                    _ => {}
                }
            }
            self.trainer_ui = Some(ui);
            return;
        }
        if inp.pressed & key::TAB != 0 {
            ui.page = (ui.page + 1) % PAGE_COUNT;
            ui.message.clear();
            self.sounds.push(Sound::Effect("SE00.WAV".into()));
            self.trainer_ui = Some(ui);
            return;
        }
        let pr = inp.pressed;
        let decide = pr & key::DECIDE != 0 && !inp.click;
        match ui.page {
            PAGE_OFFICER => {
                let ids = self.trainer_officer_ids();
                if !ids.is_empty() {
                    if pr & key::UP != 0 {
                        ui.officer_row = (ui.officer_row + OFFICER_FIELDS - 1) % OFFICER_FIELDS;
                    }
                    if pr & key::DOWN != 0 {
                        ui.officer_row = (ui.officer_row + 1) % OFFICER_FIELDS;
                    }
                    if pr & key::PAGEUP != 0 {
                        ui.officer_sel = (ui.officer_sel.min(ids.len() - 1) + ids.len() - 1) % ids.len();
                    }
                    if pr & key::PAGEDOWN != 0 {
                        ui.officer_sel = (ui.officer_sel.min(ids.len() - 1) + 1) % ids.len();
                    }
                    if pr & key::LEFT != 0 {
                        self.trainer_officer_msg(&mut ui, -1);
                    }
                    if pr & key::RIGHT != 0 {
                        self.trainer_officer_msg(&mut ui, 1);
                    }
                }
            }
            PAGE_ITEM => {
                if pr & key::UP != 0 {
                    ui.item_id = ui.item_id.min(ITEM_COUNT - 1).saturating_sub(1);
                    let max = self.trainer_item_max_level(ui.item_id as u8).max(1);
                    ui.item_lv = ui.item_lv.clamp(1, max);
                }
                if pr & key::DOWN != 0 {
                    ui.item_id = (ui.item_id + 1).min(ITEM_COUNT - 1);
                    let max = self.trainer_item_max_level(ui.item_id as u8).max(1);
                    ui.item_lv = ui.item_lv.clamp(1, max);
                }
                if pr & key::LEFT != 0 {
                    self.trainer_adjust_item_level(&mut ui, -1);
                }
                if pr & key::RIGHT != 0 {
                    self.trainer_adjust_item_level(&mut ui, 1);
                }
                if pr & key::PAGEUP != 0 {
                    self.trainer_gold_msg(&mut ui, -1000);
                }
                if pr & key::PAGEDOWN != 0 {
                    self.trainer_gold_msg(&mut ui, 1000);
                }
                if decide {
                    self.trainer_item_add_msg(&mut ui);
                }
                if pr & key::INFO != 0 {
                    self.trainer_item_remove_msg(&mut ui);
                }
            }
            PAGE_JOB => {
                let n = self.trainer_job_count();
                if n > 0 {
                    if pr & key::UP != 0 {
                        ui.job_row = (ui.job_row + JOB_FIELDS - 1) % JOB_FIELDS;
                    }
                    if pr & key::DOWN != 0 {
                        ui.job_row = (ui.job_row + 1) % JOB_FIELDS;
                    }
                    if pr & key::PAGEUP != 0 {
                        ui.job_sel = (ui.job_sel.min(n - 1) + n - 1) % n;
                    }
                    if pr & key::PAGEDOWN != 0 {
                        ui.job_sel = (ui.job_sel.min(n - 1) + 1) % n;
                    }
                    if pr & key::LEFT != 0 {
                        self.trainer_job_msg(&mut ui, -1);
                    }
                    if pr & key::RIGHT != 0 {
                        self.trainer_job_msg(&mut ui, 1);
                    }
                }
            }
            PAGE_TERRAIN => {
                let rows = self.trainer_move_rows();
                if rows > 0 {
                    if pr & key::UP != 0 {
                        ui.terrain_row = (ui.terrain_row.min(rows - 1) + rows - 1) % rows;
                    }
                    if pr & key::DOWN != 0 {
                        ui.terrain_row = (ui.terrain_row.min(rows - 1) + 1) % rows;
                    }
                    if pr & key::PAGEUP != 0 {
                        ui.terrain_sel = (ui.terrain_sel.min(29) + 29) % 30;
                    }
                    if pr & key::PAGEDOWN != 0 {
                        ui.terrain_sel = (ui.terrain_sel.min(29) + 1) % 30;
                    }
                    if pr & key::LEFT != 0 {
                        self.trainer_terrain_msg(&mut ui, -1);
                    }
                    if pr & key::RIGHT != 0 {
                        self.trainer_terrain_msg(&mut ui, 1);
                    }
                    if decide || pr & key::INFO != 0 {
                        ui.terrain_field ^= 1;
                        ui.message = format!("已选择：{}", if ui.terrain_field == 0 { "地形效果" } else { "移动消耗" });
                        self.sounds.push(Sound::Effect("SE00.WAV".into()));
                    }
                }
            }
            PAGE_JOIN => {
                let limit = self.trainer_person_limit();
                if limit > 0 {
                    if pr & key::UP != 0 {
                        ui.join_sel = ui.join_sel.min(limit - 1).saturating_sub(1);
                    }
                    if pr & key::DOWN != 0 {
                        ui.join_sel = (ui.join_sel + 1).min(limit - 1);
                    }
                    if pr & key::PAGEUP != 0 {
                        ui.join_sel = ui.join_sel.saturating_sub(10);
                    }
                    if pr & key::PAGEDOWN != 0 {
                        ui.join_sel = (ui.join_sel + 10).min(limit - 1);
                    }
                    if decide {
                        self.trainer_join_msg(&mut ui);
                    }
                }
            }
            _ => {}
        }
        self.trainer_ui = Some(ui);
    }


    pub fn render_trainer(&mut self) {
        let Some(ui) = self.trainer_ui.clone() else { return };
        let Some(f) = self.font.as_ref() else { return };
        let pal = self.screen.pal;
        let inp = self.input.clone();
        let hover_m = ui::hover_mouse(&inp);
        let [white, _gray, dark, navy, _green, yellow, _red, sel_bg] =
            [[255, 255, 255], [192, 192, 192], [56, 56, 56], [0, 0, 128], [48, 192, 64], [224, 208, 48], [224, 64, 64], [72, 92, 112]]
                .map(|c| nearest(&pal, c));
        let hc = nearest(&pal, [159, 163, 168]);
        let modified = self.trainer_on;
        let opened = self.trainer_open;
        let items = self.items.clone();
        let jobs_snapshot = self.jobs.clone();
        let terrain_tab = self.terrain_tab.clone();
        let job_names = self.job_names.clone();
        let terrain_names = self.terrain_names.clone();
        let persons = &self.persons;
        let roster = &self.roster;
        let inventory = &self.inventory;
        let gold = self.gold;
        let inventory_len = inventory.len();
        let mut officer_count = 0;
        let mut officer_list: Vec<(usize, String)> = Vec::new();
        let mut officer_view: Option<(usize, crate::officer::Officer, String)> = None;
        let mut job_list: Vec<(usize, String)> = Vec::new();
        let mut terrain_rows: usize = 0;
        let mut person_limit: usize = 0;
        match ui.page {
            PAGE_OFFICER => {
                let ids = self.trainer_officer_ids();
                officer_count = ids.len();
                let top = top_of(ui.officer_sel.min(ids.len().saturating_sub(1)), ids.len(), LIST_ROWS);
                for &p in ids.iter().skip(top).take(LIST_ROWS) {
                    let n = persons.get(p).map(|x| x.name.chars().filter(|c| !c.is_ascii_digit()).collect()).unwrap_or_default();
                    officer_list.push((p, n));
                }
                if !ids.is_empty() {
                    let sel = ui.officer_sel.min(ids.len() - 1);
                    let p = ids[sel];
                    if let Some(o) = self.officers.get(&p) {
                        let job_name = job_names.get(o.job as usize).cloned().unwrap_or_else(|| format!("兵种{}", o.job));
                        officer_view = Some((p, o.clone(), job_name));
                    }
                }
            }
            PAGE_JOB => {
                let n = self.trainer_job_count();
                for j in 0..n {
                    let name = job_names.get(j).cloned().unwrap_or_else(|| format!("兵种{j}"));
                    job_list.push((j, name));
                }
            }
            PAGE_TERRAIN => {
                terrain_rows = self.trainer_move_rows();
            }
            PAGE_JOIN => {
                person_limit = self.trainer_person_limit();
            }
            _ => {}
        }
        let item_id_sel = ui.item_id.min(ITEM_COUNT - 1);
        let item_max = self.trainer_item_max_level(item_id_sel as u8).max(1);
        let terrain_sel_val = if terrain_rows > 0 && ui.terrain_sel < 30 {
            let base = ui.terrain_row.min(terrain_rows - 1) * 60 + ui.terrain_sel;
            (terrain_tab.get(base).copied().unwrap_or(10), terrain_tab.get(base + 30).copied().unwrap_or(1))
        } else {
            (10, 1)
        };
        let job_name_of = |j: usize| job_names.get(j).cloned().unwrap_or_else(|| format!("兵种{j}"));
        let scr = &mut self.screen;
        frame_box(scr, WIN.0, WIN.1, WIN.2, WIN.3);
        scr.fill(WIN.0 + 2, WIN.1 + 2, WIN.2 - 4, 20, navy);
        draw_text(scr, f, WIN.0 + 12, WIN.1 + 5, "金手指", white);
        let status = if modified {
            "状态：已修改（开，锁定）"
        } else if opened {
            "状态：已打开（未修改，返回关闭）"
        } else {
            "状态：未修改（关）"
        };
        draw_text(scr, f, WIN.0 + WIN.2 - 14 - text_w(status), WIN.1 + 5, status, if modified { yellow } else { white });
        for (i, label) in PAGE_LABELS.iter().enumerate() {
            if ui.confirm {
                break;
            }
            let x = TAB_X0 + i as i32 * TAB_W;
            if i == ui.page {
                scr.fill(x, TAB_Y, TAB_W - 4, TAB_H, sel_bg);
            }
            let r = (x, TAB_Y, TAB_W - 4, TAB_H);
            if hover_m.is_some_and(|m| inside(m, r)) && inp.hover {
                hover_frame(scr, r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2, hc);
            }
            let c = if i == ui.page { white } else { TEXT };
            draw_text(scr, f, x + (TAB_W - 4 - text_w(label)) / 2, TAB_Y + 4, label, c);
        }
        if ui.confirm {
            frame_box(scr, CONFIRM.0, CONFIRM.1, CONFIRM.2, CONFIRM.3);
            scr.fill(CONFIRM.0 + 2, CONFIRM.1 + 2, CONFIRM.2 - 4, 20, navy);
            draw_text(scr, f, CONFIRM.0 + 12, CONFIRM.1 + 5, "警告：开启金手指", white);
            if self.trainer_pending_backup.is_none() {
                draw_text(scr, f, CONFIRM.0 + 14, CONFIRM.1 + 230, "当前无法备份，请返回本阵后重试。", dark);
            }
            for (i, line) in CONFIRM_LINES.iter().enumerate() {
                draw_text(scr, f, CONFIRM.0 + 14, CONFIRM.1 + 36 + i as i32 * 24, line, TEXT);
            }
            let selected = confirm_rect(ui.confirm_sel);
            scr.fill(selected.0 - 2, selected.1 - 2, selected.2 + 4, selected.3 + 4, navy);
            draw_button(
                scr,
                f,
                confirm_rect(0),
                "确认打开",
                self.trainer_pending_backup.is_some(),
                ui.confirm_sel == 0 || hover_m.is_some_and(|m| inside(m, confirm_rect(0))),
                hc,
            );
            draw_button(
                scr,
                f,
                confirm_rect(1),
                "取消",
                true,
                ui.confirm_sel == 1 || hover_m.is_some_and(|m| inside(m, confirm_rect(1))),
                hc,
            );
            return;
        }
        draw_button(scr, f, SEARCH, "搜索", true, hover_m.is_some_and(|m| inside(m, SEARCH)), hc);
        match ui.page {
            PAGE_OFFICER => {
                draw_text(scr, f, LIST_X, ROW_Y - 20, &format!("已加入武将（{}）", officer_count), navy);
                if officer_count == 0 {
                    draw_text(scr, f, LIST_X, ROW_Y, "（无）", dark);
                } else {
                    let sel = ui.officer_sel.min(officer_count - 1);
                    let top = top_of(sel, officer_count, LIST_ROWS);
                    for (row, (id, name)) in officer_list.iter().enumerate() {
                        let k = top + row;
                        let y = ROW_Y + row as i32 * ROW_H;
                        if k == sel {
                            scr.fill(LIST_X - 2, y - 1, LIST_W - 2, ROW_H, sel_bg);
                        }
                        draw_text(scr, f, LIST_X, y, &format!("{id:>3} {name}"), if k == sel { white } else { TEXT });
                    }
                }
                scr.fill(RX - 10, ROW_Y - 4, 1, 300, dark);
                if let Some((p, o, job_name)) = &officer_view {
                    let vals: [String; OFFICER_FIELDS] = [
                        format!("{}（{}）", o.base[0], o.base[0] as u16 * 2),
                        format!("{}（{}）", o.base[1], o.base[1] as u16 * 2),
                        format!("{}（{}）", o.base[2], o.base[2] as u16 * 2),
                        format!("{}（{}）", o.base[3], o.base[3] as u16 * 2),
                        format!("{}（{}）", o.base[4], o.base[4] as u16 * 2),
                        format!("{}", o.stats[0]),
                        format!("{}", o.stats[1]),
                        format!("{}", o.stats[2]),
                        format!("{}", o.stats[3]),
                        format!("{}", o.stats[4]),
                        format!("{}", o.level),
                        format!("{}（{}）", job_name, o.job),
                        format!("{}", o.max_hp),
                        format!("{}", o.max_mp),
                    ];
                    let ranges = ["0..50", "0..50", "0..50", "0..50", "0..50", "0..255", "0..255", "0..255", "0..255", "0..255", "1..50", "兵种表", "1..500", "0..250"];
                    draw_text(scr, f, RX, ROW_Y - 20, &format!("武将 {p}  属性"), navy);
                    for row in 0..OFFICER_FIELDS {
                        let y = ROW_Y + row as i32 * ROW_H;
                        let selected = row == ui.officer_row.min(OFFICER_FIELDS - 1);
                        if selected {
                            scr.fill(RX - 4, y - 1, RW + 8, ROW_H, sel_bg);
                        }
                        let c = if selected { white } else { TEXT };
                        draw_text(scr, f, RX + 4, y, OFFICER_LABELS[row], c);
                        draw_text(scr, f, RX + 120, y, &vals[row], c);
                        draw_text(scr, f, RX + 270, y, ranges[row], if selected { white } else { dark });
                    }
                }
            }
            PAGE_ITEM => {
                draw_text(scr, f, LIST_X, ROW_Y - 20, &format!("道具一览（0..{}）", ITEM_COUNT - 1), navy);
                draw_text(scr, f, INV_X, ROW_Y - 20, &format!("持有道具 {inventory_len}/{STORE_MAX}   金钱 {gold}"), navy);
                let id = item_id_sel;
                let top = top_of(id, ITEM_COUNT, LIST_ROWS);
                for row in 0..LIST_ROWS.min(ITEM_COUNT.saturating_sub(top)) {
                    let k = top + row;
                    let y = ROW_Y + row as i32 * ROW_H;
                    if k == id {
                        scr.fill(LIST_X - 2, y - 1, ITEM_LIST_W - 2, ROW_H, sel_bg);
                    }
                    let nm = item_name(&items, k as u8);
                    let label = format!("{:>3} {}", k, nm);
                    draw_text(scr, f, LIST_X, y, &label, if k == id { white } else { TEXT });
                }
                draw_text(scr, f, LIST_X, MSG_Y - 18, &format!("选择：{} Lv{}/{} 类别{}", item_name(&items, id as u8), ui.item_lv.clamp(1, item_max), item_max, item_cat(items.get(id * 25 + 17).copied().unwrap_or(0xFF))), navy);
                scr.fill(INV_X - 6, ROW_Y - 4, 1, 290, dark);
                if inventory.is_empty() {
                    draw_text(scr, f, INV_X, ROW_Y, "（无）", dark);
                } else {
                    let sel = ui.inv_sel.min(inventory.len() - 1);
                    let top = top_of(sel, inventory.len(), LIST_ROWS);
                    for row in 0..LIST_ROWS.min(inventory.len().saturating_sub(top)) {
                        let k = top + row;
                        let y = ROW_Y + row as i32 * ROW_H;
                        if k == sel {
                            scr.fill(INV_X - 2, y - 1, INV_W, ROW_H, sel_bg);
                        }
                        let (iid, ilv) = inventory[k];
                        let label = format!("{:>3} {} Lv{}", iid, item_name(&items, iid), ilv);
                        draw_text(scr, f, INV_X, y, &label, if k == sel { white } else { TEXT });
                    }
                }
            }
            PAGE_JOB => {
                let n = jobs_snapshot.len() / 27;
                draw_text(scr, f, LIST_X, ROW_Y - 20, &format!("兵种（{}）", n), navy);
                if n > 0 {
                    let sel = ui.job_sel.min(n - 1);
                    let top = top_of(sel, n, LIST_ROWS);
                    for row in 0..LIST_ROWS.min(n.saturating_sub(top)) {
                        let k = top + row;
                        let y = ROW_Y + row as i32 * ROW_H;
                        if k == sel {
                            scr.fill(LIST_X - 2, y - 1, LIST_W - 2, ROW_H, sel_bg);
                        }
                        let label = format!("{:>2} {}", k, job_list[k].1);
                        draw_text(scr, f, LIST_X, y, &label, if k == sel { white } else { TEXT });
                    }
                    let job = sel;
                    let row = ui.job_row.min(JOB_FIELDS - 1);
                    let get = |fld: usize| -> u8 {
                        let off = match fld { 0..=4 => 2 + fld, 5 => 7, 6 => 8, _ => 0 };
                        jobs_snapshot.get(job * 27 + off).copied().unwrap_or(0)
                    };
                    draw_text(scr, f, RX, ROW_Y - 20, &format!("兵种 {job} 成长设定"), navy);
                    let ranges = ["0..4", "0..4", "0..4", "0..4", "0..4", "0..10", "0..10", "1..10"];
                    for i in 0..JOB_FIELDS {
                        let y = ROW_Y + i as i32 * ROW_H;
                        let selected = i == row;
                        if selected {
                            scr.fill(RX - 4, y - 1, RW + 8, ROW_H, sel_bg);
                        }
                        let c = if selected { white } else { TEXT };
                        draw_text(scr, f, RX + 4, y, JOB_LABELS[i], c);
                        draw_text(scr, f, RX + 130, y, &format!("{}", get(i)), c);
                        draw_text(scr, f, RX + 270, y, ranges[i], if selected { white } else { dark });
                    }
                }
            }
            PAGE_TERRAIN => {
                draw_text(scr, f, LIST_X, ROW_Y - 20, &format!("地形适性类型（{}）", terrain_rows), navy);
                if terrain_rows > 0 {
                    let rowsel = ui.terrain_row.min(terrain_rows - 1);
                    let top = top_of(rowsel, terrain_rows, LIST_ROWS);
                    for row in 0..LIST_ROWS.min(terrain_rows.saturating_sub(top)) {
                        let k = top + row;
                        let y = ROW_Y + row as i32 * ROW_H;
                        if k == rowsel {
                            scr.fill(LIST_X - 2, y - 1, LIST_W - 2, ROW_H, sel_bg);
                        }
                        let jidx = if k < 13 { k * 3 } else { 0x1A + k };
                        let label = job_names.get(jidx).cloned().unwrap_or_else(|| format!("类型{k}"));
                        draw_text(scr, f, LIST_X, y, &format!("{:>2} {}", k, label), if k == rowsel { white } else { TEXT });
                    }
                    let tsel = ui.terrain_sel.min(29);
                    let ttop = top_of(tsel, 30, LIST_ROWS);
                    draw_text(scr, f, TERRAIN_LIST_X, ROW_Y - 20, &format!("类型 {rowsel}"), navy);
                    draw_text(scr, f, TERRAIN_LIST_X + 190, ROW_Y - 20, "效果", if ui.terrain_field == 0 { yellow } else { dark });
                    draw_text(scr, f, TERRAIN_LIST_X + 300, ROW_Y - 20, "消耗", if ui.terrain_field == 1 { yellow } else { dark });
                    for row in 0..LIST_ROWS.min(30usize.saturating_sub(ttop)) {
                        let k = ttop + row;
                        let y = ROW_Y + row as i32 * ROW_H;
                        if k == tsel {
                            scr.fill(TERRAIN_LIST_X - 2, y - 1, TERRAIN_LIST_W, ROW_H, sel_bg);
                        }
                        let nm = terrain_names.get(k).cloned().unwrap_or_else(|| format!("地形{k}"));
                        let base = rowsel * 60 + k;
                        let eff = terrain_tab.get(base).copied().unwrap_or(10);
                        let cost = terrain_tab.get(base + 30).copied().unwrap_or(1);
                        let c = if k == tsel { white } else { TEXT };
                        draw_text(scr, f, TERRAIN_LIST_X, y, &format!("{:>2} {}", k, nm), c);
                        draw_text(scr, f, TERRAIN_LIST_X + 190, y, &format!("{:>3}%", eff as i32 * 10), if k == tsel && ui.terrain_field == 0 { yellow } else { c });
                        let ct = if cost == 0xFF { "×".to_string() } else { format!("{cost}") };
                        draw_text(scr, f, TERRAIN_LIST_X + 300, y, &ct, if k == tsel && ui.terrain_field == 1 { yellow } else { c });
                    }
                    draw_text(scr, f, LIST_X, MSG_Y - 18, &format!("当前：效果 {}% 消耗 {}（不可通行=×）", terrain_sel_val.0 as i32 * 10, if terrain_sel_val.1 == 0xFF { "×".to_string() } else { terrain_sel_val.1.to_string() }), navy);
                }
            }
            PAGE_JOIN => {
                draw_text(scr, f, LIST_X, ROW_Y - 20, &format!("人物加入（0..{}）", person_limit.saturating_sub(1)), navy);
                if person_limit > 0 {
                    let sel = ui.join_sel.min(person_limit - 1);
                    let top = top_of(sel, person_limit, LIST_ROWS);
                    for row in 0..LIST_ROWS.min(person_limit.saturating_sub(top)) {
                        let k = top + row;
                        let y = ROW_Y + row as i32 * ROW_H;
                        if k == sel {
                            scr.fill(LIST_X - 2, y - 1, 470, ROW_H, sel_bg);
                        }
                        let nm = persons.get(k).map(|x| x.name.clone()).unwrap_or_default();
                        let job = persons.get(k).map(|x| x.job).unwrap_or(0);
                        let jn = job_name_of(job as usize);
                        let st = if roster.contains(&k) { "在队" } else { "未加入" };
                        let label = format!("{:>3} {}  {}  {}", k, nm, jn, st);
                        draw_text(scr, f, LIST_X, y, &label, if k == sel { white } else { TEXT });
                    }
                }
            }
            _ => {}
        }
        if !ui.message.is_empty() {
            draw_text(scr, f, LIST_X, MSG_Y, &ui.message, dark);
        }
        let adj_labels: [&str; 4] = match ui.page {
            PAGE_ITEM => ["等级-1", "等级+1", "金钱-1000", "金钱+1000"],
            PAGE_JOIN => ["", "", "", ""],
            _ => ["-5", "-1", "+1", "+5"],
        };
        if ui.page != PAGE_JOIN {
            for i in 0..4 {
                let r = adj_rect(i);
                draw_button(scr, f, r, adj_labels[i], true, hover_m.is_some_and(|m| inside(m, r)), hc);
            }
        }
        match ui.page {
            PAGE_ITEM => {
                draw_button(scr, f, act_rect(0), "添加", true, hover_m.is_some_and(|m| inside(m, act_rect(0))), hc);
                draw_button(scr, f, act_rect(1), "删除", inventory_len > 0, hover_m.is_some_and(|m| inside(m, act_rect(1))), hc);
            }
            PAGE_JOIN => {
                draw_button(scr, f, act_rect(0), "加入", person_limit > 0, hover_m.is_some_and(|m| inside(m, act_rect(0))), hc);
            }
            PAGE_TERRAIN => {
                let lbl = if ui.terrain_field == 0 { "切换：效果" } else { "切换：消耗" };
                draw_button(scr, f, act_rect(0), lbl, terrain_rows > 0, hover_m.is_some_and(|m| inside(m, act_rect(0))), hc);
            }
            _ => {}
        }
        let cr = close_rect();
        draw_button(scr, f, cr, "返回", true, hover_m.is_some_and(|m| inside(m, cr)), hc);
        let footer = match ui.page {
            PAGE_ITEM => "上下选道具 左右等级",
            PAGE_JOB => "Tab切换 翻页换兵种",
            PAGE_TERRAIN => "Tab切换 翻页选地形",
            PAGE_JOIN => "上下选人 回车加入",
            _ => "Tab切换 翻页换人",
        };
        draw_text(scr, f, WIN.0 + 10, ACT_Y + 6, footer, dark);
    }
}

#[cfg(test)]
mod tests {
    use super::super::assets::DirAssets;
    use super::super::battle::{Battle, Side};
    use super::super::camp::SortieRule;
    use super::super::screen::Pic;
    use super::super::{key, Engine, Input, Person, Scene};
    use super::*;
    use crate::officer::Officer;
    use std::path::Path;

    fn data_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    fn persons_from(data: &[u8]) -> Vec<Person> {
        data.chunks(32)
            .filter(|r| r.len() == 32)
            .map(|r| {
                let e = r[..13].iter().position(|&b| b == 0).unwrap_or(13);
                let (name, _, _) = encoding_rs::GBK.decode(&r[..e]);
                Person {
                    name: name.to_string(),
                    face: u16::from_le_bytes([r[13], r[14]]),
                    sprite: r[15] as u16,
                    stats: [r[18], r[19], r[20], r[21], r[22]],
                    job: r[26],
                }
            })
            .collect()
    }

    fn data_engine() -> Option<Engine<DirAssets>> {
        let dir = data_dir();
        let raw = std::fs::read(dir.join("DATA.E5")).ok()?;
        let person_data = crate::ls12::get(&raw, 0)?;
        let jobs = crate::ls12::get(&raw, 3)?;
        let terrain_tab = crate::ls12::get(&raw, 4)?;
        let items = crate::ls12::get(&raw, 1)?;
        let mut e = Engine::new(DirAssets::new(dir));
        e.persons = persons_from(&person_data);
        e.person_data = Rc::new(person_data);
        e.jobs = Rc::new(jobs);
        e.terrain_tab = Rc::new(terrain_tab);
        e.items = Rc::new(items);
        Some(e)
    }

    fn add_roster(e: &mut Engine<DirAssets>, ids: &[usize]) {
        for &p in ids {
            if !e.roster.contains(&p) {
                e.roster.push(p);
            }
            let r = &e.person_data[p * 32..p * 32 + 32];
            let o = Officer::from_data(p, r);
            e.officers.insert(p, o);
        }
    }

    fn click_trainer_confirm(e: &mut Engine<DirAssets>, ok: bool) {
        let r = confirm_rect(if ok { 0 } else { 1 });
        e.input = Input { tap: true, mouse: Some((r.0 + r.2 / 2, r.1 + r.3 / 2)), ..Default::default() };
        e.update_trainer();
    }

    #[test]
    fn trainer_is_off_by_default_and_entry_needs_pref_or_modification() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        assert!(!e.trainer_on);
        assert!(!e.trainer_pref);
        assert!(!e.trainer_available());
        e.open_trainer();
        assert!(e.trainer_ui.is_none(), "未修改且偏好关时不能打开入口");
        e.trainer_pref = true;
        assert!(e.trainer_available());
        e.open_trainer();
        assert!(e.trainer_ui.is_some());
        assert!(!e.trainer_on, "只打开入口不算修改");
        e.input = Input { cancel: true, ..Default::default() };
        e.update_trainer();
        assert!(e.trainer_ui.is_none());
        assert!(!e.trainer_on);
        let base0 = e.officers[&0].base[0];
        let attack = e.officers[&0].value(&e.items, 0);
        assert!(!e.trainer_set_officer_base(0, 0, base0 as i32), "写回原值不算修改");
        assert!(!e.trainer_on);
        assert!(e.trainer_set_officer_base(0, 0, base0 as i32 + 1));
        assert!(e.trainer_on);
        assert_eq!(e.officers[&0].base[0], base0 + 1);
        assert_eq!(e.officers[&0].value(&e.items, 0), attack + 1);
        e.trainer_pref = false;
        assert!(e.trainer_available(), "已修改存档不受宿主偏好关闭影响");
    }

    #[test]
    fn trainer_confirm_open_close_and_pre_modification_backup() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        e.open_camp(1);
        e.trainer_pref = true;
        let base0 = e.officers[&0].base[0];

        // 第一次打开先出确认；默认焦点在取消，直接确认键不会打开
        e.open_trainer();
        assert!(e.trainer_ui.as_ref().is_some_and(|ui| ui.confirm && ui.confirm_sel == 1));
        assert!(!e.trainer_open && !e.trainer_on);
        e.input = Input { pressed: key::DECIDE, ..Default::default() };
        e.update_trainer();
        assert!(e.trainer_ui.is_none(), "默认取消必须生效");
        assert!(!e.trainer_open && !e.trainer_on && e.trainer_backup_out.is_none());

        // 取消按钮同样不打开
        e.open_trainer();
        click_trainer_confirm(&mut e, false);
        assert!(e.trainer_ui.is_none());
        assert!(!e.trainer_open && e.trainer_backup_out.is_none());

        // 确认打开但未修改：可关闭回关，且尚未产生备份事件
        e.open_trainer();
        assert!(e.trainer_pending_backup.is_some(), "打开时先暂存修改前存档");
        click_trainer_confirm(&mut e, true);
        assert!(e.trainer_open && !e.trainer_on);
        assert!(e.trainer_backup_out.is_none(), "未修改不产生备份");
        e.input = Input { cancel: true, ..Default::default() };
        e.update_trainer();
        assert!(e.trainer_ui.is_none());
        assert!(!e.trainer_open && !e.trainer_on, "未修改可关闭回原版状态");
        assert!(e.trainer_backup_out.is_none());
        assert!(e.trainer_available(), "宿主偏好仍开启时保留未修改的入口（显示为关）");

        e.update_camp();
        assert!(e.camp_snap.is_some());
        // 再次确认并实际修改：自动锁定为开，并发出修改前存档备份
        e.open_trainer();
        click_trainer_confirm(&mut e, true);
        assert!(e.trainer_set_officer_base(0, 0, base0 as i32 + 1));
        assert!(e.trainer_on);
        assert!(e.camp_snap.is_none());
        let backup = e.trainer_backup_out.take().expect("首次修改必须发出备份");
        assert!(backup.starts_with('{') && !backup.contains("\"trainer\""), "备份应是修改前的原版中途存档");
        // 关闭窗口后仍锁定；重新打开直接进入，不再要求确认
        e.input = Input { cancel: true, ..Default::default() };
        e.update_trainer();
        assert!(e.trainer_ui.is_none() && e.trainer_on && !e.trainer_open);
        e.input = Input::default();
        e.update_camp();
        let regroup = &e.camp_snap.as_ref().unwrap().1;
        assert!(regroup.contains(r#""trainer""#));
        assert!(e.trainer_available());
        e.open_trainer();
        assert!(e.trainer_ui.as_ref().is_some_and(|ui| !ui.confirm));
        e.input = Input { cancel: true, ..Default::default() };
        e.update_trainer();

        // 备份本身是可读取的修改前存档，读到新引擎后回到原版
        let mut r = data_engine().unwrap();
        assert!(r.quick_restore(&backup), "备份应可作为中途存档读取");
        assert!(!r.trainer_on && !r.trainer_open);
        assert_eq!(r.officers[&0].base[0], base0);
    }

    #[test]
    fn trainer_table_validation_rejects_partial_rows_and_bad_hex() {
        let jobs = "00".repeat(53 * 27);
        let terrain = "00".repeat(27 * 60);
        assert!(decode_tables(&jobs, &terrain).is_some());
        assert!(decode_tables(&jobs[54..], &terrain).is_none());
        assert!(decode_tables(&jobs, &terrain[120..]).is_none());
        assert!(decode_tables(&jobs, "").is_none());
        assert!(decode_tables(&jobs, &terrain.replace('0', "g")).is_none());
    }

    #[test]
    fn trainer_menu_dispatch_and_pointer_cancel() {
        for merit in [false, true] {
            let mut e = Engine::new(DirAssets::new(data_dir()));
            e.merit_mode = merit;
            e.trainer_pref = true;
            e.open_camp(1);
            e.open_menu();
            e.update_camp();
            let row = 10 + i32::from(merit);
            let mouse = Some((310, 120 - 20 * i32::from(merit) + 32 + row * 28 + 8));
            e.set_input(key::DECIDE, mouse, true);
            e.update_camp();
            assert!(e.trainer_ui.is_none());
            e.set_input(0, mouse, false);
            e.set_pointer_events(true, false);
            e.update_camp();
            assert!(e.trainer_ui.is_some() && e.merit_ui.is_none());
            assert!(e.trainer_ui.as_ref().unwrap().confirm, "首次打开先确认");
            assert!(!e.can_quick_save() && !e.can_open_menu());
            click_trainer_confirm(&mut e, true);
            assert!(e.trainer_open && !e.trainer_on);
            e.set_input(key::TAB, mouse, false);
            e.update_trainer();
            assert_eq!(e.trainer_ui.as_ref().unwrap().page, PAGE_ITEM);
            e.set_input(0, mouse, false);
            e.set_pointer_kind(true, true);
            e.update_trainer();
            assert!(e.trainer_ui.is_none() && !e.trainer_on && !e.trainer_open);
            assert!(e.can_quick_save());
        }
    }

    #[test]
    fn trainer_recruit_preserves_scripted_opponent_and_player_deployment() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        assert!(e.trainer_join_person(119));
        assert!(e.trainer_set_officer_stat(119, 0, 255));
        e.sortie_chosen = Some(vec![119]);
        let mut b = Battle::new(2, e.jobs.clone(), e.terrain_tab.clone());
        b.items = e.items.clone();
        b.slots[0] = (1, 1);
        e.scene = Scene::Battle(Box::new(b));
        let mut args = vec![crate::vm::Arg::U16(0); 12];
        args[0] = crate::vm::Arg::U16(119);
        args[3] = crate::vm::Arg::U16(2);
        args[4] = crate::vm::Arg::U16(1);
        e.battle_op(0x47, &args);
        e.place_sortie();
        e.place_sortie();
        let Scene::Battle(b) = &mut e.scene else { unreachable!() };
        assert_eq!(b.units.len(), 2);
        let player = b.sortie_unit(119).unwrap();
        let foe = b.unit_of(119).unwrap();
        assert_eq!(b.units[player].side, Side::Player);
        assert_eq!(b.units[player].off.stats[0], 255);
        assert_eq!(b.units[foe].side, Side::Enemy);
        assert!(!b.units[foe].off.trainer_exp);
        assert_ne!(b.units[foe].off.stats[0], 255);
        b.win_target = Some(119);
        b.units[foe].hp = 0;
        assert!(super::super::battle_won(b));
        assert!(b.units[player].hp > 0);
    }

    #[test]
    fn trainer_large_roster_pages_and_save_roundtrip() {
        let Some(mut e) = data_engine() else { return };
        e.merit_mode = true;
        e.font = Some(crate::font::Font { all: Vec::new(), ank: Vec::new() });
        let start = std::time::Instant::now();
        for p in 0..PERSON_LIMIT {
            e.trainer_join_person(p);
        }
        let recruited = e.roster.len();
        assert!(!e.trainer_join_person(PERSON_LIMIT));
        assert!(!e.trainer_add_item(ITEM_COUNT as u8, 1));
        assert!(!e.trainer_set_job_field(JOB_COUNT, 0, 1));
        assert!(!e.trainer_set_terrain_field(MOVE_ROWS, 0, 0, 1));
        assert!(recruited > 35);
        assert!(!e.trainer_join_person(511));
        let treasure = (0..ITEM_COUNT as u8).find(|&id| e.is_treasure(id) && e.trainer_add_item(id, 9)).unwrap();
        assert!(!e.trainer_add_item(treasure, 1));
        while e.inventory.len() < STORE_MAX {
            assert!(e.trainer_add_item(88, 1));
        }
        assert!(!e.trainer_add_item(88, 1));
        e.gold = MAX_GOLD;
        assert_eq!(e.shop_max(88), 0);
        let add_time = start.elapsed();
        e.open_camp(1);
        let raw = e.quick_save().unwrap();
        let snapshot = e.snapshot();
        let mut restored = data_engine().unwrap();
        assert!(restored.quick_restore(&raw));
        let mut bad: serde_json::Value = serde_json::from_str(&raw).unwrap();
        bad["roster"][0] = 511.into();
        assert!(!restored.quick_restore(&bad.to_string()));
        bad["roster"][0] = 0.into();
        bad["inventory"][0][0] = 255.into();
        assert!(!restored.quick_restore(&bad.to_string()));
        assert!(!restored.restore(&snapshot.replacen(";0,1,2,", ";0,0,2,", 1)));
        assert_eq!(restored.roster, e.roster);
        assert_eq!(restored.inventory, e.inventory);
        assert!(restored.restore(&snapshot));
        assert!(restored.load_base());
        assert_eq!(restored.roster, e.roster);
        assert_eq!(restored.inventory, e.inventory);
        assert!(restored.officers[&511].trainer_exp);
        let rule = SortieRule::from_args(7, &[]);
        assert_eq!(e.auto_sortie(&rule).len(), 7);
        assert_eq!(e.auto_sortie(&SortieRule::from_args(100, &[])).len(), 15);
        assert!(e.open_sortie(rule, None).is_none());
        let start = std::time::Instant::now();
        for _ in 0..recruited.div_ceil(21) {
            e.input = Input { tap: true, mouse: Some((198, 290)), ..Default::default() };
            e.update_sortie();
            e.render_sortie();
        }
        e.input = Input { tap: true, mouse: Some((30, 42)), ..Default::default() };
        e.update_sortie();
        e.render_sortie();
        let ui = e.sortie_ui.take().unwrap();
        assert_eq!(ui.chosen.len(), 2);
        assert!(ui.chosen[1] >= 21);
        assert_eq!(ui.chosen[1], (recruited - 1) / 21 * 21);
        e.open_merit();
        for _ in 0..recruited.div_ceil(26) {
            e.input = Input { tap: true, mouse: Some((190, 400)), ..Default::default() };
            e.update_merit();
            e.render_merit();
        }
        assert_eq!(e.merit_ui.take().unwrap().sel, (recruited - 1) / 26 * 26);
        e.open_equip();
        e.equip_ui.as_mut().unwrap().top = STORE_MAX - 10;
        e.render_equip();
        e.equip_ui = None;
        e.open_trainer();
        for page in 0..5 {
            let ui = e.trainer_ui.as_mut().unwrap();
            ui.page = page;
            ui.officer_sel = recruited - 1;
            ui.join_sel = 511;
            ui.inv_sel = STORE_MAX - 1;
            ui.searching = true;
            let rows = e.trainer_search("");
            assert!(!rows.is_empty());
            e.trainer_search_finish(None);
            e.render_trainer();
        }
        eprintln!("recruited={recruited} items={} add={add_time:?} quick={} snapshot={} views={:?}", e.inventory.len(), raw.len(), snapshot.len(), start.elapsed());
    }

    #[test]
    fn trainer_turn_save_keeps_edited_gear_and_tables() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        assert!(e.trainer_join_person(511));
        e.trainer_set_officer_job(511, 0);
        assert!(e.trainer_set_officer_job(511, 52));
        e.trainer_set_terrain_field(26, 29, 1, 1);
        assert!(e.trainer_set_terrain_field(26, 29, 1, 255));
        e.trainer_set_job_field(52, 7, 1);
        assert!(e.trainer_set_job_field(52, 7, 10));
        e.officers.get_mut(&0).unwrap().weapon = Some((25, 9));
        e.stage = 1;
        e.turn_autosave = true;
        let mut b = Battle::new(0, e.jobs.clone(), e.terrain_tab.clone());
        b.items = e.items.clone();
        b.started = true;
        b.phase = super::super::battle::Phase::TurnBanner { t: 45, side: Side::Player };
        b.units.push(b.make_unit(e.officers[&0].clone(), Side::Player, 0, 0));
        b.units.push(b.make_unit(e.officers[&511].clone(), Side::Player, 1, 0));
        b.sortie = vec![0, 511];
        e.scene = Scene::Battle(Box::new(b));
        e.update_battle();
        let raw = e.turn_save_out.take().unwrap();
        let mut restored = data_engine().unwrap();
        assert!(restored.quick_restore(&raw));
        let mut vm = crate::vm::Vm::new(Rc::new(crate::eex::Script { data: vec![], sections: vec![] }));
        assert!(restored.apply_quick(&mut vm));
        let b = restored.battle_mut().unwrap();
        assert_eq!(b.units[0].off.weapon, Some((25, 9)));
        assert_eq!(b.units[1].job, 52);
        assert_eq!(b.jobs[52 * 27], 10);
        assert_eq!(b.terrain_tab[26 * 60 + 59], 255);
        assert_eq!(b.sortie, [0, 511]);
    }

    #[test]
    fn trainer_handles_roster_and_inventory_limits() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        e.inventory = vec![(88, 1); STORE_MAX];
        assert!(!e.trainer_add_item(88, 1));
        assert!(!e.trainer_remove_item(STORE_MAX));
        assert!(!e.trainer_join_person(PERSON_LIMIT));
        assert!(!e.trainer_on);
        assert!(e.trainer_remove_item(0));
        assert!(e.trainer_add_item(103, 9));
        assert_eq!(e.inventory.last(), Some(&(103, 1)));
        assert!(e.trainer_join_person(511));
        assert!(!e.trainer_join_person(511));
        assert_eq!(e.roster, vec![0, 511]);
        assert_eq!(e.officers[&511].person, 511);
    }

    #[test]
    fn trainer_rejects_bad_tables_before_mutating_state_and_loads_fresh_assets() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        e.open_camp(1);
        assert!(e.trainer_set_job_field(0, 5, 7));
        assert!(e.trainer_set_terrain_field(0, 0, 1, 2));
        assert!(e.trainer_join_person(119));
        let officer = e.officers.get_mut(&0).unwrap();
        officer.weapon = Some((25, 3));
        let quick = e.quick_save().unwrap();
        let stage = e.snapshot();
        let mut fresh = Engine::new(DirAssets::new(data_dir()));
        assert!(fresh.restore(&quick));
        assert!(fresh.load_base());
        assert_eq!(fresh.items, e.items);
        assert_eq!(fresh.officers[&0].weapon, Some((25, 3)));
        assert_eq!(fresh.jobs, e.jobs);
        assert_eq!(fresh.terrain_tab, e.terrain_tab);
        assert!(fresh.officers[&119].trainer_exp);
        assert!(fresh.trainer_available() && !fresh.trainer_pref);
        assert!(fresh.restore(&stage));
        assert!(fresh.load_base());
        assert_eq!(fresh.officers[&0].weapon, Some((25, 3)));
        assert!(fresh.officers[&119].trainer_exp);
        assert!(fresh.restore(&stage));
        assert!(fresh.restore(&quick));
        assert!(fresh.load_base());
        assert_eq!(fresh.officers[&119].level, e.officers[&119].level);
        for (key, index, length) in [("jobs", 20, 54), ("terrain", 21, 120)] {
            for invalid in [String::new(), "00".repeat(length / 2), "x".repeat(length)] {
                let mut q: serde_json::Value = serde_json::from_str(&quick).unwrap();
                q["trainer"][key] = invalid.clone().into();
                q["gold"] = 999.into();
                assert!(!fresh.restore(&q.to_string()));
                let mut fields: Vec<_> = stage.split(';').collect();
                fields[index] = &invalid;
                assert!(!fresh.restore(&fields.join(";")));
                assert_eq!(fresh.gold, e.gold);
                assert!(fresh.trainer_on);
                assert_eq!(fresh.jobs, e.jobs);
                assert_eq!(fresh.terrain_tab, e.terrain_tab);
            }
        }
        assert!(fresh.restore("3;2;0;0;"));
        assert!(!fresh.trainer_on && !fresh.officers.contains_key(&119));
        assert!(fresh.load_base());
        assert_ne!(fresh.jobs, e.jobs);
        assert_ne!(fresh.terrain_tab, e.terrain_tab);
    }

    #[test]
    fn trainer_syncs_live_units_items_and_preserves_noops() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        e.merit_mode = true;
        let o = e.officers.get_mut(&0).unwrap();
        o.level = 50;
        o.recalc_full(&e.jobs);
        let (hp, mp) = (o.max_hp, o.max_mp);
        assert!(!e.trainer_set_officer_max_hp(0, hp as i32));
        assert!(!e.trainer_set_officer_max_mp(0, mp as i32));
        assert!(!e.trainer_join_person(0));
        assert!(!e.trainer_add_item(104, 1));
        assert!(!e.trainer_on);
        let mut b = Battle::new(0, e.jobs.clone(), e.terrain_tab.clone());
        b.items = e.items.clone();
        b.units.push(b.make_unit(e.officer(0), Side::Player, 1, 1));
        b.units[0].hp = 1;
        e.scene = Scene::Battle(Box::new(b));
        assert!(e.trainer_set_officer_job(0, 9));
        assert!(e.trainer_set_job_field(9, 6, 5));
        assert!(e.trainer_set_terrain_field(3, 0, 1, 2));
        assert!(e.trainer_add_item(22, 9));
        assert!(e.book[22]);
        assert!(!e.trainer_add_item(22, 1));
        assert!(e.trainer_join_person(119));
        let Scene::Battle(b) = &mut e.scene else { unreachable!() };
        let u = &b.units[0];
        assert_eq!(u.sprite_idx, super::super::battle::sprite_index(0, 9, Side::Player));
        assert_eq!(u.hp, 1);
        assert_eq!(u.mp, u.off.mp_max(&e.items) as i32);
        assert_eq!(b.jobs, e.jobs);
        assert_eq!(b.terrain_tab, e.terrain_tab);
        assert_eq!(b.inventory, e.inventory);
        b.units.push(b.make_unit(e.officers[&119].clone(), Side::Player, 2, 1));
        b.units[1].off.level = 10;
        b.units[1].level = 10;
        b.inventory.push((103, 1));
        let lv = b.units[1].level;
        assert!(b.tool_refusal(1, 1).is_none());
        b.use_tool(1, 1);
        assert!(b.units[1].off.level as i32 > lv);
        assert!(e.trainer_remove_item(0));
        assert!(e.book[22]);
        assert!(e.trainer_adjust_officer_field(0, 0, i32::MIN));
        assert!(e.trainer_adjust_officer_field(0, 0, i32::MAX));
    }

    #[test]
    fn trainer_edits_clamp_bounds_and_roundtrip_quick_and_snapshot() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        e.open_camp(1);
        let orig_quick = e.quick_save().unwrap();
        assert!(!orig_quick.contains("\"trainer\""), "未修改的 QuickSave 不得写入金手指字段");
        assert!(!orig_quick.contains("trainer_exp"), "未修改的 QuickSave 不得写入金手指标记");
        let orig_snap = e.snapshot();
        assert!(orig_snap.starts_with("3;"));
        assert_eq!(orig_snap.split(';').count(), 16, "原版快照形状不变");
        e.merit_mode = true;
        let merit_snap = e.snapshot();
        assert!(merit_snap.starts_with("4;"));
        assert_eq!(merit_snap.split(';').count(), 19, "功勋模式未修改时保持 v4 形状");
        let merit_quick = e.quick_save().unwrap();
        assert!(merit_quick.contains("\"merit\""));
        assert!(!merit_quick.contains("\"trainer\""));
        e.merit_mode = false;

        assert!(e.trainer_set_officer_base(0, 0, -10));
        assert_eq!(e.officers[&0].base[0], 0);
        assert!(e.trainer_set_officer_base(0, 0, 999));
        assert_eq!(e.officers[&0].base[0], 50);
        assert!(e.trainer_set_officer_stat(0, 0, -5));
        assert_eq!(e.officers[&0].stats[0], 0);
        assert!(e.trainer_set_officer_stat(0, 0, 999));
        assert_eq!(e.officers[&0].stats[0], 255);
        assert!(e.trainer_set_officer_level(0, 999));
        assert_eq!(e.officers[&0].level, 50);
        assert!(e.trainer_set_officer_level(0, 0));
        assert_eq!(e.officers[&0].level, 1);
        assert!(!e.trainer_set_officer_level(0, 1));
        assert!(e.trainer_set_officer_level(0, 50));
        let jc = e.trainer_job_count();
        assert_eq!(jc, 53);
        assert!(e.trainer_set_officer_job(0, 999));
        assert_eq!(e.officers[&0].job, (jc - 1) as u8);
        assert!(e.trainer_set_officer_job(0, -1));
        assert_eq!(e.officers[&0].job, 0);
        assert!(!e.trainer_set_officer_job(0, 0));
        assert!(e.trainer_set_officer_max_hp(0, 0));
        assert_eq!(e.officers[&0].max_hp, 1);
        assert!(e.trainer_set_officer_max_hp(0, 999));
        assert_eq!(e.officers[&0].max_hp, 500);
        assert!(e.trainer_set_officer_max_mp(0, -1));
        assert_eq!(e.officers[&0].max_mp, 0);
        assert!(e.trainer_set_officer_max_mp(0, 999));
        assert_eq!(e.officers[&0].max_mp, 250);
        assert!(e.trainer_set_gold(9_999_999));
        assert_eq!(e.gold, 999_999);
        assert!(e.trainer_set_gold(-100));
        assert_eq!(e.gold, 0);
        assert!(!e.trainer_set_gold(0));
        assert!(e.trainer_adjust_gold(500));
        assert_eq!(e.gold, 500);
        assert!(e.trainer_add_item(22, 255));
        assert_eq!(e.inventory.last().copied(), Some((22, 9)), "武器等级上限 9");
        assert!(e.trainer_add_item(1, 255));
        assert_eq!(e.inventory.last().copied(), Some((1, 3)), "普通装备等级上限 3");
        assert!(e.trainer_add_item(103, 255));
        assert_eq!(e.inventory.last().copied(), Some((103, 1)), "消耗品等级固定 1");
        let n = e.inventory.len();
        assert!(e.trainer_remove_item(n - 1));
        assert_eq!(e.inventory.len(), n - 1);
        assert!(e.trainer_set_job_field(0, 0, 999));
        assert_eq!(e.jobs[2], 4);
        assert!(e.trainer_set_job_field(0, 5, 999));
        assert_eq!(e.jobs[7], 10);
        assert!(e.trainer_set_job_field(0, 7, -1));
        assert_eq!(e.jobs[0], 1);
        assert!(e.trainer_set_job_field(0, 5, 7));
        assert!(e.trainer_set_job_field(0, 7, 5));
        assert!(e.trainer_set_terrain_field(0, 0, 0, 999));
        assert_eq!(e.terrain_tab[0], 20);
        assert!(e.trainer_set_terrain_field(0, 0, 0, 12));
        assert!(e.trainer_set_terrain_field(0, 0, 1, 2));
        assert_eq!(e.terrain_tab[0], 12);
        assert_eq!(e.terrain_tab[30], 2);
        assert!(e.trainer_set_terrain_field(0, 0, 1, 0xFF));
        assert_eq!(e.terrain_tab[30], 0xFF);
        assert!(e.trainer_set_terrain_field(0, 0, 1, 2));
        assert!(e.trainer_on);

        let quick = e.quick_save().unwrap();
        assert!(quick.contains("\"trainer\""));
        let mut q2 = data_engine().unwrap();
        #[derive(serde::Deserialize)]
        struct LegacyHeader {
            #[serde(rename = "v")]
            _version: u32,
        }
        assert!(serde_json::from_str::<LegacyHeader>(&orig_quick).is_ok());
        assert!(serde_json::from_str::<LegacyHeader>(&quick).is_err());
        let early = quick.replace(r#""v":"trainer-2""#, r#""v":1"#);
        assert!(q2.quick_restore(&early) && q2.trainer_on);
        assert!(!q2.quick_restore(&quick.replace("trainer-2", "trainer-unknown")));
        assert!(q2.quick_restore(&quick));
        assert!(q2.trainer_on);
        assert_eq!(*q2.jobs, *e.jobs);
        assert_eq!(*q2.terrain_tab, *e.terrain_tab);
        let oq = &e.officers[&0];
        let o2 = &q2.officers[&0];
        assert_eq!((o2.base, o2.stats, o2.level, o2.job, o2.max_hp, o2.max_mp), (oq.base, oq.stats, oq.level, oq.job, oq.max_hp, oq.max_mp));

        let snap = e.snapshot();
        assert!(snap.starts_with("5;"));
        assert_eq!(snap.split(';').count(), 22);
        let mut s2 = data_engine().unwrap();
        assert!(s2.restore(&snap));
        assert!(s2.load_base());
        assert!(s2.trainer_on);
        assert_eq!(*s2.jobs, *e.jobs);
        assert_eq!(*s2.terrain_tab, *e.terrain_tab);
        let os = &s2.officers[&0];
        assert_eq!((os.base, os.stats, os.level, os.job, os.max_hp, os.max_mp), (oq.base, oq.stats, oq.level, oq.job, oq.max_hp, oq.max_mp));

        // 旧版本 v1..v4 读取后金手指保持关闭，且不保留之前的修改表
        for v in ["1", "2", "3", "4"] {
            let mut old = data_engine().unwrap();
            old.trainer_on = true;
            old.jobs = Rc::new(vec![9; 27]);
            old.terrain_tab = Rc::new(vec![9; 60]);
            assert!(old.restore(&format!("{v};2;;;;")), "v{v} 应能读取");
            assert!(!old.trainer_on);
            assert!(old.trainer_ui.is_none());
            assert!(old.jobs.is_empty() && old.terrain_tab.is_empty());
        }
        assert!(!data_engine().unwrap().restore("5;2;;;;"), "残缺的 v5 存档应拒绝");

        // 新游戏恢复原版并关闭金手指
        let mut ng = data_engine().unwrap();
        add_roster(&mut ng, &[0]);
        ng.open_camp(1);
        assert!(ng.trainer_set_officer_base(0, 0, 50));
        ng.scene = Scene::Title { pic: Pic::new(1, 1, vec![0]), t: 11 };
        ng.set_input(key::DECIDE, None, false);
        ng.tick();
        assert!(!ng.trainer_on);
        assert!(ng.jobs.is_empty() && ng.terrain_tab.is_empty(), "新游戏清除修改后的兵种/地形表");
    }

    #[test]
    fn trainer_edits_take_effect_in_battle_and_merit_recalc() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        assert!(e.trainer_set_officer_base(0, 0, 50));
        assert!(e.trainer_set_officer_stat(0, 0, 200));
        assert!(e.trainer_set_officer_level(0, 20));
        assert!(e.trainer_set_officer_job(0, 9));
        let o = e.officer(0);
        assert_eq!((o.base[0], o.stats[0], o.level, o.job), (50, 200, 20, 9));
        let mut b = Battle::new(0, e.jobs.clone(), e.terrain_tab.clone());
        b.items = e.items.clone();
        let u = b.make_unit(o.clone(), Side::Player, 5, 5);
        b.units.push(u);
        assert_eq!(b.units[0].off.stats[0], 200, "有效属性进入战斗单位");
        assert_eq!(b.units[0].level, 20);
        assert_eq!(b.units[0].job, 9);
        assert_eq!(b.units[0].max_hp, o.hp_max(&e.items) as i32);
        assert_eq!(b.units[0].hp, o.hp_max(&e.items) as i32);

        let orig_jobs = (*e.jobs).clone();
        let orig_terrain = (*e.terrain_tab).clone();
        assert!(e.trainer_set_job_field(0, 0, 4));
        assert!(e.trainer_set_job_field(0, 5, 7));
        assert!(e.trainer_set_job_field(0, 7, 5));
        assert!(e.trainer_set_terrain_field(0, 0, 0, 12));
        assert!(e.trainer_set_terrain_field(0, 0, 1, 2));

        // 成长档真实影响升级：基础 45（档 4）+ 成长 4 → 每级 +4；原为 3 → +3
        let mut grow = Officer::from_data(0, &e.person_data[0..32]);
        grow.job = 0;
        grow.level = 10;
        grow.stats = [100; 5];
        grow.base = [45; 5];
        grow.max_hp = 200;
        grow.max_mp = 100;
        grow.level_up(&e.jobs, 1);
        assert_eq!(grow.stats[0], 104);
        assert_eq!(grow.level, 11);
        assert_eq!(grow.max_hp, 207, "HP 成长使用修改后的 7");

        // 移动力与地形消耗真实影响移动范围
        let setup = |jobs: Rc<Vec<u8>>, terrain_tab: Rc<Vec<u8>>| -> Battle {
            let mut bb = Battle::new(0, jobs, terrain_tab);
            bb.cols = 12;
            bb.rows = 12;
            bb.terrain = vec![0; 144];
            bb.items = e.items.clone();
            let mut off = Officer::from_data(0, &e.person_data[0..32]);
            off.job = 0;
            off.level = 10;
            let unit = bb.make_unit(off, Side::Player, 6, 6);
            bb.units.push(unit);
            bb
        };
        let b_old = setup(Rc::new(orig_jobs.clone()), Rc::new(orig_terrain.clone()));
        let b_new = setup(e.jobs.clone(), Rc::new((*e.terrain_tab).clone()));
        assert!(b_new.reachable(0).len() < b_old.reachable(0).len(), "移动力 6→5 与地形消耗 1→2 应缩小移动范围");
        let mut e_imp = data_engine().unwrap();
        assert!(e_imp.trainer_set_terrain_field(0, 0, 1, 0xFF));
        let b_imp = setup(e_imp.jobs.clone(), e_imp.terrain_tab.clone());
        assert_eq!(b_imp.reachable(0), vec![(6, 6)], "不可通行地形应困住单位");

        // 功勋模式：修改兵种数据立即完全重算并使用修改后的成长
        let Some(mut em) = data_engine() else { return };
        add_roster(&mut em, &[0]);
        em.merit_mode = true;
        {
            let o = em.officers.get_mut(&0).unwrap();
            o.job = 0;
            o.level = 10;
            o.base = [45; 5];
            o.raw_hp = 100;
            o.raw_mp = 30;
            o.recalc_full(&em.jobs);
        }
        assert_eq!(em.officers[&0].stats[0], 75, "原始成长 3 → base45+10*3");
        assert_eq!(em.officers[&0].max_hp, 100 + 10 * 5);
        assert!(em.trainer_set_job_field(0, 0, 4));
        assert_eq!(em.officers[&0].stats[0], 85, "修改成长 4 后立即重算为 45+10*4");
        assert!(em.trainer_set_job_field(0, 5, 7));
        assert_eq!(em.officers[&0].max_hp, 100 + 10 * 7, "HP 成长修改后全面重算");

        // 功勋 + 金手指快照/中途存档保持两者状态与修改后的表
        em.open_camp(1);
        let msnap = em.snapshot();
        assert!(msnap.starts_with("5;"));
        let mut em2 = data_engine().unwrap();
        assert!(em2.restore(&msnap));
        assert!(em2.load_base());
        assert!(em2.trainer_on && em2.merit_mode);
        assert_eq!(*em2.jobs, *em.jobs);
        assert_eq!(*em2.terrain_tab, *em.terrain_tab);
        let mquick = em.quick_save().unwrap();
        assert!(mquick.contains("\"merit\"") && mquick.contains("\"trainer\""));
        let mut em3 = data_engine().unwrap();
        assert!(em3.quick_restore(&mquick));
        assert!(em3.trainer_on && em3.merit_mode);
        assert_eq!(*em3.jobs, *em.jobs);
    }

    #[test]
    fn trainer_items_equip_and_consumables_work_in_original_and_merit_modes() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        let before = e.officer(0).value(&e.items, 0);
        assert!(e.trainer_add_item(22, 9));
        assert!(e.trainer_add_item(45, 9));
        assert!(e.trainer_add_item(73, 1));
        assert!(e.trainer_add_item(88, 1));
        assert!(e.trainer_add_item(103, 1));
        assert!(e.trainer_add_item(98, 1));
        let idx = |e: &Engine<DirAssets>, id: u8| e.inventory.iter().position(|x| x.0 == id).unwrap();
        assert!(e.equip_from_store(0, idx(&e, 22)), "新增宝物武器可装备");
        assert!(e.equip_from_store(0, idx(&e, 45)), "新增宝物防具可装备");
        assert!(e.equip_from_store(0, idx(&e, 73)), "新增宝物辅助可装备");
        let o = e.officer(0);
        assert_eq!(o.weapon, Some((22, 9)));
        assert_eq!(o.armor, Some((45, 9)));
        assert_eq!(o.acc, Some(73));
        assert!(o.equip_bonus(&e.items, 0) > 0);
        assert!(o.value(&e.items, 0) > before, "新增武器使攻击力实际提高");
        assert!(o.hp_max(&e.items) >= o.max_hp);

        let mut b = Battle::new(0, e.jobs.clone(), e.terrain_tab.clone());
        b.items = e.items.clone();
        b.inventory = e.inventory.clone();
        let u = b.make_unit(o.clone(), Side::Player, 5, 5);
        b.units.push(u);
        // 恢复用米
        b.units[0].hp = 10;
        let inv = b.inventory.iter().position(|x| x.0 == 88).unwrap();
        let msg = b.use_tool(inv, 0);
        assert!(msg.starts_with('+') && b.units[0].hp > 10, "新增消耗品可恢复 HP: {msg}");
        // 经验果
        let lv = b.units[0].off.level;
        let inv = b.inventory.iter().position(|x| x.0 == 103).unwrap();
        let msg = b.use_tool(inv, 0);
        assert!(msg.starts_with("经验+") && b.units[0].off.level > lv, "新增经验果可升级: {msg}");
        // 能力果（原版规则）
        let base0 = b.units[0].off.base[0];
        let stat0 = b.units[0].off.stats[0];
        let inv = b.inventory.iter().position(|x| x.0 == 98).unwrap();
        let msg = b.use_tool(inv, 0);
        assert_eq!(msg, "武力+2");
        assert_eq!(b.units[0].off.base[0], (base0 + 1).min(50));
        assert_eq!(b.units[0].off.stats[0], (stat0 + 1).min(255));

        // 功勋模式：修改兵种成长后经验果升级按新成长完全重算；能力果被拒绝
        let Some(mut em) = data_engine() else { return };
        add_roster(&mut em, &[0]);
        em.merit_mode = true;
        {
            let o = em.officers.get_mut(&0).unwrap();
            o.job = 0;
            o.level = 10;
            o.base = [45; 5];
            o.raw_hp = 100;
            o.raw_mp = 30;
        }
        assert!(em.trainer_set_job_field(0, 0, 4));
        assert!(em.trainer_set_job_field(0, 5, 7));
        assert!(em.trainer_add_item(103, 1));
        assert!(em.trainer_add_item(98, 1));
        let mut bm = Battle::new(0, em.jobs.clone(), em.terrain_tab.clone());
        bm.items = em.items.clone();
        bm.merit_mode = true;
        bm.inventory = em.inventory.clone();
        let u = bm.make_unit(em.officer(0), Side::Player, 5, 5);
        bm.units.push(u);
        let inv = bm.inventory.iter().position(|x| x.0 == 98).unwrap();
        assert!(bm.tool_refusal(inv, 0).is_some(), "功勋模式仍拒绝能力果");
        let msg = bm.use_tool(inv, 0);
        assert!(msg.contains("功勋模式"), "{msg}");
        assert_eq!(bm.units[0].off.base[0], 45);
        let inv = bm.inventory.iter().position(|x| x.0 == 103).unwrap();
        let msg = bm.use_tool(inv, 0);
        assert!(msg.starts_with("经验+"));
        let un = &bm.units[0];
        assert_eq!(un.off.level, 11);
        assert_eq!(un.off.stats[0], 45 + 11 * 4, "升级后按修改后的成长 4 重算");
        assert_eq!(un.off.max_hp, 100 + 11 * 7, "HP 按修改后的 HP 成长 7 重算");
    }

    #[test]
    fn trainer_join_any_person_safe_deployable_and_gains_exp() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        assert!(e.trainer_join_person(119));
        assert!(e.trainer_on);
        assert!(e.roster.contains(&119));
        assert!(e.officers.contains_key(&119));
        let joined = e.officers[&119].clone();
        assert_eq!(joined.person, 119);
        assert!(joined.trainer_exp, "金手指加入的非主要武将可获得经验");
        assert!(joined.level >= 1);
        assert!(!e.trainer_join_person(119), "重复加入安全且无改动");
        let o0 = e.officers[&0].clone();
        assert!(!e.trainer_join_person(0), "加入已有武将不破坏原状态");
        assert_eq!(e.officers[&0].base, o0.base);
        assert_eq!(e.roster.iter().filter(|&&p| p == 0).count(), 1);
        assert!(!e.trainer_join_person(9999));
        let rule = SortieRule { max: 15, forced: vec![], excluded: vec![] };
        assert!(e.auto_sortie(&rule).contains(&119));
        assert!(e.open_sortie(rule, None).is_none());
        assert!(e.sortie_ui.as_ref().is_some_and(|ui| ui.pids.contains(&119)));
        e.sortie_ui = None;
        let before = joined.clone();
        let mut grown = joined.clone();
        let ups = grown.gain_exp(&e.jobs, 100);
        assert!(ups >= 1 && grown.level > before.level, "加入人物可正常获得经验升级");
        let mut generic = Officer::from_data(26, &e.person_data[26 * 32..27 * 32]);
        assert!(!generic.trainer_exp);
        assert_eq!(generic.gain_exp(&e.jobs, 100), 0, "未修改的原版规则保持不变");
        let mut b = Battle::new(0, e.jobs.clone(), e.terrain_tab.clone());
        b.items = e.items.clone();
        let u = b.make_unit(e.officer(119), Side::Player, 4, 4);
        b.units.push(u);
        assert_eq!(b.units[0].person, 119);
        assert_eq!(b.units[0].side, Side::Player);
        assert!(b.units[0].hp > 0);

        e.open_camp(1);
        let quick = e.quick_save().unwrap();
        let mut e2 = data_engine().unwrap();
        assert!(e2.quick_restore(&quick));
        assert!(e2.trainer_on);
        assert!(e2.roster.contains(&119) && e2.officers[&119].trainer_exp);
        let snap = e.snapshot();
        assert!(snap.starts_with("5;"));
        let mut e3 = data_engine().unwrap();
        assert!(e3.restore(&snap));
        assert!(e3.load_base());
        assert!(e3.trainer_on);
        assert!(e3.roster.contains(&119));
        assert!(e3.officers[&119].trainer_exp, "快照保存金手指加入人物的经验资格");
    }

    #[test]
    fn trainer_search_selects_by_id_without_editing_or_saving() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0, 3]);
        e.open_camp(1);
        e.trainer_pref = true;
        let before = e.quick_save().unwrap();
        e.open_trainer();
        click_trainer_confirm(&mut e, true);
        for (page, id) in [(PAGE_OFFICER, 3), (PAGE_ITEM, 22), (PAGE_JOB, 12), (PAGE_TERRAIN, 7), (PAGE_JOIN, 119)] {
            e.trainer_ui.as_mut().unwrap().page = page;
            e.input = Input { tap: true, mouse: Some((560, 56)), ..Default::default() };
            e.update_trainer();
            let all = e.trainer_search("");
            let name = all.iter().find(|x| x.0 == id).unwrap().1.clone();
            assert_eq!(e.trainer_search(&format!(" 0{id} ")), vec![(id, name.clone())]);
            assert!(e.trainer_search(&name).contains(&(id, name)));
            assert!(e.trainer_search("无匹配结果999").is_empty());
            e.input = Input { pressed: key::DECIDE | key::RIGHT | key::TAB, ..Default::default() };
            e.update_trainer();
            assert_eq!(e.trainer_search(" "), all);
            e.trainer_search_finish(Some(id));
            let ui = e.trainer_ui.as_ref().unwrap();
            assert_eq!(ui.page, page);
            assert!(!ui.searching);
            assert_eq!([e.trainer_officer_ids()[ui.officer_sel], ui.item_id, ui.job_sel, ui.terrain_sel, ui.join_sel][page], id);
        }
        assert!(!e.trainer_on && e.trainer_backup_out.is_none());
        e.input = Input { pressed: key::CANCEL, ..Default::default() };
        e.update_trainer();
        assert_eq!(e.quick_save().unwrap(), before);
    }

    #[test]
    fn trainer_ui_keyboard_and_mouse_edit_and_render_all_pages() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        e.trainer_pref = true;
        e.open_camp(1);
        e.open_trainer();
        assert!(e.trainer_ui.is_some());
        assert!(e.trainer_ui.as_ref().unwrap().confirm, "首次打开先确认");
        click_trainer_confirm(&mut e, true);
        assert!(e.trainer_open && !e.trainer_on);
        let base0 = e.officers[&0].base[0];
        let attack = e.officers[&0].value(&e.items, 0);
        e.input = Input { pressed: key::RIGHT, ..Default::default() };
        e.update_trainer();
        assert_eq!(e.officers[&0].base[0], base0 + 1);
        assert_eq!(e.officers[&0].value(&e.items, 0), attack + 1);
        assert!(e.trainer_on);
        e.input = Input { pressed: key::TAB, ..Default::default() };
        e.update_trainer();
        assert_eq!(e.trainer_ui.as_ref().unwrap().page, PAGE_ITEM);
        {
            let ui = e.trainer_ui.as_mut().unwrap();
            ui.item_id = 22;
            ui.item_lv = 9;
        }
        let r = act_rect(0);
        e.input = Input { tap: true, mouse: Some((r.0 + r.2 / 2, r.1 + r.3 / 2)), ..Default::default() };
        e.update_trainer();
        assert!(e.inventory.iter().any(|&(id, lv)| id == 22 && lv == 9));
        let idx = e.inventory.iter().position(|x| x.0 == 22).unwrap();
        e.trainer_ui.as_mut().unwrap().inv_sel = idx;
        e.input = Input { pressed: key::INFO, ..Default::default() };
        e.update_trainer();
        assert!(!e.inventory.iter().any(|x| x.0 == 22));
        for _ in 0..3 {
            e.input = Input { pressed: key::TAB, ..Default::default() };
            e.update_trainer();
        }
        assert_eq!(e.trainer_ui.as_ref().unwrap().page, PAGE_JOIN);
        e.trainer_ui.as_mut().unwrap().join_sel = 119;
        let r = act_rect(0);
        e.input = Input { tap: true, mouse: Some((r.0 + r.2 / 2, r.1 + r.3 / 2)), ..Default::default() };
        e.update_trainer();
        assert!(e.roster.contains(&119));
        e.font = Some(crate::font::Font { all: Vec::new(), ank: Vec::new() });
        for page in 0..PAGE_COUNT {
            e.trainer_ui.as_mut().unwrap().page = page;
            e.render_trainer();
        }
        e.input = Input { cancel: true, ..Default::default() };
        e.update_trainer();
        assert!(e.trainer_ui.is_none());
    }

    #[test]
    fn trainer_carry_resets_modified_tables_for_new_cycle() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        let orig_jobs = (*e.jobs).clone();
        let orig_terrain = (*e.terrain_tab).clone();
        assert!(e.trainer_set_officer_base(0, 0, 50));
        assert!(e.trainer_set_job_field(0, 0, 4));
        assert!(e.trainer_join_person(119));
        assert!(e.trainer_set_terrain_field(0, 0, 0, 15));
        assert!(e.trainer_on);
        e.open_camp(1);
        let snap = e.snapshot();
        assert!(snap.starts_with("5;"));
        let mut r = data_engine().unwrap();
        assert!(r.restore(&snap));
        assert!(r.trainer_on);
        assert_ne!(*r.jobs, orig_jobs);
        assert_ne!(*r.terrain_tab, orig_terrain);
        r.carry_pending = Some(super::super::Carry { officers: Vec::new(), inventory: Vec::new(), gold: 123 });
        assert!(!r.load_base(), "周目继承先清除金手指并重载原版数据表");
        assert!(!r.trainer_on);
        assert!(r.jobs.is_empty() && r.terrain_tab.is_empty());
        assert!(r.load_base());
        assert!(r.officers.values().all(|o| !o.trainer_exp));
        assert!(!r.trainer_on);
        assert_eq!(*r.jobs, orig_jobs);
        assert_eq!(*r.terrain_tab, orig_terrain);
        assert_eq!(r.gold, 123);
    }

    #[test]
    fn trainer_blocks_quicksave_while_window_open_and_menu_entry_state() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        e.open_camp(1);
        assert!(e.can_quick_save());
        e.trainer_pref = true;
        e.open_trainer();
        assert!(e.trainer_ui.is_some());
        assert!(!e.can_quick_save(), "金手指窗口打开时禁用快速存档");
        assert!(!e.can_open_menu());
        assert!(e.can_cancel());
        e.open_merit();
        assert!(e.merit_ui.is_none());
    }
}
