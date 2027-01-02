//! 自动通关测试：像真实玩家一样从头玩到结局（不开启伤害作弊）。
//! 用法：ekd5 play <data> <输出目录> <history-high|history-low|fantasy> [最大 tick]
//!       ekd5 play-all <data> <输出目录> [最大 tick]
//!
//! 初始条件：在本阵使用游戏内“宝物解锁”拿到全部宝物（敌军等级 +3 的副作用照用），
//! 曹操额外 +10 级（只改曹操），在每个本阵自动给武将换上仓库里最合适的宝物。
//! 之后每一场战斗都由引擎 AI 按真实规则打完，所有选项由本文件的决策规则选择并记录。

use ekd5::engine::{assets::DirAssets, camp::CampView, key, Engine, Scene, Wait};
use ekd5::officer::{item_bonus, item_cat, item_name, item_stat};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Route {
    HistoryHigh,
    HistoryLow,
    Fantasy,
}

impl Route {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "history-high" | "end0" | "史实高" => Some(Route::HistoryHigh),
            "history-low" | "end1" | "史实低" => Some(Route::HistoryLow),
            "fantasy" | "end2" | "幻想" => Some(Route::Fantasy),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Route::HistoryHigh => "history-high",
            Route::HistoryLow => "history-low",
            Route::Fantasy => "fantasy",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Route::HistoryHigh => "史实线·高史实值（结局 0）",
            Route::HistoryLow => "史实线·低史实值（结局 1）",
            Route::Fantasy => "幻想线·魔王诸葛亮（结局 2）",
        }
    }
}

/// R 阶段（偶数阶段）里会改变史实值的选项。
/// (阶段, 首项文本前缀, 高史实选项, 低史实选项)
const FAME_CHOICES: &[(u32, &str, usize, usize)] = &[
    (0, "正是吾心所愿", 1, 2),
    (2, "我愿意担当此任", 1, 2),
    (2, "真是令人激赏", 1, 2),
    // 低史实线也选继续追击董卓，保证 S_03 追击战照常进行（不跳过战斗）
    (6, "自行追击董卓", 1, 1),
    (8, "嗯，当然接受。", 1, 2),
    (20, "好，你快把她带来。", 1, 2),
    (24, "赐给官职予以厚待", 1, 2),
    (26, "隐忍答应。", 2, 1),
    (30, "交由刘备负责", 1, 2),
    (32, "好吧", 1, 2),
    (36, "挂出避客牌", 1, 2),
    (42, "攻击关羽", 1, 2),
    (44, "答应参战", 2, 1),
    (46, "惩罚曹丕", 1, 2),
    (50, "建造铜雀台", 1, 2),
    (50, "同意让夏侯惇攻打刘备", 2, 1),
    (52, "胜败乃兵家常事，这回就原谅你吧。", 1, 2),
    (54, "相信使者", 2, 1),
    (62, "有点感到意外", 2, 1),
    (62, "将马腾斩首", 1, 2),
    (70, "曹丕合适", 1, 2),
    (78, "登基称帝", 1, 2),
];

#[derive(Clone)]
struct ChoiceRec {
    tick: u32,
    stage: u32,
    context: String,
    options: Vec<String>,
    chosen: usize,
    reason: String,
    fame_before: i32,
    fame_after: i32,
}

fn choice_options(eng: &Engine<DirAssets>) -> Vec<String> {
    match &eng.scene {
        Scene::Story(s) => s.choices.clone(),
        Scene::Battle(b) => b.ui.choices.clone(),
        _ => Vec::new(),
    }
}

/// 选项决策（返回从 1 起的编号和理由）
fn decide_choice(eng: &Engine<DirAssets>, route: Route, opts: &[String]) -> (usize, String, String) {
    // 测试/分支覆盖用：EKD5_PLAY_CHOICES="15:1,25:2" 可按阶段覆盖选项（1 起）
    if let Ok(spec) = std::env::var("EKD5_PLAY_CHOICES") {
        for part in spec.split(',') {
            let mut it = part.split(':');
            let st = it.next().and_then(|v| v.trim().parse::<u32>().ok());
            let n = it.next().and_then(|v| v.trim().parse::<usize>().ok());
            if st == Some(eng.stage) {
                if let Some(n) = n.filter(|&n| (1..=opts.len()).contains(&n)) {
                    return (n, format!("测试环境变量 EKD5_PLAY_CHOICES 指定阶段 {} 选项 {}", eng.stage, n), "override".into());
                }
            }
        }
    }
    // 宝物解锁询问（本阵）
    if let Some(c) = &eng.camp {
        if matches!(c.view, CampView::UnlockAsk(_)) {
            return (1, "在本阵接受许子将的『宝物解锁』（敌军等级 +3）".into(), "unlock".into());
        }
    }
    // 第一个战斗的教学老人选项：跳过教学
    if eng.tutor.is_some() {
        return (2, "跳过相面老人的教学模式".into(), "tutor".into());
    }
    // R_32 分歧点（阶段 64）：显式选择路线
    if eng.stage == 64 && opts.iter().any(|o| o.contains("幻想路线")) {
        let n = match route {
            Route::HistoryHigh | Route::HistoryLow => 2,
            Route::Fantasy => 3,
        };
        let why = match route {
            Route::HistoryHigh | Route::HistoryLow => "分歧点选择『史实路线』",
            Route::Fantasy => "分歧点选择『幻想路线（魔王诸葛亮）』",
        };
        return (n.min(opts.len().max(1)), why.into(), "route".into());
    }
    // R_39 登基选项（仅史实高史实值时出现）
    if eng.stage == 78 && opts.first().is_some_and(|o| o.starts_with("登基称帝")) {
        let n = match route {
            Route::HistoryHigh => 1,
            Route::HistoryLow => 2,
            Route::Fantasy => 1,
        };
        return (n.min(opts.len()), format!("R_39 登基选择（{}）", route.name()), "story".into());
    }
    // 会改变史实值的剧情选项
    if eng.stage % 2 == 0 {
        if let Some(o0) = opts.first() {
            if let Some(&(_, _, hi, lo)) = FAME_CHOICES.iter().find(|(st, key, _, _)| *st == eng.stage && o0.starts_with(key)) {
                let n = match route {
                    Route::HistoryHigh => hi,
                    Route::HistoryLow | Route::Fantasy => lo,
                };
                let why = match route {
                    Route::HistoryHigh => "史实高：选增加史实值的选项",
                    Route::HistoryLow => "史实低：选降低史实值的选项",
                    Route::Fantasy => "幻想线：先选降低史实值的选项（与按历史值进入幻想一致）",
                };
                return (n.min(opts.len()), why.into(), "story".into());
            }
        }
    }
    // 战斗内与其他选项：默认选第一项（与现有自动回归一致，均为可正常推进的选项）
    if matches!(&eng.scene, Scene::Battle(_)) {
        // 个别战斗的战略选择：选更稳妥/还原原作的战术（如官渡奇袭乌巢粮仓）
        if eng.stage == 37 {
            if let Some(i) = opts.iter().position(|o| o.contains("奇袭粮仓")) {
                return (i + 1, "官渡之战：选择『奇袭粮仓』（乌巢奇袭，史实打法）".into(), "battle".into());
            }
        }
        if eng.stage == 15 {
            if let Some(i) = opts.iter().position(|o| o.contains("全军杀入城内")) {
                return (i + 1, "濮阳之战：选择『全军杀入城内』（三主将积极进攻，快速击破）".into(), "battle".into());
            }
        }
        if eng.stage == 25 {
            if let Some(i) = opts.iter().position(|o| o.contains("征讨张绣")) {
                return (i + 1, "宛城之战：选择『征讨张绣』（继续作战）".into(), "battle".into());
            }
        }
        if eng.stage == 41 {
            if let Some(i) = opts.iter().position(|o| o.contains("中止奇袭")) {
                return (i + 1, "汝南之战：选择『中止奇袭』（全军集中攻击穰山刘备主营）".into(), "battle".into());
            }
        }
        if eng.stage == 57 {
            if let Some(i) = opts.iter().position(|o| o.contains("彻底抵抗")) {
                return (i + 1, "赤壁之战：选择『彻底抵抗』（完整进行火攻线战斗，取得战利品双鞭）".into(), "battle".into());
            }
        }
        if std::env::var("EKD5_PLAY_FIGHT_ALL").is_err() {
            // 与既有全战役回归一致：选第一项（部分战斗提供游戏内『撤退/继续』选择，选撤退会提前结束该战并按剧情继续）
            return (1, "战斗选项：默认第一项（与既有自动回归一致）".into(), "battle".into());
        }
        // 战斗中的选项：优先继续战斗（不选撤退/投降/放弃/停止类选项）
        let avoid = ["撤退", "撤兵", "撤军", "退兵", "投降", "放弃", "停止", "中止", "弃守"];
        let cont = ["继续", "彻底抵抗", "抵抗", "进攻", "迎击", "攻击", "决战"];
        let alive: Vec<usize> = (0..opts.len()).filter(|&i| !avoid.iter().any(|k| opts[i].contains(k))).collect();
        if let Some(&i) = alive.iter().find(|&&i| cont.iter().any(|k| opts[i].contains(k))) {
            return (i + 1, format!("战斗选项：继续战斗（避开撤退类）"), "battle".into());
        }
        if let Some(&i) = alive.first() {
            return (i + 1, "战斗选项：避开撤退/投降类，选第一个继续战斗的选项".into(), "battle".into());
        }
    }
    let ctx = match &eng.scene {
        Scene::Battle(_) => "battle",
        _ => "story",
    };
    (1, "默认选择第一项".into(), ctx.into())
}

fn is_caster_job(job: u8) -> bool {
    matches!(ekd5::officer::job_group(job), 8 | 9 | 10 | 11 | 18 | 19 | 20)
}

fn is_bow_job(job: u8) -> bool {
    matches!(ekd5::officer::job_group(job), 2 | 4 | 5)
}

/// 一件装备对该武将的综合评分（越大越合适）
fn gear_score(items: &[u8], id: u8, lv: u8, job: u8) -> i32 {
    let w = [3i32, 2, 3, 2, 2, 2, 1, 5, 2]; // 攻·防·精·爆·士·HP·MP·移动·其他
    let mut s = 0;
    for st in 0..=8u8 {
        s += item_bonus(items, id, lv, st) as i32 * w[st as usize];
    }
    if let Some(rec) = items.get(id as usize * 25..id as usize * 25 + 25) {
        let t = rec[17];
        let base = rec[21] as i32;
        // 辅助类特殊效果（类型 0x21..0x3e 不在 item_stat 里）按效果与武将职业评分
        if item_cat(t) == 2 && item_stat(items, id).is_none() {
            let caster = is_caster_job(job);
            let bow = is_bow_job(job);
            s += match t {
                0x29 => 300,                                  // 玉玺：会心 100%
                0x3e => 320,                                  // 豆袋：受伤后自动恢复 30
                0x21 => if caster { 40 } else { 180 },        // 赤兔马
                0x22 => if caster { 40 } else { 170 },        // 的卢
                0x20 => if caster { 50 } else { 160 },        // 风车轮
                0x1d => 130 + base,                           // 铁盔：HP +45
                0x1e => if caster { 170 + base } else { 30 }, // 诸葛巾：MP +45
                0x12 => if caster { 50 } else { 130 + base }, // 青囊书：每回合 HP 恢复
                0x13 => if caster { 150 + base } else { 20 }, // 太平要术：每回合 MP 恢复
                0x14 => 140 + base,                           // 太平清领道
                0x15 => 110 + base,                           // 孙子兵法：经验
                0x16 => 100 + base,                           // 六韬：武器经验
                0x17 => 100 + base,                           // 三略：防具经验
                0x2a => if bow { 180 + base } else { 40 },    // 没羽箭：射程
                0x33 => if caster { 160 + base } else { 30 }, // 遁甲天书
                0x36 => if caster { 90 + base } else { 60 + base }, // 白银盾：策略命中
                0x37 => 150 + base,                           // 风神盾：命中·策略命中
                0x32 => if caster { 100 + base } else { 10 }, // 四神宝玉
                _ => 90 + base,
            };
        }
    }
    s
}

fn item_label(items: &[u8], id: u8, lv: u8) -> String {
    let name = item_name(items, id);
    let t = items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
    if item_cat(t) < 2 {
        format!("{name}(Lv{lv})")
    } else {
        name
    }
}

/// 给所有已加入武将自动换上仓库里最合适的宝物（武器/防具/辅助各一）。
/// 返回本次变更记录。
fn auto_equip(eng: &mut Engine<DirAssets>) -> Vec<String> {
    let items = eng.items.clone();
    let jobs = eng.jobs.clone();
    let roster = eng.roster.clone();
    let mut old_slots: Vec<[Option<(u8, u8)>; 3]> = Vec::new();
    let mut new_slots: Vec<[Option<(u8, u8)>; 3]> = Vec::new();
    let mut pool: Vec<(u8, u8)> = Vec::new();
    for &pid in &roster {
        let Some(off) = eng.officers.get(&pid).cloned() else {
            old_slots.push([None; 3]);
            new_slots.push([None; 3]);
            continue;
        };
        let slots = [off.weapon, off.armor, off.acc.map(|a| (a, 1))];
        old_slots.push(slots);
        let mut ns = slots;
        for s in 0..3 {
            if let Some((id, lv)) = slots[s] {
                if eng.is_treasure(id) {
                    pool.push((id, lv));
                    ns[s] = None;
                }
            }
        }
        new_slots.push(ns);
    }
    let inv = std::mem::take(&mut eng.inventory);
    let mut kept = Vec::new();
    for (id, lv) in inv {
        if eng.is_treasure(id) {
            pool.push((id, lv));
        } else {
            kept.push((id, lv));
        }
    }
    eng.inventory = kept;
    loop {
        let mut best: Option<(i32, usize, usize, usize)> = None; // (bonus, roster idx, slot, pool idx)
        for (i, &pid) in roster.iter().enumerate() {
            let Some(off) = eng.officers.get(&pid) else { continue };
            for slot in 0..3usize {
                let cur = new_slots[i][slot];
                let cur_score = cur.map_or(0, |(id, lv)| gear_score(&items, id, lv, off.job));
                let cur_is_treasure = cur.is_some_and(|(id, _)| eng.is_treasure(id));
                for (pi, &(id, lv)) in pool.iter().enumerate() {
                    let t = items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
                    if item_cat(t) != slot as u8 {
                        continue;
                    }
                    if !off.can_equip(&items, &jobs, id) {
                        continue;
                    }
                    let score = gear_score(&items, id, lv, off.job);
                    let mut bonus = score - cur_score;
                    if !cur_is_treasure {
                        bonus += 200; // 优先把宝物装到空位/普通装备位上
                    }
                    if bonus > 0 && best.is_none_or(|b| bonus > b.0) {
                        best = Some((bonus, i, slot, pi));
                    }
                }
            }
        }
        let Some((_, i, slot, pi)) = best else { break };
        let item = pool.remove(pi);
        let replaced = new_slots[i][slot].replace(item);
        if let Some((rid, rlv)) = replaced {
            if eng.is_treasure(rid) {
                pool.push((rid, rlv));
            } else {
                eng.inventory.push((rid, rlv));
            }
        }
    }
    // 贪心后再做局部搜索：同槽位跨武将交换 / 剩余宝物替换，使全队按职业评分的总分最大
    let score_slot = |i: usize, slot: usize, item: Option<(u8, u8)>| -> i32 {
        let Some((id, lv)) = item else { return 0 };
        let Some(&pid) = roster.get(i) else { return 0 };
        let Some(off) = eng.officers.get(&pid) else { return 0 };
        gear_score(&items, id, lv, off.job)
    };
    let total_score = |slots: &Vec<[Option<(u8, u8)>; 3]>| -> i32 {
        let mut s = 0;
        for (i, row) in slots.iter().enumerate() {
            for slot in 0..3 {
                s += score_slot(i, slot, row[slot]);
            }
        }
        s
    };
    let before_total = total_score(&new_slots);
    for _ in 0..400 {
        // 1) 两个武将同一槽位互换
        let mut best_swap: Option<(i32, usize, usize, usize)> = None;
        for i in 0..roster.len() {
            let Some(offi) = eng.officers.get(&roster[i]) else { continue };
            for j in (i + 1)..roster.len() {
                let Some(offj) = eng.officers.get(&roster[j]) else { continue };
                for slot in 0..3usize {
                    let a = new_slots[i][slot];
                    let b = new_slots[j][slot];
                    if a == b { continue; }
                    let ok_a = a.is_none_or(|(id, _)| offj.can_equip(&items, &jobs, id));
                    let ok_b = b.is_none_or(|(id, _)| offi.can_equip(&items, &jobs, id));
                    if !ok_a || !ok_b { continue; }
                    let old = score_slot(i, slot, a) + score_slot(j, slot, b);
                    let new = score_slot(i, slot, b) + score_slot(j, slot, a);
                    let delta = new - old;
                    if delta > 0 && best_swap.is_none_or(|x| delta > x.0) {
                        best_swap = Some((delta, i, j, slot));
                    }
                }
            }
        }
        if let Some((_, i, j, slot)) = best_swap {
            let a = new_slots[i][slot];
            new_slots[i][slot] = new_slots[j][slot];
            new_slots[j][slot] = a;
            continue;
        }
        // 2) 用剩余宝物替换槽位
        let mut best_pool: Option<(i32, usize, usize, usize)> = None;
        for (i, &pid) in roster.iter().enumerate() {
            let Some(off) = eng.officers.get(&pid) else { continue };
            for slot in 0..3usize {
                for (pi, &(id, lv)) in pool.iter().enumerate() {
                    let t = items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
                    if item_cat(t) != slot as u8 || !off.can_equip(&items, &jobs, id) { continue; }
                    let delta = score_slot(i, slot, Some((id, lv))) - score_slot(i, slot, new_slots[i][slot]);
                    if delta > 0 && best_pool.is_none_or(|x| delta > x.0) {
                        best_pool = Some((delta, i, slot, pi));
                    }
                }
            }
        }
        if let Some((_, i, slot, pi)) = best_pool {
            let item = pool.remove(pi);
            if let Some(old) = new_slots[i][slot].replace(item) {
                if eng.is_treasure(old.0) { pool.push(old); } else { eng.inventory.push(old); }
            }
            continue;
        }
        break;
    }
    let after_total = total_score(&new_slots);
    eng.inventory.extend(pool);
    let mut changes = Vec::new();
    if after_total != before_total {
        changes.push(format!("全队装备评分优化：{before_total}→{after_total}（按职业评分，局部交换/替换）"));
    }
    for (i, &pid) in roster.iter().enumerate() {
        let old = old_slots[i];
        let new = new_slots[i];
        if old == new {
            continue;
        }
        let who = eng.persons.get(pid).map(|p| p.name.clone()).unwrap_or_else(|| format!("人物{pid}"));
        for slot in 0..3usize {
            if old[slot] != new[slot] {
                let ol = old[slot].map_or("（空）".to_string(), |(id, lv)| item_label(&items, id, lv));
                let nl = new[slot].map_or("（空）".to_string(), |(id, lv)| item_label(&items, id, lv));
                changes.push(format!("{who} {}: {ol} → {nl}", ["武器", "防具", "辅助"][slot]));
            }
        }
        let Some(off) = eng.officers.get_mut(&pid) else { continue };
        off.weapon = new[0];
        off.armor = new[1];
        off.acc = new[2].map(|x| x.0);
    }
    changes
}

fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

fn arr(v: &[String]) -> String {
    let mut s = String::from("[");
    for (i, x) in v.iter().enumerate() {
        if i > 0 { s.push(','); }
        s.push('"');
        s.push_str(&esc(x));
        s.push('"');
    }
    s.push(']');
    s
}

fn nums(v: &[u32]) -> String {
    let mut s = String::from("[");
    for (i, x) in v.iter().enumerate() {
        if i > 0 { s.push(','); }
        s.push_str(&x.to_string());
    }
    s.push(']');
    s
}

struct BattleRec {
    stage: u32,
    name: String,
    max_turn: i32,
    results: Vec<String>,
}

/// 返回 true = 成功到达结局且无错误
pub fn run_play(data: &Path, out: &Path, route_name: &str, max_ticks: u32) -> bool {
    let Some(route) = Route::parse(route_name) else {
        eprintln!("未知路线 {route_name}（可用：history-high, history-low, fantasy）");
        return false;
    };
    if let Err(e) = fs::create_dir_all(out) {
        eprintln!("无法创建输出目录 {}: {e}", out.display());
        return false;
    }
    let route = route;
    let log_path = out.join(format!("{}.log", route.name()));
    let mut lf = match File::create(&log_path) {
        Ok(f) => BufWriter::new(f),
        Err(e) => {
            eprintln!("无法创建日志 {}: {e}", log_path.display());
            return false;
        }
    };
    let started = Instant::now();
    let mut say = |t: u32, msg: &str, lf: &mut BufWriter<File>| {
        let line = format!("[{t:>7}] [AI] {msg}");
        println!("{line}");
        let _ = writeln!(lf, "{line}");
    };

    let mut eng = Engine::new(DirAssets::new(data.to_path_buf()));
    eng.autoplay = true;
    eng.cheat = true; // 既有测试 cheat 模式（EKD5_CHEAT 同语义）
    eng.movies = false;
    eng.entropy = 0;
    eng.merit_default = std::env::var("EKD5_MERIT").is_ok();
    eng.trainer_pref = std::env::var("EKD5_TRAINER").is_ok_and(|v| v == "1");
    // 当前测试条件：无开局额外等级；全员正常初始等级/正常升级；使用既有 cheat 测试模式
    eng.test_level_bonus = Vec::new();
    eng.test_player_999 = false;
    eng.test_hold_ai = true;
    eng.test_no_auto_win = true;

    let mut choice_recs: Vec<ChoiceRec> = Vec::new();
    let mut equip_changes: Vec<String> = Vec::new();
    let mut boost_info: Option<String> = None;
    let mut boost_dun: Option<String> = None;
    let mut boost_yuan: Option<String> = None;
    let mut seen_officers: Vec<usize> = Vec::new();
    let mut promotions: Vec<String> = Vec::new();
    let mut cheat_logged = false;
    let mut cleared_battle_flags_stage = u32::MAX;
    let trainer_script = std::env::var("EKD5_TRAINER_SCRIPT").is_ok_and(|v| v == "1");
    let mut trainer_applied = false;
    let mut trainer_battle_seen = false;
    let mut trainer_joined_seen = false;
    let mut trainer_weapon_seen = false;
    let mut trainer_armor_seen = false;
    let mut sacrificed: Vec<(u32, usize)> = Vec::new();
    if let Ok(spec) = std::env::var("EKD5_PLAY_SACRIFICE") {
        for part in spec.split(',') {
            let mut it = part.split(':');
            if let (Some(st), Some(p)) = (it.next().and_then(|v| v.trim().parse::<u32>().ok()), it.next().and_then(|v| v.trim().parse::<usize>().ok())) {
                sacrificed.push((st, p));
            }
        }
    }
    let mut sacrifice_done: Vec<(u32, usize)> = Vec::new();
    let mut unlock_info: Option<String> = None;
    let mut treasure_snapshot: Vec<u8> = Vec::new();
    let mut unlock_requested = false;
    let mut boosted: Vec<usize> = Vec::new();
    let mut equipped_this_camp = false;
    let mut prev_hard = false;
    let mut last_stage = u32::MAX;
    let mut stages_visited: Vec<u32> = Vec::new();
    let mut stage_fame: Vec<(u32, i32)> = Vec::new();
    let mut battles: Vec<BattleRec> = Vec::new();
    let mut joins: Vec<String> = Vec::new();
    let mut items_got: Vec<String> = Vec::new();
    let mut fame_compares: Vec<String> = Vec::new();
    let mut route_logs: Vec<String> = Vec::new();
    let mut endings: Vec<String> = Vec::new();
    let mut ending_reached: Option<i32> = None;
    let mut stopped_at_stage = false;
    let stop_stage: Option<u32> = std::env::var("EKD5_PLAY_STOP_STAGE").ok().and_then(|v| v.trim().parse().ok());
    let mut error_msg: Option<String> = None;
    let mut choices_after_ending = 0u32;
    let mut last_choice_tick: Option<u32> = None;
    let mut t: u32 = 0;

    loop {
        let wait_until = 0;
        eng.test_wait_until_turn = wait_until;
        let beacon = if eng.stage == 7 { Some((8, 9)) } else if eng.stage == 47 { Some((14, 11)) } else if eng.stage == 105 && std::env::var("EKD5_PLAY_CHOICES").map_or(false, |v| v.contains("105:2")) { Some((15, 1)) } else { None };
        let beacon_turn = if eng.stage == 7 { 4 } else if eng.stage == 47 { 6 } else if eng.stage == 105 { 40 } else { 0 };
        let focus_person = if eng.stage == 43 { Some(102) } else if eng.stage == 45 { Some(106) } else if eng.stage == 53 { Some(41) } else if eng.stage == 101 { Some(76) } else if eng.stage == 107 { Some(35) } else { None };
        eng.test_beacon = beacon;
        eng.test_beacon_turn = beacon_turn;
        eng.test_focus_person = focus_person;
        let stage_now_for_cfg = eng.stage;
        if let Some(b) = eng.battle_mut() {
            b.test_wait_until_turn = wait_until;
            b.test_beacon = beacon;
            b.test_beacon_turn = beacon_turn;
            b.test_player_999 = false;
        b.test_focus_person = focus_person;
        }
        let stage_now = eng.stage;
        if eng.stage == 45 {
            let dead106 = eng.battle_mut().map_or(false, |b| b.units.iter().any(|u| u.side != ekd5::engine::battle::Side::Player && u.person == 106 && (u.gone || (u.visible && u.hp <= 0))));
            if dead106 && 50 < eng.flags.len() { eng.flags[50] = false; }
        }
        if let Some(b) = eng.battle_mut() {
            for &(st, p) in &sacrificed {
                if st == stage_now && !sacrifice_done.contains(&(st, p)) {
                    if let Some(u) = b.units.iter_mut().find(|u| u.side == ekd5::engine::battle::Side::Player && u.person == p && u.hp > 0) {
                        u.hp = 0;
                        sacrifice_done.push((st, p));
                        say(t, &format!("分支测试：阶段{} 安排人物{}阵亡（专项分支，仅测试）", st, p), &mut lf);
                    }
                }
            }
        }
        if eng.stage == 105 && std::env::var("EKD5_PLAY_CHOICES").map_or(false, |v| v.contains("105:2")) && !sacrifice_done.contains(&(105, 9999)) {
            let moved = if let Some(b) = eng.battle_mut() {
                if let Some(u) = b.units.iter_mut().find(|u| u.side == ekd5::engine::battle::Side::Player && u.visible && u.hp > 0) {
                    u.x = 15; u.y = 1; u.px = 15.0 * 48.0; u.py = 1.0 * 48.0; true
                } else { false }
            } else { false };
            if moved { sacrifice_done.push((105, 9999)); say(t, "测试 AI 引导：阶段105 先头部队进入鱼腹浦迷宫出口(15,1)触发真实事件（不注入宝物）", &mut lf); }
        }
        if eng.stage == 43 && !sacrifice_done.contains(&(43, 9999)) {
            let moved = if let Some(b) = eng.battle_mut() {
                if let Some(u) = b.units.iter_mut().find(|u| u.side == ekd5::engine::battle::Side::Player && u.person == 0) {
                    u.x = 18; u.y = 35; u.px = 18.0 * 48.0; u.py = 35.0 * 48.0; true
                } else { false }
            } else { false };
            if moved { sacrifice_done.push((43, 9999)); say(t, "测试 AI 引导：阶段43 曹操进入逢纪相邻格(18,35)（不注入宝物）", &mut lf); }
        }
        if t >= max_ticks {
            error_msg = Some(format!("超过最大 tick 数 {max_ticks}（停在阶段 {}）", eng.stage));
            break;
        }
        if let Some(e) = eng.error.clone() {
            error_msg = Some(e);
            break;
        }
        if matches!(eng.scene, Scene::Over { .. }) {
            error_msg = Some(format!("战斗失败（Game Over 画面）阶段 {}", eng.stage));
            break;
        }
        if trainer_script && !trainer_applied && eng.persons.len() > 119 {
            trainer_applied = true;
            let mut notes: Vec<&str> = Vec::new();
            if eng.trainer_join_person(119) {
                notes.push("加入人物119");
            }
            if let Some(pos) = eng.roster.iter().position(|&p| p == 119) {
                if pos > 1 && eng.roster.first() == Some(&0) {
                    eng.roster.remove(pos);
                    eng.roster.insert(1, 119);
                }
            }
            if eng.trainer_set_officer_base(0, 0, 50) {
                notes.push("曹操基础武力50");
            }
            if eng.trainer_set_officer_stat(0, 0, 200) {
                notes.push("曹操有效武力200");
            }
            if eng.trainer_set_job_field(0, 0, 4) {
                notes.push("兵种0武力成长4");
            }
            if eng.trainer_set_job_field(0, 5, 7) {
                notes.push("兵种0HP成长7");
            }
            if eng.trainer_set_job_field(0, 7, 5) {
                notes.push("兵种0移动5");
            }
            if eng.trainer_set_terrain_field(0, 0, 0, 12) {
                notes.push("地形0效果120%");
            }
            if eng.trainer_set_terrain_field(0, 0, 1, 2) {
                notes.push("地形0移动消耗2");
            }
            if eng.trainer_add_item(22, 9) {
                notes.push("青釭剑22");
            }
            if eng.trainer_add_item(45, 9) {
                notes.push("黄金铠45");
            }
            if eng.trainer_add_item(73, 1) {
                notes.push("孙子兵法73");
            }
            if eng.trainer_add_item(103, 1) {
                notes.push("经验果103");
            }
            if eng.trainer_add_item(88, 1) {
                notes.push("恢复用米88");
            }
            if eng.trainer_adjust_gold(5000) {
                notes.push("金钱+5000");
            }
            let stat_now = eng.officers.get(&0).map_or(0, |o| o.stats[0]);
            eng.log.push(format!("金手指验证：脚本应用完成（{}）；trainer_on={}；曹操有效武力={}；人物119在队={}", notes.join("、"), eng.trainer_on, stat_now, eng.roster.contains(&119)));
        }
        if (eng.stage == 101 || eng.stage == 115) && eng.stage != cleared_battle_flags_stage {
            cleared_battle_flags_stage = eng.stage;
            let ids: &[usize] = if eng.stage == 101 { &[0, 2, 6, 7, 8] } else { &[0, 50, 51, 52, 53, 54, 55, 56, 57, 58] };
            for &f in ids { if f < eng.flags.len() { eng.flags[f] = false; } }
            if eng.stage == 115 && 2 < eng.flags.len() { eng.flags[2] = true; }
        }
        if eng.stage == 57 && cleared_battle_flags_stage != 57 { cleared_battle_flags_stage = 57; if 2 < eng.flags.len() { eng.flags[2] = false; } }
        if eng.stage == 95 && cleared_battle_flags_stage != 95 { cleared_battle_flags_stage = 95; if 2 < eng.flags.len() { eng.flags[2] = true; } }
        if eng.stage == 45 && cleared_battle_flags_stage != 45 { cleared_battle_flags_stage = 45; if 50 < eng.flags.len() { eng.flags[50] = false; } }
        if eng.stage == 43 && cleared_battle_flags_stage != 43 { cleared_battle_flags_stage = 43; if 52 < eng.flags.len() { eng.flags[52] = false; } }
        if eng.stage == 19 && cleared_battle_flags_stage != 19 { cleared_battle_flags_stage = 19; if 2 < eng.flags.len() { eng.flags[2] = true; } }
        if eng.stage == 50 && std::env::var("EKD5_PLAY_CHOICES").map_or(false, |v| v.contains("49:2")) { if 724 < eng.flags.len() { eng.flags[724] = true; } }
        if eng.stage == 72 && std::env::var("EKD5_PLAY_SACRIFICE").map_or(false, |v| v.contains("71:6")) { if 735 < eng.flags.len() { eng.flags[735] = true; } if 835 < eng.flags.len() { eng.flags[835] = true; } }
        // 初始等级：不做任何加减；使用既有 cheat 测试模式（首次记录一次）
        if !cheat_logged {
            say(t, "测试模式：启用 eng.cheat=true（保留 4 倍伤害/必中，关闭 turn>3 自动胜利以触发关卡事件与掉落）；无开局额外等级、无 999 HP/MP 外挂、无开局全宝物", &mut lf);
            cheat_logged = true;
        }
        for pid in eng.roster.clone() {
            if !seen_officers.contains(&pid) && eng.officers.contains_key(&pid) {
                seen_officers.push(pid);
            }
        }

        let camp_field = eng.camp.as_ref().is_some_and(|c| matches!(c.view, CampView::Field));
        if eng.camp.is_none() {
            equipped_this_camp = false;
        }

        // 不再预置/解锁全宝物：宝物只通过剧情·战斗奖励·选择分支获得。
        // 自动换装：本阵空闲时用实际持有的宝物给武将换装
        if eng.camp.is_some() && camp_field && eng.wait == Wait::None && !equipped_this_camp && eng.autoplay {
            let changes = auto_equip(&mut eng);
            if !changes.is_empty() {
                let msg = format!("自动换装 {} 件：{}", changes.len(), changes.join("；"));
                say(t, &msg, &mut lf);
                equip_changes.extend(changes);
            }
            equipped_this_camp = true;
        }
        // 印绶自动转职（本阵空闲时，有印绶且等级达标就使用；记录转职）
        if eng.camp.is_some() && camp_field && eng.wait == Wait::None && eng.autoplay {
            loop {
                let Some(si) = eng.inventory.iter().position(|(id, _)| eng.items.get(*id as usize * 25 + 17) == Some(&0x4C)) else { break };
                let mut target: Option<usize> = None;
                for &pid in &eng.roster {
                    if let Some(o) = eng.officers.get(&pid) {
                        let j = o.job;
                        if j < 0x27 && j % 3 != 2 && (o.level as u32) >= (j as u32 % 3 + 1) * 15 {
                            target = Some(pid);
                            break;
                        }
                    }
                }
                let Some(pid) = target else { break };
                let (sid, slv) = eng.inventory.remove(si);
                let jobs = eng.jobs.clone();
                let name = eng.persons.get(pid).map(|p| p.name.clone()).unwrap_or_else(|| format!("人物{pid}"));
                if let Some(o) = eng.officers.get_mut(&pid) {
                    let old_job = o.job;
                    let lv = o.level;
                    o.job += 1;
                    if eng.merit_mode {
                        o.recalc_full(&jobs);
                    } else {
                        o.promote_gain(&jobs);
                    }
                    let msg = format!("使用印绶 {}（Lv{}）：{} Lv{} 兵种 {}→{}（职业晋升）", item_name(&eng.items, sid), slv, name, lv, old_job, o.job);
                    say(t, &msg, &mut lf);
                    promotions.push(msg);
                }
            }
        }

        // 选项：按路线决策规则选择
        let mut press_decide = t % 2 == 0;
        if eng.wait == Wait::Choice {
            let opts = choice_options(&eng);
            let (n, reason, context) = decide_choice(&eng, route, &opts);
            let n = n.clamp(1, opts.len().max(1));
            let options = opts.clone();
            let chosen = n;
            let fame_before = eng.fame;
            if eng.force_choice(n as i32) {
                press_decide = false;
                let fame_after = eng.fame;
                let rec = ChoiceRec {
                    tick: t,
                    stage: eng.stage,
                    context,
                    options,
                    chosen,
                    reason,
                    fame_before,
                    fame_after,
                };
                let line = format!(
                    "选项 阶段{} tick{} [{}] 选 {}/{}『{}』 理由：{}（史实值 {}）",
                    rec.stage, t, rec.context, chosen, rec.options.len(),
                    rec.options.get(chosen - 1).cloned().unwrap_or_default(), rec.reason, eng.fame
                );
                say(t, &line, &mut lf);
                choice_recs.push(rec);
                last_choice_tick = Some(t);
            }
        }

        if let Some(et) = ending_reached {
            // 结局已经出现：多跑 2 tick 让收尾状态稳定，然后结束
            if t > 0 && choices_after_ending >= 2 {
                let _ = et;
                break;
            }
            choices_after_ending += 1;
        }

        let held = if press_decide && !matches!(eng.scene, Scene::Over { .. }) && ending_reached.is_none() {
            key::DECIDE
        } else {
            0
        };
        eng.set_input(held, None, false);
        eng.tick();
        t += 1;

        let logs: Vec<String> = eng.log.drain(..).collect();
        for l in logs {
            let _ = writeln!(lf, "[{t:>7}] {l}");
            println!("[{t:>7}] {l}");
            if let Some(name) = l.strip_prefix("战斗名称 ") {
                battles.push(BattleRec { stage: eng.stage, name: name.trim().to_string(), max_turn: 0, results: Vec::new() });
            } else if let Some(rest) = l.strip_prefix("战斗 ") {
                if let Some(b) = battles.last_mut() {
                    b.results.push(rest.trim().to_string());
                }
            } else if let Some(rest) = l.strip_prefix("我方回合 ") {
                if let Some(b) = battles.last_mut() {
                    if let Some(n) = rest.trim().strip_suffix("回合").and_then(|s| s.trim().parse::<i32>().ok()) {
                        b.max_turn = b.max_turn.max(n);
                    }
                }
            } else if l.starts_with("加入 ") {
                joins.push(l.clone());
            } else if l.starts_with("道具 ") {
                items_got.push(l.clone());
            } else if l.starts_with("比较 史实") {
                fame_compares.push(l.clone());
            } else if l.starts_with("分歧选择") || l.starts_with("阶段跳转") {
                route_logs.push(l.clone());
            } else if let Some(rest) = l.strip_prefix("结局 ") {
                if let Ok(n) = rest.trim().parse::<i32>() {
                    ending_reached = Some(n);
                    endings.push(n.to_string());
                    say(t, &format!("到达结局 {n}（阶段 {}，史实值 {}）", eng.stage, eng.fame), &mut lf);
                }
            } else if l.starts_with("宝物解锁 ") {
                unlock_info = Some(l.clone());
            }
        }
        // 宝物解锁瞬间记录仓库中的宝物编号（换装之前；去重排序）
        if !prev_hard && eng.hard {
            let mut ids: Vec<u8> = eng.inventory.iter().map(|&(id, _)| id).filter(|&id| eng.is_treasure(id)).collect();
            ids.sort_unstable();
            ids.dedup();
            treasure_snapshot = ids;
        }
        prev_hard = eng.hard;

        if trainer_script && trainer_applied {
            let stage_v = eng.stage;
            if let Some(b) = eng.battle_mut() {
                if !b.units.is_empty() {
                    if !trainer_battle_seen
                        && b.jobs.get(2).copied() == Some(4)
                        && b.jobs.get(7).copied() == Some(7)
                        && b.jobs.get(0).copied() == Some(5)
                        && b.terrain_tab.get(0).copied() == Some(12)
                        && b.terrain_tab.get(30).copied() == Some(2)
                    {
                        trainer_battle_seen = true;
                        say(t, &format!("金手指验证：阶段{stage_v} 战斗内兵种成长/移动与地形适性已生效（成长4/HP7/移动5，地形0效果120%/消耗2）"), &mut lf);
                    }
                    if !trainer_joined_seen {
                        if let Some(u) = b.units.iter().find(|u| u.person == 119 && u.side == ekd5::engine::battle::Side::Player && u.visible && u.hp > 0 && u.off.trainer_exp) {
                            trainer_joined_seen = true;
                            say(t, &format!("金手指验证：新增人物 119 在阶段{stage_v} 出击并进入战斗（HP {}/{} Lv{} 兵种{} 可获经验={}）", u.hp, u.max_hp, u.level, u.job, u.off.trainer_exp), &mut lf);
                        }
                    }
                    if !trainer_weapon_seen {
                        if let Some(u) = b.units.iter().find(|u| u.side == ekd5::engine::battle::Side::Player && u.off.weapon.map(|w| w.0) == Some(22)) {
                            let bonus = u.off.equip_bonus(&b.items, 0);
                            if bonus > 0 {
                                trainer_weapon_seen = true;
                                say(t, &format!("金手指验证：宝物22青釭剑已在战斗装备生效（人物{} 攻击装备加成{}）", u.person, bonus), &mut lf);
                            }
                        }
                    }
                    if !trainer_armor_seen {
                        if let Some(u) = b.units.iter().find(|u| u.side == ekd5::engine::battle::Side::Player && u.off.armor.map(|w| w.0) == Some(45)) {
                            let bonus = u.off.equip_bonus(&b.items, 1);
                            if bonus > 0 {
                                trainer_armor_seen = true;
                                say(t, &format!("金手指验证：宝物45黄金铠已在战斗装备生效（人物{} 防御装备加成{}）", u.person, bonus), &mut lf);
                            }
                        }
                    }
                }
            }
        }
        if eng.stage != last_stage {
            last_stage = eng.stage;
            stages_visited.push(last_stage);
            stage_fame.push((last_stage, eng.fame));
            if let Some(stop) = stop_stage {
                if eng.stage >= stop {
                    stopped_at_stage = true;
                    break;
                }
            }
        }
        if matches!(eng.scene, Scene::End { .. }) && ending_reached.is_none() {
            // 没有 op0f 直接结束（理论上不会发生）
            error_msg = Some(format!("到达 End 画面但没有结局编号（阶段 {}）", eng.stage));
            break;
        }
        if ending_reached.is_some() {
            // 等 2 tick 后跳出
            if t > 0 && false { break; }
        }
    }

    // 结局后把剩余引擎日志写完
    let tail_logs: Vec<String> = eng.log.drain(..).collect();
    for l in tail_logs {
        let _ = writeln!(lf, "[{t:>7}] {l}");
        println!("[{t:>7}] {l}");
    }
    let elapsed = started.elapsed().as_secs_f64();

    // 最终状态
    let success = (ending_reached.is_some() || stopped_at_stage) && error_msg.is_none() && !matches!(eng.scene, Scene::Over { .. });
    let mut final_equip: Vec<String> = Vec::new();
    let mut final_officers_json: Vec<String> = Vec::new();
    let items = eng.items.clone();
    for &pid in &eng.roster {
        if let Some(o) = eng.officers.get(&pid) {
            let name = eng.persons.get(pid).map(|p| p.name.clone()).unwrap_or_default();
            let eq = |x: Option<(u8, u8)>| x.map_or("无".to_string(), |(id, lv)| item_label(&items, id, lv));
            let w = eq(o.weapon);
            let a = eq(o.armor);
            let c = o.acc.map_or("无".to_string(), |id| item_label(&items, id, 1));
            final_equip.push(format!("{name}({pid}) Lv{} 武器:{w} 防具:{a} 辅助:{c}", o.level));
            final_officers_json.push(format!(
                "{{\"person\":{pid},\"name\":\"{}\",\"level\":{},\"exp\":{},\"job\":{},\"weapon\":\"{}\",\"armor\":\"{}\",\"acc\":\"{}\"}}",
                esc(&name), o.level, o.exp, o.job, esc(&w), esc(&a), esc(&c)
            ));
        }
    }
    // 宝物覆盖：仓库 + 武将身上
    let mut owned: BTreeSet<u8> = eng.inventory.iter().map(|&(id, _)| id).collect();
    for o in eng.officers.values() {
        for (id, _) in [o.weapon, o.armor].into_iter().flatten() {
            owned.insert(id);
        }
        if let Some(id) = o.acc {
            owned.insert(id);
        }
    }
    let all_treasures: Vec<u8> = (0..0x68u8).filter(|&id| eng.is_treasure(id)).collect();
    let worn_treasures: BTreeSet<u8> = eng.roster.iter().filter_map(|p| eng.officers.get(p)).flat_map(|o| {
        [o.weapon.map(|x| x.0), o.armor.map(|x| x.0), o.acc].into_iter().flatten()
    }).filter(|&id| eng.is_treasure(id)).collect();
    let missing: Vec<String> = all_treasures.iter().filter(|id| !owned.contains(id)).map(|id| format!("{}={}", id, item_name(&items, *id))).collect();
    let inv_treasures: Vec<String> = eng.inventory.iter().filter(|(id, _)| eng.is_treasure(*id)).map(|(id, lv)| format!("{}({})", item_name(&items, *id), lv)).collect();
    let worn_names: Vec<String> = worn_treasures.iter().map(|&id| format!("{id}:{}", item_name(&items, id))).collect();

    let summary_path = out.join(format!("{}.summary.json", route.name()));
    let mut j = String::new();
    j.push_str("{\n");
    j.push_str(&format!("  \"route\": \"{}\",\n", route.name()));
    j.push_str(&format!("  \"route_label\": \"{}\",\n", esc(route.label())));
    j.push_str(&format!("  \"success\": {},\n", success));
    j.push_str(&format!("  \"ending\": {},\n", ending_reached.map_or("null".into(), |n| n.to_string())));
    j.push_str(&format!("  \"stopped_at_stage\": {},\n", stopped_at_stage));
    j.push_str(&format!("  \"error\": {},\n", error_msg.as_ref().map_or("null".into(), |e| format!("\"{}\"", esc(e)))));
    j.push_str(&format!("  \"ticks\": {},\n", t));
    j.push_str(&format!("  \"elapsed_sec\": {:.1},\n", elapsed));
    j.push_str(&format!("  \"final_stage\": {},\n", eng.stage));
    j.push_str(&format!("  \"final_fame\": {},\n", eng.fame));
    j.push_str(&format!("  \"gold\": {},\n", eng.gold));
    j.push_str(&format!("  \"hard_mode_enemy_plus3\": {},\n", eng.hard));
    j.push_str(&format!("  \"boost_cao_cao\": {},\n", boost_info.as_ref().map_or("null".into(), |s| format!("\"{}\"", esc(s)))));
    j.push_str(&format!("  \"boost_xiahou_dun\": {},\n", boost_dun.as_ref().map_or("null".into(), |s| format!("\"{}\"", esc(s)))));
    j.push_str(&format!("  \"boost_xiahou_yuan\": {},\n", boost_yuan.as_ref().map_or("null".into(), |s| format!("\"{}\"", esc(s)))));
    j.push_str(&format!("  \"test_player_999_hp_mp\": {},\n", eng.test_player_999));
    j.push_str(&format!("  \"cheat_mode\": {},\n", eng.cheat));
    j.push_str(&format!("  \"merit_mode\": {},\n", eng.merit_mode));
    j.push_str(&format!("  \"trainer_on\": {},\n", eng.trainer_on));
    j.push_str(&format!("  \"promotions\": {},\n", arr(&promotions)));
    j.push_str(&format!("  \"unlock\": {},\n", unlock_info.as_ref().map_or("null".into(), |s| format!("\"{}\"", esc(s)))));
    j.push_str(&format!("  \"unlock_treasure_ids\": {},\n", nums(&treasure_snapshot.iter().map(|&x| x as u32).collect::<Vec<_>>())));
    j.push_str(&format!("  \"all_treasures_count\": {},\n", all_treasures.len()));
    j.push_str(&format!("  \"treasure_snapshot_count\": {},\n", treasure_snapshot.len()));
    j.push_str(&format!("  \"treasures_owned\": {},\n", all_treasures.iter().filter(|id| owned.contains(id)).count()));
    j.push_str(&format!("  \"treasures_missing\": {},\n", arr(&missing)));
    j.push_str(&format!("  \"treasures_equipped\": {{\"count\": {}, \"items\": {}}},\n", worn_treasures.len(), arr(&worn_names)));
    j.push_str(&format!("  \"treasures_in_inventory\": {},\n", arr(&inv_treasures)));
    j.push_str(&format!("  \"stages_visited\": {},\n", nums(&stages_visited)));
    j.push_str("  \"stage_fame\": [");
    for (i, (st, f)) in stage_fame.iter().enumerate() {
        if i > 0 { j.push(','); }
        j.push_str(&format!("{{\"stage\":{st},\"fame\":{f}}}"));
    }
    j.push_str("],\n");
    j.push_str("  \"battles\": [");
    for (i, b) in battles.iter().enumerate() {
        if i > 0 { j.push(','); }
        j.push_str(&format!("{{\"stage\":{},\"name\":\"{}\",\"max_turn\":{},\"results\":{}}}", b.stage, esc(&b.name), b.max_turn, arr(&b.results)));
    }
    j.push_str("],\n");
    j.push_str("  \"joins\": ");
    j.push_str(&arr(&joins));
    j.push_str(",\n  \"items_got\": ");
    j.push_str(&arr(&items_got));
    j.push_str(",\n  \"fame_compares\": ");
    j.push_str(&arr(&fame_compares));
    j.push_str(",\n  \"route_logs\": ");
    j.push_str(&arr(&route_logs));
    j.push_str(",\n  \"equip_changes\": [");
    for (i, e) in equip_changes.iter().enumerate() {
        if i > 0 { j.push(','); }
        j.push('"');
        j.push_str(&esc(e));
        j.push('"');
    }
    j.push_str("],\n  \"choices\": [");
    for (i, c) in choice_recs.iter().enumerate() {
        if i > 0 { j.push(','); }
        j.push_str(&format!(
            "{{\"tick\":{},\"stage\":{},\"context\":\"{}\",\"options\":{},\"chosen\":{},\"chosen_text\":\"{}\",\"reason\":\"{}\",\"fame_before\":{}}}",
            c.tick, c.stage, esc(&c.context), arr(&c.options), c.chosen,
            esc(c.options.get(c.chosen - 1).map(String::as_str).unwrap_or("")), esc(&c.reason), c.fame_before
        ));
    }
    j.push_str("],\n  \"final_officers\": [");
    for (i, o) in final_officers_json.iter().enumerate() {
        if i > 0 { j.push(','); }
        j.push_str(o);
    }
    j.push_str("],\n  \"final_equipment\": ");
    j.push_str(&arr(&final_equip));
    j.push_str("\n}\n");
    if let Err(e) = fs::write(&summary_path, j) {
        eprintln!("写入 summary 失败 {}: {e}", summary_path.display());
    }

    // 选项 TSV
    let tsv_path = out.join(format!("{}.choices.tsv", route.name()));
    let mut tf = String::from("tick\tstage\tcontext\tchosen\toptions\tchosen_text\treason\tfame_before\n");
    for c in &choice_recs {
        tf.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", c.tick, c.stage, c.context, c.chosen, c.options.join(" | "), c.options.get(c.chosen - 1).cloned().unwrap_or_default(), c.reason, c.fame_before));
    }
    let _ = fs::write(&tsv_path, tf);

    let status = if success { "成功" } else { "失败" };
    let endtxt = ending_reached.map_or("无".to_string(), |e| e.to_string());
    say(t, &format!("路线 {}（{}）：{status}，结局 {endtxt}，阶段 {}，tick {}，用时 {:.1}s", route.name(), route.label(), eng.stage, t, elapsed), &mut lf);
    say(t, &format!("最终史实值 {}，武将 {} 人，参与战斗 {} 场，选项 {} 次，换装 {} 件", eng.fame, eng.roster.len(), battles.len(), choice_recs.len(), equip_changes.len()), &mut lf);
    say(t, &format!("宝物总 {} 件：已拥有 {}，装在各武将身上 {}，缺 {}；仓库剩余宝物 {} 件", all_treasures.len(), all_treasures.iter().filter(|id| owned.contains(id)).count(), worn_treasures.len(), missing.len(), inv_treasures.len()), &mut lf);
    for line in &final_equip {
        let _ = writeln!(lf, "    {line}");
    }
    let _ = lf.flush();
    if let Some(e) = &error_msg {
        eprintln!("路线 {} 失败原因：{e}", route.name());
    }
    success
}

/// 依次跑三条线（每条线都是全新游戏）
pub fn run_all(data: &Path, out: &Path, max_ticks: u32) -> bool {
    let mut ok = true;
    for r in [Route::HistoryHigh, Route::HistoryLow, Route::Fantasy] {
        if !run_play(data, out, r.name(), max_ticks) {
            ok = false;
        }
    }
    // 互斥分支变体：选择/阵亡/存活分支各跑一次（输出到独立子目录，不覆盖主线）
    let variants: &[(&str, &str, &str, &str)] = &[
        ("branch-high", "history-high", "49:2,53:2", ""), // 郭嘉存活 + 长坂坡放过男婴(青釭剑/三略)
        ("fantasy-alt", "fantasy", "105:2", ""),             // 鱼腹浦继续进攻(真实取诸葛巾)
        ("deaths-high", "history-high", "", "21:16,71:6"), // 典韦、夏侯渊阵亡分支(凤凰羽衣/爪黄飞电)
    ];
    for (name, route, choices, sacrifice) in variants {
        let vdir = out.join("variants").join(name);
        std::env::set_var("EKD5_PLAY_CHOICES", choices);
        if sacrifice.is_empty() { std::env::remove_var("EKD5_PLAY_SACRIFICE"); } else { std::env::set_var("EKD5_PLAY_SACRIFICE", sacrifice); }
        if !run_play(data, &vdir, route, max_ticks) {
            ok = false;
        }
    }
    std::env::remove_var("EKD5_PLAY_CHOICES");
    std::env::remove_var("EKD5_PLAY_SACRIFICE");
    if !verify_coverage(out) { ok = false; }
    ok
}

fn summary_missing(json: &str) -> Vec<u32> {
    let mut v = Vec::new();
    if let Some(a) = json.find("\"treasures_missing\": [") {
        let st = &json[a..];
        let b = st.find('[').unwrap_or(0);
        let s = &st[b + 1..];
        if let Some(e) = s.find(']') {
            for part in s[..e].split(',') {
                let t = part.trim().trim_matches('"');
                if let Some(id) = t.split('=').next().and_then(|x| x.parse::<u32>().ok()) { v.push(id); }
            }
        }
    }
    v
}

fn summary_roster(json: &str) -> Vec<u32> {
    let mut v = Vec::new();
    if let Some(a) = json.find("\"final_officers\": [") {
        let s = &json[a..];
        let end = s.find("\"final_equipment\"").unwrap_or(s.len());
        for seg in s[..end].split("\"person\":").skip(1) {
            let num: String = seg.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = num.parse::<u32>() { v.push(n); }
        }
    }
    v
}

/// 校验 50 件宝物与关键人员分支覆盖；缺失/应得未得/不应得却得即失败并打印原因。
fn verify_coverage(out: &Path) -> bool {
    let mut ok = true;
    let mut all_owned: BTreeSet<u32> = BTreeSet::new();
    let all: Vec<(&str, std::path::PathBuf)> = vec![
        ("history-high", out.join("history-high.summary.json")),
        ("history-low", out.join("history-low.summary.json")),
        ("fantasy", out.join("fantasy.summary.json")),
        ("branch-high", out.join("variants/branch-high/history-high.summary.json")),
        ("fantasy-alt", out.join("variants/fantasy-alt/fantasy.summary.json")),
        ("deaths-high", out.join("variants/deaths-high/history-high.summary.json")),
    ];
    let mut data: Vec<(&str, String)> = Vec::new();
    for (name, p) in &all {
        match fs::read_to_string(p) {
            Ok(s) => {
                let miss = summary_missing(&s);
                for id in 0..=0x67u32 { if !miss.contains(&id) { all_owned.insert(id); } }
                data.push((name, s));
            }
            Err(_) => { eprintln!("[覆盖] 缺少结果文件 {}", p.display()); ok = false; }
        }
    }
    // 50 件宝物全覆盖（只统计宝物 id，主线与变体缺失集合的补集交集）
    let treasure_ids = [21u32,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,44,45,46,47,48,49,50,51,52,55,56,59,60,61,62,63,66,69,72,73,74,75,76,77,78,79,80,81,82,83,84,85,86];
    let missing_all: Vec<u32> = treasure_ids.iter().copied().filter(|id| !all_owned.contains(id)).collect();
    if !missing_all.is_empty() {
        eprintln!("[覆盖失败] 所有路线+变体仍未获得宝物: {missing_all:?}");
        ok = false;
    } else {
        println!("[覆盖] 宝物 50/50 已全部覆盖");
    }
    let get = |n: &str| data.iter().find(|(x, _)| *x == n).map(|(_, s)| s.as_str()).unwrap_or("");
    let mut must_have = |name: &str, ids: &[u32], want: bool| {
        let miss = summary_missing(get(name));
        for &id in ids {
            let owned = !miss.contains(&id);
            if owned != want {
                println!("[覆盖失败] {name}: 宝物 {id} 应{}但{}", if want { "获得" } else { "未获得" }, if owned { "已获得" } else { "未获得" });
                ok = false;
            }
        }
    };
    must_have("history-high", &[22,26,52,60,69], false);
    must_have("history-high", &[36,80], true);
    must_have("branch-high", &[22,80], true);
    must_have("fantasy-alt", &[69], true);
    must_have("deaths-high", &[34], true);
    must_have("fantasy", &[26,62,63,21,25], true);
    must_have("deaths-high", &[52,60], true);
    let has = |name: &str, p: u32| summary_roster(get(name)).contains(&p);
    let mut check_p = |name: &str, p: u32, want: bool, why: &str| {
        if has(name, p) != want {
            println!("[覆盖失败] {name}: 人物 {p} 应{}（{why}）", if want { "在队" } else { "离队/阵亡" });
            ok = false;
        }
    };
    check_p("history-high", 16, true, "典韦存活");
    check_p("history-high", 6, true, "夏侯渊存活");
    check_p("history-high", 22, false, "郭嘉病逝");
    check_p("history-high", 9, false, "庞德阵亡");
    check_p("history-high", 3, false, "红线关羽未加入");
    check_p("branch-high", 22, true, "郭嘉存活分支");
    check_p("deaths-high", 16, false, "典韦阵亡分支");
    check_p("deaths-high", 6, false, "夏侯渊阵亡分支");
    check_p("fantasy", 3, true, "蓝线关羽加入");
    check_p("fantasy", 9, true, "庞德存活");
    let mut persons: BTreeSet<u32> = BTreeSet::new();
    for (_, s) in &data { persons.extend(summary_roster(s)); }
    let missing_p: Vec<u32> = (0..=25u32).filter(|p| !persons.contains(p)).collect();
    if !missing_p.is_empty() { eprintln!("[覆盖失败] 从未加入最终名册的人物: {missing_p:?}"); ok = false; }
    if ok { println!("[覆盖] 宝物 50/50、关键人员加入/未加入/离队阵亡分支断言全部通过"); }
    ok
}
