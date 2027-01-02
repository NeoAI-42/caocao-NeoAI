//! 装备（原作对话框 328 “装备”，FUN_0046e0d3 / FUN_0046beb8 / FUN_0046aeab）与物品信息（对话框 167，FUN_0040ccc6）。
//! 左侧：仓库一览（列：名称·属性·Lv·Exp·效果·装备 ○×，FUN_0046dc4e / FUN_00468749）。鼠标悬停的物品
//!   装备后的能力变化以 ± 显示在右侧（FUN_0046a3bb → FUN_0046aeab），点击则装备（FUN_0046dcfb → FUN_0046ad6b：原装备进入仓库）。
//! 右侧：选择武将（下拉 + 上一位/下一位武将）、头像、HP·MP·攻击力·精神力·防御力·爆发力·士气·移动力（值、变化）、
//!   武器·防具·辅助栏（图、Lv、Exp、效果、追加效果）。悬停在栏位显示卸下时的变化（FUN_0046dea9），点击则卸下（FUN_0046df69，
//!   仓库 200 满时不可）。右键 = 物品信息（列表 FUN_004696ed，栏位 FUN_0046c88b）。
//! 原作也支持拖放（列表 → 栏位）。触摸没有悬停，所以：点一次选中（查看变化），再点选中的物品则装备·卸下，
//! 长按查看信息。

use super::screen::{Pic, Screen};
use super::sortie::{etched, rect};
use super::story::{draw_text, frame_box, NAME, TEXT};
use super::ui::{ListBox, Pick};
use super::{key, Assets, Engine};
use crate::officer::{item_bonus, item_cat, item_name, item_power, item_stat, item_unique, Officer};
use crate::palette::nearest;
use std::collections::HashMap;
use std::rc::Rc;

/// 仓库上限（原作 FUN_0040db4e < 200）
pub const STORE_MAX: usize = 200;

const LIST: (i32, i32, i32, i32) = (8, 30, 356, 404);
/// 装备窗口外框（render_equip 的 frame_box）：点在框内控件上时，首次说明浮层关闭后继续处理这次点击
const WIN: (i32, i32, i32, i32) = (4, 2, 632, 476);
const ROW_Y: i32 = 60;
const ROW_H: i32 = 26;
const ROWS: usize = 14;
const RX: i32 = 372;
const COMBO: (i32, i32, i32, i32) = (RX, 30, 256, 24);
const SLOTS: [(i32, i32, i32, i32); 3] = [(RX, 212, 256, 76), (RX, 291, 256, 76), (RX, 370, 256, 62)];
const PREV_BTN: (i32, i32, i32, i32) = (RX, 444, 92, 26);
const NEXT_BTN: (i32, i32, i32, i32) = (RX + 96, 444, 92, 26);
const END_BTN: (i32, i32, i32, i32) = (RX + 192, 444, 64, 26);
/// 物品信息按钮（原作为右键 — 用于触摸）
const INFO_BTN: (i32, i32, i32, i32) = (LIST.0, 444, 130, 26);
const UP_BTN: (i32, i32, i32, i32) = (LIST.0 + LIST.2 - 20, ROW_Y, 16, 20);
const DOWN_BTN: (i32, i32, i32, i32) = (LIST.0 + LIST.2 - 20, ROW_Y + ROWS as i32 * ROW_H - 20, 16, 20);
const INFO: (i32, i32, i32, i32) = (110, 40, 420, 400);
const INFO_OK: (i32, i32, i32, i32) = (INFO.0 + INFO.2 - 100, INFO.1 + INFO.3 - 36, 88, 26);

/// 物品属性名称（原作 0x495f78，FUN_0040cabd：武器·防具 种类/2，辅助 9，道具 10）
const TYPE_NAMES: [&str; 11] = ["剑", "枪", "弓", "棍", "炮车", "扇", "宝剑", "铠甲", "衣服", "辅助", "道具"];
/// 特殊效果名称（原作 0x495fa8，种类 − 0x12）
const EFFECT_NAMES: [&str; 72] = [
    "每回合恢复HP", "每回合恢复MP", "每回合恢复状态", "每回合获得Exp", "每回合获得武器Exp", "每回合获得防具Exp", "攻击力辅助", "精神力辅助",
    "防御力辅助", "爆发力辅助", "士气辅助", "HP辅助", "MP辅助", "获得Exp辅助", "移动力辅助", "突击移动", "恶路移动", "混乱移动",
    "毒攻击", "麻痹攻击", "封策攻击", "攻击命中辅助", "反击反击", "会心攻击", "间接攻击", "穿刺攻击", "无反击攻击", "骑兵攻击",
    "引导攻击", "火系策略辅助", "风系策略辅助", "MP节约", "禁酒可能", "策略模仿", "策略命中辅助", "攻击防御辅助", "策略防御辅助",
    "全防御辅助", "间接防御", "会心防御", "二次防御", "策略伤害减免", "MP防御", "间接伤害减免", "自动使用豆", "恢复HP", "恢复MP",
    "恢复混乱", "解毒", "解除麻痹", "解除封策", "恢复状态", "武力上升", "智力上升", "统率力上升", "敏捷性上升", "运气上升",
    "等级上升", "职业上升", "", "攻击（火）", "攻击（水）", "攻击（地）", "攻击（风）", "攻击", "吸收HP", "吸收MP", "能力下降", "防御下降",
    "敏捷下降", "士气下降", "能力上升",
];
/// 可装备部队（原作对话框 167 0x5c0..）
const GROUP_NAMES: [&str; 13] = ["君主系", "步兵系", "弓兵系", "骑兵系", "弓骑兵系", "炮车系", "武术家系", "贼兵系", "策士系", "风水师系", "道士系", "骑马策士系", "舞姬系"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sel {
    Row(usize),
    Slot(u8),
}

#[derive(Clone)]
pub struct EquipUi {
    pub pids: Vec<usize>,
    pub cur: usize,
    pub sel: Option<Sel>,
    pub top: usize,
    /// 再次点击选中项 / 开始按下的列表行（松手时装备·卸下·拖放）
    pending: Option<Sel>,
    drag: Option<usize>,
    /// 物品信息窗口（物品, 等级, Exp）
    pub info: Option<(u8, u8, Option<u8>)>,
    /// 展开武将下拉的列表
    pick: Option<ListBox>,
    /// 点击空装备栏时显示可装备到该栏的仓库物品列表（栏, 列表, 仓库编号）
    slot_pick: Option<(u8, ListBox, Vec<usize>)>,
    /// 用手指上下拖动列表翻页（按下 x·y，当时的 top，是否已翻页）
    scroll: Option<(i32, i32, usize, bool)>,
    faces: HashMap<usize, Pic>,
    /// 购买画面（原作对话框 327）：列表显示该章商店物品而非仓库
    pub shop: Option<Shop>,
    /// 首次打开时的说明（查看物品信息的方法）
    pub hint: bool,
    /// 键盘焦点在商店/卖出页签区
    tab_focus: bool,
}

/// 购买（原作 FUN_0046a498 武器·防具：仅限所选武将可用的，购买后立即装备，原装备进入仓库 /
/// FUN_0046a8d8 道具：指定数量放入仓库）。确认“%s%s 金 %d。\n确定购买吗？”
#[derive(Clone)]
pub struct Shop {
    pub tools: bool,
    pub ids: Vec<u8>,
    /// 确认窗口（物品, 数量, 列表行）
    pub confirm: Option<(u8, u32, usize)>,
    /// 卖出（原作对话框 329：武器一览 / 道具一览 标签页，FUN_0046d030 / FUN_0046d4e7）
    pub sell: bool,
    /// 商人的话（原作 FUN_0046fa12 0：负责人的头像与文字）
    pub notice: Option<Vec<String>>,
}

const TABS: [(i32, i32, i32, i32); 2] = [(LIST.0 + 6, LIST.1 - 10, 88, 18), (LIST.0 + 98, LIST.1 - 10, 88, 18)];
const CONFIRM: (i32, i32, i32, i32) = (150, 170, 340, 140);
const YES_BTN: (i32, i32, i32, i32) = (CONFIRM.0 + 60, CONFIRM.1 + 98, 90, 28);
const NO_BTN: (i32, i32, i32, i32) = (CONFIRM.0 + 190, CONFIRM.1 + 98, 90, 28);
const QTY_DOWN: (i32, i32, i32, i32) = (CONFIRM.0 + 110, CONFIRM.1 + 62, 32, 26);
const QTY_UP: (i32, i32, i32, i32) = (CONFIRM.0 + 198, CONFIRM.1 + 62, 32, 26);

/// 文字宽度（英数字 8，韩文 16）
fn text_w(s: &str) -> i32 {
    s.chars().map(|c| if c.is_ascii() { 8 } else { 16 }).sum()
}

fn inside((mx, my): (i32, i32), (x, y, w, h): (i32, i32, i32, i32)) -> bool {
    mx >= x && mx < x + w && my >= y && my < y + h
}

/// 特殊值文字（原作 FUN_0046419b）：返回（值, 文字）。值为 0 则仅名称
fn effect_value(items: &[u8], id: u8) -> (u32, String) {
    let r = |i: usize| items.get(id as usize * 25 + i).copied().unwrap_or(0);
    let unique = item_unique(items, id);
    let v = if unique { r(22) } else { r(21) } as u32;
    let kind = if item_cat(r(17)) < 2 { r(18) } else { r(17) };
    match kind.wrapping_sub(0x12) {
        6..=0xE | 0x2D | 0x2E | 0x34..=0x38 => match v {
            0xFF => (0xFF, "ALL".into()),
            0 => (0, "--".into()),
            _ => (v, format!("+{v}")),
        },
        0x15 | 0x22..=0x25 => (v, format!("+{v}%")),
        0x29 | 0x2B => (v, format!("-{v}%")),
        _ => (0, "--".into()),
    }
}

/// 特殊效果文字（原作 FUN_00463ed3）：普通武器·防具没有
fn special_text(items: &[u8], id: u8) -> String {
    let r = |i: usize| items.get(id as usize * 25 + i).copied().unwrap_or(0);
    if !item_unique(items, id) && r(17) < 0x12 {
        return String::new();
    }
    let kind = if item_cat(r(17)) < 2 { r(18) } else { r(17) };
    let name = EFFECT_NAMES.get(kind.wrapping_sub(0x12) as usize).copied().unwrap_or("");
    match effect_value(items, id) {
        (0, _) => name.into(),
        (0xFF, s) => format!("{name} ({s})"),
        (_, s) => format!("{name} {s}"),
    }
}

/// 效果文字（原作 FUN_00463fe5）：攻击力·防御力·精神力 + 值，其余为特殊效果
pub fn effect_text(items: &[u8], id: u8, lv: u8) -> String {
    match item_stat(items, id) {
        Some(0) => format!("攻击力 +{}", item_power(items, id, lv)),
        Some(1) => format!("防御力 +{}", item_power(items, id, lv)),
        Some(2) => format!("精神力 +{}", item_power(items, id, lv)),
        _ => special_text(items, id),
    }
}

/// 追加效果文字（原作 FUN_00464154）：仅固有武器·防具
pub(super) fn extra_text(items: &[u8], id: u8) -> String {
    if item_unique(items, id) { special_text(items, id) } else { String::new() }
}

/// 列表效果列（原作 FUN_004640df）
fn effect_col(items: &[u8], id: u8, lv: u8) -> String {
    let t = items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
    if item_cat(t) < 2 { format!("+{}", item_power(items, id, lv)) } else { effect_value(items, id).1 }
}

impl<A: Assets> Engine<A> {
    /// 打开装备（本阵装备按钮·菜单）
    pub fn open_equip(&mut self) {
        let pids = if self.roster.is_empty() { vec![0] } else { self.roster.clone() };
        self.equip_ui = Some(EquipUi { pids, cur: 0, sel: None, top: 0, pending: None, drag: None, info: None, pick: None, slot_pick: None, scroll: None, faces: HashMap::new(), shop: None, hint: self.hints & super::info::HINT_EQUIP == 0, tab_focus: false });
    }

    /// 打开购买（本阵购买按钮·菜单）
    pub fn open_shop(&mut self) {
        self.open_equip();
        let ids = self.shop_ids(false);
        if let Some(ui) = self.equip_ui.as_mut() {
            ui.shop = Some(Shop { tools: false, ids, confirm: None, sell: false, notice: None });
        }
    }

    /// 打开卖出（本阵卖出按钮·菜单）
    pub fn open_sell(&mut self) {
        self.open_equip();
        if let Some(ui) = self.equip_ui.as_mut() {
            ui.shop = Some(Shop { tools: false, ids: Vec::new(), confirm: None, sell: true, notice: None });
        }
    }

    /// 卖出列表（物品, 等级, 仓库编号, 数量）：武器一览 = 武器·防具·辅助各一件，道具一览 = 按种类汇总库存
    fn sell_rows(&self, tools: bool) -> Vec<(u8, u8, usize, u32)> {
        let cat = |id: u8| item_cat(self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF));
        if !tools {
            return self.inventory.iter().enumerate().filter(|(_, &(id, _))| cat(id) < 3).map(|(i, &(id, lv))| (id, lv, i, 1)).collect();
        }
        let mut out: Vec<(u8, u8, usize, u32)> = Vec::new();
        for (i, &(id, _)) in self.inventory.iter().enumerate() {
            if cat(id) < 3 {
                continue;
            }
            match out.iter_mut().find(|r| r.0 == id) {
                Some(r) => r.3 += 1,
                None => out.push((id, 1, i, 1)),
            }
        }
        out.sort_by_key(|r| r.0);
        out
    }

    /// 本章的卖出·购买负责人（商店资料 +4）
    fn merchant(&self) -> Option<usize> {
        let k = (self.stage as usize / 2).min(57);
        let r = self.shops.get(k * 36 + 2..k * 36 + 4)?;
        let p = r[0] as usize | (r[1] as usize) << 8;
        (p != 0 && p < self.persons.len()).then_some(p)
    }

    /// 卖出（原作 FUN_0046d030：加钱，Lv3 普通武器·防具由商人给予果实 FUN_0040d989 / FUN_0046d4e7 道具数量）
    fn shop_sell(&mut self, ui: &mut EquipUi, row: usize, qty: u32) {
        let tools = ui.shop.as_ref().is_some_and(|s| s.tools);
        let Some(&(id, lv, idx, _)) = self.sell_rows(tools).get(row) else { return };
        let Some(price) = self.sell_price(id, lv) else { return };
        if tools {
            for _ in 0..qty {
                if let Some(i) = self.inventory.iter().position(|x| x.0 == id) {
                    self.inventory.remove(i);
                }
            }
        } else {
            self.inventory.remove(idx);
        }
        self.gold = (self.gold + price * qty as i32).min(999_999);
        self.sounds.push(super::Sound::Effect("SE10.WAV".into()));
        let t = self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
        if !tools && item_cat(t) < 2 && !item_unique(&self.items, id) && lv == 3 {
            let fruit = match t {
                0 => Some(103u8),
                2 | 8 => Some(98),
                4 | 6 => Some(102),
                10 | 12 => Some(99),
                14 => Some(100),
                16 => Some(101),
                _ => None,
            };
            if let Some(fr) = fruit {
                let (nm, fn_) = (item_name(&self.items, id), item_name(&self.items, fr));
                if self.inventory.len() < STORE_MAX {
                    self.inventory.push((fr, 1));
                }
                if let Some(sh) = ui.shop.as_mut() {
                    sh.notice = Some(vec![format!("商人非常中意 Lv.{lv:2} 的 {nm}，"), "于是给了你".into(), format!("{fn_}。")]);
                }
            }
        }
        if let Some(Sel::Row(k)) = ui.sel {
            let n = self.sell_rows(tools).len();
            if k >= n {
                ui.sel = n.checked_sub(1).map(Sel::Row);
            }
        }
    }

    /// 本章的商店物品（原作 FUN_0041dd5e：DATA.E5[2] 阶段/2 条，武器·防具 +4.. / 道具 +20..）
    fn shop_ids(&self, tools: bool) -> Vec<u8> {
        let k = (self.stage as usize / 2).min(57);
        let Some(rec) = self.shops.get(k * 36..k * 36 + 36) else { return Vec::new() };
        let l = if tools { &rec[20..36] } else { &rec[4..20] };
        l.iter().copied().filter(|&id| id != 0xFF).collect()
    }

    /// 列表行（物品, 等级）：仓库或商店（商店武器·防具等级为 1）
    fn equip_rows(&self, ui: &EquipUi) -> Vec<(u8, u8)> {
        match &ui.shop {
            Some(sh) if sh.sell => self.sell_rows(sh.tools).into_iter().map(|r| (r.0, r.1)).collect(),
            Some(sh) => sh.ids.iter().map(|&id| (id, 1)).collect(),
            None => self.inventory.clone(),
        }
    }

    /// 点击商店行：确认窗口（武器·防具仅在该武将可用时，仓库满时不可）
    fn shop_pick(&mut self, ui: &mut EquipUi, p: usize, k: usize) {
        if ui.shop.as_ref().is_some_and(|s| s.sell) {
            let tools = ui.shop.as_ref().is_some_and(|s| s.tools);
            let row = self.sell_rows(tools).get(k).copied();
            match row.filter(|r| self.sell_price(r.0, r.1).is_some()) {
                Some((id, _, _, _)) => {
                    if let Some(sh) = ui.shop.as_mut() {
                        ui.shop.as_mut().unwrap().confirm = Some((id, 1, k));
                    }
                    self.sounds.push(super::Sound::Effect("SE02.WAV".into()));
                }
                None => self.sounds.push(super::Sound::Effect("SE00.WAV".into())),
            }
            return;
        }
        let Some(sh) = ui.shop.as_ref() else { return };
        let Some(&id) = sh.ids.get(k) else { return };
        let price = self.item_price(id) as u32;
        let ok = if sh.tools {
            self.shop_max(id) > 0
        } else {
            let o = self.officer(p);
            o.can_equip(&self.items, &self.jobs, id) && self.gold as u32 >= price && self.inventory.len() < STORE_MAX
        };
        if ok {
            ui.shop.as_mut().unwrap().confirm = Some((id, 1, k));
            self.sounds.push(super::Sound::Effect("SE02.WAV".into()));
        } else {
            self.sounds.push(super::Sound::Effect("SE00.WAV".into()));
        }
    }

    /// 道具最大数量：金钱·仓库空位·99 个（原作 99 − 持有）
    pub(super) fn shop_max(&self, id: u8) -> u32 {
        let price = (self.item_price(id) as u32).max(1);
        let have = self.inventory.iter().filter(|x| x.0 == id).count() as u32;
        (self.gold as u32 / price).min((STORE_MAX - self.inventory.len().min(STORE_MAX)) as u32).min(99u32.saturating_sub(have))
    }

    /// 购买（原作：扣钱并 SE10，武器·防具立即装备，原装备进入仓库）
    fn shop_buy(&mut self, ui: &mut EquipUi, p: usize, id: u8, qty: u32) {
        if ui.shop.as_ref().is_some_and(|s| s.tools) && qty > self.shop_max(id) {
            return;
        }
        let price = self.item_price(id) as u32 * qty;
        if (self.gold as u32) < price {
            return;
        }
        self.gold -= price as i32;
        if ui.shop.as_ref().is_some_and(|s| s.tools) {
            for _ in 0..qty {
                if self.inventory.len() < STORE_MAX {
                    self.inventory.push((id, 1));
                }
            }
        } else {
            let mut o = self.officer(p);
            let s = item_cat(self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF));
            if let Some(old) = Self::slot_item(&o, s) {
                self.inventory.push(old);
            }
            match s {
                0 => o.weapon = Some((id, 1)),
                1 => o.armor = Some((id, 1)),
                _ => o.acc = Some(id),
            }
            if s < 2 {
                o.gear_exp[s as usize] = 0;
            }
            self.officers.insert(p, o);
            ui.sel = Some(Sel::Slot(s));
        }
        self.sounds.push(super::Sound::Effect("SE10.WAV".into()));
    }

    /// 装备栏物品（物品, 等级）
    fn slot_item(o: &Officer, s: u8) -> Option<(u8, u8)> {
        match s {
            0 => o.weapon,
            1 => o.armor,
            _ => o.acc.map(|i| (i, 1)),
        }
    }

    /// 装备仓库物品（原作 FUN_0046dcfb / FUN_0046ad6b）：原装备放入该位置
    pub(crate) fn equip_from_store(&mut self, p: usize, i: usize) -> bool {
        let Some(&(id, lv)) = self.inventory.get(i) else { return false };
        let mut o = self.officer(p);
        if !o.can_equip(&self.items, &self.jobs, id) {
            return false;
        }
        let t = self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
        let s = item_cat(t);
        let old = Self::slot_item(&o, s);
        match s {
            0 => o.weapon = Some((id, lv)),
            1 => o.armor = Some((id, lv)),
            _ => o.acc = Some(id),
        }
        if s < 2 {
            o.gear_exp[s as usize] = 0;
        }
        match old {
            Some(it) => self.inventory[i] = it,
            None => {
                self.inventory.remove(i);
            }
        }
        self.officers.insert(p, o);
        self.sounds.push(super::Sound::Effect("SE09.WAV".into()));
        true
    }

    /// 点击装备栏：已装备则卸下，空栏则显示可装入该栏的仓库物品列表（原作没有的便利功能）
    fn slot_tap(&mut self, ui: &mut EquipUi, p: usize, s: u8) {
        let o = self.officer(p);
        if Self::slot_item(&o, s).is_some() {
            self.unequip_slot(p, s);
            return;
        }
        let title = ["武器", "防具", "辅助"][s.min(2) as usize];
        let mut l = ListBox::new(&format!("选择{title}"), 360);
        let mut idx = Vec::new();
        for (i, &(id, lv)) in self.inventory.iter().enumerate() {
            let t = self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
            if item_cat(t) == s && o.can_equip(&self.items, &self.jobs, id) {
                let lvs = if s < 2 { format!("Lv{lv}  ") } else { String::new() };
                l.push(item_name(&self.items, id), format!("{lvs}{}", effect_col(&self.items, id, lv)), true);
                idx.push(i);
            }
        }
        if idx.is_empty() {
            l.push("没有可装备的道具", "", false);
        }
        self.sounds.push(super::Sound::Effect("SE00.WAV".into()));
        ui.slot_pick = Some((s, l, idx));
    }

    /// 卸下（原作 FUN_0046df69 / FUN_0046acc9）：仓库满时不可
    fn unequip_slot(&mut self, p: usize, s: u8) {
        let mut o = self.officer(p);
        let Some(it) = Self::slot_item(&o, s) else { return };
        if self.inventory.len() >= STORE_MAX {
            self.sounds.push(super::Sound::Effect("SE00.WAV".into()));
            return;
        }
        match s {
            0 => o.weapon = None,
            1 => o.armor = None,
            _ => o.acc = None,
        }
        self.inventory.push(it);
        self.officers.insert(p, o);
        self.sounds.push(super::Sound::Effect("SE01.WAV".into()));
    }

    fn equip_slot_of(&self, k: usize) -> u8 {
        self.inventory.get(k).map_or(3, |&(id, _)| item_cat(self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF)))
    }

    /// 装备后选中该栏（列表行会变成其他物品 — 避免按两次时误装备）
    fn after_equip(ui: &mut EquipUi, s: u8, ok: bool) {
        if ok && s < 3 {
            ui.sel = Some(Sel::Slot(s));
        }
    }

    fn equip_hit(ui: &EquipUi, m: (i32, i32), n: usize) -> Option<Sel> {
        for (s, &r) in SLOTS.iter().enumerate() {
            if inside(m, r) {
                return Some(Sel::Slot(s as u8));
            }
        }
        if inside(m, (LIST.0 + 4, ROW_Y, LIST.2 - 28, ROWS as i32 * ROW_H)) {
            let k = ui.top + ((m.1 - ROW_Y) / ROW_H) as usize;
            if k < n {
                return Some(Sel::Row(k));
            }
        }
        None
    }

    fn equip_scroll(ui: &mut EquipUi, n: usize) {
        if let Some(Sel::Row(k)) = ui.sel {
            if k < ui.top {
                ui.top = k;
            }
            if k >= ui.top + ROWS {
                ui.top = k + 1 - ROWS;
            }
        }
        ui.top = ui.top.min(n.saturating_sub(ROWS));
    }

    fn activate_equip_hit(&mut self, ui: &mut EquipUi, p: usize, hit: Sel) {
        match hit {
            Sel::Row(k) if ui.shop.is_some() => self.shop_pick(ui, p, k),
            Sel::Row(k) => Self::after_equip(ui, self.equip_slot_of(k), self.equip_from_store(p, k)),
            Sel::Slot(s) => self.slot_tap(ui, p, s),
        }
    }

    /// 装备画面输入。关闭则 equip_ui = None
    pub fn update_equip(&mut self) {
        let Some(mut ui) = self.equip_ui.take() else { return };
        if self.imsg.is_none() {
            if let super::Asset::Ready(d) = self.assets.get("IMSG.E5") {
                self.imsg = Some(d);
            }
        }
        let p = ui.pids[ui.cur.min(ui.pids.len() - 1)];
        let merchant = if ui.shop.is_some() { self.merchant() } else { None };
        for q in std::iter::once(p).chain(merchant) {
            if !ui.faces.contains_key(&q) {
                let face = self.face_of(q);
                if let Ok(d) = self.packs.get(&mut self.assets, "FACE.E5", face as usize) {
                    ui.faces.insert(q, Pic::face(face, d.unwrap_or_default()));
                }
            }
        }
        let inp = self.input.clone();
        if inp.cancel || inp.alt {
            ui.scroll = None;
            ui.pending = None;
            ui.drag = None;
        }
        let rows = self.equip_rows(&ui);
        let n = rows.len();
        let released = inp.held & (key::DECIDE | key::DRAG) == 0;
        // 商人的话：点击则关闭
        if ui.shop.as_ref().is_some_and(|s| s.notice.is_some()) {
            if inp.tap || inp.alt || inp.pressed & (key::DECIDE | key::CANCEL) != 0 {
                if let Some(sh) = ui.shop.as_mut() {
                    sh.notice = None;
                }
            }
            self.equip_ui = Some(ui);
            return;
        }
        // 购买·卖出确认窗口
        if let Some((id, qty, row)) = ui.shop.as_ref().and_then(|s| s.confirm) {
            let tools = ui.shop.as_ref().is_some_and(|s| s.tools);
            let selling = ui.shop.as_ref().is_some_and(|s| s.sell);
            let max = if !tools { 1 } else if selling { self.sell_rows(true).get(row).map_or(1, |r| r.3) } else { self.shop_max(id) };
            if max == 0 {
                ui.shop.as_mut().unwrap().confirm = None;
                self.equip_ui = Some(ui);
                return;
            }
            let mut q = qty;
            let mut answer = None;
            if inp.tap {
                if let Some(m) = inp.mouse {
                    if inside(m, YES_BTN) {
                        answer = Some(true);
                    } else if inside(m, NO_BTN) {
                        answer = Some(false);
                    } else if tools && inside(m, QTY_DOWN) {
                        q = if q <= 1 { max } else { q - 1 };
                    } else if tools && inside(m, QTY_UP) {
                        q = if q >= max { 1 } else { q + 1 };
                    }
                }
            } else {
                let pr = inp.pressed;
                if tools && pr & (key::LEFT | key::DOWN) != 0 {
                    q = if q <= 1 { max } else { q - 1 };
                }
                if tools && pr & (key::RIGHT | key::UP) != 0 {
                    q = if q >= max { 1 } else { q + 1 };
                }
                if pr & key::DECIDE != 0 {
                    answer = Some(true);
                }
                if pr & key::CANCEL != 0 {
                    answer = Some(false);
                }
            }
            if let Some(sh) = ui.shop.as_mut() {
                sh.confirm = if answer.is_some() { None } else { Some((id, q.clamp(1, max), row)) };
            }
            if answer == Some(true) && selling {
                self.shop_sell(&mut ui, row, q.clamp(1, max));
            } else if answer == Some(true) {
                self.shop_buy(&mut ui, p, id, q.clamp(1, max));
            } else if answer == Some(false) {
                self.sounds.push(super::Sound::Effect("SE01.WAV".into()));
            }
            self.equip_ui = Some(ui);
            return;
        }
        // 物品信息窗口：点击任意处或取消则关闭
        if ui.info.is_some() {
            if inp.tap || inp.alt || inp.pressed & (key::CANCEL | key::DECIDE) != 0 {
                ui.info = None;
                ui.pending = None;
                ui.drag = None;
            }
            self.equip_ui = Some(ui);
            return;
        }
        // 武将下拉列表
        if let Some(mut l) = ui.pick.take() {
            match l.update(&inp, inp.click || inp.tap || inp.pressed & key::DECIDE != 0) {
                Pick::Row(k) => {
                    ui.cur = k;
                    ui.sel = None;
                    self.sounds.push(super::Sound::Effect("SE00.WAV".into()));
                }
                Pick::Cancel => {}
                Pick::None => ui.pick = Some(l),
            }
            self.equip_ui = Some(ui);
            return;
        }
        // 选择要装入空栏的物品
        if let Some((slot, mut l, idx)) = ui.slot_pick.take() {
            match l.update(&inp, inp.click || inp.tap || inp.pressed & key::DECIDE != 0) {
                Pick::Row(k) => {
                    if let Some(&i) = idx.get(k) {
                        let ok = self.equip_from_store(p, i);
                        Self::after_equip(&mut ui, slot, ok);
                    }
                }
                Pick::Cancel => {}
                Pick::None => ui.slot_pick = Some((slot, l, idx)),
            }
            self.equip_ui = Some(ui);
            return;
        }
        // 首次说明：点击任意处则关闭；点在装备窗口内的控件上时，关闭说明后继续处理这次点击
        // （与武将信息窗一致，避免第一次点道具/栏位/按钮只关说明、要连点两次才生效）
        if ui.hint {
            let activating = inp.click || inp.tap || inp.alt || inp.pressed & (key::CANCEL | key::DECIDE) != 0;
            if activating {
                ui.hint = false;
                self.hint_seen(super::info::HINT_EQUIP);
                let inside_win = (inp.click || inp.tap || inp.alt) && inp.mouse.is_some_and(|m| inside(m, WIN));
                if !inside_win {
                    self.equip_ui = Some(ui);
                    return;
                }
            } else {
                self.equip_ui = Some(ui);
                return;
            }
        }
        // 查看信息（右键·长按，或选中后按[物品信息]按钮）
        let info_btn = inp.tap && ui.scroll.is_none() && ui.pending.is_none() && inp.mouse.is_some_and(|m| inside(m, INFO_BTN));
        if inp.alt || info_btn {
            if let Some(m) = inp.mouse {
                let o = self.officer(p);
                let hit = if info_btn { ui.sel } else { Self::equip_hit(&ui, m, n) };
                match hit {
                    Some(Sel::Row(k)) => {
                        let (id, lv) = rows[k];
                        ui.sel = Some(Sel::Row(k));
                        let gear = item_cat(self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF)) < 2;
                        ui.info = Some((id, lv, if gear && ui.shop.is_none() { Some(0) } else { None }));
                    }
                    Some(Sel::Slot(s)) => {
                        if let Some((id, lv)) = Self::slot_item(&o, s) {
                            ui.sel = Some(Sel::Slot(s));
                            ui.info = Some((id, lv, if s < 2 { Some(o.gear_exp[s as usize]) } else { None }));
                        }
                    }
                    None => {}
                }
            }
            ui.pending = None;
            ui.drag = None;
            self.equip_ui = Some(ui);
            return;
        }
        // 顶栏武将下拉：触屏/鼠标抬起后打开（按下时打开会被同一次抬手立即关掉）
        if inp.tap && ui.scroll.is_none() && ui.pending.is_none() && inp.mouse.is_some_and(|m| inside(m, COMBO)) {
            let mut l = ListBox::new("武将", 260);
            for &q in &ui.pids {
                let o = self.officer(q);
                let name = self.persons.get(q).map(|x| x.name.clone()).unwrap_or_default();
                l.push(name, format!("Lv{}", o.level), true);
            }
            l.sel = ui.cur;
            l.top = ui.cur.saturating_sub(5);
            ui.pick = Some(l);
            self.sounds.push(super::Sound::Effect("SE00.WAV".into()));
            self.equip_ui = Some(ui);
            return;
        }
        if ui.drag.is_none() && ui.scroll.is_none() && ui.pending.is_none() {
            if let Some(hit) = super::ui::hover_selection(&inp).and_then(|m| Self::equip_hit(&ui, m, n)) {
                let selling = ui.shop.as_ref().is_some_and(|s| s.sell);
                let valid = match hit {
                    Sel::Row(k) => selling || ui.shop.as_ref().is_some_and(|s| s.tools)
                        || self.officer(p).can_equip(&self.items, &self.jobs, rows[k].0),
                    Sel::Slot(_) => !selling,
                };
                if valid {
                    ui.sel = Some(hit);
                }
            }
        }
        let mut close = false;
        if inp.click || (inp.tap && ui.scroll.is_none() && ui.pending.is_none() && ui.drag.is_none()) {
            if let Some(m) = inp.mouse {
                if let Some(h) = Self::equip_hit(&ui, m, n).filter(|h| !(matches!(h, Sel::Slot(_)) && ui.shop.as_ref().is_some_and(|s| s.sell))) {
                    // 空装备栏按一次（松手时）即显示可装入的物品列表
                    let empty_slot = matches!(h, Sel::Slot(s) if ui.shop.is_none() && Self::slot_item(&self.officer(p), s).is_none());
                    let activate = ui.sel == Some(h) || inp.hover || empty_slot;
                    ui.sel = Some(h);
                    if inp.tap {
                        if activate { self.activate_equip_hit(&mut ui, p, h); }
                    } else {
                        ui.pending = activate.then_some(h);
                        if let (Sel::Row(k), None) = (h, &ui.shop) {
                            ui.drag = Some(k);
                        }
                        if matches!(h, Sel::Row(_)) {
                            ui.scroll = Some((m.0, m.1, ui.top, false));
                        }
                    }
                } else if !inp.tap {
                    self.equip_ui = Some(ui);
                    return;
                } else if let Some(t) = TABS.iter().position(|&r| inside(m, r)).filter(|_| ui.shop.is_some()) {
                    // 武器商 / 道具商
                    let tools = t == 1;
                    if ui.shop.as_ref().is_some_and(|s| s.tools != tools) {
                        let sell = ui.shop.as_ref().is_some_and(|s| s.sell);
                        let ids = if sell { Vec::new() } else { self.shop_ids(tools) };
                        ui.shop = Some(Shop { tools, ids, confirm: None, sell, notice: None });
                        ui.sel = None;
                        ui.top = 0;
                        self.sounds.push(super::Sound::Effect("SE00.WAV".into()));
                    }
                } else if inside(m, UP_BTN) {
                    ui.sel = None;
                    ui.top = ui.top.saturating_sub(ROWS - 1);
                } else if inside(m, DOWN_BTN) {
                    ui.sel = None;
                    ui.top = (ui.top + ROWS - 1).min(n.saturating_sub(ROWS));
                } else if inside(m, PREV_BTN) && ui.cur > 0 {
                    ui.cur -= 1;
                    ui.sel = None;
                } else if inside(m, NEXT_BTN) && ui.cur + 1 < ui.pids.len() {
                    ui.cur += 1;
                    ui.sel = None;
                } else if inside(m, END_BTN) {
                    close = true;
                }
            }
        } else if !released && ui.scroll.is_some() {
            // 按住并在列表中上下移动则翻页（拖到右侧装备栏则像以前一样拖放）
            if let (Some((sx, sy, st, moved)), Some((mx, my))) = (ui.scroll, inp.mouse) {
                let (dx, dy) = (mx - sx, my - sy);
                // 仅在纵向移动更多且位于列表内时翻页（横向拖动则拖放到装备栏）
                let moved = moved || (mx < LIST.0 + LIST.2 && dy.abs() > 10 && dy.abs() > dx.abs());
                if moved {
                    ui.top = (st as i32 - dy / ROW_H).clamp(0, n.saturating_sub(ROWS) as i32) as usize;
                    ui.sel = None;
                    ui.pending = None;
                    ui.drag = None;
                }
                ui.scroll = Some((sx, sy, st, moved));
            }
        } else if released && ui.scroll.is_some_and(|s| s.3) {
            ui.scroll = None;
        } else if released && (ui.pending.is_some() || ui.drag.is_some()) {
            ui.scroll = None;
            // 松手：拖放到栏位 / 再次点击选中项
            let over = inp.mouse.and_then(|m| Self::equip_hit(&ui, m, n));
            let mut done = false;
            if let (Some(k), Some(Sel::Slot(s))) = (ui.drag, over) {
                if let Some(&(id, _)) = self.inventory.get(k) {
                    if item_cat(self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF)) == s && self.equip_from_store(p, k) {
                        ui.sel = Some(Sel::Slot(s));
                    }
                }
                done = true;
            }
            if !done && inp.tap && over == ui.pending {
                if let Some(hit) = over { self.activate_equip_hit(&mut ui, p, hit); }
            }
            ui.pending = None;
            ui.drag = None;
        } else if released && ui.scroll.is_some() {
            ui.scroll = None;
        } else if !inp.click && !inp.tap {
            // 键盘：Tab 切换 仓库列表 / 装备栏 / 页签区；E 看信息
            let pr = inp.pressed;
            let shop_on = ui.shop.is_some();
            if !shop_on { ui.tab_focus = false; }
            if pr & key::TAB != 0 {
                if shop_on {
                    if ui.tab_focus {
                        ui.tab_focus = false;
                        ui.sel = if n > 0 { Some(Sel::Row(ui.top.min(n - 1))) } else { None };
                    } else {
                        ui.tab_focus = true;
                        ui.sel = None;
                    }
                } else if matches!(ui.sel, Some(Sel::Slot(_))) {
                    ui.sel = if n > 0 { Some(Sel::Row(ui.top.min(n - 1))) } else { None };
                } else {
                    ui.sel = Some(Sel::Slot(0));
                }
            } else if ui.tab_focus && shop_on {
                if pr & (key::LEFT | key::RIGHT) != 0 {
                    let tools = !ui.shop.as_ref().is_some_and(|s| s.tools);
                    let sell = ui.shop.as_ref().is_some_and(|s| s.sell);
                    let ids = if sell { Vec::new() } else { self.shop_ids(tools) };
                    ui.shop = Some(Shop { tools, ids, confirm: None, sell, notice: None });
                    ui.sel = None;
                    ui.top = 0;
                    self.sounds.push(super::Sound::Effect("SE00.WAV".into()));
                }
            } else if let Some(Sel::Slot(s)) = ui.sel {
                if pr & (key::LEFT | key::RIGHT) != 0 {
                    let d = if pr & key::RIGHT != 0 { 1 } else { 2 };
                    ui.sel = Some(Sel::Slot((s + d) % 3));
                }
                if pr & key::DECIDE != 0 {
                    self.slot_tap(&mut ui, p, s);
                }
                if pr & key::INFO != 0 {
                    let o = self.officer(p);
                    if let Some((id, lv)) = Self::slot_item(&o, s) {
                        ui.info = Some((id, lv, if s < 2 { Some(o.gear_exp[s as usize]) } else { None }));
                    }
                }
            } else {
                if pr & (key::DOWN | key::UP | key::PAGEDOWN | key::PAGEUP) != 0 && n > 0 {
                    let k = match ui.sel {
                        Some(Sel::Row(row)) => {
                            if pr & key::DOWN != 0 { (row + 1).min(n - 1) }
                            else if pr & key::UP != 0 { row.saturating_sub(1) }
                            else if pr & key::PAGEDOWN != 0 { (row + ROWS).min(n - 1) }
                            else { row.saturating_sub(ROWS) }
                        }
                        _ => {
                            // 尚未选中任何行：↓ 选当前可见的第一行，↑ 选最后一行
                            if pr & (key::UP | key::PAGEUP) != 0 { (ui.top + ROWS - 1).min(n - 1) }
                            else { ui.top.min(n - 1) }
                        }
                    };
                    ui.sel = Some(Sel::Row(k));
                }
                if pr & key::LEFT != 0 && ui.cur > 0 {
                    ui.cur -= 1;
                    ui.sel = None;
                }
                if pr & key::RIGHT != 0 && ui.cur + 1 < ui.pids.len() {
                    ui.cur += 1;
                    ui.sel = None;
                }
                if pr & key::INFO != 0 {
                    if let Some(Sel::Row(k)) = ui.sel {
                        if let Some(&(id, lv)) = rows.get(k) {
                            let gear = item_cat(self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF)) < 2;
                            ui.info = Some((id, lv, if gear && ui.shop.is_none() { Some(0) } else { None }));
                            ui.pending = None;
                            ui.drag = None;
                        }
                    }
                }
                if pr & key::DECIDE != 0 {
                    match ui.sel {
                        Some(Sel::Row(k)) if ui.shop.is_some() => self.shop_pick(&mut ui, p, k),
                        Some(Sel::Row(k)) => Self::after_equip(&mut ui, self.equip_slot_of(k), self.equip_from_store(p, k)),
                        _ => {}
                    }
                }
            }
            if pr & key::CANCEL != 0 {
                close = true;
            }
        }
        let n = self.equip_rows(&ui).len();
        if let Some(Sel::Row(k)) = ui.sel {
            if k >= n {
                ui.sel = if n > 0 { Some(Sel::Row(n - 1)) } else { None };
            }
        }
        if !inp.hover || inp.click || inp.pressed != 0 {
            Self::equip_scroll(&mut ui, n);
        }
        if close {
            self.sounds.push(super::Sound::Effect("SE01.WAV".into()));
            return;
        }
        self.equip_ui = Some(ui);
    }

    pub fn render_equip(&mut self) {
        let Some(ui) = self.equip_ui.as_ref() else { return };
        let Some(f) = self.font.as_ref() else { return };
        let items = self.items.clone();
        let jobs = self.jobs.clone();
        let pal = self.screen.pal;
        let inp = self.input.clone();
        let hover_m = super::ui::hover_mouse(&inp);
        let hc = crate::palette::nearest(&pal, [132, 148, 170]);
        let white = nearest(&pal, [255, 255, 255]);
        let gray = nearest(&pal, [192, 192, 192]);
        let dark = nearest(&pal, [96, 96, 96]);
        let navy = nearest(&pal, [0, 0, 128]);
        let blue = nearest(&pal, [0, 0, 255]);
        let red = nearest(&pal, [192, 0, 0]);
        let p = ui.pids[ui.cur.min(ui.pids.len() - 1)];
        let o = self.officers.get(&p).cloned().unwrap_or_else(|| {
            let r = self.person_data.get(p * 32..p * 32 + 32).map(|r| r.to_vec()).unwrap_or_else(|| vec![0; 32]);
            Officer::from_data(p, &r)
        });
        let inventory = self.equip_rows(ui);
        let shop = ui.shop.clone();
        let gold = self.gold;
        let mut have = [0usize; 256];
        if shop.as_ref().is_some_and(|s| s.tools && !s.sell) {
            for &(id, _) in &self.inventory {
                have[id as usize] += 1;
            }
        }
        let big: Vec<Option<Rc<Pic>>> = (0..3u8).map(|s| Self::slot_item(&o, s).and_then(|(id, _)| self.icons.item_big(&items, id, &pal))).collect();
        let name = self.persons.get(p).map(|x| x.name.clone()).unwrap_or_default();
        let selling = shop.as_ref().is_some_and(|s| s.sell);
        let tools_tab = shop.as_ref().is_some_and(|s| s.tools);
        let sell_info: Vec<(Option<i32>, u32)> = if selling { self.sell_rows(tools_tab).iter().map(|r| (self.sell_price(r.0, r.1), r.3)).collect() } else { Vec::new() };
        // 确认文字（原作购买“%s%s 金 %d。” / 卖出 武器·防具“%s Lv.%2d%s 金 %d。”，辅助“%s%s 金 %d。” + “确定卖出吗？”）
        let confirm_text = shop.as_ref().and_then(|sh| sh.confirm).map(|(id, q, row)| {
            let nm = item_name(&items, id);
            if selling {
                let lv = inventory.get(row).map_or(1, |r| r.1);
                let price = self.sell_price(id, lv).unwrap_or(0) * q as i32;
                let t = items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
                let line = if tools_tab {
                    format!("{nm} {q}个，共 {price} 金。")
                } else if item_cat(t) < 2 {
                    format!("{nm} Lv.{lv:2}，{price} 金。")
                } else {
                    format!("{nm}，{price} 金。")
                };
                (line, q, "确定卖出吗？")
            } else {
                let total = self.item_price(id) as u32 * q;
                let line = if tools_tab { format!("{nm} {q}个，共 {total} 金。") } else { format!("{nm}，{total} 金。") };
                (line, q, "确定购买吗？")
            }
        });
        let merchant = self.merchant();
        let merchant_name = merchant.and_then(|m| self.persons.get(m)).map(|x| x.name.clone()).unwrap_or_default();
        // 当前最上层是确认框或说明/信息/下拉等模态时，底层按钮不显示悬停
        let confirm_open = confirm_text.is_some();
        let overlay_open = ui.info.is_some() || ui.hint || ui.pick.is_some() || ui.slot_pick.is_some() || shop.as_ref().is_some_and(|s| s.notice.is_some());
        let main_hover = if confirm_open || overlay_open { None } else { hover_m };
        let confirm_hover = if confirm_open && !overlay_open { hover_m } else { None };
        let btn_state = |scr: &mut Screen, b: (i32, i32, i32, i32), hovered: bool| {
            if hovered {
                super::ui::hover_frame(scr, b.0 + 1, b.1 + 1, b.2 - 2, b.3 - 2, nearest(&pal, [152, 158, 168]));
            }
        };
        let scr = &mut self.screen;
        frame_box(scr, 4, 2, 632, 476);
        scr.fill(6, 4, 628, 20, navy);
        draw_text(scr, f, 14, 6, if selling { "卖出" } else if shop.is_some() { "购买" } else { "装备" }, white);

        // 仓库一览 / 商品一览（武器商·道具商标签页）
        etched(scr, LIST.0, LIST.1, LIST.2, LIST.3, white, dark);
        let hy = ROW_Y - 22;
        if let Some(sh) = &shop {
            for (t, &(x, y, w, h)) in TABS.iter().enumerate() {
                let on = sh.tools == (t == 1);
                scr.fill(x, y, w, h, if on { white } else { gray });
                rect(scr, x, y, w, h, dark);
                let label = if sh.sell { ["武器列表", "道具列表"][t] } else { ["武器商", "道具商"][t] };
                draw_text(scr, f, x + (w - text_w(label)) / 2, y + 1, label, TEXT);
                if ui.tab_focus || main_hover.is_some_and(|m| inside(m, (x, y, w, h))) {
                    super::ui::hover_frame(scr, x + 1, y + 1, w - 2, h - 2, hc);
                }
            }
            scr.fill(LIST.0 + 4, hy, LIST.2 - 8, 20, gray);
            let cols: &[(&str, i32, bool)] = if sh.sell && sh.tools {
                &[("名称", 30, false), ("效果", 200, true), ("库存", 250, true), ("售价", 320, true)]
            } else if sh.sell {
                &[("名称", 30, false), ("属性", 150, false), ("Lv", 206, true), ("效果", 262, true), ("售价", 320, true)]
            } else if sh.tools { &[("名称", 30, false), ("效果", 200, true), ("价格", 262, true), ("持有", 320, true)] } else { &[("名称", 30, false), ("属性", 150, false), ("效果", 222, true), ("价格", 280, true), ("装备", 300, false)] };
            for &(label, x, right) in cols {
                let x = LIST.0 + if right { x - text_w(label) } else { x };
                draw_text(scr, f, x, hy + 2, label, TEXT);
            }
        } else {
            scr.fill(LIST.0 + 8, LIST.1 - 8, 72, 16, gray);
            draw_text(scr, f, LIST.0 + 10, LIST.1 - 8, "仓库列表", TEXT);
            scr.fill(LIST.0 + 4, hy, LIST.2 - 8, 20, gray);
            for (label, x, right) in [("名称", 30, false), ("属性", 150, false), ("Lv", 206, true), ("Exp", 240, true), ("效果", 294, true), ("装备", 300, false)] {
                let x = LIST.0 + if right { x - text_w(label) } else { x };
                draw_text(scr, f, x, hy + 2, label, TEXT);
            }
        }
        for (i, &(id, lv)) in inventory.iter().enumerate().skip(ui.top).take(ROWS) {
            let y = ROW_Y + (i - ui.top) as i32 * ROW_H;
            let selected = ui.sel == Some(Sel::Row(i));
            let ok = o.can_equip(&items, &jobs, id);
            if selected {
                scr.fill(LIST.0 + 4, y, LIST.2 - 28, ROW_H, navy);
            }
            let col = if selected { white } else if ok { TEXT } else { dark };
            if let Some(ic) = self.icons.item(&items, id, &pal) {
                scr.blit(&ic, LIST.0 + 8, y + (ROW_H - ic.h as i32) / 2, Some(0));
            }
            let t = items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
            let gear = item_cat(t) < 2;
            draw_text(scr, f, LIST.0 + 30, y + 6, &item_name(&items, id), col);
            if selling {
                let (pr, cnt) = sell_info.get(i).copied().unwrap_or((None, 1));
                let col = if selected { white } else if pr.is_some() { TEXT } else { dark };
                let ef = effect_col(&items, id, lv);
                let ps = pr.map_or("--".to_string(), |v| v.to_string());
                if tools_tab {
                    draw_text(scr, f, LIST.0 + 200 - text_w(&ef), y + 6, &ef, col);
                    let cs = format!("{cnt}");
                    draw_text(scr, f, LIST.0 + 250 - text_w(&cs), y + 6, &cs, col);
                } else {
                    let tn = TYPE_NAMES[if t < 0x12 { t as usize >> 1 } else if t < 0x3F { 9 } else { 10 }];
                    draw_text(scr, f, LIST.0 + 150, y + 6, tn, col);
                    let lv_s = if gear { format!("{lv}") } else { "--".into() };
                    draw_text(scr, f, LIST.0 + 206 - text_w(&lv_s), y + 6, &lv_s, col);
                    draw_text(scr, f, LIST.0 + 262 - text_w(&ef), y + 6, &ef, col);
                }
                draw_text(scr, f, LIST.0 + 320 - text_w(&ps), y + 6, &ps, col);
                continue;
            }
            if let Some(sh) = &shop {
                let pr = items.get(id as usize * 25 + 19).copied().unwrap_or(0) as i32 * 100;
                let pcol = if selected { white } else if gold < pr { red } else { col };
                let ef = effect_col(&items, id, lv);
                let ps = format!("{pr}");
                if sh.tools {
                    draw_text(scr, f, LIST.0 + 200 - text_w(&ef), y + 6, &ef, col);
                    draw_text(scr, f, LIST.0 + 262 - text_w(&ps), y + 6, &ps, pcol);
                    let hs = format!("{}", have[id as usize]);
                    draw_text(scr, f, LIST.0 + 320 - text_w(&hs), y + 6, &hs, col);
                } else {
                    let tn = TYPE_NAMES[if t < 0x12 { t as usize >> 1 } else if t < 0x3F { 9 } else { 10 }];
                    draw_text(scr, f, LIST.0 + 150, y + 6, tn, col);
                    draw_text(scr, f, LIST.0 + 222 - text_w(&ef), y + 6, &ef, col);
                    draw_text(scr, f, LIST.0 + 280 - text_w(&ps), y + 6, &ps, pcol);
                    draw_text(scr, f, LIST.0 + 308, y + 6, if ok { "○" } else { "×" }, if selected { white } else if ok { TEXT } else { red });
                }
                continue;
            }
            let tn = TYPE_NAMES[if t < 0x12 { t as usize >> 1 } else if t < 0x3F { 9 } else { 10 }];
            draw_text(scr, f, LIST.0 + 150, y + 6, tn, col);
            let lv_s = if gear { format!("{lv}") } else { "--".into() };
            draw_text(scr, f, LIST.0 + 206 - text_w(&lv_s), y + 6, &lv_s, col);
            let ex = if gear { "0".to_string() } else { "--".into() };
            draw_text(scr, f, LIST.0 + 240 - text_w(&ex), y + 6, &ex, col);
            let ef = effect_col(&items, id, lv);
            draw_text(scr, f, LIST.0 + 294 - text_w(&ef), y + 6, &ef, col);
            draw_text(scr, f, LIST.0 + 308, y + 6, if ok { "○" } else { "×" }, if selected { white } else if ok { TEXT } else { red });
        }
        if inventory.is_empty() {
            draw_text(scr, f, LIST.0 + 30, ROW_Y + 3, if selling { "（没有可卖的东西）" } else if shop.is_some() { "（没有出售的东西）" } else { "（仓库是空的）" }, dark);
        }
        // 翻页
        for (b, label, on) in [(UP_BTN, "▲", ui.top > 0), (DOWN_BTN, "▼", ui.top + ROWS < inventory.len())] {
            scr.fill(b.0, b.1, b.2, b.3, gray);
            let hov = on && main_hover.is_some_and(|m| inside(m, b));
            if hov {
                super::ui::hover_frame(scr, b.0 + 1, b.1 + 1, b.2 - 2, b.3 - 2, nearest(&pal, [152, 158, 168]));
            }
            draw_text(scr, f, b.0, b.1 + 2, label, if on { TEXT } else { dark });
        }
        if shop.is_some() {
            draw_text(scr, f, LIST.0 + 8, LIST.1 + LIST.3 - 22, &format!("持有金 {gold}"), TEXT);
        } else {
            draw_text(scr, f, LIST.0 + 8, LIST.1 + LIST.3 - 22, &format!("{} / {STORE_MAX}", inventory.len()), TEXT);
        }

        // 卖出时用负责商人代替武将栏
        if selling {
            etched(scr, RX, 30, 256, 140, white, dark);
            if let Some(face) = merchant.and_then(|m| ui.faces.get(&m)) {
                scr.blit(face, RX + 10, 44, None);
            }
            draw_text(scr, f, RX + 84, 48, &merchant_name, NAME);
            draw_text(scr, f, RX + 84, 76, "商人", TEXT);
            draw_text(scr, f, RX + 10, 190, &format!("持有金  {gold}"), TEXT);
        }
        if !selling {
        // 武将下拉
        let combo_hover = main_hover.is_some_and(|m| inside(m, COMBO));
        scr.fill(COMBO.0, COMBO.1, COMBO.2, COMBO.3, white);
        rect(scr, COMBO.0, COMBO.1, COMBO.2, COMBO.3, dark);
        if combo_hover {
            super::ui::hover_frame(scr, COMBO.0 + 1, COMBO.1 + 1, COMBO.2 - 2, COMBO.3 - 2, hc);
        }
        draw_text(scr, f, COMBO.0 + 6, COMBO.1 + 4, &name, TEXT);
        draw_text(scr, f, COMBO.0 + 164, COMBO.1 + 4, &format!("Lv{:2}", o.level), TEXT);
        scr.fill(COMBO.0 + COMBO.2 - 22, COMBO.1 + 2, 20, COMBO.3 - 4, gray);
        draw_text(scr, f, COMBO.0 + COMBO.2 - 20, COMBO.1 + 4, "▼", TEXT);
        // 头像
        if let Some(face) = ui.faces.get(&p) {
            scr.blit(face, RX + 2, 62, None);
        }
        rect(scr, RX + 1, 61, 66, 82, dark);
        // 能力（原作 FUN_0046aeab：装备所选物品时 − 现在）
        let (new, cur): (Option<(u8, u8)>, Option<(u8, u8)>) = match ui.sel {
            Some(Sel::Row(k)) => match inventory.get(k) {
                Some(&(id, lv)) if o.can_equip(&items, &jobs, id) => {
                    let s = item_cat(items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF));
                    (Some((id, lv)), Self::slot_item(&o, s))
                }
                _ => (None, None),
            },
            Some(Sel::Slot(s)) => (None, Self::slot_item(&o, s)),
            None => (None, None),
        };
        let bonus = |it: Option<(u8, u8)>, st: u8| it.map_or(0, |(id, lv)| item_bonus(&items, id, lv, st) as i32);
        let d = |st: u8| bonus(new, st) - bonus(cur, st);
        let mv = (jobs.get(o.job as usize * 27).copied().unwrap_or(0) as i32 + o.equip_bonus(&items, 7) as i32).min(255);
        let rows: [(&str, i32, i32); 8] = [
            ("HP", o.hp_max(&items) as i32, d(5)),
            ("MP", o.mp_max(&items) as i32, d(6)),
            ("攻击力", o.value(&items, 0) as i32, d(0)),
            ("精神力", o.value(&items, 2) as i32, d(2)),
            ("防御力", o.value(&items, 1) as i32, d(1)),
            ("爆发力", o.value(&items, 3) as i32, d(3)),
            ("士气", o.value(&items, 4) as i32, d(4)),
            ("移动力", mv, d(7)),
        ];
        for (i, (label, v, dv)) in rows.iter().enumerate() {
            let y = 58 + i as i32 * 19;
            draw_text(scr, f, RX + 76, y, label, TEXT);
            let vs = format!("{}", v + dv);
            draw_text(scr, f, RX + 176 - text_w(&vs), y, &vs, TEXT);
            if *dv != 0 {
                let ds = if *dv > 0 { format!("+{dv}") } else { format!("{dv}") };
                draw_text(scr, f, RX + 222 - text_w(&ds), y, &ds, if *dv > 0 { blue } else { red });
            }
        }
        // 装备栏
        for s in 0..3u8 {
            let (x, y, w, h) = SLOTS[s as usize];
            etched(scr, x, y, w, h, white, dark);
            if ui.sel == Some(Sel::Slot(s)) {
                rect(scr, x + 2, y + 2, w - 4, h - 4, navy);
                rect(scr, x + 3, y + 3, w - 6, h - 6, navy);
            }
            let label = ["武器", "防具", "辅助"][s as usize];
            let it = Self::slot_item(&o, s);
            let iname = it.map_or("无".to_string(), |(id, _)| item_name(&items, id));
            draw_text(scr, f, x + 6, y + 4, &format!("{label}: {iname}"), TEXT);
            if let Some(Some(ic)) = big.get(s as usize) {
                scr.blit(ic, x + 6, y + 24, Some(0));
            }
            if let Some((id, lv)) = it {
                let tx = x + 46;
                if s < 2 {
                    let cap = Officer::gear_max(&items, id);
                    let full = lv >= cap || o.gear_exp[s as usize] == 0xFF;
                    draw_text(scr, f, tx, y + 22, &format!("Lv{lv}"), TEXT);
                    draw_text(scr, f, tx + 40, y + 22, "Exp", TEXT);
                    let (gx, gy, gw) = (tx + 70, y + 26, 96);
                    scr.fill(gx, gy, gw, 8, gray);
                    rect(scr, gx - 1, gy - 1, gw + 2, 10, dark);
                    let ex = if full { 100 } else { o.gear_exp[s as usize].min(100) as i32 };
                    scr.fill(gx, gy, gw * ex / 100, 8, blue);
                    let gtxt = if full { "MAX".to_string() } else { format!("{}", o.gear_exp[s as usize]) };
                    draw_text(scr, f, gx + gw + 6, y + 22, &gtxt, TEXT);
                    draw_text(scr, f, tx, y + 39, &effect_text(&items, id, lv), TEXT);
                    draw_text(scr, f, tx, y + 56, &extra_text(&items, id), TEXT);
                } else {
                    draw_text(scr, f, tx, y + 30, &effect_text(&items, id, lv), TEXT);
                }
            }
        }
        }
        // 按钮
        let can_prev = ui.cur > 0;
        let can_next = ui.cur + 1 < ui.pids.len();
        for (b, label, on) in [(PREV_BTN, "上一位武将", can_prev), (NEXT_BTN, "下一位武将", can_next), (END_BTN, "返回", true)] {
            if selling && b != END_BTN {
                continue;
            }
            frame_box(scr, b.0, b.1, b.2, b.3);
            let hov = on && main_hover.is_some_and(|m| inside(m, b));
            btn_state(scr, b, hov);
            draw_text(scr, f, b.0 + (b.2 - text_w(label)) / 2, b.1 + 5, label, if on { TEXT } else { dark });
        }
        draw_text(scr, f, LIST.0 + 120, LIST.1 + LIST.3 - 22, "长按 = 信息", dark);
        frame_box(scr, INFO_BTN.0, INFO_BTN.1, INFO_BTN.2, INFO_BTN.3);
        let info_on = ui.sel.is_some();
        btn_state(scr, INFO_BTN, info_on && main_hover.is_some_and(|m| inside(m, INFO_BTN)));
        draw_text(scr, f, INFO_BTN.0 + (INFO_BTN.2 - text_w("道具信息")) / 2, INFO_BTN.1 + 5, "道具信息", if ui.sel.is_some() { TEXT } else { dark });
        // 购买确认（原作“%s%s 金 %d。\n确定购买吗？”，道具为数量）
        if let Some((msg, q, ask)) = &confirm_text {
            let (x, y, w, h) = CONFIRM;
            frame_box(scr, x, y, w, h);
            scr.fill(x + 2, y + 2, w - 4, 20, navy);
            draw_text(scr, f, x + 10, y + 4, "确认", white);
            draw_text(scr, f, x + 16, y + 30, msg, TEXT);
            draw_text(scr, f, x + 16, y + 48, ask, TEXT);
            if tools_tab {
                for (b, label) in [(QTY_DOWN, "◀"), (QTY_UP, "▶")] {
                    frame_box(scr, b.0, b.1, b.2, b.3);
                    btn_state(scr, b, confirm_hover.is_some_and(|m| inside(m, b)));
                    draw_text(scr, f, b.0 + 8, b.1 + 5, label, TEXT);
                }
                let qs = format!("{q}个");
                draw_text(scr, f, x + 170 - text_w(&qs) / 2, QTY_DOWN.1 + 5, &qs, TEXT);
            }
            for (b, label) in [(YES_BTN, "是"), (NO_BTN, "否")] {
                frame_box(scr, b.0, b.1, b.2, b.3);
                btn_state(scr, b, confirm_hover.is_some_and(|m| inside(m, b)));
                draw_text(scr, f, b.0 + (b.2 - text_w(label)) / 2, b.1 + 6, label, TEXT);
            }
        }
        // 商人的话（原作 FUN_0046fa12 0：负责人的头像）
        if let Some(lines) = shop.as_ref().and_then(|s| s.notice.clone()) {
            let (x, y, w, h) = (120, 170, 400, 120);
            frame_box(scr, x, y, w, h);
            if let Some(face) = merchant.and_then(|m| ui.faces.get(&m)) {
                scr.blit(face, x + 10, y + 20, None);
            }
            draw_text(scr, f, x + 84, y + 10, &merchant_name, NAME);
            for (i, l) in lines.iter().enumerate() {
                draw_text(scr, f, x + 84, y + 34 + i as i32 * 20, l, TEXT);
            }
        }
        if let Some(l) = &ui.pick {
            let hi = nearest(&pal, [143, 161, 185]);
            l.render(scr, f, hi);
        }
        if let Some((_, l, _)) = &ui.slot_pick {
            let hi = nearest(&pal, [143, 161, 185]);
            l.render(scr, f, hi);
        }
        let hint = ui.hint;
        if let Some((id, lv, exp)) = ui.info {
            self.draw_item_info(id, lv, exp);
        }
        if hint {
            let Some(f) = self.font.as_ref() else { return };
            let scr = &mut self.screen;
            let (hx, hy, hw, hh) = (100, 150, 440, 150);
            frame_box(scr, hx, hy, hw, hh);
            scr.fill(hx + 2, hy + 2, hw - 4, 20, navy);
            draw_text(scr, f, hx + 10, hy + 4, "说明", white);
            let action = if selling { "（再点一次已选中的道具即可卖出）" } else if shop.is_some() { "（再点一次已选中的道具即可购买）" } else { "（再点一次已选中的道具即可装备）" };
            for (i, l) in ["要查看道具的效果和说明，", "请选择道具后按左下角[道具信息]", "按钮，或长按道具。", action, "（点击任意处关闭此说明）"].iter().enumerate() {
                draw_text(scr, f, hx + 14, hy + 30 + i as i32 * 22, l, TEXT);
            }
        }
    }

    /// 绘制物品信息窗口（原作对话框 167，文字来自 IMSG.E5 物品记录）
    pub(super) fn draw_item_info(&mut self, id: u8, lv: u8, exp: Option<u8>) {
        let Some(f) = self.font.as_ref() else { return };
        let (items, jobs, pal) = (self.items.clone(), self.jobs.clone(), self.screen.pal);
        let cols = [[255, 255, 255], [192, 192, 192], [128, 128, 128], [0, 0, 128], [0, 0, 255]].map(|c| nearest(&pal, c));
        let icon = self.icons.item_big(&items, id, &pal);
        let desc = self.imsg.as_ref().and_then(|m| crate::imsg_record(m, id as usize)).map(|r| {
            let e = r.iter().position(|&b| b == 0).unwrap_or(r.len());
            encoding_rs::GBK.decode(&r[..e]).0.to_string()
        });
        render_info(&mut self.screen, f, &items, &jobs, id, lv, exp, icon.as_deref(), desc.as_deref().unwrap_or(""), cols);
    }
}

/// 物品信息（原作对话框 167 / FUN_0040ccc6）
#[allow(clippy::too_many_arguments)]
fn render_info(scr: &mut Screen, f: &crate::font::Font, items: &[u8], jobs: &[u8], id: u8, lv: u8, exp: Option<u8>, icon: Option<&Pic>, desc: &str, [white, gray, dark, navy, blue]: [u8; 5]) {
    let (x, y, w, h) = INFO;
    frame_box(scr, x, y, w, h);
    scr.fill(x + 2, y + 2, w - 4, 20, navy);
    draw_text(scr, f, x + 10, y + 4, "道具信息", white);
    if let Some(ic) = icon {
        scr.blit(ic, x + 12, y + 30, Some(0));
    }
    draw_text(scr, f, x + 52, y + 30, &item_name(items, id), NAME);
    let r = |i: usize| items.get(id as usize * 25 + i).copied().unwrap_or(0);
    let t = r(17);
    if let Some(ex) = exp {
        draw_text(scr, f, x + 52, y + 48, &format!("Lv{lv}"), TEXT);
        draw_text(scr, f, x + 100, y + 48, "Exp", TEXT);
        let (gx, gy, gw) = (x + 132, y + 52, 100);
        scr.fill(gx, gy, gw, 8, gray);
        rect(scr, gx - 1, gy - 1, gw + 2, 10, dark);
        scr.fill(gx, gy, gw * ex.min(100) as i32 / 100, 8, blue);
    }
    // 属性·价格 / 效果·追加效果
    let by = y + 76;
    etched(scr, x + 8, by, 132, 50, white, dark);
    let tn = TYPE_NAMES[if t < 0x12 { t as usize >> 1 } else if t < 0x3F { 9 } else { 10 }];
    draw_text(scr, f, x + 14, by + 8, &format!("属性：{tn}"), TEXT);
    let price = if r(19) == 0xFF { "---".to_string() } else { format!("{}", r(19) as u32 * 100) };
    draw_text(scr, f, x + 14, by + 28, &format!("价格：{price}"), TEXT);
    etched(scr, x + 146, by, w - 154, 50, white, dark);
    scr.fill(x + 154, by - 8, 36, 16, gray);
    draw_text(scr, f, x + 156, by - 8, "效果", TEXT);
    draw_text(scr, f, x + 152, by + 10, &effect_text(items, id, lv), TEXT);
    draw_text(scr, f, x + 152, by + 28, &extra_text(items, id), TEXT);
    // 说明（IMSG.E5 记录 = 物品编号）
    let dy = by + 58;
    scr.fill(x + 8, dy, w - 16, 106, white);
    rect(scr, x + 8, dy, w - 16, 106, dark);
    let mut line = String::new();
    let mut ly = dy + 6;
    if desc.trim().is_empty() {
        draw_text(scr, f, x + 14, ly, "（暂无详细说明）", dark);
    } else {
        for c in desc.chars() {
            if text_w(&line) + text_w(&c.to_string()) > w - 28 {
                draw_text(scr, f, x + 14, ly, &line, TEXT);
                line.clear();
                ly += 18;
            }
            line.push(c);
        }
        if !line.is_empty() {
            draw_text(scr, f, x + 14, ly, &line, TEXT);
        }
    }
    // 可装备部队（原作：武器·防具为兵种首职业的职业表，辅助为 +23 限制兵种（0xFF 全部），道具无）
    let gy = dy + 124;
    etched(scr, x + 8, gy, w - 16, 92, white, dark);
    scr.fill(x + 16, gy - 8, 104, 16, gray);
    draw_text(scr, f, x + 18, gy - 8, "可装备部队", TEXT);
    for (g, label) in GROUP_NAMES.iter().enumerate() {
        let on = match item_cat(t) {
            0 | 1 => jobs.get(g * 3 * 27 + 9 + t as usize).copied().unwrap_or(0) != 0,
            2 => r(23) == 0xFF || r(23) as usize == g,
            _ => false,
        };
        let (cx, cy) = (x + 16 + (g % 4) as i32 * 100, gy + 10 + (g / 4) as i32 * 19);
        draw_text(scr, f, cx, cy, label, if on { TEXT } else { dark });
    }
    frame_box(scr, INFO_OK.0, INFO_OK.1, INFO_OK.2, INFO_OK.3);
    draw_text(scr, f, INFO_OK.0 + 28, INFO_OK.1 + 5, "返回", TEXT);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::assets::DirAssets;

    fn test_engine() -> Engine<DirAssets> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let mut e = Engine::new(DirAssets::new(path));
        let mut ready = false;
        for _ in 0..10 {
            if e.load_base() { ready = true; break; }
        }
        assert!(ready, "资料未就绪（需要本地 data/）");
        e.roster = vec![0];
        e.officers.clear();
        e
    }

    fn mouse_click(e: &mut Engine<DirAssets>, m: (i32, i32)) {
        e.set_input(key::DRAG, Some(m), true);
        e.set_pointer_kind(false, true);
        e.update_equip();
        e.set_input(0, Some(m), false);
        e.set_pointer_events(true, false);
        e.set_pointer_kind(false, true);
        e.update_equip();
    }

    #[test]
    fn return_consumes_the_release_before_camp_buttons() {
        for open in [Engine::open_shop, Engine::open_sell, Engine::open_equip] {
            let mut e = test_engine();
            e.open_camp(1);
            open(&mut e);
            let pos = (END_BTN.0 + 8, END_BTN.1 + 8);
            e.set_input(key::DRAG, Some(pos), true);
            e.update_equip();
            assert!(e.equip_ui.is_some(), "按下返回时窗口必须保留到抬手");
            e.set_input(0, Some(pos), false);
            e.set_pointer_events(true, false);
            e.update_equip();
            assert!(e.equip_ui.is_none());
            e.set_input(0, Some(pos), false);
            e.update_camp();
            assert!(matches!(e.camp.as_ref().unwrap().view, super::super::camp::CampView::Field));
            assert!(e.equip_ui.is_none());
        }
    }

    #[test]
    fn long_press_on_equipment_does_not_activate_pending_row() {
        let mut e = test_engine();
        e.inventory.push((0, 1));
        e.open_equip();
        let pos = (LIST.0 + 40, ROW_Y + ROW_H / 2);
        e.set_input(key::DRAG, Some(pos), true);
        e.set_pointer_kind(false, true);
        e.update_equip();
        e.set_input(0, Some(pos), false);
        e.set_pointer_kind(true, false);
        e.update_equip();
        let ui = e.equip_ui.as_ref().unwrap();
        assert!(ui.info.is_some() && ui.pending.is_none() && ui.drag.is_none());
        e.set_input(0, Some(pos), false);
        e.set_pointer_events(true, false);
        e.update_equip();
        assert!(e.equip_ui.as_ref().unwrap().info.is_none());
        assert_eq!(e.inventory, vec![(0, 1)]);
    }

    #[test]
    fn first_hint_click_passes_through_to_equipment_row() {
        let mut e = test_engine();
        let o = e.officer(0);
        let id = (0..(e.items.len() / 25) as u16)
            .map(|i| i as u8)
            .find(|&id| {
                let t = e.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
                item_cat(t) == 0 && o.weapon.map(|w| w.0) != Some(id) && o.can_equip(&e.items, &e.jobs, id)
            })
            .expect("数据里找不到可装备的武器");
        e.inventory.push((id, 1));
        e.open_equip();
        assert!(e.equip_ui.as_ref().unwrap().hint, "首次打开装备应显示说明浮层");
        let m = (LIST.0 + 40, ROW_Y + ROW_H / 2);
        mouse_click(&mut e, m);
        // 一次点击：说明关闭 且 道具已装备（不用再点第二次；原装备回到仓库）
        assert!(!e.equip_ui.as_ref().unwrap().hint);
        assert_eq!(e.officers.get(&0).and_then(|o| o.weapon), Some((id, 1)), "一次点击就应装备");
        assert!(!e.inventory.iter().any(|&(i, _)| i == id), "装备后仓库里不应还有这件武器");
    }
}
