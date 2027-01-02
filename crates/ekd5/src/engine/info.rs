//! 武将信息窗口（原作对话框 166“武将信息” / FUN_0047b36a）：左侧头像·姓名·所属，部队属性（兵种·Lv·Exp），状态（HP·MP·状态异常），
//! 右侧 5 个标签页 — 能力 / 装备 / 策略 / 武将列传（IMSG 450+人物）/ 部队特性（IMSG 350+兵种），下方上一位武将·下一位武将·关闭。
//! 战斗中长按部队（原作右键），本阵中为菜单“武将情报”。在装备标签点击物品则显示物品信息窗口（对话框 167）。

use super::assets::Assets;
use super::battle::{sprite_index, Battle, Side};
use super::equip::effect_text;
use super::screen::{Pic, Screen};
use super::sortie::{etched, rect};
use super::story::{draw_text, frame_box, NAME, TEXT};
use super::{key, Engine, Scene};
use crate::font::Font;
use crate::officer::{item_name, job_group, Officer};
use crate::palette::nearest;
use crate::strategy::status;
use std::collections::HashMap;
use std::rc::Rc;

/// 是谁的信息：战斗部队编号 / 人物编号（本阵）
#[derive(Clone, Copy, PartialEq)]
pub enum Who {
    Unit(usize),
    Person(usize),
}

pub struct InfoUi {
    pub list: Vec<Who>,
    pub cur: usize,
    /// 0 能力 1 装备 2 策略 3 武将列传 4 部队特性
    pub tab: u8,
    /// 策略标签中选中的行
    pub strat_sel: Option<usize>,
    pub strat_top: usize,
    /// 装备标签中选中的栏位（0 武器 / 1 防具 / 2 辅助）
    pub gear_sel: usize,
    /// 物品信息窗口（物品, 等级, Exp）
    pub item: Option<(u8, u8, Option<u8>)>,
    /// 首次打开时的说明
    pub hint: bool,
    faces: HashMap<usize, Pic>,
    attack: Option<(usize, Rc<Pic>)>,
}

const WIN: (i32, i32, i32, i32) = (40, 16, 560, 452);
const LEFT: i32 = WIN.0 + 10;
const RIGHT: (i32, i32, i32, i32) = (WIN.0 + 246, WIN.1 + 92, 304, 312);
/// 标签：上排 武将列传·部队特性，下排 能力·装备·策略（原作布局）
const TABS: [(u8, &str, i32, i32, i32); 5] = [
    (3, "武将列传", RIGHT.0, WIN.1 + 30, 148),
    (4, "部队特性", RIGHT.0 + 156, WIN.1 + 30, 148),
    (0, "能力", RIGHT.0, WIN.1 + 58, 96),
    (1, "装备", RIGHT.0 + 104, WIN.1 + 58, 96),
    (2, "策略", RIGHT.0 + 208, WIN.1 + 58, 96),
];
const TAB_H: i32 = 26;
const PREV_BTN: (i32, i32, i32, i32) = (WIN.0 + 10, WIN.1 + WIN.3 - 36, 110, 26);
const NEXT_BTN: (i32, i32, i32, i32) = (WIN.0 + 126, WIN.1 + WIN.3 - 36, 110, 26);
const CLOSE_BTN: (i32, i32, i32, i32) = (WIN.0 + WIN.2 - 100, WIN.1 + WIN.3 - 36, 90, 26);
/// 装备标签栏（武器·防具·辅助）
const GEAR: [(i32, i32, i32, i32); 3] = [(RIGHT.0 + 4, RIGHT.1 + 6, RIGHT.2 - 8, 100), (RIGHT.0 + 4, RIGHT.1 + 110, RIGHT.2 - 8, 100), (RIGHT.0 + 4, RIGHT.1 + 214, RIGHT.2 - 8, 72)];
const STRAT_ROWS: usize = 8;
const STRAT_ROW_H: i32 = 22;
pub const HINT_EQUIP: u32 = 1;
pub const HINT_INFO: u32 = 2;
pub const HINT_BATTLE: u32 = 4;

fn inside((x, y): (i32, i32), (rx, ry, rw, rh): (i32, i32, i32, i32)) -> bool {
    x >= rx && x < rx + rw && y >= ry && y < ry + rh
}

/// 文字宽度（英数字 8，韩文 16）
fn text_w(s: &str) -> i32 {
    s.chars().map(|c| if c.is_ascii() { 8 } else { 16 }).sum()
}

/// 按宽度自动换行（"\n" 为换行）
pub fn wrap(s: &str, w: i32) -> Vec<String> {
    let mut out = Vec::new();
    for para in s.split("\\n").flat_map(|p| p.split('\n')) {
        let mut line = String::new();
        for c in para.chars() {
            if text_w(&line) + text_w(&c.to_string()) > w {
                out.push(std::mem::take(&mut line));
            }
            line.push(c);
        }
        out.push(line);
    }
    out
}

/// 绘制时使用的值
struct View {
    person: usize,
    name: String,
    belong: &'static str,
    off: Officer,
    hp: (i32, i32),
    mp: (i32, i32),
    status: u8,
    /// 能力状态（攻击·防御·精神·爆发·士气·移动，3 普通）
    state: [u8; 6],
    strats: Vec<(u8, String, i32)>,
}

impl<A: Assets> Engine<A> {
    /// 打开武将信息窗口
    pub fn open_info(&mut self, list: Vec<Who>, cur: usize) {
        if list.is_empty() {
            return;
        }
        let hint = self.hints & HINT_INFO == 0;
        self.info_ui = Some(InfoUi { list, cur, tab: 0, strat_sel: None, strat_top: 0, gear_sel: 0, item: None, hint, faces: HashMap::new(), attack: None });
        self.sounds.push(super::Sound::Effect("SE00.WAV".into()));
    }

    /// 记录已看过首次说明（随周目通用记录一同保存）
    pub(super) fn hint_seen(&mut self, bit: u32) {
        if self.hints & bit == 0 {
            self.hints |= bit;
            self.common_out = Some(super::tutor::common_string(self.endings, &self.book, self.hints));
        }
    }

    fn info_view(&mut self, who: Who) -> View {
        let items = self.items.clone();
        match who {
            Who::Unit(u) => {
                let b = match &self.scene {
                    Scene::Battle(b) => b,
                    _ => unreachable!(),
                };
                let un = &b.units[u];
                let mut state = [3; 6];
                state[..5].copy_from_slice(&un.state);
                state[5] = un.mv_state;
                let strats = b.known_strategies(u).into_iter().filter_map(|sid| b.strategies.get(sid as usize).map(|s| (sid, s.name.clone(), b.strat_mp(u, sid)))).collect();
                View {
                    person: un.person,
                    name: self.persons.get(un.person).map_or("", |p| p.name.as_str()).chars().filter(|c| !c.is_ascii_digit()).collect(),
                    belong: match un.side {
                        Side::Player => "曹操军",
                        Side::Ally => "友军",
                        Side::Enemy => "敌军",
                    },
                    off: un.off.clone(),
                    hp: (un.hp.max(0), un.max_hp),
                    mp: (un.mp, un.off.mp_max(&items) as i32),
                    status: un.status,
                    state,
                    strats,
                }
            }
            Who::Person(p) => {
                let o = self.officer(p);
                let strats = self.strategies.iter().filter(|s| s.known(o.job, o.level)).map(|s| (s.id, s.name.clone(), s.mp as i32)).collect();
                View {
                    person: p,
                    name: self.persons.get(p).map(|x| x.name.clone()).unwrap_or_default(),
                    belong: "曹操军",
                    hp: (o.hp_max(&items) as i32, o.hp_max(&items) as i32),
                    mp: (o.mp_max(&items) as i32, o.mp_max(&items) as i32),
                    off: o,
                    status: 0,
                    state: [3; 6],
                    strats,
                }
            }
        }
    }

    pub(super) fn imsg_text(&self, k: usize) -> String {
        self.imsg
            .as_ref()
            .and_then(|m| crate::imsg_record(m, k))
            .map(|r| {
                let e = r.iter().position(|&b| b == 0).unwrap_or(r.len());
                encoding_rs::GBK.decode(&r[..e]).0.to_string()
            })
            .unwrap_or_default()
    }

    pub fn update_info(&mut self) {
        let Some(mut ui) = self.info_ui.take() else { return };
        if self.imsg.is_none() {
            if let super::Asset::Ready(d) = self.assets.get("IMSG.E5") {
                self.imsg = Some(d);
            }
        }
        let who = ui.list[ui.cur.min(ui.list.len() - 1)];
        let v = self.info_view(who);
        if !ui.faces.contains_key(&v.person) {
            let face = self.face_of(v.person);
            if let Ok(d) = self.packs.get(&mut self.assets, "FACE.E5", face as usize) {
                ui.faces.insert(v.person, Pic::face(face, d.unwrap_or_default()));
            }
        }
        let inp = self.input.clone();
        let tap = inp.tap || inp.pressed & key::DECIDE != 0;
        // 说明·物品信息窗口点击任意处则关闭
        if ui.hint {
            if tap || inp.alt || inp.pressed & key::CANCEL != 0 {
                ui.hint = false;
                self.hint_seen(HINT_INFO);
                // 点在武将信息窗口内的标签/按钮上时，关闭说明后继续处理这次点击，
                // 避免第一次点标签只关说明、看起来要连点好几次才切换。
                if !((inp.tap || inp.alt) && inp.mouse.is_some_and(|m| inside(m, WIN))) {
                    self.info_ui = Some(ui);
                    return;
                }
            } else {
                self.info_ui = Some(ui);
                return;
            }
        }
        let tab_hit = inp.tap && inp.mouse.is_some_and(|m| {
            TABS.iter().any(|t| inside(m, (t.2, t.3, t.4, TAB_H)))
        });
        if ui.item.is_some() {
            if tap || inp.alt || inp.pressed & key::CANCEL != 0 {
                ui.item = None;
            }
            if !tab_hit {
                self.info_ui = Some(ui);
                return;
            }
        }
        let n = ui.list.len();
        let mut close = inp.pressed & key::CANCEL != 0;
        let gear_of = |o: &Officer, s: usize| -> Option<(u8, u8)> {
            match s {
                0 => o.weapon,
                1 => o.armor,
                _ => o.acc.map(|a| (a, 1)),
            }
        };
        if inp.tap {
            if let Some(m) = inp.mouse {
                if let Some(t) = TABS.iter().find(|t| inside(m, (t.2, t.3, t.4, TAB_H))) {
                    if ui.tab != t.0 {
                        ui.tab = t.0;
                        self.sounds.push(super::Sound::Effect("SE00.WAV".into()));
                    }
                } else if inside(m, PREV_BTN) {
                    ui.cur = (ui.cur + n - 1) % n;
                    ui.strat_sel = None;
                    ui.strat_top = 0;
                } else if inside(m, NEXT_BTN) {
                    ui.cur = (ui.cur + 1) % n;
                    ui.strat_sel = None;
                    ui.strat_top = 0;
                } else if inside(m, CLOSE_BTN) || !inside(m, WIN) {
                    close = true;
                } else if ui.tab == 1 {
                    // 装备标签：点击栏位显示物品信息
                    if let Some(s) = GEAR.iter().position(|&r| inside(m, r)) {
                        if let Some((id, lv)) = gear_of(&v.off, s) {
                            let cap = Officer::gear_max(&self.items, id);
                            ui.item = Some((id, lv, (s < 2).then(|| if lv >= cap { 100 } else { v.off.gear_exp[s] })));
                            self.sounds.push(super::Sound::Effect("SE00.WAV".into()));
                        }
                    }
                } else if ui.tab == 2 && inside(m, RIGHT) {
                    // 策略标签：点击行显示说明，上下末尾行用于翻页
                    let k = ((m.1 - RIGHT.1 - 8) / STRAT_ROW_H).max(0) as usize;
                    if k < STRAT_ROWS {
                        let i = ui.strat_top + k;
                        if i < v.strats.len() {
                            ui.strat_sel = Some(i);
                        }
                    } else if v.strats.len() > STRAT_ROWS {
                        ui.strat_top = (ui.strat_top + STRAT_ROWS).min(v.strats.len() - 1) % v.strats.len().max(1);
                    }
                }
            }
        }
        let pr = inp.pressed;
        if pr & key::LEFT != 0 {
            ui.tab = ui.tab.saturating_sub(1);
        }
        if pr & key::RIGHT != 0 {
            ui.tab = (ui.tab + 1).min(4);
        }
        if ui.tab == 1 {
            // 装备页签：上下选武器/防具/辅助，E 或确认查看物品信息
            if pr & key::UP != 0 { ui.gear_sel = (ui.gear_sel + 2) % 3; }
            if pr & key::DOWN != 0 { ui.gear_sel = (ui.gear_sel + 1) % 3; }
            if pr & (key::DECIDE | key::INFO) != 0 {
                let s = ui.gear_sel.min(2);
                if let Some((id, lv)) = gear_of(&v.off, s) {
                    let cap = Officer::gear_max(&self.items, id);
                    ui.item = Some((id, lv, (s < 2).then(|| if lv >= cap { 100 } else { v.off.gear_exp[s] })));
                    self.sounds.push(super::Sound::Effect("SE00.WAV".into()));
                }
            }
        } else if ui.tab == 2 {
            // 策略页签：上下选行、PageUp/PageDown 翻页，右侧显示选中策略说明
            let total = v.strats.len();
            if total > 0 {
                let cur_sel = ui.strat_sel.unwrap_or(0).min(total - 1);
                if pr & key::UP != 0 { ui.strat_sel = Some(cur_sel.saturating_sub(1)); }
                if pr & key::DOWN != 0 { ui.strat_sel = Some((cur_sel + 1).min(total - 1)); }
                if pr & key::PAGEUP != 0 { ui.strat_sel = Some(cur_sel.saturating_sub(STRAT_ROWS)); }
                if pr & key::PAGEDOWN != 0 { ui.strat_sel = Some((cur_sel + STRAT_ROWS).min(total - 1)); }
                if let Some(sel) = ui.strat_sel {
                    if sel < ui.strat_top { ui.strat_top = sel; }
                    if sel >= ui.strat_top + STRAT_ROWS { ui.strat_top = sel + 1 - STRAT_ROWS; }
                    ui.strat_top = ui.strat_top.min(total.saturating_sub(STRAT_ROWS));
                }
            } else {
                ui.strat_sel = None;
                ui.strat_top = 0;
            }
        } else {
            if pr & key::UP != 0 {
                ui.cur = (ui.cur + n - 1) % n;
                ui.strat_sel = None;
                ui.strat_top = 0;
            }
            if pr & key::DOWN != 0 {
                ui.cur = (ui.cur + 1) % n;
                ui.strat_sel = None;
                ui.strat_top = 0;
            }
        }
        if close {
            self.sounds.push(super::Sound::Effect("SE01.WAV".into()));
            return;
        }
        self.info_ui = Some(ui);
    }

    pub fn render_info(&mut self) {
        let Some(ui) = self.info_ui.as_ref() else { return };
        let who = ui.list[ui.cur.min(ui.list.len() - 1)];
        let (tab, strat_sel, strat_top, gear_sel, item, hint) = (ui.tab, ui.strat_sel, ui.strat_top, ui.gear_sel, ui.item, ui.hint);
        let face = ui.faces.get(&match who {
            Who::Unit(u) => match &self.scene {
                Scene::Battle(b) => b.units[u].person,
                _ => 0,
            },
            Who::Person(p) => p,
        });
        let face = face.cloned();
        let v = self.info_view(who);
        let items = self.items.clone();
        let jobs = self.jobs.clone();
        let pal = self.screen.pal;
        let [white, gray, dark, navy, green, yellow, purple, red] =
            [[255, 255, 255], [192, 192, 192], [96, 96, 96], [0, 0, 128], [48, 192, 64], [224, 208, 48], [208, 96, 224], [192, 0, 0]].map(|c| nearest(&pal, c));
        let job_name = self.job_names.get(v.off.job as usize).cloned().unwrap_or_default();
        let bio = wrap(&self.imsg_text(450 + v.person), RIGHT.2 - 20);
        let job = v.off.job;
        let unit_note = self.imsg_text(350 + job as usize);
        let mut attack = None;
        if tab == 4 {
            let idx = sprite_index(v.person, job, Side::Player);
            let ui = self.info_ui.as_mut().unwrap();
            if ui.attack.as_ref().map(|(id, _)| *id) != Some(idx) {
                ui.attack = None;
                if let Ok(Some(data)) = self.packs.get(&mut self.assets, "UNIT_ATK.E5", idx) {
                    ui.attack = Some((idx, Rc::new(Pic::new(64, 64 * 12, data))));
                }
            }
            attack = ui.attack.as_ref().map(|(_, pic)| Rc::clone(pic));
        }
        let strat_desc = strat_sel.and_then(|i| v.strats.get(i)).map(|s| wrap(&self.imsg_text(150 + s.0 as usize), RIGHT.2 - 20)).unwrap_or_default();
        let icons: Vec<Option<Rc<Pic>>> = [v.off.weapon.map(|w| w.0), v.off.armor.map(|a| a.0), v.off.acc].iter().map(|id| id.and_then(|i| self.icons.item_big(&items, i, &pal))).collect();
        // 武力·智力·统率·敏捷·运气以武将当前基础值（已计果实）的 2 倍显示（原作 FUN_0040743a 参数 1 — 武将信息 FUN_0045e697）
        let ps = v.off.base;
        let mv = jobs.get(v.off.job as usize * 27).copied().unwrap_or(0) as i32 + v.off.equip_bonus(&items, 7) as i32;
        // 悬停（仅视觉，不改业务；最上层说明/物品信息弹窗打开时底层不高亮）
        let inp = self.input.clone();
        let overlay = item.is_some() || hint;
        let hover_m = if overlay { None } else { super::ui::hover_mouse(&inp) };
        let hc = crate::palette::nearest(&pal, [126, 142, 157]);
        let hover_tab = hover_m.and_then(|m| TABS.iter().find(|t| inside(m, (t.2, t.3, t.4, TAB_H))).map(|t| t.0));
        let hover_prev = hover_m.is_some_and(|m| inside(m, PREV_BTN));
        let hover_next = hover_m.is_some_and(|m| inside(m, NEXT_BTN));
        let hover_close = hover_m.is_some_and(|m| inside(m, CLOSE_BTN));
        let gear_exists = |s: usize| match s {
            0 => v.off.weapon.is_some(),
            1 => v.off.armor.is_some(),
            _ => v.off.acc.is_some(),
        };
        let hover_gear = if tab == 1 { hover_m.and_then(|m| GEAR.iter().position(|&r| inside(m, r)).filter(|&s| gear_exists(s))) } else { None };
        let hover_strat = if tab == 2 {
            hover_m.and_then(|m| {
                if !inside(m, RIGHT) {
                    return None;
                }
                let k = ((m.1 - RIGHT.1 - 8) / STRAT_ROW_H).max(0) as usize;
                if k < STRAT_ROWS {
                    let i = strat_top + k;
                    (i < v.strats.len()).then_some(i)
                } else {
                    None
                }
            })
        } else {
            None
        };
        let Some(f) = self.font.as_ref() else { return };
        let scr = &mut self.screen;
        let (x0, y0, w, h) = WIN;
        frame_box(scr, x0, y0, w, h);
        scr.fill(x0 + 2, y0 + 2, w - 4, 20, navy);
        draw_text(scr, f, x0 + 10, y0 + 4, "武将情报", white);
        // 头像·姓名·所属
        if let Some(fp) = &face {
            scr.blit(fp, LEFT, y0 + 30, None);
        }
        draw_text(scr, f, LEFT + 72, y0 + 34, &v.name, NAME);
        draw_text(scr, f, LEFT + 72, y0 + 56, v.belong, TEXT);
        let bar = |scr: &mut super::screen::Screen, x: i32, y: i32, w: i32, right_x: i32, cur: i32, max: i32, col: u8, label: &str| {
            scr.fill(x, y, w, 12, gray);
            rect(scr, x - 1, y - 1, w + 2, 14, dark);
            scr.fill(x, y, (w * cur.clamp(0, max.max(1)) / max.max(1)).min(w), 12, col);
            if !label.is_empty() {
                draw_text(scr, f, right_x - text_w(label), y - 2, label, TEXT);
            }
        };
        // 部队属性
        let by = y0 + 120;
        etched(scr, LEFT, by, 226, 64, white, dark);
        scr.fill(LEFT + 8, by - 8, 72, 16, gray);
        draw_text(scr, f, LEFT + 10, by - 8, "部队属性", TEXT);
        draw_text(scr, f, LEFT + 10, by + 12, &job_name, TEXT);
        draw_text(scr, f, LEFT + 10, by + 36, &format!("Lv{:2}", v.off.level), TEXT);
        draw_text(scr, f, LEFT + 52, by + 36, "Exp", TEXT);
        let exp_max = v.off.level >= 50 || v.off.exp == 0xFF;
        let exp_txt = if exp_max { "MAX".to_string() } else { format!("{}", v.off.exp) };
        bar(scr, LEFT + 84, by + 38, 96, LEFT + 216, if exp_max { 100 } else { v.off.exp as i32 }, 100, purple, &exp_txt);
        // 状态
        let sy = by + 80;
        etched(scr, LEFT, sy, 226, 196, white, dark);
        scr.fill(LEFT + 8, sy - 8, 40, 16, gray);
        draw_text(scr, f, LEFT + 10, sy - 8, "状态", TEXT);
        draw_text(scr, f, LEFT + 10, sy + 12, "HP", TEXT);
        bar(scr, LEFT + 36, sy + 14, 116, LEFT + 216, v.hp.0, v.hp.1, green, &format!("{}/{}", v.hp.0, v.hp.1));
        draw_text(scr, f, LEFT + 10, sy + 36, "MP", TEXT);
        bar(scr, LEFT + 36, sy + 38, 116, LEFT + 216, v.mp.0, v.mp.1, yellow, &format!("{}/{}", v.mp.0, v.mp.1));
        let mut st: Vec<String> = [(status::POISON, "中毒"), (status::CONFUSE, "混乱"), (status::PARALYZE, "束缚"), (status::SEAL, "封策")]
            .iter()
            .filter(|(b, _)| v.status & b != 0)
            .map(|(_, n)| n.to_string())
            .collect();
        for (k, n) in ["攻击", "防御", "精神", "爆发", "士气", "移动"].iter().enumerate() {
            match v.state[k] {
                0..=2 => st.push(format!("{n}↓")),
                3 => {}
                _ => st.push(format!("{n}↑")),
            }
        }
        if st.is_empty() {
            st.push("正常".into());
        }
        for (i, l) in wrap(&st.join(" "), 200).iter().enumerate().take(6) {
            draw_text(scr, f, LEFT + 10, sy + 64 + i as i32 * 20, l, if l == "正常" { TEXT } else { red });
        }
        // 标签
        for &(t, label, tx, ty, tw) in &TABS {
            let on = t == tab;
            scr.fill(tx, ty, tw, TAB_H, if on { white } else { gray });
            rect(scr, tx, ty, tw, TAB_H, dark);
            if hover_tab == Some(t) && !on {
                super::ui::hover_frame(scr, tx + 1, ty + 1, tw - 2, TAB_H - 2, hc);
            }
            draw_text(scr, f, tx + (tw - text_w(label)) / 2, ty + 5, label, if on { NAME } else { TEXT });
        }
        let (rx, ry, rw, rh) = RIGHT;
        etched(scr, rx, ry, rw, rh, white, dark);
        match tab {
            // 能力：武力·智力·统率·敏捷·运气 / 攻击力·精神力·防御力·爆发力·士气 / 移动力
            0 => {
                for (i, (label, val)) in [("武力", ps[0]), ("智力", ps[2]), ("统率", ps[1]), ("敏捷", ps[3]), ("运气", ps[4])].map(|(l, v)| (l, v as u32 * 2)).into_iter().enumerate() {
                    let (x, y) = (rx + 12 + (i % 3) as i32 * 96, ry + 12 + (i / 3) as i32 * 22);
                    draw_text(scr, f, x, y, label, TEXT);
                    draw_text(scr, f, x + 40, y, &format!("{val:3}"), TEXT);
                }
                for (i, (label, k)) in [("攻击力", 0u8), ("精神力", 2), ("防御力", 1), ("爆发力", 3), ("士气", 4)].into_iter().enumerate() {
                    let y = ry + 70 + i as i32 * 30;
                    let val = v.off.value(&items, k) as i32;
                    let mark = match v.state[k as usize] {
                        0..=2 => "↓",
                        3 => "",
                        _ => "↑",
                    };
                    draw_text(scr, f, rx + 12, y, &format!("{label}{mark}"), TEXT);
                    bar(scr, rx + 84, y + 2, 164, rx + 288, val, 400, purple, &format!("{val}"));
                }
                let mark = match v.state[5] {
                    0..=2 => " (-1)",
                    3 => "",
                    _ => " (+2)",
                };
                draw_text(scr, f, rx + 12, ry + 228, &format!("移动力  {mv}{mark}"), TEXT);
            }
            // 装备：武器·防具（Lv·Exp·效果），辅助（效果）。点击显示物品信息
            1 => {
                for (s, &(gx, gy, gw, gh)) in GEAR.iter().enumerate() {
                    rect(scr, gx, gy, gw, gh, gray);
                    if hover_gear == Some(s) {
                        super::ui::hover_frame(scr, gx + 1, gy + 1, gw - 2, gh - 2, hc);
                    }
                    if gear_sel == s {
                        super::ui::hover_frame(scr, gx + 1, gy + 1, gw - 2, gh - 2, hc);
                    }
                    let label = ["武器", "防具", "辅助"][s];
                    let g = match s {
                        0 => v.off.weapon,
                        1 => v.off.armor,
                        _ => v.off.acc.map(|a| (a, 1)),
                    };
                    let Some((id, lv)) = g else {
                        draw_text(scr, f, gx + 8, gy + 6, &format!("{label}：无"), TEXT);
                        continue;
                    };
                    draw_text(scr, f, gx + 8, gy + 6, &format!("{label}: {}", item_name(&items, id)), TEXT);
                    if let Some(ic) = &icons[s] {
                        scr.blit(ic, gx + 8, gy + 28, Some(0));
                    }
                    if s < 2 {
                        let cap = Officer::gear_max(&items, id);
                        draw_text(scr, f, gx + 52, gy + 28, &format!("Lv {lv}"), TEXT);
                        draw_text(scr, f, gx + 52, gy + 48, "Exp", TEXT);
                        let full = lv >= cap || v.off.gear_exp[s] == 0xFF;
                        let gtxt = if full { "MAX".to_string() } else { format!("{}", v.off.gear_exp[s]) };
                        bar(scr, gx + 84, gy + 50, 144, gx + 268, if full { 100 } else { v.off.gear_exp[s] as i32 }, 100, purple, &gtxt);
                        draw_text(scr, f, gx + 8, gy + 74, &effect_text(&items, id, lv), TEXT);
                    } else {
                        draw_text(scr, f, gx + 52, gy + 34, &effect_text(&items, id, lv), TEXT);
                    }
                }
                draw_text(scr, f, rx + 8, ry + rh - 22, "点击道具可查看道具信息", dark);
            }
            // 策略：名称·MP，点击显示说明
            2 => {
                if v.strats.is_empty() {
                    draw_text(scr, f, rx + 12, ry + 12, "没有可使用的策略", TEXT);
                }
                for (k, (_, name, mp)) in v.strats.iter().enumerate().skip(strat_top).take(STRAT_ROWS) {
                    let y = ry + 8 + (k - strat_top) as i32 * STRAT_ROW_H;
                    if strat_sel == Some(k) {
                        scr.fill(rx + 4, y - 2, rw - 8, STRAT_ROW_H, white);
                    } else if hover_strat == Some(k) {
                        super::ui::hover_frame(scr, rx + 4, y - 2, rw - 8, STRAT_ROW_H, hc);
                    }
                    draw_text(scr, f, rx + 12, y, name, TEXT);
                    let t = format!("MP {mp:2}");
                    draw_text(scr, f, rx + rw - 16 - text_w(&t), y, &t, TEXT);
                }
                let dy = ry + 8 + STRAT_ROWS as i32 * STRAT_ROW_H + 4;
                if v.strats.len() > STRAT_ROWS {
                    draw_text(scr, f, rx + rw - 120, dy - 2, "▼ 下一页", dark);
                }
                rect(scr, rx + 4, dy + 16, rw - 8, rh - (dy - ry) - 20, gray);
                if strat_desc.is_empty() {
                    draw_text(scr, f, rx + 12, dy + 22, "点击策略可查看说明", dark);
                }
                for (i, l) in strat_desc.iter().enumerate().take(5) {
                    draw_text(scr, f, rx + 10, dy + 22 + i as i32 * 18, l, TEXT);
                }
            }
            4 => {
                let start = job as usize * 27;
                if let Some(row) = jobs.get(start..start + 27) {
                    let frame = 8 + ((self.tick / 8) % 4) as u8;
                    draw_unit_traits(scr, f, job, row, &v.off.base, &job_name, &unit_note, attack.as_deref(), frame as i32);
                }
            }
            _ => {
                for (i, l) in bio.iter().enumerate().take(14) {
                    draw_text(scr, f, rx + 10, ry + 10 + i as i32 * 20, l, TEXT);
                }
            }
        }
        // 按钮
        for (b, label, hov) in [(PREV_BTN, "上一位武将", hover_prev), (NEXT_BTN, "下一位武将", hover_next), (CLOSE_BTN, "关闭", hover_close)] {
            frame_box(scr, b.0, b.1, b.2, b.3);
            if hov {
                super::ui::hover_frame(scr, b.0 + 1, b.1 + 1, b.2 - 2, b.3 - 2, nearest(&pal, [159, 163, 168]));
            }
            draw_text(scr, f, b.0 + (b.2 - text_w(label)) / 2, b.1 + 5, label, TEXT);
        }
        if let Some((id, lv, exp)) = item {
            self.draw_item_info(id, lv, exp);
        }
        if hint {
            let scr = &mut self.screen;
            let Some(f) = self.font.as_ref() else { return };
            let (hx, hy, hw, hh) = (100, 160, 440, 140);
            frame_box(scr, hx, hy, hw, hh);
            scr.fill(hx + 2, hy + 2, hw - 4, 20, navy);
            draw_text(scr, f, hx + 10, hy + 4, "说明", white);
            for (i, l) in ["可通过上方标签查看能力·装备·策略·武将列传·", "部队特性。", "在装备标签点击道具可查看道具信息，", "在策略标签点击策略可查看说明。", "（点击任意处关闭此说明）"].iter().enumerate() {
                draw_text(scr, f, hx + 14, hy + 30 + i as i32 * 21, l, TEXT);
            }
        }
    }
}

/// 高清模式沿用游戏的文字层，低分辨率模式使用原生字模。
fn trait_text(scr: &mut Screen, f: &Font, x: i32, y: i32, text: &str, color: u8) {
    if scr.hires {
        let mask = super::duel::Mask {
            w: text_w(text) * 3 / 4,
            h: 14,
            px: Vec::new(),
            text: text.to_owned(),
            size: 13,
        };
        scr.big_text(&mask, x, y, &[(0, color)]);
    } else {
        draw_text(scr, f, x, y, text, color);
    }
}

fn range_grid(scr: &mut Screen, x: i32, y: i32, cells: &[(i32, i32)]) {
    let [line, empty, blue, red] = [
        [176, 176, 176], [64, 64, 68], [32, 80, 176], [192, 48, 32],
    ].map(|rgb| nearest(&scr.pal, rgb));
    scr.fill(x, y, 81, 81, line);
    for dy in -3..=3 {
        for dx in -3..=3 {
            let color = if cells.contains(&(dx, dy)) {
                red
            } else if (dx, dy) == (0, 0) {
                blue
            } else {
                empty
            };
            scr.fill(x + 1 + (dx + 3) * 11, y + 1 + (dy + 3) * 11, 10, 10, color);
        }
    }
}

fn draw_unit_traits(
    scr: &mut Screen, f: &Font, job: u8, row: &[u8], base: &[u8], name: &str, note: &str,
    attack: Option<&Pic>, frame: i32,
) {
    let (x, y, _, _) = RIGHT;
    let compact = scr.hires;
    let width = |s: &str| if compact { text_w(s) * 3 / 4 } else { text_w(s) };
    let gray = nearest(&scr.pal, [144, 144, 144]);
    scr.fill(x + 102, y + 10, 1, 292, gray);
    draw_text(scr, f, x + 54 - text_w(name) / 2, y + 12, name, NAME);
    let level = if job < 0x27 { format!("{}/3", job % 3 + 1) } else { "1/1".into() };
    let level = format!("兵种等级 {level}");
    trait_text(scr, f, x + 54 - width(&level) / 2, y + 36, &level, TEXT);
    if let Some(pic) = attack {
        scr.blit_rect(pic, 0, frame * 64, 64, 64, x + 22, y + 60, Some(0));
    }
    // 能力成长 = (兵种成长 + 初始能力档) / 2（原作 FUN_00407758）；与兵种成长不同时以红字显示提档/降档
    let grades = ["X", "C", "B", "A", "S"];
    let changed = nearest(&scr.pal, [192, 0, 0]);
    for (i, label) in ["攻击", "防御", "精神", "爆发", "士气", "移动"].iter().enumerate() {
        let (value, color) = if i == 5 {
            (row[0].to_string(), TEXT)
        } else {
            let class_grade = row[i + 2].min(4) as u16;
            let ability_grade = Officer::base_grade(base.get(i).copied().unwrap_or(0));
            let actual = ((class_grade + ability_grade) >> 1).min(4);
            if actual == class_grade {
                (grades[class_grade as usize].to_string(), TEXT)
            } else {
                let arrow = if actual < class_grade { "↓" } else { "↑" };
                (format!("{}{}{}", grades[class_grade as usize], arrow, grades[actual as usize]), changed)
            }
        };
        let top = y + 142 + i as i32 * 26;
        draw_text(scr, f, x + 14, top, label, TEXT);
        draw_text(scr, f, x + 76 - text_w(&value) / 2, top, &value, color);
    }

    let left = x + 112;
    let splash = match job {
        0x10 | 0x11 => 1,
        0x2B => 4,
        _ => 0,
    };
    let ranges = [
        ("攻击范围", Battle::range_offsets(row[1])),
        ("影响范围", Battle::area_cells(splash, (0, 0), (-1, 0))),
    ];
    for (i, (label, cells)) in ranges.iter().enumerate() {
        let gx = left + i as i32 * 96;
        trait_text(scr, f, gx + (81 - width(label)) / 2, y + 11, label, NAME);
        range_grid(scr, gx, y + 31, cells);
    }

    let kinds = ["剑", "枪", "弓", "棍", "炮车", "扇", "宝剑", "铠甲", "衣服"];
    let allowed = |start: usize, end: usize| {
        kinds[start..end].iter().enumerate()
            .filter(|(i, _)| {
                let offset = 9 + (start + i) * 2;
                row[offset] != 0 || row[offset + 1] != 0
            })
            .map(|(_, name)| *name)
            .collect::<Vec<_>>()
            .join("、")
    };
    let weapon = format!("武器：{}", allowed(0, 7));
    let armor = format!("护具：{}", allowed(7, 9));
    let counter = match job_group(job) {
        1 => "被骑兵克 · 克弓兵、弓骑兵",
        2 | 4 => "被步兵克 · 克骑兵",
        5 => "克骑兵",
        _ => "",
    };
    scr.fill(left, y + 123, 178, 1, gray);
    let mut top = y + 134;
    if width(&weapon) <= 90 && width(&armor) <= 86 {
        trait_text(scr, f, left, top, &weapon, TEXT);
        trait_text(scr, f, left + 92, top, &armor, TEXT);
        top += 25;
    } else {
        for line in wrap(&format!("{weapon} {armor}"), if compact { 236 } else { 178 }) {
            trait_text(scr, f, left, top, &line, TEXT);
            top += 18;
        }
    }
    if !counter.is_empty() {
        if width(counter) <= 178 {
            trait_text(scr, f, left, top, counter, TEXT);
            top += 25;
        } else {
            for line in counter.split(" · ") {
                trait_text(scr, f, left, top, line, TEXT);
                top += 18;
            }
        }
    }
    scr.fill(left, top, 178, 1, gray);
    top += 10;
    let note = note.replace('１', "1").replace('２', "2").replace('３', "3");
    let lines = wrap(&note, if compact { 236 } else { 178 });
    let spacing = ((y + 302 - top) / lines.len().max(1) as i32).clamp(16, 20);
    for line in lines {
        if top + 16 > y + 306 {
            break;
        }
        trait_text(scr, f, left, top, &line, TEXT);
        top += spacing;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::assets::DirAssets;

    #[test]
    fn every_tab_switches_once_even_with_hint_or_item_open() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let mut e = Engine::new(DirAssets::new(path));
        assert!(e.load_base());
        e.open_info(vec![Who::Person(0)], 0);
        for &(tab, _, x, y, _) in TABS.iter().cycle().take(20) {
            let pos = Some((x + 8, y + 8));
            e.set_input(key::DRAG, pos, true);
            e.update_info();
            e.set_input(0, pos, false);
            e.set_pointer_events(true, false);
            e.update_info();
            let ui = e.info_ui.as_mut().unwrap();
            assert_eq!(ui.tab, tab);
            assert!(!ui.hint && ui.item.is_none());
            if tab == 1 { ui.item = Some((0, 1, None)); }
        }
        e.info_ui.as_mut().unwrap().item = Some((0, 1, None));
        e.set_input(0, Some((CLOSE_BTN.0 + 4, CLOSE_BTN.1 + 4)), false);
        e.set_pointer_events(true, false);
        e.update_info();
        assert!(e.info_ui.as_ref().unwrap().item.is_none());
    }
}
