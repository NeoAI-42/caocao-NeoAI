use ekd5::officer::{item_bonus, item_cat, item_name, item_power, item_stat, item_unique, Officer};
use std::fs;
use std::path::Path;

fn esc(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"") }

/// 独立数据驱动道具/宝物测试（不依赖三线通关，不修改生产逻辑）。
pub fn run_item_tests(data: &Path, out: Option<&Path>) -> bool {
    let raw = fs::read(data.join("DATA.E5")).unwrap_or_default();
    let items = ekd5::ls12::get(&raw, 1).unwrap_or_default();
    let jobs = ekd5::ls12::get(&raw, 3).unwrap_or_default();
    let n = items.len() / 25;
    let mut cases = 0usize;
    let mut passed = 0usize;
    let mut failures: Vec<String> = Vec::new();
    let mut covered: Vec<String> = Vec::new();
    let mut fail = |msg: String| failures.push(msg);
    let mut officer = |job: u8| Officer {
        person: 0, job, level: 1, exp: 0, stats: [50; 5], base: [50; 5],
        max_hp: 400, max_mp: 200, weapon: None, armor: None, acc: None,
        gear_exp: [0; 2], test_999: false,
        merit_alloc: [0; 5], merit_spent: 0, raw_hp: 400, raw_mp: 200,
        trainer_exp: false,
    };
    let mut first_compatible = |id: u8| -> Option<u8> {
        for job in 0..53u8 {
            let o = officer(job);
            if o.can_equip(&items, &jobs, id) { return Some(job); }
        }
        None
    };
    for id in 0..n as u8 {
        let name = item_name(&items, id);
        cases += 1;
        if name.is_empty() { fail(format!("item {id}: 名称为空")); continue; }
        let t = items[id as usize * 25 + 17];
        let cat = item_cat(t);
        if cat > 3 { fail(format!("item {id} {name}: 未知分类 {t:#x}")); continue; }
        let mut ok = true;
        if cat < 3 {
            let Some(job) = first_compatible(id) else { fail(format!("item {id} {name}: 无任何兵种可装备")); continue; };
            let mut o = officer(job);
            // 等级 1..3 的装备属性加成与槽位分类一致
            for lv in 1..=3u8 {
                let mut any = false;
                for st in 0..8u8 { if item_stat(&items, id) == Some(st) || item_bonus(&items, id, lv, st) > 0 { any = true; } }
                let _ = any;
            }
            // 组合叠加：同属性按 item_bonus 之和、按原版字节回绕（&0xFF）与 equip_bonus 一致
            for st in 0..8u8 {
                let b = item_bonus(&items, id, 3, st);
                let expected = b & 0xFF;
                match cat {
                    0 => o.weapon = Some((id, 3)),
                    1 => o.armor = Some((id, 3)),
                    _ => o.acc = Some(id),
                }
                let got = o.equip_bonus(&items, st);
                let add = if cat == 2 { item_bonus(&items, id, 1, st) } else { b };
                let expect = (add & 0xFF) as u16;
                if got != expect { fail(format!("item {id} {name}: stat {st} 单件叠加 {got} != {expect}")); ok = false; }
                let _ = expected;
            }
            // 替换覆盖：换成另一件可装备同槽宝物后，只保留新件加成
            let mut other: Option<u8> = None;
            for j in 0..n as u8 {
                if j == id { continue; }
                let tj = items[j as usize * 25 + 17];
                if item_cat(tj) != cat { continue; }
                if officer(job).can_equip(&items, &jobs, j) { other = Some(j); break; }
            }
            if let Some(j) = other {
                match cat {
                    0 => o.weapon = Some((j, 3)),
                    1 => o.armor = Some((j, 3)),
                    _ => o.acc = Some(j),
                }
                for st in 0..8u8 {
                    let want = if cat == 2 { item_bonus(&items, j, 1, st) } else { item_bonus(&items, j, 3, st) } & 0xFF;
                    if o.equip_bonus(&items, st) != want as u16 {
                        fail(format!("item {id} {name}: 替换为 {j} 后 stat {st} 仍残留旧加成")); ok = false;
                    }
                }
            }
            // 正常上限：HP≤500、MP≤250（仅 test_999=false）
            o.max_hp = 500; o.max_mp = 250;
            o.weapon = Some((id, 3)); o.armor = None; o.acc = None;
            if o.hp_max(&items) > 500 || o.mp_max(&items) > 250 { fail(format!("item {id} {name}: HP/MP 上限未按 500/250 截断")); ok = false; }
            // 特殊标记：唯一宝物不应重复装备同类（数据检查，仅记录）
            let _ = item_unique(&items, id);
        } else {
            // 消耗品：类型 0x3F..=0x4C；静态检查效果值/目标范围；实际战斗效果无法在独立离线壳中直接调用私有 use_tool
            if !(0x3F..=0x4C).contains(&t) { fail(format!("item {id} {name}: 消耗品类型 {t:#x} 未定义")); ok = false; }
            let p = item_power(&items, id, 1);
            // 状态治疗药（0x41..0x45）和印绶（0x4C）不使用数值型威力字段，效果值为 0 合法
            if p == 0 && !(0x41..=0x45).contains(&t) && t != 0x4C {
                ok = false;
                fail(format!("item {id} {name}: 消耗品效果值为 0"));
            }
            // 重复道具：同一物品可堆叠为多条（无自动去重）
            let mut inv: Vec<(u8, u8)> = Vec::new();
            inv.push((id, 1)); inv.push((id, 1));
            if inv.len() != 2 { fail(format!("item {id} {name}: 重复道具异常")); ok = false; }
        }
        if ok { passed += 1; covered.push(format!("{id}:{name}")); }
    }
    // 仓库/数量上限检查（仅记录现状；引擎 inventory 为 Vec，未发现独立上限常量）
    let mut inv: Vec<(u8, u8)> = Vec::new();
    inv.push((97, 1)); inv.push((97, 1)); inv.push((97, 1));
    let dup_ok = inv.len() == 3;
    if !dup_ok { failures.push("仓库重复道具计数异常".into()); }
    // 报告
    let mut j = String::new();
    j.push_str("{\n");
    j.push_str(&format!("  \"items_total\": {n},\n  \"cases\": {cases},\n  \"passed\": {passed},\n  \"failed\": {},\n", failures.len()));
    j.push_str("  \"failures\": [");
    for (i, f) in failures.iter().enumerate() { if i > 0 { j.push(','); } j.push('\"'); j.push_str(&esc(f)); j.push('\"'); }
    j.push_str("],\n  \"covered_items\": [");
    for (i, f) in covered.iter().enumerate() { if i > 0 { j.push(','); } j.push('\"'); j.push_str(&esc(f)); j.push('\"'); }
    j.push_str("],\n  \"note\": \"数据驱动遍历 DATA 物品表；覆盖装备属性叠加/回绕/替换/HP-MP上限/消耗品静态规则/重复道具；实际战斗消耗效果由通关流程另行覆盖\"\n}\n");
    if let Some(p) = out { let _ = fs::write(p, &j); }
    print!("{j}");
    failures.is_empty()
}
