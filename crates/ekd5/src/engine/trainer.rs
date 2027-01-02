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
pub const PAGE_COUNT: usize = 4;
const PAGE_LABELS: [&str; PAGE_COUNT] = ["人物", "道具", "兵种", "地形"];
const PERSON_FILTERS: &[&str] = &["未在队", "全部", "在队"];
const ITEM_FILTERS: &[&str] = &["全部", "武器", "防具", "辅助", "消耗品"];
// 玉玺、蛇矛、没羽箭、方天画戟、雌雄双剑、双鞭、青龙偃月刀、赤兔马、遁甲天书、豆袋、镜铠、白虎宝玉。
const CORE_TREASURES: &[u8] = &[82, 26, 72, 27, 21, 31, 25, 62, 78, 81, 44, 86];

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

#[derive(Clone, Debug)]
enum Action {
    Join(usize),
    Add(u8, String),
    Remove(usize),
}

#[derive(Clone, Debug, Default)]
struct Catalog {
    query: String,
    filter: usize,
    ids: Vec<usize>,
    selected: Option<usize>,
    first: Option<usize>,
    // 临时筛选隐藏了当前行时，清空筛选后仍能回到原人物或道具。
    anchor: Option<(usize, Option<usize>)>,
}

impl Catalog {
    fn position(&self, id: Option<usize>) -> Option<usize> {
        self.ids.iter().position(|&p| Some(p) == id)
    }

    fn top(&self) -> usize {
        self.position(self.first).unwrap_or(0)
    }

    fn select(&mut self, index: usize) {
        self.anchor = None;
        let index = index.min(self.ids.len().saturating_sub(1));
        self.selected = self.ids.get(index).copied();
        let top = top_of(index, self.ids.len(), VISIBLE);
        self.first = self.ids.get(top).copied();
    }

    fn step(&mut self, pressed: u32) -> Option<usize> {
        let index = self.position(self.selected)?;
        let next = if pressed & key::PAGEUP != 0 {
            (index + self.ids.len() - 1) % self.ids.len()
        } else if pressed & key::PAGEDOWN != 0 {
            (index + 1) % self.ids.len()
        } else {
            return None;
        };
        self.select(next);
        self.selected
    }

    fn replace(&mut self, ids: Vec<usize>) {
        let previous = self.position(self.selected).unwrap_or(0);
        let selected = self.selected;
        let anchor = self.anchor.or_else(|| self.selected.map(|id| (id, self.first)));
        self.ids = ids;
        if let Some((id, first)) = anchor {
            if let Some(index) = self.position(Some(id)) {
                self.first = first;
                self.select(index);
                return;
            }
        }
        self.select(self.position(selected).unwrap_or(previous));
        self.anchor = anchor;
    }
}

#[derive(Clone, Debug, Default)]
pub struct TrainerUi {
    /// 操作确认选择：0=确定，1=取消（默认取消）
    pub confirm_sel: usize,
    pub page: usize,
    catalogs: [Catalog; PAGE_COUNT],
    baseline: std::collections::HashMap<usize, Officer>,
    editing: bool,
    inventory: bool,
    action: Option<Action>,
    pub officer_row: usize,
    pub inv_sel: usize,
    pub job_sel: usize,
    pub job_row: usize,
    pub terrain_row: usize,
    pub terrain_sel: usize,
    pub terrain_field: usize,
    pub message: String,
}

const WIN: (i32, i32, i32, i32) = (40, 14, 560, 456);
const TAB_X0: i32 = 52;
const TAB_Y: i32 = 44;
const TAB_W: i32 = 98;
const TAB_H: i32 = 24;
const VISIBLE: usize = 8;
const LIST_START: i32 = 104;
const LINE: i32 = 31;
const FORM: (i32, i32, i32, i32) = (132, 144, 376, 192);
const ACCEPT: (i32, i32, i32, i32) = (194, 288, 112, 32);
const CANCEL: (i32, i32, i32, i32) = (334, 288, 112, 32);

fn filter_rect(i: usize) -> (i32, i32, i32, i32) {
    (52 + 82 * i as i32, 72, 78, 26)
}

fn row_button(row: usize) -> (i32, i32, i32, i32) {
    (514, LIST_START + row as i32 * LINE, 74, 30)
}

const LIST_X: i32 = 52;
const LIST_W: i32 = 160;
const TERRAIN_LIST_X: i32 = 216;
const TERRAIN_LIST_W: i32 = 372;
const RX: i32 = 226;
const RW: i32 = 360;
const ROW_Y: i32 = 90;
const ROW_H: i32 = 32;
const EDIT_ROW_H: i32 = 21;
const ADJ_Y: i32 = 408;
const ADJ_H: i32 = 26;
const ADJ_W: i32 = 80;
const ADJ_GAP: i32 = 6;
const ACT_Y: i32 = 440;
const ACT_H: i32 = 26;
const MSG_Y: i32 = 388;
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

fn top_of(sel: usize, len: usize, rows: usize) -> usize {
    sel.min(len.saturating_sub(1)) / rows * rows
}

const PAGER_Y: i32 = 354;
const PAGER_H: i32 = 32;
const TERRAIN_PAGER_X: i32 = 310;

fn pager_buttons(x: i32) -> [(i32, i32, i32, i32); 2] {
    [(x, PAGER_Y, 60, PAGER_H), (x + 110, PAGER_Y, 60, PAGER_H)]
}

fn page_target(x: i32, tap: (i32, i32), index: usize, len: usize) -> Option<usize> {
    let [prev, next] = pager_buttons(x);
    let top = top_of(index, len, VISIBLE);
    if inside(tap, prev) {
        Some(if top > 0 { top - VISIBLE } else { index })
    } else if inside(tap, next) {
        Some(if top + VISIBLE < len { top + VISIBLE } else { index })
    } else {
        None
    }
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
    pub fn can_open_trainer(&self) -> bool {
        self.camp.as_ref().is_some_and(|camp| camp.info.is_none())
            && self.info_ui.is_none()
            && self.equip_ui.is_none()
            && self.sortie_ui.is_none()
            && self.can_quick_save()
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

    fn person_summary(&self, id: usize) -> (u16, u8) {
        let person = &self.persons[id];
        let (base, job) = self.officers.get(&id).map_or((person.stats, person.job), |o| (o.base, o.job));
        (base.into_iter().map(u16::from).sum::<u16>() * 2, job)
    }

    fn person_label(&self, id: usize) -> String {
        let (sum, job) = self.person_summary(id);
        let name = self.job_names.get(job as usize).map_or("未知", String::as_str);
        format!("{:>3} {} {} 五维合计 {sum}", id, self.persons[id].name, name)
    }

    fn item_rank(&self, id: u8) -> (usize, u8, std::cmp::Reverse<u16>, u8) {
        let kind = self.items.get(id as usize * 25 + 17).copied().unwrap_or(255);
        let cat = item_cat(kind);
        if self.is_treasure(id) {
            if let Some(priority) = CORE_TREASURES.iter().position(|&v| v == id) {
                return (priority, 0, std::cmp::Reverse(0), id);
            }
        }
        let group = match kind {
            0x4c => 1,
            0x4b => 2,
            0x46..=0x4a => 3,
            _ if self.is_treasure(id) => 4,
            0x3f..=0x45 => 6,
            _ if cat == 3 => 7,
            _ => 5,
        };
        let power = crate::officer::item_power(&self.items, id, self.trainer_item_max_level(id));
        (CORE_TREASURES.len() + group, if group == 5 { cat } else { 0 },
            std::cmp::Reverse(if group >= 5 { power } else { 0 }), id)
    }

    fn refresh_catalog(&self, ui: &mut TrainerUi, page: usize) {
        let list = &mut ui.catalogs[page];
        let query = list.query.trim();
        let number = query.parse::<usize>().ok();
        let matches = |id: usize, name: &str| number.map_or_else(|| name.contains(query), |n| n == id);
        let mut ids = Vec::new();
        if page == PAGE_OFFICER {
            for id in 0..self.trainer_person_limit() {
                if matches(id, &self.persons[id].name)
                    && (list.filter == 1 || self.roster.contains(&id) == (list.filter == 2)) {
                    ids.push(id);
                }
            }
            ids.sort_by_cached_key(|&id| (std::cmp::Reverse(self.person_summary(id).0), self.roster.contains(&id), id));
        } else if page == PAGE_ITEM {
            for id in 0..ITEM_COUNT {
                let kind = self.items.get(id * 25 + 17).copied().unwrap_or(255);
                if matches(id, &item_name(&self.items, id as u8))
                    && (list.filter == 0 || list.filter == item_cat(kind) as usize + 1) {
                    ids.push(id);
                }
            }
            ids.sort_by_cached_key(|&id| self.item_rank(id as u8));
        } else {
            let (names, count) = if page == PAGE_JOB {
                (&self.job_names, self.trainer_job_count())
            } else {
                (&self.terrain_names, 30)
            };
            ids.extend((0..count).filter(|&id| matches(id, names.get(id).map_or("", String::as_str))));
        }
        list.replace(ids);
        if let Some(id) = list.selected {
            if page == PAGE_JOB { ui.job_sel = id; }
            if page == PAGE_TERRAIN { ui.terrain_sel = id; }
        }
    }

    pub fn trainer_input(&self) -> Option<(bool, &str)> {
        let ui = self.trainer_ui.as_ref()?;
        if let Some(Action::Add(_, value)) = &ui.action {
            return Some((true, value));
        }
        if ui.action.is_some() || ui.editing || ui.inventory {
            return None;
        }
        Some((false, &ui.catalogs[ui.page].query))
    }

    pub fn trainer_set_input(&mut self, value: String) {
        if self.trainer_input().is_none() { return; }
        let mut ui = self.trainer_ui.take().unwrap();
        ui.message.clear();
        if let Some(Action::Add(_, input)) = &mut ui.action {
            *input = value;
        } else {
            let page = ui.page;
            ui.catalogs[page].query = value;
            self.refresh_catalog(&mut ui, page);
        }
        self.trainer_ui = Some(ui);
    }

    fn can_restore(&self, ui: &TrainerUi, id: usize) -> bool {
        let Some(old) = ui.baseline.get(&id) else { return false };
        self.officers.get(&id).is_some_and(|o| {
            o.base != old.base || o.stats != old.stats || o.level != old.level || o.job != old.job
                || o.max_hp != old.max_hp || o.max_mp != old.max_mp
        })
    }

    fn restore_person(&mut self, ui: &mut TrainerUi, id: usize) {
        if !self.can_restore(ui, id) { return; }
        let old = &ui.baseline[&id];
        let o = self.officers.get_mut(&id).unwrap();
        o.base = old.base;
        o.stats = old.stats;
        o.level = old.level;
        o.job = old.job;
        o.max_hp = old.max_hp;
        o.max_mp = old.max_mp;
        o.raw_hp = old.raw_hp;
        o.raw_mp = old.raw_mp;
        self.trainer_sync_unit(id);
        self.trainer_mark(&format!("还原人物 {id}"));
        self.refresh_catalog(ui, PAGE_OFFICER);
        ui.message = format!("{} 已还原本次修改", self.persons[id].name);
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

    /// 设置确认后直接打开。首次实际修改时才将暂存的原版存档交给宿主。
    pub fn open_trainer(&mut self) -> bool {
        if !self.can_open_trainer() {
            return false;
        }
        if !self.trainer_on {
            self.trainer_pending_backup = self.quick_save();
            if self.trainer_pending_backup.is_none() {
                return false;
            }
            self.trainer_open = true;
        }
        let mut ui = TrainerUi { baseline: self.officers.clone(), confirm_sel: 1, ..Default::default() };
        for page in 0..PAGE_COUNT {
            self.refresh_catalog(&mut ui, page);
        }
        self.trainer_ui = Some(ui);
        self.sounds.push(Sound::Effect("SE00.WAV".into()));
        true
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
        if self.item_error(id).is_some() {
            return false;
        }
        self.insert_trainer_item(id, lv)
    }

    fn insert_trainer_item(&mut self, id: u8, lv: u8) -> bool {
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
    fn can_join_person(&self, p: usize) -> bool {
        if p >= self.trainer_person_limit() || self.roster.contains(&p) {
            return false;
        }
        self.officers.contains_key(&p) || self.person_data.get(p * 32..p * 32 + 32).is_some_and(|r| {
            !self.persons[p].name.trim().is_empty() && r[0] != 0
                && (r[26] as usize) < self.trainer_job_count() && r[23..25] != [0, 0]
        })
    }

    pub fn trainer_join_person(&mut self, p: usize) -> bool {
        if !self.can_join_person(p) { return false; }
        if self.officers.contains_key(&p) {
            self.roster.push(p);
            self.officers.get_mut(&p).unwrap().trainer_exp = true;
            self.note_treasures();
            return self.trainer_mark(&format!("加入人物 {p}"));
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
        let Some(person) = ui.catalogs[PAGE_OFFICER].selected else { return };
        let ok = self.trainer_adjust_officer_field(person, ui.officer_row, delta);
        self.sounds.push(Sound::Effect(if ok { "SE02.WAV" } else { "SE00.WAV" }.into()));
        if ok { self.refresh_catalog(ui, PAGE_OFFICER); }
        ui.message = if ok {
            format!("人物{person} {} 已调整", OFFICER_LABELS[ui.officer_row])
        } else {
            "已到上下限或数值未改变".into()
        };
    }

    fn trainer_job_msg(&mut self, ui: &mut TrainerUi, delta: i32) {
        if ui.catalogs[PAGE_JOB].ids.is_empty() { return; }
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
        if ui.catalogs[PAGE_TERRAIN].ids.is_empty() { return; }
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

    fn item_error(&self, id: u8) -> Option<&'static str> {
        let offset = id as usize * 25;
        if id as usize >= ITEM_COUNT || self.items.len() < offset + 25
            || self.items[offset + 17] == 255 || item_name(&self.items, id).trim().is_empty() {
            return Some("该道具不允许添加");
        }
        if self.is_treasure(id) && !self.missing_treasures().contains(&id) {
            return Some("已持有该宝物");
        }
        (self.inventory.len() >= STORE_MAX).then_some("仓库已满（200）")
    }

    fn add_item(&mut self, ui: &mut TrainerUi, id: u8, level: u8) {
        if let Some(error) = self.item_error(id) {
            ui.message = error.into();
        } else {
            self.insert_trainer_item(id, level);
            ui.inv_sel = self.inventory.len() - 1;
            ui.message = format!("已添加 {} Lv{level}", item_name(&self.items, id));
        }
    }

    fn activate(&mut self, ui: &mut TrainerUi) {
        let Some(id) = ui.catalogs[ui.page].selected else { return };
        ui.message.clear();
        ui.confirm_sel = 1;
        if ui.page == PAGE_OFFICER {
            if self.roster.contains(&id) {
                ui.editing = true;
                ui.officer_row = 0;
            } else if self.can_join_person(id) {
                ui.action = Some(Action::Join(id));
            } else {
                ui.message = "该人物无法加入".into();
            }
        } else if let Some(error) = self.item_error(id as u8) {
            ui.message = error.into();
        } else if self.trainer_item_max_level(id as u8) > 1 {
            ui.confirm_sel = 0;
            ui.action = Some(Action::Add(id as u8, "1".into()));
        } else {
            self.add_item(ui, id as u8, 1);
        }
    }

    fn resolve_action(&mut self, ui: &mut TrainerUi, accept: bool) {
        let Some(action) = ui.action.take() else { return };
        ui.message.clear();
        if !accept { return; }
        match action {
            Action::Join(id) => {
                if self.trainer_join_person(id) {
                    ui.baseline.insert(id, self.officers[&id].clone());
                    self.refresh_catalog(ui, PAGE_OFFICER);
                    let list = &mut ui.catalogs[PAGE_OFFICER];
                    list.anchor = None;
                    if list.filter == 0 {
                        let index = list.position(list.selected).unwrap_or(0);
                        let valid = |&id: &usize| self.can_join_person(id);
                        if let Some(next) = list.ids.iter().skip(index).position(valid) {
                            list.select(index + next);
                        } else if let Some(previous) = list.ids.iter().take(index).rposition(valid) {
                            list.select(previous);
                        }
                    }
                    ui.message = format!("{} 已加入队伍", self.persons[id].name);
                } else {
                    ui.message = "该人物无法加入".into();
                }
            }
            Action::Add(id, value) => {
                let max = self.trainer_item_max_level(id);
                let level = value.trim().parse::<u8>().ok().filter(|lv| (1..=max).contains(lv));
                if let Some(level) = level {
                    self.add_item(ui, id, level);
                } else {
                    ui.message = format!("等级超出范围，请输入 1..{max} 的整数");
                    ui.action = Some(Action::Add(id, value));
                }
            }
            Action::Remove(index) => {
                if self.trainer_remove_item(index) {
                    ui.inv_sel = index.min(self.inventory.len().saturating_sub(1));
                    ui.message = "已删除道具".into();
                }
            }
        }
    }

    fn turn_trainer_page(&self, ui: &mut TrainerUi, tap: (i32, i32)) -> bool {
        if ui.editing { return false; }
        if ui.page == PAGE_TERRAIN {
            if let Some(index) = page_target(LIST_X, tap, ui.terrain_row, self.trainer_move_rows()) {
                ui.terrain_row = index;
                return true;
            }
        }
        let x = if ui.page == PAGE_TERRAIN { TERRAIN_PAGER_X } else { LIST_X };
        if ui.inventory {
            if let Some(index) = page_target(x, tap, ui.inv_sel, self.inventory.len()) {
                ui.inv_sel = index;
                return true;
            }
            return false;
        }
        let list = &mut ui.catalogs[ui.page];
        let current = list.position(list.selected).unwrap_or(0);
        let Some(index) = page_target(x, tap, current, list.ids.len()) else { return false };
        if index != current {
            list.select(index);
            if let Some(id) = list.selected {
                if ui.page == PAGE_JOB { ui.job_sel = id; }
                if ui.page == PAGE_TERRAIN { ui.terrain_sel = id; }
            }
        }
        true
    }

    fn update_catalog(&mut self, ui: &mut TrainerUi) {
        let inp = &self.input;
        let pr = inp.pressed;
        let tap = if inp.tap { inp.mouse } else { None };
        let hit = |r| tap.is_some_and(|m| inside(m, r));
        let decide = pr & key::DECIDE != 0 && !inp.click;
        let page = ui.page;
        if ui.editing {
            if let Some((x, y)) = tap {
                if x >= RX && y >= ROW_Y && y < ROW_Y + OFFICER_FIELDS as i32 * EDIT_ROW_H {
                    ui.officer_row = ((y - ROW_Y) / EDIT_ROW_H) as usize;
                }
            }
            if pr & key::UP != 0 { ui.officer_row = (ui.officer_row + OFFICER_FIELDS - 1) % OFFICER_FIELDS; }
            if pr & key::DOWN != 0 { ui.officer_row = (ui.officer_row + 1) % OFFICER_FIELDS; }
            if hit(act_rect(0)) || pr & key::INFO != 0 {
                if let Some(id) = ui.catalogs[page].selected { self.restore_person(ui, id); }
            } else if hit(act_rect(1)) || decide {
                ui.editing = false;
            } else if let Some(delta) = [-5, -1, 1, 5].into_iter().enumerate()
                .find_map(|(i, d)| hit(adj_rect(i)).then_some(d))
                .or_else(|| (pr & key::LEFT != 0).then_some(-1))
                .or_else(|| (pr & key::RIGHT != 0).then_some(1)) {
                self.trainer_officer_msg(ui, delta);
            }
            return;
        }
        if page == PAGE_ITEM {
            if hit(act_rect(0)) {
                ui.inventory = !ui.inventory;
                ui.message.clear();
                return;
            }
            if hit(adj_rect(2)) || hit(adj_rect(3)) {
                self.trainer_gold_msg(ui, if hit(adj_rect(2)) { -1000 } else { 1000 });
                return;
            }
            if pr & key::INFO != 0 || (ui.inventory && (hit(act_rect(1)) || decide)) {
                if !self.inventory.is_empty() {
                    ui.inventory = true;
                    ui.confirm_sel = 1;
                    ui.action = Some(Action::Remove(ui.inv_sel));
                    ui.message.clear();
                }
                return;
            }
        }
        let delta = if pr & key::UP != 0 { -1 } else if pr & key::DOWN != 0 { 1 }
            else if pr & key::PAGEUP != 0 { -(VISIBLE as isize) }
            else if pr & key::PAGEDOWN != 0 { VISIBLE as isize } else { 0 };
        let row = tap.filter(|&(x, y)| x >= LIST_X && x < 588 && y >= LIST_START && y < LIST_START + VISIBLE as i32 * LINE)
            .map(|(_, y)| ((y - LIST_START) / LINE) as usize);
        if ui.inventory {
            let top = top_of(ui.inv_sel, self.inventory.len(), VISIBLE);
            let index = row.map_or(ui.inv_sel.saturating_add_signed(delta), |r| top + r);
            if index < self.inventory.len() || row.is_none() {
                ui.inv_sel = index.min(self.inventory.len().saturating_sub(1));
            }
            return;
        }
        let filters = if page == PAGE_OFFICER { PERSON_FILTERS } else { ITEM_FILTERS };
        if let Some(i) = (0..filters.len()).find(|&i| hit(filter_rect(i))) {
            ui.catalogs[page].filter = i;
            ui.message.clear();
            self.refresh_catalog(ui, page);
            return;
        }
        let list = &mut ui.catalogs[page];
        if let Some(row) = row {
            let index = list.top() + row;
            if index < list.ids.len() {
                list.select(index);
                if hit(row_button(row)) { self.activate(ui); }
            }
        } else if delta != 0 {
            let index = list.position(list.selected).unwrap_or(0);
            list.select(index.saturating_add_signed(delta));
        } else if decide {
            self.activate(ui);
        }
    }

    fn trainer_gold_msg(&mut self, ui: &mut TrainerUi, delta: i32) {
        let ok = self.trainer_adjust_gold(delta);
        self.sounds.push(Sound::Effect(if ok { "SE02.WAV" } else { "SE00.WAV" }.into()));
        ui.message = if ok { format!("金钱 = {}", self.gold) } else { "金钱已到上下限".into() };
    }

    /// 本阵金手指窗口输入
    pub fn update_trainer(&mut self) {
        let Some(mut ui) = self.trainer_ui.take() else { return };
        let inp = self.input.clone();
        let cancel = inp.alt || inp.pressed & key::CANCEL != 0 || (inp.cancel && inp.mouse.is_none());
        let tap = if inp.tap { inp.mouse } else { None };
        if ui.action.is_some() {
            if inp.pressed & key::LEFT != 0 { ui.confirm_sel = 0; }
            if inp.pressed & key::RIGHT != 0 { ui.confirm_sel = 1; }
            if cancel || tap.is_some_and(|m| inside(m, CANCEL)) {
                self.resolve_action(&mut ui, false);
            } else if tap.is_some_and(|m| inside(m, ACCEPT)) || (inp.pressed & key::DECIDE != 0 && !inp.click) {
                let accept = ui.confirm_sel == 0 || inp.tap;
                self.resolve_action(&mut ui, accept);
            }
            self.trainer_ui = Some(ui);
            return;
        }
        if cancel && (ui.editing || ui.inventory) {
            ui.editing = false;
            ui.inventory = false;
            self.trainer_ui = Some(ui);
            return;
        }
        if cancel || tap.is_some_and(|m| !inside(m, WIN) || inside(m, close_rect())) {
            self.trainer_open = false;
            self.trainer_pending_backup = None;
            self.sounds.push(Sound::Effect("SE01.WAV".into()));
            return;
        }
        if let Some((mx, my)) = tap {
            if self.turn_trainer_page(&mut ui, (mx, my)) {
                ui.message.clear();
                self.trainer_ui = Some(ui);
                return;
            }
            if my >= TAB_Y && my < TAB_Y + TAB_H {
                for i in 0..PAGE_COUNT {
                    if mx >= TAB_X0 + i as i32 * TAB_W && mx < TAB_X0 + (i + 1) as i32 * TAB_W {
                        ui.page = i;
                        ui.editing = false;
                        ui.inventory = false;
                        ui.message.clear();
                        self.sounds.push(Sound::Effect("SE00.WAV".into()));
                        break;
                    }
                }
                self.trainer_ui = Some(ui);
                return;
            }
            if ui.page <= PAGE_ITEM {
                self.update_catalog(&mut ui);
                self.trainer_ui = Some(ui);
                return;
            }
            if my >= ADJ_Y && my < ADJ_Y + ADJ_H {
                for i in 0..4 {
                    if inside((mx, my), adj_rect(i)) {
                        match ui.page {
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
                    PAGE_JOB => {
                        let list = &mut ui.catalogs[PAGE_JOB];
                        let row = ((my - ROW_Y) / ROW_H) as usize;
                        if mx >= LIST_X && mx < LIST_X + LIST_W && row < VISIBLE {
                            if let Some(&id) = list.ids.get(list.top() + row) {
                                ui.job_sel = id;
                                list.select(list.top() + row);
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
                        if mx >= LIST_X && mx < LIST_X + LIST_W && row < VISIBLE && rows > 0 {
                            let top = top_of(ui.terrain_row.min(rows - 1), rows, VISIBLE);
                            if top + row < rows {
                                ui.terrain_row = top + row;
                                self.sounds.push(Sound::Effect("SE00.WAV".into()));
                            }
                        } else if mx >= TERRAIN_LIST_X && mx < TERRAIN_LIST_X + TERRAIN_LIST_W && row < VISIBLE {
                            let list = &mut ui.catalogs[PAGE_TERRAIN];
                            if let Some(&id) = list.ids.get(list.top() + row) {
                                ui.terrain_sel = id;
                                list.select(list.top() + row);
                                if mx >= TERRAIN_LIST_X + 300 {
                                    ui.terrain_field = 1;
                                } else if mx >= TERRAIN_LIST_X + 190 {
                                    ui.terrain_field = 0;
                                }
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
            ui.editing = false;
            ui.inventory = false;
            ui.page = (ui.page + 1) % PAGE_COUNT;
            ui.message.clear();
            self.sounds.push(Sound::Effect("SE00.WAV".into()));
            self.trainer_ui = Some(ui);
            return;
        }
        let pr = inp.pressed;
        let decide = pr & key::DECIDE != 0 && !inp.click;
        match ui.page {
            PAGE_OFFICER | PAGE_ITEM => self.update_catalog(&mut ui),
            PAGE_JOB => {
                let n = ui.catalogs[PAGE_JOB].ids.len();
                if n > 0 {
                    if pr & key::UP != 0 {
                        ui.job_row = (ui.job_row + JOB_FIELDS - 1) % JOB_FIELDS;
                    }
                    if pr & key::DOWN != 0 {
                        ui.job_row = (ui.job_row + 1) % JOB_FIELDS;
                    }
                    if let Some(id) = ui.catalogs[PAGE_JOB].step(pr) {
                        ui.job_sel = id;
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
                    if let Some(id) = ui.catalogs[PAGE_TERRAIN].step(pr) {
                        ui.terrain_sel = id;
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
            _ => {}
        }
        self.trainer_ui = Some(ui);
    }


    pub fn render_trainer(&mut self) {
        let Some(ui) = self.trainer_ui.as_ref() else { return };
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
        let mut lines = Vec::new();
        let mut dialog = None;
        let mut restore = false;
        if ui.page <= PAGE_ITEM && !ui.inventory {
            let list = &ui.catalogs[ui.page];
            if ui.editing {
                restore = list.selected.is_some_and(|id| self.can_restore(ui, id));
            } else {
                for &id in list.ids.iter().skip(list.top()).take(VISIBLE) {
                    let (name, detail, button, enabled) = if ui.page == PAGE_OFFICER {
                        let (sum, job) = self.person_summary(id);
                        let job = job_names.get(job as usize).map_or("未知", String::as_str);
                        let joined = roster.contains(&id);
                        let status = if joined { "在队" } else { "未在队" };
                        (persons[id].name.clone(), format!("{job}  五维合计 {sum}  {status}"),
                            if joined { "编辑" } else { "加入" }, joined || self.can_join_person(id))
                    } else {
                        let item = id as u8;
                        let kind = items.get(id * 25 + 17).copied().unwrap_or(255);
                        let cat = ITEM_FILTERS[1 + item_cat(kind) as usize];
                        let mut effect = super::equip::extra_text(&items, item);
                        if effect.is_empty() {
                            effect = super::equip::effect_text(&items, item, self.trainer_item_max_level(item));
                        }
                        if let Some(&amount) = items.get(id * 25 + 21) {
                            match kind {
                                0x4b => effect = format!("经验+{amount}"),
                                0x3f | 0x40 | 0x46..=0x4a => effect.push_str(&format!(" +{amount}")),
                                _ => {}
                            }
                        }
                        let error = self.item_error(item);
                        let button = match error {
                            Some("已持有该宝物") => "已持有",
                            Some("该道具不允许添加") => "不可加",
                            Some(_) => "已满",
                            None => "添加",
                        };
                        (item_name(&items, item), format!("{cat}  {effect}"), button, error.is_none())
                    };
                    lines.push((id, name, detail, button, enabled));
                }
            }
        }
        if let Some(action) = &ui.action {
            dialog = Some(match action {
                Action::Join(id) => ("确认加入队伍", self.person_label(*id), String::new()),
                Action::Add(id, _) => ("添加装备", item_name(&items, *id),
                    format!("本次等级 1..{}", self.trainer_item_max_level(*id))),
                Action::Remove(index) => {
                    let (id, lv) = inventory[*index];
                    ("确认删除道具", format!("{} Lv{lv}", item_name(&items, id)), "删除后无法撤销".into())
                }
            });
        }
        let mut officer_view: Option<(usize, crate::officer::Officer, String)> = None;
        let terrain_rows = self.trainer_move_rows();
        match ui.page {
            PAGE_OFFICER if ui.editing => {
                if let Some(p) = ui.catalogs[PAGE_OFFICER].selected {
                    if let Some(o) = self.officers.get(&p) {
                        let job_name = job_names.get(o.job as usize).cloned().unwrap_or_else(|| format!("兵种{}", o.job));
                        officer_view = Some((p, o.clone(), job_name));
                    }
                }
            }
            _ => {}
        }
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
        match ui.page {
            PAGE_OFFICER if ui.editing => {
                draw_text(scr, f, LIST_X, 90, "基础值决定成长", navy);
                draw_text(scr, f, LIST_X, 114, "括号内为面板值", navy);
                draw_text(scr, f, LIST_X, 150, "有效值为当前能力", navy);
                draw_text(scr, f, LIST_X, 174, "未计装备加成", navy);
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
                    draw_text(scr, f, RX, ROW_Y - 20, &format!("人物 {p}  {}", persons[*p].name), navy);
                    for row in 0..OFFICER_FIELDS {
                        let y = ROW_Y + row as i32 * EDIT_ROW_H;
                        let selected = row == ui.officer_row.min(OFFICER_FIELDS - 1);
                        if selected {
                            scr.fill(RX - 4, y - 1, RW + 8, EDIT_ROW_H, sel_bg);
                        }
                        let c = if selected { white } else { TEXT };
                        draw_text(scr, f, RX + 4, y, OFFICER_LABELS[row], c);
                        draw_text(scr, f, RX + 120, y, &vals[row], c);
                        draw_text(scr, f, RX + 270, y, ranges[row], if selected { white } else { dark });
                    }
                }
            }
            PAGE_ITEM if ui.inventory => {
                draw_text(scr, f, LIST_X, 78, &format!("仓库 {inventory_len}/200"), navy);
                let top = top_of(ui.inv_sel, inventory_len, VISIBLE);
                for (row, &(id, lv)) in inventory.iter().skip(top).take(VISIBLE).enumerate() {
                    let y = LIST_START + row as i32 * LINE;
                    let selected = top + row == ui.inv_sel;
                    if selected { scr.fill(LIST_X, y, 536, LINE, sel_bg); }
                    draw_text(scr, f, LIST_X + 4, y + 5, &format!("{id:>3}  {} Lv{lv}", item_name(&items, id)),
                        if selected { white } else { TEXT });
                }
            }
            PAGE_OFFICER | PAGE_ITEM => {
                let list = &ui.catalogs[ui.page];
                let filters = if ui.page == PAGE_OFFICER { PERSON_FILTERS } else { ITEM_FILTERS };
                for (i, label) in filters.iter().enumerate() {
                    let r = filter_rect(i);
                    draw_button(scr, f, r, label, true, hover_m.is_some_and(|m| inside(m, r)), hc);
                    if list.filter == i {
                        scr.fill(r.0 + 2, r.1 + 2, r.2 - 4, r.3 - 4, navy);
                        draw_text(scr, f, r.0 + (r.2 - text_w(label)) / 2, r.1 + 5, label, white);
                    }
                }
                if lines.is_empty() {
                    draw_text(scr, f, LIST_X, 134, "没有匹配项，请调整搜索或筛选", navy);
                }
                for (row, (id, name, detail, button, enabled)) in lines.iter().enumerate() {
                    let y = LIST_START + row as i32 * LINE;
                    let selected = list.selected == Some(*id);
                    if selected { scr.fill(LIST_X, y, 536, LINE, sel_bg); }
                    let color = if selected { white } else { TEXT };
                    draw_text(scr, f, LIST_X + 4, y + 5, &format!("{id:>3}"), color);
                    draw_text(scr, f, 90, y + 5, name, color);
                    draw_text(scr, f, 224, y + 5, detail, color);
                    let r = row_button(row);
                    draw_button(scr, f, r, button, *enabled, hover_m.is_some_and(|m| inside(m, r)), hc);
                }

            }
            PAGE_JOB => {
                let list = &ui.catalogs[PAGE_JOB];
                let n = list.ids.len();
                draw_text(scr, f, LIST_X, ROW_Y - 20, &format!("兵种（{}）", n), navy);
                if n > 0 {
                    let sel = ui.job_sel;
                    for (row, &k) in list.ids.iter().skip(list.top()).take(VISIBLE).enumerate() {
                        let y = ROW_Y + row as i32 * ROW_H + 6;
                        if k == sel {
                            scr.fill(LIST_X - 2, y - 6, LIST_W - 2, ROW_H, sel_bg);
                        }
                        let label = format!("{:>2} {}", k, job_name_of(k));
                        draw_text(scr, f, LIST_X, y, &label, if k == sel { white } else { TEXT });
                    }
                    let job = sel;
                    let row = ui.job_row.min(JOB_FIELDS - 1);
                    let get = |fld: usize| -> u8 {
                        let off = match fld { 0..=4 => 2 + fld, 5 => 7, 6 => 8, _ => 0 };
                        jobs_snapshot.get(job * 27 + off).copied().unwrap_or(0)
                    };
                    draw_text(scr, f, RX, ROW_Y - 20, &format!("兵种 {job} 成长设定"), navy);
                    draw_text(scr, f, RX, 360, "成长档 0=-  1=C  2=B  3=A  4=S", navy);
                    let ranges = ["0..4", "0..4", "0..4", "0..4", "0..4", "0..10", "0..10", "1..10"];
                    for i in 0..JOB_FIELDS {
                        let y = ROW_Y + i as i32 * ROW_H + 6;
                        let selected = i == row;
                        if selected {
                            scr.fill(RX - 4, y - 6, RW + 8, ROW_H, sel_bg);
                        }
                        let c = if selected { white } else { TEXT };
                        draw_text(scr, f, RX + 4, y, JOB_LABELS[i], c);
                        draw_text(scr, f, RX + 130, y, &format!("{}", get(i)), c);
                        draw_text(scr, f, RX + 270, y, ranges[i], if selected { white } else { dark });
                    }
                }
            }
            PAGE_TERRAIN => {
                draw_text(scr, f, LIST_X, ROW_Y - 20, "选择兵种", navy);
                if terrain_rows > 0 {
                    let rowsel = ui.terrain_row.min(terrain_rows - 1);
                    let top = top_of(rowsel, terrain_rows, VISIBLE);
                    for row in 0..VISIBLE.min(terrain_rows.saturating_sub(top)) {
                        let k = top + row;
                        let y = ROW_Y + row as i32 * ROW_H + 6;
                        if k == rowsel {
                            scr.fill(LIST_X - 2, y - 6, LIST_W - 2, ROW_H, sel_bg);
                        }
                        let jidx = if k < 13 { k * 3 } else { 0x1A + k };
                        let label = job_names.get(jidx).cloned().unwrap_or_else(|| format!("类型{k}"));
                        draw_text(scr, f, LIST_X, y, &format!("{:>2} {}", k, label), if k == rowsel { white } else { TEXT });
                    }
                    let tsel = ui.terrain_sel.min(29);
                    let list = &ui.catalogs[PAGE_TERRAIN];
                    draw_text(scr, f, TERRAIN_LIST_X, ROW_Y - 20, "选择地形", navy);
                    draw_text(scr, f, TERRAIN_LIST_X + 190, ROW_Y - 20, "效果", if ui.terrain_field == 0 { yellow } else { dark });
                    draw_text(scr, f, TERRAIN_LIST_X + 300, ROW_Y - 20, "消耗", if ui.terrain_field == 1 { yellow } else { dark });
                    for (row, &k) in list.ids.iter().skip(list.top()).take(VISIBLE).enumerate() {
                        let y = ROW_Y + row as i32 * ROW_H + 6;
                        if k == tsel {
                            scr.fill(TERRAIN_LIST_X - 2, y - 6, TERRAIN_LIST_W, ROW_H, sel_bg);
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
                    if !list.ids.is_empty() && ui.message.is_empty() {
                        let job = job_name_of(if rowsel < 13 { rowsel * 3 } else { 0x1A + rowsel });
                        let terrain = terrain_names.get(tsel).map_or("地形", String::as_str);
                        let cost = if terrain_sel_val.1 == 0xFF { "×".into() } else { terrain_sel_val.1.to_string() };
                        let result = format!("{job} / {terrain}  效果 {}%  消耗 {cost}（×不可通行）", terrain_sel_val.0 as i32 * 10);
                        draw_text(scr, f, LIST_X, MSG_Y, &result, navy);
                    }
                }
            }
            _ => {}
        }
        if !ui.editing {
            let mut draw_pager = |x: i32, index: usize, len: usize| {
                let top = top_of(index, len, VISIBLE);
                let [prev, next] = pager_buttons(x);
                for (r, label, enabled) in [(prev, "上一页", top > 0), (next, "下一页", top + VISIBLE < len)] {
                    draw_button(scr, f, r, label, enabled, hover_m.is_some_and(|m| inside(m, r)), hc);
                }
                let page = if len == 0 { 0 } else { top / VISIBLE + 1 };
                let count = format!("{page}/{}", len.div_ceil(VISIBLE));
                draw_text(scr, f, x + 85 - text_w(&count) / 2, PAGER_Y + 8, &count, navy);
            };
            if ui.page == PAGE_TERRAIN {
                draw_pager(LIST_X, ui.terrain_row, terrain_rows);
            }
            let list = &ui.catalogs[ui.page];
            let (index, len) = if ui.inventory {
                (ui.inv_sel, inventory_len)
            } else {
                (list.position(list.selected).unwrap_or(0), list.ids.len())
            };
            draw_pager(if ui.page == PAGE_TERRAIN { TERRAIN_PAGER_X } else { LIST_X }, index, len);
        }
        if ui.page >= PAGE_JOB && ui.catalogs[ui.page].ids.is_empty() {
            draw_text(scr, f, if ui.page == PAGE_JOB { LIST_X } else { TERRAIN_LIST_X + 16 }, 104, "没有匹配项", navy);
        }
        if !ui.message.is_empty() && dialog.is_none() {
            scr.fill(LIST_X, MSG_Y - 4, 536, 24, navy);
            draw_text(scr, f, LIST_X + 6, MSG_Y, &ui.message, yellow);
        }
        if ui.editing || ui.page >= PAGE_JOB {
            for (i, label) in ["-5", "-1", "+1", "+5"].iter().enumerate() {
                let r = adj_rect(i);
                draw_button(scr, f, r, label, true, hover_m.is_some_and(|m| inside(m, r)), hc);
            }
        }
        if ui.editing {
            draw_button(scr, f, act_rect(0), "还原", restore, hover_m.is_some_and(|m| inside(m, act_rect(0))), hc);
            draw_button(scr, f, act_rect(1), "列表", true, hover_m.is_some_and(|m| inside(m, act_rect(1))), hc);
        } else if ui.page == PAGE_ITEM {
            draw_text(scr, f, RX, 412, &format!("金钱 {gold}"), navy);
            for (i, label) in [(2, "金钱-1000"), (3, "金钱+1000")] {
                let r = adj_rect(i);
                draw_button(scr, f, r, label, true, hover_m.is_some_and(|m| inside(m, r)), hc);
            }
            draw_button(scr, f, act_rect(0), if ui.inventory { "道具列表" } else { "库存" }, true, hover_m.is_some_and(|m| inside(m, act_rect(0))), hc);
            if ui.inventory {
                draw_button(scr, f, act_rect(1), "删除", inventory_len > 0, hover_m.is_some_and(|m| inside(m, act_rect(1))), hc);
            }
        } else if ui.page == PAGE_TERRAIN {
            let lbl = if ui.terrain_field == 0 { "切换：效果" } else { "切换：消耗" };
            draw_button(scr, f, act_rect(0), lbl, terrain_rows > 0, hover_m.is_some_and(|m| inside(m, act_rect(0))), hc);
        }
        let cr = close_rect();
        draw_button(scr, f, cr, "返回", true, hover_m.is_some_and(|m| inside(m, cr)), hc);
        let footer = match ui.page {
            PAGE_JOB => "Tab切换 翻页换兵种",
            PAGE_TERRAIN => "Tab切换 翻页选地形",
            _ if ui.editing => "上下选项 左右调整",
            _ => "上下选择 回车操作",
        };
        draw_text(scr, f, WIN.0 + 10, ACT_Y + 6, footer, dark);
        if let Some((title, description, hint)) = dialog {
            frame_box(scr, FORM.0, FORM.1, FORM.2, FORM.3);
            scr.fill(FORM.0 + 2, FORM.1 + 2, FORM.2 - 4, 24, navy);
            draw_text(scr, f, 144, 149, title, white);
            draw_text(scr, f, 144, 184, &description, TEXT);
            draw_text(scr, f, 144, 216, &hint, navy);
            if !ui.message.is_empty() {
                scr.fill(144, 250, 352, 24, navy);
                draw_text(scr, f, 150, 254, &ui.message, yellow);
            }
            for (i, (r, label)) in [(ACCEPT, "确认"), (CANCEL, "取消")].into_iter().enumerate() {
                if ui.confirm_sel == i { scr.fill(r.0 - 2, r.1 - 2, r.2 + 4, r.3 + 4, navy); }
                draw_button(scr, f, r, label, true, hover_m.is_some_and(|m| inside(m, r)), hc);
            }
        }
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

    #[test]
    fn trainer_requires_savable_camp_and_actual_change_to_lock() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        assert!(!e.can_open_trainer());
        assert!(!e.open_trainer());
        assert!(e.trainer_ui.is_none() && e.trainer_pending_backup.is_none());
        let base0 = e.officers[&0].base[0];
        let attack = e.officers[&0].value(&e.items, 0);
        assert!(!e.trainer_set_officer_base(0, 0, base0 as i32), "写回原值不算修改");
        assert!(!e.trainer_on);
        assert!(e.trainer_set_officer_base(0, 0, base0 as i32 + 1));
        assert!(e.trainer_on);
        assert_eq!(e.officers[&0].base[0], base0 + 1);
        assert_eq!(e.officers[&0].value(&e.items, 0), attack + 1);
        assert!(!e.can_open_trainer());
        assert!(!e.open_trainer());
    }

    #[test]
    fn trainer_confirm_open_close_and_pre_modification_backup() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0]);
        e.open_camp(1);
        let base0 = e.officers[&0].base[0];
        let original = e.quick_save().unwrap();
        assert!(e.can_open_trainer());
        assert!(e.open_trainer());
        assert!(e.trainer_input().is_some());
        assert!(!e.open_trainer());
        assert!(e.trainer_pending_backup.is_some(), "打开时先暂存修改前存档");
        assert!(e.trainer_open && !e.trainer_on);
        assert!(e.trainer_backup_out.is_none(), "未修改不产生备份");
        e.input = Input { cancel: true, ..Default::default() };
        e.update_trainer();
        assert!(e.trainer_ui.is_none());
        assert!(!e.trainer_open && !e.trainer_on, "未修改可关闭回原版状态");
        assert!(e.trainer_backup_out.is_none());
        assert_eq!(e.quick_save().unwrap(), original);

        e.update_camp();
        assert!(e.camp_snap.is_some());
        // 再次确认并实际修改：自动锁定为开，并发出修改前存档备份
        assert!(e.open_trainer());
        assert!(e.trainer_set_officer_base(0, 0, base0 as i32 + 1));
        assert!(e.trainer_on);
        assert!(e.camp_snap.is_none());
        let backup = e.trainer_backup_out.take().expect("首次修改必须发出备份");
        assert!(backup.starts_with('{') && !backup.contains("\"trainer\""), "备份应是修改前的原版中途存档");
        // 关闭窗口后仍锁定；设置确认后直接进入
        e.input = Input { cancel: true, ..Default::default() };
        e.update_trainer();
        assert!(e.trainer_ui.is_none() && e.trainer_on && !e.trainer_open);
        e.input = Input::default();
        e.update_camp();
        let regroup = &e.camp_snap.as_ref().unwrap().1;
        assert!(regroup.contains(r#""trainer""#));
        assert!(e.can_open_trainer());
        assert!(e.open_trainer());
        assert!(e.trainer_input().is_some() && e.trainer_pending_backup.is_none());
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
    fn camp_menu_clicks_missed_treasures_and_sortie_in_both_modes() {
        for merit in [false, true] {
            let Some(mut e) = data_engine() else { return };
            add_roster(&mut e, &[0, 1, 2]);
            e.merit_mode = merit;
            e.open_camp(1);
            e.camp.as_mut().unwrap().depart = Some(0);
            for y in [390, 418] {
                e.open_menu();
                e.update_camp();
                e.input = Input { tap: true, mouse: Some((320, y)), ..Default::default() };
                e.update_camp();
                assert!(!e.can_open_trainer());
                if y == 390 {
                    assert!(matches!(e.camp.as_ref().unwrap().view, super::super::camp::CampView::Missed(..)));
                    e.input = Input { pressed: key::CANCEL, ..Default::default() };
                    e.update_camp();
                    e.input = Input::default();
                }
            }
            assert!(e.sortie_ui.is_some());
        }
    }

    #[test]
    fn trainer_menu_has_no_trainer_row_and_pointer_cancel_works() {
        for merit in [false, true] {
            let Some(mut e) = data_engine() else { return };
            e.merit_mode = merit;
            e.open_camp(1);
            e.open_menu();
            e.update_camp();
            let row = 10 + i32::from(merit);
            let mouse = Some((310, 120 + 32 + row * 28 + 8));
            e.set_input(0, mouse, false);
            e.set_pointer_events(true, false);
            e.update_camp();
            assert!(e.trainer_ui.is_none() && e.merit_ui.is_none());
            assert!(e.open_trainer());
            assert!(!e.can_quick_save() && !e.can_open_menu());
            e.set_input(key::TAB, mouse, false);
            e.update_trainer();
            assert_eq!(e.trainer_ui.as_ref().unwrap().page, PAGE_ITEM);
            e.set_input(0, mouse, false);
            e.set_pointer_events(false, true);
            e.update_trainer();
            assert!(e.trainer_ui.is_some());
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
        e.open_camp(1);
        assert!(e.open_trainer());
        for page in 0..PAGE_COUNT {
            let ui = e.trainer_ui.as_mut().unwrap();
            ui.page = page;
            ui.inv_sel = STORE_MAX - 1;
            ui.catalogs[PAGE_OFFICER].filter = 2;
            e.trainer_set_input(String::new());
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
        assert!(fresh.trainer_on);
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
    fn trainer_person_search_sort_and_confirm() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0, 1, 2]);
        e.roster.truncate(1);
        e.officers.get_mut(&1).unwrap().base = [50; 5];
        e.officers.get_mut(&2).unwrap().base = [50; 5];
        e.officers.get_mut(&0).unwrap().base = [50; 5];
        e.officers.get_mut(&1).unwrap().stats[0] = 222;
        e.trainer_on = true;
        e.open_camp(1);
        assert!(e.open_trainer());
        let ui = e.trainer_ui.as_mut().unwrap();
        assert!(!ui.catalogs[0].ids.contains(&0));
        ui.catalogs[0].filter = 1;
        e.trainer_set_input(String::new());
        let ids = &e.trainer_ui.as_ref().unwrap().catalogs[0].ids;
        assert_eq!(ids.len(), 512);
        assert_eq!(&ids[..3], &[1, 2, 0]);
        assert_eq!(e.person_summary(1).0, 500);
        assert!(ids.windows(2).all(|pair| e.person_summary(pair[0]).0 >= e.person_summary(pair[1]).0));
        for _ in 0..3 { press(&mut e, key::PAGEDOWN); }
        let before = &e.trainer_ui.as_ref().unwrap().catalogs[0];
        let anchor = (before.selected, before.first);
        e.trainer_set_input("没有匹配".into());
        e.trainer_set_input(String::new());
        let after = &e.trainer_ui.as_ref().unwrap().catalogs[0];
        assert_eq!((after.selected, after.first), anchor);
        e.trainer_set_input("001".into());
        press(&mut e, key::DECIDE);
        assert!(matches!(e.trainer_ui.as_ref().unwrap().action, Some(Action::Join(1))));
        press(&mut e, key::DECIDE);
        assert!(!e.roster.contains(&1));
        press(&mut e, key::DECIDE);
        tap(&mut e, ACCEPT);
        assert!(e.roster.contains(&1));
        assert_eq!(e.officers[&1].stats[0], 222);
        assert_eq!(e.trainer_input(), Some((false, "001")));
        press(&mut e, key::DECIDE);
        assert!(e.trainer_ui.as_ref().unwrap().editing);
    }

    fn press(e: &mut Engine<DirAssets>, key: u32) {
        e.input = Input { pressed: key, ..Default::default() };
        e.update_trainer();
    }

    fn tap(e: &mut Engine<DirAssets>, r: (i32, i32, i32, i32)) {
        e.input = Input { tap: true, mouse: Some((r.0 + 4, r.1 + 4)), ..Default::default() };
        e.update_trainer();
    }

    #[test]
    fn trainer_restore_existing_and_new_person() {
        for merit in [false, true] {
            let Some(mut e) = data_engine() else { return };
            add_roster(&mut e, &[0]);
            e.merit_mode = merit;
            e.trainer_on = true;
            e.open_camp(1);
            assert!(e.open_trainer());
            e.trainer_set_input("119".into());
            tap(&mut e, row_button(0));
            tap(&mut e, ACCEPT);
            assert!(e.roster.contains(&119));
            assert!(e.trainer_ui.as_ref().unwrap().catalogs[0].ids.is_empty());
            tap(&mut e, filter_rect(2));
            for id in [0, 119] {
                e.trainer_set_input(id.to_string());
                tap(&mut e, row_button(0));
                let old = e.officers[&id].clone();
                press(&mut e, key::RIGHT);
                e.trainer_set_officer_level(id, 37);
                e.trainer_set_officer_job(id, 4);
                e.trainer_set_officer_max_hp(id, 499);
                e.trainer_set_officer_max_mp(id, 242);
                e.trainer_set_officer_stat(id, 3, 211);
                e.officers.get_mut(&id).unwrap().exp = 41;
                assert!(e.can_restore(e.trainer_ui.as_ref().unwrap(), id));
                tap(&mut e, act_rect(0));
                let o = &e.officers[&id];
                assert_eq!((o.base, o.stats, o.job, o.level, o.max_hp, o.max_mp),
                    (old.base, old.stats, old.job, old.level, old.max_hp, old.max_mp));
                assert_eq!(o.exp, 41);
                assert!(e.roster.contains(&id) && e.trainer_on);
                assert!(!e.can_restore(e.trainer_ui.as_ref().unwrap(), id));
                press(&mut e, key::CANCEL);
            }
        }
    }

    #[test]
    fn trainer_pagers_are_independent_of_rows_filters_and_actions() {
        let Some(mut e) = data_engine() else { return };
        e.trainer_on = true;
        e.open_camp(1);
        assert!(e.open_trainer());
        for page in 0..PAGE_COUNT {
            e.trainer_ui.as_mut().unwrap().page = page;
            let x = if page == PAGE_TERRAIN { TERRAIN_PAGER_X } else { LIST_X };
            let [prev, next] = pager_buttons(x);
            let len = e.trainer_ui.as_ref().unwrap().catalogs[page].ids.len();
            assert!(len > VISIBLE);
            for i in 1..len.div_ceil(VISIBLE) {
                tap(&mut e, next);
                let ui = e.trainer_ui.as_ref().unwrap();
                assert_eq!(ui.catalogs[page].top(), i * VISIBLE);
                assert!(ui.action.is_none() && !ui.editing);
            }
            tap(&mut e, next);
            assert_eq!(e.trainer_ui.as_ref().unwrap().catalogs[page].top(), top_of(len - 1, len, VISIBLE));
            tap(&mut e, prev);
            assert_eq!(e.trainer_ui.as_ref().unwrap().catalogs[page].top(), top_of(len - 1, len, VISIBLE) - VISIBLE);
            e.trainer_set_input("12".into());
            tap(&mut e, next);
            assert_eq!(e.trainer_ui.as_ref().unwrap().catalogs[page].top(), 0);
            e.trainer_set_input(String::new());
            assert_eq!(e.trainer_ui.as_ref().unwrap().catalogs[page].ids.len(), len);
        }
        let selected = e.trainer_ui.as_ref().unwrap().terrain_sel;
        tap(&mut e, pager_buttons(LIST_X)[1]);
        let ui = e.trainer_ui.as_ref().unwrap();
        assert_eq!(ui.terrain_row, VISIBLE);
        assert_eq!(ui.terrain_sel, selected);
    }

    #[test]
    fn trainer_job_and_terrain_search_preserves_ids() {
        let Some(mut e) = data_engine() else { return };
        e.trainer_on = true;
        e.open_camp(1);
        assert!(e.open_trainer());
        for page in [PAGE_JOB, PAGE_TERRAIN] {
            e.trainer_ui.as_mut().unwrap().page = page;
            e.trainer_set_input("12".into());
            assert_eq!(e.trainer_ui.as_ref().unwrap().catalogs[page].ids, vec![12]);
            e.trainer_set_input("没有匹配".into());
            let tables = (e.jobs.clone(), e.terrain_tab.clone());
            press(&mut e, key::RIGHT);
            assert_eq!((e.jobs.clone(), e.terrain_tab.clone()), tables);
            e.trainer_set_input(String::new());
            assert_eq!(e.trainer_ui.as_ref().unwrap().catalogs[page].selected, Some(0));
        }
    }

    #[test]
    fn trainer_continuous_join_keeps_search_and_adjacent_selection() {
        let Some(mut e) = data_engine() else { return };
        add_roster(&mut e, &[0, 1, 6, 10, 11, 5, 12]);
        e.trainer_on = true;
        e.open_camp(1);
        assert!(e.open_trainer());
        e.trainer_set_input("曹".into());
        let ids = e.trainer_ui.as_ref().unwrap().catalogs[0].ids.clone();
        let expected: Vec<_> = ids.into_iter().filter(|&id| e.can_join_person(id)).take(2).collect();
        assert_eq!(expected.len(), 2);
        for id in expected {
            assert_eq!(e.trainer_ui.as_ref().unwrap().catalogs[0].selected, Some(id));
            press(&mut e, key::DECIDE);
            tap(&mut e, ACCEPT);
            assert!(e.roster.contains(&id));
            assert_eq!(e.trainer_input(), Some((false, "曹")));
        }
    }

    #[test]
    fn trainer_item_recommendations_form_and_errors() {
        let Some(mut e) = data_engine() else { return };
        e.trainer_on = true;
        e.open_camp(1);
        assert!(e.open_trainer());
        press(&mut e, key::TAB);
        let ids = &e.trainer_ui.as_ref().unwrap().catalogs[1].ids;
        assert_eq!(&ids[..CORE_TREASURES.len()], CORE_TREASURES.iter().map(|&id| id as usize).collect::<Vec<_>>());
        assert_eq!(&ids[CORE_TREASURES.len()..][..7], &[97, 103, 98, 99, 100, 101, 102]);
        let order = ids.clone();
        for category in 1..=4 {
            tap(&mut e, filter_rect(category));
            let filtered = &e.trainer_ui.as_ref().unwrap().catalogs[1].ids;
            let expected: Vec<_> = order.iter().copied()
                .filter(|&id| item_cat(e.items[id * 25 + 17]) as usize + 1 == category).collect();
            assert_eq!(filtered, &expected);
        }
        tap(&mut e, filter_rect(1));
        e.trainer_set_input("青釭剑".into());
        tap(&mut e, row_button(0));
        assert_eq!(e.trainer_input(), Some((true, "1")));
        for value in ["", "1.5", "0", "10", "999"] {
            e.trainer_set_input(value.into());
            tap(&mut e, ACCEPT);
            assert_eq!(e.trainer_input(), Some((true, value)));
            assert!(e.trainer_ui.as_ref().unwrap().message.contains("等级超出范围"));
        }
        press(&mut e, key::CANCEL);
        tap(&mut e, row_button(0));
        assert_eq!(e.trainer_input(), Some((true, "1")));
        e.trainer_set_input("9".into());
        tap(&mut e, ACCEPT);
        assert_eq!(e.inventory, vec![(22, 9)]);
        tap(&mut e, row_button(0));
        assert_eq!(e.trainer_ui.as_ref().unwrap().message, "已持有该宝物");
        tap(&mut e, filter_rect(4));
        e.trainer_set_input("88".into());
        tap(&mut e, row_button(0));
        assert_eq!(e.inventory.last(), Some(&(88, 1)));
        e.inventory.resize(STORE_MAX, (88, 1));
        tap(&mut e, row_button(0));
        assert_eq!(e.trainer_ui.as_ref().unwrap().message, "仓库已满（200）");
        assert_eq!(e.item_error(104), Some("该道具不允许添加"));
        tap(&mut e, act_rect(0));
        tap(&mut e, act_rect(1));
        press(&mut e, key::DECIDE);
        assert_eq!(e.inventory.len(), STORE_MAX);
        tap(&mut e, act_rect(1));
        tap(&mut e, ACCEPT);
        assert_eq!(e.inventory.len(), STORE_MAX - 1);
        e.font = Some(crate::font::Font { all: Vec::new(), ank: Vec::new() });
        for page in 0..PAGE_COUNT {
            e.trainer_ui.as_mut().unwrap().page = page;
            e.render_trainer();
        }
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
        assert!(e.open_trainer());
        assert!(e.trainer_ui.is_some());
        assert!(!e.can_quick_save(), "金手指窗口打开时禁用快速存档");
        assert!(!e.can_open_menu());
        assert!(e.can_cancel());
        e.open_merit();
        assert!(e.merit_ui.is_none());
    }
}
