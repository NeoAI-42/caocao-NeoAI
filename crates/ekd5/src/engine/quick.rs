//! 中途存档（保持该画面原样）。可存档时机：战斗中我方回合等待指令时，本阵菜单。
//! 图像·资料等缓存不保存，读取后重新加载（地图图像会重新叠加城门等物体）。

use super::battle::{self, Battle, Unit};
use super::camp::SortieRule;
use super::{Assets, Engine, Scene, Sound, Wait};
use crate::officer::Officer;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Deserialize, Clone)]
pub struct BattleSave {
    pub map_no: usize,
    pub units: Vec<Unit>,
    pub turn: i32,
    pub turn_limit: i32,
    pub cursor: (i32, i32),
    pub cam: (i32, i32),
    pub slots: Vec<(i32, i32)>,
    pub targets: Vec<usize>,
    pub objective: String,
    pub inventory: Vec<(u8, u8)>,
    pub rng: u32,
    pub terrain: Vec<u8>,
    pub overlay: Vec<u8>,
    pub objs: Vec<(i32, i32, u8, u8)>,
    pub goal_zone: Option<(i32, i32, i32, i32)>,
    pub list47: Vec<usize>,
    #[serde(default)]
    pub sortie: Vec<usize>,
    #[serde(default)]
    pub slot_used: Vec<bool>,
    #[serde(default)]
    pub slot_hidden: Vec<bool>,
    #[serde(default)]
    pub slot_dir: Vec<u8>,
    #[serde(default)]
    pub no_retire_line: Vec<usize>,
    #[serde(default)]
    pub win_target: Option<usize>,
    #[serde(default)]
    pub lose_target: Option<usize>,
    #[serde(default)]
    pub level_bias: i32,
    #[serde(default)]
    pub weather: (u8, u8),
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub merit_withdrew: bool,
}

/// 功勋模式的中途存档状态（QuickSave 的 merit 字段）。
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct MeritSave {
    pub enabled: bool,
    #[serde(default)]
    pub pool: u32,
    #[serde(default)]
    pub claimed: Vec<u32>,
}

/// 金手指的中途存档状态（仅已修改时写入；未修改时不出现，保持原版存档形状）。
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct TrainerSave {
    pub modified: bool,
    /// 已修改的兵种表（十六进制）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub jobs: String,
    /// 已修改的地形表（十六进制）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub terrain: String,
}

// 旧版读取 v 为 u32，忽略未知字段。使用专用字符串版本号避免旧版
// 静默忽略金手指数据，同时兼容已生成的 v:1 + trainer 存档。
#[derive(Serialize, Deserialize, Clone)]
#[serde(untagged)]
pub enum QuickVersion {
    Legacy(u32),
    Tagged(String),
}

const TRAINER_VERSION: &str = "trainer-2";

#[derive(Serialize, Deserialize, Clone)]
pub struct QuickSave {
    pub v: QuickVersion,
    pub stage: u32,
    pub flags: Vec<usize>,
    pub roster: Vec<usize>,
    pub officers: Vec<Officer>,
    pub gold: i32,
    pub inventory: Vec<(u8, u8)>,
    pub fame: i32,
    pub face_state: u8,
    pub chapter: u8,
    pub sprite_over: Vec<(usize, u16)>,
    pub music: Option<i32>,
    pub mcall: Option<u8>,
    /// 重打战斗用的阶段起始值（旗标，加入，武将，持有物品，金钱）
    pub saved: Option<(Vec<usize>, Vec<usize>, Vec<Officer>, Vec<(u8, u8)>, i32)>,
    pub sortie_rule: Option<SortieRule>,
    pub sortie_chosen: Option<Vec<usize>>,
    pub camp_rule: Option<SortieRule>,
    /// 本阵菜单（本阵节编号）
    pub camp_section: Option<usize>,
    #[serde(default)]
    pub map: Option<(i32, i32)>,
    /// 剧情场景人物（人物，图像，x, y，方向，姿势）与场所·章节名
    #[serde(default)]
    pub actors: Vec<(usize, u16, i32, i32, i32, i32)>,
    #[serde(default)]
    pub place: (String, String),
    pub battle: Option<BattleSave>,
    /// 战斗中存档：保存本场战斗前的作战会议（游戏结束后“重整”用）。读取后也能重整
    #[serde(default)]
    pub camp_snap: Option<(u32, String)>,
    /// 轮次继续中（敌方等级无上限）
    #[serde(default)]
    pub carry: bool,
    /// 同意宝藏解锁的轮次（敌方等级 +3）
    #[serde(default)]
    pub hard: bool,
    /// 功勋模式状态（关闭时不写，保持旧存档字节不变）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merit: Option<MeritSave>,
    /// 金手指状态（未修改时不写，保持原版/功勋存档形状不变）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trainer: Option<TrainerSave>,
}

// 游戏启动时可能还未载入 DATA.E5，按金手指的固定资料范围检查。
fn valid_trainer_party(roster: &[usize], officers: &[Officer], inventory: &[(u8, u8)]) -> bool {
    let mut ids = HashSet::new();
    let valid_item = |&(id, lv): &(u8, u8)| (id as usize) < super::trainer::ITEM_COUNT && (1..=9).contains(&lv);
    if !inventory.iter().all(valid_item) || !officers.iter().all(|o| {
        o.person < super::trainer::PERSON_LIMIT && ids.insert(o.person)
            && usize::from(o.job) < super::trainer::JOB_COUNT && o.weapon.as_ref().is_none_or(valid_item)
            && o.armor.as_ref().is_none_or(valid_item)
            && o.acc.is_none_or(|id| (id as usize) < super::trainer::ITEM_COUNT)
    }) {
        return false;
    }
    roster.iter().all(|p| ids.remove(p))
}

fn on(flags: &[bool]) -> Vec<usize> {
    flags.iter().enumerate().filter(|(_, &f)| f).map(|(i, _)| i).collect()
}

impl<A: Assets> Engine<A> {
    /// 现在能否中途存档
    pub fn can_quick_save(&self) -> bool {
        if self.error.is_some() || self.tutor.is_some() || self.wait != Wait::None {
            return false;
        }
        if self.merit_ui.is_some() || self.trainer_ui.is_some() {
            return false;
        }
        if let Some(c) = &self.camp {
            return matches!(c.view, super::camp::CampView::Menu(_) | super::camp::CampView::Field);
        }
        let running = self.vm.as_ref().is_some_and(|v| v.running);
        match &self.scene {
            Scene::Battle(b) => {
                !running
                    && b.started
                    && matches!(b.phase, battle::Phase::PlayerIdle)
                    && b.fx.is_none()
                    && b.fx_req.is_none()
                    && b.strikes.is_empty()
                    && b.duel.is_none()
                    && !b.units.iter().any(|u| !u.path.is_empty() || u.leave.is_some())
            }
            _ => false,
        }
    }

    /// 中途存档字符串（JSON）。不可存档时为 None
    pub fn quick_save(&self) -> Option<String> {
        if !self.can_quick_save() {
            return None;
        }
        let battle = match &self.scene {
            Scene::Battle(b) if self.camp.is_none() => Some(BattleSave {
                map_no: b.map_no,
                units: b.units.clone(),
                turn: b.turn,
                turn_limit: b.turn_limit,
                cursor: b.cursor,
                cam: b.cam,
                slots: b.slots.clone(),
                targets: b.targets.clone(),
                objective: b.objective.clone(),
                inventory: b.inventory.clone(),
                rng: b.rng,
                terrain: b.terrain.clone(),
                overlay: b.overlay.clone(),
                objs: b.objs.clone(),
                goal_zone: b.goal_zone,
                list47: b.list47.clone(),
                sortie: b.sortie.clone(),
                slot_used: b.slot_used.clone(),
                slot_hidden: b.slot_hidden.clone(),
                slot_dir: b.slot_dir.clone(),
                no_retire_line: b.no_retire_line.clone(),
                win_target: b.win_target,
                lose_target: b.lose_target,
                level_bias: b.level_bias,
                weather: (b.weather_kind, b.weather_pos),
                merit_withdrew: b.merit_withdrew,
            }),
            _ => None,
        };
        let mut q = QuickSave {
            v: if self.trainer_on {
                QuickVersion::Tagged(TRAINER_VERSION.to_owned())
            } else {
                QuickVersion::Legacy(1)
            },
            stage: self.stage,
            flags: on(&self.flags),
            roster: self.roster.clone(),
            officers: self.officers.values().cloned().collect(),
            gold: self.gold,
            inventory: self.inventory.clone(),
            fame: self.fame,
            face_state: self.face_state,
            chapter: self.chapter,
            sprite_over: self.sprite_over.iter().map(|(a, b)| (*a, *b)).collect(),
            music: self.music_now,
            mcall: self.mcall_loaded,
            saved: self.saved.as_ref().map(|(f, r, o, i, g)| (on(f), r.clone(), o.values().cloned().collect(), i.clone(), *g)),
            sortie_rule: self.sortie_rule.clone(),
            sortie_chosen: self.sortie_chosen.clone(),
            camp_rule: self.camp_rule.clone(),
            camp_section: self.camp.as_ref().map(|c| c.section),
            map: self.last_map,
            actors: match &self.scene {
                Scene::Story(st) => st.actors.iter().map(|a| (a.id, a.sprite, a.x.round() as i32, a.y.round() as i32, a.dir, a.pose)).collect(),
                _ => Vec::new(),
            },
            place: match &self.scene {
                Scene::Story(st) => (st.place_name.clone(), st.chapter_name.clone()),
                _ => Default::default(),
            },
            camp_snap: if battle.is_some() { self.camp_snap.clone() } else { None },
            carry: self.carry,
            hard: self.hard,
            merit: self.merit_mode.then(|| MeritSave { enabled: true, pool: self.merit_pool, claimed: self.merit_claimed.clone() }),
            trainer: self.trainer_on.then(|| TrainerSave {
                modified: true,
                jobs: super::trainer::hex_encode(&self.jobs),
                terrain: super::trainer::hex_encode(&self.terrain_tab),
            }),
            battle,
        };
        if !self.merit_mode {
            for o in &mut q.officers {
                o.clear_merit_data();
            }
            if let Some((_, _, officers, _, _)) = &mut q.saved {
                for o in officers {
                    o.clear_merit_data();
                }
            }
            if let Some(b) = &mut q.battle {
                for u in &mut b.units {
                    u.off.clear_merit_data();
                }
            }
        }
        serde_json::to_string(&q).ok()
    }

    /// Web：用自动存档（出击前的本阵）代替重整存档。仅在无重整存档时（刷新·读取存档格使其消失时）。
    /// 使用时确认是否为当前战斗紧前的本阵（阶段 + 1）
    pub fn set_regroup(&mut self, s: &str) {
        if self.camp_snap.is_some() {
            return;
        }
        if let Ok(q) = serde_json::from_str::<QuickSave>(s) {
            if q.camp_section.is_some() && q.battle.is_none() {
                self.camp_snap = Some((q.stage, s.to_string()));
            }
        }
    }

    /// 外部自动存档可能来自同一关的另一种模式，不能用于本局重整。
    pub(super) fn check_regroup_mode(&mut self) {
        if let Some((_, raw)) = &self.camp_snap {
            let parsed = serde_json::from_str::<QuickSave>(raw).ok();
            let enabled = parsed.as_ref().is_some_and(|q| q.merit.as_ref().is_some_and(|m| m.enabled));
            let trainer_same = match parsed.as_ref().and_then(|q| q.trainer.as_ref()) {
                Some(t) if t.modified => {
                    self.trainer_on
                        && t.jobs == super::trainer::hex_encode(&self.jobs)
                        && t.terrain == super::trainer::hex_encode(&self.terrain_tab)
                }
                _ => !self.trainer_on,
            };
            if enabled != self.merit_mode || !trainer_same {
                self.camp_snap = None;
            }
        }
    }

    /// 读取中途存档（标题画面之前）。实际场景在读取阶段资料时创建
    pub fn quick_restore(&mut self, s: &str) -> bool {
        let Ok(q) = serde_json::from_str::<QuickSave>(s) else { return false };
        if let QuickVersion::Tagged(version) = &q.v {
            if version != TRAINER_VERSION || q.trainer.is_none() {
                return false;
            }
        }
        let tables = match &q.trainer {
            Some(t) if t.modified => {
                let Some(tables) = super::trainer::decode_tables(&t.jobs, &t.terrain) else { return false };
                Some(tables)
            }
            Some(_) => return false,
            None => None,
        };
        if tables.is_some() && (!valid_trainer_party(&q.roster, &q.officers, &q.inventory)
            || q.saved.as_ref().is_some_and(|(_, r, o, i, _)| !valid_trainer_party(r, o, i))
            || q.sortie_chosen.as_ref().is_some_and(|chosen| {
                let mut seen = HashSet::new();
                chosen.len() > 15 || !chosen.iter().all(|p| q.roster.contains(p) && seen.insert(p))
            })
            || q.battle.as_ref().is_some_and(|b| {
                b.sortie.len() > 15 || b.units.iter().any(|u| usize::from(u.job) >= super::trainer::JOB_COUNT || usize::from(u.off.job) >= super::trainer::JOB_COUNT)
                    || b.inventory.iter().any(|&(id, _)| id as usize >= super::trainer::ITEM_COUNT)
            }))
        {
            return false;
        }
        self.pending_offs.clear();
        self.pending_trainer_exp.clear();
        self.stage = q.stage;
        self.flags.fill(false);
        for &i in &q.flags {
            if i < self.flags.len() {
                self.flags[i] = true;
            }
        }
        self.roster = q.roster.clone();
        self.officers = q.officers.iter().map(|o| (o.person, o.clone())).collect();
        // 修正旧版本中错误写入的装备
        if tables.is_none() {
            for o in self.officers.values_mut() {
                o.fix_legacy_gear();
            }
        }
        self.gold = q.gold;
        self.inventory = q.inventory.clone();
        self.fame = q.fame;
        self.face_state = q.face_state;
        self.chapter = q.chapter;
        self.sprite_over = q.sprite_over.iter().cloned().collect();
        self.mcall_loaded = q.mcall;
        self.saved = q.saved.as_ref().map(|(f, r, o, i, g)| {
            let mut fl = vec![false; self.flags.len()];
            for &k in f {
                if k < fl.len() {
                    fl[k] = true;
                }
            }
            let om: HashMap<usize, Officer> = o.iter().map(|x| (x.person, x.clone())).collect();
            (fl, r.clone(), om, i.clone(), *g)
        });
        self.sortie_rule = q.sortie_rule.clone();
        self.sortie_chosen = q.sortie_chosen.clone();
        self.camp_rule = q.camp_rule.clone();
        if q.camp_snap.is_some() {
            self.camp_snap = q.camp_snap.clone();
        }
        self.carry = q.carry;
        self.hard = q.hard;
        if let Some(m) = &q.merit {
            self.merit_mode = m.enabled;
            self.merit_pool = m.pool;
            self.merit_claimed = m.claimed.clone();
        } else {
            self.merit_mode = false;
            self.merit_pool = 0;
            self.merit_claimed.clear();
        }
        let was_trainer = self.trainer_on;
        self.trainer_on = tables.is_some();
        self.trainer_open = false;
        self.trainer_pending_backup = None;
        self.trainer_backup_out = None;
        self.trainer_ui = None;
        if let Some((jobs, terrain)) = tables {
            self.jobs = std::rc::Rc::new(jobs);
            self.terrain_tab = std::rc::Rc::new(terrain);
        } else if was_trainer {
            self.jobs = std::rc::Rc::new(Vec::new());
            self.terrain_tab = std::rc::Rc::new(Vec::new());
        }
        self.merit_ui = None;
        self.restored_stage = false;
        self.check_regroup_mode();
        self.last_merit_award = None;
        self.quick = Some(q);
        true
    }

    /// 读取阶段脚本之后：若有中途存档则进入该场景（返回 true = 已处理）
    pub(super) fn apply_quick(&mut self, vm: &mut crate::vm::Vm) -> bool {
        let Some(q) = self.quick.take() else { return false };
        if let Some(m) = q.music {
            self.sounds.push(Sound::Music(Some(m)));
            self.music_now = Some(m);
        }
        if let Some(bs) = q.battle {
            let mut b = Battle::new(bs.map_no, self.jobs.clone(), self.terrain_tab.clone());
            b.merit_mode = self.merit_mode;
            b.merit_withdrew = bs.merit_withdrew;
            b.cheat = self.cheat;
            b.test_hold_ai = self.test_hold_ai;
            b.test_wait_until_turn = self.test_wait_until_turn;
            b.test_beacon = self.test_beacon;
            b.test_beacon_turn = self.test_beacon_turn;
            b.test_player_999 = self.test_player_999;
            b.test_focus_person = self.test_focus_person;
            b.test_no_auto_win = self.test_no_auto_win;
            b.items = self.items.clone();
            b.strategies = self.strategies.clone();
            b.icons = self.icons.clone();
            b.names = std::rc::Rc::new(self.persons.iter().map(|p| p.name.clone()).collect());
            b.job_names = self.job_names.clone();
            b.terrain_names = self.terrain_names.clone();
            b.units = bs.units;
            for u in &mut b.units {
                if !self.trainer_on && u.side == battle::Side::Player {
                    u.off.fix_legacy_gear();
                }
            }
            for u in &mut b.units {
                u.px = (u.x * battle::CELL) as f32;
                u.py = (u.y * battle::CELL) as f32;
            }
            b.turn = bs.turn;
            b.turn_limit = bs.turn_limit;
            b.cursor = bs.cursor;
            b.cam = bs.cam;
            b.slots = bs.slots;
            b.targets = bs.targets;
            b.objective = bs.objective;
            b.inventory = bs.inventory;
            // 原版即使读取随机数也不延续（每场战斗用时间种子）→ Web 中重新生成
            b.rng = self.fresh_seed().unwrap_or(bs.rng);
            b.objs = bs.objs;
            b.goal_zone = bs.goal_zone;
            b.list47 = bs.list47;
            b.sortie = bs.sortie;
            b.no_retire_line = bs.no_retire_line;
            if !bs.slot_used.is_empty() {
                b.slot_used = bs.slot_used;
            }
            if !bs.slot_dir.is_empty() {
                b.slot_dir = bs.slot_dir;
            }
            if !bs.slot_hidden.is_empty() {
                b.slot_hidden = bs.slot_hidden;
            }
            b.win_target = bs.win_target;
            b.lose_target = bs.lose_target;
            b.level_bias = bs.level_bias;
            (b.weather_kind, b.weather_pos) = bs.weather;
            b.restore_terrain = Some((bs.terrain, bs.overlay));
            b.started = true;
            b.phase = battle::Phase::PlayerIdle;
            self.scene = Scene::Battle(Box::new(b));
            // 停在用于事件检查的第 1 节的状态
            vm.section = 1.min(vm.sections().saturating_sub(1));
            vm.running = false;
            self.end_checked = false;
            return true;
        }
        if let Some(sec) = q.camp_section {
            self.scene = Scene::Story(Box::default());
            vm.section = sec.saturating_sub(1);
            vm.running = false;
            self.camp_pending = false;
            self.pending_camp = Some(sec);
            self.pending_map = q.map;
            self.pending_actors = q.actors.clone();
            if let Scene::Story(st) = &mut self.scene {
                st.place_name = q.place.0.clone();
                st.chapter_name = q.place.1.clone();
                st.title_timer = 150;
            }
            return true;
        }
        false
    }

    /// 恢复剧情场景（图像·人物）。仍在读取中则 true
    pub(super) fn restore_story(&mut self) -> bool {
        let Scene::Story(st) = &mut self.scene else { return false };
        if let Some((mode, v)) = self.pending_map {
            match st.load_map(&mut self.packs, &mut self.assets, mode, v) {
                Err(super::Pending) => return true,
                Ok(pal) => {
                    if let Some(p) = pal {
                        self.screen.pal = p;
                    }
                    self.pending_map = None;
                    self.last_map = Some((mode, v));
                }
            }
        }
        while let Some(&(id, sprite, x, y, dir, pose)) = self.pending_actors.first() {
            if st.place(&mut self.packs, &mut self.assets, id, sprite, x, y, dir, pose).is_err() {
                return true;
            }
            self.pending_actors.remove(0);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_quicksave_without_test_999_deserializes() {
        // 442e48e 之前写入的旧存档：officers 中没有 test_999 字段
        let s = r#"{"v":1,"stage":2,"flags":[300],"roster":[6],"officers":[{"person":6,"job":12,"level":3,"exp":0,"stats":[58,46,37,39,48],"base":[46,40,31,33,39],"max_hp":120,"max_mp":20,"weapon":null,"armor":null,"acc":null,"gear_exp":[0,0]}],"gold":100,"inventory":[],"fame":0,"face_state":0,"chapter":0,"sprite_over":[],"music":null,"mcall":null,"saved":null,"sortie_rule":null,"sortie_chosen":null,"camp_rule":null,"camp_section":1,"battle":null}"#;
        let q: QuickSave = serde_json::from_str(s).unwrap();
        assert_eq!(q.stage, 2);
        assert_eq!(q.officers.len(), 1);
        assert!(!q.officers[0].test_999);
        assert_eq!(q.officers[0].hp_max(&[]), 120);
        assert_eq!(q.officers[0].mp_max(&[]), 20);
    }

    #[test]
    fn merit_quicksave_roundtrips_and_legacy_stays_off() {
        use super::super::assets::DirAssets;
        let old = r#"{"v":1,"stage":2,"flags":[300],"roster":[6],"officers":[{"person":6,"job":12,"level":3,"exp":0,"stats":[58,46,37,39,48],"base":[46,40,31,33,39],"max_hp":120,"max_mp":20,"weapon":null,"armor":null,"acc":null,"gear_exp":[0,0]}],"gold":100,"inventory":[],"fame":0,"face_state":0,"chapter":0,"sprite_over":[],"music":null,"mcall":null,"saved":null,"sortie_rule":null,"sortie_chosen":null,"camp_rule":null,"camp_section":1,"battle":null}"#;
        let mut q: QuickSave = serde_json::from_str(old).unwrap();
        assert!(q.merit.is_none());
        q.merit = Some(MeritSave { enabled: true, pool: 4321, claimed: vec![3, 5] });
        q.officers[0].merit_alloc = [1, 0, 0, 0, 0];
        q.officers[0].merit_spent = 300;
        q.officers[0].raw_hp = 120;
        q.officers[0].raw_mp = 20;
        let js = serde_json::to_string(&q).unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let mut e = Engine::new(DirAssets::new(path.clone()));
        assert!(e.quick_restore(&js));
        assert!(e.merit_mode);
        assert_eq!(e.merit_pool, 4321);
        assert_eq!(e.merit_claimed, vec![3, 5]);
        let o = &e.officers[&6];
        assert_eq!(o.merit_alloc, [1, 0, 0, 0, 0]);
        assert_eq!(o.merit_spent, 300);
        assert_eq!((o.raw_hp, o.raw_mp), (120, 20));
        let mut e2 = Engine::new(DirAssets::new(path));
        assert!(e2.quick_restore(old));
        assert!(!e2.merit_mode);
        assert_eq!(e2.merit_pool, 0);
        assert!(e2.merit_claimed.is_empty());
    }
}
