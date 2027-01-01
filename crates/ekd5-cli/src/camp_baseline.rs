//! 引擎级本阵基准测试：购买、卖出、出击选人。
//! 使用固定旧版存档 fixture + 键盘语义输入，不依赖画布坐标或浏览器 UI 细节。
use ekd5::engine::{assets::DirAssets, key, Engine};
use std::fs;
use std::path::Path;

fn load_camp(data: &Path, fixture: &str) -> Result<Engine<DirAssets>, String> {
    let mut eng = Engine::new(DirAssets::new(data.to_path_buf()));
    eng.movies = false;
    eng.entropy = 0;
    if !eng.restore(fixture) {
        return Err("无法读取基准存档 fixture".into());
    }
    eng.start_loaded();
    for _ in 0..600 {
        eng.tick();
        if let Some(e) = eng.error.take() {
            return Err(format!("引擎错误: {e}"));
        }
        if eng.camp.is_some() {
            return Ok(eng);
        }
    }
    Err(format!("读取 fixture 后未进入本阵（stage={}）", eng.stage))
}

fn press(eng: &mut Engine<DirAssets>, bits: u32) {
    eng.set_input(bits, None, false);
    eng.tick();
    eng.set_input(0, None, false);
    eng.tick();
}

fn check_buy(data: &Path, fixture: &str) -> Result<String, String> {
    let mut eng = load_camp(data, fixture)?;
    let gold0 = eng.gold;
    let inv0 = eng.inventory.len();
    eng.open_shop();
    if eng.equip_ui.as_ref().is_some_and(|u| u.hint) {
        press(&mut eng, key::DECIDE);
    }
    let shop = eng.equip_ui.as_ref().and_then(|u| u.shop.as_ref()).ok_or("打开购买窗口失败")?;
    let ids = shop.ids.clone();
    if ids.is_empty() {
        return Err("购买列表为空".into());
    }
    press(&mut eng, key::DOWN);
    press(&mut eng, key::DECIDE);
    if eng.equip_ui.as_ref().and_then(|u| u.shop.as_ref()).and_then(|s| s.confirm).is_none() {
        return Err("购买确认窗口未打开".into());
    }
    press(&mut eng, key::DECIDE);
    if eng.gold >= gold0 {
        return Err(format!("购买未扣款（gold {} -> {}）", gold0, eng.gold));
    }
    if eng.inventory.len() <= inv0 {
        return Err("购买后装备未发生变化".into());
    }
    Ok(format!("购买道具 {}，金币 {} -> {}", ids[0], gold0, eng.gold))
}

fn check_sell(data: &Path, fixture: &str) -> Result<String, String> {
    let mut eng = load_camp(data, fixture)?;
    eng.inventory.insert(0, (0, 1));
    let gold0 = eng.gold;
    let inv0 = eng.inventory.len();
    eng.open_sell();
    if eng.equip_ui.as_ref().is_some_and(|u| u.hint) {
        press(&mut eng, key::DECIDE);
    }
    press(&mut eng, key::DOWN);
    press(&mut eng, key::DECIDE);
    if eng.equip_ui.as_ref().and_then(|u| u.shop.as_ref()).and_then(|s| s.confirm).is_none() {
        return Err("卖出确认窗口未打开".into());
    }
    press(&mut eng, key::DECIDE);
    if eng.gold <= gold0 {
        return Err(format!("卖出未入账（gold {} -> {}）", gold0, eng.gold));
    }
    if eng.inventory.len() >= inv0 {
        return Err("卖出后仓库物品未减少".into());
    }
    Ok(format!("卖出短剑，金币 {} -> {}", gold0, eng.gold))
}

fn check_sortie(data: &Path, fixture: &str) -> Result<String, String> {
    let mut eng = load_camp(data, fixture)?;
    let rule = eng.camp.as_ref().ok_or("本阵不存在")?.rule.clone();
    let ret = eng.open_sortie(rule, None);
    if let Some(chosen) = ret {
        return Ok(format!("出击无需选择，已确定 {} 人", chosen.len()));
    }
    let n = eng.sortie_ui.as_ref().ok_or("出击选择窗口未打开")?.pids.len();
    if n == 0 {
        return Err("出击候选为空".into());
    }
    for _ in 0..n {
        press(&mut eng, key::DECIDE);
        press(&mut eng, key::RIGHT);
    }
    press(&mut eng, key::DOWN);
    press(&mut eng, key::DECIDE);
    if eng.sortie_ui.is_some() {
        return Err("确认后出击窗口仍未关闭".into());
    }
    let q = eng.quick_save().ok_or("确认后无法获取游戏状态")?;
    let key = "\"sortie_chosen\":";
    let pos = q.find(key).ok_or("状态中没有出击名单")? + key.len();
    let chosen_n = q[pos..].trim_start().strip_prefix('[').and_then(|s| s.find(']').map(|e| s[..e].split(',').filter(|x| !x.trim().is_empty()).count())).unwrap_or(0);
    if chosen_n == 0 {
        return Err("出击名单为空".into());
    }
    Ok(format!("出击候选 {} 人，选定 {} 人", n, chosen_n))
}

pub fn run(data: &Path, fixture_path: &Path) -> bool {
    let fixture = match fs::read_to_string(fixture_path) {
        Ok(x) => x,
        Err(e) => { eprintln!("[camp-baseline] 无法读取 fixture {}: {e}", fixture_path.display()); return false; }
    };
    let mut ok = true;
    for (name, f) in [
        ("购买", check_buy as fn(&Path, &str) -> Result<String, String>),
        ("卖出", check_sell),
        ("选人上场", check_sortie),
    ] {
        match f(data, &fixture) {
            Ok(msg) => println!("[camp-baseline] PASS {name}: {msg}"),
            Err(e) => { eprintln!("[camp-baseline] FAIL {name}: {e}"); ok = false; }
        }
    }
    if ok { println!("[camp-baseline] ALL PASS"); }
    ok
}
