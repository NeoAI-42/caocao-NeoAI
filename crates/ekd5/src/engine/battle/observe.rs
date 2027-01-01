//! 战斗场景的「人能看到的数据」文字快照（AI 接口 /api/observe 用）。
//! 只取画面/窗口上能看到的信息（地图、部队、选中范围、菜单、预测数值），
//! 不输出旗标、脚本、隐藏部队、随机种子等内部状态。

use super::*;
use crate::officer::item_name;
use crate::strategy::{self, Effect};
use serde_json::{json, Value};

fn cells_json(cells: &[(i32, i32)]) -> Vec<Value> {
    cells.iter().map(|&(x, y)| json!([x, y])).collect()
}

impl Battle {
    pub(crate) fn observe(&self) -> Value {
        let side_key = |s: Side| match s {
            Side::Player => "player",
            Side::Ally => "ally",
            Side::Enemy => "enemy",
        };
        let job_name = |j: u8| self.job_names.get(j as usize).cloned().unwrap_or_default();
        let item_lbl = |g: Option<(u8, u8)>| match g {
            Some((id, lv)) => format!("{} Lv{}", item_name(&self.items, id), lv),
            None => String::new(),
        };
        let acc_lbl = |g: Option<u8>| match g { Some(id) => item_name(&self.items, id), None => String::new() };
        let cur_side = match &self.phase {
            Phase::Ai { side, .. } | Phase::TurnBanner { side, .. } => *side,
            _ => Side::Player,
        };
        let (phase, phase_text): (&str, &str) = match &self.phase {
            Phase::Script => ("script", "剧情演出中"),
            Phase::Deploy => ("deploy", "出击部署：点格子调整位置，或点 [开始战斗] 等按钮"),
            Phase::PlayerIdle => ("player_idle", "轮到我军行动：点击我方部队（未变灰的）开始行动；右上 [菜单] 可结束回合"),
            Phase::Selected { .. } => ("selected", "已选中部队，蓝格为可移动范围：点一个格移动，或取消"),
            Phase::Peek { .. } => ("peek", "查看该部队的移动范围：再点一下或取消关闭"),
            Phase::Moving { .. } => ("moving", "部队移动中"),
            Phase::Menu { .. } => ("menu", "行动指令：攻击/策略/道具/待机（点菜单项，或上下+确认）"),
            Phase::Targeting { .. } => ("targeting", "选择攻击目标：点红格范围内的敌人"),
            Phase::Attack { .. } => ("attack", "攻击演出中"),
            Phase::StratList { .. } => ("strategy_list", "选择策略：点列表项（灰色为不可用）"),
            Phase::StratTarget { .. } => ("strategy_target", "选择策略目标：点范围内格子"),
            Phase::Cast { .. } => ("cast", "策略演出中"),
            Phase::ToolList { .. } => ("item_list", "选择道具：点列表项"),
            Phase::ToolTarget { .. } => ("item_target", "选择道具目标：点范围内格子"),
            Phase::ToolUse { .. } => ("item_use", "使用道具演出中"),
            Phase::Promote { .. } => ("promote", "晋升演出中"),
            Phase::Ai { .. } => ("ai_turn", "电脑（友军/敌军）行动中"),
            Phase::Sys { .. } => ("system_menu", "确认/列表窗口：点选项或方向+确认"),
            Phase::TurnBanner { .. } => ("turn_banner", "回合切换画面"),
            Phase::Over { won, .. } => {
                if *won {
                    ("victory", "胜利！")
                } else {
                    ("defeat", "失败……")
                }
            }
        };
        // 画面里能看到的地图区（镜头视野）
        let (vw, vh) = (self.view.0.max(1), self.view.1.max(1));
        let max_x = (self.cols - 1).max(0);
        let max_y = (self.rows - 1).max(0);
        let x0 = (self.cam.0 / CELL).clamp(0, max_x);
        let y0 = (self.cam.1 / CELL).clamp(0, max_y);
        let x1 = ((self.cam.0 + vw - 1) / CELL).clamp(x0, max_x);
        let y1 = ((self.cam.1 + vh - 1) / CELL).clamp(y0, max_y);
        let map_rows: Vec<Value> = (y0..=y1)
            .map(|y| {
                let row: Vec<Value> = (x0..=x1)
                    .map(|x| {
                        let t = self.terr(x, y);
                        Value::String(self.terrain_names.get(t as usize).cloned().unwrap_or_else(|| format!("地形{t}")))
                    })
                    .collect();
                Value::Array(row)
            })
            .collect();
        let objects: Vec<Value> = self
            .objs
            .iter()
            .filter(|(x, y, _, _)| *x >= x0 && *x <= x1 && *y >= y0 && *y <= y1)
            .map(|&(x, y, kind, _)| {
                let name = match kind {
                    0 => "火",
                    1 => "草堆",
                    2 => "燃烧的草堆",
                    _ => "城门/障碍",
                };
                json!({ "x": x, "y": y, "kind": name })
            })
            .collect();
        // 画面上能看到的部队（隐藏/退场的不可见）
        let mut units: Vec<Value> = Vec::new();
        for (i, u) in self.units.iter().enumerate() {
            if !u.visible || u.gone || u.hp <= 0 { continue; }
            let in_view = u.x >= x0 && u.x <= x1 && u.y >= y0 && u.y <= y1;
            let mut st_names: Vec<&str> = Vec::new();
            if u.status & status::POISON != 0 { st_names.push("中毒"); }
            if u.status & status::CONFUSE != 0 { st_names.push("混乱"); }
            if u.status & status::PARALYZE != 0 { st_names.push("束缚"); }
            if u.status & status::SEAL != 0 { st_names.push("封策"); }
            let buff = |v: u8| match v { 0..=2 => "down", 3 => "normal", _ => "up" };
            let shown: Vec<u16> = (0..5u8).map(|k| u.off.value(&self.items, k)).collect();
            let eff: Vec<u32> = (0..5u8).map(|k| self.val(i, k)).collect();
            let b = u.off.base;
            let strategies: Vec<Value> = self
                .known_strategies(i)
                .into_iter()
                .filter_map(|sid| self.strat(sid).map(|s| json!({ "id": sid, "name": s.name, "mp": self.strat_mp(i, sid) })))
                .collect();
            units.push(json!({
                "id": i,
                "name": self.unit_display_name(u.person),
                "side": side_key(u.side),
                "class": job_name(u.job),
                "level": u.level,
                "exp": u.off.exp,
                "hp": u.hp.max(0),
                "max_hp": u.max_hp,
                "mp": u.mp.max(0),
                "max_mp": u.off.mp_max(&self.items),
                "x": u.x,
                "y": u.y,
                "in_view": in_view,
                "acted": u.acted,
                "status": st_names,
                "buffs": {
                    "attack": buff(u.state[0]),
                    "defense": buff(u.state[1]),
                    "spirit": buff(u.state[2]),
                    "agility": buff(u.state[3]),
                    "morale": buff(u.state[4]),
                    "move": buff(u.mv_state),
                },
                "person_stats": {
                    "武力": (b[0] as u32) * 2,
                    "统率": (b[1] as u32) * 2,
                    "智力": (b[2] as u32) * 2,
                    "敏捷": (b[3] as u32) * 2,
                    "运气": (b[4] as u32) * 2,
                },
                "stats_shown": {
                    "攻击力": shown[0],
                    "防御力": shown[1],
                    "精神力": shown[2],
                    "爆发力": shown[3],
                    "士气": shown[4],
                },
                "stats_effective": {
                    "attack": eff[0],
                    "defense": eff[1],
                    "spirit": eff[2],
                    "agility": eff[3],
                    "morale": eff[4],
                },
                "move": self.unit_mp(i),
                "equipment": {
                    "weapon": item_lbl(u.off.weapon),
                    "armor": item_lbl(u.off.armor),
                    "accessory": acc_lbl(u.off.acc),
                },
                "strategies": strategies,
                "terrain": self.terrain_names.get(self.terr(u.x, u.y) as usize).cloned().unwrap_or_default(),
                "terrain_bonus_pct": self.terrain_bonus(u.job, u.x, u.y),
            }));
        }
        let mut extra = serde_json::Map::new();
        match &self.phase {
            Phase::Selected { unit, cells } => {
                let pos = (self.units[*unit].x, self.units[*unit].y);
                extra.insert("selection".into(), json!({
                    "kind": "move",
                    "unit": unit,
                    "move_range": cells_json(cells),
                    "attack_range": cells_json(&self.attack_cells(*unit, pos)),
                }));
            }
            Phase::Peek { unit, cells } => {
                let pos = (self.units[*unit].x, self.units[*unit].y);
                extra.insert("selection".into(), json!({
                    "kind": "peek",
                    "unit": unit,
                    "move_range": cells_json(cells),
                    "attack_range": cells_json(&self.attack_cells(*unit, pos)),
                }));
            }
            Phase::Menu { unit, .. } => {
                let items: Vec<Value> = self.menu_items(*unit).into_iter().map(|(n, ok)| json!({ "name": n, "enabled": ok })).collect();
                extra.insert("menu".into(), json!({ "unit": unit, "selected": self.menu_sel, "items": items }));
            }
            Phase::Targeting { unit, from, cells } => {
                let mut targets: Vec<Value> = Vec::new();
                for &(x, y) in cells {
                    let Some(t) = self.at(x, y) else { continue };
                    let tu = &self.units[t];
                    if !tu.visible || tu.hp <= 0 || !tu.side.hostile(self.units[*unit].side) { continue; }
                    let base = self.damage_base(*unit, t, *from, false);
                    let hit = self.hit_rate_st(*unit, t, tu.status);
                    targets.push(json!({
                        "unit": t,
                        "name": self.unit_display_name(tu.person),
                        "x": x, "y": y,
                        "hp": tu.hp.max(0),
                        "hit_pct": hit,
                        "damage_min": base.saturating_sub(2).max(1),
                        "damage_max": base + 4,
                    }));
                }
                extra.insert("targeting".into(), json!({ "unit": unit, "cells": cells_json(cells), "targets": targets }));
            }
            Phase::StratList { unit, list, .. } => {
                let items: Vec<Value> = list
                    .iter()
                    .enumerate()
                    .map(|(k, &sid)| {
                        let blocked = self.strat_block(*unit, sid);
                        json!({
                            "index": k,
                            "id": sid,
                            "name": self.strat(sid).map(|s| s.name.clone()).unwrap_or_default(),
                            "mp": self.strat_mp(*unit, sid),
                            "usable": blocked.is_none(),
                            "blocked_reason": blocked,
                        })
                    })
                    .collect();
                extra.insert("strategy_menu".into(), json!({ "unit": unit, "selected": self.list_sel, "items": items }));
            }
            Phase::StratTarget { unit, sid, cells, .. } => {
                let st = self.strat(*sid);
                let eff = strategy::effect(*sid);
                let cat = st.map(|s| s.cat).unwrap_or(0);
                let mut targets: Vec<Value> = Vec::new();
                for &(x, y) in cells {
                    let Some(t) = self.at(x, y) else { continue };
                    let tu = &self.units[t];
                    if !tu.visible || tu.hp <= 0 { continue; }
                    let success = self.strat_rate_for(*unit, t, *sid);
                    let mut obj = json!({
                        "unit": t,
                        "name": self.unit_display_name(tu.person),
                        "side": side_key(tu.side),
                        "x": x, "y": y,
                        "hp": tu.hp.max(0),
                        "success_pct": success,
                    });
                    match eff {
                        Effect::Damage(pw) => {
                            let base = self.strat_damage_base(*unit, t, *sid, pw, cat);
                            obj["damage_min"] = json!(base.saturating_sub(2).max(1));
                            obj["damage_max"] = json!(base + 4);
                        }
                        Effect::Instant => {
                            obj["damage_min"] = json!(tu.hp.max(0));
                            obj["damage_max"] = json!(tu.hp.max(0));
                        }
                        Effect::MpDamage(pw) => {
                            let base = self.strat_damage_base(*unit, t, *sid, pw, cat);
                            obj["mp_damage_min"] = json!(base.saturating_sub(2).max(1));
                            obj["mp_damage_max"] = json!(base + 4);
                        }
                        Effect::Status(_, pw) if pw > 0 => {
                            let base = self.strat_damage_base(*unit, t, *sid, pw, cat);
                            obj["damage_min"] = json!(base.saturating_sub(2).max(1));
                            obj["damage_max"] = json!(base + 4);
                        }
                        Effect::Heal(big) => {
                            let i = self.val(*unit, 2) as i32;
                            let h = if big { i / 2 + 70 } else { i / 10 + 40 };
                            obj["heal_min"] = json!(h);
                            obj["heal_max"] = json!(h + 10);
                        }
                        _ => {}
                    }
                    targets.push(obj);
                }
                extra.insert("strategy_target".into(), json!({
                    "unit": unit,
                    "id": sid,
                    "name": st.map(|s| s.name.clone()).unwrap_or_default(),
                    "mp": self.strat_mp(*unit, *sid),
                    "effect": format!("{:?}", eff),
                    "cells": cells_json(cells),
                    "targets": targets,
                }));
            }
            Phase::ToolList { list, .. } => {
                let items: Vec<Value> = list
                    .iter()
                    .enumerate()
                    .map(|(k, &inv)| {
                        let id = self.inventory.get(inv).map(|x| x.0).unwrap_or(0);
                        let count = self.inventory.iter().filter(|x| x.0 == id).count();
                        json!({ "index": k, "name": item_name(&self.items, id), "count": count })
                    })
                    .collect();
                extra.insert("item_menu".into(), json!({ "selected": self.list_sel, "items": items }));
            }
            Phase::ToolTarget { unit, inv, cells, .. } => {
                let id = self.inventory.get(*inv).map(|x| x.0).unwrap_or(0);
                let targets: Vec<Value> = cells
                    .iter()
                    .filter_map(|&(x, y)| self.at(x, y).map(|t| (x, y, t)))
                    .filter(|&(_, _, t)| self.units[t].visible && self.units[t].hp > 0)
                    .map(|(x, y, t)| json!({ "unit": t, "name": self.unit_display_name(self.units[t].person), "side": side_key(self.units[t].side), "x": x, "y": y, "hp": self.units[t].hp.max(0) }))
                    .collect();
                extra.insert("item_target".into(), json!({ "unit": unit, "item": item_name(&self.items, id), "cells": cells_json(cells), "targets": targets }));
            }
            Phase::Deploy => {
                let slots: Vec<Value> = self
                    .deploy_slots
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        json!({
                            "index": i,
                            "x": s.x, "y": s.y,
                            "unit": s.cur_person.map(|p| self.unit_display_name(p)),
                            "fixed": s.fixed,
                            "hidden": s.hidden,
                        })
                    })
                    .collect();
                extra.insert("deploy".into(), json!({ "slots": slots, "selected": self.deploy_sel }));
            }
            Phase::Sys { kind, list, units } => {
                let rows: Vec<Value> = list.rows.iter().map(|(l, r, ok, checked)| json!({ "left": l, "right": r, "enabled": ok, "checked": checked })).collect();
                extra.insert("list".into(), json!({ "kind": kind, "title": list.title, "selected": list.sel, "rows": rows, "unit_ids": units }));
            }
            Phase::Over { won, .. } => {
                extra.insert("result".into(), json!({ "won": won }));
            }
            _ => {}
        }
        if let Some((m, _)) = &self.message {
            extra.insert("message".into(), json!(m));
        }
        if let Some((_, _, m, _)) = &self.popup {
            extra.insert("popup".into(), json!(m));
        }
        let mut v = serde_json::Map::new();
        v.insert("turn".into(), json!(self.turn));
        v.insert("turn_limit".into(), json!(self.turn_limit));
        v.insert("side".into(), json!(side_key(cur_side)));
        v.insert("objective".into(), json!(self.objective));
        v.insert("weather".into(), json!(WEATHER_NAME.get(self.weather_kind as usize).cloned().unwrap_or("")));
        v.insert("phase".into(), json!(phase));
        v.insert("phase_text".into(), json!(phase_text));
        v.insert("cursor".into(), json!({ "x": self.cursor.0, "y": self.cursor.1 }));
        v.insert("camera".into(), json!({ "x": self.cam.0, "y": self.cam.1 }));
        v.insert("view".into(), json!({
            "x": x0, "y": y0, "x2": x1, "y2": y1,
            "cols": self.cols, "rows": self.rows,
        }));
        v.insert("map".into(), json!({ "x0": x0, "y0": y0, "rows": map_rows }));
        if !objects.is_empty() { v.insert("objects".into(), Value::Array(objects)); }
        v.insert("units".into(), Value::Array(units));
        for (k, val) in extra { v.insert(k, val); }
        Value::Object(v)
    }
}
