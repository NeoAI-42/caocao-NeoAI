//! 游戏引擎：脚本 + 画面 + 输入。每 tick（30Hz）`set_input` → `tick` → `render`。
//! 流程：阶段编号 n（原版 0x4baee8）— 偶数 = R_(n/20)((n%20)/2).EEX 剧情，奇数 = S_ 战斗（原版 FUN_0041a35e）。

pub mod assets;
pub mod battle;
pub mod camp;
pub mod duel;
pub mod equip;
pub mod fx;
pub mod icons;
pub mod info;
pub mod merit;
pub mod observe;
pub mod quick;
pub mod reward;
pub mod tutor;
mod raster;
pub mod screen;
pub mod sortie;
pub mod story;
pub mod trainer;
pub mod ui;

use crate::eex;
use crate::font::Font;
use crate::vm::{Arg, Vm, VmError};
use crate::{ls12, palette};
use assets::{Asset, Assets};
use screen::{Pic, Screen, H, W};
use std::collections::HashMap;
use std::rc::Rc;
use story::Story;

pub const TICK_HZ: f32 = 30.0;

/// 输入位
pub mod key {
    pub const DECIDE: u32 = 0x20;
    pub const CANCEL: u32 = 0x40;
    pub const UP: u32 = 0x1000;
    pub const RIGHT: u32 = 0x2000;
    pub const DOWN: u32 = 0x4000;
    pub const LEFT: u32 = 0x8000;
    /// 指针按住（拖动/按压），与键盘确认键 DECIDE 分开，避免按下即确认
    pub const DRAG: u32 = 0x10000;
    /// 键盘：查看信息（替代右键/长按）
    pub const INFO: u32 = 0x20000;
    /// 键盘：切换区域/页签
    pub const TAB: u32 = 0x40000;
    /// 键盘：列表上一页 / 下一页
    pub const PAGEUP: u32 = 0x80000;
    pub const PAGEDOWN: u32 = 0x100000;
}

#[derive(Clone, Default)]
pub struct Input {
    pub held: u32,
    pub pressed: u32,
    pub mouse: Option<(i32, i32)>,
    pub click: bool,
    /// 查看信息（原版右键释放 0x205 — Web：右键点击·长按），仅本 tick
    pub alt: bool,
    /// 像鼠标一样仅悬停即可的指针（不是触摸）
    pub hover: bool,
    /// 本 tick 指针坐标发生变化，避免静止鼠标抢回键盘选择。
    pub mouse_moved: bool,
    /// 指针抬手（轻触·鼠标点击松开），仅本 tick；与键盘 DECIDE 分开，便于选项/弹窗判定位置与取消
    pub tap: bool,
    /// 指针被系统取消（pointercancel）：不要提交拖动/选择
    pub cancel: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Sound {
    Effect(String),
    /// 音效重复（原版 op23 方式 0：SND_LOOP）/ 停止
    EffectLoop(String),
    EffectStop,
    /// 视频（原版 op22：0 LOGO, 1 OPEN, 2 END）
    Movie(String),
    /// 看过结局的记录（原版 op0f → SVCMN.E5S）
    Ending(i32),
    /// CD 音乐曲目编号（原版 op24：参数+2），None = 停止
    Music(Option<i32>),
}

/// Ls12 包缓存
#[derive(Default)]
pub struct Packs {
    files: HashMap<String, (Rc<Vec<u8>>, Vec<ls12::Entry>)>,
}

/// 接收中
#[derive(Debug)]
pub struct Pending;

/// 轮次继承资料：结局时曹操军武将·仓库·金钱
#[derive(serde::Serialize, serde::Deserialize)]
struct Carry {
    officers: Vec<crate::officer::Officer>,
    inventory: Vec<(u8, u8)>,
    gold: i32,
}

impl Packs {
    /// 包 `name` 的第 i 项。Ok(None) = 无
    pub fn get<A: Assets>(&mut self, assets: &mut A, name: &str, i: usize) -> Result<Option<Vec<u8>>, Pending> {
        if !self.files.contains_key(name) {
            match assets.get(name) {
                Asset::Ready(d) => {
                    let e = ls12::entries(&d);
                    self.files.insert(name.to_string(), (d, e));
                }
                Asset::Pending => return Err(Pending),
                Asset::Missing => return Ok(None),
            }
        }
        let (d, e) = &self.files[name];
        Ok(e.get(i).and_then(|&e| ls12::unpack(d, e)))
    }
}

/// 人物（DATA.E5 0 号，32 字节：名字，+13 脸，+15 剧情精灵）
#[derive(Clone, Debug, Default)]
pub struct Person {
    pub name: String,
    pub face: u16,
    pub sprite: u16,
    /// 能力值（+18..22：武力、统率、智力、敏捷、运气）
    pub stats: [u8; 5],
    /// 职业（+26，JOB 表编号）
    pub job: u8,
}

pub enum Scene {
    Boot,
    Title { pic: Pic, t: u32 },
    Story(Box<Story>),
    Battle(Box<battle::Battle>),
    /// 结局后
    End { t: u32 },
    /// 游戏结束（原版 FUN_0042e65c：LOGO.E5[7] + SE40）后选择（0 重来，1 标题）
    Over { pic: Option<Pic>, t: u32, sel: usize },
}

/// 脚本等待状态
#[derive(Debug, Clone, PartialEq)]
pub enum Wait {
    None,
    Ticks(u32),
    Moves,
    Dialog,
    Choice,
    /// 画面亮度目标（0 / 16）
    Fade(u8),
    /// 翻过字幕
    Key,
    /// 视频（Web 播放完后 movie_done）
    Movie,
    /// 直到地图演出（op6b）结束
    Fx,
    /// 直到单挑阶段结束
    Duel,
    /// 章节标题卡（阶段 0 章节号 / 1 标题，tick）
    Chapter(u8, u32),
    /// 等待（按键翻过），结束时 op69 清除字幕
    TicksSkip(u32),
    /// 单挑后经验窗·升级
    DuelExp,
    /// 物品在部队上方浮起的期间（原版 FUN_0045b8fb 8+5 单位），结束时显示“已获得”窗口
    Item(u32),
}

pub struct Engine<A: Assets> {
    pub assets: A,
    pub packs: Packs,
    pub screen: Screen,
    /// Web 请求的战场逻辑视口尺寸（窗口越大显示越多地图；非战斗场景仍用 640×480）
    pub viewport: (i32, i32),
    pub input: Input,
    pub tick: u32,
    /// Web 传入的真实时间（毫秒）— 界面闪烁用；0 则按渲染帧数回退
    pub ui_time_ms: f64,
    pub scene: Scene,
    pub sounds: Vec<Sound>,
    pub log: Vec<String>,
    pub font: Option<Font>,
    pub persons: Vec<Person>,
    pub stage: u32,
    pub vm: Option<Vm>,
    pub wait: Wait,
    pub flags: Vec<bool>,
    pub choice: i32,
    pub error: Option<String>,
    enter_after_choice: bool,
    /// 上一 IF 结果（op03 = ELSE）
    last_if: bool,
    /// 职业表 / 地形表（DATA.E5 3, 4）
    pub jobs: Rc<Vec<u8>>,
    pub terrain_tab: Rc<Vec<u8>>,
    /// 曹操军武将（按 op3b 加入的顺序）
    pub roster: Vec<usize>,
    /// 曹操军武将能力（战斗之间保持）
    pub officers: HashMap<usize, crate::officer::Officer>,
    /// DATA.E5[0] 原始资料，物品表
    pub person_data: Rc<Vec<u8>>,
    /// 读取的武将等级（资料加载后应用）
    pending_offs: Vec<(usize, u8, u8, Option<(u8, u8)>, Option<(u8, u8)>, Option<u8>, [u8; 2], Option<(u8, [u16; 5], u16, u16, Option<[u8; 5]>)>, Option<([u8; 5], u32, u16, u16)>)>,
    /// 金手指：快照恢复时标记可获经验的人物
    pending_trainer_exp: Vec<usize>,
    pub items: Rc<Vec<u8>>,
    /// 各章（剧情阶段）商店列表（DATA.E5[2]，36 字节 × 58：u16 武器商主人，u16 道具商主人，武器·防具 16，道具 16，0xFF 无 — 原版 FUN_0041dd5e / FUN_0040e13c）
    pub shops: Rc<Vec<u8>>,
    pub strategies: Rc<Vec<crate::strategy::Strategy>>,
    /// 金钱，持有物品（物品，等级），名声（op3a 2）
    pub gold: i32,
    pub inventory: Vec<(u8, u8)>,
    /// 物品演出后显示的文字
    item_msg: Option<String>,
    pub fame: i32,
    /// 等待通过 op11 移动阶段
    jump_stage: Option<usize>,
    vm_drop: bool,
    /// 脸状态（原版 DAT_004baee8+0x11, op20）：低 4 位曹操装束，0x10 第 35 号，0x20 第 8 号，0x40 第 4 号，0x80 夏侯惇双眼
    pub face_state: u8,
    /// 章节编号 −1（原版 +6，op67）：2 以上则为年老的曹操脸
    pub chapter: u8,
    /// 更换人物图像（原版 op35，武将记录 +2）
    pub sprite_over: std::collections::BTreeMap<usize, u16>,
    /// 轮次共通记录（原版 SVCMN.E5S）：已阅结局位，宝物图鉴
    pub endings: u8,
    pub book: Vec<bool>,
    /// 已看说明（info::HINT_*）— 随轮次共通记录一起保存
    pub hints: u32,
    /// 武将信息窗（原版对话框 166）
    pub info_ui: Option<info::InfoUi>,
    /// 功勋模式（可选增强）：本存档是否启用
    pub merit_mode: bool,
    /// 共享功勋池（未分配）
    pub merit_pool: u32,
    /// 已发放功勋的阶段号（同一阶段只发一次）
    pub merit_claimed: Vec<u32>,
    /// 本阵“功勋分配”窗口
    pub merit_ui: Option<merit::MeritUi>,
    /// 最近一次战后功勋流水（仅显示用，不入存档）
    pub last_merit_award: Option<merit::MeritAward>,
    /// Web/CLI 偏好：新游戏是否默认启用功勋模式（不写入存档）
    pub merit_default: bool,
    /// 金手指：已做过实际修改（存档持久化；未修改时 false = 原版）
    pub trainer_on: bool,
    /// 金手指：本次会话已打开但尚未实际修改（不写入存档）
    pub trainer_open: bool,
    /// 金手指：打开时暂存的修改前存档，首次实际修改时交给宿主备份
    pub(crate) trainer_pending_backup: Option<String>,
    /// 金手指：首次修改时产生的“打开前备份”存档（Web 取走）
    pub trainer_backup_out: Option<String>,
    /// 本阵“金手指”窗口
    pub trainer_ui: Option<trainer::TrainerUi>,
    /// 标题确认也可用于启动已恢复的阶段存档（CLI / 测试页）。
    restored_stage: bool,
    /// Web 要保存的共通记录
    pub common_out: Option<String>,
    pub tutor: Option<tutor::Tutor>,
    /// 图标（ICONS.BIN）
    pub icons: Rc<icons::Icons>,
    /// 打开全图（Web 按钮）
    pub minimap_on: bool,
    /// 移动范围格子上显示地形适性%（Web 设置，默认开）
    pub terrain_pct_on: bool,
    /// 职业名称（JOBS.TXT，原版表 0x496200）
    pub job_names: Rc<Vec<String>>,
    /// 地形名称（TERRAIN.TXT）
    pub terrain_names: Rc<Vec<String>>,
    /// 已预载的 MCALL 编号（op6b）
    mcall_loaded: Option<u8>,
    /// 待读取的中途存档
    quick: Option<quick::QuickSave>,
    /// 当前背景音乐（用于中途存档）
    music_now: Option<i32>,
    /// 读取后要打开的本阵节
    pending_camp: Option<usize>,
    /// 最后的剧情场景图像（op27 方式，值）— 用于中途存档
    pub last_map: Option<(i32, i32)>,
    /// 读取后要重绘的场景图像
    pending_map: Option<(i32, i32)>,
    pending_actors: Vec<(usize, u16, i32, i32, i32, i32)>,
    icons_loaded: bool,
    /// 可播放视频的环境（Web）
    pub movies: bool,
    logo_shown: bool,
    /// 本阵
    pub camp: Option<camp::Camp>,
    pub camp_rule: Option<camp::SortieRule>,
    camp_pending: bool,
    /// Web 菜单按钮：打开本阵辅助菜单
    pub camp_menu: bool,
    /// 随机种子（Web 用时间给出，0 = 测试用固定）。原版每场战斗用 GetTickCount 作种子（FUN_00482060）
    pub entropy: u32,
    /// 章节标题卡的第二个字段（标题）
    card_title: Option<duel::Mask>,
    /// 正在处理单挑结束（op5f）
    duel_ending: bool,
    /// 测试：在下次检查时无视条件执行该事件块
    pub force_block: Option<usize>,
    /// MARK.E5（条形花纹等，战斗外也用）
    pub mark_data: Rc<Vec<u8>>,
    /// 选择出击
    pub sortie_ui: Option<sortie::SortieUi>,
    /// 装备画面（原版对话框 328）
    pub equip_ui: Option<equip::EquipUi>,
    /// 物品·策略·列传说明（IMSG.E5，216 字节记录）
    pub imsg: Option<Rc<Vec<u8>>>,
    /// 要显示战斗名称图像的战斗编号（IMSG 250+编号，原版 FUN_0044bfc3 → FUN_0044f0xx）
    battle_title: Option<usize>,
    /// 显示战斗名称期间（tick，原亮度）
    title_t: Option<(u32, u8)>,
    /// 出击画面排序（原版全局 DAT_00498c30 / DAT_00498c3c）
    sortie_sort: (u8, u8),
    sortie_rule: Option<camp::SortieRule>,
    /// 原版 DAT_004bb164（op06 决定的出击上限，op4a 使用它）
    sortie_max: usize,
    /// 最后打开本阵时的出击规则（未经过本阵出击按钮时用）
    last_camp_rule: Option<camp::SortieRule>,
    /// 重整用：作战会议（本阵）打开时的中途存档（阶段，存档字符串）。打赢战斗后删除 — 原版没有的便利功能
    pub(super) camp_snap: Option<(u32, String)>,
    /// 史实·幻想分歧点（R_32 = 第 64 阶段，原版没有的便利功能）：0 无 / 1 说明台词 / 2 选项 / 3 读取回答
    route_step: u8,
    /// 在分歧点选择的路线（None = 按计量条，Some(true) = 幻想，Some(false) = 史实）— 覆盖 R_32 的史实 16 比较
    route_pick: Option<bool>,
    /// 分歧点存档（第 64 阶段开始）— Web 单独保管以便两条路线都能玩
    pub branch_out: Option<String>,
    /// 轮次继承（原版没有的便利功能）：结局时武将·仓库·金钱（Web ekd5-carry），待读取内容，是否继承中
    /// （继承中则解除敌方等级上限 50 — 我们仍为 50）
    pub carry_out: Option<String>,
    carry_pending: Option<Carry>,
    pub carry: bool,
    /// 同意宝物解锁的轮次（原版没有的便利功能）：敌方等级 +3，上限 53（继承则为 60）
    pub hard: bool,
    /// 按下出击瞬间的本阵中途存档（阶段，字符串）— 下一个战斗阶段的自动存档
    pub(super) depart_save: Option<(u32, String)>,
    sortie_chosen: Option<Vec<usize>>,
    /// 事件处理后要返回的战斗阶段
    resume: Option<battle::Phase>,
    /// 待执行的事件正文们（从后往前）
    /// 尚未查看条件的事件块（编号，条件位置）— 从后往前取出
    event_queue: Vec<(usize, usize)>,
    /// 是否已做胜负前的事件检查
    end_checked: bool,
    /// 测试用：我军也由电脑操作
    pub autoplay: bool,
    /// 测试用：我军强化
    pub cheat: bool,
    /// 测试用：计算基准等级（新武将加入等级·自动道具等级）时，从指定人物等级扣除的加成。
    /// 例如只给曹操额外 +10 级时设为 [(0, 10)]，其他武将仍按未加成的正常流程等级成长/加入。默认为空
    pub test_level_bonus: Vec<(usize, u8)>,
    /// 测试用：我军自动推进先结阵迎击数回合再推进（复制到战斗）
    pub test_hold_ai: bool,
    /// 测试用：战斗前若干回合我军原地待机（等待剧本事件/选项，不主动出击）
    pub test_wait_until_turn: i32,
    /// 测试用：若干回合内我军优先移动到指定格（触发剧情事件/道具格）
    pub test_beacon: Option<(i32, i32)>,
    pub test_beacon_turn: i32,
    /// 测试外挂：我军全员 HP/MP 上限与当前值 999（只在自动通关测试启用）
    pub test_player_999: bool,
    /// 测试用：额外集火目标人物（脚本条件胜利关，如 S_22 袁尚 115）
    pub test_focus_person: Option<usize>,
    /// 测试用：关闭 cheat 模式 turn>3 的自动胜利（保留 cheat 的伤害/命中效果，让剧情事件/掉落正常触发）
    pub test_no_auto_win: bool,
    /// 战斗开始时的存档（失败后重打用）
    saved: Option<(Vec<bool>, Vec<usize>, HashMap<usize, crate::officer::Officer>, Vec<(u8, u8)>, i32)>,
    /// 每个阶段开始时生成的存档字符串（Web 取走）
    pub save_out: Option<String>,
    /// 每回合自动存档开关（Web 设置「每回合自动存档」，默认关，由宿主开启）
    pub turn_autosave: bool,
    /// 我方回合进入可操作状态时的中途存档（Web 取走，用于每回合自动存档）
    pub turn_save_out: Option<String>,
    unknown: std::collections::BTreeSet<u16>,
}

impl<A: Assets> Engine<A> {
    pub fn new(assets: A) -> Self {
        Self {
            assets,
            packs: Packs::default(),
            screen: Screen::default(),
            viewport: (W as i32, H as i32),
            input: Input::default(),
            tick: 0,
            ui_time_ms: 0.0,
            scene: Scene::Boot,
            sounds: Vec::new(),
            log: Vec::new(),
            font: None,
            persons: Vec::new(),
            stage: 0,
            vm: None,
            wait: Wait::None,
            flags: vec![false; 0x1000],
            choice: 0,
            error: None,
            enter_after_choice: false,
            last_if: false,
            jobs: Rc::new(Vec::new()),
            terrain_tab: Rc::new(Vec::new()),
            roster: Vec::new(),
            officers: HashMap::new(),
            person_data: Rc::new(Vec::new()),
            pending_offs: Vec::new(),
            pending_trainer_exp: Vec::new(),
            items: Rc::new(Vec::new()),
            shops: Rc::new(Vec::new()),
            strategies: Rc::new(Vec::new()),
            gold: 0,
            inventory: Vec::new(),
            item_msg: None,
            fame: 0,
            jump_stage: None,
            vm_drop: false,
            face_state: 0,
            chapter: 0,
            sprite_over: Default::default(),
            endings: 0,
            book: vec![false; 0x68],
            hints: 0,
            info_ui: None,
            merit_mode: false,
            merit_pool: 0,
            merit_claimed: Vec::new(),
            merit_ui: None,
            last_merit_award: None,
            merit_default: false,
            trainer_on: false,
            trainer_open: false,
            trainer_pending_backup: None,
            trainer_backup_out: None,
            trainer_ui: None,
            restored_stage: false,
            common_out: None,
            tutor: None,
            icons: Rc::new(icons::Icons::default()),
            minimap_on: false,
            terrain_pct_on: true,
            job_names: Rc::new(Vec::new()),
            terrain_names: Rc::new(Vec::new()),
            mcall_loaded: None,
            quick: None,
            music_now: None,
            pending_camp: None,
            last_map: None,
            pending_map: None,
            pending_actors: Vec::new(),
            icons_loaded: false,
            movies: false,
            logo_shown: false,
            camp: None,
            camp_rule: None,
            camp_pending: false,
            camp_menu: false,
            entropy: 0,
            card_title: None,
            duel_ending: false,
            force_block: None,
            mark_data: Rc::new(Vec::new()),
            sortie_ui: None,
            camp_snap: None,
            depart_save: None,
            route_step: 0,
            route_pick: None,
            branch_out: None,
            carry_out: None,
            carry_pending: None,
            carry: false,
            hard: false,
            equip_ui: None,
            imsg: None,
            battle_title: None,
            title_t: None,
            sortie_sort: (1, 2),
            sortie_rule: None,
            sortie_max: 1,
            last_camp_rule: None,
            sortie_chosen: None,
            resume: None,
            event_queue: Vec::new(),
            end_checked: false,
            autoplay: false,
            cheat: false,
            test_level_bonus: Vec::new(),
            test_hold_ai: false,
            test_wait_until_turn: 0,
            test_beacon: None,
            test_beacon_turn: 0,
            test_player_999: false,
            test_focus_person: None,
            test_no_auto_win: false,
            saved: None,
            save_out: None,
            turn_autosave: false,
            turn_save_out: None,
            unknown: Default::default(),
        }
    }

    pub fn set_input(&mut self, held: u32, mouse: Option<(i32, i32)>, click: bool) {
        self.input.pressed = held & !self.input.held;
        self.input.held = held;
        self.input.mouse_moved = self.input.mouse != mouse;
        self.input.mouse = mouse;
        self.input.click = click;
        self.input.alt = false;
        self.input.tap = false;
        self.input.cancel = false;
    }

    /// 查看信息信号与可否悬停（set_input 之后）
    pub fn set_pointer_kind(&mut self, alt: bool, hover: bool) {
        self.input.alt = alt;
        self.input.hover = hover;
    }

    /// 指针抬手/取消信号（set_input 之后）
    pub fn set_pointer_events(&mut self, tap: bool, cancel: bool) {
        self.input.tap = tap;
        self.input.cancel = cancel;
    }

    /// 加载基础资料（字体，人物）。接收中则 false
    fn load_base(&mut self) -> bool {
        if self.font.is_none() {
            let (a, k) = (self.assets.get("ALL_FONT.16P"), self.assets.get("ANKFONT.DAT"));
            match (a, k) {
                (Asset::Ready(a), Asset::Ready(k)) => self.font = Some(Font { all: a.to_vec(), ank: k.to_vec() }),
                (Asset::Pending, _) | (_, Asset::Pending) => return false,
                _ => self.font = Some(Font { all: Vec::new(), ank: Vec::new() }),
            }
        }
        if self.persons.is_empty() {
            match self.packs.get(&mut self.assets, "DATA.E5", 0) {
                Err(Pending) => return false,
                Ok(d) => {
                    let d = d.unwrap_or_default();
                    self.person_data = Rc::new(d.clone());
                    self.persons = d
                        .chunks(32)
                        .filter(|r| r.len() == 32)
                        .map(|r| {
                            let e = r[..13].iter().position(|&b| b == 0).unwrap_or(13);
                            let (name, _, _) = encoding_rs::GBK.decode(&r[..e]);
                            Person {
                                name: name.to_string(),
                                face: u16::from_le_bytes([r[13], r[14]]),
                                // 原版 FUN_00408fd5：+0xF 一个字节（+0x10 是音色种类）
                                sprite: r[15] as u16,
                                stats: [r[18], r[19], r[20], r[21], r[22]],
                                job: r[26],
                            }
                        })
                        .collect();
                }
            }
        }
        if !self.icons_loaded {
            match (self.assets.get("ICONS.BIN"), self.assets.get("JOBS.TXT"), self.assets.get("TERRAIN.TXT")) {
                (Asset::Pending, _, _) | (_, Asset::Pending, _) | (_, _, Asset::Pending) => return false,
                (i, j, tn) => {
                    if let Asset::Ready(d) = tn {
                        self.terrain_names = Rc::new(String::from_utf8_lossy(&d).lines().map(|l| l.to_string()).collect());
                    }
                    if let Asset::Ready(d) = i {
                        self.icons = Rc::new(icons::Icons::parse(&d));
                    }
                    if let Asset::Ready(d) = j {
                        self.job_names = Rc::new(String::from_utf8_lossy(&d).lines().map(|l| l.to_string()).collect());
                    }
                }
            }
            self.icons_loaded = true;
        }
        if self.screen.window_tex.is_none() {
            match self.assets.get("MARK.E5") {
                Asset::Pending => return false,
                Asset::Ready(d) => {
                    // 窗口灰白底纹（MARK.E5 0x1ac00，32×48）；0x18dc0 是偏黄的旧底纹，不再使用
                    self.screen.window_tex = d.get(0x1AC00..0x1AC00 + 32 * 48).map(|t| Pic::new(32, 48, t.to_vec()));
                    self.mark_data = d.clone();
                }
                Asset::Missing => self.screen.window_tex = Some(Pic::new(32, 48, vec![30; 32 * 48])),
            }
        }
        if self.jobs.is_empty() || self.items.is_empty() {
            match (self.packs.get(&mut self.assets, "DATA.E5", 3), self.packs.get(&mut self.assets, "DATA.E5", 4), self.packs.get(&mut self.assets, "DATA.E5", 1), self.packs.get(&mut self.assets, "DATA.E5", 5), self.packs.get(&mut self.assets, "DATA.E5", 2)) {
                (Ok(j), Ok(t), Ok(i), Ok(st), Ok(sh)) => {
                    self.shops = Rc::new(sh.unwrap_or_default());
                    self.strategies = Rc::new(crate::strategy::parse(&st.unwrap_or_default()));
                    if !self.trainer_on {
                        self.jobs = Rc::new(j.unwrap_or_default());
                        self.terrain_tab = Rc::new(t.unwrap_or_default());
                    }
                    self.items = Rc::new(i.unwrap_or_default());
                }
                _ => return false,
            }
        }
        if self.carry_pending.is_some() && self.trainer_on {
            // 周目继承：新周目从原版数据表开始，下个 tick 重载后继续处理继承。
            self.reset_trainer();
            return false;
        }
        let has_eq = self.trainer_on || self.merit_mode || self.pending_offs.iter().any(|o| o.3.is_some() || o.4.is_some() || o.5.is_some());
        let exp_ids = std::mem::take(&mut self.pending_trainer_exp);
        for (p, lv, ex, w, ar, ac, ge, grown, merit) in std::mem::take(&mut self.pending_offs) {
            if let Some(r) = self.person_data.get(p * 32..p * 32 + 32) {
                let mut o = crate::officer::Officer::from_data(p, r);
                o.set_level(&self.jobs, lv);
                o.exp = ex;
                if let Some((job, stats, hp, mp, base)) = grown {
                    o.job = job;
                    o.stats = stats;
                    o.max_hp = hp;
                    o.max_mp = mp;
                    if let Some(b) = base {
                        o.base = b;
                    }
                }
                if let Some((alloc, spent, raw_hp, raw_mp)) = merit {
                    o.merit_alloc = alloc;
                    o.merit_spent = spent;
                    o.raw_hp = raw_hp;
                    o.raw_mp = raw_mp;
                }
                if has_eq {
                    o.weapon = w;
                    o.armor = ar;
                    o.acc = ac;
                    o.gear_exp = ge;
                    if !self.trainer_on {
                        o.fix_legacy_gear();
                    }
                }
                if exp_ids.contains(&p) {
                    o.trainer_exp = true;
                }
                self.officers.insert(p, o);
            }
        }
        // 轮次继承：读取分歧点存档后，当时存在的武将用结局时的能力·装备，仓库·金钱用结局时的
        if let Some(c) = self.carry_pending.take() {
            // 周目继承是新的一周目：武将保留 base/stats（功勋投入账本已在 Carry 中清零），
            // 未用功勋池与已领取阶段不继承，模式按新游戏偏好决定。
            self.reset_trainer();
            self.merit_mode = self.merit_default;
            self.merit_pool = 0;
            self.merit_claimed.clear();
            self.merit_ui = None;
            self.last_merit_award = None;
            self.check_regroup_mode();
            for o in self.officers.values_mut() {
                o.trainer_exp = false;
                o.clear_merit_ledger();
            }
            for mut o in c.officers {
                if self.roster.contains(&o.person) {
                    o.trainer_exp = false;
                    o.clear_merit_ledger();
                    if let Some(r) = self.person_data.get(o.person * 32..o.person * 32 + 32) {
                        o.raw_hp = r.get(23).copied().unwrap_or(0) as u16 | (r.get(24).copied().unwrap_or(0) as u16) << 8;
                        o.raw_mp = r.get(25).copied().unwrap_or(0) as u16;
                    }
                    self.officers.insert(o.person, o);
                }
            }
            self.inventory = c.inventory;
            self.gold = c.gold;
            self.carry = true;
            self.log.push("周目继承".into());
        }
        true
    }

    /// Web：轮次继承资料（恢复分歧点存档后调用）
    pub fn set_carry(&mut self, s: &str) -> bool {
        match serde_json::from_str::<Carry>(s) {
            Ok(c) => {
                self.carry_pending = Some(c);
                true
            }
            Err(_) => false,
        }
    }

    /// 反映战斗中成长的曹操军武将能力
    fn commit_battle(&mut self) {
        // 打赢战斗继续后，重整存档就是旧的（剧情阶段结束时也会调用，所以仅战斗时）
        if self.stage % 2 == 1 {
            self.camp_snap = None;
        }
        let roster = self.roster.clone();
        if let Scene::Battle(b) = &self.scene {
            // 扣除战斗中使用的道具，奖励增加的已进入引擎侧
            let used: Vec<(u8, u8)> = {
                let mut base = self.inventory.clone();
                for x in &b.inventory {
                    if let Some(i) = base.iter().position(|y| y == x) {
                        base.remove(i);
                    }
                }
                base
            };
            let start_inv = self.saved.as_ref().map(|s| s.3.clone()).unwrap_or_default();
            let mut inv = self.inventory.clone();
            for u in used {
                if start_inv.contains(&u) {
                    if let Some(i) = inv.iter().position(|y| *y == u) {
                        inv.remove(i);
                    }
                }
            }
            self.inventory = inv;
            for u in &b.units {
                if u.side == battle::Side::Player && roster.contains(&u.person) {
                    self.officers.insert(u.person, u.off.clone());
                }
            }
        }
    }

    /// 人物能力：曹操军武将用保存的，否则原始资料
    pub fn officer(&mut self, pid: usize) -> crate::officer::Officer {
        if let Some(o) = self.officers.get(&pid) {
            return o.clone();
        }
        let r = self.person_data.get(pid * 32..pid * 32 + 32).map(|r| r.to_vec()).unwrap_or_else(|| vec![0; 32]);
        let o = crate::officer::Officer::from_data(pid, &r);
        if self.roster.contains(&pid) {
            self.officers.insert(pid, o.clone());
        }
        o
    }

    /// 加入（原版 FUN_0040c70f）：已存在则保持。否则从原始资料重新读取，按我军基准等级（FUN_0040c5d2）+ 调整值
    /// （50 以下 +值最大 50，以上 −(值−50)，最小 1）成长。兵种晋升·装备由 Officer::enlist
    fn join_officer(&mut self, p: usize, adj: i32) {
        if self.roster.contains(&p) {
            return;
        }
        let base = self.top_level() as i32;
        let lv = if adj <= 50 { (base + adj).min(50) } else { base - (adj - 50) }.max(1) as u8;
        let r = self.person_data.get(p * 32..p * 32 + 32).map(|r| r.to_vec()).unwrap_or_else(|| vec![0; 32]);
        let mut o = crate::officer::Officer::from_data(p, &r);
        o.enlist(&self.jobs, lv);
        if self.merit_mode {
            o.recalc_full(&self.jobs);
        }
        self.log.push(format!("加入 {} Lv{} 兵种 {}", self.persons.get(p).map(|x| x.name.as_str()).unwrap_or(""), o.level, o.job));
        self.officers.insert(p, o);
        self.roster.push(p);
    }

    /// 离队（原版 FUN_0040c70f 参数 0xFF）：若已加入则将三件装备送入仓库。下次登场时从原始资料重新读取（FUN_0044ecdc）
    fn leave_officer(&mut self, p: usize) {
        if !self.roster.contains(&p) {
            return;
        }
        let o = self.officer(p);
        if self.merit_mode && o.merit_spent > 0 {
            self.merit_pool = self.merit_pool.saturating_add(o.merit_spent);
            self.log.push(format!("离队返还功勋 +{}", o.merit_spent));
            if let Some(ui) = &mut self.merit_ui {
                ui.pending.remove(&p);
            }
        }
        self.inventory.extend(o.weapon.into_iter().chain(o.armor).chain(o.acc.map(|id| (id, 1))));
        self.log.push(format!("离队 {}", self.persons.get(p).map(|x| x.name.as_str()).unwrap_or("")));
        self.officers.remove(&p);
        self.roster.retain(|&x| x != p);
    }

    /// 曹操军平均等级（原版 FUN_0041adb4：从出击武将列表 DAT_00495498 去掉上下 1/4 后平均）。
    /// 尚未选择出击时用全部同伴
    fn army_level(&mut self) -> u8 {
        let roster = match &self.sortie_chosen {
            Some(c) if !c.is_empty() => c.clone(),
            _ if self.roster.is_empty() => vec![0],
            _ => self.roster.clone(),
        };
        let mut lv: Vec<u8> = roster.iter().map(|&p| self.officer(p).level).collect();
        lv.sort_unstable_by(|a, b| b.cmp(a));
        let q = lv.len() / 4;
        let mid = &lv[q..lv.len() - q];
        (mid.iter().map(|&v| v as u32).sum::<u32>() / mid.len().max(1) as u32).max(1) as u8
    }

    /// 绘制对话/解说窗的位置（剧情场景或战斗叠加）
    /// 物品放入持有品（战斗中则也放入该场战斗持有品 — 原版就是一个仓库）+ 宝物图鉴
    fn gain_item(&mut self, it: u8, lv: u8) {
        self.log.push(format!("道具 {} Lv{lv}", crate::officer::item_name(&self.items, it)));
        self.inventory.push((it, lv));
        if let Some(b) = self.battle() {
            b.inventory.push((it, lv));
        }
        self.note_treasures();
    }

    /// 通过脚本获得的物品等级（原版 FUN_004167c1 / FUN_00418c91）：武器·防具且等级为 0(0xFFFF) 时用基准等级 —
    /// 固有（种类奇数）min(基准/4+1, 9)，普通则基准小于 36 时 (基准 % 12)/4+1（原版公式原样），否则 3。不超过最大等级。其他物品为 1
    fn script_item_level(&self, it: u8, arg: i32, base: u8) -> u8 {
        let t = self.items.get(it as usize * 25 + 17).copied().unwrap_or(0xFF);
        if t >= 0x12 {
            return 1;
        }
        let unique = t & 1 == 1;
        let cap = if unique { 9 } else { 3 };
        let lv = if arg == 0 || arg == 0xFFFF {
            if unique {
                (base / 4 + 1).min(9)
            } else if base < 0x24 {
                (base % 12) / 4 + 1
            } else {
                3
            }
        } else {
            arg as u8
        };
        lv.clamp(1, cap)
    }

    /// 我军基准等级（原版 FUN_0040c5d2）：人物 0..25 中已加入武将等级从大到小平均 15 人（最小 1）。
    /// 原版把和累加到冒泡排序的临时变量 — 最后交换位置的值被加进总和
    fn top_level(&mut self) -> u8 {
        let ids: Vec<usize> = (0..0x1A).filter(|p| self.roster.contains(p)).collect();
        let bonus = self.test_level_bonus.clone();
        let mut v: Vec<u32> = ids.into_iter().map(|p| {
            let lv = self.officer(p).level as u32;
            let b = bonus.iter().find(|b| b.0 == p).map_or(0, |b| b.1 as u32);
            lv.saturating_sub(b)
        }).collect();
        let mut tmp = 0u32;
        for _ in 0..v.len() {
            for k in 0..v.len().saturating_sub(1) {
                if v[k] < v[k + 1] {
                    tmp = v[k];
                    v.swap(k, k + 1);
                }
            }
        }
        let n = v.len().min(15);
        if n == 0 {
            return 1;
        }
        let sum: u32 = tmp + v[..n].iter().sum::<u32>();
        (sum / n as u32).clamp(1, 255) as u8
    }

    /// 通知窗（原版 FUN_00431c4c(2)：按键关闭）
    fn notice(&mut self, msg: String) {
        if let Some(st) = self.ui() {
            st.show_narration(vec![msg]);
            self.wait = Wait::Dialog;
        }
    }

    fn ui(&mut self) -> Option<&mut Story> {
        match &mut self.scene {
            Scene::Story(s) => Some(s),
            Scene::Battle(b) => Some(&mut b.ui),
            _ => None,
        }
    }

    fn battle(&mut self) -> Option<&mut battle::Battle> {
        match &mut self.scene {
            Scene::Battle(b) => Some(b),
            _ => None,
        }
    }

    /// 测试 CLI 用：取得当前战斗的可变引用（用于设置战斗 AI 测试钩子）
    pub fn battle_mut(&mut self) -> Option<&mut battle::Battle> {
        self.battle()
    }

    /// 新随机种子（仅 Web）：时间种子 + 至此的 tick
    pub fn fresh_seed(&self) -> Option<u32> {
        (self.entropy != 0).then(|| self.entropy.wrapping_mul(2654435761).wrapping_add(self.tick.wrapping_mul(40503)) | 1)
    }

    /// 读取存档后直接进入游戏（跳过标题按确认；等价于标题画面按确认后的状态）
    pub fn start_loaded(&mut self) {
        // 已在这里真正开始游戏；之后的标题确认不能再把它当作“恢复档启动”而跳过新游戏重置。
        self.restored_stage = false;
        // 中途存档：quick_restore 已放好 quick，进入剧情驱动后由 apply_quick 接管。
        // 阶段存档（字符串快照）：restore 只恢复状态，同样需要从标题直接切到阶段脚本（等价标题按确认）。
        if self.quick.is_some() || matches!(self.scene, Scene::Boot | Scene::Title { .. }) {
            self.scene = Scene::Story(Box::default());
            self.vm = None;
            self.screen.level = 16;
        }
    }

    pub fn tick(&mut self) {
        self.tick += 1;
        if self.error.is_some() {
            return;
        }
        let av = self.active_view();
        if let Scene::Battle(b) = &mut self.scene {
            b.set_view(av);
        }
        match &mut self.scene {
            Scene::Boot => {
                let pic = self.packs.get(&mut self.assets, "LOGO.E5", 0);
                let pal = self.packs.get(&mut self.assets, "LOGO_P.E5", 0);
                if let (Ok(Some(pic)), Ok(Some(pal))) = (pic, pal) {
                    self.screen.pal = palette::from_bytes(&pal);
                    self.scene = Scene::Title { pic: Pic::new(640, 400, pic), t: 0 };
                }
            }
            Scene::Title { t, .. } => {
                if !self.logo_shown {
                    // 原版：启用则播放 LOGO.AVI
                    self.logo_shown = true;
                    if self.movies {
                        self.sounds.push(Sound::Movie("LOGO.mp4".into()));
                        self.wait = Wait::Movie;
                    }
                }
                if self.wait == Wait::Movie {
                    return;
                }
                *t += 1;
                if *t > 10 && (self.input.pressed & key::DECIDE != 0 || self.input.tap) {
                    self.scene = Scene::Story(Box::default());
                    self.vm = None;
                    self.screen.level = 16;
                    // 新游戏：按宿主偏好决定是否启用功勋模式，并清空上一周目的功勋状态
                    if !std::mem::take(&mut self.restored_stage) && self.quick.is_none() {
                        self.merit_mode = self.merit_default;
                        self.merit_pool = 0;
                        self.merit_claimed.clear();
                        self.merit_ui = None;
                        self.last_merit_award = None;
                        self.reset_trainer();
                    }
                    // 新游戏/恢复档后，来自另一模式的外部落档不能用于本局重整。
                    self.check_regroup_mode();
                }
            }
            Scene::End { t } => {
                if self.wait == Wait::Movie {
                    return;
                }
                *t += 1;
                // 原版：结局后回标题（FUN_0042ded0）
                if *t > 90 && (self.input.pressed & key::DECIDE != 0 || self.input.tap) {
                    self.scene = Scene::Boot;
                    self.stage = 0;
                    self.flags.fill(false);
                    self.roster.clear();
                    self.officers.clear();
                    self.inventory.clear();
                    self.gold = 0;
                    self.fame = 0;
                }
            }
            Scene::Over { pic, t, sel } => {
                if pic.is_none() {
                    let p = self.packs.get(&mut self.assets, "LOGO.E5", 7);
                    let pal = self.packs.get(&mut self.assets, "LOGO_P.E5", 2);
                    if let (Ok(Some(p)), Ok(Some(pal))) = (p, pal) {
                        self.screen.pal = palette::from_bytes(&pal);
                        *pic = Some(Pic::new(640, 400, p));
                    }
                    return;
                }
                *t += 1;
                // 失败后选择（原版为“要再玩一次吗？”→ 首画面读取。改为便利功能）：
                // 0 再次挑战（本战从头开始），1 重整（回到本战前作战会议 — 仅当时有自动存档时）
                let can_regroup = self.camp_snap.as_ref().is_some_and(|c| c.0 + 1 == self.stage);
                let inp = self.input.clone();
                if can_regroup && inp.pressed & (key::UP | key::DOWN | key::LEFT | key::RIGHT) != 0 {
                    *sel ^= 1;
                }
                let mut pick = None;
                if *t > 40 {
                    if let (Some((mx, my)), true) = (inp.mouse, inp.tap) {
                        if my >= 440 {
                            pick = Some(if mx < 320 { 0 } else { 1 });
                        }
                    } else if inp.pressed & key::DECIDE != 0 {
                        pick = Some(*sel);
                    }
                }
                if let Some(k) = pick {
                    self.log.push(format!("失败后选择 {k}（重新整备 {}）", if can_regroup { "可用" } else { "不可" }));
                }
                match pick {
                    Some(0) => {
                        self.scene = Scene::Story(Box::default());
                        self.vm = None;
                        self.screen.level = 16;
                    }
                    Some(_) if can_regroup => {
                        let (_, q) = self.camp_snap.clone().unwrap();
                        if let Some((f, r, o, i, g)) = self.saved.clone() {
                            self.flags = f;
                            self.roster = r;
                            self.officers = o;
                            self.inventory = i;
                            self.gold = g;
                        }
                        if self.quick_restore(&q) {
                            self.log.push("重新整备 — 返回作战会议".into());
                            self.camp = None;
                            self.sortie_ui = None;
                            self.equip_ui = None;
                            self.wait = Wait::None;
                            self.scene = Scene::Story(Box::default());
                            self.vm = None;
                            self.screen.level = 16;
                        }
                    }
                    _ => {}
                }
            }
            Scene::Story(_) | Scene::Battle(_) => {
                if !self.load_base() {
                    return;
                }
                if self.vm.is_none() && !self.load_stage() {
                    return;
                }
                if !self.load_battle_map() {
                    return;
                }
                // 战斗名称（原版：读取战斗时在地图下方区域中央以 64px 三层文字显示“汜水关之战”之类的名称 — 0x18 (+2), 0x15 (+1), 最上层）
                if !self.battle_title_step() {
                    return;
                }
                if let Scene::Battle(b) = &mut self.scene {
                    if let Some(t) = b.intro {
                        b.intro = if t >= 30 { None } else { Some(t + 1) };
                    }
                }
                if self.autoplay {
                    // 测试：出击用默认选择，本阵直接出击
                    if let Some(ui) = self.sortie_ui.take() {
                        let mut ch = ui.chosen.clone();
                        for &p in &ui.pids {
                            if ch.len() < ui.rule.max && !ch.contains(&p) {
                                ch.push(p);
                            }
                        }
                        self.sortie_chosen = Some(ch);
                    }
                    if self.camp.is_some() {
                        // 人工操作时 update_camp 生成的重整存档也相同
                        if self.camp_snap.as_ref().is_none_or(|s| s.0 != self.stage) {
                            if let Some(q) = self.quick_save() {
                                self.camp_snap = Some((self.stage, q));
                            }
                        }
                        self.keep_depart_save();
                    }
                    if let Some(c) = self.camp.take() {
                        if self.sortie_chosen.is_none() {
                            self.sortie_chosen = Some(self.auto_sortie(&c.rule));
                        }
                        if let Some(body) = c.depart {
                            if let Some(vm) = self.vm.as_mut() {
                                vm.section = c.section;
                                vm.ends.clear();
                                vm.pc = body;
                                if vm.enter_body(true).is_ok() {
                                    vm.running = true;
                                }
                            }
                        }
                    }
                }
                if self.trainer_ui.is_some() {
                    self.update_trainer();
                    return;
                }
                if self.merit_ui.is_some() {
                    self.update_merit();
                    return;
                }
                if self.info_ui.is_some() {
                    self.update_info();
                    return;
                }
                if self.sortie_ui.is_some() {
                    let depart = self.sortie_ui.as_ref().and_then(|u| u.depart);
                    match self.update_sortie() {
                        Some(Some(ch)) => {
                            self.sortie_chosen = Some(ch);
                            // 本阵出击：执行出击块
                            if let Some((body, section)) = depart {
                                self.camp = None;
                                self.run_camp_block(body, section);
                            }
                        }
                        Some(None) => {}
                        None => {}
                    }
                    return;
                }
                // 从中途存档：重新放置场景图像·人物
                if self.restore_story() {
                    return;
                }
                if self.equip_ui.is_some() {
                    self.update_equip();
                    return;
                }
                if self.camp.is_some() && self.update_camp() {
                    return;
                }
                // 关闭战斗台词或选项的轻触不能在同一帧继续选择部队。
                let dialog_tap = self.input.tap && matches!(self.wait, Wait::Dialog | Wait::Choice | Wait::Key | Wait::TicksSkip(_) | Wait::Duel);
                self.update_scene();
                if dialog_tap {
                    self.input.tap = false;
                }
                self.run_script();
                self.update_battle();
                // 战斗：长按部队显示武将信息（同阵营部队可前·后切换）
                if let Some(b) = self.battle() {
                    if let Some(u) = b.open_info.take() {
                        let side = b.units[u].side;
                        let in_deploy = !b.deploy_slots.is_empty();
                        let list: Vec<usize> = (0..b.units.len())
                            .filter(|&i| b.units[i].side == side && (b.units[i].visible || (in_deploy && side == battle::Side::Player)) && b.units[i].hp > 0)
                            .collect();
                        let cur = list.iter().position(|&i| i == u).unwrap_or(0);
                        let list = list.into_iter().map(info::Who::Unit).collect();
                        if !self.autoplay {
                            self.open_info(list, cur);
                        }
                    }
                    // 首次按部队时提示一次
                    if self.hints & info::HINT_BATTLE == 0 && !self.autoplay {
                        if let Some(b) = self.battle() {
                            if b.unit_tapped {
                                b.message = Some(("长按部队可查看武将情报".into(), 150));
                                self.hint_seen(info::HINT_BATTLE);
                            }
                        }
                    }
                }
            }
        }
    }

    /// 加载当前阶段的 EEX。接收中则 false
    fn load_stage(&mut self) -> bool {
        let n = self.stage;
        let name = format!("{}_{}{}.EEX", if n % 2 == 0 { "R" } else { "S" }, n / 20, (n % 20) / 2);
        match self.assets.get(&name) {
            Asset::Pending => false,
            Asset::Missing if n > 100 => {
                // 最后剧情之后 = 结束
                self.scene = Scene::End { t: 0 };
                self.saved = None;
                self.save_out = Some(String::new());
                false
            }
            Asset::Missing => {
                self.error = Some(format!("缺少 {name}"));
                false
            }
            Asset::Ready(d) => match eex::parse(d.to_vec()) {
                None => {
                    self.error = Some(format!("{name} 格式错误"));
                    false
                }
                Some(s) => {
                    // 本阵（剧情阶段）选择的出击武将保留到下一个战斗阶段
                    if n % 2 == 0 {
                        self.sortie_chosen = None;
                    }
                    self.sortie_rule = None;
                    self.event_queue.clear();
                    self.resume = None;
                    self.end_checked = false;
                    self.log.push(format!("阶段 {n}: {name}"));
                    self.note_treasures();
                    self.route_pick = None;
                    self.route_step = 0;
                    if n == 64 && self.quick.is_none() && !self.carry {
                        // 史实·幻想分歧点：单独保存本阶段开始，并在开头询问路线
                        self.branch_out = Some(self.snapshot());
                    }
                    if n == 64 && self.quick.is_none() {
                        self.route_step = 1;
                    }
                    if self.quick.is_none() {
                        // 战斗阶段：若在紧前的本阵出击则用该本阵（继承则从本阵开始），否则用阶段开始存档
                        let camp_save = self.depart_save.take().filter(|d| n % 2 == 1 && d.0 + 1 == n).map(|d| d.1);
                        self.save_out = Some(camp_save.unwrap_or_else(|| self.snapshot()));
                    }
                    let mut vm = Vm::new(Rc::new(s));
                    if n % 2 == 1 && self.quick.is_none() {
                        match &self.saved {
                            Some((f, r, o, inv, g)) => {
                                self.flags = f.clone();
                                self.roster = r.clone();
                                self.officers = o.clone();
                                self.inventory = inv.clone();
                                self.gold = *g;
                            }
                            None => self.saved = Some((self.flags.clone(), self.roster.clone(), self.officers.clone(), self.inventory.clone(), self.gold)),
                        }
                        let mut b = battle::Battle::new((n / 2) as usize, self.jobs.clone(), self.terrain_tab.clone());
                        b.merit_mode = self.merit_mode;
                        if let Some(r) = self.fresh_seed() {
                            b.rng = r;
                        }
                        b.cheat = self.cheat;
                        b.test_hold_ai = self.test_hold_ai;
                        b.test_wait_until_turn = self.test_wait_until_turn;
                        b.test_beacon = self.test_beacon;
                        b.test_beacon_turn = self.test_beacon_turn;
                        b.test_player_999 = self.test_player_999;
                        b.test_focus_person = self.test_focus_person;
                        b.test_no_auto_win = self.test_no_auto_win;
                        b.icons = self.icons.clone();
                        b.names = Rc::new(self.persons.iter().map(|p| p.name.clone()).collect());
                        b.job_names = self.job_names.clone();
                        b.terrain_names = self.terrain_names.clone();
                        b.items = self.items.clone();
                        b.strategies = self.strategies.clone();
                        b.inventory = self.inventory.clone();
                        self.scene = Scene::Battle(Box::new(b));
                        self.battle_title = Some((n / 2) as usize);
                    } else if !matches!(self.scene, Scene::Story(_)) {
                        self.scene = Scene::Story(Box::default());
                    }
                    // 若为分歧点则推迟节开始，以免在选择前评估第一块条件（史实比较）（run_script 的 route_step）
                    if !self.apply_quick(&mut vm) && self.route_step == 0 {
                        if let Err(e) = self.start_section(&mut vm, 0) {
                            self.error = Some(e.0);
                        }
                    }
                    self.vm = Some(vm);
                    if let Some(sec) = self.pending_camp.take() {
                        self.open_camp(sec);
                    }
                    true
                }
            },
        }
    }

    /// 节开始：跳到头部条件全真的最后一个块的正文（原版 FUN_00412471）
    fn start_section(&mut self, vm: &mut Vm, sec: usize) -> Result<(), VmError> {
        vm.section = sec;
        vm.ends.clear();
        let blocks = vm.blocks(sec)?;
        let mut chosen = None;
        for (start, _end) in blocks {
            vm.pc = start;
            let mut ok = true;
            loop {
                let (op, args) = vm.fetch()?;
                if op == 0 {
                    break;
                }
                ok &= self.cond(op, &args);
            }
            if ok {
                chosen = Some(vm.pc);
            }
        }
        match chosen {
            Some(body) => {
                vm.pc = body;
                vm.enter_body(true)?;
                vm.running = true;
            }
            None => vm.running = false,
        }
        Ok(())
    }

    /// 条件指令（真/假）
    fn cond(&mut self, op: u16, args: &[Arg]) -> bool {
        match op {
            2 => true,
            // 旗标列表：前列表全部开启，后列表全部关闭（原版 FUN_00413b71）
            5 => {
                let n1 = args.first().map_or(0, |a| a.i()) as usize;
                let n2 = args.get(1 + n1).map_or(0, |a| a.i()) as usize;
                let on: Vec<i32> = args[1..1 + n1].iter().map(|a| a.i()).collect();
                let off: Vec<i32> = args[2 + n1..2 + n1 + n2].iter().map(|a| a.i()).collect();
                on.iter().all(|&f| self.flag(f)) && off.iter().all(|&f| !self.flag(f))
            }
            0x13 => self.choice == args[0].i(),
            3 => !self.last_if,
            // 值比较（原版 FUN_00413ca4）：0 金钱 / 2 史实计量条，值，0 以上 / 1 以下 / 其他 等于。
            // 史实计量条（原版 +0x12，状态栏左侧红鸟 = 史实，右侧蓝鸟 = 幻想）：R_32 中 16 以下（幻想高）则魔王诸葛亮分支（R_46~），
            // R_39 85 以上则劝进帝位，R_58 85 以上/以下决定结局
            0x37 => {
                let a = |i: usize| args.get(i).map_or(0, |a| a.i());
                let v = match a(0) {
                    0 => self.gold,
                    2 => self.fame,
                    _ => 0,
                };
                let mut r = match a(2) {
                    0 => v >= a(1),
                    1 => v < a(1),
                    _ => v == a(1),
                };
                // 在分歧点选了路线则照搬 R_32 的“史实 16 以下 → 幻想”比较
                if a(0) == 2 && a(1) == 16 && self.stage == 64 {
                    if let Some(fake) = self.route_pick {
                        r = if a(2) == 1 { fake } else { !fake };
                    }
                }
                self.log.push(format!("比较 {} = {v} {} {} → {r}", ["金钱", "?", "史实"].get(a(0) as usize).unwrap_or(&"?"), ["≥", "<", "="].get(a(2) as usize).unwrap_or(&"="), a(1)));
                r
            }
            _ if self.battle().is_some() => self.battle_cond(op, args),
            _ => {
                self.note(op);
                true
            }
        }
    }

    fn flag(&self, i: i32) -> bool {
        self.flags.get(i as usize).copied().unwrap_or(false)
    }

    fn note(&mut self, op: u16) {
        if self.unknown.insert(op) {
            self.log.push(format!("未实现指令 {op:#04x}"));
        }
    }

    /// 更新等待条件
    fn update_scene(&mut self) {
        let inp = self.input.clone();
        let decided = inp.pressed & key::DECIDE != 0 || inp.tap;
        let battle_idle = match &mut self.scene {
            Scene::Battle(b) => b.animate(),
            _ => true,
        };
        let level = self.screen.level;
        let st: &mut Story = match &mut self.scene {
            Scene::Story(s) => s,
            Scene::Battle(b) => &mut b.ui,
            _ => return,
        };
        st.update();
        match self.wait.clone() {
            Wait::Movie => {}
            Wait::Duel => {
                let mut done = true;
                if let Scene::Battle(b) = &mut self.scene {
                    if let Some(d) = b.duel.as_mut() {
                        d.update(decided);
                        for o in d.out.drain(..) {
                            match o {
                                duel::Out::Sound(n) => self.sounds.push(Sound::Effect(n)),
                                duel::Out::Music(m) => {
                                    self.music_now = m;
                                    self.sounds.push(Sound::Music(m));
                                }
                            }
                        }
                        done = !d.busy();
                    }
                }
                if done {
                    self.wait = Wait::None;
                    if std::mem::take(&mut self.duel_ending) {
                        self.end_duel();
                    }
                }
            }
            Wait::DuelExp => {
                if let Scene::Battle(b) = &mut self.scene {
                    if b.dmg_win.as_ref().is_some_and(|w| w.t < 40) {
                        return;
                    }
                    b.dmg_win = None;
                    if b.run_levelup() {
                        return;
                    }
                }
                self.wait = Wait::None;
            }
            Wait::Fx => {
                if let Scene::Battle(b) = &mut self.scene {
                    if b.fx_req.is_none() {
                        let done = match b.fx.as_mut() {
                            Some(f) => {
                                if f.sound_now() {
                                    self.sounds.push(Sound::Effect(format!("SE_M_{:02}.WAV", f.sound)));
                                }
                                f.advance()
                            }
                            None => true,
                        };
                        if done {
                            b.fx = None;
                            // 若排队演出还有则继续
                            if !b.next_status_fx() {
                                self.wait = Wait::None;
                            }
                        }
                    }
                } else {
                    self.wait = Wait::None;
                }
            }
            Wait::Ticks(n) => {
                self.wait = if n <= 1 { Wait::None } else { Wait::Ticks(n - 1) };
            }
            Wait::Item(n) => {
                if let Some(b) = self.battle() {
                    if let Some(r) = b.item_rise.as_mut() {
                        r.2 += 1;
                    }
                }
                if n <= 1 {
                    if let Some(b) = self.battle() {
                        b.item_rise = None;
                        b.item_pic = None;
                    }
                    let msg = self.item_msg.take();
                    self.wait = Wait::None;
                    if let Some(m) = msg {
                        self.notice(m);
                    }
                } else {
                    self.wait = Wait::Item(n - 1);
                }
            }
            Wait::Moves => {
                if !st.moving() && battle_idle {
                    self.wait = Wait::None;
                }
            }
            Wait::Dialog => {
                if decided && st.next_page() {
                    self.wait = Wait::None;
                }
            }
            Wait::Choice => {
                if let Some(c) = st.choose(&inp) {
                    self.finish_choice(c);
                }
            }
            Wait::TicksSkip(n) => {
                if decided || n <= 1 {
                    if std::mem::take(&mut st.card_key) {
                        st.card = None;
                    }
                    self.wait = Wait::None;
                } else {
                    self.wait = Wait::TicksSkip(n - 1);
                }
            }
            Wait::Chapter(ph, t) => {
                // 原版 FUN_0040bd20：淡入（10 阶段）→ 1 秒 → 按键前最多 2 秒（标题为 4 秒）→ 淡出
                let hold_max = if ph == 0 { 60 } else { 120 };
                let (fin, hold, skip_end) = (16, 16 + 30, 16 + 30 + hold_max);
                let mut t = t + 1;
                if t <= fin {
                    self.screen.level = t.min(16) as u8;
                } else if t > hold && t < skip_end && decided {
                    t = skip_end;
                }
                if t >= skip_end {
                    let k = t - skip_end;
                    self.screen.level = 16u32.saturating_sub(k) as u8;
                    if k >= 16 {
                        if ph == 0 {
                            st.big_card = self.card_title.take();
                            self.wait = Wait::Chapter(1, 0);
                        } else {
                            st.big_card = None;
                            self.wait = Wait::None;
                        }
                        return;
                    }
                }
                self.wait = Wait::Chapter(ph, t);
            }
            Wait::Fade(to) => {
                // 原版 FUN_004209b5：10 阶段 × 1 单位（+3）≈ 16 tick
                let l = if level < to { (level + 1).min(to) } else { level.saturating_sub(1).max(to) };
                self.screen.level = l;
                if l == to {
                    self.wait = Wait::None;
                }
            }
            Wait::Key => {
                if decided {
                    if st.caption_clear_after {
                        st.caption.clear();
                    }
                    if std::mem::take(&mut st.card_key) {
                        st.card = None;
                    }
                    self.wait = Wait::None;
                }
            }
            Wait::None => {}
        }
    }

    fn run_script(&mut self) {
        // 相面老人（op10）进行中则暂停脚本
        if self.tutor.is_some() {
            if self.wait == Wait::None {
                self.tutor_tick();
            }
            return;
        }
        let Some(mut vm) = self.vm.take() else { return };
        if self.wait == Wait::None && self.enter_after_choice {
            self.enter_after_choice = false;
            if let Err(e) = vm.enter_body(true) {
                self.error = Some(e.0);
            }
        }
        // 史实·幻想分歧点（原版没有的便利功能）：说明 → 选项 → 回答。第一项 = 照原版按计量条
        if self.route_step > 0 && self.wait == Wait::None {
            match self.route_step {
                1 => {
                    let page = story::Page {
                        person: None,
                        face: None,
                        name: String::new(),
                        lines: vec!["史实·幻想分歧点。".into(), format!("当前史实值为 {}（低于 16 为幻想）。", self.fame), "此阶段的开始已单独保存，".into(), "可在读取时选择其他路线重新游玩。".into()],
                    };
                    self.route_step = if self.battle_dialog(vec![page]) { 2 } else { 1 };
                    self.vm = Some(vm);
                    return;
                }
                2 => {
                    if let Some(st) = self.ui() {
                        st.choices = vec!["按历史值（原作）".into(), "史实路线".into(), "幻想路线（魔王诸葛亮）".into()];
                        st.choice_sel = 0;
                    }
                    self.wait = Wait::Choice;
                    self.route_step = 3;
                    self.vm = Some(vm);
                    return;
                }
                _ => {
                    self.route_step = 0;
                    self.route_pick = match self.choice {
                        2 => Some(false),
                        3 => Some(true),
                        _ => None,
                    };
                    self.log.push(format!("分歧选择 {}（史实 {}）", ["按历史值", "史实", "幻想"][(self.choice.clamp(1, 3) - 1) as usize], self.fame));
                    if let Err(e) = self.start_section(&mut vm, 0) {
                        self.error = Some(e.0);
                    }
                }
            }
        }
        let mut budget = 300;
        while self.wait == Wait::None && budget > 0 && vm.running {
            budget -= 1;
            match self.step(&mut vm) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    self.error = Some(format!("{}（阶段 {} pc {:#x}）", e.0, self.stage, vm.pc));
                    break;
                }
            }
        }
        if self.vm_drop {
            self.vm_drop = false;
            self.vm = None;
            return;
        }
        if let Some(n) = self.jump_stage.take() {
            if matches!(self.scene, Scene::Battle(_)) {
                if self.stage % 2 == 1 && !self.flag(1) {
                    self.award_merit_for_battle();
                }
                self.commit_battle();
            }
            self.camp = None;
            self.camp_pending = false;
            self.stage = n as u32;
            self.saved = None;
            self.vm = None;
            return;
        }
        if !vm.running && self.error.is_none() && self.stage % 2 == 1 && self.wait == Wait::None {
            // 战斗：第 0 节（部署·导入）结束 → 回合开始。第 1 节事件正文结束 → 回到原阶段。第 2 节（结束）→ 下一阶段
            if vm.section == 0 {
                let need_pick = self.battle().is_some_and(|b| !b.started && b.slot_used.get(1).copied().unwrap_or(false));
                if need_pick && self.sortie_chosen.is_none() {
                    // 原版在本阵出击按钮或 op4a 中选择。两者都没经过时（CLI 直接进入战斗阶段等）在此
                    let rule = self.sortie_rule.clone().or_else(|| self.last_camp_rule.clone()).unwrap_or_else(|| {
                        let max = self.battle().map_or(12, |b| b.slot_used.iter().take(15).take_while(|&&u| u).count().max(1));
                        let excluded = self.battle().map_or_else(Vec::new, |b| b.units.iter().map(|u| u.person).collect());
                        camp::SortieRule { max, forced: vec![], excluded }
                    });
                    match self.open_sortie(rule, None) {
                        Some(ch) => self.sortie_chosen = Some(ch),
                        None => {
                            self.vm = Some(vm);
                            return;
                        }
                    }
                }
                self.place_sortie();
                let active_rule = self.sortie_rule.clone().or_else(|| self.last_camp_rule.clone()).or_else(|| self.camp_rule.clone());
                let forced = active_rule.as_ref().map(|r| r.forced.clone()).unwrap_or_default();
                let autoplay = self.autoplay;
                let mut entered_deploy = false;
                if let Some(b) = self.battle() {
                    if !b.started {
                        let max_slots = active_rule.as_ref().map(|r| r.max).unwrap_or_else(|| b.slot_used.iter().take(15).filter(|&&u| u).count().max(b.sortie.len()));
                        b.started = true;
                        b.ui = Story::default();
                        if !autoplay && b.start_deploy(&forced, max_slots) {
                            entered_deploy = true;
                        } else {
                            if b.pending_intro && b.intro_mask.is_some() {
                                b.pending_intro = false;
                                b.intro = Some(0);
                            }
                            b.phase = battle::Phase::TurnBanner { t: 0, side: battle::Side::Player };
                        }
                    }
                }
                if entered_deploy {
                    self.log.push("出击部署".into());
                }
                self.vm = Some(vm);
                return;
            }
            if vm.section == 1 {
                self.vm = Some(vm);
                if self.next_event() {
                    return;
                }
                let Some(vm) = self.vm.take() else { return };
                if let (Some(p), Some(b)) = (self.resume.take(), self.battle()) {
                    b.phase = p;
                }
                self.vm = Some(vm);
                return;
            }
        }
        if self.camp.is_some() {
            self.vm = Some(vm);
            return;
        }
        if !vm.running && self.error.is_none() && self.wait == Wait::None && self.camp_pending && vm.section + 1 < vm.sections() {
            // 本阵（op06 1）— 下一节是选项块们
            self.camp_pending = false;
            let next = vm.section + 1;
            self.vm = Some(vm);
            self.open_camp(next);
            return;
        }
        if !vm.running && self.error.is_none() && self.wait == Wait::None {
            // 剧情（R_）按节顺序（原版 FUN_00412978：最上层结束 → 下一节）
            let next = vm.section + 1;
            if self.stage % 2 == 0 && next < vm.sections() {
                if let Err(e) = self.start_section(&mut vm, next) {
                    self.error = Some(e.0);
                }
                self.vm = Some(vm);
                return;
            }
            if self.stage % 2 == 1 && self.flag(1) {
                // 失败（旗标 1）→ 原版游戏结束画面
                self.log.push("战斗失败 — 重来".into());
                self.game_over();
            } else {
                if self.stage % 2 == 1 {
                    self.award_merit_for_battle();
                }
                self.commit_battle();
                self.stage += 1;
                self.saved = None;
            }
            self.vm = None;
            return;
        }
        self.vm = Some(vm);
    }

    /// 一条指令。Ok(false) = 本 tick 到此为止
    fn step(&mut self, vm: &mut Vm) -> Result<bool, VmError> {
        let at = vm.pc;
        let (op, args) = vm.fetch()?;
        let a = |i: usize| args.get(i).map_or(0, |a| a.i());
        match op {
            0 => {
                if let Some(end) = vm.ends.pop() {
                    if vm.pc != end {
                        return Err(VmError(format!("正文结尾不符 {:#x} ≠ {end:#x}", vm.pc)));
                    }
                    if vm.ends.is_empty() {
                        vm.running = false;
                    }
                } else {
                    vm.running = false;
                }
            }
            1 => {
                let (cop, cargs) = vm.fetch()?;
                if cop == 3 {
                    let r = !self.last_if;
                    vm.enter_body(r)?;
                    return Ok(true);
                }
                if cop == 0x12 {
                    // 选项：选择后进入正文（正文内用 op13 比较结果）
                    self.start_choice(&cargs);
                    self.enter_after_choice = true;
                    return Ok(false);
                }
                let r = self.cond(cop, &cargs);
                self.last_if = r;
                vm.enter_body(r)?;
            }
            0xD => {
                // 进入下一节（原版 op0d → 7）
                let next = vm.section + 1;
                self.log.push(format!("转到段落 {next}（pc {at:#x}）"));
                if next < vm.sections() {
                    self.start_section(vm, next)?;
                } else {
                    vm.running = false;
                }
                return Ok(false);
            }
            0xA => self.flags[..0x100].fill(false),
            0xB => {
                let i = a(0) as usize;
                if i < self.flags.len() {
                    self.flags[i] = a(1) != 0;
                }
            }
            9 => {
                // 等待（原版 FUN_00417f1f → FUN_0042ea8b：n × 2 单位 = n × 0.1 秒 → 按 30 tick 计 3n）
                if a(0) > 0 {
                    self.wait = Wait::Ticks(a(0) as u32 * 3);
                }
            }
            0x24 => {
                let n = a(0);
                self.music_now = if n == 0xFF { None } else { Some(n + 2) };
                self.sounds.push(Sound::Music(self.music_now));
            }
            0x23 => {
                // 音效（原版 FUN_00476c2d / FUN_0047699d）：编号 <100 SEnn，100.. SE_M_nn，200.. SE_E_nn。
                // 方式 0 重复，0xFF 停止，1 一次，其他 n 次
                let n = a(0);
                let name = match n {
                    0..=99 => format!("SE{n:02}.WAV"),
                    100..=199 => format!("SE_M_{:02}.WAV", n - 100),
                    _ => format!("SE_E_{:02}.WAV", n - 200),
                };
                match a(1) {
                    0 => self.sounds.push(Sound::EffectLoop(name)),
                    0xFF => self.sounds.push(Sound::EffectStop),
                    k => {
                        for _ in 0..k.clamp(1, 4) {
                            self.sounds.push(Sound::Effect(name.clone()));
                        }
                    }
                }
            }
            0x27 => {
                // 场景切换：0 = 静止画面 MMAP[b]，1 = MMAP[c+0x72]，2 = 剧情地图 d（原版 FUN_00416112 → FUN_0040c017）
                let mode = a(0);
                let v = args.get(1 + mode.clamp(0, 3) as usize).and_then(|x| x.opt()).unwrap_or(0);
                if let Scene::Story(st) = &mut self.scene {
                    match st.load_map(&mut self.packs, &mut self.assets, mode, v) {
                        Err(Pending) => {
                            vm.pc = at;
                            return Ok(false);
                        }
                        Ok(pal) => {
                            if let Some(p) = pal {
                                self.screen.pal = p;
                            }
                            self.last_map = Some((mode, v));
                        }
                    }
                }
                return Ok(false);
            }
            0x30 => {
                // 放置人物（人物，x, y，方向，姿势）
                let pid = a(0) as usize;
                let sprite = self.sprite_over.get(&pid).copied().unwrap_or_else(|| self.persons.get(pid).map_or(0, |p| p.sprite));
                if let Scene::Story(st) = &mut self.scene {
                    if st.place(&mut self.packs, &mut self.assets, pid, sprite, a(1), a(2), a(3), a(4)).is_err() {
                        vm.pc = at;
                        return Ok(false);
                    }
                }
            }
            0x32 => {
                // 移动（种类，人物，出击编号，x, y，方向）。剧情同时处理连续 op32，战斗则一支部队一支走到底并转向（原版 FUN_004156d3 / FUN_0045b467）
                match &mut self.scene {
                    Scene::Story(st) => {
                        st.walk(a(1) as usize, a(3), a(4), a(5));
                        if vm.peek_op() != 0x32 {
                            self.wait = Wait::Moves;
                        }
                    }
                    Scene::Battle(b) => {
                        // 方式 0 = 人物，1 = 出击编号（原版 FUN_004156d3 / FUN_0045b467：撤退状态 3 则只设坐标，地图上状态 2 则照亮出发格并移动）
                        if vm.section == 0 && !b.started {
                            if a(0) == 1 {
                                let k = a(2) as usize;
                                if let Some(p) = b.slot_pos.get_mut(k) {
                                    *p = (a(3), a(4));
                                }
                                if let (Some(sd), Some(d)) = (b.slot_dir.get_mut(k), battle::orig_dir(a(5))) {
                                    *sd = d;
                                }
                            } else {
                                let pid = a(1) as usize;
                                if b.sortie.contains(&pid) && !b.s0_scripted_pids.contains(&pid) {
                                    b.s0_scripted_pids.push(pid);
                                }
                            }
                        }
                        let pid = if a(0) == 1 { b.sortie.get(a(2) as usize).copied() } else { Some(a(1) as usize) };
                        if let Some(u) = pid.and_then(|p| if a(0) == 1 { b.sortie_unit(p) } else { b.unit_of(p) }) {
                            if b.units[u].gone && a(0) != 1 {
                                b.units[u].x = a(3);
                                b.units[u].y = a(4);
                                b.units[u].px = (a(3) * battle::CELL) as f32;
                                b.units[u].py = (a(4) * battle::CELL) as f32;
                            } else if b.units[u].visible && !b.units[u].gone {
                                let (sx, sy) = (b.units[u].x, b.units[u].y);
                                if sx * battle::CELL < b.cam.0 || sx * battle::CELL > b.cam.0 + 592 || sy * battle::CELL < b.cam.1 + battle::TOP_BAR || sy * battle::CELL > b.cam.1 + 432 {
                                    b.focus(sx, sy);
                                }
                                b.walk_to(u, a(3), a(4), battle::orig_dir(a(5)));
                                self.wait = Wait::Moves;
                            }
                        }
                    }
                    _ => {}
                }
            }
            0x33 => {
                // 剧情人物姿势·方向（原版 FUN_004158c8 → FUN_0042b257：参数 1 姿势，参数 2 方向，FFFF 保持原样）
                if let Scene::Story(st) = &mut self.scene {
                    if a(1) != 0xFFFF && a(1) >= 0 {
                        st.pose(a(0) as usize, a(1));
                    }
                    if a(2) != 0xFFFF && a(2) >= 0 {
                        st.turn(a(0) as usize, a(2));
                    }
                }
            }
            0x34 => {
                if let Scene::Story(st) = &mut self.scene {
                    st.pose(a(0) as usize, a(1));
                }
            }
            0x14 => {
                let pages = self.parse_dialog(args[0].bytes());
                if !self.battle_dialog(pages) {
                    vm.pc = at;
                    return Ok(false);
                }
            }
            0x12 => self.start_choice(&args),
            0x1C => {
                // 战斗导入变亮时让出击武将已在图上（尚未经过出击画面则在第 0 节结束时）
                let early = vm.section == 0 && self.battle().is_some_and(|b| !b.started && !b.slot_used.get(1).copied().unwrap_or(false));
                if early || (vm.section == 0 && self.sortie_chosen.is_some() && self.battle().is_some_and(|b| !b.started)) {
                    self.place_sortie();
                }
                self.wait = Wait::Fade(16);
            }
            0x1D => self.wait = Wait::Fade(0),
            0x16 | 0x19 => {
                // 解说窗（原版 FUN_0042fa65(文字, 0xffff)：中央 352×144）。19 = 战斗胜负条件
                let (t, _, _) = encoding_rs::GBK.decode(args[0].bytes());
                if op == 0x19 {
                    if let Scene::Battle(b) = &mut self.scene {
                        b.victory_text = t.to_string();
                    }
                }
                if let Some(st) = self.ui() {
                    let lines: Vec<String> = t.split('\n').filter(|l| !l.is_empty()).map(|l| l.to_string()).collect();
                    st.show_narration(lines);
                    self.wait = Wait::Dialog;
                }
            }
            0x2C => {
                // 地图字幕（文字，续写，按键等待，等待后清除）
                let (t, _, _) = encoding_rs::GBK.decode(args[0].bytes());
                if let Scene::Story(st) = &mut self.scene {
                    if a(1) == 0 {
                        st.caption.clear();
                    }
                    let mut parts = t.split('\n');
                    if let Some(first) = parts.next() {
                        match st.caption.last_mut() {
                            Some(l) if a(1) != 0 => l.push_str(first),
                            _ => st.caption.push(first.to_string()),
                        }
                    }
                    for p in parts {
                        st.caption.push(p.to_string());
                    }
                    st.caption = story::wrap_lines(&st.caption, 528);
                    st.caption_clear_after = a(3) != 0;
                    if a(2) != 0 {
                        self.wait = Wait::Key;
                    }
                }
            }
            0x29 | 0x2A => {
                // 地图标记（人物，x, y）：29 放置，2a 移动
                let pid = a(0) as usize;
                let face = if pid < self.persons.len() { self.face_of(pid) } else { 0 };
                let name = self.persons.get(pid).map(|p| p.name.clone()).unwrap_or_default();
                if let Scene::Story(st) = &mut self.scene {
                    match self.packs.get(&mut self.assets, "FACE.E5", face as usize) {
                        Err(Pending) => {
                            vm.pc = at;
                            return Ok(false);
                        }
                        Ok(d) => {
                            st.markers.retain(|m| m.0 != pid);
                            st.markers.push((pid, a(1), a(2), d.map(|d| Pic::face(face, d)), name));
                        }
                    }
                }
            }
            0x2B => {
                if let Scene::Story(st) = &mut self.scene {
                    st.markers.retain(|m| m.0 != a(0) as usize);
                }
            }
            0x17 | 0x18 => {
                let (t, _, _) = encoding_rs::GBK.decode(args[0].bytes());
                if let Scene::Story(st) = &mut self.scene {
                    if op == 0x17 { st.place_name = t.to_string() } else { st.chapter_name = t.to_string() }
                    st.title_timer = 90;
                }
            }
            0x67 => {
                // 章节标题卡（原版 FUN_00415f3c → FUN_0040bd20）：0 序章，1~3 第 n 章，4 终章 → 标题。黑屏大字
                let (t, _, _) = encoding_rs::GBK.decode(args[1].bytes());
                let label = ["序章", "第一章", "第二章", "第三章", "终章"].get(a(0) as usize).copied();
                if let Some(label) = label {
                    let (m1, m2) = match (self.text_mask(label, 64), self.text_mask(&t, 64)) {
                        (Ok(x), Ok(y)) => (x, y),
                        _ => {
                            vm.pc = at;
                            return Ok(false);
                        }
                    };
                    self.chapter = (a(0) - 1).max(0) as u8;
                    self.card_title = Some(m2);
                    if let Scene::Story(st) = &mut self.scene {
                        st.big_card = Some(m1);
                        self.screen.level = 0;
                        self.wait = Wait::Chapter(0, 0);
                    }
                }
            }
            0x06 => {
                // 本阵：1 = 打开，0 = 关闭。出击前关闭 op06 [0, 0, ...] 不会用 1 覆盖前面决定的最大人数
                let list: Vec<i32> = args[2..].iter().map(|x| x.i()).collect();
                let rule = camp::SortieRule::from_args(a(1), &list);
                if a(0) == 1 || a(1) > 0 {
                    self.sortie_max = rule.max;
                }
                if a(0) == 1 {
                    self.camp_rule = Some(rule);
                    self.camp_pending = true;
                } else {
                    self.camp = None;
                    self.camp_pending = false;
                }
            }
            0x4A => {
                // 出击规则（战斗，原版 FUN_004181a2）：只改必须·不可，最大人数由 op06 决定
                let list: Vec<i32> = args[1..].iter().map(|x| x.i()).collect();
                let mut rule = camp::SortieRule::from_args(a(0), &list);
                rule.max = self.sortie_max;
                self.sortie_rule = Some(rule);
            }
            0x3A => {
                // 金钱（0：设置/加/减）· 名声计量条（2）
                let (kind, how, v) = (a(0), a(1), a(2));
                match kind {
                    0 => {
                        self.gold = match how {
                            0 => v,
                            1 => self.gold + v,
                            _ => (self.gold - v).max(0),
                        }
                        .min(999_999)
                    }
                    2 => {
                        self.fame = match how {
                            0 => v,
                            1 => (self.fame + v).min(100),
                            _ => (self.fame - v).max(0),
                        }
                    }
                    _ => {}
                }
            }
            0x3D => {
                // 获得物品（原版 FUN_004167c1）：物品，等级（0xFFFF·0 = 自动），是否演出，接收部队（人物 / 0x401 事件部队 / 0x403 击倒部队）。
                // 战斗中则物品在该部队上方浮起后（FUN_0045b8fb, SE14），无论何处都显示“%s%s 已获得！”窗口
                let it = a(0);
                if (0..0x68).contains(&it) {
                    let top = self.top_level();
                    let lv = self.script_item_level(it as u8, a(1), top);
                    self.gain_item(it as u8, lv);
                    let n = crate::officer::item_name(&self.items, it as u8);
                    let msg = format!("获得了{n}！");
                    let (show, who) = (a(2) != 0 && a(2) != 0xFFFF, a(3));
                    let pal = self.screen.pal;
                    let pic = self.icons.item_big(&self.items, it as u8, &pal);
                    let rise = self.battle().and_then(|b| {
                        let u = match who {
                            0x401 => b.event_unit,
                            0x403 => b.last_actor,
                            p if (0..0x200).contains(&p) => b.unit_of(p as usize),
                            _ => None,
                        }
                        .filter(|&u| b.units[u].visible && b.units[u].hp > 0)?;
                        show.then(|| {
                            b.item_rise = Some((u, it as u8, 0));
                            b.item_pic = pic;
                            b.sounds.push("SE_14.WAV".into());
                        })
                    });
                    if rise.is_some() {
                        self.item_msg = Some(msg);
                        // 浮起 8 单位 + 5 单位（×1.5 tick）
                        self.wait = Wait::Item(20);
                    } else {
                        self.notice(msg);
                    }
                }
            }
            0x59 => {
                // 战斗奖励（原版 FUN_00418c91）：金钱（曹操等级×100 + 700 + 参数），物品三件（物品，等级 — 0 则按曹操等级自动）
                let lv = self.officer(0).level as i32;
                let money = lv * 100 + 700 + a(0);
                self.gold = (self.gold + money).min(999_999);
                for k in [1, 3, 5] {
                    let it = a(k);
                    if (0..0x68).contains(&it) {
                        let l = self.script_item_level(it as u8, a(k + 1), lv as u8);
                        self.gain_item(it as u8, l);
                    }
                }
                if let Some(b) = self.battle() {
                    b.message = Some((format!("奖励金 {money}"), 90));
                }
            }
            0x3B => {
                // 加入·离队（原版 FUN_00416d15 → FUN_0040c70f）：人物，0 加入 / 0xFF·0xFFFF 离队，等级调整值。战斗中忽略
                let (p, mode, adj) = (a(0) as usize, a(1), if a(2) == 0xFFFF { 0 } else { a(2) });
                if p < 0x200 && !matches!(self.scene, Scene::Battle(_)) {
                    match mode {
                        0 => self.join_officer(p, adj),
                        0xFF | 0xFFFF => self.leave_officer(p),
                        _ => {}
                    }
                }
            }
            0x1A => {
                let (t, _, _) = encoding_rs::GBK.decode(args[0].bytes());
                let clean = t.lines().map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
                if let Some(b) = self.battle() {
                    b.objective = clean.clone();
                    b.message = Some((clean, 90));
                }
            }
            0x58 => {
                // 地图物体（原版 FUN_00418af1）：种类，0 放置/1 移除，地形，x, y，画面移动，静默
                let (kind, rm, terr, x, y, look, quiet) = (a(0) as u8, a(1), a(2) as u8, a(3), a(4), a(5), a(6) != 0);
                let mut se = None;
                self.log.push(format!("物件 {kind} {} ({x},{y})", if rm == 0 { "放置" } else { "移除" }));
                if let Some(b) = self.battle() {
                    if look != 0 && !quiet {
                        b.focus(x, y);
                    }
                    if rm == 0 {
                        let near = b.place_obj(kind, terr, x, y);
                        se = match (kind, terr) {
                            (0 | 2, _) => Some(0x13),
                            (4.., 0x0C) => Some(0x10),
                            (4.., 0x0F) => Some(0x0F),
                            (4.., 0x11) if !near => Some(0x12),
                            _ => None,
                        };
                    } else if b.remove_obj(kind, x, y) {
                        se = Some(0x12);
                    }
                }
                if !quiet {
                    if let Some(n) = se {
                        self.sounds.push(Sound::Effect(format!("SE{n:02}.WAV")));
                    }
                    if kind >= 4 {
                        self.wait = Wait::Ticks(15);
                    }
                }
            }
            0x21 => {
                // 火（原版 FUN_004162fa → op58 种类 0）：x, y，0 点燃 / 1 熄灭，画面移动，静默
                let (x, y, off, look, quiet) = (a(0), a(1), a(2), a(3), a(4) != 0 && a(4) != 0xFFFF);
                let mut placed = false;
                if let Some(b) = self.battle() {
                    if look != 0 && look != 0xFFFF && !quiet {
                        b.focus(x, y);
                    }
                    if off == 0 {
                        b.place_obj(0, 0x1A, x, y);
                        placed = true;
                    } else {
                        b.remove_obj(0, x, y);
                    }
                }
                if placed && !quiet {
                    self.sounds.push(Sound::Effect("SE19.WAV".into()));
                }
            }
            0x15 => {
                // 部队说话（原版 FUN_0045b757）：人物 a，没有则 b 说。都没有则解说
                let (t, _, _) = encoding_rs::GBK.decode(args[2].bytes());
                let lines: Vec<String> = t.split('\n').filter(|l| !l.is_empty()).map(|l| l.to_string()).collect();
                let on_map = |e: &Self, p: i32| -> bool {
                    matches!(&e.scene, Scene::Battle(b) if b.unit_of(p as usize).is_some_and(|u| b.units[u].visible && b.units[u].hp > 0))
                };
                let who = if on_map(self, a(0)) { Some(a(0) as usize) } else if on_map(self, a(1)) { Some(a(1) as usize) } else { None };
                let pages: Vec<story::Page> = match who {
                    Some(pid) => {
                        let name = self.persons.get(pid).map(|p| p.name.clone()).unwrap_or_default();
                        let face = (pid < self.persons.len()).then(|| self.face_of(pid));
                        let wrapped = story::wrap_lines(&lines, 320);
                        wrapped.chunks(4).map(|c| story::Page { person: Some(pid), face, name: name.clone(), lines: c.to_vec() }).collect()
                    }
                    None => {
                        let wrapped = story::wrap_lines(&lines, 320);
                        wrapped.chunks(6).map(|c| story::Page { person: None, face: None, name: String::new(), lines: c.to_vec() }).collect()
                    }
                };
                let (packs, assets) = (&mut self.packs, &mut self.assets);
                if let Scene::Battle(b) = &mut self.scene {
                    match who.and_then(|p| b.unit_of(p)) {
                        Some(u) => {
                            let (x, y) = (b.units[u].x, b.units[u].y);
                            if x * battle::CELL < b.cam.0 + 24 || x * battle::CELL > b.cam.0 + 568 || y * battle::CELL < b.cam.1 + 24 || y * battle::CELL > b.cam.1 + 408 {
                                b.focus(x, y);
                            }
                            b.ui.speaker_y = Some(y * battle::CELL - b.cam.1 + 24);
                            b.ui.speaker_cell = Some((x, y));
                            b.ui.narration = false;
                        }
                        None => {
                            b.ui.speaker_cell = None;
                            b.ui.narration = true;
                        }
                    }
                    if b.ui.show_dialog(packs, assets, pages).is_err() {
                        vm.pc = at;
                        return Ok(false);
                    }
                    self.wait = Wait::Dialog;
                }
            }
            // 标记（块头名称）· 模式值（原版 FUN_0042ee18：用于区分存档画面）— 无画面动作
            0x02 | 0x08 => {}
            0x20 => {
                // 脸状态（原版 FUN_004193de）：0xFF = 清除低 5 位，其他 = 改低 4 位并加上值的高位
                let v = a(0) as u8;
                self.face_state = if v == 0xFF { self.face_state & 0xE0 } else { (self.face_state & 0xF0) | v };
            }
            0x1B => {
                // 撤退台词开关（原版 FUN_00416055 → 部队 +0x20）：人物，0 关 / 其他 开
                let pid = a(0) as usize;
                if let Some(b) = self.battle() {
                    b.no_retire_line.retain(|&p| p != pid);
                    if a(1) == 0 {
                        b.no_retire_line.push(pid);
                    }
                }
            }
            0x1F => {
                // 画面移到 (x, y) 格（原版 FUN_00416656 → FUN_0045701f）
                let (x, y) = (a(0), a(1));
                if let Some(b) = self.battle() {
                    b.focus(x, y);
                }
            }
            0x39 => {
                // 提升等级（原版 FUN_00416f79 → FUN_00407758）：人物，提升数。战斗中图上部队 HP 满则补到增加后的最大 HP·MP
                let (pid, n) = (a(0) as usize, a(1).clamp(0, 50) as u8);
                if pid < self.persons.len() && n > 0 {
                    let jobs = self.jobs.clone();
                    let items = self.items.clone();
                    let in_roster = self.roster.contains(&pid);
                    let merit = self.merit_mode && in_roster;
                    if in_roster || self.officers.contains_key(&pid) {
                        let mut o = self.officer(pid);
                        let old_level = o.level;
                        o.level_up(&jobs, n);
                        if merit && o.level != old_level {
                            o.recalc_full(&jobs);
                        }
                        self.officers.insert(pid, o);
                    }
                    if let Some(b) = self.battle() {
                        if let Some(u) = b.unit_of(pid) {
                            let un = &mut b.units[u];
                            let full = un.hp == un.max_hp;
                            let old_level = un.off.level;
                            un.off.level_up(&jobs, n);
                            let recalc = merit && un.side == battle::Side::Player && un.off.level != old_level;
                            if recalc {
                                un.off.recalc_full(&jobs);
                            }
                            un.level = un.off.level as i32;
                            un.max_hp = un.off.hp_max(&items) as i32;
                            if full {
                                un.hp = un.max_hp;
                                un.mp = un.off.mp_max(&items) as i32;
                            } else if recalc {
                                un.hp = un.hp.min(un.max_hp);
                                un.mp = un.mp.min(un.off.mp_max(&items) as i32);
                            }
                        }
                    }
                }
            }
            0x35 => {
                // 更换人物图像（原版 FUN_004159dd）
                self.sprite_over.insert(a(0) as usize, a(1) as u16);
            }
            0x69 => {
                // 时间流逝字幕（“片刻之后……”，原版 FUN_00415e04 → FUN_00431c4c(2)：显示文字并等到按键后清除）
                let (t, _, _) = encoding_rs::GBK.decode(args[0].bytes());
                if let Scene::Story(st) = &mut self.scene {
                    st.card = Some(t.to_string());
                    st.card_key = true;
                    // （消息速度 1 + 1）× 10 × 0.1 秒 = 2 秒，按键翻过
                    self.wait = Wait::TicksSkip(60);
                }
            }
            0x31 if self.battle().is_none() => {
                // 剧情场景退场（原版 FUN_004154ec → FUN_0042b1f2）
                if let Scene::Story(st) = &mut self.scene {
                    let pid = a(1) as usize;
                    st.actors.retain(|x| x.id != pid);
                }
            }
            0x6B => {
                // 地图演出（原版 FUN_0041645a）：x, y，编号，画面移动（非 0 则移动）。
                // 编号小于 100 = 直接播放 MEFF，109 = 播放已预载 MCALL（FUN_00423f11），其他 100 以上 = 仅预载 MCALL（FUN_00423e97）
                let (x, y, id) = (a(0), a(1), a(2));
                let preload = self.mcall_loaded;
                if let Some(b) = self.battle() {
                    if a(3) != 0 {
                        b.focus(x, y);
                    }
                    let on_screen = x * battle::CELL >= b.cam.0 && x * battle::CELL < b.cam.0 + 640 && y * battle::CELL >= b.cam.1 && y * battle::CELL < b.cam.1 + 480;
                    let center = vec![(x * battle::CELL + battle::CELL / 2, y * battle::CELL + battle::CELL / 2)];
                    let play = match id {
                        0..=99 => Some(id as u8),
                        109 => preload.map(|m| m + 100),
                        _ => None,
                    };
                    if let Some(fid) = play.filter(|_| on_screen) {
                        b.fx_req = Some((fid, center));
                        self.wait = Wait::Fx;
                    }
                }
                if (100..200).contains(&id) && id != 109 {
                    self.mcall_loaded = Some((id - 100) as u8);
                }
            }
            0x5A => {
                // 战斗开始演出（原版 FUN_0044db19）：用黑色覆盖地图并显示“战斗开始”（地图宽 < 720 则 48px，否则 64px），1 秒后揭开
                let h = self.battle().map_or(64, |b| if b.cols * battle::CELL < 0x2d0 { 48 } else { 64 });
                let m = match self.text_mask("战斗开始", h) {
                    Ok(m) => m,
                    Err(Pending) => {
                        vm.pc = at;
                        return Ok(false);
                    }
                };
                let defer_intro = !self.autoplay && vm.section == 0 && self.battle().is_some_and(|b| !b.started);
                if let Some(b) = self.battle() {
                    b.intro_mask = Some(m);
                    if defer_intro {
                        b.pending_intro = true;
                    } else {
                        b.intro = Some(0);
                        self.wait = Wait::Ticks(31);
                    }
                }
            }
            0x62 => {
                // 单挑胜负（原版 FUN_0044b25a）：参数 = 胜方
                if let Some(b) = self.battle() {
                    let wt = b.win_target;
                    if let Some(d) = b.duel.as_mut() {
                        d.defeat(a(0) as usize, wt);
                        self.wait = Wait::Duel;
                    }
                }
            }
            0x5D => {
                // 修改回合限制（原版 FUN_0041946e）：0 = 设置，其他 = 增加
                if let Some(b) = self.battle() {
                    let v = a(1);
                    let lim = if a(0) == 0 { v } else { b.turn_limit + v };
                    if lim > b.turn {
                        b.turn_limit = lim;
                        b.message = Some((format!("限制回合 {lim}"), 60));
                    }
                }
            }
            0x6A => {
                // 关闭目标区域（原版 DAT_004be488 = 0）
                if let Some(b) = self.battle() {
                    b.goal_zone = None;
                }
            }
            0x51 => {
                // 全体恢复·解除状态（原版 FUN_0041867a）
                let items = self.items.clone();
                if let Some(b) = self.battle() {
                    for u in b.units.iter_mut().filter(|u| u.visible && u.hp > 0) {
                        u.hp = u.max_hp;
                        u.mp = u.off.mp_max(&items) as i32;
                        u.status = 0;
                        u.state = [3; 5];
                    }
                }
            }
            0x54 => {
                // 清理被击倒部队（原版 FUN_0044ec5a）
                if let Some(b) = self.battle() {
                    for u in b.units.iter_mut().filter(|u| u.visible && u.hp <= 0) {
                        u.visible = false;
                        u.gone = true;
                    }
                }
            }
            // 战斗结束状态（原版 FUN_00457fdd：2 胜利，3 失败）。胜负处理通过脚本旗标（0·1）
            0x49 | 0x0E => {}
            0x3E => {
                // 指定武将装备（原版 FUN_0041871f → FUN_004081dc）：人物，武器，等级，防具，等级，辅助。
                // 值 0 = 保持，1 = 卸下，其他 = 武器值−2 / 防具值+36 / 辅助值+51（原版卸下判断总是用武器值）
                let (items, jobs) = (self.items.clone(), self.jobs.clone());
                let mut i = 0;
                while i + 5 < args.len() {
                    let v = |k: usize| {
                        let x = args[i + k].i();
                        if x == 0xFFFF { 0 } else { x }
                    };
                    let pid = args[i].i() as usize;
                    if pid < self.persons.len() {
                        let mut o = self.officer(pid);
                        let (w, wl, ar, al, ac) = (v(1), v(2), v(3), v(4), v(5));
                        for (slot, val, lv) in [(0u8, w, wl), (1, ar, al), (2, ac, 0)] {
                            if val == 0 {
                                continue;
                            }
                            if w == 1 {
                                match slot {
                                    0 => o.weapon = None,
                                    1 => o.armor = None,
                                    _ => o.acc = None,
                                }
                            } else {
                                o.script_equip(&items, &jobs, slot, val, lv);
                            }
                        }
                        self.officers.insert(pid, o);
                        self.note_treasures();
                    }
                    i += 6;
                }
            }
            0x22 => {
                // 视频（原版 FUN_00431d07：0 LOGO 1 OPEN 2 END）
                if self.movies {
                    let name = ["LOGO", "OPEN", "END"].get(a(0) as usize).copied().unwrap_or("OPEN");
                    self.sounds.push(Sound::Movie(format!("{name}.mp4")));
                    self.wait = Wait::Movie;
                    return Ok(false);
                }
            }
            0x10 => {
                // 首战的相面老人（原版 FUN_00417d1d → FUN_004354f9）
                if self.start_tutor().is_err() {
                    vm.pc = at;
                }
                return Ok(false);
            }
            0x0F => {
                // 结局（原版 FUN_00417cc6：将结局编号记入 SVCMN.E5S → END.AVI → 标题）
                self.log.push(format!("结局 {}", a(0)));
                // 继承用：结局时武将·仓库·金钱（与分歧点存档合并，保留另一路线培养的状态）
                let officers = self.roster.iter().filter_map(|p| self.officers.get(p).cloned()).map(|mut o| {
                    o.clear_merit_data();
                    o
                }).collect();
                let c = Carry { officers, inventory: self.inventory.clone(), gold: self.gold };
                self.carry_out = serde_json::to_string(&c).ok();
                if (0..3).contains(&a(0)) {
                    self.endings |= 1 << a(0);
                }
                self.note_treasures();
                self.common_out = Some(tutor::common_string(self.endings, &self.book, self.hints));
                self.sounds.push(Sound::Ending(a(0)));
                self.sounds.push(Sound::Music(None));
                self.sounds.push(Sound::EffectStop);
                if self.movies {
                    self.sounds.push(Sound::Movie("END.mp4".into()));
                    self.wait = Wait::Movie;
                }
                self.scene = Scene::End { t: 0 };
                self.save_out = Some(String::new());
                vm.running = false;
                self.vm_drop = true;
                return Ok(false);
            }
            0x2F => {
                // 清除所有人物（原版 FUN_004292a5）
                if let Scene::Story(st) = &mut self.scene {
                    st.actors.clear();
                }
            }
            // 刷新画面（原版返回 2：本 tick 结束）
            0x1E => return Ok(false),
            0x48 if self.battle().is_some() => {
                // 列表部队装备（原版 FUN_004151a6 → FUN_00444b4e）：人物，武器，武器等级，防具，防具等级，辅助。
                // 0 = 默认装备（FUN_004083d7），1 = 无，其他 = FUN_004081dc（武器值−2 / 防具值+36 / 辅助值+51）
                let (items, jobs) = (self.items.clone(), self.jobs.clone());
                let v = |i: usize| if a(i) == 0xFFFF { 0 } else { a(i) };
                let (pid, w, wl, ar, al, ac) = (a(0) as usize, v(1), v(2), v(3), v(4), v(5));
                if let Some(b) = self.battle() {
                    if let Some(u) = b.units.iter_mut().find(|u| u.person == pid && u.side != battle::Side::Player) {
                        let o = &mut u.off;
                        for (slot, val, lv) in [(0u8, w, wl), (1, ar, al), (2, ac, 0)] {
                            match val {
                                0 if slot < 2 => o.auto_equip(&jobs, slot),
                                0 => {}
                                1 => match slot {
                                    0 => o.weapon = None,
                                    1 => o.armor = None,
                                    _ => o.acc = None,
                                },
                                _ => o.script_equip(&items, &jobs, slot, val, lv),
                            }
                        }
                    }
                }
            }
            0x68 => {
                // 单挑开始（原版 FUN_0044bb1f）：曹操军·友军武将在右侧（1）
                let (p1, p2) = (a(0) as usize, a(1) as usize);
                let friendly = |e: &mut Self, p: usize| e.battle().and_then(|b| b.unit_of(p).map(|u| b.units[u].side != battle::Side::Enemy)).unwrap_or(false);
                let who = if self.roster.contains(&p1) {
                    [p2, p1]
                } else if self.roster.contains(&p2) || !friendly(self, p1) {
                    [p1, p2]
                } else {
                    [p2, p1]
                };
                match self.make_duel(who) {
                    Err(Pending) => {
                        vm.pc = at;
                        return Ok(false);
                    }
                    Ok(d) => {
                        self.log.push(format!("单挑 {} 对 {}", who[0], who[1]));
                        if let Some(b) = self.battle() {
                            b.duel = Some(d);
                        }
                        self.wait = Wait::Duel;
                    }
                }
            }
            0x5F => {
                // 结束（原版 FUN_0044ba60）
                if let Some(d) = self.battle().and_then(|b| b.duel.as_mut()) {
                    d.finish();
                    self.duel_ending = true;
                    self.wait = Wait::Duel;
                }
            }
            0x61 => {
                if let Some(d) = self.battle().and_then(|b| b.duel.as_mut()) {
                    d.versus();
                    self.wait = Wait::Duel;
                }
            }
            0x64 => {
                if let Some(d) = self.battle().and_then(|b| b.duel.as_mut()) {
                    d.motion((a(0) as usize).min(1), a(1) as u8);
                    self.wait = Wait::Duel;
                }
            }
            0x65 | 0x66 => {
                // 攻击（方，种类，蓄力攻击）/ 反击（方，种类，防御）
                if let Some(d) = self.battle().and_then(|b| b.duel.as_mut()) {
                    let s = (a(0) as usize).min(1);
                    if op == 0x65 {
                        d.attack(s, a(1) as u8, a(2) != 0);
                    } else {
                        d.counter(s, a(1) as u8, a(2) != 0);
                    }
                    self.wait = Wait::Duel;
                }
            }
            0x60 | 0x63 => {
                // 登场+台词（方，文字，动作）/ 台词（方，文字，等待）
                let side = (a(0) as usize).min(1);
                let (t, _, _) = encoding_rs::GBK.decode(args[1].bytes());
                let lines: Vec<String> = t.split('\n').map(|l| l.to_string()).filter(|l| !l.is_empty()).collect();
                if let Some(d) = self.battle().and_then(|b| b.duel.as_mut()) {
                    if op == 0x60 {
                        d.appear(side, lines, a(2) as u8);
                    } else {
                        d.say(side, lines, a(2) != 0);
                    }
                    self.wait = Wait::Duel;
                }
            }
            0x11 => {
                // 阶段移动（原版 FUN_00418077：进行阶段 = 值，代码 9 → FUN_00412978 返回 4，FUN_0041a5f6 将阶段 +1 后读取）。
                // 所以实际为值+1 阶段 — 例：R_03“放弃”op11 7 → R_04（跳过追击战 S_03），R_32 幻想高 op11 91 → R_46（魔王分支）
                self.log.push(format!("阶段跳转 → {}", a(0) + 1));
                self.jump_stage = Some(a(0) as usize + 1);
                vm.running = false;
                return Ok(false);
            }
            0x5B => {
                // 显示目标区域（原版 FUN_004190c1）：x1, y1, x2, y2，关闭
                let show = matches!(a(4), 0 | 0xFFFF);
                let z = (a(0), a(1), a(2), a(3));
                if let Some(b) = self.battle() {
                    b.goal_zone = show.then_some(z);
                }
            }
            0x5C => {
                // 展示部队（原版 FUN_0041921d：将画面移到该部队并闪烁三次）
                if let Some(b) = self.battle() {
                    if let Some(u) = b.unit_of(a(0) as usize).filter(|&u| b.units[u].visible && b.units[u].hp > 0) {
                        let (x, y) = (b.units[u].x, b.units[u].y);
                        b.focus(x, y);
                        b.cursor = (x, y);
                    }
                }
            }
            0x44..=0x47 | 0x4B..=0x4F | 0x31 | 0x50 | 0x53 | 0x55 if self.battle().is_some() => self.battle_op(op, &args),
            _ => self.note(op),
        }
        Ok(true)
    }


    /// 加载战斗地图·调色板·部队图像。接收中则 false
    fn load_battle_map(&mut self) -> bool {
        let Scene::Battle(b) = &mut self.scene else { return true };
        if b.map.is_none() {
            let n = b.map_no;
            let img = match self.assets.get(&format!("HM{n:02}.E5")) {
                Asset::Pending => return false,
                Asset::Ready(d) => d,
                Asset::Missing => {
                    self.error = Some(format!("缺少 HM{n:02}.E5"));
                    return false;
                }
            };
            let (hex, pal) = match (self.packs.get(&mut self.assets, "HEXZMAP.E5", n), self.packs.get(&mut self.assets, "SPALET.E5", n)) {
                (Ok(h), Ok(p)) => (h.unwrap_or_else(|| vec![60, 60]), p.unwrap_or_default()),
                _ => return false,
            };
            b.set_map(&img, &hex);
            // 从中途存档：恢复变更的地形·叠加与城门图像
            if let Some((t, o)) = b.restore_terrain.take() {
                b.terrain = t;
                b.overlay = o;
                let gates: Vec<(usize, i32, i32)> = b.objs.iter().filter(|o| o.2 >= 4).map(|o| (o.2 as usize * 2 - 8, o.0, o.1)).collect();
                b.gate_queue.extend(gates);
            }
            self.screen.pal = palette::from_bytes(&pal);
            let p = &self.screen.pal;
            b.col = [
                // 移动范围：原版 FUN_00453d9d 调色板 0x3C（我军部队）棋盘格，无格边框
                0x3C,
                // 选择攻击目标：原版调色板 0x28 棋盘格（FUN_0045416f 的 '('）
                0x28,
                palette::nearest(p, [80, 160, 255]),
                palette::nearest(p, [255, 60, 40]),
                palette::nearest(p, [255, 255, 255]),
                palette::nearest(p, [255, 230, 60]),
                palette::nearest(p, [0, 0, 0]),
            ];
        }
        // 全图（SMLMAP.E5）
        if b.minimap.is_none() {
            match self.packs.get(&mut self.assets, "SMLMAP.E5", b.map_no) {
                Err(Pending) => return false,
                Ok(d) => b.minimap = Some(Rc::new(Pic::new(b.cols as usize * 6, b.rows as usize * 6, d.unwrap_or_default()))),
            }
        }
        b.show_minimap = self.minimap_on;
        b.show_terrain_pct = self.terrain_pct_on;
        // 叠加图像（MARK.E5）
        if b.mark_tiles.is_empty() {
            match self.assets.get("MARK.E5") {
                Asset::Pending => return false,
                Asset::Ready(d) => {
                    b.mark = d.clone();
                    let tile = |o: usize| d.get(o..o + 256).map(|t| t.to_vec()).unwrap_or_default();
                    // 1998 中文版 MARK.E5 在窗口底纹之后多出 0x300 字节，此后的偏移都要 +0x300
                    b.ui.arrows = Some(Rc::new((tile(0x197C0), tile(0x196C0))));
                    b.mark_tiles = [0x8BC0, 0x94C0, 0x9DC0, 0xA6C0, 0xAFC0, 0xB8C0, 0x1B5E0, 0x1BEE0]
                        .iter()
                        .map(|&o| Pic::new(48, 48, d.get(o..o + 2304).map(|t| t.to_vec()).unwrap_or_default()))
                        .collect();
                }
                Asset::Missing => b.mark_tiles = vec![Pic::new(48, 48, Vec::new()); 8],
            }
        }
        // 天气窗图像（WEATHER.E5 项 = 天气）
        let w = b.weather();
        if b.weather_pic.as_ref().map(|x| x.0) != Some(w) {
            match self.packs.get(&mut self.assets, "WEATHER.E5", w as usize) {
                Err(Pending) => return false,
                Ok(d) => b.weather_pic = Some((w, Rc::new(d.unwrap_or_default()))),
            }
        }
        // 城门图像（GATE.E5）
        while let Some(&(idx, x, y)) = b.gate_queue.first() {
            match self.packs.get(&mut self.assets, "GATE.E5", idx) {
                Err(Pending) => return false,
                Ok(d) => {
                    if let Some(d) = d {
                        b.patch_gate(&d, x, y);
                    }
                    b.gate_queue.remove(0);
                }
            }
        }
        // 策略演出（MEFF.E5 项 / MCALLnn.E5）
        if let Some((id, centers)) = b.fx_req.clone() {
            let data: Option<Rc<Vec<u8>>> = if id < 100 {
                match self.packs.get(&mut self.assets, "MEFF.E5", id as usize) {
                    Err(Pending) => return false,
                    Ok(d) => d.map(Rc::new),
                }
            } else {
                match self.assets.get(&format!("MCALL{:02}.E5", id - 100)) {
                    Asset::Pending => return false,
                    Asset::Ready(d) => Some(d),
                    Asset::Missing => None,
                }
            };
            b.fx_req = None;
            b.fx = data.and_then(|d| fx::Fx::parse(d, &self.screen.pal, centers));
        }
        for s in std::mem::take(&mut b.sounds) {
            self.sounds.push(Sound::Effect(s));
        }
        // 部队图像
        for i in 0..b.units.len() {
            if b.units[i].sprite.is_none() {
                match self.packs.get(&mut self.assets, "UNIT_MOV.E5", b.units[i].sprite_idx) {
                    Err(Pending) => return false,
                    Ok(d) => b.units[i].sprite = Some(Rc::new(Pic::new(48, 48 * 11, d.unwrap_or_default()))),
                }
            }
            if b.units[i].atk.is_none() {
                match (self.packs.get(&mut self.assets, "UNIT_ATK.E5", b.units[i].sprite_idx), self.packs.get(&mut self.assets, "UNIT_SPC.E5", b.units[i].sprite_idx)) {
                    (Ok(a), Ok(s)) => {
                        b.units[i].atk = Some(Rc::new(Pic::new(64, 64 * 12, a.unwrap_or_default())));
                        b.units[i].spc = Some(Rc::new(Pic::new(48, 48 * 5, s.unwrap_or_default())));
                    }
                    _ => return false,
                }
            }
        }
        true
    }

    /// 战斗部队指令
    fn battle_op(&mut self, op: u16, args: &[Arg]) {
        let a = |i: usize| args.get(i).map_or(0, |a| a.i());
        let persons = self.persons.clone();
        let person_data = self.person_data.clone();
        let roster = if self.roster.is_empty() { vec![0] } else { self.roster.clone() };
        let sortie_chosen = self.sortie_chosen.clone();
        let avg = self.army_level() as i32;
        let jobs = self.jobs.clone();
        let chapter = self.chapter;
        let carry = self.carry;
        let hard = self.hard;
        // 提前准备所需人物能力
        let mut offs: HashMap<usize, crate::officer::Officer> = HashMap::new();
        let want: Vec<usize> = match op {
            0x46 | 0x47 => {
                let n = if op == 0x46 { 11 } else { 12 };
                args.chunks(n).map(|r| r[0].i() as usize).filter(|&p| p < persons.len()).collect()
            }
            0x4C => roster.clone(),
            _ => vec![],
        };
        for p in want {
            if p < persons.len() {
                // 未加入的部队从原始资料重新读取（原版 FUN_0044ecdc）
                let o = if matches!(op, 0x46 | 0x47) && !roster.contains(&p) {
                    crate::officer::Officer::from_data(p, self.person_data.get(p * 32..p * 32 + 32).unwrap_or(&[]))
                } else {
                    self.officer(p)
                };
                offs.insert(p, o);
            }
        }
        let Some(b) = self.battle() else { return };
        // op45 参数 3 = 战斗全体等级补正（原版 FUN_004146c1：0xFFFF 0，50 以下 +值，以上 −(值−50)）
        if op == 0x45 {
            let v = a(3);
            b.level_bias = if v == 0xFFFF { 0 } else if v <= 50 { v } else { -(v - 50) };
        }
        // 基准等级 = 平均 + 补正（1 以上）。部队调整值：0xFFFF 0，50 以下 = 基准 + 值（最大 50），以上 = 基准 − (值−50)（最小 1）
        // （原版 FUN_00414995 op46 / FUN_00414d74 op47）
        let base = (avg + b.level_bias).max(1);
        // 轮次继承则敌方等级上限 60（原版 50 — 我们平均 50 时有名武将 +6 → 54）
        let cap = if carry { 60 } else if hard { 53 } else { 50 };
        let level_of = |adj: i32| -> u8 {
            if adj == 0xFFFF {
                base.min(cap) as u8
            } else if adj <= 50 {
                (base + adj).clamp(1, cap) as u8
            } else {
                (base - (adj - 50)).clamp(1, cap) as u8
            }
        };
        match op {
            0x44 => b.units.clear(),
            // 战斗设置（原版 FUN_004146c1）：参数 2 回合限制，5 胜利目标武将，7 失败目标武将（0xFFFF 无）
            0x45 => {
                b.turn_limit = a(2);
                // 天气：参数 8 气候（0xFFFF 0），9 起始格（0xFFFF 1）— 原版 FUN_004146c1 → 0x4be480 +0x11 / +4
                b.weather_kind = if a(8) == 0xFFFF { 0 } else { a(8).clamp(0, 4) as u8 };
                b.weather_pos = if a(9) == 0xFFFF { 1 } else { a(9).clamp(0, 5) as u8 };
                let who = |v: i32| (v != 0xFFFF && v >= 0).then_some(v as usize);
                b.win_target = who(a(5));
                b.lose_target = who(a(7));
            }
            0x46 | 0x47 => {
                // 部队列表：46 我军（标记 0x26 为 1 则初始隐藏），47 敌军
                let n = if op == 0x46 { 11 } else { 12 };
                for r in args.chunks(n) {
                    let pid = r[0].i();
                    if pid == 0xFFFF || pid as usize >= persons.len() {
                        continue;
                    }
                    let (side, hidden, x, y, rank, lv, ai, tx, ty) = if op == 0x46 {
                        (battle::Side::Ally, r[1].i() == 1, r[2].i(), r[3].i(), r[4].i(), r[5].i(), r[7].i(), r[9].i(), r[10].i())
                    } else {
                        // 原版 FUN_00414d74：参数 1 是第三势力（阵营 3 — 移动·攻击与敌军相同，S_05 刘备军·S_07 部伍），参数 2 初始隐藏
                        (battle::Side::Enemy, r[2].i() == 1, r[3].i(), r[4].i(), r[5].i(), r[6].i(), r[8].i(), r[10].i(), r[11].i())
                    };
                    let mut o = offs.get(&(pid as usize)).cloned().unwrap();
                    // 金手指招募的武将也可能是本关的剧情目标。保留剧情部队及其原始能力。
                    let recruited = o.trainer_exp;
                    if recruited {
                        o = crate::officer::Officer::from_data(pid as usize, person_data.get(pid as usize * 32..pid as usize * 32 + 32).unwrap_or_default());
                    }
                    if recruited || !roster.contains(&(pid as usize)) {
                        // 宝物解锁轮次敌军列表部队 +3（上限 cap）
                        let lvl = if hard && op == 0x47 { (level_of(lv) as i32 + 3).min(cap) as u8 } else { level_of(lv) };
                        o.deploy(&jobs, rank as u8, chapter, lvl);
                        // 原版：列表部队自动装备与等级相符的武器·防具（可用 op48 更改）
                        o.auto_equip(&jobs, 0);
                        o.auto_equip(&jobs, 1);
                    }
                    let mut u = b.make_unit(o, side, x, y);
                    u.visible = !hidden;
                    u.third = op == 0x47 && r[1].i() == 1;
                    // 初始方向（原版参数 0x45 → FUN_0044bca7/FUN_0044bc68：0..3 原样，其他 = 2 下）
                    u.dir = battle::orig_dir(if op == 0x46 { r[6].i() } else { r[7].i() }).unwrap_or(0);
                    u.ai = if ai == 0xFFFF { 1 } else { ai as u8 };
                    if matches!(u.ai, 4 | 6) {
                        u.ai_target = Some((tx, ty));
                    }
                    if matches!(u.ai, 3 | 5) {
                        u.ai_person = Some(if op == 0x46 { r[8].i() } else { r[9].i() } as usize);
                    }
                    if op == 0x47 {
                        b.list47.push(pid as usize);
                    }
                    // 原版 FUN_00458059 同一人物在列表中重复时（S_13 孙乾 40）使用首格 — 不删除前记录
                    if b.unit_of(pid as usize).is_some_and(|i| !recruited || b.units[i].side != battle::Side::Player) {
                        continue;
                    }
                    b.units.push(u);
                    // 初始可见的部队放在空格（原版 FUN_00444c58 → FUN_004411b0）
                    let k = b.units.len() - 1;
                    if b.units[k].visible {
                        b.place_at(k, x, y);
                    }
                }
            }
            0x4B => {
                // 出击格（编号，x, y，方向，隐藏 — 原版 FUN_00418241）
                let i = a(0) as usize;
                if i < b.slots.len() {
                    let (x, y) = (a(1), a(2));
                    let dir = battle::orig_dir(a(3)).unwrap_or(0);
                    let hidden = a(4) == 1;
                    b.slots[i] = (x, y);
                    if let Some(p) = b.slot_pos.get_mut(i) {
                        *p = (x, y);
                    }
                    if let Some(u) = b.slot_used.get_mut(i) {
                        *u = i == 0 || (x, y, a(3), a(4)) != (0, 0, 0, 0);
                    }
                    // 方向（原版参数 3：0 上·1 右·2 下·3 左）
                    if let Some(d) = b.slot_dir.get_mut(i) {
                        *d = dir;
                    }
                    // 最后参数 1 = 初始不存在，之后通过 op4c 方式 1（出击编号）登场
                    if let Some(h) = b.slot_hidden.get_mut(i) {
                        *h = hidden;
                    }
                    if let Some(ch) = b.slot_cur_hidden.get_mut(i) {
                        *ch = hidden;
                    }
                    // 反映在导入（op1c）后选项分支中再次执行 op4b 以改变伏兵位置·方向的战斗（S_20 仓亭十面埋伏）
                    if !b.started {
                        if let Some(u) = b.sortie.get(i).and_then(|&pid| b.sortie_unit(pid)) {
                            b.units[u].dir = dir;
                            if hidden {
                                b.units[u].visible = false;
                                b.units[u].x = x;
                                b.units[u].y = y;
                                b.units[u].px = (x * battle::CELL) as f32;
                                b.units[u].py = (y * battle::CELL) as f32;
                            } else {
                                b.units[u].visible = true;
                                let pos = b.place_at(u, x, y);
                                if let Some(p) = b.slot_pos.get_mut(i) {
                                    *p = pos;
                                }
                            }
                        }
                    }
                }
            }
            0x4C => {
                // 登场：0 = 一个人物，1 = 曹操军武将们放到出击格
                if a(0) == 1 {
                    // 方式 1 = 将出击编号 k 的武将放到该出击格（原版 FUN_00417359：k < 15，仅当尚不在地图上时，SE15 + 4 单位）
                    let list: Vec<usize> = match &sortie_chosen {
                        Some(c) if !c.is_empty() => c.clone(),
                        _ => roster.clone(),
                    };
                    if b.sortie.is_empty() {
                        b.sortie = list.iter().copied().take(b.slots.len()).collect();
                    }
                    let k = a(2) as usize;
                    if k < 15 {
                        if !b.started {
                            if let Some(ch) = b.slot_cur_hidden.get_mut(k) {
                                *ch = false;
                            }
                        }
                        let (x, y) = b.slots.get(k).copied().unwrap_or((0, 0));
                        let dir = b.slot_dir.get(k).copied().unwrap_or(0);
                        if let Some(&pid) = b.sortie.get(k).filter(|&&p| p != usize::MAX) {
                            let u = match b.sortie_unit(pid) {
                                Some(u) => Some(u),
                                None => offs.get(&pid).map(|o| {
                                    let mut nu = b.make_unit(o.clone(), battle::Side::Player, x, y);
                                    nu.visible = false;
                                    nu.dir = dir;
                                    b.units.push(nu);
                                    b.units.len() - 1
                                }),
                            };
                            if let Some(u) = u.filter(|&u| !b.units[u].visible && !b.units[u].gone && b.units[u].hp > 0) {
                                b.units[u].dir = dir;
                                let pos = b.place_at(u, x, y);
                                if !b.started {
                                    if let Some(p) = b.slot_pos.get_mut(k) {
                                        *p = pos;
                                    }
                                }
                                b.units[u].visible = true;
                                b.units[u].fade = 16;
                                b.ai_dirty = true;
                                b.focus(x, y);
                                self.sounds.push(Sound::Effect("SE15.WAV".into()));
                                self.wait = Wait::Ticks(6);
                            }
                        }
                    }
                } else if let Some(u) = b.unit_of(a(1) as usize) {
                    // 隐藏的部队在原位出现 — 该格被占则最近的空格（原版 FUN_004590ce → FUN_00444c58）。
                    // 原版仅隐藏（状态 1）部队，画面移动 + SE15（特殊部队涌出）+ 4 单位等待
                    if !b.units[u].visible && !b.units[u].gone && b.units[u].hp > 0 {
                        let (x, y) = (b.units[u].x, b.units[u].y);
                        b.place_at(u, x, y);
                        b.units[u].visible = true;
                        b.units[u].fade = 16;
                        b.ai_dirty = true;
                        let w = b.appear_fx(u);
                        self.wait = Wait::Ticks(w);
                    }
                }
            }
            0x55 => {
                // 增援·再登场（原版 FUN_00417d2c → FUN_0045b181 → FUN_004448a1）：
                // 方式 0/FFFF = 人物，1 = 出击编号(0..14)。仅将撤退·退场的部队（状态 3 = gone）重置 HP·MP·状态后重新放到 (x, y)
                let mode = if a(0) == 0xFFFF { 0 } else { a(0) };
                let pid = if mode == 1 {
                    (a(2) >= 0 && (a(2) as usize) < 15).then(|| b.sortie.get(a(2) as usize).copied()).flatten()
                } else {
                    Some(a(1) as usize)
                };
                if let Some(u) = pid.and_then(|p| if a(0) == 1 { b.sortie_unit(p) } else { b.unit_of(p) }) {
                    if b.units[u].gone {
                        let max_hp = b.units[u].off.hp_max(&b.items) as i32;
                        let max_mp = b.units[u].off.mp_max(&b.items) as i32;
                        let un = &mut b.units[u];
                        un.max_hp = max_hp;
                        un.hp = max_hp;
                        un.mp = max_mp;
                        un.state = [3; 5];
                        un.mv_state = 3;
                        un.status = 0;
                        un.acted = false;
                        un.gone = false;
                        un.leave = None;
                        un.pose = None;
                        un.motion = None;
                        un.end_dir = None;
                        un.fade = 16;
                        un.dir = battle::orig_dir(a(5)).unwrap_or(0);
                        b.place_at(u, a(3), a(4));
                        b.units[u].visible = true;
                        b.ai_dirty = true;
                        let w = b.appear_fx(u);
                        self.wait = Wait::Ticks(w);
                    }
                }
            }
            0x4D => {
                // 更改部队状态（原版 FUN_004174fe → FUN_0045ca55 / FUN_0045cdde）：
                // 0 方式（0 人物，1 出击编号，2 区域），1 人物，2 出击编号，3..6 x1 y1 x2 y2，7 阵营，
                // 8 能力种类（0..4，FFFF 无），9 程度（0 降低·1 普通·2 提高），10 状态异常位（0x80 = 解除），11 减 HP，12 减 MP
                let (mode, x1, y1, x2, y2, side) = (a(0), a(3), a(4), a(5), a(6), a(7));
                let pick: Vec<usize> = (0..b.units.len())
                    .filter(|&i| {
                        let u = &b.units[i];
                        if !u.visible || u.hp <= 0 {
                            return false;
                        }
                        match mode {
                            1 => a(2) >= 0 && b.sortie.get(a(2) as usize).and_then(|&p| b.sortie_unit(p)) == Some(i),
                            2 => {
                                let in_side = u.in_camp(side);
                                in_side && (x1..=x2).contains(&u.x) && (y1..=y2).contains(&u.y)
                            }
                            _ if (0x400..=0x402).contains(&a(1)) => b.event_unit == Some(i),
                            _ => b.unit_of(a(1) as usize) == Some(i),
                        }
                    })
                    .collect();
                let (stat, lvl, st, hp, mp) = (a(8), a(9), a(10), a(11), a(12));
                b.fx_queue.clear();
                let mut effs: Vec<(Option<u8>, battle::FxEffect)> = Vec::new();
                for i in pick {
                    if stat != 0xFFFF && (0..5).contains(&stat) {
                        let new = match lvl {
                            0 => 1,
                            2 => 5,
                            _ => 3,
                        };
                        let old = b.units[i].state[stat as usize];
                        let id = (new != old).then(|| battle::Battle::stat_fx_id(stat as u8, new > old));
                        effs.push((id, battle::FxEffect { u: i, set: 0, clear: 0, stat: Some((stat as usize, new)) }));
                    }
                    if st != 0xFFFF && st != 0 {
                        if st & 0x80 == 0 {
                            effs.push((battle::Battle::status_fx_id(st as u8), battle::FxEffect { u: i, set: st as u8, clear: 0, stat: None }));
                        } else {
                            effs.push((Some(44), battle::FxEffect { u: i, set: 0, clear: st as u8 & 0x7F, stat: None }));
                        }
                    }
                    // HP·MP 扣减该量但保留 1（值为字节）
                    let un = &mut b.units[i];
                    if hp != 0 {
                        un.hp = (un.hp - (hp & 0xFF)).max(1);
                    }
                    if mp != 0 {
                        un.mp = (un.mp - (mp & 0xFF)).max(1);
                    }
                }
                for (id, e) in effs {
                    b.queue_effect(id, e);
                }
                if b.next_status_fx() {
                    self.wait = Wait::Fx;
                }
            }
            0x4E => {
                // 更改 AI（原版 FUN_00416aeb）：0 = 一个人物，其他 = 区域 (x1,y1)-(x2,y2) 内的阵营部队。
                // 阵营：0 曹操军 1 友军 2·3 敌 4 我军全体 5 敌军全体 6 全部。之后是 AI 种类，目标人物，目标 x, y
                let (mode, pid, ai, tp, tx, ty) = (a(0), a(1), a(7), a(8), a(9), a(10));
                let (x1, y1, x2, y2, side) = (a(2), a(3), a(4), a(5), a(6));
                let pick: Vec<usize> = (0..b.units.len())
                    .filter(|&i| {
                        let u = &b.units[i];
                        if !u.visible || u.hp <= 0 {
                            return false;
                        }
                        if mode == 0 || mode == 0xFFFF {
                            return u.person == pid as usize;
                        }
                        let in_side = u.in_camp(side);
                        in_side && (x1..=x2).contains(&u.x) && (y1..=y2).contains(&u.y)
                    })
                    .collect();
                if ai < 7 {
                    for i in pick {
                        let u = &mut b.units[i];
                        u.ai = ai as u8;
                        u.ai_target = matches!(ai, 4 | 6).then_some((tx, ty));
                        u.ai_person = matches!(ai, 3 | 5).then_some(tp as usize);
                    }
                    b.ai_dirty = true;
                }
            }
            0x31 | 0x53 => {
                // 退场 op31 / 撤退·死亡 op53（原版 FUN_004154ec·FUN_00417992 → FUN_004438a5）：
                // 方式 0 = 一个人物，其他 = 区域 (x1,y1)-(x2,y2) 的阵营。op53 最后参数 1 = 死亡
                let (mode, pid, x1, y1, x2, y2, side) = (a(0), a(1), a(2), a(3), a(4), a(5), a(6));
                let pick: Vec<usize> = (0..b.units.len())
                    .filter(|&i| {
                        let u = &b.units[i];
                        if !u.visible || u.leave.is_some() {
                            return false;
                        }
                        if mode == 0 || mode == 0xFFFF {
                            return u.person == pid as usize;
                        }
                        let in_side = u.in_camp(side);
                        in_side && (x1..=x2).contains(&u.x) && (y1..=y2).contains(&u.y)
                    })
                    .collect();
                let kind = if op == 0x31 { 1 } else if a(7) == 1 { 2 } else { 0 };
                let mut wait = 0;
                // 原版 FUN_004438a5 只将状态改为撤退(3)而 HP 保持不变 — “若 HP 为 0”事件不会再次触发（汜水关华雄无名甲两次的问题）
                for u in pick {
                    let (x, y) = (b.units[u].x, b.units[u].y);
                    if mode == 0 || mode == 0xFFFF {
                        b.focus(x, y);
                    }
                    wait = wait.max(b.start_leave(u, kind));
                }
                if wait > 0 {
                    self.wait = Wait::Ticks(wait);
                }
                if std::env::var("EKD5_DUMP").is_ok() {
                    self.log.push(format!("op{op:02x} {pid} kind{kind} wait{wait}"));
                }
            }
            0x4F => {
                // 更改方向（原版 FUN_00418375 → FUN_00459408）：人物，目标人物（FFFF = 用方向值），方向（0 上·1 右·2 下·3 左），
                // 背对（1 = 目标的反方向，FFFF 0），画面移到该部队 + 8 单位等待（FFFF 1），更改后 8 单位等待（FFFF 1）。
                // 仅方向改变时播放 SE06 并等待。仅地图上的部队
                let flag = |i: usize, d: i32| if a(i) == 0xFFFF { d } else { a(i) } == 1;
                let (back, look, after) = (flag(3, 0), flag(4, 1), flag(5, 1));
                if let Some(u) = b.unit_of(a(0) as usize).filter(|&u| b.units[u].visible && b.units[u].hp > 0) {
                    let want = if a(1) == 0xFFFF {
                        battle::orig_dir(a(2))
                    } else {
                        b.unit_of(a(1) as usize).filter(|&t| b.units[t].visible).map(|t| {
                            let (dx, dy) = (b.units[t].x - b.units[u].x, b.units[t].y - b.units[u].y);
                            let d = if dx.abs() > dy.abs() { if dx < 0 { 2 } else { 3 } } else if dy < 0 { 1 } else { 0 };
                            // 背对：反方向（我们的值 0↔1, 2↔3）
                            if back { d ^ 1 } else { d }
                        })
                    };
                    if let Some(d) = want.filter(|&d| d != b.units[u].dir) {
                        let mut w = 0;
                        if look {
                            let (x, y) = (b.units[u].x, b.units[u].y);
                            if x * battle::CELL < b.cam.0 || x * battle::CELL + battle::CELL > b.cam.0 + 640 || y * battle::CELL < b.cam.1 + battle::TOP_BAR || y * battle::CELL + battle::CELL > b.cam.1 + 480 {
                                b.focus(x, y);
                            }
                            w += 8;
                        }
                        b.units[u].dir = d;
                        b.units[u].pose = None;
                        b.sounds.push("SE06.WAV".into());
                        if after {
                            w += 8;
                        }
                        if w > 0 {
                            self.wait = Wait::Ticks(w * 3 / 2);
                        }
                    }
                }
            }
            0x50 => {
                // 动作（原版 FUN_00418539 → FUN_0045976f）：人物，动作 0..11（0 = 普通）。声音：6·7 SE07，8 SE06，其他 SE08
                if let Some(u) = b.unit_of(a(0) as usize) {
                    let m = a(1);
                    // 所需 tick（原版等待数）：9 = 2 张 × 6 次 × 8，6·7 攻击 4 张，8·10·12 短循环，其他一张
                    // 演出长度（脚本等待）。图像如原版保留到重绘
                    // 原版 FUN_0045976f 的等待（单位 1/20 秒）：6 4 张×1，7 2 次×4 张×2，8 16 张×2，9 6 张×8，10 2+3，11 9 张×2（升级旋转），12 5 张×2
                    let dur_units: u32 = match m {
                        6 => 4,
                        7 => 16,
                        8 => 32,
                        9 => 48,
                        10 => 5,
                        11 => 18,
                        12 => 10,
                        _ => 0,
                    };
                    b.units[u].pose = None;
                    b.units[u].motion = (1..=12).contains(&m).then_some((m as u8, if m == 11 { b.anim_tick } else { u32::MAX }));
                    let se = match m {
                        0 => None,
                        6 | 7 => Some("SE07.WAV"),
                        8 => Some("SE06.WAV"),
                        _ => Some("SE08.WAV"),
                    };
                    if let Some(se) = se {
                        b.sounds.push(se.into());
                    }
                    // 前后等待（参数 3·4，动作 0·11 除外）
                    let extra = if m != 0 && m != 11 { (if a(2) != 0 { 8 } else { 0 }) + (if a(3) != 0 { 8 } else { 0 }) } else { 0 };
                    let w = dur_units + extra;
                    if w > 0 {
                        self.wait = Wait::Ticks((w * 3).div_ceil(2));
                    }
                }
            }
            _ => {}
        }
    }

    /// 战斗事件条件（原版 op3f/25/2e/36/40/42/43）
    /// 将出击武将放到出击格（原版：本阵选择的出击武将在战斗剧本的 op4b 格 — 导入对话（op1c 变亮）时已在地图上。
    /// 例：汜水关导入中夏侯惇回头看曹操 op4f [1, 0]）。已存在的武将跳过
    fn place_sortie(&mut self) {
        let picked = self.sortie_chosen.is_some();
        let raw = match &self.sortie_chosen {
            Some(c) => c.clone(),
            None if self.roster.is_empty() => vec![0],
            None => self.roster.clone(),
        };
        let roster: Vec<usize> = if picked {
            raw
        } else {
            self.battle().map_or(raw.clone(), |b| raw.into_iter().filter(|&p| b.unit_of(p).is_none()).collect())
        };
        let offs: Vec<crate::officer::Officer> = roster.iter().map(|&p| self.officer(p)).collect();
        let Some(b) = self.battle() else { return };
        if b.started {
            return;
        }
        // 原版 FUN_00414600 / FUN_00418241：出击画面选择的武将直到 (0, 0) 角落格（S_13 第 10 格）全部部署
        if picked || b.slot_used.first().copied().unwrap_or(false) {
            for (k, &pid) in roster.iter().take(15).enumerate() {
                if !picked && !b.slot_used.get(k).copied().unwrap_or(false) {
                    break;
                }
                let Some(&(x, y)) = b.slots.get(k) else { break };
                if !b.sortie.contains(&pid) {
                    b.sortie.push(pid);
                }
                if b.sortie_unit(pid).is_none_or(|i| offs[k].trainer_exp && b.units[i].side != battle::Side::Player) {
                    let mut u = b.make_unit(offs[k].clone(), battle::Side::Player, x, y);
                    u.dir = b.slot_dir.get(k).copied().unwrap_or(0);
                    b.units.push(u);
                    let ui = b.units.len() - 1;
                    // 之后登场的格隐藏，其余放到空格（原版 FUN_00444c58）
                    if b.slot_hidden.get(k).copied().unwrap_or(false) {
                        b.units[ui].visible = false;
                    } else {
                        b.place_at(ui, x, y);
                    }
                }
            }
        }
    }

    /// 显示战斗名称。显示中则 false（剧本暂停）
    fn battle_title_step(&mut self) -> bool {
        const HOLD: u32 = 45;
        if let Some(idx) = self.battle_title {
            if self.imsg.is_none() {
                match self.assets.get("IMSG.E5") {
                    Asset::Pending => return false,
                    Asset::Ready(d) => self.imsg = Some(d),
                    Asset::Missing => {}
                }
            }
            let name = self.imsg_text(250 + idx);
            if name.is_empty() || std::env::var("EKD5_NOTITLE").is_ok() {
                self.battle_title = None;
                return true;
            }
            let m = match self.text_mask(&name, 64) {
                Ok(m) => m,
                Err(Pending) => return false,
            };
            self.battle_title = None;
            if let Some(b) = self.battle() {
                b.title_mask = Some(m);
            }
            self.title_t = Some((0, self.screen.level));
            self.screen.level = 16;
            if self.autoplay {
                self.log.push(format!("战斗名称 {name}"));
            }
        }
        let Some((t, lv)) = self.title_t else { return true };
        if t >= HOLD {
            self.title_t = None;
            self.screen.level = lv;
            if let Some(b) = self.battle() {
                b.title_mask = None;
            }
            return true;
        }
        // 最后 8 tick 变暗
        self.screen.level = if t + 8 >= HOLD { ((HOLD - t) * 2).min(16) as u8 } else { 16 };
        self.title_t = Some((t + 1, lv));
        false
    }

    fn battle_cond(&mut self, op: u16, args: &[Arg]) -> bool {
        let a = |i: usize| args.get(i).map_or(0, |a| a.i());
        // 若事件进行中（Phase::Script）则回到原回合（查看前一事件后的下一块条件时）
        let resume = self.resume.clone();
        let Some(b) = self.battle() else { return false };
        // 回合编号（原版 +0x10：FUN_00450dd9 曹操军 0，FUN_004508a8 友军 1·敌军 2 — 开始回合时决定并立即做事件检查 FUN_0044e658）
        let cur = match (&b.phase, &resume) {
            (battle::Phase::Script, Some(p)) => p.clone(),
            (p, _) => p.clone(),
        };
        let phase_no = match &cur {
            battle::Phase::Ai { side: battle::Side::Ally, .. } | battle::Phase::TurnBanner { side: battle::Side::Ally, .. } => 1,
            battle::Phase::Ai { side: battle::Side::Enemy, .. } | battle::Phase::TurnBanner { side: battle::Side::Enemy, .. } => 2,
            _ => 0,
        };
        match op {
            // 回合比较（0：以上，1：以下，2：等于）
            0x3F => match a(1) {
                0 => a(0) <= b.turn,
                1 => b.turn < a(0),
                _ => b.turn == a(0),
            },
            0x40 => phase_no == a(0),
            // 部队在格上（0x401 = 我军任意，0x402 = 敌军任意）
            // 命中的部队记为事件部队（原版 0x4c0568 → op3d 的 0x401）
            0x25 => {
                let (w, x, y) = (a(0), a(1), a(2));
                // 仅测试（作弊）自动进行：忽略“敌人进入该格”（要塞防守失败等 — 自动进行不会守格。原版没有）
                if b.cheat && w == 0x402 {
                    return false;
                }
                let hit = b.units.iter().position(|u| {
                    u.visible && u.hp > 0 && u.x == x && u.y == y && match w {
                        0x400 => true,
                        0x401 => u.side != battle::Side::Enemy,
                        0x402 => u.side == battle::Side::Enemy,
                        p => u.person == p as usize,
                    }
                });
                if hit.is_some() {
                    b.event_unit = hit;
                }
                hit.is_some()
            }
            // 矩形内（部队，x1, y1, x2, y2）
            0x26 => {
                let (w, x1, y1, x2, y2) = (a(0), a(1), a(2), a(3), a(4));
                if b.cheat && w == 0x402 {
                    return false;
                }
                let hit = b.units.iter().position(|u| {
                    u.visible && u.hp > 0 && (x1..=x2).contains(&u.x) && (y1..=y2).contains(&u.y) && match w {
                        0x400 => true,
                        0x401 => u.side != battle::Side::Enemy,
                        0x402 => u.side == battle::Side::Enemy,
                        p => u.person == p as usize,
                    }
                });
                if hit.is_some() {
                    b.event_unit = hit;
                }
                hit.is_some()
            }
            // 邻近（人物 a，人物 b）
            // 原版 FUN_00413e24 → FUN_0045cfc3：人物 a 周围 8 格。b 是人物则在那，最后参数为 1 则以此为准，
            // 0（FFFF）则必须是能互相攻击的位置（FUN_0045d2a1）。b 为 0x400~0x402 则周围 8 格有那种部队则为真
            0x2E => {
                let (pa, pb, adj_only) = (a(0), a(1), a(2) == 1);
                if pa == 0xFFFF || pb == 0xFFFF {
                    return false;
                }
                let live = |i: usize| b.units[i].visible && b.units[i].hp > 0;
                let Some(ua) = (0..b.units.len()).find(|&i| live(i) && b.units[i].person == pa as usize) else { return false };
                let near = |i: usize| i != ua && (b.units[i].x - b.units[ua].x).abs() <= 1 && (b.units[i].y - b.units[ua].y).abs() <= 1;
                if pb < 0x200 {
                    (0..b.units.len()).any(|v| live(v) && near(v) && b.units[v].person == pb as usize && (adj_only || (b.event_reach(ua, v) && b.event_reach(v, ua))))
                } else {
                    (0..b.units.len()).any(|v| {
                        live(v) && near(v) && match pb {
                            0x400 => true,
                            0x401 => b.units[v].side != battle::Side::Enemy,
                            0x402 => b.units[v].side == battle::Side::Enemy,
                            _ => false,
                        }
                    })
                }
            }
            // 能力比较：7 = HP（为 0 则撤退）
            0x36 => {
                let Some(u) = b.unit_of(a(0) as usize) else { return false };
                let v = b.units[u].hp.max(0);
                match a(3) {
                    0 => v >= a(2),
                    1 => v < a(2),
                    _ => v == a(2),
                }
            }
            // 胜利（原版 FUN_0044e6af）：非我军的胜利目标武将已撤退，或地图上无敌军
            0x42 => {
                if b.cheat && b.turn > 3 && !b.test_no_auto_win && std::env::var("EKD5_NOWIN").is_err() {
                    return true;
                }
                battle_won(b)
            }
            // 失败（原版 FUN_0044e7a4）：我军的失败目标武将已撤退，或地图上无我军（回合限制由引擎另外处理）
            0x43 => battle_lost(b),
            // 按阵营比较部队数（种类 0 我军/1 友军/2 敌/4 我军+友军/5 敌/6 全部，数，比较，区域?, x1, y1, x2, y2）— 原版 FUN_0044e93d
            0x41 => {
                let (kind, n, cmp, area) = (a(0), a(1), a(2), a(3) == 1);
                let (x1, y1, x2, y2) = (a(4), a(5), a(6), a(7));
                let cnt = b
                    .units
                    .iter()
                    .filter(|u| u.visible && u.hp > 0)
                    .filter(|u| !area || ((x1..=x2).contains(&u.x) && (y1..=y2).contains(&u.y)))
                    .filter(|u| u.in_camp(kind))
                    .count() as i32;
                match cmp {
                    0 => cnt >= n,
                    1 => cnt < n,
                    _ => cnt == n,
                }
            }
            0x38 | 0x48 => false,
            _ => {
                self.note(op);
                false
            }
        }
    }

    /// 第 1 节事件检查：将头部条件符合的块排队依次执行。有任何一个则 true
    fn check_events(&mut self) -> bool {
        // 原版 FUN_0044e658 → FUN_0041a5f6：依次处理第 1 节的块 — 查看条件，符合则将该正文执行到底后再看下一块条件
        // （前一事件开启的旗标立即反映到后一事件条件）。这里只生成待检查块列表，next_event 逐个查看条件
        let Some(vm) = self.vm.as_ref() else { return false };
        if vm.sections() <= 1 || vm.running {
            return false;
        }
        let Ok(blocks) = vm.blocks(1) else { return false };
        let mut q: Vec<(usize, usize)> = blocks.into_iter().enumerate().map(|(bi, (start, _))| (bi, start)).collect();
        q.reverse();
        self.event_queue = q;
        if !self.next_event() {
            return false;
        }
        if let Some(b) = self.battle() {
            let p = std::mem::replace(&mut b.phase, battle::Phase::Script);
            if self.resume.is_none() {
                self.resume = Some(p);
            }
        }
        true
    }

    /// 以当前状态查看块的条件。符合则返回正文位置
    fn eval_block(&mut self, bi: usize, start: usize) -> Option<usize> {
        let mut vm = self.vm.take()?;
        vm.pc = start;
        let mut ok = true;
        loop {
            match vm.fetch() {
                Ok((0, _)) => break,
                Ok((op, args)) => ok &= self.cond(op, &args),
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        let body = vm.pc;
        self.vm = Some(vm);
        if ok || self.force_block == Some(bi) {
            if self.force_block == Some(bi) {
                self.force_block = None;
            }
            if self.autoplay {
                self.log.push(format!("事件块 {bi}"));
            }
            Some(body)
        } else {
            None
        }
    }

    fn next_event(&mut self) -> bool {
        // 跳到剩余块中当前条件符合的第一个块的正文
        while let Some((bi, start)) = self.event_queue.pop() {
            let Some(body) = self.eval_block(bi, start) else { continue };
            let Some(vm) = self.vm.as_mut() else { return false };
            vm.section = 1;
            vm.ends.clear();
            vm.pc = body;
            if vm.enter_body(true).is_ok() {
                vm.running = true;
                return true;
            }
        }
        false
    }

    /// 战斗进行（脚本休息期间）
    fn update_battle(&mut self) {
        let running = self.vm.as_ref().is_some_and(|v| v.running);
        let inp0 = self.input.clone();
        if running || self.wait != Wait::None {
            // 对话·演出中也允许拖动画面查看（轻触用于翻对话故忽略）
            if let Some(b) = self.battle() {
                if b.duel.is_none() {
                    b.drag_input(&inp0);
                }
            }
            return;
        }
        if let Some(b) = self.battle() {
            // 敌军·友军回合，回合显示中也可拖动
            if matches!(b.phase, battle::Phase::Ai { .. } | battle::Phase::TurnBanner { .. } | battle::Phase::Attack { .. } | battle::Phase::Cast { .. }) {
                b.drag_input(&inp0);
            }
        }
        // 测试自动进行：我方回合等待时交给 AI
        if self.autoplay {
            if let Some(b) = self.battle() {
                if b.phase == battle::Phase::PlayerIdle {
                    b.phase = battle::Phase::Ai { side: battle::Side::Player, idx: 0, stage: 0 };
                }
            }
        }
        // 道具使用演出的物品图像
        let pal = self.screen.pal;
        let icons = self.icons.clone();
        let items = self.items.clone();
        if let Some(b) = self.battle() {
            if let battle::Phase::ToolUse { inv, .. } = b.phase {
                if b.tool_pic.is_none() {
                    b.tool_pic = b.inventory.get(inv).and_then(|&(id, _)| icons.item_big(&items, id, &pal));
                }
            }
        }
        // 被击倒的部队：先处理事件（死亡台词等），之后仅剩余部队撤退。曹操军主要武将先播撤退台词
        if self.imsg.is_none() {
            match self.assets.get("IMSG.E5") {
                Asset::Pending => return,
                Asset::Ready(d) => self.imsg = Some(d),
                Asset::Missing => {}
            }
        }
        if let Some(pid) = self.battle().and_then(|b| b.shout.take()) {
            let r3 = self.battle().map_or(0, |b| b.rand3());
            if let Some(pages) = self.shout_dialog(pid, r3) {
                if self.autoplay {
                    self.log.push(format!("会心呐喊 {}: {}", pages[0].name, pages[0].lines.join(" / ")));
                }
                if !self.battle_dialog(pages) {
                    if let Some(b) = self.battle() {
                        b.shout = Some(pid);
                    }
                }
                return;
            }
        }
        if let Some(pid) = self.battle().and_then(|b| b.retire_speaker()) {
            if let Some(pages) = self.retire_dialog(pid) {
                if self.autoplay {
                    self.log.push(format!("撤退台词 {}: {}", pages[0].name, pages[0].lines.join(" / ")));
                }
                if !self.battle_dialog(pages) {
                    if let Some(b) = self.battle() {
                        b.retire_said.retain(|&p| p != pid);
                    }
                }
                return;
            }
        }
        let w = self.battle().map_or(0, |b| b.retreat_fallen());
        if w > 0 {
            self.wait = Wait::Ticks(w);
            return;
        }
        let inp = self.input.clone();
        let autoplay = self.autoplay;
        // 指令菜单决定 SE02 / 取消 SE01（原版 FUN_0043f648, FUN_0045731d）
        if let Some(b) = self.battle() {
            use battle::Phase as P;
            if matches!(b.phase, P::Selected { .. } | P::Menu { .. } | P::Targeting { .. } | P::StratList { .. } | P::StratTarget { .. } | P::ToolList { .. } | P::ToolTarget { .. }) {
                let se = if inp.pressed & key::DECIDE != 0 || inp.tap { Some("SE02.WAV") } else if inp.pressed & key::CANCEL != 0 { Some("SE01.WAV") } else { None };
                if let Some(se) = se {
                    self.sounds.push(Sound::Effect(se.into()));
                }
            }
        }
        let casts: Vec<String> = match self.battle() {
            Some(b) => b.cast_log.drain(..).collect(),
            None => return,
        };
        if autoplay {
            for n in casts {
                self.log.push(match n.strip_prefix('@') {
                    Some(m) => m.to_string(),
                    None => format!("策略 {n}"),
                });
            }
        }
        // 准备回合提示大字（原版 FUN_0044cc86：“我方回合”/“敌军回合”，我军则“第 n 回合”或“最后回合”）
        let need = self.battle().and_then(|b| match b.phase {
            battle::Phase::TurnBanner { t: 0, side } if b.banner.is_none() && side != battle::Side::Ally => {
                Some((side, b.turn, b.turn_limit, if b.cols * battle::CELL < 0x2d0 { 48 } else { 64 }))
            }
            _ => None,
        });
        if let Some((side, turn, lim, h)) = need {
            let first = if side == battle::Side::Enemy { "敌军回合" } else { "我方回合" };
            let m1 = match self.text_mask(first, h) {
                Ok(m) => m,
                Err(Pending) => return,
            };
            let m2 = if side == battle::Side::Player {
                let s = if turn < lim { format!("第{turn:2}回合") } else { "最后回合".to_string() };
                match self.text_mask(&s, h) {
                    Ok(m) => Some(m),
                    Err(Pending) => return,
                }
            } else {
                None
            };
            if let Some(b) = self.battle() {
                b.banner = Some((m1, m2));
            }
        }
        let Some(b) = self.battle() else { return };
        if !b.started {
            return;
        }
        let mut check = false;
        match b.phase.clone() {
            battle::Phase::Script => {}
            battle::Phase::TurnBanner { t, side } => {
                if b.intro.is_some() {
                    return;
                }
                if t == 0 && side == battle::Side::Player && b.turn > 1 {
                    // 新回合：天气移动（原版 FUN_00450f0b → FUN_0044c102(.., 0xff)），改变则播放天气条演出
                    if let Some(f) = b.set_weather(0xFF) {
                        let at = b.weather_fx_at();
                        b.fx_queue.push_front((f, vec![at], None));
                    }
                }
                if t == 0 {
                    // 回合改变时原版重绘整张地图 → 脚本动作姿势解除
                    for u in b.units.iter_mut() {
                        u.motion = None;
                    }
                }
                if t == 1 {
                    check = true;
                }
                // 回合显示长度（原版 FUN_0044cc86 / FUN_004508a8）：我军 10+20 单位，敌军 20 单位，友军不显示但必须执行事件检查（S_41 马超伏兵等）
                let has = b.alive(side).next().is_some();
                let end = match side {
                    battle::Side::Player => 45,
                    battle::Side::Enemy if has => 30,
                    battle::Side::Enemy | battle::Side::Ally => 2,
                };
                // 回合显示快结束时处理状态恢复（原版 FUN_00450dd9 / FUN_004508a8：友军在曹操军回合开始时以 0..0x22 一起处理）
                if t + 1 == end && side != battle::Side::Ally {
                    b.start_side(side);
                    if b.next_status_fx() {
                        b.banner = None;
                        b.phase = battle::Phase::TurnBanner { side, t: t + 1 };
                        self.wait = Wait::Fx;
                        return;
                    }
                }
                if t >= end {
                    b.banner = None;
                    if b.step_turn_events() {
                        return;
                    }
                    if side == battle::Side::Player {
                        for u in b.units.iter_mut().filter(|u| u.side == battle::Side::Player) {
                            // 混乱则无法行动
                            u.acted = u.status & crate::strategy::status::CONFUSE != 0;
                        }
                        b.phase = battle::Phase::PlayerIdle;
                        let t = b.turn;
                        if self.autoplay {
                            if let Some(b) = self.battle() {
                                b.reset_ai_order();
                                b.phase = battle::Phase::Ai { side: battle::Side::Player, idx: 0, stage: 0 };
                            }
                        }
                        self.log.push(format!("我方回合 {t}回合"));
                        if std::env::var("EKD5_DUMP").is_ok() {
                            if let Some(b) = self.battle() {
                                let l: Vec<String> = b.units.iter().filter(|u| u.hp > 0).map(|u| format!("{:?}{}@{},{}{}a{}x{}st{}s{}j{}L{}", u.side, u.person, u.x, u.y, if u.visible { "" } else { "h" }, u.ai, u.acted as u8, u.status, u.sprite_idx, u.job, u.level)).collect();
                                let l = l.join(" ");
                                self.log.push(l);
                            }
                        }
                        let Some(b) = self.battle() else { return };
                        let lead = b.alive(battle::Side::Player).next();
                        if let Some(u) = lead {
                            let (x, y) = (b.units[u].x, b.units[u].y);
                            b.cursor = (x, y);
                            b.focus(x, y);
                        }
                        // 每回合自动存档：在事件处理改变阶段之前留下可操作状态的中途存档
                        if self.turn_autosave {
                            if let Some(q) = self.quick_save() {
                                self.turn_save_out = Some(q);
                            }
                        }
                    } else {
                        for u in b.units.iter_mut().filter(|u| u.side == side) {
                            u.acted = false;
                        }
                        b.reset_ai_order();
                        b.phase = battle::Phase::Ai { side, idx: 0, stage: 0 };
                    }
                } else if let battle::Phase::TurnBanner { t: tt, .. } = &mut b.phase {
                    *tt += 1;
                }
            }
            battle::Phase::Ai { side, .. } => {
                let (c, done) = b.update_ai();
                check = c;
                // 被击倒部队的撤退演出结束后进入下一段
                if done && !b.fallen_pending() {
                    b.phase = match side {
                        battle::Side::Player => battle::Phase::TurnBanner { t: 0, side: battle::Side::Ally },
                        battle::Side::Ally => battle::Phase::TurnBanner { t: 0, side: battle::Side::Enemy },
                        _ => {
                            b.turn += 1;
                            battle::Phase::TurnBanner { t: 0, side: battle::Side::Player }
                        }
                    };
                }
            }
            battle::Phase::Over { won, t } => {
                if t > 60 {
                    self.log.push(format!("战斗 {}", if won { "胜利" } else { "失败 — 重来" }));
                    if won {
                        self.award_merit_for_battle();
                        self.commit_battle();
                        self.stage += 1;
                        self.saved = None;
                    }
                    self.vm = None;
                    self.resume = None;
                    if !won {
                        self.game_over();
                    }
                    return;
                }
                b.phase = battle::Phase::Over { won, t: t + 1 };
            }
            _ => check = b.update_player(&inp),
        }
        if self.battle().is_some_and(|b| std::mem::take(&mut b.want_rewards)) {
            if let Some(p) = self.reward_view() {
                if let Some(b) = self.battle() {
                    b.phase = p;
                }
            }
        }
        if self.force_block.is_some() && matches!(self.battle().map(|b| &b.phase), Some(battle::Phase::PlayerIdle)) {
            check = true;
        }
        if check {
            // 事件可能连续发生，故逐个处理
            self.check_events();
        }
        // 快要分胜负时再做一次事件检查（胜负由脚本 op42/op43 事件决定）
        let ended = self.battle().is_some_and(|b| {
            b.started && !matches!(b.phase, battle::Phase::Script | battle::Phase::Over { .. } | battle::Phase::Deploy) && (battle_won(b) || battle_lost(b) || b.turn > b.turn_limit)
        });
        if !ended {
            self.end_checked = false;
        } else if !self.end_checked {
            self.end_checked = true;
            if self.check_events() {
                return;
            }
        }
        // 仅测试（作弊）自动进行：即使无法触发事件，无敌军也判胜利（原版没有）
        if let Some(b) = self.battle() {
            if b.cheat && b.started && b.turn > 0 && !matches!(b.phase, battle::Phase::Script | battle::Phase::Over { .. })
                && ((b.map_no == 57 && battle_won(b)) || !b.units.iter().any(|u| u.side == battle::Side::Enemy && u.hp > 0))
            {
                b.phase = battle::Phase::Over { won: true, t: 0 };
            }
        }
        // 回合限制（原版 FUN_00450f0b：最后一回合结束后曹操撤退 → 失败）
        if let Some(b) = self.battle() {
            // 回合提示结束并轮到曹操军时（原版在回合开始处理 FUN_00450f0b 中）
            let my_turn = matches!(b.phase, battle::Phase::PlayerIdle | battle::Phase::Ai { side: battle::Side::Player, .. });
            if b.started && my_turn && b.turn > b.turn_limit {
                // 先提示（原版 FUN_00431c4c(2, "战斗拖延太久，我军撤退。")），然后曹操军全部撤退（FUN_004438a5）
                if !b.limit_said {
                    b.limit_said = true;
                    b.ui.show_narration(vec!["战斗拖延太久，我军撤退。".into()]);
                    self.wait = Wait::Dialog;
                    return;
                }
                let mut w = 0;
                for i in 0..b.units.len() {
                    if b.units[i].side == battle::Side::Player && b.units[i].visible && b.units[i].hp > 0 && b.units[i].leave.is_none() {
                        w = w.max(b.start_leave(i, 0));
                    }
                }
                if w > 0 {
                    self.wait = Wait::Ticks(w);
                    return;
                }
                self.log.push("回合限制 — 失败".into());
                let Some(b) = self.battle() else { return };
                b.phase = battle::Phase::Over { won: false, t: 0 };
            }
        }
    }

    fn start_choice(&mut self, args: &[Arg]) {
        let (s, _, _) = encoding_rs::GBK.decode(args[0].bytes());
        if let Some(st) = self.ui() {
            st.choices = s.split('\n').filter(|l| !l.is_empty()).map(|l| l.to_string()).collect();
            st.choice_sel = 0;
        }
        self.wait = Wait::Choice;
    }

    /// 打开台词窗（战斗中则将画面对准说话的部队并显示气泡）。正在接收脸时则 false
    fn battle_dialog(&mut self, pages: Vec<story::Page>) -> bool {
        let pages = story::wrap_dialog_pages(pages, false);
        if let (Some(pid), Scene::Battle(b)) = (pages.first().and_then(|p| p.person), &mut self.scene) {
            if let Some(u) = b.unit_of(pid).filter(|&u| b.units[u].visible) {
                let (x, y) = (b.units[u].x, b.units[u].y);
                if x * battle::CELL < b.cam.0 + 24 || x * battle::CELL > b.cam.0 + 568 || y * battle::CELL < b.cam.1 + 24 || y * battle::CELL > b.cam.1 + 408 {
                    b.focus(x, y);
                }
                b.ui.speaker_y = Some(y * battle::CELL - b.cam.1 + 24);
                b.ui.speaker_cell = Some((x, y));
            } else {
                b.ui.speaker_y = None;
                b.ui.speaker_cell = None;
            }
        }
        // 战斗：每一方说话部队的格子（多人连续说话时气泡跟随）
        let cells: Vec<Option<((i32, i32), i32)>> = match &self.scene {
            Scene::Battle(b) => pages
                .iter()
                .map(|p| p.person.and_then(|pid| b.unit_of(pid)).filter(|&u| b.units[u].visible).map(|u| ((b.units[u].x, b.units[u].y), b.units[u].y * battle::CELL - b.cam.1 + 24)))
                .collect(),
            _ => Vec::new(),
        };
        let (packs, assets) = (&mut self.packs, &mut self.assets);
        let st = match &mut self.scene {
            Scene::Story(s) => Some(&mut **s),
            Scene::Battle(b) => Some(&mut b.ui),
            _ => None,
        };
        if let Some(st) = st {
            st.narration = false;
            if st.show_dialog(packs, assets, pages).is_err() {
                return false;
            }
            st.page_cells = cells;
            self.wait = Wait::Dialog;
        }
        true
    }

    /// 撤退台词（原版 FUN_0040c3fd：IMSG 650+人物，"\n" 是换行）
    fn retire_dialog(&mut self, pid: usize) -> Option<Vec<story::Page>> {
        let m = self.imsg.as_ref()?;
        let r = crate::imsg_record(m, 650 + pid)?;
        let e = r.iter().position(|&b| b == 0).unwrap_or(r.len());
        let t = encoding_rs::GBK.decode(&r[..e]).0.to_string();
        let lines: Vec<String> = t.split("\\n").filter(|l| !l.is_empty()).map(|l| l.to_string()).collect();
        if lines.is_empty() {
            return None;
        }
        let name = self.persons.get(pid).map(|p| p.name.clone()).unwrap_or_default();
        Some(vec![story::Page { person: Some(pid), face: Some(self.face_of(pid)), name, lines }])
    }

    /// 会心攻击呐喊（原版 FUN_0040c4b2：固有台词 21 人用 IMSG 700+序号，其他用 721 + 人物 +16 音色种类×3 + 随机数 3）
    fn shout_dialog(&mut self, pid: usize, r3: usize) -> Option<Vec<story::Page>> {
        const OWN: [usize; 21] = [0, 1, 2, 3, 6, 7, 9, 13, 15, 16, 17, 33, 34, 36, 57, 84, 95, 108, 109, 119, 32];
        let k = match OWN.iter().rposition(|&p| p == pid) {
            Some(i) => 700 + i,
            None => 721 + self.person_data.get(pid * 32 + 16).copied().unwrap_or(0) as usize * 3 + r3,
        };
        let m = self.imsg.as_ref()?;
        let r = crate::imsg_record(m, k)?;
        let e = r.iter().position(|&b| b == 0).unwrap_or(r.len());
        let t = encoding_rs::GBK.decode(&r[..e]).0.to_string();
        let lines: Vec<String> = t.split("\\n").filter(|l| !l.is_empty()).map(|l| l.trim_end().to_string()).collect();
        let name = self.persons.get(pid).map(|p| p.name.clone()).unwrap_or_default();
        Some(vec![story::Page { person: Some(pid), face: Some(self.face_of(pid)), name, lines }])
    }

    /// 台词 "&名字\n文字…&名字\n文字…" → 各页（原版 FUN_00415a60：每个 '&' 一窗）
    fn parse_dialog(&self, text: &[u8]) -> Vec<story::Page> {
        let (s, _, _) = encoding_rs::GBK.decode(text);
        let mut pages = Vec::new();
        for seg in s.split('&').filter(|x| !x.is_empty()) {
            let mut lines = seg.split('\n');
            let mut name = lines.next().unwrap_or("").trim().to_string();
            let body: Vec<String> = lines.filter(|l| !l.is_empty()).map(|l| l.to_string()).collect();
            // 战斗中 "&数字" = 该出击编号部队（原版 FUN_00415a60：不在地图上则跳过剩余台词）
            let pid = if let (Ok(k), Scene::Battle(b)) = (name.parse::<usize>(), &self.scene) {
                match b.sortie.get(k).copied().filter(|&p| b.sortie_unit(p).is_some_and(|u| b.units[u].visible && b.units[u].hp > 0)) {
                    Some(p) => {
                        name = self.persons.get(p).map(|x| x.name.clone()).unwrap_or_default();
                        Some(p)
                    }
                    None => break,
                }
            } else {
                self.persons.iter().position(|p| p.name == name)
            };
            let wrapped = story::wrap_lines(&body, if pid.is_some() { 320 } else { 384 });
            for chunk in wrapped.chunks(4) {
                pages.push(story::Page { person: pid, face: pid.map(|i| self.face_of(i)), name: name.clone(), lines: chunk.to_vec() });
            }
        }
        pages
    }

    /// 对话脸编号（原版 FUN_00407997：通常 脸+7，曹操为 0..7 按状态，部分人物按进度固定脸）
    fn face_of(&self, pid: usize) -> u16 {
        // 原版 FUN_00407997
        let st = self.face_state;
        let normal = self.persons.get(pid).map_or(7, |p| p.face + 7);
        match pid {
            0 => {
                let k = match st & 0xF {
                    v @ 1..=3 => v as u16,
                    _ => 0,
                };
                if self.chapter < 2 { k } else { k + 4 }
            }
            1 if st & 0xF == 4 => 0xE0,
            1 if st & 0x80 == 0 => 0xDF,
            0x23 if st & 0x10 != 0 => 0xD6,
            8 if st & 0x20 != 0 => 0xE2,
            4 if st & 0x40 != 0 => 0xE3,
            _ => normal,
        }
    }

    /// 设置战场逻辑视口尺寸（逻辑像素）。Web 在窗口尺寸变化时调用；非战斗场景仍按 640×480 渲染
    pub fn set_viewport(&mut self, w: i32, h: i32) {
        self.viewport = (w.clamp(640, 2560), h.clamp(480, 1600));
    }

    /// 当前生效的逻辑画面尺寸：战场（无固定 640×480 弹窗时）按窗口扩展，其余为 640×480
    fn active_view(&self) -> (i32, i32) {
        if let Scene::Battle(b) = &self.scene {
            if self.sortie_ui.is_none() && self.info_ui.is_none() && self.equip_ui.is_none() && self.merit_ui.is_none() && self.trainer_ui.is_none() {
                let (vw, vh) = self.viewport;
                // 视口不超过地图本身（按比例缩小），避免小地图在大窗口里出现大片黑边
                let (mw, mh) = (b.cols * battle::CELL, b.rows * battle::CELL);
                let scale = (mw as f64 / vw.max(1) as f64).min(mh as f64 / vh.max(1) as f64).min(1.0);
                let (w, h) = ((vw as f64 * scale).floor() as i32, (vh as f64 * scale).floor() as i32);
                if w >= W as i32 && h >= H as i32 {
                    return (w, h);
                }
                return (W as i32, H as i32);
            }
        }
        (W as i32, H as i32)
    }

    pub fn render(&mut self) -> &[u8] {
        let (vw, vh) = self.active_view();
        self.screen.resize(vw as usize, vh as usize);
        self.screen.begin_frame();
        if let Scene::Battle(b) = &mut self.scene {
            b.set_view((vw, vh));
        }
        let full_frame = self.letterbox() == 0;
        let scr = &mut self.screen;
        let hide_scene_title = full_frame || self.camp.is_some();
        match &mut self.scene {
            Scene::Boot => scr.clear(0),
            Scene::Title { pic, t } => {
                scr.clear(0);
                scr.blit(pic, 0, ((H - pic.h) / 2) as i32, None);
                scr.level = (*t / 2).min(16) as u8;
            }
            Scene::Story(st) => {
                if st.mark.is_empty() {
                    st.mark = self.mark_data.clone();
                }
                // 打开武将情报等全屏面板时隐藏章节/地点页眉，避免压住面板标题
                let title_timer = st.title_timer;
                if hide_scene_title {
                    st.title_timer = 0;
                }
                st.render(scr, self.font.as_ref(), self.tick, full_frame);
                st.title_timer = title_timer;
            }
            Scene::Battle(b) => b.render(scr, self.font.as_ref(), self.tick, self.ui_time_ms),
            Scene::Over { pic, t, sel } => {
                scr.clear(0);
                if let Some(p) = pic {
                    scr.blit(p, 0, 40, None);
                }
                scr.level = (*t / 2).min(16) as u8;
                if *t > 40 {
                    if let Some(f) = &self.font {
                        let hi = palette::nearest(&scr.pal, [255, 255, 255]);
                        let lo = palette::nearest(&scr.pal, [120, 100, 80]);
                        // 并排放在下方黑条
                        let dim = palette::nearest(&scr.pal, [60, 50, 40]);
                        let can_regroup = self.camp_snap.as_ref().is_some_and(|c| c.0 + 1 == self.stage);
                        for (k, s) in ["再次挑战", "重新整备（返回作战会议）"].iter().enumerate() {
                            let c = if k == 1 && !can_regroup { dim } else if *sel == k { hi } else { lo };
                            let x = if k == 0 { 120 } else { 420 };
                            story::draw_text(scr, f, x, 452, s, c);
                        }
                    }
                }
            }
            Scene::End { .. } => {
                scr.clear(0);
                scr.level = 16;
                if let Some(f) = &self.font {
                    story::draw_text(scr, f, 250, 220, "- 完 -", 18);
                    story::draw_text(scr, f, 176, 260, "感谢游玩", 18);
                }
            }
        }
        self.render_camp();
        self.render_equip();
        self.render_sortie();
        self.render_info();
        self.render_merit();
        self.render_trainer();
        let scr = &mut self.screen;
        if let Some(e) = &self.error {
            if let Some(f) = &self.font {
                scr.fill(0, 0, 640, 20, 0);
                story::draw_text(scr, f, 4, 2, &format!("错误：{e}"), 251);
            }
        }
        scr.rgba()
    }

    /// 剧情有上下黑带，覆盖面板和战场使用完整画面。
    pub fn letterbox(&self) -> i32 {
        // 本阵四个按钮在 y=390..440，列表和物品窗则可能超出剧情有效区。
        let full_camp = self.camp.as_ref().is_some_and(|c| {
            c.info.is_some() || matches!(c.view, camp::CampView::Menu(_) | camp::CampView::Talk(..)
                | camp::CampView::Items(..) | camp::CampView::Missed(..))
        });
        if matches!(self.scene, Scene::Story(_)) && self.info_ui.is_none() && self.equip_ui.is_none()
            && self.sortie_ui.is_none() && self.merit_ui.is_none() && self.trainer_ui.is_none() && !full_camp && self.error.is_none()
        {
            40
        } else {
            0
        }
    }

    /// 触摸拖动时按指针事件即时平移战场相机（不等逻辑 tick）
    pub fn drag_update(&mut self, mx: i32, my: i32) -> bool {
        if self.info_ui.is_some() || self.equip_ui.is_some() || self.sortie_ui.is_some() || self.merit_ui.is_some() || self.trainer_ui.is_some() {
            return false;
        }
        if let Scene::Battle(b) = &mut self.scene { b.drag_pan(mx, my) } else { false }
    }

    /// 新一次按下：重置拖动起点（避免 pointermove 使用上一手势的旧 drag）。
    pub fn drag_begin(&mut self, mx: i32, my: i32) {
        if self.info_ui.is_some() || self.equip_ui.is_some() || self.sortie_ui.is_some() || self.merit_ui.is_some() || self.trainer_ui.is_some() {
            return;
        }
        if let Scene::Battle(b) = &mut self.scene { b.drag_begin(mx, my); }
    }

    /// 存档："第1轮;阶段;开启的旗标们;加入武将们"
    pub fn snapshot(&self) -> String {
        let flags: Vec<String> = self.flags.iter().enumerate().filter(|(_, &f)| f).map(|(i, _)| i.to_string()).collect();
        let roster: Vec<String> = self.roster.iter().map(|r| r.to_string()).collect();
        let merit_mode = self.merit_mode;
        let trainer_on = self.trainer_on;
        let offs: Vec<String> = self
            .officers
            .values()
            .map(|o| {
                let it = |x: Option<(u8, u8)>| x.map_or("255.0".into(), |(i, l)| format!("{i}.{l}"));
                let basic = format!(
                    "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
                    o.person,
                    o.level,
                    o.exp,
                    it(o.weapon),
                    it(o.armor),
                    o.acc.unwrap_or(255),
                    o.gear_exp[0],
                    o.gear_exp[1],
                    o.job,
                    o.stats.map(|v| v.to_string()).join("."),
                    o.max_hp,
                    o.max_mp,
                    o.base.map(|v| v.to_string()).join(".")
                );
                let mut s = basic;
                if merit_mode {
                    s = format!(
                        "{s}:{}:{}:{}:{}",
                        o.merit_alloc.map(|v| v.to_string()).join("."),
                        o.merit_spent,
                        o.raw_hp,
                        o.raw_mp
                    );
                }
                if trainer_on {
                    s = format!("{s}:{}", o.trainer_exp as u8);
                }
                s
            })
            .collect();
        let inv: Vec<String> = self.inventory.iter().map(|(i, l)| format!("{i}.{l}")).collect();
        let spr: Vec<String> = self.sprite_over.iter().map(|(p, v)| format!("{p}.{v}")).collect();
        // 战斗阶段中生成的存档也要带上前面剧情阶段本阵决定的出击（选择的武将·出击规则·最大人数）
        let ids = |v: &[usize]| v.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(".");
        let chosen = self.sortie_chosen.as_deref().filter(|c| !c.is_empty()).map_or("-".into(), ids);
        let rule = self.last_camp_rule.as_ref().map_or("-".into(), |r| format!("{}/{}/{}", r.max, ids(&r.forced), ids(&r.excluded)));
        if trainer_on {
            format!("5;{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{}", self.stage, flags.join(","), roster.join(","), offs.join(","), self.gold, inv.join(","), self.fame, self.face_state, self.chapter, spr.join(","), chosen, rule, self.sortie_max, self.carry as u8, self.hard as u8, self.merit_mode as u8, self.merit_pool, self.merit_claimed.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","), 1u8, trainer::hex_encode(&self.jobs), trainer::hex_encode(&self.terrain_tab))
        } else if merit_mode {
            format!("4;{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{}", self.stage, flags.join(","), roster.join(","), offs.join(","), self.gold, inv.join(","), self.fame, self.face_state, self.chapter, spr.join(","), chosen, rule, self.sortie_max, self.carry as u8, self.hard as u8, self.merit_mode as u8, self.merit_pool, self.merit_claimed.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))
        } else {
            format!("3;{};{};{};{};{};{};{};{};{};{};{};{};{};{};{}", self.stage, flags.join(","), roster.join(","), offs.join(","), self.gold, inv.join(","), self.fame, self.face_state, self.chapter, spr.join(","), chosen, rule, self.sortie_max, self.carry as u8, self.hard as u8)
        }
    }

    /// 读取（从标题画面开始则从该阶段起）
    pub fn restore(&mut self, s: &str) -> bool {
        // 本阵继承存档（中途存档格式）
        if s.starts_with('{') {
            return self.quick_restore(s);
        }
        let f: Vec<&str> = s.split(';').collect();
        if f.len() < 4 || !matches!(f[0], "1" | "2" | "3" | "4" | "5") {
            return false;
        }
        let merit_on = (f[0] == "4" || f[0] == "5") && f.get(16) == Some(&"1");
        let trainer_on = f[0] == "5";
        let trainer_tables = if trainer_on {
            if f.len() < 22 || f.get(19) != Some(&"1") {
                return false;
            }
            let Some(tables) = trainer::decode_tables(f[20], f[21]) else { return false };
            Some(tables)
        } else {
            None
        };
        if trainer_on {
            let mut ids = std::collections::HashSet::new();
            let valid_id = |s: &str| s.parse::<usize>().ok().filter(|&p| p < trainer::PERSON_LIMIT);
            let valid_item = |s: &str| s.split_once('.').is_some_and(|(id, lv)| {
                id.parse::<usize>().is_ok_and(|id| id < trainer::ITEM_COUNT)
                    && lv.parse::<u8>().is_ok_and(|lv| (1..=9).contains(&lv))
            });
            let valid_roster = f[3].split(',').filter(|s| !s.is_empty())
                .all(|s| valid_id(s).is_some_and(|p| ids.insert(p)));
            let mut officers = std::collections::HashSet::new();
            let valid_officers = f[4].split(',').filter(|s| !s.is_empty()).all(|s| {
                let fields: Vec<_> = s.split(':').collect();
                fields.len() >= 13 && valid_id(fields[0]).is_some_and(|p| officers.insert(p))
                    && fields[8].parse::<usize>().is_ok_and(|j| j < trainer::JOB_COUNT)
                    && fields[3..5].iter().all(|&gear| gear == "255.0" || valid_item(gear))
                    && fields[5].parse::<usize>().is_ok_and(|id| id == 255 || id < trainer::ITEM_COUNT)
            });
            if !valid_roster || !valid_officers || !ids.is_subset(&officers)
                || !f[6].split(',').filter(|s| !s.is_empty()).all(valid_item)
            {
                return false;
            }
        }
        let Ok(stage) = f[1].parse() else { return false };
        self.stage = stage;
        self.officers.clear();
        self.quick = None;
        self.saved = None;
        self.flags.fill(false);
        for x in f[2].split(',').filter_map(|v| v.parse::<usize>().ok()) {
            if x < self.flags.len() {
                self.flags[x] = true;
            }
        }
        self.roster = f[3].split(',').filter_map(|v| v.parse().ok()).collect();
        let mut exp_ids: Vec<usize> = Vec::new();
        self.pending_offs = f.get(4).map_or(Vec::new(), |o| {
            o.split(',').filter_map(|e| {
                let v: Vec<&str> = e.split(':').collect();
                let n = |i: usize| v.get(i).and_then(|x| x.parse::<u32>().ok());
                // 旧版本存档中没有（按等级重新计算）
                let grown = |v: &[&str]| -> Option<(u8, [u16; 5], u16, u16, Option<[u8; 5]>)> {
                    let st: Vec<u16> = v.get(9)?.split('.').filter_map(|x| x.parse().ok()).collect();
                    let base: Option<[u8; 5]> = v
                        .get(12)
                        .and_then(|s| s.split('.').map(|x| x.parse().ok()).collect::<Option<Vec<u8>>>())
                        .and_then(|b| b.try_into().ok());
                    Some((v.get(8)?.parse().ok()?, st.try_into().ok()?, v.get(10)?.parse().ok()?, v.get(11)?.parse().ok()?, base))
                };
                let merit = (|| -> Option<([u8; 5], u32, u16, u16)> {
                    if !merit_on {
                        return None;
                    }
                    let alloc: [u8; 5] = v.get(13)?.split('.').map(|x| x.parse().ok()).collect::<Option<Vec<u8>>>()?.try_into().ok()?;
                    Some((alloc, v.get(14)?.parse().ok()?, v.get(15)?.parse().ok()?, v.get(16)?.parse().ok()?))
                })();
                if trainer_on {
                    let exp_at = if merit_on { 17 } else { 13 };
                    if v.get(exp_at).copied() == Some("1") {
                        if let Some(p) = n(0) {
                            exp_ids.push(p as usize);
                        }
                    }
                }
                let eq = |i: usize| -> Option<(u8, u8)> {
                    let (a, b) = v.get(i)?.split_once('.')?;
                    let a: u8 = a.parse().ok()?;
                    (a != 255).then_some((a, b.parse().ok()?))
                };
                Some((n(0)? as usize, n(1)? as u8, n(2)? as u8, eq(3), eq(4), n(5).filter(|&x| x != 255).map(|x| x as u8), [n(6).unwrap_or(0) as u8, n(7).unwrap_or(0) as u8], grown(&v), merit))
            }).collect()
        });
        self.pending_trainer_exp = exp_ids;
        self.gold = f.get(5).and_then(|g| g.parse().ok()).unwrap_or(0);
        self.inventory = f.get(6).map_or(Vec::new(), |s| {
            s.split(',').filter_map(|e| {
                let (a, b) = e.split_once('.')?;
                Some((a.parse().ok()?, b.parse().ok()?))
            }).collect()
        });
        self.fame = f.get(7).and_then(|g| g.parse().ok()).unwrap_or(0);
        self.face_state = f.get(8).and_then(|g| g.parse().ok()).unwrap_or(0);
        self.chapter = f.get(9).and_then(|g| g.parse().ok()).unwrap_or(0);
        self.sprite_over = f.get(10).map_or(Default::default(), |s| {
            s.split(',').filter_map(|e| {
                let (a, b) = e.split_once('.')?;
                Some((a.parse().ok()?, b.parse().ok()?))
            }).collect()
        });
        let ids = |s: &str| -> Vec<usize> { s.split('.').filter_map(|x| x.parse().ok()).collect() };
        self.sortie_chosen = f.get(11).filter(|s| **s != "-").map(|s| ids(s));
        self.last_camp_rule = f.get(12).filter(|s| **s != "-").and_then(|s| {
            let v: Vec<&str> = s.split('/').collect();
            Some(camp::SortieRule { max: v.first()?.parse().ok()?, forced: ids(v.get(1)?), excluded: ids(v.get(2)?) })
        });
        self.sortie_max = f.get(13).and_then(|g| g.parse().ok()).unwrap_or(1);
        self.carry = f.get(14) == Some(&"1");
        self.hard = f.get(15) == Some(&"1");
        self.merit_mode = merit_on;
        self.merit_pool = if self.merit_mode { f.get(17).and_then(|x| x.parse().ok()).unwrap_or(0) } else { 0 };
        self.merit_claimed = if self.merit_mode {
            f.get(18).map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or_default()
        } else {
            Vec::new()
        };
        let was_trainer = self.trainer_on;
        self.trainer_on = trainer_on;
        self.trainer_open = false;
        self.trainer_pending_backup = None;
        self.trainer_backup_out = None;
        self.trainer_ui = None;
        if let Some((j, t)) = trainer_tables {
            self.jobs = Rc::new(j);
            self.terrain_tab = Rc::new(t);
        } else if was_trainer {
            self.jobs = Rc::new(Vec::new());
            self.terrain_tab = Rc::new(Vec::new());
        }
        self.merit_ui = None;
        self.last_merit_award = None;
        self.restored_stage = true;
        self.check_regroup_mode();
        true
    }

    /// 名声计量条颜色（原版 FUN_00478905：MARK 8×8 花纹 0x00 填充，0xC0 其余，0x40 高亮）— 每条纹行 RGB，3×8×3 字节
    pub fn gauge_colors(&mut self) -> Vec<u8> {
        let Asset::Ready(m) = self.assets.get("MARK.E5") else { return Vec::new() };
        let mut out = Vec::new();
        for o in [0x00usize, 0xC0, 0x40] {
            for y in 0..8 {
                let c = m.get(o + y * 8).copied().unwrap_or(0) as usize;
                out.extend(self.screen.pal[c]);
            }
        }
        out
    }

    /// 大文字样式（Web 用原版粗圆体绘制 "@txt/高度/文字"，没有则用位图字体）
    /// 为使长章节标题·战斗名称不在 640 宽画面左右被截断，按文字长度自动缩小高度（最大宽 528px）
    fn text_mask(&mut self, text: &str, h: i32) -> Result<duel::Mask, Pending> {
        let units: i32 = text.chars().map(|c| if (c as u32) < 0x80 { 1 } else { 2 }).sum::<i32>().max(1);
        let h = h.min((1056 / units).max(24)) & !1;
        let fb = |e: &Self| e.font.as_ref().map(|f| duel::fallback_mask(f, text, h)).unwrap_or_default();
        let mut m = match self.assets.get(&format!("@txt/{h}/{text}")) {
            Asset::Pending => return Err(Pending),
            Asset::Ready(d) => duel::parse_mask(&d).unwrap_or_else(|| fb(self)),
            Asset::Missing => fb(self),
        };
        m.text = text.to_string();
        m.size = h;
        Ok(m)
    }

    /// 单挑准备（原版 FUN_0044b778）：两名武将的图像·脸·名字，背景 LOGO.E5[5]。接收中则 Err
    fn make_duel(&mut self, who: [usize; 2]) -> Result<duel::Duel, Pending> {
        let mut fs = Vec::new();
        for &p in &who {
            let info = self.battle().and_then(|b| b.unit_of(p).map(|u| {
                let un = &b.units[u];
                (un.side, un.job, un.level, un.sprite_idx)
            }));
            let (side, job, level, sidx) = match info {
                Some(i) => i,
                None => {
                    let o = self.officer(p);
                    (battle::Side::Enemy, o.job, o.level as i32, battle::sprite_index(p, o.job, battle::Side::Enemy))
                }
            };
            let mov = self.packs.get(&mut self.assets, "UNIT_MOV.E5", sidx)?.unwrap_or_default();
            let atk = self.packs.get(&mut self.assets, "UNIT_ATK.E5", sidx)?.unwrap_or_default();
            let spc = self.packs.get(&mut self.assets, "UNIT_SPC.E5", sidx)?.unwrap_or_default();
            let face_no = self.face_of(p);
            let face = self.packs.get(&mut self.assets, "FACE.E5", face_no as usize)?.unwrap_or_default();
            let name = self.persons.get(p).map(|x| x.name.clone()).unwrap_or_default();
            let big_name = self.text_mask(&name, 64)?;
            // 兵种（原版 FUN_00407bc0）：2·4 = 骑马兵种，行走音效（FUN_00441634 → FUN_004414fb）
            let g = if job < 0x27 { job as usize / 3 } else if job < 0x35 { job as usize - 0x1A } else { 0x1B };
            let step = match g {
                0 | 3 | 4 | 11 | 13 => Some(24),
                5 | 21 | 22 => Some(25),
                20 => None,
                _ => Some(23),
            }
            .map(|n| format!("SE{n:02}.WAV"));
            fs.push(duel::Fighter {
                person: p,
                name,
                pics: duel::Sprites {
                    mov: Rc::new(Pic::new(48, 48 * 11, mov)),
                    atk: Rc::new(Pic::new(64, 64 * 12, atk)),
                    spc: Rc::new(Pic::new(48, 48 * 5, spc)),
                },
                face: Pic::face(face_no, face),
                side: match side {
                    battle::Side::Player => 0,
                    battle::Side::Ally => 1,
                    battle::Side::Enemy => 2,
                },
                cavalry: g == 2 || g == 4,
                step,
                level,
                big_name,
                shown: false,
                x: 0,
                right: false,
                last: None,
                dark: false,
            });
        }
        let bg = self.packs.get(&mut self.assets, "LOGO.E5", 5)?.map(|d| Rc::new(Pic::new(624, 384, d)));
        let vs = self.text_mask("VS", 64)?;
        let win = self.text_mask("胜 负", 96)?;
        let f1 = fs.pop().unwrap();
        let f0 = fs.pop().unwrap();
        Ok(duel::Duel::new([f0, f1], bg, vs, win, self.screen.pal, self.music_now))
    }

    /// 单挑结束（原版 FUN_0044ba60）：清除，并显示获胜的右侧我军武将经验窗（FUN_00452964）与升级（FUN_00408d42）
    fn end_duel(&mut self) {
        let jobs = self.jobs.clone();
        let merit = self.merit_mode;
        let Some(b) = self.battle() else { return };
        let Some(d) = b.duel.take() else { return };
        b.ui.speaker_y = None;
        b.ui.speaker_cell = None;
        let p = d.f[1].person;
        if d.exp > 0 && d.f[1].side == 0 {
            if let Some(u) = b.unit_of(p) {
                let un = &mut b.units[u];
                let (ex, lv) = (un.off.exp.min(100) as i32, un.off.level);
                un.off.gain_exp_with_merit(&jobs, d.exp as u32, merit);
                let to = if un.off.level > lv || un.off.exp == 0xFF { 100 } else { un.off.exp as i32 };
                let (hp, mp) = (un.hp, un.mp);
                b.dmg_win = Some(b.make_dmg_win(u, (hp, hp), (mp, mp), (ex, to)));
                if b.units[u].off.level as i32 > b.units[u].level {
                    let nl = b.units[u].off.level as i32;
                    b.levelups.push_back((u, nl));
                }
                self.wait = Wait::DuelExp;
            }
        }
    }

    /// 游戏结束（原版 FUN_0042e65c）
    fn game_over(&mut self) {
        self.sounds.push(Sound::Music(None));
        self.sounds.push(Sound::EffectStop);
        self.sounds.push(Sound::Effect("SE40.WAV".into()));
        self.scene = Scene::Over { pic: None, t: 0, sel: 0 };
        self.vm = None;
        self.wait = Wait::None;
    }

    /// 打开战斗菜单（Web 按钮）
    pub fn open_menu(&mut self) {
        if self.merit_ui.is_some() || self.trainer_ui.is_some() {
            return;
        }
        if self.camp.is_some() {
            self.camp_menu = true;
        } else if let Scene::Battle(b) = &mut self.scene {
            b.open_menu = true;
        }
    }

    /// 右侧栏“菜单”当前是否真的可用（避免剧情/过场/动画中按了没反应）
    pub fn can_open_menu(&self) -> bool {
        if self.merit_ui.is_some() || self.trainer_ui.is_some() {
            return false;
        }
        if self.error.is_some() || self.wait != Wait::None || self.vm.as_ref().is_some_and(|v| v.running) {
            return false;
        }
        if let Some(c) = &self.camp {
            return matches!(c.view, camp::CampView::Field | camp::CampView::Menu(_));
        }
        match &self.scene {
            Scene::Battle(b) if b.started => matches!(
                b.phase,
                battle::Phase::Deploy
                    | battle::Phase::PlayerIdle
                    | battle::Phase::Selected { .. }
                    | battle::Phase::Peek { .. }
            ),
            _ => false,
        }
    }

    /// 右侧栏“地图”当前是否可用（只有战斗且小地图已载入时显示全图）
    pub fn can_toggle_map(&self) -> bool {
        if self.error.is_some() {
            return false;
        }
        match &self.scene {
            Scene::Battle(b) if b.started => b.minimap.is_some() && !matches!(b.phase, battle::Phase::Over { .. }),
            _ => false,
        }
    }

    /// 右侧栏“取消”当前是否有可取消/可关闭的内容
    pub fn can_cancel(&self) -> bool {
        if self.error.is_some() {
            return false;
        }
        if self.info_ui.is_some() || self.equip_ui.is_some() || self.sortie_ui.is_some() || self.merit_ui.is_some() || self.trainer_ui.is_some() || self.camp.is_some() {
            return true;
        }
        matches!(&self.scene, Scene::Battle(b) if b.started && !matches!(b.phase, battle::Phase::Over { .. }))
    }

    /// Web：战场滚轮平移相机（像素）。返回 true 表示地图消费；false 交给列表/菜单滚动。
    pub fn wheel_pan(&mut self, dx: i32, dy: i32) -> bool {
        if let Scene::Battle(b) = &mut self.scene {
            b.wheel_pan(dx, dy)
        } else {
            false
        }
    }

    /// 测试：若在等待选项则选第 n 个（从 1 起）。已选择则 true
    pub fn force_choice(&mut self, n: i32) -> bool {
        if self.wait != Wait::Choice {
            return false;
        }
        self.finish_choice(n);
        true
    }

    fn finish_choice(&mut self, n: i32) {
        self.choice = n;
        if self.merit_mode {
            if let Some(b) = self.battle() {
                if b.ui.choices.get(n.wrapping_sub(1) as usize).is_some_and(|s| s.contains("撤退")) {
                    b.merit_withdrew = true;
                }
            }
        }
        if let Some(st) = self.ui() {
            st.choices.clear();
        }
        self.wait = Wait::None;
    }

    /// 是否在等待翻过台词·字幕（用于快进）
    pub fn waiting_text(&self) -> bool {
        matches!(self.wait, Wait::Dialog | Wait::Key)
    }

    /// Web：视频结束
    pub fn movie_done(&mut self) {
        if self.wait == Wait::Movie {
            self.wait = Wait::None;
        }
    }

    pub fn take_sounds(&mut self) -> Vec<Sound> {
        std::mem::take(&mut self.sounds)
    }
}

/// 从地图上退出的部队（原版部队状态 3·4）
fn fallen(u: &battle::Unit) -> bool {
    u.gone || (u.visible && u.hp <= 0)
}

/// 原版 FUN_0044e6af：胜利目标武将（非我军）已退出或地图上无敌军
fn battle_won(b: &battle::Battle) -> bool {
    if let Some(p) = b.win_target {
        if b.units.iter().any(|u| u.side != battle::Side::Player && u.person == p && fallen(u)) {
            return true;
        }
    }
    !b.units.iter().any(|u| u.side == battle::Side::Enemy && u.visible && u.hp > 0)
}

/// 原版 FUN_0044e7a4：失败目标武将（曹操军·友军 0..0x24）已退出或曹操军全部退出（尚未登场的部队 = 状态 1 视为剩余）
fn battle_lost(b: &battle::Battle) -> bool {
    if std::env::var("EKD5_DEBUG_LOST").is_ok() {
        let fallen_info: Vec<String> = b.units.iter().filter(|u| u.side != battle::Side::Enemy).map(|u| format!("{:?}p{} hp{} vis{} gone{} leave{:?}", u.side, u.person, u.hp, u.visible, u.gone, u.leave)).collect();
        eprintln!("LOSTCHECK turn{} lose{:?} win{:?} players: {:?} total {}", b.turn, b.lose_target, b.win_target, fallen_info, b.units.len());
    }
    if let Some(p) = b.lose_target {
        if b.units.iter().any(|u| u.side != battle::Side::Enemy && u.person == p && fallen(u)) {
            return true;
        }
    }
    b.units.iter().any(|u| u.side == battle::Side::Player) && !b.units.iter().any(|u| u.side == battle::Side::Player && !fallen(u))
}
