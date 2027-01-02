//! 首战的相面老人（原版 op10 → FUN_004354f9）与轮次共通记录（原版 SVCMN.E5S：已阅结局，宝物图鉴）。
//! 台词取自提取时从可执行文件导出的 data/TUTOR.TXT（"组|说话人|文字"，0xFFFF = 选项）。
//! 流程：intro → （未看过结局 first / 看过 again）→ ask：是 → yes, s1, （more → s2 → more → s3 → more → s4）, end / 否 → no。
//! 之后结局数 1·2·3+ 时给 ng1/ng2/ng3（Lv +1/+2/+6·+3 或金钱 2000/4000/10000），宝物图鉴集齐则 book（全部宝物或 30000），bye。

use super::{story, Asset, Assets, Engine, Pending, Scene, Sound, Wait};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Debug)]
pub enum Act {
    /// 组内台词（出现选项则停在该处）
    Key(&'static str),
    /// 按选择结果分支
    Branch(Br),
    LevelUp(u8),
    Gold(i32),
    AllTreasure,
    Sound(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub enum Br {
    Main,
    More(u8),
    Ng(u8),
    Book,
}

pub struct Tutor {
    pub lines: HashMap<String, Vec<(u16, String)>>,
    pub queue: VecDeque<Act>,
}

/// 共通记录字符串："c1;结局位;宝物编号们"
/// 轮次共通记录：c1;结局位;宝物图鉴编号们;已看说明位（原版没有的便利功能）
pub fn common_string(endings: u8, book: &[bool], hints: u32) -> String {
    let ids: Vec<String> = book.iter().enumerate().filter(|(_, &b)| b).map(|(i, _)| i.to_string()).collect();
    format!("c1;{endings};{};{hints}", ids.join(","))
}

/// 剧情中给予宝物的阶段（op3d 获得物品 + op59 战斗奖励 + op3e 剧情中穿戴装备，从剧本抽出）：（物品，阶段们）
const TREASURE_STAGES: &[(u8, &[u32])] = &[
    (0x15, &[75, 94]), // 雌雄双股剑
    (0x16, &[53]), // 青釭剑
    (0x17, &[0]), // 倚天剑
    (0x18, &[3]), // 古锭刀
    (0x19, &[96]), // 青龙偃月刀
    (0x1A, &[75, 95]), // 蛇矛
    (0x1B, &[29]), // 方天画戟
    (0x1C, &[17, 69]), // 吕布弓
    (0x1D, &[13, 69]), // 李广弓
    (0x1E, &[78]), // 流星锤
    (0x1F, &[55, 57]), // 双鞭
    (0x20, &[37]), // 金花冠袍
    (0x21, &[23]), // 芭蕉扇
    (0x22, &[45]), // 五火神焰扇
    (0x23, &[81, 107]), // 白羽扇
    (0x24, &[43]), // 七星剑
    (0x25, &[19, 65, 103]), // 圣者宝剑
    (0x2C, &[61]), // 镜铠
    (0x2D, &[19, 47]), // 黄金铠
    (0x2E, &[15, 69, 101]), // 连环铠
    (0x2F, &[11, 53, 83]), // 白银铠
    (0x30, &[55, 57]), // 龙鳞铠
    (0x31, &[9, 21, 69, 103]), // 飞龙道袍
    (0x32, &[51]), // 鹤氅
    (0x33, &[9, 65, 99]), // 漆黑道袍
    (0x34, &[22]), // 凤凰羽衣
    (0x37, &[35, 103]), // 白银盾
    (0x38, &[39]), // 风神盾
    (0x3B, &[23]), // 风火轮
    (0x3C, &[72]), // 爪黄飞电
    (0x3D, &[7]), // 绝影
    (0x3E, &[96]), // 赤兔马
    (0x3F, &[75, 94]), // 的卢
    (0x42, &[66, 77, 92, 103]), // 铁盔
    (0x45, &[73, 105]), // 诸葛巾
    (0x48, &[27]), // 没羽箭
    (0x49, &[61]), // 孙子兵法书
    (0x4A, &[44]), // 孟德新书
    (0x4B, &[55, 57]), // 青囊书
    (0x4C, &[1]), // 太平清领书
    (0x4D, &[55, 57]), // 太平要术书
    (0x4E, &[50]), // 遁甲天书
    (0x4F, &[53]), // 六韬
    (0x50, &[53]), // 三略
    (0x51, &[33]), // 豆袋
    (0x52, &[71, 93]), // 玉玺
    (0x53, &[81, 105]), // 青龙宝玉
    (0x54, &[83, 107]), // 朱雀宝玉
    (0x55, &[87, 109]), // 玄武宝玉
    (0x56, &[85, 111]), // 白虎宝玉
];

impl<A: Assets> Engine<A> {
    /// 宝物物品（+24 区分）
    pub fn is_treasure(&self, id: u8) -> bool {
        self.items.get(id as usize * 25 + 24).is_some_and(|&v| v != 0)
    }

    /// 宝物图鉴更新（原版：获得宝物时记录到 SVCMN）
    pub fn note_treasures(&mut self) {
        let mut ids: Vec<u8> = self.inventory.iter().map(|x| x.0).collect();
        for p in &self.roster {
            if let Some(o) = self.officers.get(p) {
                ids.extend([o.weapon.map(|w| w.0), o.armor.map(|a| a.0), o.acc].into_iter().flatten());
            }
        }
        let mut changed = false;
        for id in ids {
            if (id as usize) < self.book.len() && self.is_treasure(id) && !self.book[id as usize] {
                self.book[id as usize] = true;
                changed = true;
            }
        }
        if changed {
            self.common_out = Some(common_string(self.endings, &self.book, self.hints));
        }
    }

    /// 宝物图鉴（已发现数，总数）
    pub fn book_count(&self) -> (usize, usize) {
        let all: Vec<u8> = (0..0x68u8).filter(|&i| self.is_treasure(i)).collect();
        (all.iter().filter(|&&i| self.book.get(i as usize).copied().unwrap_or(false)).count(), all.len())
    }

    pub fn set_common(&mut self, s: &str) {
        let f: Vec<&str> = s.split(';').collect();
        if f.first() != Some(&"c1") {
            return;
        }
        self.endings = f.get(1).and_then(|v| v.parse().ok()).unwrap_or(0);
        self.hints = f.get(3).and_then(|v| v.parse().ok()).unwrap_or(0);
        for i in f.get(2).unwrap_or(&"").split(',').filter_map(|v| v.parse::<usize>().ok()) {
            if i < self.book.len() {
                self.book[i] = true;
            }
        }
    }

    /// 仓库·加入武将装备中没有的宝物
    pub fn missing_treasures(&self) -> Vec<u8> {
        let mut owned: Vec<u8> = self.inventory.iter().map(|x| x.0).collect();
        for p in &self.roster {
            if let Some(o) = self.officers.get(p) {
                owned.extend([o.weapon.map(|w| w.0), o.armor.map(|a| a.0), o.acc].into_iter().flatten());
            }
        }
        (0..0x68u8).filter(|&id| self.is_treasure(id) && !owned.contains(&id)).collect()
    }

    /// 错过的宝物：持有数量少于应持有数的宝物（物品，首次给予的已过阶段 — 仅缺解锁份则为 None，缺少数量）。
    /// 应持有数 = 已过阶段中剧本（op3d·op59）给予则 1 + 本轮进行了宝物解锁则 1 —
    /// 使开局解锁又通过剧本获得的与中途解锁的一致。虚拟路线（92~）不视为经过了真实路线阶段（64~91）
    pub fn missed_treasures(&self) -> Vec<(u8, Option<u32>, usize)> {
        let n = self.stage;
        let passed = |s: u32| s < n && !(n >= 92 && (64..92).contains(&s));
        let mut owned: Vec<u8> = self.inventory.iter().map(|x| x.0).collect();
        for p in &self.roster {
            if let Some(o) = self.officers.get(p) {
                owned.extend([o.weapon.map(|w| w.0), o.armor.map(|a| a.0), o.acc].into_iter().flatten());
            }
        }
        let mut out = Vec::new();
        for id in (0..0x68u8).filter(|&id| self.is_treasure(id)) {
            let st = TREASURE_STAGES.iter().find(|t| t.0 == id).and_then(|t| t.1.iter().copied().find(|&s| passed(s)));
            let want = st.is_some() as usize + self.hard as usize;
            let have = owned.iter().filter(|&&x| x == id).count();
            if have < want {
                out.push((id, st, want - have));
            }
        }
        out
    }

    /// 宝物送入仓库（武器·防具等级 lv，其他 1）。宝物图鉴也更新
    pub fn give_treasures(&mut self, ids: &[u8], lv: impl Fn(&Self, u8) -> u8) {
        for &id in ids {
            let l = lv(self, id);
            self.inventory.push((id, l));
        }
        self.note_treasures();
    }

    /// 相面老人台词组（TUTOR.TXT）
    pub fn tutor_pages(&mut self, key: &str) -> Result<Vec<story::Page>, Pending> {
        let text = match self.assets.get("TUTOR.TXT") {
            Asset::Pending => return Err(Pending),
            Asset::Ready(d) => String::from_utf8_lossy(&d).to_string(),
            Asset::Missing => String::new(),
        };
        let mut pages = Vec::new();
        for l in text.lines() {
            let mut it = l.splitn(3, '|');
            if let (Some(k), Some(w), Some(t)) = (it.next(), it.next(), it.next()) {
                if k == key {
                    let pid: usize = w.parse().unwrap_or(0x9d);
                    pages.push(self.say(pid, &t.replace("\\n", "\n")));
                }
            }
        }
        Ok(pages)
    }

    /// 一个人的台词页
    pub fn say(&mut self, pid: usize, text: &str) -> story::Page {
        let name = self.persons.get(pid).map(|p| p.name.clone()).unwrap_or_default();
        let face = (pid < self.persons.len()).then(|| self.face_of(pid));
        story::Page { person: Some(pid), face, name, lines: text.split('\n').map(|s| s.to_string()).collect() }
    }

    /// op10：老人开始。资料尚未就绪则 Err
    pub fn start_tutor(&mut self) -> Result<(), Pending> {
        let d = match self.assets.get("TUTOR.TXT") {
            Asset::Pending => return Err(Pending),
            Asset::Ready(d) => d,
            Asset::Missing => return Ok(()),
        };
        let text = String::from_utf8_lossy(&d).to_string();
        let mut lines: HashMap<String, Vec<(u16, String)>> = HashMap::new();
        for l in text.lines() {
            let mut it = l.splitn(3, '|');
            if let (Some(k), Some(w), Some(t)) = (it.next(), it.next(), it.next()) {
                lines.entry(k.to_string()).or_default().push((w.parse().unwrap_or(0x9d), t.replace("\\n", "\n")));
            }
        }
        let first = self.endings == 0;
        let queue: VecDeque<Act> = [Act::Key("intro"), Act::Key(if first { "first" } else { "again" }), Act::Key("ask"), Act::Branch(Br::Main)].into();
        self.tutor = Some(Tutor { lines, queue });
        Ok(())
    }

    fn after_lesson(&self) -> Vec<Act> {
        let mut v = Vec::new();
        let n = self.endings.count_ones() as u8;
        if n > 0 {
            let k = n.min(3);
            v.push(Act::Key(["ng1", "ng2", "ng3"][k as usize - 1]));
            v.push(Act::Branch(Br::Ng(k)));
            v.push(Act::Key("ngend"));
        }
        let (got, all) = self.book_count();
        if all > 0 && got == all {
            v.push(Act::Key("book"));
            v.push(Act::Branch(Br::Book));
        }
        v.push(Act::Key("bye"));
        v
    }

    /// 前进一步。结束时 tutor = None
    pub fn tutor_tick(&mut self) {
        let Some(mut t) = self.tutor.take() else { return };
        let Some(act) = t.queue.pop_front() else {
            return;
        };
        let c = self.choice;
        match act {
            Act::Key(k) => {
                let list = t.lines.get(k).cloned().unwrap_or_default();
                let mut pages = Vec::new();
                let mut choice = None;
                for (who, text) in list {
                    if who == 0xFFFF {
                        choice = Some(text);
                        break;
                    }
                    let pid = who as usize;
                    let name = self.persons.get(pid).map(|p| p.name.clone()).unwrap_or_default();
                    let face = (pid < self.persons.len()).then(|| self.face_of(pid));
                    let ls: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
                    pages.push(story::Page { person: Some(pid), face, name, lines: ls });
                }
                if let Some(ch) = choice {
                    t.queue.push_front(Act::Sound("__choice__"));
                    t.lines.insert("__choice__".into(), vec![(0xFFFF, ch)]);
                }
                if !pages.is_empty() {
                    let (packs, assets) = (&mut self.packs, &mut self.assets);
                    let st = match &mut self.scene {
                        Scene::Battle(b) => {
                            b.ui.speaker_y = None;
                            b.ui.speaker_cell = None;
                            Some(&mut b.ui)
                        }
                        Scene::Story(s) => Some(&mut **s),
                        _ => None,
                    };
                    if let Some(st) = st {
                        if st.show_dialog(packs, assets, pages).is_err() {
                            t.queue.push_front(Act::Key(k));
                            self.tutor = Some(t);
                            return;
                        }
                        self.wait = Wait::Dialog;
                    }
                }
            }
            Act::Sound("__choice__") => {
                let ch = t.lines.get("__choice__").and_then(|v| v.first()).map(|x| x.1.clone()).unwrap_or_default();
                let st = match &mut self.scene {
                    Scene::Battle(b) => Some(&mut b.ui),
                    Scene::Story(s) => Some(&mut **s),
                    _ => None,
                };
                if let Some(st) = st {
                    st.choices = ch.split('\n').filter(|l| !l.is_empty()).map(|l| l.to_string()).collect();
                    st.choice_sel = 0;
                    self.wait = Wait::Choice;
                }
            }
            Act::Sound(name) => self.sounds.push(Sound::Effect(name.into())),
            Act::Branch(b) => {
                let next: Vec<Act> = match b {
                    Br::Main if c == 1 => vec![Act::Key("yes"), Act::Key("s1"), Act::Key("more"), Act::Branch(Br::More(2))],
                    Br::Main => {
                        let mut v = vec![Act::Key("no")];
                        v.extend(self.after_lesson());
                        v
                    }
                    Br::More(n) if c == 1 => {
                        let mut v = vec![Act::Key(["", "", "s2", "s3", "s4"][n as usize])];
                        if n < 4 {
                            v.push(Act::Key("more"));
                            v.push(Act::Branch(Br::More(n + 1)));
                        } else {
                            v.push(Act::Key("end"));
                            v.extend(self.after_lesson());
                        }
                        v
                    }
                    Br::More(_) => {
                        let mut v = vec![Act::Key("end")];
                        v.extend(self.after_lesson());
                        v
                    }
                    // 轮次奖励（原版 FUN_0043699f）：1 次 Lv+1/2000，2 次 Lv+2/4000，3 次以上 Lv+6·Lv+3/10000
                    Br::Ng(k) => {
                        let (yes, no) = (["ng1y", "ng2y", "ng3y"][k as usize - 1], ["ng1n", "ng2n", "ng3n"][k as usize - 1]);
                        let lv = match (k, c) {
                            (1, 1) => Some(1),
                            (2, 1) => Some(2),
                            (3, 1) => Some(6),
                            (3, 2) => Some(3),
                            _ => None,
                        };
                        match lv {
                            Some(l) => vec![Act::Key(yes), Act::Sound("SE39.WAV"), Act::LevelUp(l)],
                            None => vec![Act::Key(no), Act::Sound("SE10.WAV"), Act::Gold([2000, 4000, 10000][k as usize - 1])],
                        }
                    }
                    // 宝物图鉴完成（原版 FUN_00436ed3）：全部宝物或 30000
                    Br::Book if c == 1 => vec![Act::Key("booky"), Act::Sound("SE39.WAV"), Act::AllTreasure, Act::Sound("SE14.WAV")],
                    Br::Book => vec![Act::Key("bookn"), Act::Sound("SE10.WAV"), Act::Gold(30000)],
                };
                for a in next.into_iter().rev() {
                    t.queue.push_front(a);
                }
            }
            Act::LevelUp(n) => {
                let jobs = self.jobs.clone();
                let merit = self.merit_mode;
                let mut o = self.officer(0);
                let old_level = o.level;
                o.level_up(&jobs, n);
                if merit && o.level != old_level {
                    o.recalc_full(&jobs);
                }
                self.officers.insert(0, o.clone());
                if let Scene::Battle(b) = &mut self.scene {
                    if let Some(u) = b.unit_of(0) {
                        let un = &mut b.units[u];
                        un.off = o.clone();
                        un.level = o.level as i32;
                        un.max_hp = o.hp_max(&self.items) as i32;
                        un.hp = un.max_hp;
                        un.mp = o.mp_max(&self.items) as i32;
                    }
                }
            }
            Act::Gold(g) => self.gold = (self.gold + g).min(999_999),
            Act::AllTreasure => {
                for id in 0..0x68u8 {
                    if self.is_treasure(id) {
                        let k = self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
                        self.inventory.push((id, if k < 0x12 { 3 } else { 1 }));
                    }
                }
            }
        }
        if !t.queue.is_empty() {
            self.tutor = Some(t);
        }
    }
}
