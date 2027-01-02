//! 本阵（原作 op06 [1, 出击数, 必须出击 ×5, 不可出击 ×5] → 按钮窗口 4 个 FUN_0041c2b2）。
//! 画面右下 50×50 按钮（FUN_0041c4b2）：出击 (440,390) · 装备 (490) · 购买 (540) · 卖出 (590)，图 EKD5.EXE 0x155~0x158。
//! 对话通过点击画面中的武将触发（原作 op2d = 点击的人物是否该武将，事件标志 0x20）。
//! 下一节的块为选项：头部 op07 = 出击，op2d [武将] = 与该武将对话。
//! 出击按钮 → 选择出击武将（FUN_0041aac4）。确定后进入出击块，取消则保持本阵。
//! 价格（原作物品记录 +0x12 = 文件 +19）：购买 ×100（FUN_0040e4c0），卖出 ×75，武器·防具为 ×(等级+1)/2，255 = 不可出售（FUN_0040cc2c）。
//! Web 菜单按钮（或取消键）= 辅助列表（对话对象·查看道具·宝物图鉴等）。
//! 原作的商店·装备画面是 Windows 对话框，因此画面重新制作，规则依照物品表（种类·价格·是否固有）和职业装备可否表。
//! 出击选择（原作 FUN_0041aac4 / FUN_004606b3）：op4a [出击数, 必须 ×5, 不可 ×5]。

use super::assets::Assets;
use super::ui::{ListBox, Pick};
use super::{key, Engine, Scene};
use crate::officer::{item_name, item_stat};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct SortieRule {
    pub max: usize,
    pub forced: Vec<usize>,
    pub excluded: Vec<usize>,
}

impl SortieRule {
    /// 原作 op06/op4a 参数（FUN_00417f55 / FUN_0041aac4）：最大（0 则为 1），必须出击 ×5（0 = 曹操另行处理，无 0xFFFF），
    /// 不可出击 ×5（无 0xFFFF，0 = 曹操不可）
    pub fn from_args(max: i32, list: &[i32]) -> Self {
        let forced = list[..5.min(list.len())].iter().filter(|&&x| x != 0 && x != 0xFFFF).map(|&x| x as usize).collect();
        let excluded = list.get(5..10).unwrap_or(&[]).iter().filter(|&&x| x != 0xFFFF).map(|&x| x as usize).collect();
        Self { max: if max <= 0 || max == 0xFFFF { 1 } else { max as usize }, forced, excluded }
    }
}

#[derive(Clone, Debug)]
pub enum CampView {
    /// 原作画面：点击武将 + 4 个按钮
    Field,
    Menu(ListBox),
    /// 卖出（持有品编号）
    Talk(ListBox, Vec<usize>),
    /// 按钮首次使用时的指示台词中（原作 FUN_0041c4b2：0 卖出，1 购买，2 装备）— 结束后进入该画面
    Order(u8),
    /// 列表 + 每行物品（物品, 等级）
    Items(ListBox, Vec<Option<(u8, u8)>>),
    /// 对话块执行中
    Running,
    /// 宝物解锁：0 许子将劝说台词中 → 选项，1 等待选择 → 回答
    UnlockAsk(u8),
    /// 为显示台词正在获取头像图等（获取后显示台词，之后 true = 宝物解锁选项 / false = 对话结束回本阵）
    Saying(Vec<super::story::Page>, bool),
    /// 漏掉的宝物列表（首行 = 全部领取）+ 每行物品
    Missed(ListBox, Vec<u8>),
}

#[derive(Clone, Debug)]
pub struct Camp {
    pub section: usize,
    pub rule: SortieRule,
    pub view: CampView,
    /// 块头部（op07 出击 / op2d 对话武将）→ 正文位置
    pub depart: Option<usize>,
    pub talks: Vec<(usize, usize)>,
    /// 本次本阵是否已播放按钮指示台词（卖出, 购买, 装备）
    pub ordered: [bool; 3],
    /// 物品信息窗口（原作对话框 167 — 在持有物品列表·宝物图鉴中点击时）：物品, 等级, Exp
    pub info: Option<(u8, u8, Option<u8>)>,
}

/// 本阵按钮（画面 x, 图编号：包 4 内顺序 0 出击 1 卖出 2 购买 3 装备）
pub const CAMP_BTNS: [(i32, usize); 4] = [(440, 0), (490, 3), (540, 2), (590, 1)];
pub const CAMP_BTN_Y: i32 = 390;
/// 本阵按钮文字（按图标编号 k：0 出击 1 卖出 2 购买 3 装备）
const CAMP_LABELS: [&str; 4] = ["出兵", "卖出", "买进", "装备"];

fn menu_box(merit_mode: bool, pool: u32, trainer_avail: bool, trainer_on: bool, trainer_open: bool) -> ListBox {
    let mut m = ListBox::new("本阵", 220);
    m.y = 120;
    for t in ["对话", "装备", "购买", "卖出", "查看道具", "宝物图鉴", "武将情报", "宝物解锁", "漏掉的宝物", "出击"] {
        m.push(t, "", true);
    }
    if merit_mode {
        m.push("功勋分配", format!("{pool}"), true);
    }
    if trainer_avail {
        m.push("金手指", if trainer_on { "开" } else if trainer_open { "开（未修改）" } else { "关" }, true);
    }
    if m.rows.len() == 12 {
        m.y = 100;
    }
    m
}

impl<A: Assets> Engine<A> {
    /// 物品购买价格（原作 FUN_0040e4c0：记录 +0x12 = 文件 +19，×100）
    pub fn item_price(&self, id: u8) -> i32 {
        self.items.get(id as usize * 25 + 19).copied().unwrap_or(0) as i32 * 100
    }

    /// 卖出价格（原作 FUN_0040cc2c：值×300/4，武器·防具为 ×(等级+1)/2）。255 = 不可出售
    pub fn sell_price(&self, id: u8, lv: u8) -> Option<i32> {
        let v = *self.items.get(id as usize * 25 + 19)?;
        if v == 0xFF {
            return None;
        }
        let p = v as i32 * 300 / 4;
        Some(if self.item_type(id) < 0x12 { p * (lv as i32 + 1) / 2 } else { p })
    }

    fn item_type(&self, id: u8) -> u8 {
        self.items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF)
    }

    /// 消耗品（回复等，种类 0x3f..）
    pub fn item_consumable(&self, id: u8) -> bool {
        self.item_type(id) >= 0x3F
    }

    /// 打开本阵（原作 op06 1）
    pub fn open_camp(&mut self, section: usize) {
        let rule = self.camp_rule.clone().unwrap_or(SortieRule { max: 12, forced: vec![], excluded: vec![] });
        let mut depart = None;
        let mut talks = Vec::new();
        if let Some(vm) = self.vm.as_mut() {
            if let Ok(blocks) = vm.blocks(section) {
                for (start, _) in blocks {
                    vm.pc = start;
                    let mut who = None;
                    let mut is_depart = false;
                    while let Ok((op, args)) = vm.fetch() {
                        match op {
                            0 => break,
                            7 => is_depart = true,
                            0x2D => who = args.first().map(|a| a.i() as usize),
                            _ => {}
                        }
                    }
                    let body = vm.pc;
                    if is_depart {
                        depart = Some(body);
                    } else if let Some(p) = who {
                        talks.push((p, body));
                    }
                }
            }
        }
        self.log.push("本阵".into());
        self.last_camp_rule = Some(rule.clone());
        self.camp = Some(Camp { section, rule, view: CampView::Field, depart, talks, ordered: [false; 3], info: None });
    }

    pub(super) fn run_camp_block(&mut self, body: usize, section: usize) {
        if let Some(vm) = self.vm.as_mut() {
            vm.section = section;
            vm.ends.clear();
            vm.pc = body;
            if vm.enter_body(true).is_ok() {
                vm.running = true;
            }
        }
    }

    /// 本阵输入。返回：已处理则 true（脚本暂停）
    pub fn update_camp(&mut self) -> bool {
        // 重新整备用自动存档：该阶段的作战会议画面首次打开时执行一次（原作没有的便利功能）
        if self.camp.is_some() && self.camp_snap.as_ref().is_none_or(|s| s.0 != self.stage) {
            if let Some(q) = self.quick_save() {
                self.camp_snap = Some((self.stage, q));
                self.log.push("重新整备用作战会议存档".into());
            }
        }
        let Some(mut camp) = self.camp.take() else { return false };
        let inp = self.input.clone();
        let tapped = inp.pressed & key::DECIDE != 0 || inp.tap;
        // 菜单确定 SE02 / 取消 SE01（原作 FUN_0043f648）
        if !matches!(camp.view, CampView::Running) {
            if tapped {
                self.sounds.push(super::Sound::Effect("SE02.WAV".into()));
            } else if inp.pressed & key::CANCEL != 0 {
                self.sounds.push(super::Sound::Effect("SE01.WAV".into()));
            }
        }
        // 指示台词结束后进入该画面
        if let CampView::Order(k) = camp.view {
            if self.wait != super::Wait::None {
                self.camp = Some(camp);
                return false;
            }
            camp.view = CampView::Field;
            self.camp_action(k);
        }
        // 获取头像图期间等待后再显示台词（以前第一次按下时没有台词直接关闭，需要按两次）
        if let CampView::Saying(pages, ask) = &camp.view {
            let (pages, ask) = (pages.clone(), *ask);
            if self.wait == super::Wait::None && self.battle_dialog(pages) {
                camp.view = if ask { CampView::UnlockAsk(0) } else { CampView::Running };
            }
            self.camp = Some(camp);
            return false;
        }
        // 宝物解锁：劝说台词 → 选项 → 接受 / 拒绝
        if let CampView::UnlockAsk(step) = camp.view {
            if self.wait != super::Wait::None {
                self.camp = Some(camp);
                return false;
            }
            if step == 0 {
                if let Some(st) = self.ui() {
                    st.choices = vec!["确认解锁（敌军等级 +3）".into(), "取消".into()];
                    st.choice_sel = 1;
                }
                self.wait = super::Wait::Choice;
                camp.view = CampView::UnlockAsk(1);
            } else if self.choice == 1 {
                self.hard = true;
                if !self.unlock_give(&mut camp) {
                    self.hard = false;
                }
            } else {
                let pages = vec![self.say(0, "不，心意领了，\n现在的状态已经足够。"), self.say(157, "这样吗……\n若改变主意，随时叫我。")];
                camp.view = CampView::Saying(pages, false);
            }
            self.camp = Some(camp);
            return false;
        }
        // 对话块结束后回到菜单
        if matches!(camp.view, CampView::Running) {
            if self.vm.as_ref().is_some_and(|v| v.running) || self.wait != super::Wait::None {
                self.camp = Some(camp);
                return false;
            }
            camp.view = CampView::Field;
        }
        if std::mem::take(&mut self.camp_menu) {
            camp.view = CampView::Menu(menu_box(self.merit_mode, self.merit_pool, self.trainer_available(), self.trainer_on, self.trainer_open));
        }
        // 物品信息窗口：点击任意处或取消则关闭
        if camp.info.is_some() {
            if inp.tap || inp.alt || inp.pressed & (key::CANCEL | key::DECIDE) != 0 {
                camp.info = None;
            }
            self.camp = Some(camp);
            return true;
        }
        let persons = self.persons.clone();
        let name = |p: usize| persons.get(p).map(|x| x.name.clone()).unwrap_or_default();
        match camp.view.clone() {
            CampView::Field => {
                // 按钮（原作 FUN_0041c4b2 位置，48×48 图位于窗口 (1,1)）
                let mut act = None;
                let mut talk = None;
                if inp.tap {
                    if let Some((mx, my)) = inp.mouse {
                        for (k, &(bx, _)) in CAMP_BTNS.iter().enumerate() {
                            if mx >= bx && mx < bx + 50 && my >= CAMP_BTN_Y && my < CAMP_BTN_Y + 50 {
                                act = Some(k);
                            }
                        }
                        // 点击武将 → 该武将的对话块（先绘制在前面的人优先）
                        if act.is_none() {
                            if let Scene::Story(st) = &self.scene {
                                let mut hit: Option<(f32, usize)> = None;
                                for a in &st.actors {
                                    let (sx, sy) = st.screen_pos(a.x, a.y);
                                    if mx >= sx && mx < sx + 48 && my >= sy - 64 && my < sy && hit.is_none_or(|h| a.x + a.y > h.0) {
                                        hit = Some((a.x + a.y, a.id));
                                    }
                                }
                                talk = hit.map(|h| h.1);
                            }
                        }
                    }
                } else if inp.pressed & key::CANCEL != 0 || tapped {
                    camp.view = CampView::Menu(menu_box(self.merit_mode, self.merit_pool, self.trainer_available(), self.trainer_on, self.trainer_open));
                }
                if let Some(p) = talk {
                    if let Some(&(_, body)) = camp.talks.iter().find(|t| t.0 == p) {
                        self.sounds.push(super::Sound::Effect("SE02.WAV".into()));
                        let s = camp.section;
                        camp.view = CampView::Running;
                        self.camp = Some(camp);
                        self.run_camp_block(body, s);
                        return false;
                    }
                }
                match act {
                    Some(0) => return self.camp_depart(camp),
                    Some(1) => self.camp_order(&mut camp, 2),
                    Some(2) => self.camp_order(&mut camp, 1),
                    Some(3) => self.camp_order(&mut camp, 0),
                    _ => {}
                }
                if act.is_some() {
                    self.sounds.push(super::Sound::Effect("SE02.WAV".into()));
                }
            }
            CampView::Menu(mut m) => match m.update(&inp, inp.click || tapped) {
                Pick::Row(0) => {
                    let mut l = ListBox::new("和谁交谈？", 260);
                    let mut ps = Vec::new();
                    for (p, _) in &camp.talks {
                        l.push(name(*p), "", true);
                        ps.push(*p);
                    }
                    if ps.is_empty() {
                        l.push("没有可交谈的人", "", false);
                    }
                    camp.view = CampView::Talk(l, ps);
                }
                Pick::Row(1) => {
                    camp.view = CampView::Field;
                    self.camp_order(&mut camp, 2);
                }
                Pick::Row(2) => {
                    camp.view = CampView::Field;
                    self.camp_order(&mut camp, 1);
                }
                Pick::Row(3) => {
                    camp.view = CampView::Field;
                    self.camp_order(&mut camp, 0);
                }
                Pick::Row(4) => {
                    let ids = self.inventory.iter().map(|&(i, l)| Some((i, l))).collect();
                    camp.view = CampView::Items(self.items_box(), ids);
                }
                Pick::Row(5) => {
                    let ids = (0..0x68u8).filter(|&i| self.is_treasure(i)).map(|i| self.book.get(i as usize).copied().unwrap_or(false).then_some((i, 1))).collect();
                    camp.view = CampView::Items(self.book_box(), ids);
                }
                Pick::Row(6) => {
                    // 武将信息（原作对话框 166）
                    let list: Vec<super::info::Who> = self.roster.iter().map(|&p| super::info::Who::Person(p)).collect();
                    camp.view = CampView::Field;
                    self.open_info(list, 0);
                }
                Pick::Row(7) => {
                    if !self.camp_unlock(&mut camp) {
                        camp.view = CampView::Menu(m);
                    }
                }
                Pick::Row(8) => camp.view = self.missed_view(),
                Pick::Row(9) => return self.camp_depart(camp),
                Pick::Row(10) if self.merit_mode => {
                    camp.view = CampView::Field;
                    self.open_merit();
                }
                Pick::Row(k) if self.trainer_available() && k == 10 + usize::from(self.merit_mode) => {
                    camp.view = CampView::Field;
                    self.open_trainer();
                }
                Pick::Cancel => camp.view = CampView::Field,
                _ => camp.view = CampView::Menu(m),
            },
            CampView::Talk(mut l, ps) => match l.update(&inp, inp.click || tapped) {
                Pick::Row(k) => {
                    if let Some(&(_, body)) = camp.talks.iter().find(|t| Some(&t.0) == ps.get(k)) {
                        let s = camp.section;
                        camp.view = CampView::Running;
                        self.camp = Some(camp);
                        self.run_camp_block(body, s);
                        return false;
                    }
                }
                Pick::Cancel => camp.view = CampView::Field,
                Pick::None => camp.view = CampView::Talk(l, ps),
            },
            // 点击行显示物品信息（原作 FUN_004696ed / FUN_0047234c → FUN_0040c2e7）
            CampView::Items(mut l, ids) => match l.update(&inp, inp.click || tapped) {
                Pick::Cancel => camp.view = CampView::Field,
                Pick::Row(k) => {
                    if let Some(&Some((id, lv))) = ids.get(k) {
                        let gear = crate::officer::item_stat(&self.items, id).is_some();
                        camp.info = Some((id, lv, gear.then_some(0)));
                    }
                    camp.view = CampView::Items(l, ids);
                }
                _ => camp.view = CampView::Items(l, ids),
            },
            CampView::Missed(mut l, ids) => match l.update(&inp, inp.click || tapped) {
                Pick::Cancel => camp.view = CampView::Field,
                Pick::Row(k) => {
                    // 按缺少的数量（选择时重新计数）
                    let short: std::collections::HashMap<u8, usize> = self.missed_treasures().into_iter().map(|x| (x.0, x.2)).collect();
                    let pick: Vec<u8> = if k == 0 { ids.clone() } else { ids.get(k - 1).copied().into_iter().collect() };
                    let room = super::equip::STORE_MAX.saturating_sub(self.inventory.len());
                    let take: Vec<u8> = pick.iter()
                        .flat_map(|id| std::iter::repeat(*id).take(short.get(id).copied().unwrap_or(0)))
                        .take(room).collect();
                    if room == 0 {
                        l.footer = "仓库已满，请先腾出空位".into();
                    }
                    if take.is_empty() {
                        camp.view = CampView::Missed(l, ids);
                    } else {
                        // 当时获得时的等级（原作 op3d 自动等级：我方基准等级）
                        let top = self.top_level();
                        self.give_treasures(&take, |e, id| e.script_item_level(id, 0, top));
                        self.sounds.push(super::Sound::Effect("SE14.WAV".into()));
                        let msg = if take.len() == 1 {
                            let n = item_name(&self.items, take[0]);
                            format!("获得了{n}！")
                        } else {
                            format!("获得了 {} 件宝物！", take.len())
                        };
                        self.log.push(format!("漏掉的宝物 {} 件", take.len()));
                        let page = super::story::Page { person: None, face: None, name: String::new(), lines: vec![msg] };
                        camp.view = CampView::Saying(vec![page], false);
                    }
                }
                Pick::None => camp.view = CampView::Missed(l, ids),
            },
            CampView::Running | CampView::Order(_) | CampView::UnlockAsk(_) | CampView::Saying(..) => {}
        }
        self.camp = Some(camp);
        true
    }

    /// 将当前本阵保存为继续游戏存档（load_stage 会在下一战斗阶段作为自动存档使用）
    pub(super) fn keep_depart_save(&mut self) {
        if let Some(q) = self.quick_save() {
            self.depart_save = Some((self.stage, q));
        }
    }

    /// 本阵菜单“宝物解锁”（原作没有的便利功能 — 像宝物图鉴集齐的周目的相面老人 FUN_00436ed3 那样，由许子将赠送宝物）。
    /// 首次由许子将告知“敌人也会变强（本周目敌方等级 +3）”并征求同意。已同意过的周目不再询问直接给予。资料尚未就绪则 false
    pub fn camp_unlock(&mut self, camp: &mut Camp) -> bool {
        // 像原作老人一样给予全部 50 件宝物（不论已持有），每周目仅一次
        if self.hard {
            let page = self.say(157, "宝物已经全部交给您了。\n请为天下善用它们。");
            camp.view = CampView::Saying(vec![page], false);
            return true;
        }
        let pages = vec![
            self.say(157, "曹操大人，借助宝物图鉴的真正力量，\n您可以将所有宝物收入手中。"),
            self.say(157, "但宝物的力量越强，\n敌人也会变得越强。\n（直到结局的所有战斗敌军等级 +3，无法撤销）"),
            self.say(157, "曹操大人，意下如何？\n要接受宝物吗？"),
        ];
        camp.view = CampView::Saying(pages, true);
        true
    }

    /// 给予宝物：老人解放台词（"booky"）后将全部宝物放入仓库（像原作 AllTreasure 那样不论已持有，武器·防具 Lv3，其余 1）。
    /// 仓库 (200) 满时按可容纳数量放入。资料尚未就绪则 false
    fn unlock_give(&mut self, camp: &mut Camp) -> bool {
        let Ok(mut pages) = self.tutor_pages("booky") else { return false };
        let room = super::equip::STORE_MAX.saturating_sub(self.inventory.len());
        let give: Vec<u8> = (0..0x68u8).filter(|&id| self.is_treasure(id)).take(room).collect();
        self.give_treasures(&give, |e, id| if e.items.get(id as usize * 25 + 17).is_some_and(|&k| k < 0x12) { 3 } else { 1 });
        self.sounds.push(super::Sound::Effect("SE39.WAV".into()));
        self.sounds.push(super::Sound::Effect("SE14.WAV".into()));
        self.log.push(format!("宝物解锁 {} 件（敌军等级 +3）", give.len()));
        pages.push(super::story::Page { person: None, face: None, name: String::new(), lines: vec![format!("获得了 {} 件宝物！", give.len()), "直到结局的所有战斗敌军都会变强（敌军等级 +3）。".into()] });
        camp.view = CampView::Saying(pages, false);
        true
    }

    /// 测试·外部用：在本阵打开漏掉的宝物列表
    pub fn open_missed(&mut self) {
        if let Some(mut c) = self.camp.take() {
            c.view = self.missed_view();
            self.camp = Some(c);
        }
    }

    /// 漏掉的宝物列表（已过阶段本应给予但当前没有的宝物）
    fn missed_view(&mut self) -> CampView {
        let list = self.missed_treasures();
        let mut l = ListBox::new("漏掉的宝物（已过阶段·宝物解锁）", 400);
        let mut ids = Vec::new();
        if list.is_empty() {
            l.push("没有漏掉的宝物", "", false);
        } else {
            let total: usize = list.iter().map(|x| x.2).sum();
            l.push(format!("全部领取（{total} 件）"), "", true);
            for &(id, st, k) in &list {
                let name = if k > 1 { format!("{} ×{k}", item_name(&self.items, id)) } else { item_name(&self.items, id) };
                l.push(name, st.map_or("宝物解锁".to_string(), |s| format!("{s}阶段")), true);
                // 每行按缺少数量（相同物品重复多次）
                ids.push(id);
            }
        }
        CampView::Missed(l, ids)
    }

    /// 本阵按钮（原作 FUN_0041c4b2）：本次本阵首次按下时曹操下达指示，负责武将回答“遵命！”后进入该画面。
    /// 负责 = 每章商店资料（DATA.E5[2]）的 +4（卖出·购买），+0（装备“打开仓库！”）
    fn camp_order(&mut self, camp: &mut Camp, k: u8) {
        self.sounds.push(super::Sound::Effect("SE02.WAV".into()));
        if !camp.ordered[k as usize] {
            camp.ordered[k as usize] = true;
            let ki = (self.stage as usize / 2).min(57);
            let rec = self.shops.get(ki * 36..ki * 36 + 4).map(|r| r.to_vec()).unwrap_or_default();
            if rec.len() == 4 {
                let who = if k == 2 { rec[0] as usize | (rec[1] as usize) << 8 } else { rec[2] as usize | (rec[3] as usize) << 8 };
                if who != 0 && who < self.persons.len() && self.roster.contains(&who) {
                    let name = self.persons[who].name.clone();
                    let order = ["去卖出物资！", "去采购物资！", "打开仓库！"][k as usize];
                    let pages = vec![
                        super::story::Page { person: Some(0), face: Some(self.face_of(0)), name: self.persons[0].name.clone(), lines: vec![format!("{name}, {order}")] },
                        super::story::Page { person: Some(who), face: Some(self.face_of(who)), name, lines: vec!["遵命！".into()] },
                    ];
                    if self.battle_dialog(pages) {
                        camp.view = CampView::Order(k);
                        return;
                    }
                }
            }
        }
        self.camp_action(k);
    }

    fn camp_action(&mut self, k: u8) {
        match k {
            0 => self.open_sell(),
            1 => self.open_shop(),
            _ => self.open_equip(),
        }
    }

    /// 出击按钮（原作 FUN_0041aac4）：选择出击武将后进入出击块。没有可选择对象时直接执行
    fn camp_depart(&mut self, mut camp: Camp) -> bool {
        let Some(body) = camp.depart else {
            self.camp = Some(camp);
            return true;
        };
        // 继续游戏用：按下出击瞬间的本阵（原作仅在本阵存档）— 下一战斗阶段开始时导出为自动存档
        camp.view = CampView::Field;
        camp.info = None;
        self.camp = Some(camp);
        self.keep_depart_save();
        let camp = self.camp.take().unwrap();
        let s = camp.section;
        match self.open_sortie(camp.rule.clone(), Some((body, s))) {
            Some(ch) => {
                self.sortie_chosen = Some(ch);
                self.camp = None;
                self.run_camp_block(body, s);
                false
            }
            None => {
                self.camp = Some(camp);
                true
            }
        }
    }

    fn items_box(&self) -> ListBox {
        let mut l = ListBox::new(&format!("持有道具   持有金 {}", self.gold), 400);
        for &(it, lv) in &self.inventory {
            let s = item_stat(&self.items, it).map_or(String::new(), |_| format!("Lv{lv}"));
            l.push(item_name(&self.items, it), s, true);
        }
        if self.inventory.is_empty() {
            l.push("（无）", "", false);
        }
        let ids: Vec<Option<u8>> = self.inventory.iter().map(|x| Some(x.0)).collect();
        self.item_icons(&mut l, &ids);
        l
    }

    /// 列表每行物品图标
    fn item_icons(&self, l: &mut ListBox, ids: &[Option<u8>]) {
        l.icons = ids.iter().map(|id| id.and_then(|i| self.icons.item(&self.items, i, &self.screen.pal))).collect();
    }

    /// 宝物图鉴（原作“至今发现的宝物: n / m”，周目通用）
    fn book_box(&self) -> ListBox {
        let (got, all) = self.book_count();
        let mut l = ListBox::new(&format!("宝物图鉴   至今发现的宝物：{got:2} / {all:2}"), 460);
        let mut ids = Vec::new();
        for id in (0..0x68u8).filter(|&i| self.is_treasure(i)) {
            if self.book.get(id as usize).copied().unwrap_or(false) {
                l.push(item_name(&self.items, id), "", true);
                ids.push(Some(id));
            } else {
                l.push("？？？", "", false);
                ids.push(None);
            }
        }
        self.item_icons(&mut l, &ids);
        l
    }

    pub fn render_camp(&mut self) {
        let Some(f) = self.font.as_ref() else { return };
        let hi = if let Scene::Battle(b) = &self.scene { b.col[0] } else { crate::palette::nearest(&self.screen.pal, [208, 176, 112]) };
        let Some(c) = &self.camp else { return };
        if matches!(c.view, CampView::Running | CampView::UnlockAsk(_) | CampView::Saying(..)) || self.sortie_ui.is_some() {
            return;
        }
        // 4 个按钮（原作窗口 50×50，图 48×48 位于 (1,1)）
        let hires = self.screen.hires;
        let pal = self.screen.pal;
        let pics: Vec<_> = CAMP_BTNS
            .iter()
            .map(|&(_, k)| if hires { self.icons.camp_textless(k, &pal) } else { self.icons.pic(super::icons::CAMP, k, &pal) })
            .collect();
        let inp = self.input.clone();
        let hover_m = super::ui::hover_mouse(&inp);
        let field = matches!(c.view, CampView::Field);
        let hover_btn = hover_m.filter(|_| field).and_then(|(mx, my)| {
            CAMP_BTNS.iter().position(|&(bx, _)| mx >= bx && mx < bx + 50 && my >= CAMP_BTN_Y && my < CAMP_BTN_Y + 50)
        });
        let held = inp.held & (key::DECIDE | key::DRAG) != 0;
        let scr = &mut self.screen;
        for (i, &(bx, k)) in CAMP_BTNS.iter().enumerate() {
            super::story::frame_box(scr, bx, CAMP_BTN_Y, 50, 50);
            let down = held && inp.mouse.is_some_and(|(mx, my)| mx >= bx && mx < bx + 50 && my >= CAMP_BTN_Y && my < CAMP_BTN_Y + 50);
            if let Some(p) = &pics[i] {
                scr.blit(p, bx + 1, CAMP_BTN_Y + 1, Some(0));
            }
            // 清晰文字模式：叠加 draw_text（按系统字形绘制）；原版模式保留图标内位图文字
            if hires {
                super::story::draw_text(scr, f, bx + 9, CAMP_BTN_Y + 18, CAMP_LABELS[k], super::story::TEXT);
            }
            if hover_btn == Some(i) && !down {
                super::ui::hover_frame(scr, bx + 2, CAMP_BTN_Y + 2, 46, 46, crate::palette::nearest(&pal, [82, 101, 119]));
                super::ui::hover_frame(scr, bx + 3, CAMP_BTN_Y + 3, 44, 44, crate::palette::nearest(&pal, [238, 235, 221]));
            }
        }
        let box_ = match &c.view {
            CampView::Menu(l) | CampView::Talk(l, _) | CampView::Items(l, _) | CampView::Missed(l, _) => Some(l),
            CampView::Field | CampView::Running | CampView::Order(_) | CampView::UnlockAsk(_) | CampView::Saying(..) => None,
        };
        if let Some(l) = box_ {
            l.render(scr, f, hi);
        }
        if let Some((id, lv, exp)) = c.info {
            self.draw_item_info(id, lv, exp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camp_menu_adds_merit_entry_only_in_merit_mode() {
        let original = menu_box(false, 123, false, false, false);
        assert_eq!(original.rows.len(), 10);
        assert!(original.rows.iter().all(|r| r.0 != "功勋分配"));
        assert!(original.rows.iter().all(|r| r.0 != "金手指"));
        let merit = menu_box(true, 456, false, false, false);
        assert_eq!(merit.rows.len(), 11);
        assert_eq!(merit.rows[10].0, "功勋分配");
        assert_eq!(merit.rows[10].1, "456");
        assert_eq!(merit.rows[9].0, "出击", "原菜单项索引不应移动");
        let trainer_off = menu_box(false, 0, true, false, false);
        assert_eq!(trainer_off.rows.len(), 11);
        assert_eq!(trainer_off.rows[10].0, "金手指");
        assert_eq!(trainer_off.rows[10].1, "关");
        let trainer_opened = menu_box(false, 0, true, false, true);
        assert_eq!(trainer_opened.rows[10].1, "开（未修改）");
        let both = menu_box(true, 456, true, true, true);
        assert_eq!(both.rows.len(), 12);
        assert_eq!(both.rows[10].0, "功勋分配");
        assert_eq!(both.rows[11].0, "金手指");
        assert_eq!(both.rows[11].1, "开");
    }
}
