//! 引擎级「人能看到的数据」文字快照（AI 接口 /api/observe 用）。
//! 只输出画面/窗口上可见的信息：剧情选项、战斗观察、本阵/装备/出击/武将信息窗口的标题与列表、队伍与仓库摘要。

use super::*;
use crate::officer::item_name;
use serde_json::{json, Value};

fn list_json(l: &ui::ListBox) -> Value {
    let rows: Vec<Value> = l.rows.iter().map(|(a, b, ok, checked)| json!({ "left": a, "right": b, "enabled": ok, "checked": checked })).collect();
    json!({ "title": l.title, "selected": l.sel, "rows": rows })
}

impl<A: Assets> Engine<A> {
    fn person_name(&self, pid: usize) -> String {
        self.persons.get(pid).map(|p| p.name.chars().filter(|c| !c.is_ascii_digit()).collect::<String>()).unwrap_or_default()
    }

    fn officer_brief(&self, o: &crate::officer::Officer) -> Value {
        let it = |g: Option<(u8, u8)>| match g {
            Some((id, lv)) => format!("{} Lv{}", item_name(&self.items, id), lv),
            None => String::new(),
        };
        json!({
            "name": self.person_name(o.person),
            "class": self.job_names.get(o.job as usize).cloned().unwrap_or_default(),
            "level": o.level,
            "exp": o.exp,
            "hp_max": o.hp_max(&self.items),
            "mp_max": o.mp_max(&self.items),
            "weapon": it(o.weapon),
            "armor": it(o.armor),
            "accessory": o.acc.map(|id| item_name(&self.items, id)).unwrap_or_default(),
        })
    }

    fn roster_json(&self) -> Vec<Value> {
        self.roster.iter().filter_map(|pid| self.officers.get(pid).map(|o| self.officer_brief(o))).collect()
    }

    fn inventory_json(&self, inv: &[(u8, u8)]) -> Vec<Value> {
        let mut agg: Vec<(u8, u8, u32)> = Vec::new();
        for &(id, lv) in inv {
            if let Some(e) = agg.iter_mut().find(|x| x.0 == id && x.1 == lv) { e.2 += 1; } else { agg.push((id, lv, 1)); }
        }
        agg.into_iter().map(|(id, lv, c)| json!({ "item": item_name(&self.items, id), "level": lv, "count": c })).collect()
    }

    fn camp_observe(&self, c: &camp::Camp) -> Value {
        let (view, list) = match &c.view {
            camp::CampView::Field => ("field", None),
            camp::CampView::Menu(l) => ("menu", Some(list_json(l))),
            camp::CampView::Talk(l, _) => ("talk", Some(list_json(l))),
            camp::CampView::Order(_) => ("order", None),
            camp::CampView::Items(l, _) => ("items", Some(list_json(l))),
            camp::CampView::Running => ("running", None),
            camp::CampView::UnlockAsk(_) => ("unlock_ask", None),
            camp::CampView::Saying(..) => ("saying", None),
            camp::CampView::Missed(l, _) => ("missed", Some(list_json(l))),
        };
        let mut v = json!({
            "view": view,
            "gold": self.gold,
            "roster": self.roster_json(),
            "inventory": self.inventory_json(&self.inventory),
        });
        if let Some(l) = list { v["list"] = l; }
        if let Some((id, lv, _)) = c.info {
            v["item_info"] = json!({ "item": item_name(&self.items, id), "level": lv });
        }
        v
    }

    /// 文案里“人能看到的数据”的文字形式（不含画面文字本身——那一份由接口从渲染层取）
    pub fn observe(&self) -> Value {
        let mut out = serde_json::Map::new();
        let mode = match &self.scene {
            Scene::Boot => "boot",
            Scene::Title { .. } => "title",
            Scene::Story(_) if self.camp.is_some() => "camp",
            Scene::Story(_) => "story",
            Scene::Battle(_) => "battle",
            Scene::Over { .. } => "game_over",
            Scene::End { .. } => "ending",
        };
        out.insert("mode".into(), json!(mode));
        match &self.scene {
            Scene::Story(st) if !st.choices.is_empty() => {
                out.insert("choice".into(), json!({ "options": st.choices, "selected": st.choice_sel }));
            }
            Scene::Battle(b) => {
                if !b.ui.choices.is_empty() {
                    out.insert("choice".into(), json!({ "options": b.ui.choices, "selected": b.ui.choice_sel }));
                }
                out.insert("battle".into(), b.observe());
            }
            _ => {}
        }
        if let Some(c) = &self.camp {
            out.insert("camp".into(), self.camp_observe(c));
        }
        if let Some(e) = &self.equip_ui {
            let officer = e.pids.get(e.cur).and_then(|pid| self.officers.get(pid)).map(|o| self.person_name(o.person));
            let kind = match &e.shop {
                Some(s) if s.sell => "equip_sell",
                Some(_) => "shop_buy",
                None => "equip",
            };
            out.insert("window".into(), json!({
                "type": kind,
                "officer": officer,
                "candidates": e.pids.iter().filter_map(|pid| self.officers.get(pid)).map(|o| self.officer_brief(o)).collect::<Vec<_>>(),
                "inventory": self.inventory_json(&self.inventory),
                "confirm": e.shop.as_ref().and_then(|s| s.confirm.map(|(id, n, _)| (id, n))).map(|(id, n)| json!({ "item": item_name(&self.items, id), "quantity": n })),
            }));
        } else if let Some(s) = &self.sortie_ui {
            let nm = |pid: &usize| self.person_name(*pid);
            out.insert("window".into(), json!({
                "type": "sortie",
                "candidates": s.pids.iter().map(nm).collect::<Vec<_>>(),
                "chosen": s.chosen.iter().map(nm).collect::<Vec<_>>(),
                "max": s.rule.max,
                "forced": s.rule.forced.iter().map(nm).collect::<Vec<_>>(),
                "excluded": s.rule.excluded.iter().map(nm).collect::<Vec<_>>(),
            }));
        } else if let Some(i) = &self.info_ui {
            let who = i.list.get(i.cur).and_then(|w| match w {
                info::Who::Unit(u) => match &self.scene { Scene::Battle(b) => Some(self.person_name(b.units[*u].person)), _ => None },
                info::Who::Person(p) => Some(self.person_name(*p)),
            });
            let tab = ["能力", "装备", "策略", "列传", "部队特性"].get(i.tab as usize).unwrap_or(&"");
            out.insert("window".into(), json!({ "type": "info", "who": who, "tab": tab }));
        }
        Value::Object(out)
    }
}
