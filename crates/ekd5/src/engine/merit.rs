//! 功勋模式：战后共享功勋池、本阵手动分配、完全重算触发后的辅助显示。
//! 默认关闭（Engine.merit_mode）；关闭时不会调用这里的奖励与重算入口。

use super::assets::Assets;
use super::battle::Side;
use super::screen::Screen;
use super::story::{draw_text, frame_box, TEXT};
use super::ui::{self, hover_frame};
use super::{key, Engine, Scene, Sound};
use crate::font::Font;
use crate::officer::Officer;
use crate::palette::nearest;
use std::collections::BTreeMap;

pub const VICTORY_BASE: u32 = 100;
pub const PER_SURVIVOR: u32 = 50;
pub const PER_ENEMY_UNIT: u32 = 5;
pub const PER_ENEMY_NAMED: u32 = 10;

/// 从内部基础值 x 升到 x+1（面板 +2）的功勋费用。沿用 star175 引擎的经典公式。
pub fn point_cost(x: u8) -> u32 {
    if x < 40 { 100 } else { 100 + 40 * (x as u32 + 1 - 40) }
}

/// 从内部基础值 base 连续提升 points 点的费用（不越过上限 50）。
pub fn cost_for_points(base: u8, points: u8) -> u32 {
    let mut cost = 0;
    let end = (base as u32 + points as u32).min(50);
    for x in base as u32..end {
        cost += point_cost(x as u8);
    }
    cost
}

/// 下一个能力档位（C<25 / B<35 / A<45 / S）。
pub fn next_tier(base: u8) -> Option<u8> {
    [25u8, 35, 45].into_iter().find(|&t| t > base)
}

fn growth_grade(jobs: &[u8], job: u8, stat: usize, base: u8) -> u16 {
    let j = jobs.get(job as usize * 27 + 2 + stat).copied().unwrap_or(0) as u16;
    ((j + Officer::base_grade(base)) >> 1).min(4)
}

fn grade_letter(g: u16) -> &'static str {
    ["-", "C", "B", "A", "S"].get(g as usize).copied().unwrap_or("-")
}

/// 一次战斗结束后发放功勋的流水（仅显示 / 日志，不参与扣费）。
#[derive(Clone, Debug)]
pub struct MeritAward {
    pub stage: u32,
    pub base: u32,
    pub survivors: u32,
    pub enemy_units: u32,
    pub enemy_named: u32,
    pub total: u32,
    pub pool_after: u32,
}

#[derive(Clone, Debug, Default)]
pub struct MeritUi {
    /// 当前选中的 roster 下标
    pub sel: usize,
    /// 当前选中的能力行 0..5
    pub row: usize,
    /// 人物 -> 尚未提交的加点（内部能力点）
    pub pending: BTreeMap<usize, [u8; 5]>,
    /// 重置本武将已按一次，等待第二次确认
    pub reset_arm: bool,
}

#[derive(Clone, Copy)]
enum AddMode {
    One,
    Five,
    NextTier,
    Max,
}

const WIN: (i32, i32, i32, i32) = (40, 14, 560, 456);
const LIST_X: i32 = 52;
const LIST_Y: i32 = 62;
const COL_W: i32 = 92;
const LIST_ROWS: usize = 13;
const PAGE_SIZE: usize = LIST_ROWS * 2;
const PAGE_BTN: [(i32, i32, i32, i32); 2] = [(52, 390, 56, 26), (176, 390, 56, 26)];
const LIST_H: i32 = 24;
const RX: i32 = 246;
const RW: i32 = 344;
const STAT_Y: i32 = 84;
const STAT_H: i32 = 31;
const ACTION_Y: i32 = 266;
const ACTION_H: i32 = 28;
const BOTTOM_Y: i32 = 424;
const BOTTOM_H: i32 = 28;
const RESET_BTN: (i32, i32, i32, i32) = (RX + 96, BOTTOM_Y, 132, BOTTOM_H);
const APPLY_BTN: (i32, i32, i32, i32) = (RX, BOTTOM_Y, 88, BOTTOM_H);
const CLOSE_BTN: (i32, i32, i32, i32) = (RX + 236, BOTTOM_Y, 88, BOTTOM_H);
const ACTION_BTNS: [(i32, i32, i32, i32); 4] = [
    (RX, ACTION_Y, 72, ACTION_H),
    (RX + 78, ACTION_Y, 72, ACTION_H),
    (RX + 156, ACTION_Y, 96, ACTION_H),
    (RX + 258, ACTION_Y, 76, ACTION_H),
];
const STAT_LABELS: [&str; 5] = ["武力", "统率", "智力", "敏捷", "运气"];

fn inside((x, y): (i32, i32), (rx, ry, rw, rh): (i32, i32, i32, i32)) -> bool {
    x >= rx && x < rx + rw && y >= ry && y < ry + rh
}

fn text_w(s: &str) -> i32 {
    s.chars().map(|c| if c.is_ascii() { 8 } else { 16 }).sum()
}

struct StatRowView {
    label: &'static str,
    cur_panel: i32,
    preview_panel: i32,
    cur_grade: &'static str,
    preview_grade: &'static str,
    pending: u8,
    preview_base: u8,
    next_cost: Option<u32>,
}

fn draw_button(scr: &mut Screen, f: &Font, r: (i32, i32, i32, i32), label: &str, enabled: bool, hover: bool, hc: u8) {
    frame_box(scr, r.0, r.1, r.2, r.3);
    if hover && enabled {
        hover_frame(scr, r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2, hc);
    }
    let c = if enabled { TEXT } else { 27 };
    draw_text(scr, f, r.0 + (r.2 - text_w(label)) / 2, r.1 + (r.3 - 16) / 2, label, c);
}

impl<A: Assets> Engine<A> {
    /// 当前尚未提交加点占用的功勋。
    fn merit_pending_cost(&self, ui: &MeritUi) -> u32 {
        let mut total = 0u32;
        for (&p, pts) in &ui.pending {
            if let Some(o) = self.officers.get(&p) {
                for i in 0..5 {
                    total = total.saturating_add(cost_for_points(o.base[i], pts[i]));
                }
            }
        }
        total
    }

    fn merit_available(&self, ui: &MeritUi) -> u32 {
        self.merit_pool.saturating_sub(self.merit_pending_cost(ui))
    }

    /// 打开功勋分配窗口（仅本阵菜单调用；功勋模式关闭时不打开）。
    pub fn open_merit(&mut self) {
        if !self.merit_mode {
            return;
        }
        self.merit_ui = Some(MeritUi::default());
        self.sounds.push(Sound::Effect("SE00.WAV".into()));
    }

    fn merit_add(&mut self, ui: &mut MeritUi, stat: usize, mode: AddMode) {
        let Some(&person) = self.roster.get(ui.sel) else { return };
        let Some(o) = self.officers.get(&person) else { return };
        let pending = ui.pending.get(&person).copied().unwrap_or([0; 5]);
        let start = (o.base[stat] as u16 + pending[stat] as u16).min(50) as u8;
        if start >= 50 {
            return;
        }
        let remaining = 50 - start;
        let want = match mode {
            AddMode::One => 1,
            AddMode::Five => 5,
            AddMode::NextTier => next_tier(start).map_or(0, |t| t - start),
            AddMode::Max => remaining,
        }
        .min(remaining);
        if want == 0 {
            return;
        }
        let avail = self.merit_available(ui);
        let mut take = want;
        if matches!(mode, AddMode::Max) {
            while take > 0 && cost_for_points(start, take) > avail {
                take -= 1;
            }
        } else if cost_for_points(start, take) > avail {
            take = 0;
        }
        if take == 0 {
            return;
        }
        let entry = ui.pending.entry(person).or_insert([0; 5]);
        entry[stat] = entry[stat].saturating_add(take);
        ui.reset_arm = false;
        self.sounds.push(Sound::Effect("SE02.WAV".into()));
    }

    /// 提交全部待分配加点（原子操作：校验、扣池、改 base、记录并完全重算）。
    fn merit_commit(&mut self, ui: &mut MeritUi) {
        let jobs = self.jobs.clone();
        let mut updates: Vec<(usize, [u8; 5], u32)> = Vec::new();
        let mut total = 0u32;
        for (&person, pts) in &ui.pending {
            let Some(o) = self.officers.get(&person) else { return };
            if !self.roster.contains(&person) {
                return;
            }
            let mut cost = 0u32;
            for i in 0..5 {
                if o.base[i] as u16 + pts[i] as u16 > 50 {
                    return;
                }
                cost = cost.saturating_add(cost_for_points(o.base[i], pts[i]));
            }
            if pts.iter().any(|&p| p > 0) {
                updates.push((person, *pts, cost));
                total = total.saturating_add(cost);
            }
        }
        if updates.is_empty() || total > self.merit_pool {
            return;
        }
        for (person, pts, cost) in &updates {
            if let Some(o) = self.officers.get_mut(person) {
                for i in 0..5 {
                    if pts[i] > 0 {
                        o.base[i] = o.base[i].saturating_add(pts[i]);
                        o.merit_alloc[i] = o.merit_alloc[i].saturating_add(pts[i]);
                    }
                }
                o.merit_spent = o.merit_spent.saturating_add(*cost);
                o.recalc_full(&jobs);
            }
        }
        self.merit_pool -= total;
        ui.pending.clear();
        ui.reset_arm = false;
        self.log.push(format!("功勋分配 -{total}（余 {}）", self.merit_pool));
        self.sounds.push(Sound::Effect("SE02.WAV".into()));
    }

    /// 重置当前武将的已投入功勋：base 减回、按实际花费返还、完全重算。
    fn merit_reset(&mut self, ui: &mut MeritUi) {
        let Some(&person) = self.roster.get(ui.sel) else { return };
        let jobs = self.jobs.clone();
        let mut refund = 0u32;
        if let Some(o) = self.officers.get_mut(&person) {
            if o.merit_spent == 0 && o.merit_alloc.iter().all(|&x| x == 0) {
                ui.reset_arm = false;
                return;
            }
            refund = o.merit_spent;
            for i in 0..5 {
                o.base[i] = o.base[i].saturating_sub(o.merit_alloc[i]);
                o.merit_alloc[i] = 0;
            }
            o.merit_spent = 0;
            o.recalc_full(&jobs);
        }
        self.merit_pool = self.merit_pool.saturating_add(refund);
        ui.pending.remove(&person);
        ui.reset_arm = false;
        self.log.push(format!("功勋重置 +{refund}（余 {}）", self.merit_pool));
        self.sounds.push(Sound::Effect("SE02.WAV".into()));
    }

    /// 本阵“功勋分配”窗口输入。返回后仍在本阵；未提交加点离开时直接放弃。
    pub fn update_merit(&mut self) {
        let Some(mut ui) = self.merit_ui.take() else { return };
        if !self.merit_mode || self.roster.is_empty() {
            return;
        }
        ui.sel = ui.sel.min(self.roster.len() - 1);
        let inp = self.input.clone();
        if inp.pressed & key::CANCEL != 0 || (inp.cancel && inp.mouse.is_none()) {
            self.sounds.push(Sound::Effect("SE01.WAV".into()));
            return;
        }
        if inp.pressed & key::DOWN != 0 {
            ui.row = (ui.row + 1) % 5;
            ui.reset_arm = false;
        }
        if inp.pressed & key::UP != 0 {
            ui.row = (ui.row + 4) % 5;
            ui.reset_arm = false;
        }
        if inp.pressed & key::RIGHT != 0 {
            ui.sel = (ui.sel + 1) % self.roster.len();
            ui.reset_arm = false;
        }
        if inp.pressed & key::LEFT != 0 {
            ui.sel = (ui.sel + self.roster.len() - 1) % self.roster.len();
            ui.reset_arm = false;
        }
        let start = ui.sel / PAGE_SIZE * PAGE_SIZE;
        if inp.pressed & key::PAGEUP != 0 {
            ui.sel = start.saturating_sub(PAGE_SIZE);
            ui.reset_arm = false;
        }
        if inp.pressed & key::PAGEDOWN != 0 && start + PAGE_SIZE < self.roster.len() {
            ui.sel = start + PAGE_SIZE;
            ui.reset_arm = false;
        }
        // 键盘确定键 = 当前能力 +1；鼠标/触摸点击走下方按钮
        if inp.pressed & key::DECIDE != 0 && !inp.tap && !inp.click {
            let row = ui.row;
            self.merit_add(&mut ui, row, AddMode::One);
            self.merit_ui = Some(ui);
            return;
        }
        if inp.tap {
            if let Some((mx, my)) = inp.mouse {
                let mut add: Option<AddMode> = None;
                let mut commit = false;
                let mut reset = false;
                let mut close = false;
                if !inside((mx, my), WIN) {
                    close = true;
                } else if my >= LIST_Y && my < LIST_Y + (LIST_ROWS as i32) * LIST_H && mx >= LIST_X && mx < LIST_X + COL_W * 2 {
                    let row = ((my - LIST_Y) / LIST_H) as usize;
                    let col = usize::from(mx >= LIST_X + COL_W);
                    let k = start + col * LIST_ROWS + row;
                    if k < self.roster.len() {
                        ui.sel = k;
                        ui.reset_arm = false;
                    }
                } else if self.roster.len() > PAGE_SIZE && inside((mx, my), PAGE_BTN[0]) {
                    ui.sel = start.saturating_sub(PAGE_SIZE);
                    ui.reset_arm = false;
                } else if inside((mx, my), PAGE_BTN[1]) && start + PAGE_SIZE < self.roster.len() {
                    ui.sel = start + PAGE_SIZE;
                    ui.reset_arm = false;
                } else if mx >= RX && mx < RX + RW && my >= STAT_Y && my < STAT_Y + 5 * STAT_H {
                    ui.row = ((my - STAT_Y) / STAT_H).clamp(0, 4) as usize;
                    ui.reset_arm = false;
                } else if ACTION_BTNS.iter().any(|&r| inside((mx, my), r)) {
                    add = Some(if inside((mx, my), ACTION_BTNS[0]) {
                        AddMode::One
                    } else if inside((mx, my), ACTION_BTNS[1]) {
                        AddMode::Five
                    } else if inside((mx, my), ACTION_BTNS[2]) {
                        AddMode::NextTier
                    } else {
                        AddMode::Max
                    });
                } else if inside((mx, my), APPLY_BTN) {
                    commit = true;
                } else if inside((mx, my), RESET_BTN) {
                    reset = true;
                } else if inside((mx, my), CLOSE_BTN) {
                    close = true;
                }
                if let Some(mode) = add {
                    let row = ui.row;
                    self.merit_add(&mut ui, row, mode);
                }
                if reset {
                    let Some(&person) = self.roster.get(ui.sel) else {
                        self.merit_ui = Some(ui);
                        return;
                    };
                    let can = self.officers.get(&person).is_some_and(|o| o.merit_spent > 0 || o.merit_alloc.iter().any(|&x| x > 0));
                    if can {
                        if ui.reset_arm {
                            self.merit_reset(&mut ui);
                        } else {
                            ui.reset_arm = true;
                            self.sounds.push(Sound::Effect("SE00.WAV".into()));
                        }
                    }
                }
                if commit {
                    self.merit_commit(&mut ui);
                }
                if close {
                    self.sounds.push(Sound::Effect("SE01.WAV".into()));
                    return;
                }
            }
        }
        self.merit_ui = Some(ui);
    }

    /// 战斗胜利后的功勋发放：只在功勋模式、同一 stage 未领取时执行；返回流水用于显示。
    pub fn award_merit_for_battle(&mut self) -> Option<MeritAward> {
        if !self.merit_mode || self.stage % 2 == 0 || self.flag(1) || self.merit_claimed.contains(&self.stage) {
            return None;
        }
        let roster = self.roster.clone();
        let (survivors, enemy_units, enemy_named) = match &self.scene {
            Scene::Battle(b) => {
                if b.merit_withdrew || b.turn > b.turn_limit || b.limit_said || matches!(b.phase, super::battle::Phase::Over { won: false, .. })
                    || super::battle_lost(b)
                {
                    return None;
                }
                let survivors = b
                    .units
                    .iter()
                    .filter(|u| u.side == Side::Player && u.visible && u.hp > 0 && !u.gone && u.leave.is_none() && roster.contains(&u.person))
                    .count() as u32;
                let enemies = b.units.iter().filter(|u| u.side == Side::Enemy);
                let enemy_units = enemies.clone().count() as u32;
                let enemy_named = enemies.filter(|u| u.person <= 0xAD).count() as u32;
                (survivors, enemy_units, enemy_named)
            }
            _ => return None,
        };
        let total = VICTORY_BASE + survivors * PER_SURVIVOR + enemy_units * PER_ENEMY_UNIT + enemy_named * PER_ENEMY_NAMED;
        self.merit_pool = self.merit_pool.saturating_add(total);
        self.merit_claimed.push(self.stage);
        let award = MeritAward { stage: self.stage, base: VICTORY_BASE, survivors, enemy_units, enemy_named, total, pool_after: self.merit_pool };
        self.last_merit_award = Some(award.clone());
        self.log.push(format!("功勋 +{total}（存活 {survivors} / 敌编成 {enemy_units} / 敌将 {enemy_named}，余 {}）", self.merit_pool));
        Some(award)
    }

    pub fn render_merit(&mut self) {
        let Some(ui) = self.merit_ui.clone() else { return };
        let roster = &self.roster;
        if roster.is_empty() {
            return;
        }
        let sel = ui.sel.min(roster.len() - 1);
        let Some(person) = roster.get(sel).copied() else { return };
        let Some(o) = self.officers.get(&person).cloned() else { return };
        let start = sel / PAGE_SIZE * PAGE_SIZE;
        let names: Vec<String> = roster[start..]
            .iter().take(PAGE_SIZE)
            .map(|&p| self.persons.get(p).map(|x| x.name.chars().filter(|c| !c.is_ascii_digit()).collect()).unwrap_or_default())
            .collect();
        let jobs = self.jobs.clone();
        let job_name = self.job_names.get(o.job as usize).cloned().unwrap_or_default();
        let pending = ui.pending.get(&person).copied().unwrap_or([0; 5]);
        let pending_cost = self.merit_pending_cost(&ui);
        let available = self.merit_pool.saturating_sub(pending_cost);
        let last = self.last_merit_award.clone();
        let pal = self.screen.pal;
        let inp = self.input.clone();
        let hover_m = ui::hover_mouse(&inp);
        let mut rows: Vec<StatRowView> = Vec::new();
        for i in 0..5 {
            let cur_base = o.base[i].min(50);
            let preview_base = (cur_base as u16 + pending[i] as u16).min(50) as u8;
            let cur_grade = growth_grade(&jobs, o.job, i, cur_base);
            let preview_grade = growth_grade(&jobs, o.job, i, preview_base);
            rows.push(StatRowView {
                label: STAT_LABELS[i],
                cur_panel: cur_base as i32 * 2,
                preview_panel: preview_base as i32 * 2,
                cur_grade: grade_letter(cur_grade),
                preview_grade: grade_letter(preview_grade),
                pending: pending[i],
                preview_base,
                next_cost: (preview_base < 50).then(|| point_cost(preview_base)),
            });
        }
        let sel_row = ui.row.min(4);
        let view = &rows[sel_row];
        let remaining = 50u8.saturating_sub(view.preview_base);
        let one_ok = view.next_cost.is_some_and(|c| c <= available);
        let five_ok = remaining > 0 && cost_for_points(view.preview_base, remaining.min(5)) <= available;
        let next_ok = next_tier(view.preview_base).is_some_and(|t| cost_for_points(view.preview_base, t - view.preview_base) <= available);
        let max_ok = remaining > 0 && cost_for_points(view.preview_base, 1) <= available;
        let can_commit = pending_cost > 0 && pending_cost <= self.merit_pool;
        let can_reset = o.merit_spent > 0 || o.merit_alloc.iter().any(|&x| x > 0);
        let cost_text = match view.next_cost {
            Some(c) => format!("升 1 点（面板 +2）需 {c} 功勋"),
            None => "能力已达上限".to_string(),
        };
        let officer_text = format!("{}  Lv{}  {}", names.get(sel - start).cloned().unwrap_or_default(), o.level, job_name);
        let last_text = match &last {
            Some(a) => format!("上一战：+{}（存活 {} · 敌编成 {} · 敌将 {}）", a.total, a.survivors, a.enemy_units, a.enemy_named),
            None => "上一战：—".to_string(),
        };
        let Some(f) = self.font.as_ref() else { return };
        let [white, gray, dark, navy, green, yellow] = [[255, 255, 255], [192, 192, 192], [56, 56, 56], [0, 0, 128], [48, 192, 64], [224, 208, 48]].map(|c| nearest(&pal, c));
        let sel_bg = nearest(&pal, [72, 92, 112]);
        let hc = nearest(&pal, [159, 163, 168]);
        let scr = &mut self.screen;
        frame_box(scr, WIN.0, WIN.1, WIN.2, WIN.3);
        scr.fill(WIN.0 + 2, WIN.1 + 2, WIN.2 - 4, 22, navy);
        draw_text(scr, f, WIN.0 + 12, WIN.1 + 6, "功勋分配", white);
        let top = format!("共享池 {}  待分配 {}", self.merit_pool, pending_cost);
        draw_text(scr, f, WIN.0 + WIN.2 - 14 - text_w(&top), WIN.1 + 6, &top, white);
        draw_text(scr, f, WIN.0 + 12, WIN.1 + 26, &last_text, if last.is_some() { navy } else { TEXT });
        draw_text(scr, f, RX, LIST_Y, &officer_text, TEXT);
        // 左侧武将列表（两列，每列 13 行；原版可加入武将 ≤ 26）
        for (k, name) in names.iter().enumerate() {
            let col = k / LIST_ROWS;
            let row = k % LIST_ROWS;
            let x = LIST_X + col as i32 * COL_W;
            let y = LIST_Y + row as i32 * LIST_H;
            if start + k == sel {
                scr.fill(x - 2, y - 1, COL_W - 4, LIST_H - 1, sel_bg);
            }
            let c = if start + k == sel { white } else { TEXT };
            let label = if text_w(name) > COL_W - 4 { name.chars().take(5).collect() } else { name.clone() };
            draw_text(scr, f, x, y, &label, c);
        }
        if roster.len() > PAGE_SIZE {
            let page = start / PAGE_SIZE + 1;
            let pages = roster.len().div_ceil(PAGE_SIZE);
            draw_text(scr, f, 114, 395, &format!("{page}/{pages}"), TEXT);
            for (i, &rect) in PAGE_BTN.iter().enumerate() {
                let enabled = if i == 0 { page > 1 } else { page < pages };
                draw_button(scr, f, rect, ["上页", "下页"][i], enabled, hover_m.is_some_and(|m| inside(m, rect)), hc);
            }
        }
        scr.fill(RX - 12, LIST_Y, 1, 320, gray);
        // 能力行
        for (i, v) in rows.iter().enumerate() {
            let y = STAT_Y + i as i32 * STAT_H;
            let selected = i == sel_row;
            if selected {
                scr.fill(RX - 4, y - 2, RW + 8, STAT_H - 2, sel_bg);
            }
            let c = if selected { white } else { TEXT };
            draw_text(scr, f, RX + 6, y + 7, v.label, c);
            draw_text(scr, f, RX + 78, y + 7, &format!("{:>3}", v.cur_panel), c);
            draw_text(scr, f, RX + 112, y + 7, "→", c);
            draw_text(scr, f, RX + 132, y + 7, &format!("{:>3}", v.preview_panel), if selected { white } else { TEXT });
            let g = if v.cur_grade == v.preview_grade { v.cur_grade.to_string() } else { format!("{}→{}", v.cur_grade, v.preview_grade) };
            draw_text(scr, f, RX + 188, y + 7, &g, if selected { white } else { TEXT });
            if v.pending > 0 {
                draw_text(scr, f, RX + 292, y + 7, &format!("待+{}", v.pending), green);
            }
        }
        draw_text(scr, f, RX + 4, 244, &cost_text, TEXT);
        let labels = ["+1", "+5", "下一档", "最大可用"];
        let enabled = [one_ok, five_ok, next_ok, max_ok];
        for (i, &r) in ACTION_BTNS.iter().enumerate() {
            let hover = hover_m.is_some_and(|m| inside(m, r));
            draw_button(scr, f, r, labels[i], enabled[i], hover, hc);
        }
        draw_text(scr, f, RX + 4, 300, &format!("待分配 {} · 提交后余 {}", pending_cost, available), if can_commit { TEXT } else { dark });
        for (i, line) in ["点选武将和能力，用上方按钮加点；", "按[确定]提交，返回或点窗外将放弃本次加点。", "重置本武将返还其已投入的全部功勋。"].iter().enumerate() {
            draw_text(scr, f, RX + 4, 322 + i as i32 * 18, line, dark);
        }
        let reset_label = if ui.reset_arm { "再按确认重置" } else { "重置本武将" };
        draw_button(scr, f, APPLY_BTN, "确定", can_commit, hover_m.is_some_and(|m| inside(m, APPLY_BTN)), hc);
        draw_button(scr, f, RESET_BTN, reset_label, can_reset, hover_m.is_some_and(|m| inside(m, RESET_BTN)), hc);
        draw_button(scr, f, CLOSE_BTN, "返回", true, hover_m.is_some_and(|m| inside(m, CLOSE_BTN)), hc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_merit_cost_curve() {
        assert_eq!(point_cost(0), 100);
        assert_eq!(point_cost(39), 100);
        assert_eq!(point_cost(40), 140);
        assert_eq!(point_cost(45), 340);
        assert_eq!(point_cost(49), 500);
        assert_eq!(cost_for_points(40, 10), 3200);
        assert_eq!(cost_for_points(45, 5), 2100);
        assert_eq!(cost_for_points(0, 50), 7200);
        assert_eq!(cost_for_points(49, 5), 500, "越过后不再计费");
    }

    #[test]
    fn next_tier_skips_to_next_threshold() {
        assert_eq!(next_tier(0), Some(25));
        assert_eq!(next_tier(24), Some(25));
        assert_eq!(next_tier(25), Some(35));
        assert_eq!(next_tier(44), Some(45));
        assert_eq!(next_tier(45), None);
    }

    fn test_officer(person: usize) -> Officer {
        Officer {
            person,
            job: 0,
            level: 10,
            exp: 0,
            stats: [80; 5],
            base: [44; 5],
            max_hp: 200,
            max_mp: 100,
            weapon: None,
            armor: None,
            acc: None,
            gear_exp: [0; 2],
            test_999: false,
            merit_alloc: [0; 5],
            merit_spent: 0,
            raw_hp: 100,
            raw_mp: 30,
            trainer_exp: false,
        }
    }

    fn test_engine() -> Engine<super::super::assets::DirAssets> {
        use super::super::assets::DirAssets;
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        Engine::new(DirAssets::new(path))
    }

    fn test_jobs() -> Vec<u8> {
        let mut jobs = vec![0u8; 54];
        for i in 0..5 {
            jobs[2 + i] = 4;
            jobs[27 + 2 + i] = 4;
        }
        jobs[7] = 5;
        jobs[8] = 2;
        jobs[27 + 7] = 5;
        jobs[27 + 8] = 2;
        jobs
    }

    fn merit_engine_with_base(base: [u8; 5], pool: u32) -> Engine<super::super::assets::DirAssets> {
        let mut e = test_engine();
        e.merit_mode = true;
        e.jobs = std::rc::Rc::new(test_jobs());
        e.roster = vec![0];
        let mut o = test_officer(0);
        o.base = base;
        e.officers.insert(0, o);
        e.merit_pool = pool;
        e
    }

    #[test]
    fn title_new_game_uses_preference_and_clears_merit_state() {
        let mut e = test_engine();
        e.merit_mode = true;
        e.merit_pool = 777;
        e.merit_claimed = vec![1, 3];
        e.merit_default = true;
        e.scene = Scene::Title { pic: super::super::screen::Pic::new(1, 1, vec![0]), t: 11 };
        e.set_input(key::DECIDE, None, false);
        e.tick();
        assert!(e.merit_mode);
        assert_eq!(e.merit_pool, 0);
        assert!(e.merit_claimed.is_empty());

        e.merit_mode = true;
        e.merit_pool = 55;
        e.merit_claimed = vec![7];
        e.merit_default = false;
        e.scene = Scene::Title { pic: super::super::screen::Pic::new(1, 1, vec![0]), t: 11 };
        e.set_input(0, None, false);
        e.set_input(key::DECIDE, None, false);
        e.tick();
        assert!(!e.merit_mode);
        assert_eq!(e.merit_pool, 0);
        assert!(e.merit_claimed.is_empty());
    }

    #[test]
    fn award_counts_surviving_players_and_enemy_formation_once_per_stage() {
        use super::super::battle::Battle;
        use std::rc::Rc;
        let mut b = Battle::new(0, Rc::new(Vec::new()), Rc::new(Vec::new()));
        b.units.push(b.make_unit(test_officer(0), Side::Player, 1, 1));
        b.units.push(b.make_unit(test_officer(1), Side::Player, 2, 1));
        let mut dead = b.make_unit(test_officer(20), Side::Player, 3, 1);
        dead.hp = 0;
        b.units.push(dead);
        b.units.push(b.make_unit(test_officer(21), Side::Ally, 4, 1));
        let mut hidden = b.make_unit(test_officer(22), Side::Player, 5, 1);
        hidden.visible = false;
        b.units.push(hidden);
        let mut gone = b.make_unit(test_officer(23), Side::Player, 6, 1);
        gone.gone = true;
        b.units.push(gone);
        b.units.push(b.make_unit(test_officer(24), Side::Player, 7, 1)); // 不在 roster
        b.units.push(b.make_unit(test_officer(2), Side::Enemy, 8, 8));
        b.units.push(b.make_unit(test_officer(200), Side::Enemy, 9, 8)); // 普通士兵：人物号 > 0xAD
        b.units.push(b.make_unit(test_officer(5), Side::Enemy, 10, 8));
        b.units.push(b.make_unit(test_officer(0xAD), Side::Enemy, 11, 8)); // 敌将号边界：<=0xAD 是敌将
        b.units.push(b.make_unit(test_officer(0xAE), Side::Enemy, 12, 8)); // 普通士兵：人物号 0xAE
        let mut e = test_engine();
        e.merit_mode = true;
        e.stage = 3;
        e.roster = vec![0, 1, 20, 22, 23];
        e.scene = Scene::Battle(Box::new(b));
        let a = e.award_merit_for_battle().expect("胜利应发放一次");
        assert_eq!((a.survivors, a.enemy_units, a.enemy_named), (2, 5, 3));
        assert_eq!(a.total, 100 + 2 * 50 + 5 * 5 + 3 * 10);
        assert_eq!(e.merit_pool, a.total);
        assert_eq!(e.merit_claimed, vec![3]);
        assert!(e.award_merit_for_battle().is_none(), "同一阶段不重复发放");
        assert_eq!(e.merit_pool, a.total);
        e.merit_mode = false;
        e.merit_claimed.clear();
        e.merit_pool = 0;
        assert!(e.award_merit_for_battle().is_none(), "关闭功勋模式不发放");
        // 失败标志/非战斗阶段同样不发放
        e.merit_mode = true;
        e.flags[1] = true;
        assert!(e.award_merit_for_battle().is_none(), "失败标志不发放");
        e.flags[1] = false;
        let b = e.battle().unwrap();
        b.turn = b.turn_limit + 1;
        assert!(e.award_merit_for_battle().is_none());
        let b = e.battle().unwrap();
        b.turn = 1;
        b.phase = super::super::battle::Phase::Over { won: false, t: 0 };
        assert!(e.award_merit_for_battle().is_none());
        let b = e.battle().unwrap();
        b.phase = super::super::battle::Phase::Over { won: true, t: 0 };
        for u in &mut b.units {
            if u.side == Side::Player {
                u.gone = true;
            }
        }
        assert!(e.award_merit_for_battle().is_none());
        e.battle().unwrap().units[0].gone = false;
        assert!(e.award_merit_for_battle().is_some());
        e.merit_claimed.clear();
        e.stage = 2;
        assert!(e.award_merit_for_battle().is_none(), "非战斗阶段不发放");
    }

    #[test]
    fn withdrawal_detection_only_marks_retreat_choice() {
        use super::super::battle::{Battle, Phase};
        use std::rc::Rc;
        let mut e = test_engine();
        e.stage = 7;
        e.merit_mode = true;
        let mut b = Battle::new(0, Rc::new(vec![]), Rc::new(vec![]));
        b.started = true;
        b.phase = Phase::PlayerIdle;
        b.ui.choices = vec!["继续进攻".into(), "立即撤退".into()];
        e.scene = Scene::Battle(Box::new(b));
        e.wait = super::super::Wait::Choice;
        assert!(e.force_choice(1));
        assert!(!e.battle().unwrap().merit_withdrew, "选择继续进攻不应标记撤退");
        e.battle().unwrap().ui.choices = vec!["继续进攻".into(), "立即撤退".into()];
        e.wait = super::super::Wait::Choice;
        assert!(e.force_choice(2));
        assert!(e.battle().unwrap().merit_withdrew, "选择含撤退的选项才标记");
        assert!(e.award_merit_for_battle().is_none());
    }

    #[test]
    fn withdrawal_choice_survives_battle_save_and_blocks_award() {
        use super::super::battle::{Battle, Phase};
        use std::rc::Rc;
        let mut e = test_engine();
        e.stage = 7;
        e.merit_mode = true;
        let mut b = Battle::new(0, Rc::new(vec![]), Rc::new(vec![]));
        b.started = true;
        b.phase = Phase::PlayerIdle;
        b.units.push(b.make_unit(test_officer(0), Side::Player, 0, 0));
        b.ui.choices = vec!["立即撤退".into(), "继续进攻".into()];
        e.scene = Scene::Battle(Box::new(b));
        e.wait = super::super::Wait::Choice;
        assert!(e.force_choice(1));
        let raw = e.quick_save().unwrap();
        let mut loaded = test_engine();
        assert!(loaded.quick_restore(&raw));
        let mut vm = crate::vm::Vm::new(Rc::new(crate::eex::Script { data: vec![], sections: vec![] }));
        assert!(loaded.apply_quick(&mut vm));
        assert!(loaded.award_merit_for_battle().is_none());
        assert!(loaded.merit_claimed.is_empty());
        loaded.battle().unwrap().merit_withdrew = false;
        assert!(loaded.award_merit_for_battle().is_some());
    }

    #[test]
    fn merit_ui_requires_mode_then_cancel_discards_pending() {
        use super::super::Input;
        let mut e = test_engine();
        e.jobs = std::rc::Rc::new(test_jobs());
        e.roster = vec![0];
        e.officers.insert(0, test_officer(0));
        e.merit_pool = 1000;
        e.open_merit();
        assert!(e.merit_ui.is_none(), "关闭模式不能打开分配窗");
        e.merit_mode = true;
        e.open_merit();
        assert!(e.merit_ui.is_some());
        e.input = Input { pressed: key::DECIDE, mouse: Some((0, 0)), ..Default::default() };
        e.update_merit();
        assert_eq!(e.merit_ui.as_ref().and_then(|ui| ui.pending.get(&0)).copied(), Some([1, 0, 0, 0, 0]), "鼠标存在但只是悬停时键盘确认仍生效");
        e.input = Input { cancel: true, ..Default::default() };
        e.update_merit();
        assert!(e.merit_ui.is_none());
        assert_eq!(e.officers[&0].base[0], 44, "取消应丢弃未提交加点");
        assert_eq!(e.merit_pool, 1000);
    }

    #[test]
    fn merit_ui_can_select_26th_officer() {
        use super::super::Input;
        let mut e = test_engine();
        e.merit_mode = true;
        e.roster = (0..26).collect();
        for p in 0..26 {
            e.officers.insert(p, test_officer(p));
        }
        e.open_merit();
        e.input = Input { tap: true, mouse: Some((LIST_X + COL_W + 20, LIST_Y + 12 * LIST_H + 5)), ..Default::default() };
        e.update_merit();
        assert_eq!(e.merit_ui.as_ref().unwrap().sel, 25, "第二列第 13 行应是第 26 名武将");
    }

    #[test]
    fn merit_add_modes_follow_cost_cap_and_pool() {
        let mut ui = MeritUi::default();
        let mut e = merit_engine_with_base([39; 5], 1000);
        e.merit_add(&mut ui, 0, AddMode::Five);
        assert_eq!(ui.pending.get(&0), Some(&[5, 0, 0, 0, 0]), "+5 在余额内应加满 5 点");
        assert_eq!(e.merit_pool, 1000, "加点只在提交时扣池");

        let mut ui = MeritUi::default();
        let mut e = merit_engine_with_base([39; 5], 399);
        e.merit_add(&mut ui, 0, AddMode::Five);
        assert!(ui.pending.is_empty(), "+5 整笔 500 不够时不能只加部分");

        let mut ui = MeritUi::default();
        let mut e = merit_engine_with_base([49; 5], 499);
        e.merit_add(&mut ui, 0, AddMode::One);
        assert!(ui.pending.is_empty(), "+1 也不足时不能加");

        let mut ui = MeritUi::default();
        let mut e = merit_engine_with_base([40; 5], 500);
        e.merit_add(&mut ui, 0, AddMode::Max);
        assert_eq!(ui.pending.get(&0).unwrap()[0], 2, "余额 500 时 40→41/41→42 共 320，第三点 220 超支");

        let mut ui = MeritUi::default();
        let mut e = merit_engine_with_base([49; 5], 400);
        e.merit_add(&mut ui, 0, AddMode::Max);
        assert!(ui.pending.is_empty(), "49→50 需 500，余额 400 不能加");

        let mut ui = MeritUi::default();
        let mut e = merit_engine_with_base([44; 5], 300);
        e.merit_add(&mut ui, 0, AddMode::NextTier);
        assert_eq!(ui.pending.get(&0), Some(&[1, 0, 0, 0, 0]), "44→45 恰好需要 300");

        let mut ui = MeritUi::default();
        let mut e = merit_engine_with_base([44; 5], 299);
        e.merit_add(&mut ui, 0, AddMode::NextTier);
        assert!(ui.pending.is_empty(), "差 1 功勋不能跨档，也不应只加部分");

        let mut ui = MeritUi::default();
        let mut e = merit_engine_with_base([48; 5], 1000);
        e.merit_add(&mut ui, 0, AddMode::Five);
        assert_eq!(ui.pending.get(&0), Some(&[2, 0, 0, 0, 0]), "+5 不能越过上限 50");

        let mut ui = MeritUi::default();
        let mut e = merit_engine_with_base([50; 5], 1000);
        e.merit_add(&mut ui, 0, AddMode::One);
        assert!(ui.pending.is_empty(), "基础值 50 已达上限");
    }

    #[test]
    fn merit_commit_multiple_officers_uses_shared_pool_and_rejects_short_pool() {
        let mut e = test_engine();
        e.merit_mode = true;
        e.jobs = std::rc::Rc::new(test_jobs());
        e.roster = vec![0, 1];
        e.merit_pool = 600;
        e.officers.insert(0, test_officer(0));
        e.officers.insert(1, test_officer(1));
        let mut ui = MeritUi::default();
        e.merit_add(&mut ui, 0, AddMode::One);
        ui.sel = 1;
        e.merit_add(&mut ui, 0, AddMode::One);
        assert_eq!(e.merit_pending_cost(&ui), 600);
        e.merit_commit(&mut ui);
        assert_eq!(e.merit_pool, 0);
        assert!(ui.pending.is_empty());
        for p in 0..2 {
            let o = &e.officers[&p];
            assert_eq!(o.base[0], 45);
            assert_eq!(o.merit_spent, 300);
        }

        let mut e = test_engine();
        e.merit_mode = true;
        e.jobs = std::rc::Rc::new(test_jobs());
        e.roster = vec![0, 1];
        e.merit_pool = 599;
        e.officers.insert(0, test_officer(0));
        e.officers.insert(1, test_officer(1));
        let mut ui = MeritUi::default();
        ui.pending.insert(0, [1, 0, 0, 0, 0]);
        ui.pending.insert(1, [1, 0, 0, 0, 0]);
        e.merit_commit(&mut ui);
        assert_eq!(e.merit_pool, 599);
        assert_eq!(e.officers[&0].base[0], 44);
        assert_eq!(e.officers[&1].base[0], 44);
        assert_eq!(ui.pending.len(), 2);
    }

    #[test]
    fn merit_ui_click_adds_and_commits() {
        use super::super::Input;
        let mut e = test_engine();
        e.merit_mode = true;
        e.jobs = std::rc::Rc::new(test_jobs());
        e.roster = vec![0];
        e.officers.insert(0, test_officer(0));
        e.merit_pool = 1000;
        e.open_merit();
        e.input = Input { pressed: key::DECIDE, mouse: Some((RX + 36, ACTION_Y + 14)), ..Default::default() };
        e.update_merit();
        assert_eq!(e.merit_ui.as_ref().and_then(|ui| ui.pending.get(&0)).copied(), Some([1, 0, 0, 0, 0]));
        assert_eq!(e.officers.get(&0).unwrap().base[0], 44, "未确认前不改武将");
        e.input = Input { tap: true, mouse: Some((RX + 44, BOTTOM_Y + 14)), ..Default::default() };
        e.update_merit();
        let o = e.officers.get(&0).unwrap();
        assert_eq!(o.base[0], 45);
        assert_eq!(o.merit_spent, 300);
        assert_eq!(e.merit_pool, 700);
        assert!(e.merit_ui.as_ref().is_some_and(|ui| ui.pending.is_empty()), "确认后清空待分配");
    }

    #[test]
    fn merit_snapshot_v4_roundtrips_and_original_mode_keeps_v3() {
        let mut e = test_engine();
        e.merit_mode = true;
        e.stage = 7;
        e.roster = vec![0];
        e.officers.insert(0, test_officer(0));
        e.merit_pool = 777;
        e.merit_claimed = vec![1, 3, 5];
        let o = e.officers.get_mut(&0).unwrap();
        o.merit_alloc = [1, 0, 0, 0, 0];
        o.merit_spent = 300;
        let s = e.snapshot();
        assert!(s.starts_with("4;"));
        let mut e2 = test_engine();
        assert!(e2.restore(&s));
        assert!(e2.merit_mode);
        assert_eq!(e2.merit_pool, 777);
        assert_eq!(e2.merit_claimed, vec![1, 3, 5]);
        assert!(e2.pending_offs[0].8.is_some(), "功勋字段应随快照恢复");
        // 关闭功勋模式时保持旧版 3 号格式，不改变原版存档形状
        e.merit_mode = false;
        let s3 = e.snapshot();
        assert!(s3.starts_with("3;"));
        assert_eq!(s3.split(';').nth(4).unwrap().split(',').next().unwrap().split(':').count(), 13);
        let mut e3 = test_engine();
        assert!(e3.restore(&s3));
        assert!(!e3.merit_mode);
    }

    #[test]
    fn legacy_v1_to_v3_snapshots_restore_as_original_mode() {
        for v in ["1", "2", "3"] {
            let mut e = test_engine();
            assert!(e.restore(&format!("{v};2;;;;")), "v{v} 应能读取");
            assert!(!e.merit_mode);
            assert_eq!(e.merit_pool, 0);
            assert!(e.merit_claimed.is_empty());
        }
        let mut e = test_engine();
        assert!(!e.restore("5;2;;;;"), "未知版本应拒绝");
    }

    #[test]
    fn merit_restore_and_carry_clear_all_ledgers() {
        use std::rc::Rc;
        let mut e = test_engine();
        e.merit_mode = true;
        e.stage = 64;
        e.roster = vec![0, 1];
        e.merit_pool = 700;
        e.merit_claimed = vec![3];
        for p in 0..2 {
            let mut o = test_officer(p);
            o.base[0] = 45;
            o.merit_alloc[0] = 1;
            o.merit_spent = 300;
            e.officers.insert(p, o);
        }
        let snap = e.snapshot();
        let mut restored = test_engine();
        restored.persons = vec![Default::default(); 2];
        restored.person_data = Rc::new(vec![7; 64]);
        restored.jobs = Rc::new(test_jobs());
        assert!(restored.restore(&snap));
        restored.scene = Scene::Title { pic: super::super::screen::Pic::new(1, 1, vec![0]), t: 11 };
        restored.set_input(key::DECIDE, None, false);
        restored.tick();
        assert!(restored.merit_mode);
        assert_eq!(restored.merit_pool, 700);
        assert!(restored.load_base());
        let o = &restored.officers[&1];
        assert_eq!((o.raw_hp, o.raw_mp, o.weapon, o.merit_spent), (100, 30, None, 300));
        restored.merit_default = true;
        restored.carry_pending = Some(super::super::Carry {
            officers: vec![e.officers[&0].clone()], inventory: vec![], gold: 0,
        });
        assert!(restored.load_base());
        assert_eq!(restored.merit_pool, 0);
        assert!(restored.merit_claimed.is_empty());
        for o in restored.officers.values() {
            assert_eq!(o.base[0], 45);
            assert_eq!(o.merit_alloc, [0; 5]);
            assert_eq!(o.merit_spent, 0);
        }
        restored.leave_officer(1);
        assert_eq!(restored.merit_pool, 0);
        restored.officers.get_mut(&0).unwrap().merit_spent = 300;
        restored.leave_officer(0);
        assert_eq!(restored.merit_pool, 300);
    }

    #[test]
    fn restored_stage_launch_does_not_skip_later_new_game_reset() {
        let mut e = test_engine();
        e.merit_mode = true;
        e.stage = 64;
        e.roster = vec![0];
        e.merit_pool = 700;
        e.merit_claimed = vec![3];
        e.officers.insert(0, test_officer(0));
        let snap = e.snapshot();
        let mut r = test_engine();
        r.merit_default = false;
        assert!(r.restore(&snap));
        r.start_loaded();
        // 模拟以后回到标题并真正开新游戏
        r.scene = Scene::Title { pic: super::super::screen::Pic::new(1, 1, vec![0]), t: 11 };
        r.set_input(key::DECIDE, None, false);
        r.tick();
        assert!(!r.merit_mode);
        assert_eq!(r.merit_pool, 0);
        assert!(r.merit_claimed.is_empty());
    }

    #[test]
    fn new_game_drops_regroup_save_from_other_mode() {
        let mut merit = test_engine();
        merit.merit_mode = true;
        merit.open_camp(1);
        merit.roster = vec![0];
        merit.officers.insert(0, test_officer(0));
        let q = merit.quick_save().unwrap();
        let mut e = test_engine();
        e.merit_default = false;
        e.set_regroup(&q);
        assert!(e.camp_snap.is_some());
        e.scene = Scene::Title { pic: super::super::screen::Pic::new(1, 1, vec![0]), t: 11 };
        e.set_input(key::DECIDE, None, false);
        e.tick();
        assert!(e.camp_snap.is_none(), "新游戏不应保留另一模式的整备档");
    }

    #[test]
    fn original_quick_save_omits_merit_fields_and_rejects_cross_mode_regroup() {
        let mut e = test_engine();
        e.open_camp(1);
        e.roster = vec![0];
        e.officers.insert(0, test_officer(0));
        let original = e.quick_save().unwrap();
        for field in ["merit", "raw_hp", "raw_mp"] {
            assert!(!original.contains(field));
        }
        e.merit_mode = true;
        let merit = e.quick_save().unwrap();
        let mut restored = test_engine();
        restored.set_regroup(&original);
        assert!(restored.camp_snap.is_some());
        assert!(restored.quick_restore(&merit));
        assert!(restored.camp_snap.is_none());
        assert_eq!(restored.officers[&0].raw_hp, 100);
        restored.merit_default = true;
        assert!(restored.quick_restore(&original));
        assert!(!restored.merit_mode);
    }

    #[test]
    fn merit_script_level_up_preserves_enemy_deployment_growth() {
        use std::rc::Rc;
        let mut e = test_engine();
        e.merit_mode = true;
        e.jobs = Rc::new(test_jobs());
        e.persons = vec![Default::default(); 2];
        e.roster = vec![0];
        let mut b = super::super::battle::Battle::new(0, e.jobs.clone(), Rc::new(vec![]));
        b.units.push(b.make_unit(test_officer(1), Side::Enemy, 0, 0));
        e.scene = Scene::Battle(Box::new(b));
        let script = crate::eex::Script {
            data: vec![0x39, 0, 2, 0, 1, 0, 4, 0, 1, 0, 0, 0], sections: vec![],
        };
        let mut vm = crate::vm::Vm::new(Rc::new(script));
        e.step(&mut vm).unwrap();
        let o = &e.battle().unwrap().units[0].off;
        assert_eq!(o.stats, [83; 5]);
        assert_eq!((o.max_hp, o.max_mp), (205, 102));
    }

    #[test]
    fn join_officer_recalculates_in_merit_mode() {
        use std::rc::Rc;
        let mut e = test_engine();
        e.merit_mode = true;
        let mut jobs = vec![0u8; 54];
        for i in 0..5 {
            jobs[2 + i] = 0; // job0 五维成长 0
            jobs[27 + 2 + i] = 4; // job1 五维成长 4
        }
        jobs[7] = 0;
        jobs[8] = 0;
        jobs[27 + 7] = 5;
        jobs[27 + 8] = 2;
        e.jobs = Rc::new(jobs);
        e.persons = vec![Default::default(); 2];
        let mut r = vec![0u8; 32];
        for i in 18..23 {
            r[i] = 24;
        }
        r[23] = 100;
        r[25] = 30;
        r[26] = 0;
        r[27] = 1;
        let mut data = vec![0u8; 64];
        data[32..64].copy_from_slice(&r);
        e.person_data = Rc::new(data);
        e.join_officer(1, 20);
        let got = e.officers[&1].clone();
        let mut base = Officer::from_data(1, &r);
        base.enlist(&e.jobs, got.level);
        let mut expected = base.clone();
        expected.recalc_full(&e.jobs);
        assert_eq!(got.job, 1);
        assert_eq!(got.level, 21);
        assert_eq!(got.base, expected.base);
        assert_eq!(got.stats, expected.stats, "加入路径也按当前兵种完全重算");
        assert_eq!((got.max_hp, got.max_mp), (expected.max_hp, expected.max_mp));
        assert_ne!(got.stats, base.stats, "跨职业 enlist 后必须与未重算的原路径不同");
    }

    #[test]
    fn merit_script_level_up_recalculates_roster_player_unit() {
        use super::super::battle::Battle;
        use std::rc::Rc;
        let mut e = test_engine();
        e.merit_mode = true;
        e.jobs = Rc::new(test_jobs());
        e.persons = vec![Default::default(); 2];
        e.person_data = Rc::new(vec![0; 64]);
        e.roster = vec![1];
        e.officers.insert(1, test_officer(1));
        let mut b = Battle::new(0, e.jobs.clone(), Rc::new(vec![]));
        b.units.push(b.make_unit(test_officer(1), Side::Player, 0, 0));
        e.scene = Scene::Battle(Box::new(b));
        let script = crate::eex::Script {
            data: vec![0x39, 0, 2, 0, 1, 0, 4, 0, 1, 0, 0, 0], sections: vec![],
        };
        let mut vm = crate::vm::Vm::new(Rc::new(script));
        e.step(&mut vm).unwrap();
        let un = &e.battle().unwrap().units[0];
        assert_eq!(un.off.level, 11);
        assert_eq!(un.off.stats, [77; 5], "base44 + 11 × (job4+base3)/2=3 → 77");
        assert_eq!((un.off.max_hp, un.off.max_mp), (155, 52));
        assert_eq!((un.level, un.max_hp), (11, 155));
        let o = &e.officers[&1];
        assert_eq!((o.level, o.stats), (11, [77; 5]));
    }

    #[test]
    fn merit_commit_is_atomic_on_invalid_pending() {
        let mut e = test_engine();
        e.merit_mode = true;
        e.roster = vec![0, 1];
        e.merit_pool = 1000;
        e.officers.insert(0, test_officer(0));
        e.officers.insert(1, test_officer(1));
        let mut ui = MeritUi::default();
        ui.pending.insert(0, [1, 0, 0, 0, 0]);
        ui.pending.insert(1, [7, 0, 0, 0, 0]);
        e.merit_commit(&mut ui);
        assert_eq!(e.merit_pool, 1000);
        assert_eq!(e.officers[&0].base[0], 44);
        assert_eq!(ui.pending.len(), 2);
    }

    #[test]
    fn allocation_commit_and_reset_recalc_and_refund() {
        let mut e = test_engine();
        e.merit_mode = true;
        e.jobs = std::rc::Rc::new(test_jobs());
        e.roster = vec![0];
        e.merit_pool = 1000;
        e.officers.insert(0, test_officer(0));
        let mut ui = MeritUi::default();
        e.merit_add(&mut ui, 0, AddMode::One);
        assert_eq!(ui.pending.get(&0), Some(&[1, 0, 0, 0, 0]));
        e.merit_commit(&mut ui);
        let o = e.officers.get(&0).unwrap();
        assert_eq!(o.base[0], 45);
        assert_eq!(o.stats[0], 85, "44→45 跨入 S 档：full recalc 44+10*3=74 → 45+10*4=85");
        assert_eq!(o.stats[1], 74, "其他能力按原 base 重算");
        assert_eq!(o.merit_alloc[0], 1);
        assert_eq!(o.merit_spent, 300);
        assert_eq!(e.merit_pool, 700);
        e.merit_reset(&mut ui);
        let o = e.officers.get(&0).unwrap();
        assert_eq!(o.base[0], 44);
        assert_eq!(o.stats[0], 74);
        assert_eq!(o.merit_spent, 0);
        assert_eq!(e.merit_pool, 1000);
    }
}
