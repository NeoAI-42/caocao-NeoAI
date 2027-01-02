//! 战斗（S_xx.EEX）。地图：HMnn.E5（48×48 格图像按格顺序拼接的 8 位），地形 HEXZMAP[n]（头部 2 字节 = 宽/高像素÷16，之后每格地形编号），
//! 调色板 SPALET[n]。部队图像 UNIT_MOV[i]（48×48 × 11 帧：0-1 下，2-3 上，4-5 侧，9-10 指示），i = 组×3 + 阵营（原版 FUN_00441da9 / FUN_00406ce7 / FUN_00406e15）。
//! 职业表 DATA.E5[3]（27 字节：移动力，移动类型，能力成长 5，HP 等级，MP 等级，可装备 18），
//! 地形表 DATA.E5[4]（每种移动类型 60 字节：地形效果 30（10 = 100%），移动消耗 30（0xFF = 不可通行））。
//! 攻击/伤害公式与敌方行为在原版分析前做了简化。

use super::screen::{Pic, Screen};
use super::story::{self, draw_text, frame_box};
use super::{key, Input};
use crate::font::Font;
use crate::officer::Officer;
use crate::strategy::{self, status, Effect, Strategy};
use std::collections::VecDeque;
use std::rc::Rc;

mod observe;

pub const CELL: i32 = 48;

/// 界面闪烁半周期（真实时间毫秒）：亮 350ms / 灭 350ms，整周期 700ms
const UI_BLINK_MS: f64 = 350.0;

fn ui_blink_on(ms: f64) -> bool {
    ((ms / UI_BLINK_MS) as u64) % 2 == 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Side {
    Player,
    Ally,
    Enemy,
}

impl Side {
    /// 部队图像阵营编号（0 敌 红，1 友军 橙，2 我军 蓝）
    /// 图像颜色（原版 FUN_00441da9：部队 +5 阵营 = 曹操军 0，友军 1，敌 2）
    fn color(self) -> usize {
        match self {
            Side::Player => 0,
            Side::Ally => 1,
            Side::Enemy => 2,
        }
    }
    pub fn hostile(self, o: Side) -> bool {
        (self == Side::Enemy) != (o == Side::Enemy)
    }
}

fn three() -> u8 {
    3
}

/// 天气表（原版 0x498930）：气候 5 种 × 6 格。0 晴 1 阴 2 雨 3 暴雨 4 雪
pub const WEATHER: [[u8; 6]; 5] = [[0, 0, 0, 1, 2, 3], [0, 0, 0, 0, 1, 2], [0, 1, 2, 2, 3, 3], [0, 0, 1, 1, 4, 4], [0, 1, 4, 4, 4, 4]];
/// 上方信息条高度 — 摄像机最多可再向上越过地图这么多，使最上排部队不被信息条遮挡
/// （原版工具栏在地图窗口之外单独存在）
pub const TOP_BAR: i32 = 24;
pub const WEATHER_NAME: [&str; 5] = ["晴", "阴", "雨", "暴雨", "雪"];
/// 天气图像位置（上方条内，[菜单] 左侧 — 216×50 缩小为 80×18）
pub const WEATHER_WIN: (i32, i32, i32, i32) = (480, 3, 80, 18);
/// 策略·道具列表一屏最大行数及行高
const LIST_VIS: usize = 12;
const LIST_ROW_H: i32 = 24;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PopupPick {
    None,
    Row(usize),
    Close,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Unit {
    pub person: usize,
    pub side: Side,
    pub x: i32,
    pub y: i32,
    /// 绘制位置（像素，移动中插值）
    pub px: f32,
    pub py: f32,
    pub path: VecDeque<(i32, i32)>,
    /// 0 下，1 上，2 左，3 右
    pub dir: u8,
    pub hp: i32,
    pub max_hp: i32,
    pub level: i32,
    pub job: u8,
    /// 能力（原版武将记录）
    pub off: Officer,
    pub mp: i32,
    /// 能力状态（3 = 普通，<3 ×0.7，≥4 ×1.2）— 原版部队 +0x18..
    pub state: [u8; 5],
    /// 移动状态（原版 +0x1d，3 普通 / 小于 3 移动力 −1 / 4 以上 +2 — FUN_004418b0）
    #[serde(default = "three")]
    pub mv_state: u8,
    /// 状态异常位（毒 2，混乱 4，麻痹 8，封策 0x10）
    pub status: u8,
    pub acted: bool,
    pub visible: bool,
    /// 完成撤退·退场（原版部队状态 3·4）。与尚未登场的部队区分
    #[serde(default)]
    pub gone: bool,
    /// 脚本 AI（原版表 0x498bf8 → 内部模式，Battle::ai_mode）：0 只攻击移动范围内敌人（无则原地），1 靠近攻击，2 原地固守，
    /// 3 朝武将，4 朝地点（到达后变 0），5 跟随武将（不攻击），6 朝地点（不攻击，到达后变 0）
    pub ai: u8,
    /// AI 3·5 的目标武将
    pub ai_person: Option<usize>,
    pub ai_target: Option<(i32, i32)>,
    #[serde(skip)]
    pub sprite: Option<Rc<Pic>>,
    /// 攻击图像（UNIT_ATK 64×64×12：下 0-3，上 4-7，侧 8-11），特殊（UNIT_SPC 48×48×5：防御 0-2，受击 3，胜利 4）
    #[serde(skip)]
    pub atk: Option<Rc<Pic>>,
    #[serde(skip)]
    pub spc: Option<Rc<Pic>>,
    pub sprite_idx: usize,
    pub pose: Option<u8>,
    pub fade: u8,
    /// 离开演出（种类 0 撤退 / 1 退场 / 2 死亡，进行 tick）— 原版 FUN_00443b0b
    pub leave: Option<(u8, u32)>,
    /// 脚本动作（op50，原版 FUN_0045976f 的 1..12）与剩余 tick — 短暂显示后恢复原图像
    pub motion: Option<(u8, u32)>,
    /// 涌出登场（原版 FUN_004590ce 的特殊登场：从上方每 4 行 12 单位）进行 tick
    #[serde(default)]
    pub appear: Option<u32>,
    /// 第三势力（原版篇 3：敌军列表参数 1 — 移动·攻击与敌军相同，阵营条件 2 = 仅敌军 / 3 = 仅第三势力 / 5 = 两者）
    #[serde(default)]
    pub third: bool,
    /// 脚本移动后朝向（原版 FUN_0045b467 参数 4）
    #[serde(default)]
    pub end_dir: Option<u8>,
}

impl Unit {
    /// 原版阵营编号（0 曹操军，1 友军，2 敌军，3 第三势力）
    pub fn camp(&self) -> i32 {
        match self.side {
            Side::Player => 0,
            Side::Ally => 1,
            Side::Enemy if self.third => 3,
            Side::Enemy => 2,
        }
    }

    /// 剧本阵营条件（原版 FUN_0044e93d）：0..3 该阵营，4 曹操军·友军，5 敌军·第三势力，其他 全部
    pub fn in_camp(&self, k: i32) -> bool {
        let c = self.camp();
        match k {
            0..=3 => c == k,
            4 => c <= 1,
            5 => c >= 2,
            _ => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeploySlot {
    pub sortie_idx: usize,
    pub x: i32,
    pub y: i32,
    pub dir: u8,
    pub hidden: bool,
    pub fixed: bool,
    pub default_person: Option<usize>,
    pub cur_person: Option<usize>,
}

/// 战斗阶段
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// 脚本进行中（无输入）
    Script,
    /// 战斗开始前直接布置出击部队位置（固定武将除外自由更换·默认布置·随机布置）
    Deploy,
    PlayerIdle,
    Selected { unit: usize, cells: Vec<(i32, i32)> },
    /// 查看无法操作的部队（敌·友军·已行动的我军）的移动范围（原版 FUN_0043f648：按键则涂范围，下次按键关闭）
    Peek { unit: usize, cells: Vec<(i32, i32)> },
    Moving { unit: usize, from: (i32, i32) },
    Menu { unit: usize, from: (i32, i32) },
    Targeting { unit: usize, from: (i32, i32), cells: Vec<(i32, i32)> },
    Attack { unit: usize, target: usize, t: u32 },
    /// 选择策略
    StratList { unit: usize, from: (i32, i32), list: Vec<u8> },
    StratTarget { unit: usize, from: (i32, i32), sid: u8, cells: Vec<(i32, i32)> },
    /// 策略施放演出
    Cast { unit: usize, sid: u8, cell: (i32, i32), t: u32 },
    /// 选择道具（持有品编号们）
    ToolList { unit: usize, from: (i32, i32), list: Vec<usize> },
    ToolTarget { unit: usize, from: (i32, i32), inv: usize, cells: Vec<(i32, i32)> },
    /// 使用道具演出（原版 FUN_0041ecb2）：拿起物品（5 单位）→ SE41，举过头顶（10 单位）→ 渗入对方（16 单位）→ 效果·HP 窗
    ToolUse { unit: usize, target: usize, inv: usize, t: u32 },
    /// 俘虏晋升演出（原版 FUN_0041fa2b）：旋转 → 变亮 → 以新兵种变暗 → 通知
    Promote { unit: usize, target: usize, t: u32 },
    Ai { side: Side, idx: usize, stage: u8 },
    /// 原版战斗菜单（0 菜单，1 武将一览，2 持有物品，3 地形信息，4 胜利条件，5 战斗奖励）— 列表与逐行部队
    Sys { kind: u8, list: Box<super::ui::ListBox>, units: Vec<usize> },
    TurnBanner { t: u32, side: Side },
    Over { won: bool, t: u32 },
}

/// 演出结束后应用到该部队的状态变化（原版在演出后改动数值）
#[derive(Clone, Debug)]
pub struct FxEffect {
    pub u: usize,
    pub set: u8,
    pub clear: u8,
    pub stat: Option<(usize, u8)>,
}

/// 伤害·恢复窗：数值分五次变化
/// 升级演出（原版 FUN_00407758）：旋转 18 tick，然后每个通知窗（消息速度 +1）×10 tick（FUN_00431a4d）
#[derive(Clone)]
pub struct LvUp {
    pub u: usize,
    pub msgs: VecDeque<String>,
    pub t: u32,
}

/// 装备升级演出（原版 FUN_004087df）：部队，格（0 武器 1 防具），物品，新等级，tick
#[derive(Clone, Copy)]
pub struct GearUp {
    pub u: usize,
    pub slot: u8,
    pub id: u8,
    pub lv: u8,
    pub t: u32,
}

impl GearUp {
    /// 动作结束并弹出“… 等级提升！”通知的 tick（武器：旋转 15 + 挥砍 2 次 24 / 防具：旋转 15 + 防御 12 + 3 + 防御 12）
    fn msg_at(&self) -> u32 {
        if self.slot == 0 { 39 } else { 42 }
    }
    /// 结果窗出现的 tick（通知后 60 tick），结束（10 单位 + 4 秒）
    fn win_at(&self) -> u32 {
        self.msg_at() + 60
    }
    fn end_at(&self) -> u32 {
        self.win_at() + 135
    }
}

/// 是否有收音韵（最后一个字）
// 俘虏晋升演出时间（tick）：旋转 27，变亮·变暗各 16 单位
const PROMO_SPIN: u32 = 27;
const PROMO_SWAP: u32 = PROMO_SPIN + 24;
const PROMO_END: u32 = PROMO_SWAP + 24;

pub(super) fn has_batchim(s: &str) -> bool {
    s.chars().rev().find(|c| !c.is_whitespace()).is_some_and(|c| {
        let n = c as u32;
        if (0xAC00..=0xD7A3).contains(&n) {
            (n - 0xAC00) % 28 != 0
        } else if c.is_ascii_digit() {
            // 原版 FUN_004105c9：数字末位（0 零，1 一，3 三，6 六，7 七，8 八 有收音韵）
            matches!(c, '0' | '1' | '3' | '6' | '7' | '8')
        } else {
            false
        }
    })
}

#[derive(Clone, Copy, Debug)]
pub enum TurnStep {
    Poison(usize),
    Recover(usize),
}

#[derive(Clone, Debug)]
pub struct DmgWin {
    pub u: usize,
    pub hp: (i32, i32),
    pub mp: (i32, i32),
    pub ex: (i32, i32),
    pub wex: (i32, i32),
    pub aex: (i32, i32),
    pub t: u32,
    pub slow: bool,
    pub note: Option<String>,
    pub after_bean: Option<(usize, i32, i32)>,
}

impl DmgWin {
    pub fn new(u: usize, hp: (i32, i32), mp: (i32, i32), ex: (i32, i32)) -> Self {
        Self { u, hp, mp, ex, wex: (0, 0), aex: (0, 0), t: 0, slow: false, note: None, after_bean: None }
    }

    /// 当前显示的值（原版：每 2 tick 1/5，回合开始恢复缓慢填满）
    fn at(&self, v: (i32, i32)) -> i32 {
        if self.slow {
            let k = self.t.min(18) as i32;
            v.0 + (v.1 - v.0) * k / 18
        } else {
            // 原版 FUN_00452964：分 5 次 × 1 单位（1.5 tick）减少
            let k = (self.t * 2 / 3).min(5) as i32;
            v.0 + (v.1 - v.0) * k / 5
        }
    }
}

struct Drag {
    start: (i32, i32),
    camera: (i32, i32),
    moved: bool,
    menu: bool,
    legacy_decide: bool,
}

struct ListDrag {
    start_y: i32,
    start_top: usize,
    moved: bool,
    row: usize,
    legacy_decide: bool,
}

pub struct Battle {
    pub map_no: usize,
    pub map: Option<Pic>,
    pub cols: i32,
    pub rows: i32,
    pub terrain: Vec<u8>,
    pub cam: (i32, i32),
    /// 当前逻辑视口尺寸（由 Engine 按窗口设置；默认 640×480）
    pub view: (i32, i32),
    pub units: Vec<Unit>,
    pub phase: Phase,
    pub turn: i32,
    pub turn_limit: i32,
    pub cursor: (i32, i32),
    /// 用于叠加绘制台词/解说
    pub ui: story::Story,
    pub slots: Vec<(i32, i32)>,
    /// 反映第 0 节移动（op32 方式 1）后的实际起始格坐标
    pub slot_pos: Vec<(i32, i32)>,
    /// 出击格是否在剧本中实际指定（区分 (0,0) 角落布置 S_13 第 10 格与空的后方格）
    pub slot_used: Vec<bool>,
    /// 出击格是否为“稍后登场”（原版 op4b 最后参数 1 → op4c 方式 1 用出击编号叫出）
    pub slot_hidden: Vec<bool>,
    /// 第 0 节登场（op4c 方式 1）后仍隐藏的援军·伏兵格
    pub slot_cur_hidden: Vec<bool>,
    /// 出击格方向（原版 op4b 参数 3，转为我方方向值）
    pub slot_dir: Vec<u8>,
    /// 第 0 节按人物编号直接移动的曹操军武将（固定布置判定辅助）
    pub s0_scripted_pids: Vec<usize>,
    /// 战斗开始前布置槽列表（非空则布置阶段进行中）
    pub deploy_slots: Vec<DeploySlot>,
    pub deploy_sel: Option<usize>,
    pub deploy_focus_idx: usize,
    pub deploy_hover_btn: Option<u8>,
    /// 行动指令窗的当前选中行（键盘/初始为第一个可用项；鼠标悬停仅视觉）
    menu_sel: usize,
    /// 渲染用的最近一次玩家输入（用于纯视觉的悬停反馈）
    ui_input: Input,
    hover_cell: Option<(i32, i32)>,
    /// 布置完成后立即播放的“作战开始”演出待机标志
    pub pending_intro: bool,
    pub targets: Vec<usize>,
    /// 胜利目标武将（原版 op45 参数 5 → +0x3d04/06：该武将撤退则胜利）·失败目标武将（参数 7 → +0x3d08/0a：通常为曹操）
    pub win_target: Option<usize>,
    pub lose_target: Option<usize>,
    /// 战斗全体等级补正（原版 op45 参数 3 → DAT_004a159b：50 以下 +值，以上 −(值−50)）
    pub level_bias: i32,
    pub message: Option<(String, u32)>,
    pub popup: Option<(i32, i32, String, u32)>,
    pub objective: String,
    pub started: bool,
    drag: Option<Drag>,
    pub jobs: Rc<Vec<u8>>,
    pub terrain_tab: Rc<Vec<u8>>,
    /// 物品表（DATA.E5[1]）
    pub items: Rc<Vec<u8>>,
    /// 进行中的物理攻击打击队列（原版 FUN_00406851：齐射打击单位）
    pub strikes: VecDeque<Strike>,
    /// 策略表
    pub strategies: Rc<Vec<Strategy>>,
    /// 持有品（物品，等级）— 战斗结束后归还引擎
    pub inventory: Vec<(u8, u8)>,
    pub rng: u32,
    pub attack_target: Option<(usize, u32)>,
    /// 显示颜色（移动范围，攻击范围，我军条，敌条，白，黄，黑）
    pub col: [u8; 7],
    /// 测试用：我军强化
    pub cheat: bool,
    /// 功勋模式（由 Engine 在创建 / 读档时注入；关闭时走原版全部规则）
    pub merit_mode: bool,
    /// 测试用：我军先原地结阵迎击数回合再推进（自动通关测试，不是原版行为）
    pub test_hold_ai: bool,
    pub test_wait_until_turn: i32,
    pub test_beacon: Option<(i32, i32)>,
    pub test_beacon_turn: i32,
    pub test_player_999: bool,
    pub test_focus_person: Option<usize>,
    pub test_no_auto_win: bool,
    /// 测试用自动推进：连续未对敌造成伤害的回合数（用于打破对峙）
    ai_stall: u32,
    ai_last_turn: i32,
    ai_last_enemy_hp: i32,
    ai_last_near: i32,
    strike_t: u32,
    killed_by: Option<usize>,
    /// 本次攻击是否触发方天画戟连击（原版 FUN_0043fbea：仅一次）
    chained: bool,
    /// 豆袋自动使用演出队列·进行状态（部队，恢复前 HP，恢复后 HP）及延迟的攻击者经验结算
    bean_queue: VecDeque<(usize, i32, i32)>,
    bean_anim: Option<(usize, i32, i32, u32)>,
    pending_flush: Option<usize>,
    cast_fx: Vec<(i32, i32)>,
    /// 地图物体（op58）：(x, y, 种类, 原始地形)。种类 0 火，1 草堆，2 燃烧草堆，4.. 城门等（GATE.E5）
    pub objs: Vec<(i32, i32, u8, u8)>,
    /// 按格的叠加图像种类（0xFF 无，原版地图 +8000）
    pub overlay: Vec<u8>,
    /// 叠加图像（MARK.E5：火 4 张，草堆 2 张，燃烧草堆 2 张）
    pub mark_tiles: Vec<Pic>,
    /// 覆盖绘制的 GATE.E5 图像（编号，x, y）— 引擎读取并贴上
    pub gate_queue: Vec<(usize, i32, i32)>,
    /// 目标区域显示（op5b：x1, y1, x2, y2）
    pub goal_zone: Option<(i32, i32, i32, i32)>,
    /// op47 敌列表顺序（op55 编号指定用）
    pub list47: Vec<usize>,
    /// 出击顺序（原版 DAT_0049d708 列表 = 出击格顺序）。脚本的“方式 1 = 出击编号”指向它
    pub sortie: Vec<usize>,
    /// 单挑画面
    pub duel: Option<super::duel::Duel>,
    /// 战斗开始演出进行 tick（原版 op5a FUN_0044db19：从边缘打开并显示“作战开始”）
    pub intro: Option<u32>,
    pub intro_mask: Option<super::duel::Mask>,
    /// 战斗名称文字（有则代替地图在黑屏上只显示名称）
    pub title_mask: Option<super::duel::Mask>,
    /// 回合提示大字（阵营，回合）
    pub banner: Option<(super::duel::Mask, Option<super::duel::Mask>)>,
    /// 策略演出（原版 MEFF/MCALL）
    pub fx: Option<super::fx::Fx>,
    /// 策略演出后续阶段（MCALL 后每个目标 MEFF — 原版 FUN_00423b57）
    cast_stages: VecDeque<(u8, Vec<(i32, i32)>)>,
    /// 策略效果后接着看的演出（八阵图按结果·青龙打击·按目标结果 — 原版 FUN_0042437d / FUN_00424b40）
    post_fx: Vec<(u8, Vec<(i32, i32)>)>,
    /// 天气（原版 0x4be480：+0x11 气候，+4 格 — op45 参数 8·9）。每回合格随机移动（FUN_0044c102）
    pub weather_kind: u8,
    pub weather_pos: u8,
    /// 天气图像（天气，WEATHER.E5 项 = 216×50 × 4 张）
    pub weather_pic: Option<(u8, Rc<Vec<u8>>)>,
    /// 演出读取请求（演出编号，中心们）— 引擎读取为 fx
    pub fx_req: Option<(u8, Vec<(i32, i32)>)>,
    cast_applied: bool,
    cast_end: Option<u32>,
    /// 要发出的音效（引擎取走）
    pub sounds: Vec<String>,
    pub icons: Rc<super::icons::Icons>,
    /// 全图（原版 SMLMAP.E5，每格 6 像素）及是否显示
    pub minimap: Option<Rc<Pic>>,
    /// MARK.E5 原始（地形遮挡掩码·计量条花纹·图标）
    pub mark: Rc<Vec<u8>>,
    /// 人物名字（信息窗）
    pub names: Rc<Vec<String>>,
    pub show_minimap: bool,
    /// 全图键盘光标（键盘操作全图时的跳转位置）
    map_cur: Option<(i32, i32)>,
    /// 在移动范围格子上显示地形适性百分比（显示用，非原版）
    pub show_terrain_pct: bool,
    /// 点看过的部队信息窗（部队，剩余 tick）
    info_unit: Option<(usize, u32)>,
    /// 伤害·恢复窗（原版 FUN_00452964 / FUN_00452016）
    pub dmg_win: Option<DmgWin>,
    /// 升级等待（部队，新等级）与当前显示的升级（原版 FUN_00407758：旋转动作 11，SE11，通知窗）
    pub levelups: VecDeque<(usize, i32)>,
    pub lvup: Option<LvUp>,
    /// 装备升级行与进行中的演出
    pub gearups: VecDeque<GearUp>,
    pub gear_anim: Option<GearUp>,
    /// 演出用 tick
    pub anim_tick: u32,
    /// 界面闪烁用 tick（每渲染帧 +1，不受战斗倍速影响）
    pub ui_tick: u32,
    /// 下次要显示的窗们（策略命中多人时）
    dmg_queue: VecDeque<DmgWin>,
    /// 策略演出中目标格留下的数字（部队，量，MP 则 true）— 原版 FUN_0042459c → FUN_00451ad1
    cast_nums: Vec<(usize, i32, bool)>,
    /// 依次播放的状态变化演出（MEFF 编号，中心）— 原版 FUN_0045ca55 → FUN_0044080f
    pub fx_queue: VecDeque<(u8, Vec<(i32, i32)>, Option<FxEffect>)>,
    /// 回合开始时逐个武将对准画面展示的毒·地形·物品恢复及经验顺序（原版 FUN_0044ffb8 / FUN_0043eeed）
    pub turn_steps: VecDeque<TurnStep>,
    pub turn_hold: u32,
    /// 当前播放的演出结束后要应用的变化
    pub fx_after: Option<FxEffect>,
    /// 从中途存档恢复的地形·叠加
    pub restore_terrain: Option<(Vec<u8>, Vec<u8>)>,
    /// 胜利条件文字（op19）
    pub victory_text: String,
    /// 地形名称（TERRAIN.TXT，原版 0x494120）
    pub terrain_names: Rc<Vec<String>>,
    /// 打开菜单请求（Web 按钮）
    pub open_menu: bool,
    /// 在菜单中选择“战斗奖励” → 引擎打开窗口
    pub want_rewards: bool,
    /// 最后画面调色板（用于匹配图标颜色）
    pub pal_cache: crate::palette::Palette,
    /// 职业名称（JOBS.TXT）
    pub job_names: Rc<Vec<String>>,
    /// 本次攻击前的攻击者经验（部队，经验，等级）
    atk_exp: Option<(usize, u8, u8)>,
    /// 每次打击计算的最高经验·武器经验（部队，值）— 该部队打击结束后一次（原版 FUN_00406163 → FUN_00405fcc）
    strike_exp: Vec<(usize, u32)>,
    strike_wexp: Vec<(usize, u32)>,
    ai_plan: Option<AiPlan>,
    /// 本回合 AI 行动顺序（原版 FUN_0044fad1）
    ai_order: Vec<usize>,
    ai_order_side: Option<Side>,
    /// 回合中若有登场·增援·AI 变更·回归则重排行动顺序（原版 +0x504 / DAT_004be984）
    pub ai_dirty: bool,
    cast_t: u32,
    /// 测试记录用
    pub cast_log: Vec<String>,
    /// 已说过撤退台词的武将（原版 FUN_004438a5 → FUN_00443ad0）
    pub retire_said: Vec<usize>,
    /// 不说撤退台词的武将（原版 op1b → 部队 +0x20 = 0）
    pub no_retire_line: Vec<usize>,
    /// 是否已发回合限制超时通知（原版 FUN_00450f0b：“战斗拖延太久，我军撤退。” → 曹操军撤退）
    pub limit_said: bool,
    /// 战斗脚本允许主动撤退后继续剧情，仍可能设置胜利旗标。
    pub merit_withdrew: bool,
    /// 受击方原本朝向（打击期间看着攻击者，原版 FUN_00405aa4 还原）
    def_dirs: Vec<(usize, u8)>,
    /// 会心蓄力进行（原版 FUN_00404849 单位 8：SE33 + 6 单位期间渐亮），本次打击是否已做，弓部队 8 单位停顿进行
    pub charge: Option<u32>,
    charged: bool,
    bow_hold: u32,
    /// 要做会心攻击呐喊的武将（原版 FUN_005aa4：会心则 25 %）/ 本次打击已决定
    pub shout: Option<usize>,
    /// 使用道具演出的物品图像（32×32，引擎填入）
    pub tool_pic: Option<Rc<Pic>>,
    /// 选择策略目标时给光标显示效果范围的格
    pub strat_aim: Option<(i32, i32)>,
    /// 策略·道具列表滚动状态
    list_top: usize,
    list_sel: usize,
    list_drag: Option<ListDrag>,
    /// 打开武将信息窗请求（部队）— 长按·右键点击（原版 FUN_0047b36a）
    pub open_info: Option<usize>,
    /// 是否点过部队（首次说明用）
    pub unit_tapped: bool,
    /// 获得物品演出（部队，物品，tick）— 原版 FUN_0045b8fb：32×32 图像在部队格上方浮起 8 单位
    pub item_rise: Option<(usize, u8, u32)>,
    pub item_pic: Option<Rc<Pic>>,
    /// 符合事件条件的部队（原版 0x4c0568 +0 → op3d 0x401），最后行动的部队（+4 → 0x403，击倒方）
    pub event_unit: Option<usize>,
    pub last_actor: Option<usize>,
    /// 受击部队上方的伤害数字（原版 FUN_00451ad1：部队，值，MP 则 true）
    pub dmg_nums: Vec<(usize, i32, bool)>,
    shout_checked: bool,
}

/// 物理打击的单个受击目标结果（原版 FUN_00406163 / FUN_00405be9）
#[derive(Clone, Debug)]
pub struct StrikeHit {
    pub target: usize,
    pub dmg: Option<i32>,
    pub mp_dmg: bool,
    pub set_status: u8,
}

/// 物理攻击一次挥砍的单位（主目标 + 范围武器·兵种周围目标们）
#[derive(Clone, Debug)]
pub struct Strike {
    pub attacker: usize,
    pub targets: Vec<StrikeHit>,
    pub crit: bool,
}

/// 电脑行动计划
#[derive(Clone, Debug)]
pub enum AiPlan {
    Attack(usize),
    Strat(u8, (i32, i32)),
}

/// 职业 → 图像组（原版 FUN_00406ce7 表）
const JOB_GROUP: [u8; 53] = [
    5, 5, 5, 0, 1, 2, 6, 7, 8, 3, 4, 5, 9, 10, 11, 0x12, 0x13, 0x14, 0xC, 0xD, 0xE, 0xF, 0x10, 0x11, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x17, 0x17,
    0x17, 0xE, 0xE, 0xE, 0x21, 0x22, 0x20, 0x1F, 0x1E, 0x17, 0x17, 0x27, 0x23, 0x24, 0x25, 0x26, 0x44, 0x45,
];

/// 有固有图像的人物（原版 FUN_00406e15）
fn unique_group(person: usize, job: u8) -> Option<u8> {
    let k = job % 3;
    Some(match person {
        0 => b'(' + k,
        1 => b'+' + k,
        2 => b'.' + k,
        3 => if k != 0 { 0x4D } else { 0x39 },
        0xF => b'I' + k,
        0x10 => b'F' + k,
        0x11 => b'1' + k,
        0x13 => b'4' + k,
        0x20 => if k != 0 { 0x37 } else { 0x4C },
        0x21 => if k != 0 { 0x4E } else { 0x3A },
        0x22 => b';',
        0x23 | 0xAA..=0xAD => b'8',
        0x48 => b'O',
        0x4C | 99 | 100 => b'<',
        0x4D => b'?',
        0x51 => b'A',
        0x65 => b'C',
        0x77 => b'B',
        0x95 => b'D',
        0xA2 | 0xA9 => b'R',
        0xA3 => b'P',
        0xA4 => b'Q',
        0xA5 => b'@',
        0xA6..=0xA8 => b'=',
        _ => return None,
    })
}

/// 原版方向值（0 上·1 右·2 下·3 左，FUN_0043737a）→ 我们的值（0 下·1 上·2 左·3 右）。其他 = 无
pub fn orig_dir(v: i32) -> Option<u8> {
    match v {
        0 => Some(1),
        1 => Some(3),
        2 => Some(0),
        3 => Some(2),
        _ => None,
    }
}

pub fn sprite_index(person: usize, job: u8, side: Side) -> usize {
    let g = unique_group(person, job).unwrap_or_else(|| JOB_GROUP.get(job as usize).copied().unwrap_or(0));
    if g < 0x22 {
        g as usize * 3 + side.color()
    } else {
        g as usize + 0x44
    }
}

/// 将 48×48 格拼成一张地图
pub fn untile_map(d: &[u8], cols: usize, rows: usize) -> Pic {
    let w = cols * 48;
    let mut px = vec![0u8; w * rows * 48];
    for t in 0..cols * rows {
        let (tx, ty) = (t % cols, t / cols);
        for y in 0..48 {
            let s = t * 2304 + y * 48;
            let o = (ty * 48 + y) * w + tx * 48;
            if let Some(src) = d.get(s..s + 48) {
                px[o..o + 48].copy_from_slice(src);
            }
        }
    }
    Pic::new(w, rows * 48, px)
}

impl Battle {
    pub fn new(map_no: usize, jobs: Rc<Vec<u8>>, terrain_tab: Rc<Vec<u8>>) -> Self {
        Self {
            map_no,
            map: None,
            cols: 20,
            rows: 20,
            terrain: Vec::new(),
            cam: (0, 0),
            view: (640, 480),
            units: Vec::new(),
            phase: Phase::Script,
            turn: 1,
            turn_limit: 99,
            cursor: (0, 0),
            ui: story::Story::default(),
            slots: vec![(0, 0); 16],
            slot_pos: vec![(0, 0); 16],
            slot_used: vec![false; 16],
            slot_hidden: vec![false; 16],
            slot_cur_hidden: vec![false; 16],
            slot_dir: vec![0; 16],
            s0_scripted_pids: Vec::new(),
            deploy_slots: Vec::new(),
            deploy_sel: None,
            deploy_focus_idx: 0,
            deploy_hover_btn: None,
            menu_sel: 0,
            ui_input: Input::default(),
            hover_cell: None,
            pending_intro: false,
            targets: Vec::new(),
            win_target: None,
            level_bias: 0,
            lose_target: None,
            message: None,
            popup: None,
            objective: String::new(),
            started: false,
            drag: None,
            jobs,
            terrain_tab,
            items: Rc::new(Vec::new()),
            strikes: VecDeque::new(),
            strategies: Rc::new(Vec::new()),
            inventory: Vec::new(),
            rng: 12345,
            attack_target: None,
            col: [85, 58, 85, 58, 18, 251, 31],
            cheat: false,
            merit_mode: false,
            test_hold_ai: false,
            test_wait_until_turn: 0,
            test_beacon: None,
            test_beacon_turn: 0,
            test_player_999: false,
            test_focus_person: None,
            test_no_auto_win: false,
            ai_stall: 0,
            ai_last_turn: -1,
            ai_last_enemy_hp: i32::MAX,
            ai_last_near: -1,
            strike_t: 0,
            killed_by: None,
            chained: false,
            bean_queue: VecDeque::new(),
            bean_anim: None,
            pending_flush: None,
            cast_fx: Vec::new(),
            objs: Vec::new(),
            overlay: Vec::new(),
            mark_tiles: Vec::new(),
            gate_queue: Vec::new(),
            goal_zone: None,
            list47: Vec::new(),
            sortie: Vec::new(),
            duel: None,
            intro: None,
            intro_mask: None,
            title_mask: None,
            banner: None,
            fx: None,
            fx_req: None,
            cast_stages: VecDeque::new(),
            post_fx: Vec::new(),
            weather_kind: 0,
            weather_pos: 1,
            weather_pic: None,
            cast_applied: false,
            cast_end: None,
            sounds: Vec::new(),
            icons: Rc::new(Default::default()),
            minimap: None,
            mark: Rc::new(Vec::new()),
            names: Rc::new(Vec::new()),
            show_minimap: false,
            map_cur: None,
            show_terrain_pct: true,
            info_unit: None,
            dmg_win: None,
            levelups: VecDeque::new(),
            lvup: None,
            gearups: VecDeque::new(),
            gear_anim: None,
            anim_tick: 0,
            ui_tick: 0,
            dmg_queue: VecDeque::new(),
            cast_nums: Vec::new(),
            fx_queue: VecDeque::new(),
            turn_steps: VecDeque::new(),
            turn_hold: 0,
            fx_after: None,
            restore_terrain: None,
            victory_text: String::new(),
            terrain_names: Rc::new(Vec::new()),
            open_menu: false,
            want_rewards: false,
            pal_cache: [[0; 3]; 256],
            job_names: Rc::new(Vec::new()),
            atk_exp: None,
            strike_exp: Vec::new(),
            strike_wexp: Vec::new(),
            ai_order: Vec::new(),
            ai_order_side: None,
            ai_dirty: false,
            ai_plan: None,
            cast_t: 0,
            cast_log: Vec::new(),
            retire_said: Vec::new(),
            no_retire_line: Vec::new(),
            limit_said: false,
            merit_withdrew: false,
            def_dirs: Vec::new(),
            charge: None,
            charged: false,
            bow_hold: 0,
            shout: None,
            tool_pic: None,
            open_info: None,
            strat_aim: None,
            list_top: 0,
            list_sel: 0,
            list_drag: None,
            unit_tapped: false,
            item_rise: None,
            item_pic: None,
            event_unit: None,
            last_actor: None,
            dmg_nums: Vec::new(),
            shout_checked: false,
        }
    }

    pub fn rand3(&mut self) -> usize {
        self.rand(3) as usize
    }

    fn rand(&mut self, n: i32) -> i32 {
        self.rng = self.rng.wrapping_mul(1103515245).wrapping_add(12345);
        ((self.rng >> 16) as i32 & 0x7FFF) % n.max(1)
    }

    pub fn set_map(&mut self, img: &[u8], hex: &[u8]) {
        self.cols = hex[0] as i32 * 16 / CELL;
        self.rows = hex[1] as i32 * 16 / CELL;
        self.terrain = hex[2..].to_vec();
        self.overlay = vec![0xFF; (self.cols * self.rows) as usize];
        self.map = Some(untile_map(img, self.cols as usize, self.rows as usize));
    }

    /// 放置物体（原版 FUN_00458120）：改变地形并记住原始地形。种类 0 → 地形 0x1A，1·2 → 0x1B。
    /// 返回：旁边是否已有城门（两格城门的第二格）
    pub fn place_obj(&mut self, kind: u8, terr: u8, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.cols || y >= self.rows || self.objs.iter().any(|o| (o.0, o.1, o.2) == (x, y, kind)) {
            return false;
        }
        let terr = match kind {
            0 => 0x1A,
            1 | 2 => 0x1B,
            _ => terr,
        };
        let i = (y * self.cols + x) as usize;
        let old = self.terrain.get(i).copied().unwrap_or(0);
        self.objs.push((x, y, kind, old));
        let near = terr == 0x11 && [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|&(dx, dy)| self.terr_at(x + dx, y + dy) == Some(0x11));
        if let Some(t) = self.terrain.get_mut(i) {
            *t = terr;
        }
        if kind < 4 {
            self.overlay[i] = kind;
        } else {
            self.gate_queue.push((kind as usize * 2 - 8, x, y));
        }
        near
    }

    /// 移除物体（原版 FUN_004587a1）：恢复原始地形。返回：移除的是否为城门
    pub fn remove_obj(&mut self, kind: u8, x: i32, y: i32) -> bool {
        let Some(k) = self.objs.iter().position(|o| (o.0, o.1, o.2) == (x, y, kind)) else { return false };
        let (_, _, _, old) = self.objs.remove(k);
        let i = (y * self.cols + x) as usize;
        let was_gate = self.terrain.get(i) == Some(&0x11);
        if let Some(t) = self.terrain.get_mut(i) {
            *t = old;
        }
        if kind < 4 {
            self.overlay[i] = 0xFF;
        } else {
            self.gate_queue.push((kind as usize * 2 - 7, x, y));
        }
        was_gate
    }

    fn terr_at(&self, x: i32, y: i32) -> Option<u8> {
        if x < 0 || y < 0 || x >= self.cols || y >= self.rows {
            return None;
        }
        self.terrain.get((y * self.cols + x) as usize).copied()
    }

    /// 用 GATE.E5 图像（3×3 格，每格 48×48）覆盖绘制在 (x, y) 周围
    pub fn patch_gate(&mut self, d: &[u8], x: i32, y: i32) {
        let (cols, rows) = (self.cols, self.rows);
        let Some(m) = self.map.as_mut() else { return };
        let mut k = 0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (tx, ty) = (x + dx, y + dy);
                if tx >= 0 && ty >= 0 && tx < cols && ty < rows {
                    for yy in 0..48 {
                        let s = k * 2304 + yy * 48;
                        let o = (ty as usize * 48 + yy) * m.w + tx as usize * 48;
                        if let Some(src) = d.get(s..s + 48) {
                            m.px[o..o + 48].copy_from_slice(src);
                        }
                    }
                }
                k += 1;
            }
        }
    }

    fn job_byte(&self, job: u8, i: usize) -> u8 {
        self.jobs.get(job as usize * 27 + i).copied().unwrap_or(0)
    }

    pub fn make_unit(&self, mut off: Officer, side: Side, x: i32, y: i32) -> Unit {
        if self.test_player_999 && side == Side::Player {
            off.test_999 = true;
            off.max_hp = 999;
            off.max_mp = 999;
        }
        let person = off.person;
        Unit {
            person,
            side,
            x,
            y,
            px: (x * CELL) as f32,
            py: (y * CELL) as f32,
            path: VecDeque::new(),
            dir: 0,
            hp: off.hp_max(&self.items) as i32,
            max_hp: off.hp_max(&self.items) as i32,
            level: off.level as i32,
            job: off.job,
            mp: off.mp_max(&self.items) as i32,
            state: [3; 5],
            mv_state: 3,
            status: 0,
            acted: false,
            visible: true,
            gone: false,
            ai: 0,
            ai_target: None,
            ai_person: None,
            sprite: None,
            atk: None,
            spc: None,
            sprite_idx: sprite_index(person, off.job, side),
            pose: None,
            fade: 16,
            leave: None,
            appear: None,
            third: false,
            end_dir: None,
            motion: None,
            off,
        }
    }

    /// (x, y) 处最近的空格（可通行处）
    /// 放置部队的空格（原版 FUN_004411b0）：该格为空且该兵种能站立则保持。
    /// 否则按上·右·下·左顺序每次移一格（4 次），查看该格及周围 4 格，若仍没有则
    /// 在地图整体找最近（曼哈顿距离，上行·左列优先）的空格。其他部队行走的目的格也视为占用
    pub fn free_cell(&self, u: usize, x: i32, y: i32) -> (i32, i32) {
        const D: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
        let inb = |cx: i32, cy: i32| cx >= 0 && cy >= 0 && cx < self.cols && cy < self.rows;
        let taken = |cx: i32, cy: i32| {
            self.units.iter().enumerate().any(|(i, o)| i != u && o.visible && ((o.x, o.y) == (cx, cy) || o.path.back() == Some(&(cx, cy))))
        };
        let ok = |cx: i32, cy: i32| inb(cx, cy) && !taken(cx, cy) && self.move_cost_of(u, cx, cy).is_some();
        let mut c = inb(x, y).then_some((x, y));
        for d in D {
            if let Some((cx, cy)) = c {
                if ok(cx, cy) {
                    return (cx, cy);
                }
                for e in D {
                    if ok(cx + e.0, cy + e.1) {
                        return (cx + e.0, cy + e.1);
                    }
                }
            }
            c = c.map(|(cx, cy)| (cx + d.0, cy + d.1)).filter(|&(cx, cy)| inb(cx, cy));
        }
        let mut best = None;
        for cy in 0..self.rows {
            for cx in 0..self.cols {
                if ok(cx, cy) {
                    let dist = (cx - x).abs() + (cy - y).abs();
                    if best.is_none_or(|(bd, _)| dist < bd) {
                        best = Some((dist, (cx, cy)));
                    }
                }
            }
        }
        best.map_or((x, y), |b| b.1)
    }

    /// 将部队直接放到 (x, y) 附近空格（登场·出击布置·增援）
    /// 隐藏部队出现的演出（原版 FUN_004590ce / FUN_0045b181）：画面移到可见该格，通常为 SE15，
    /// 特殊部队（人物 0xA2..0xA9 或兵种 0x31·0x32，FUN_004593a1）伴随 SE42 涌出（12 单位）。之后等待 4 单位。返回：等待 tick
    pub fn appear_fx(&mut self, u: usize) -> u32 {
        let (x, y) = (self.units[u].x, self.units[u].y);
        if x * CELL < self.cam.0 || x * CELL + CELL > self.cam.0 + self.view.0 || y * CELL < self.cam.1 + TOP_BAR || y * CELL + CELL > self.cam.1 + self.view.1 {
            self.focus(x, y);
        }
        let un = &self.units[u];
        let special = (0xA2..=0xA9).contains(&un.person) || matches!(un.job, 0x31 | 0x32);
        if special {
            self.sounds.push("SE42.WAV".into());
            self.units[u].appear = Some(0);
            (12 + 4) * 3 / 2
        } else {
            self.sounds.push("SE15.WAV".into());
            4 * 3 / 2
        }
    }

    pub fn place_at(&mut self, u: usize, x: i32, y: i32) -> (i32, i32) {
        let (x, y) = self.free_cell(u, x, y);
        let un = &mut self.units[u];
        un.x = x;
        un.y = y;
        un.px = (x * CELL) as f32;
        un.py = (y * CELL) as f32;
        un.path.clear();
        (x, y)
    }

    pub fn unit_of(&self, person: usize) -> Option<usize> {
        let first = self.units.iter().position(|u| u.person == person)?;
        if self.units[first].off.trainer_exp {
            return self.units.iter().position(|u| u.person == person && u.side != Side::Player).or(Some(first));
        }
        Some(first)
    }

    /// 出击编号指向玩家部队，人物编号优先指向剧情部队。
    pub(super) fn sortie_unit(&self, person: usize) -> Option<usize> {
        self.units.iter().position(|u| u.person == person && u.side == Side::Player).or_else(|| self.unit_of(person))
    }

    pub fn at(&self, x: i32, y: i32) -> Option<usize> {
        self.units.iter().position(|u| u.visible && u.hp > 0 && u.x == x && u.y == y)
    }

    /// 策略效果范围格（选择目标时在光标显示）：青龙为施法者周围，沙暴·玄武·白虎为受击部队们，其他为选定格周围
    pub fn strat_area_cells(&self, u: usize, sid: u8, c: (i32, i32)) -> Vec<(i32, i32)> {
        if self.strat(sid).is_none() {
            return Vec::new();
        }
        let inb = |p: &(i32, i32)| p.0 >= 0 && p.1 >= 0 && p.0 < self.cols && p.1 < self.rows;
        match sid {
            64 => {
                let (x, y) = (self.units[u].x, self.units[u].y);
                Self::range_offsets(0xC).into_iter().map(|(dx, dy)| (x + dx, y + dy)).filter(inb).collect()
            }
            14 | 66 | 67 => self.strat_victims(u, sid, c).into_iter().map(|t| (self.units[t].x, self.units[t].y)).collect(),
            _ => self.area_at(u, sid, c).into_iter().filter(inb).collect(),
        }
    }

    /// 策略效果范围格（原版 FUN_00437ea6）：0 一格，1 十字，2 3×3，3 3×3+距离2 十字，4 朝方向再一格，5 朝方向再 5 格（爆焰），6 5×5 去角+距离3 十字
    fn area_at(&self, u: usize, sid: u8, c: (i32, i32)) -> Vec<(i32, i32)> {
        let Some(st) = self.strat(sid) else { return Vec::new() };
        let (ux, uy) = (self.units[u].x, self.units[u].y);
        let dir = ((c.0 - ux).signum(), (c.1 - uy).signum());
        if matches!(st.area, 4 | 5) && dir == (0, 0) {
            return vec![c];
        }
        Self::area_cells(st.area, c, dir)
    }

    /// 格子是否被占用（不能停留）：即使可见部队 HP 为 0 — 已倒下但事件·撤退演出前的部队格上
    /// 曾被其他部队进入而重叠站立的问题（原版需撤退处理 FUN_004438a5 结束后格子才空）
    pub fn occupied(&self, x: i32, y: i32) -> bool {
        self.units.iter().any(|u| u.visible && u.x == x && u.y == y)
    }

    fn terr(&self, x: i32, y: i32) -> u8 {
        self.terrain.get((y * self.cols + x) as usize).copied().unwrap_or(0)
    }

    /// 地形表行（原版 FUN_00407bc0：职业 < 39 → 职业/3，< 53 → 职业−26）
    fn move_row(job: u8) -> usize {
        if job < 0x27 { job as usize / 3 } else if job < 0x35 { job as usize - 0x1A } else { 0x1A }
    }

    fn move_cost(&self, job: u8, x: i32, y: i32) -> Option<i32> {
        let mt = Self::move_row(job);
        let t = self.terr(x, y) as usize;
        match self.terrain_tab.get(mt * 60 + 30 + t.min(29)) {
            Some(&0xFF) | None => None,
            Some(&c) => Some(c as i32),
        }
    }

    /// 地形效果（100 = 普通）
    fn terrain_bonus(&self, job: u8, x: i32, y: i32) -> i32 {
        let mt = Self::move_row(job);
        self.terrain_tab.get(mt * 60 + (self.terr(x, y) as usize).min(29)).map_or(100, |&v| v as i32 * 10)
    }

    /// 装备特殊效果值（没有则 None）
    fn sp(&self, u: usize, code: u8) -> Option<u8> {
        self.units[u].off.special(&self.items, code)
    }

    /// (x, y) 是否对 u 形成 ZOC（上下左右有敌）— 赤兔马('!') 无视
    fn zoc(&self, u: usize, x: i32, y: i32) -> bool {
        if self.sp(u, 0x21).is_some() {
            return false;
        }
        let side = self.units[u].side;
        [(0, 1), (0, -1), (1, 0), (-1, 0)].iter().any(|&(dx, dy)| self.at(x + dx, y + dy).is_some_and(|o| self.units[o].side.hostile(side)))
    }

    /// 移动消耗（的卢 '"' 若为可通行地形则全部为 1，原版 FUN_00441930）
    fn move_cost_of(&self, u: usize, x: i32, y: i32) -> Option<i32> {
        let c = self.move_cost(self.units[u].job, x, y)?;
        Some(if self.sp(u, 0x22).is_some() { 1 } else { c })
    }

    /// 部队移动力（原版 FUN_004418b0：职业 + 移动装备补正，移动状态 <3 则 −1，≥4 则 +2，麻痹则 0）
    fn unit_mp(&self, ui: usize) -> i32 {
        let u = &self.units[ui];
        if u.status & status::PARALYZE != 0 {
            return 0;
        }
        let m = self.job_byte(u.job, 0) as i32 + u.off.equip_bonus(&self.items, 7) as i32;
        match u.mv_state {
            0..=2 => (m - 1).max(0),
            3 => m,
            _ => m + 2,
        }
    }

    /// 移动消耗地图（原版 FUN_0043a4a8 → 缓冲区 +0x12c0）：出发格 0，每格为地形消耗移动力之和的最小值。
    /// block_foes = true 则有敌的格不能通过且在敌旁格(ZOC)停下（原版 FUN_00439ef9，赤兔马 '!' 例外）。不可达格 = i32::MAX
    fn cost_map_with(&self, ui: usize, mp: i32, block_foes: bool) -> Vec<i32> {
        let u = &self.units[ui];
        let mut best = vec![i32::MAX; (self.cols * self.rows).max(0) as usize];
        if u.x < 0 || u.y < 0 || u.x >= self.cols || u.y >= self.rows {
            return best;
        }
        let start = (u.x, u.y);
        let mut q = VecDeque::new();
        best[(u.y * self.cols + u.x) as usize] = 0;
        q.push_back((u.x, u.y));
        while let Some((x, y)) = q.pop_front() {
            let c = best[(y * self.cols + x) as usize];
            if block_foes && (x, y) != start && self.zoc(ui, x, y) {
                continue;
            }
            for (dx, dy) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= self.cols || ny >= self.rows {
                    continue;
                }
                let Some(cost) = self.move_cost_of(ui, nx, ny) else { continue };
                if block_foes {
                    if let Some(o) = self.at(nx, ny) {
                        if self.units[o].side.hostile(u.side) {
                            continue;
                        }
                    }
                }
                let nc = c + cost;
                if nc <= mp && nc < best[(ny * self.cols + nx) as usize] {
                    best[(ny * self.cols + nx) as usize] = nc;
                    q.push_back((nx, ny));
                }
            }
        }
        best
    }

    fn cost_map(&self, ui: usize, script: bool) -> Vec<i32> {
        if script {
            self.cost_map_with(ui, i32::MAX / 4, false)
        } else {
            self.cost_map_with(ui, self.unit_mp(ui), true)
        }
    }

    /// 可移动格（敌阻挡）
    pub fn reachable(&self, ui: usize) -> Vec<(i32, i32)> {
        let best = self.cost_map(ui, false);
        let u = &self.units[ui];
        let mut out = Vec::new();
        for y in 0..self.rows {
            for x in 0..self.cols {
                if best[(y * self.cols + x) as usize] != i32::MAX && (!self.occupied(x, y) || (x, y) == (u.x, u.y)) {
                    out.push((x, y));
                }
            }
        }
        out
    }

    /// 到目标格的地形移动消耗距离（忽略部队）
    fn dist_field(&self, job: u8, goal: (i32, i32)) -> Vec<i32> {
        let n = (self.cols * self.rows) as usize;
        let mut d = vec![i32::MAX / 2; n];
        let mut q = VecDeque::new();
        if goal.0 >= 0 && goal.1 >= 0 && goal.0 < self.cols && goal.1 < self.rows {
            d[(goal.1 * self.cols + goal.0) as usize] = 0;
            q.push_back(goal);
        }
        while let Some((x, y)) = q.pop_front() {
            let c = d[(y * self.cols + x) as usize];
            for (dx, dy) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= self.cols || ny >= self.rows {
                    continue;
                }
                let Some(cost) = self.move_cost(job, nx, ny) else { continue };
                let i = (ny * self.cols + nx) as usize;
                if c + cost < d[i] {
                    d[i] = c + cost;
                    q.push_back((nx, ny));
                }
            }
        }
        d
    }

    /// 移动路径（原版 FUN_0043ce0c + FUN_00439fce）：从到达格倒推，向上·右·下·左中消耗地图值最小的（相同则按顺序）格
    /// 逐格回推到出发格 → 反转。脚本移动（位 0x80）也先避开敌·ZOC，仅在受阻时才用无视敌·ZOC 的地形路径。
    /// 若无路（脚本移动被地形阻挡时）先横向再纵向逐格（避免斜向滑动）
    fn route(&self, ui: usize, to: (i32, i32), script: bool) -> VecDeque<(i32, i32)> {
        let u = &self.units[ui];
        let start = (u.x, u.y);
        let mut path = VecDeque::new();
        if to == start {
            return path;
        }
        let idx = |x: i32, y: i32| (y * self.cols + x) as usize;
        let inb = |x: i32, y: i32| x >= 0 && y >= 0 && x < self.cols && y < self.rows;
        let (best, check_zoc) = if script {
            let b1 = self.cost_map_with(ui, 0xFE, true);
            if inb(to.0, to.1) && b1[idx(to.0, to.1)] != i32::MAX {
                (b1, true)
            } else {
                (self.cost_map_with(ui, i32::MAX / 4, false), false)
            }
        } else {
            (self.cost_map_with(ui, self.unit_mp(ui), true), true)
        };
        if inb(to.0, to.1) && best[idx(to.0, to.1)] != i32::MAX {
            let mut c = to;
            while c != start {
                path.push_front(c);
                let mut next: Option<((i32, i32), i32)> = None;
                for (dx, dy) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                    let n = (c.0 + dx, c.1 + dy);
                    if !inb(n.0, n.1) {
                        continue;
                    }
                    if check_zoc && n != start && self.zoc(ui, n.0, n.1) {
                        continue;
                    }
                    let v = best[idx(n.0, n.1)];
                    if v < best[idx(c.0, c.1)] && next.is_none_or(|(_, bv)| v < bv) {
                        next = Some((n, v));
                    }
                }
                match next {
                    Some((n, _)) => c = n,
                    None => break,
                }
            }
            if c == start {
                return path;
            }
            path.clear();
        }
        if std::env::var("EKD5_ROUTE_LOG").is_ok() {
            eprintln!("无路径：部队 {} {:?} → {:?}（脚本 {script}）", u.person, start, to);
        }
        let (mut x, mut y) = start;
        while x != to.0 {
            x += (to.0 - x).signum();
            path.push_back((x, y));
        }
        while y != to.1 {
            y += (to.1 - y).signum();
            path.push_back((x, y));
        }
        path
    }

    /// 攻击范围（原版 FUN_00454878，种类 = 职业表 +1）：0 上下左右 1 周围 8 格 2 对角+距离2 十字 3 对角+距离2 边框+3 格十字
    /// 4 3 + 距离3 边框·(±2,±2) 5 上下左右+2 格十字 6 周围8+2 格十字 7 曼哈顿 4 8 曼哈顿 4·5 9 2 格十字 10 全体 11 无
    pub fn range_offsets(kind: u8) -> Vec<(i32, i32)> {
        let ortho = [(0, -1), (0, 1), (-1, 0), (1, 0)];
        let diag = [(1, -1), (1, 1), (-1, 1), (-1, -1)];
        let cross2 = [(-2, 0), (2, 0), (0, -2), (0, 2)];
        let ring = |r: i32| -> Vec<(i32, i32)> {
            let mut v = Vec::new();
            for k in -1..=1 {
                v.push((k, -r));
                v.push((k, r));
                v.push((r, k));
                v.push((-r, k));
            }
            v
        };
        let manhattan = |d: i32| -> Vec<(i32, i32)> {
            let mut v = Vec::new();
            for y in -d..=d {
                for x in -d..=d {
                    if x.abs() + y.abs() == d {
                        v.push((x, y));
                    }
                }
            }
            v
        };
        let mut o: Vec<(i32, i32)> = Vec::new();
        match kind {
            0 => o.extend(ortho),
            1 => {
                o.extend(ortho);
                o.extend(diag);
            }
            2 => {
                o.extend(diag);
                o.extend(cross2);
            }
            3 | 0xC => {
                if kind == 0xC {
                    o.extend(ortho);
                }
                o.extend(diag);
                o.extend(ring(2));
                o.extend([(-3, 0), (3, 0), (0, -3), (0, 3)]);
            }
            4 | 0xD => {
                if kind == 0xD {
                    o.extend(ortho);
                }
                o.extend(diag);
                o.extend(ring(2));
                o.extend(ring(3));
                o.extend([(-2, -2), (2, 2), (2, -2), (-2, 2)]);
                o.extend([(-4, 0), (4, 0), (0, -4), (0, 4)]);
            }
            0xE => o.extend(ring(3)),
            0xF => {
                for k in -2..=2 {
                    o.extend([(k, -3), (k, 3), (3, k), (-3, k)]);
                }
            }
            5 => {
                o.extend(ortho);
                o.extend(cross2);
            }
            6 => {
                o.extend(ortho);
                o.extend(diag);
                o.extend(cross2);
            }
            7 => o.extend(manhattan(4)),
            8 => {
                o.extend(manhattan(4));
                o.extend(manhattan(5));
            }
            9 => o.extend(cross2),
            _ => {}
        }
        o.sort();
        o.dedup();
        o
    }

    fn range_kind(&self, ui: usize) -> u8 {
        // 没羽箭('*') 将攻击范围设为特殊值（原版 FUN_00441a1f）
        self.sp(ui, 0x2A).unwrap_or_else(|| self.job_byte(self.units[ui].job, 1))
    }

    /// 物理攻击同时命中的范围种类（原版 FUN_00407c08：职业 0x10·0x11 → 1，0x2B → 4，蛇矛 '+' → 特殊值）
    fn splash_kind(&self, u: usize) -> u8 {
        match self.units[u].job {
            0x10 | 0x11 => 1,
            0x2B => 4,
            _ => self.sp(u, 0x2B).unwrap_or(0),
        }
    }

    /// 效果范围格（原版 FUN_00437ea6）：0 一格，1 十字，2 3×3，3 3×3+距离2 十字，4 朝方向再一格，5 朝方向再 5 格，6 5×5 去角+距离3 十字
    pub fn area_cells(kind: u8, c: (i32, i32), dir: (i32, i32)) -> Vec<(i32, i32)> {
        let n4 = [(0, -1), (1, 0), (0, 1), (-1, 0)];
        let n8 = [(0, -1), (1, 0), (0, 1), (-1, 0), (1, -1), (1, 1), (-1, 1), (-1, -1)];
        let mut v = vec![c];
        match kind {
            1 => v.extend(n4.iter().map(|d| (c.0 + d.0, c.1 + d.1))),
            2 => v.extend(n8.iter().map(|d| (c.0 + d.0, c.1 + d.1))),
            3 => {
                v.extend(n8.iter().map(|d| (c.0 + d.0, c.1 + d.1)));
                v.extend([(2, 0), (-2, 0), (0, 2), (0, -2)].iter().map(|d| (c.0 + d.0, c.1 + d.1)));
            }
            4 => v.push((c.0 + dir.0, c.1 + dir.1)),
            5 => v.extend((1..=5).map(|k| (c.0 + dir.0 * k, c.1 + dir.1 * k))),
            6 => v.extend(Self::range_offsets(0xC).into_iter().map(|(dx, dy)| (c.0 + dx, c.1 + dy))),
            _ => {}
        }
        v
    }

    fn attack_cells(&self, ui: usize, from: (i32, i32)) -> Vec<(i32, i32)> {
        let k = self.range_kind(ui);
        if k == 10 {
            return (0..self.rows).flat_map(|y| (0..self.cols).map(move |x| (x, y))).collect();
        }
        Self::range_offsets(k)
            .into_iter()
            .map(|(dx, dy)| (from.0 + dx, from.1 + dy))
            .filter(|&(x, y)| x >= 0 && y >= 0 && x < self.cols && y < self.rows)
            .collect()
    }

    fn in_range(&self, ui: usize, from: (i32, i32), cell: (i32, i32)) -> bool {
        let k = self.range_kind(ui);
        k == 10 || Self::range_offsets(k).contains(&(cell.0 - from.0, cell.1 - from.1))
    }

    /// 事件条件用“u 能攻击 v 的位置”（原版 FUN_0045d2a1）：弓·弓骑兵·炮车系（兵种 2·4·5）仅紧邻（范围 1），其他用攻击范围
    pub fn event_reach(&self, u: usize, v: usize) -> bool {
        let k = if matches!(self.group(u), 2 | 4 | 5) { 1 } else { self.range_kind(u) };
        let (d0, d1) = (self.units[v].x - self.units[u].x, self.units[v].y - self.units[u].y);
        k == 10 || Self::range_offsets(k).contains(&(d0, d1))
    }

    fn targets_from(&self, ui: usize, from: (i32, i32)) -> Vec<usize> {
        let side = self.units[ui].side;
        self.attack_cells(ui, from).into_iter().filter_map(|(x, y)| self.at(x, y)).filter(|&t| self.units[t].side.hostile(side)).collect()
    }

    /// 能力值（0 攻击 1 防御 2 精神 3 敏捷 4 士气）。原版按部队状态（3 = 普通）为 ×0.7 / ×1.2
    fn val(&self, u: usize, stat: u8) -> u32 {
        let v = self.units[u].off.value(&self.items, stat) as u32;
        match self.units[u].state[stat as usize] {
            0..=2 => v * 7 / 10,
            3 => v,
            _ => (v * 12 / 10).min(400),
        }
    }

    /// 可用的策略（职业·等级，MP，未封策）
    pub fn known_strategies(&self, u: usize) -> Vec<u8> {
        let un = &self.units[u];
        if un.status & status::SEAL != 0 {
            return Vec::new();
        }
        let mut v: Vec<u8> = self.strategies.iter().filter(|s| s.known(un.job, un.level as u8)).map(|s| s.id).collect();
        // 遁甲天书('3')：也使用上下左右相邻部队会的策略（原版 FUN_0043fef3 / FUN_00467a14）
        if self.sp(u, 0x33).is_some() {
            for (dx, dy) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                if let Some(o) = self.at(un.x + dx, un.y + dy) {
                    let (j, l) = (self.units[o].job, self.units[o].level as u8);
                    for st in self.strategies.iter().filter(|s| s.known(j, l)) {
                        if !v.contains(&st.id) {
                            v.push(st.id);
                        }
                    }
                }
            }
        }
        // 宝玉('2') 使特殊值编号的策略可用（原版 FUN_00422439）
        if let Some(id) = self.sp(u, 0x32) {
            if !v.contains(&id) && self.strat(id).is_some() {
                v.push(id);
            }
        }
        v
    }

    /// 策略 MP（白羽扇 '1' 用特殊值划分，原版 FUN_004255a5）
    pub fn strat_mp(&self, u: usize, sid: u8) -> i32 {
        let m = self.strat(sid).map_or(0, |s| s.mp as i32);
        match self.sp(u, 0x31) {
            Some(v) if v > 0 => m / v as i32,
            _ => m,
        }
    }

    fn strat(&self, sid: u8) -> Option<&Strategy> {
        self.strategies.get(sid as usize)
    }

    /// 策略射程格
    pub fn strat_cells(&self, u: usize, sid: u8) -> Vec<(i32, i32)> {
        let Some(st) = self.strat(sid) else { return Vec::new() };
        let from = (self.units[u].x, self.units[u].y);
        let mut v: Vec<(i32, i32)> = if st.range == 10 {
            (0..self.rows).flat_map(|y| (0..self.cols).map(move |x| (x, y))).collect()
        } else {
            Self::range_offsets(st.range).into_iter().map(|(dx, dy)| (from.0 + dx, from.1 + dy)).collect()
        };
        if (st.target == 1 && sid != 57) || st.range == 11 {
            v.push(from);
        }
        v.retain(|&(x, y)| x >= 0 && y >= 0 && x < self.cols && y < self.rows);
        v.sort();
        v.dedup();
        v
    }

    /// 该格能否选作策略主目标（原版 FUN_0045731d + FUN_00422aba）：
    /// 射程 11（自身·全体·天气）为自身格，其他必须是目标阵营部队实际站立的格（回归排除自己）。
    /// 不能选时返回原版对应提示（地形不符 → 不能在这里使用，阵营不符 → 不能对我方部队使用）
    fn strat_aim_error(&self, u: usize, sid: u8, cell: (i32, i32)) -> Option<&'static str> {
        let Some(st) = self.strat(sid) else { return Some("没有目标") };
        if st.range == 11 {
            if cell != (self.units[u].x, self.units[u].y) {
                return Some("不在范围之内");
            }
            return if matches!(sid, 58..=60) || !self.strat_victims(u, sid, cell).is_empty() { None } else { Some("没有目标") };
        }
        let Some(t) = self.at(cell.0, cell.1) else { return Some("没有目标") };
        if !strategy::terrain_ok(sid, self.terr(cell.0, cell.1)) {
            return Some("不能在这里使用");
        }
        let hostile = self.units[t].side.hostile(self.units[u].side);
        if (st.target == 0) != hostile {
            return Some(if st.target == 0 { "不能对我方部队使用" } else { "只能对我方部队使用" });
        }
        if sid == 57 && t == u {
            return Some("不能对我方部队使用");
        }
        if self.strat_victims(u, sid, cell).is_empty() {
            return Some("没有目标");
        }
        None
    }

    fn strat_can_aim(&self, u: usize, sid: u8, cell: (i32, i32)) -> bool {
        self.strat_aim_error(u, sid, cell).is_none()
    }

    /// 对该格使用策略时受影响的部队们
    /// 策略目标（原版 FUN_004279e1 → FUN_004386ce：范围内仅阵营相符且地形相符的部队 — FUN_00423012）
    fn strat_victims(&self, u: usize, sid: u8, cell: (i32, i32)) -> Vec<usize> {
        let Some(st) = self.strat(sid) else { return Vec::new() };
        let side = self.units[u].side;
        let live = |t: usize| self.units[t].visible && self.units[t].hp > 0;
        let terr_ok = |t: usize| strategy::terrain_ok(sid, self.terr(self.units[t].x, self.units[t].y));
        let n = self.units.len();
        match sid {
            // 沙暴（FUN_004268d2）：地图上的所有敌人
            14 => (0..n).filter(|&t| live(t) && self.units[t].side.hostile(side) && terr_ok(t)).collect(),
            // 青龙（FUN_00427536）：选定格必须有敌人，目标为施法者周围（范围 6 = 8 格 + 2 格环 + 3 格十字）的敌人
            64 => {
                if !self.at(cell.0, cell.1).is_some_and(|t| self.units[t].side.hostile(side)) {
                    return Vec::new();
                }
                let (x, y) = (self.units[u].x, self.units[u].y);
                Self::range_offsets(0xC).into_iter().filter_map(|(dx, dy)| self.at(x + dx, y + dy)).filter(|&t| self.units[t].side.hostile(side)).collect()
            }
            // 玄武（FUN_00426ea8）：地图上的所有部队
            66 => (0..n).filter(|&t| live(t)).collect(),
            // 白虎（FUN_00426bab）：同阵营全部
            67 => (0..n).filter(|&t| live(t) && !self.units[t].side.hostile(side)).collect(),
            _ => self
                .area_at(u, sid, cell)
                .into_iter()
                .filter_map(|(x, y)| self.at(x, y))
                .filter(|&t| if st.target == 0 { self.units[t].side.hostile(side) } else { !self.units[t].side.hostile(side) })
                .filter(|&t| terr_ok(t))
                .collect(),
        }
    }

    /// 当前天气（0 晴 1 阴 2 雨 3 暴雨 4 雪）
    pub fn weather(&self) -> u8 {
        WEATHER[(self.weather_kind as usize).min(4)][(self.weather_pos as usize).min(5)]
    }

    /// 移动天气格（原版 FUN_0044c102）：小于 6 则到该格，否则随机 —
    /// 0..7 随机数小于 格+1 则退一格，大于则进一格（循环）。天气改变则播放天气条演出（MEFF 52+天气）编号
    pub fn set_weather(&mut self, to: u8) -> Option<u8> {
        let before = self.weather();
        if to < 6 {
            self.weather_pos = to;
        } else {
            let r = self.rand(8);
            let mut p = self.weather_pos as i32 + 1;
            if r < p {
                p -= 1;
            } else if r > p {
                p += 1;
            }
            self.weather_pos = match p {
                0 => 5,
                7 => 0,
                _ => (p - 1) as u8,
            };
        }
        let now = self.weather();
        (now != before).then_some(52 + now)
    }

    /// 天气改变演出位置 = 上方条天气图像中央（216×50 演出短暂覆盖地图）
    pub fn weather_fx_at(&self) -> (i32, i32) {
        (self.cam.0 + self.view.0 - 160 + WEATHER_WIN.2 / 2, self.cam.1 + 25)
    }

    /// 现在能否使用（原版 FUN_00422439）：火系在雨·暴雨·雪时不能用，冥想 HP 3 以上，青龙 雨以上，朱雀 晴，玄武 阴
    pub fn strat_usable(&self, u: usize, sid: u8) -> bool {
        self.strat_block(u, sid).is_none()
    }

    /// 现在不能使用策略的原因（原版 FUN_00422439 的提示原样）。火系在雨·暴雨·雪时不可，0x3e 需 HP 3 以上，
    /// 四神策略（64..67）必须装备该编号的宝玉（'2'）（已学兵种也一样），仅在青龙 恶劣天气·朱雀 晴·玄武 阴时
    pub fn strat_block(&self, u: usize, sid: u8) -> Option<String> {
        let w = self.weather();
        if (64..=67).contains(&sid) && self.sp(u, 0x32) != Some(sid) {
            let st = self.strat(sid).map_or(String::new(), |s| s.name.clone());
            let gem = (0..0x68u8)
                .find(|&i| self.items.get(i as usize * 25 + 17) == Some(&0x32) && self.items.get(i as usize * 25 + 21) == Some(&sid))
                .map_or(String::new(), |i| crate::officer::item_name(&self.items, i));
            return Some(format!("要发动{st}，需要{gem}。"));
        }
        match sid {
            0..=4 if w > 1 => Some("恶劣天气时无法使用。".into()),
            62 if self.units[u].hp < 3 => Some("HP不足。".into()),
            64 if w < 2 => Some("非恶劣天气时无法使用。".into()),
            65 if w != 0 => Some("非晴天时无法使用。".into()),
            66 if w != 1 => Some("非阴天时无法使用。".into()),
            _ => None,
        }
    }

    /// 策士系（原版 FUN_0044214e：兵种 8~11，0x12~0x14）— 攻击提升·下降取决于精神
    fn mental_class(&self, u: usize) -> bool {
        let j = self.units[u].job;
        let c = if j < 0x27 { j / 3 } else if j < 0x35 { j - 0x1A } else { 0x1B };
        matches!(c, 8..=11 | 0x12..=0x14)
    }

    /// 更改能力状态（原版 FUN_0042334a → FUN_00441aef）：从普通(3)提升则 6，下降则 0，反方向则回普通。
    /// k：0 攻击（策士系为精神）1 防御 3 敏捷 4 士气 5 移动
    fn stat_change(&mut self, t: usize, k: u8, up: bool) {
        let k = if k == 0 && self.mental_class(t) { 2 } else { k };
        let s = if k == 5 { &mut self.units[t].mv_state } else { &mut self.units[t].state[k as usize] };
        *s = match (*s, up) {
            (3, true) => 6,
            (0..=3, true) => 3,
            (0..=3, false) => 0,
            (_, true) => 6,
            (_, false) => 3,
        };
    }

    /// 策略成功率（原版 FUN_0043d84f：(精神+士气)比较曲线 × 策略倍率，被缚目标为 100）
    fn strat_rate_for(&self, a: usize, d: usize, sid: u8) -> u32 {
        // 对混乱状态对方必定成功（原版 FUN_0043d84f：位 8，海啸·眩惑除外）。八阵图·恢复·强行等常为 100
        if self.units[d].status & status::CONFUSE != 0 && sid != 9 && sid != 21 || strategy::rate_always(sid) {
            return 100;
        }
        let base = self.strat_rate(a, d);
        match sid {
            9 | 21 => {
                if self.units[d].person < 0x1A || self.win_target == Some(self.units[d].person) { 0 } else { base / if sid == 9 { 3 } else { 2 } }
            }
            _ => {
                // 七星剑('4') 加，白银盾('6')·风神盾('7') 减（原版 FUN_0043d84f）
                let mut r = base;
                if let Some(v) = self.sp(a, 0x34) {
                    r = (r + v as u32).min(100);
                }
                for code in [0x36, 0x37] {
                    if let Some(v) = self.sp(d, code) {
                        r = r.saturating_sub(v as u32);
                    }
                }
                // 诱惑(0x14) 由舞女系（兵种 12）使用时命中率 1.5 倍
                let r = r * strategy::rate_scale(sid) / 100;
                if sid == 0x14 && self.units[a].job / 3 == 12 && self.units[a].job < 0x27 { (r * 3 / 2).min(100) } else { r }
            }
        }
    }

    fn strat_rate(&self, a: usize, d: usize) -> u32 {
        let (x, y) = (self.val(a, 2) + self.val(a, 4), (self.val(d, 2) + self.val(d, 4)).max(1));
        if x >= y * 2 {
            100
        } else if x >= y {
            (x - y) * 10 / y + 90
        } else if x >= y / 2 {
            (x - y / 2) * 30 / (y / 2).max(1) + 60
        } else {
            x.saturating_sub(y / 3) * 30 / (y / 3).max(1) + 30
        }
    }

    /// 策略伤害（原版 FUN_0043e0ba）
    fn strat_damage(&mut self, a: usize, d: usize, sid: u8, pw: u32, cat: u8) -> i32 {
        let v = self.strat_damage_base(a, d, sid, pw, cat);
        let r = self.rand(7) as u32;
        let mut v = if r < 3 { v.saturating_sub(r) } else { v - 2 + r };
        if self.cheat {
            v = if self.units[a].side == Side::Enemy { 1 } else { v * 4 };
        }
        (v.max(1) as i32).min(self.units[d].hp.max(0))
    }

    /// 策略伤害，除去随机数（原版 FUN_0043e0ba：基础值 × 威力/10 → 兵种弱点 → 舞女系诱惑(0x14) ×2 → 扇·白银铠）
    fn strat_damage_base(&self, a: usize, d: usize, sid: u8, pw: u32, cat: u8) -> u32 {
        let (ia, id) = (self.val(a, 2), self.val(d, 2));
        let mut v = self.units[a].level.max(1) as u32 + 25;
        if ia < id {
            v = v.saturating_sub((id - ia) / 3);
        } else {
            v += (ia - id) / 3;
        }
        v = v * pw / 10;
        match self.units[d].job {
            0x27 | 0x2A | 0x2B => v = v * 11 / 10,
            0x31 | 0x32 => v = v * 13 / 10,
            _ => {}
        }
        if sid == 0x14 && self.units[a].job < 0x27 && self.units[a].job / 3 == 12 {
            v <<= 1;
        }
        // 五火神焰扇('/') 火系，芭蕉扇('0') 风系 +特殊值 %，白银铠(';') −特殊值 %（原版 FUN_0043e0ba）
        if cat == 0 {
            if let Some(p) = self.sp(a, 0x2F) {
                v += v * p as u32 / 100;
            }
        }
        if cat == 2 {
            if let Some(p) = self.sp(a, 0x30) {
                v += v * p as u32 / 100;
            }
        }
        if let Some(p) = self.sp(d, 0x3B) {
            v -= v * p as u32 / 100;
        }
        v
    }

    /// 装备经验（原版 FUN_00403cdd / FUN_00403de5 / FUN_00423923 / FUN_00423a3b）：基础值 × k / 10
    fn gear_exp(&mut self, who: usize, slot: usize, k: u32) {
        if self.units[who].side != Side::Player || k == 0 {
            return;
        }
        let items = self.items.clone();
        let e = self.units[who].off.gear_base(&items) * k / 10;
        if self.units[who].off.gain_gear_exp(&items, slot, e) {
            let (id, lv) = if slot == 0 { self.units[who].off.weapon } else { self.units[who].off.armor }.unwrap_or((0, 0));
            self.cast_log.push(format!("@{} 等级提升！Lv{lv}", if slot == 0 { "武器" } else { "防具" }));
            self.gearups.push_back(GearUp { u: who, slot: slot as u8, id, lv, t: 0 });
        }
    }

    fn weapon_stat(&self, u: usize) -> Option<u8> {
        self.units[u].off.weapon.and_then(|(id, _)| crate::officer::item_stat(&self.items, id))
    }

    /// 应用策略效果（原版 FUN_00427cbf 的策略分支 → FUN_00424b40）。返回：显示文字（格，文字）。
    /// 每个目标的结果演出（失败 45，能力·状态显示）通过 post_fx — 在策略演出后依次
    fn apply_strategy(&mut self, u: usize, sid: u8, cell: (i32, i32)) -> Vec<((i32, i32), String)> {
        let mut out = Vec::new();
        let Some(st) = self.strat(sid).cloned() else { return out };
        self.units[u].mp = (self.units[u].mp - self.strat_mp(u, sid)).max(0);
        self.post_fx.clear();
        let mid = |b: &Battle, t: usize| (b.units[t].x * CELL + CELL / 2, b.units[t].y * CELL + CELL / 2);
        let pos = |b: &Battle, t: usize| (b.units[t].x, b.units[t].y);
        // 天气（FUN_004261c7 → FUN_0044c36a）：晴·阴为对应天气的第一格，雨为雨·暴雨·雪的最后格（无则晴 0 / 阴 6=随机）。
        // 若该格为当前格则失败（MEFF 45），否则伴随 SE_M_34 改变。经验 20
        if let Effect::Weather(k) = strategy::effect(sid) {
            let tbl = WEATHER[(self.weather_kind as usize).min(4)];
            let to = if k < 2 { (0..6).find(|&i| tbl[i] == k).unwrap_or(6) } else { (0..6).rev().find(|&i| tbl[i] >= 2).unwrap_or(0) } as u8;
            if to == self.weather_pos {
                self.post_fx.push((45, vec![mid(self, u)]));
                out.push((pos(self, u), "失败".to_string()));
            } else {
                self.sounds.push("SE_M_34.WAV".into());
                if let Some(f) = self.set_weather(to) {
                    self.post_fx.push((f, vec![self.weather_fx_at()]));
                }
                out.push((pos(self, u), WEATHER_NAME[self.weather() as usize].to_string()));
            }
            if self.weapon_stat(u) == Some(2) {
                self.gear_exp(u, 0, 2);
            }
            self.strat_exp(u, 20);
            return out;
        }
        let victims = self.strat_victims(u, sid, cell);
        // 策略经验（原版 FUN_00423593 → FUN_004255a5）：每目标计算取最大值 × 装备基础值/10，仅曹操军
        let mut best_exp: u32 = 0;
        // 施法者武器经验（仅精神武器）：目标等级低则 2，否则 3
        if self.weapon_stat(u) == Some(2) {
            let lu = self.units[u].level;
            let k = if !victims.is_empty() && victims.iter().all(|&t| self.units[t].level < lu) { 2 } else { 3 };
            self.gear_exp(u, 0, k);
        }
        match sid {
            // 青龙（FUN_00427536）：从目标中随机选存活部队 5 次 — 每次打击 MEFF 22
            64 => {
                let mut pool = victims.clone();
                let mut n = 0;
                while n < 5 && !pool.is_empty() {
                    let k = self.rand(pool.len() as i32) as usize;
                    let t = pool[k];
                    if self.units[t].hp <= 0 {
                        pool.swap_remove(k);
                        continue;
                    }
                    n += 1;
                    self.post_fx.push((22, vec![mid(self, t)]));
                    let (txt, e, fx) = self.strat_hit(u, t, sid, Effect::Damage(strategy::power(64)), st.cat);
                    if let Some(f) = fx {
                        self.post_fx.push((f, vec![mid(self, t)]));
                    }
                    best_exp = best_exp.max(e);
                    out.push((pos(self, t), txt));
                }
            }
            // 玄武（FUN_00426ea8）：地图上所有部队之一 7 种 — 混乱·束缚·封策·毒·能力全部下降·全部提升（含移动）·HP 填满。每部队 SE_M_24
            66 => {
                for &t in &victims {
                    let txt = match self.rand(7) {
                        0 => self.set_status(t, status::CONFUSE),
                        1 => self.set_status(t, status::PARALYZE),
                        2 => self.set_status(t, status::SEAL),
                        3 => self.set_status(t, status::POISON),
                        4 => self.strat_hit(u, t, sid, Effect::BuffAll(false, false), st.cat).0,
                        5 => self.strat_hit(u, t, sid, Effect::BuffAll(true, true), st.cat).0,
                        _ => self.strat_hit(u, t, sid, Effect::HealFull, st.cat).0,
                    };
                    self.sounds.push("SE_M_24.WAV".into());
                    best_exp = best_exp.max(self.small_exp(u, t));
                    out.push((pos(self, t), txt));
                }
            }
            // 八阵图（FUN_00426574）：每目标 8 种之一，按结果 MEFF（伤害 8 混乱 25 束缚 26 封策 27 毒 23 全部下降 33 全部提升 17 恢复 10）
            0x26 => {
                let mut groups: [Vec<(i32, i32)>; 8] = Default::default();
                let mut after = Vec::new();
                for &t in &victims {
                    let k = self.rand(8) as usize;
                    let eff = match k {
                        0 => Effect::Damage(strategy::power(0x26)),
                        1 => Effect::Status(status::CONFUSE, 0),
                        2 => Effect::Status(status::PARALYZE, 0),
                        3 => Effect::Status(status::SEAL, 0),
                        4 => Effect::Status(status::POISON, strategy::power(0x21)),
                        5 => Effect::BuffAll(false, false),
                        6 => Effect::BuffAll(true, false),
                        _ => Effect::HealFull,
                    };
                    groups[k].push(mid(self, t));
                    let (txt, e, fx) = self.strat_hit(u, t, sid, eff, st.cat);
                    if let Some(f) = fx {
                        after.push((f, vec![mid(self, t)]));
                    }
                    best_exp = best_exp.max(e);
                    out.push((pos(self, t), txt));
                }
                for (k, m) in [8u8, 25, 26, 27, 23, 33, 17, 10].into_iter().enumerate() {
                    if !groups[k].is_empty() {
                        self.post_fx.push((m, std::mem::take(&mut groups[k])));
                    }
                }
                self.post_fx.extend(after);
            }
            _ => {
                let eff = strategy::effect(sid);
                for &t in &victims {
                    let (txt, e, fx) = self.strat_hit(u, t, sid, eff, st.cat);
                    if let Some(f) = fx {
                        self.post_fx.push((f, vec![mid(self, t)]));
                    }
                    best_exp = best_exp.max(e);
                    out.push((pos(self, t), txt));
                }
            }
        }
        self.strat_exp(u, best_exp);
        out
    }

    /// 反映策略经验（仅曹操军，× 装备基础值/10）+ 排队升级
    fn strat_exp(&mut self, u: usize, best: u32) {
        if self.units[u].side == Side::Player && best > 0 {
            let items = self.items.clone();
            let jobs = self.jobs.clone();
            let e = self.units[u].off.gear_base(&items) * best / 10;
            self.units[u].off.gain_exp_with_merit(&jobs, e, self.merit_mode);
        }
        let un = &self.units[u];
        if un.off.level as i32 > un.level {
            let lv = un.off.level as i32;
            self.levelups.push_back((u, lv));
        }
    }

    /// 小经验（原版 FUN_00423593）：目标等级高则 10+4×差（最大 100），否则 10−差/2（最小 5）
    fn small_exp(&self, u: usize, t: usize) -> u32 {
        let (lc, lt) = (self.units[u].level.max(1) as u32, self.units[t].level.max(1) as u32);
        if lc < lt { ((lt - lc) * 4 + 10).min(100) } else { 10u32.saturating_sub((lc - lt) >> 1).max(5) }
    }

    /// 恢复（原版 FUN_0043e658）：小 精神/10+40，大 精神/2+70。目标士气/200 概率 +5+0..5。显示文字
    fn strat_heal(&mut self, u: usize, t: usize, big: bool) -> String {
        let i = self.val(u, 2) as i32;
        let mut h = if big { i / 2 + 70 } else { i / 10 + 40 };
        if (self.rand(200) as u32) < self.val(t, 4) {
            h += 5 + self.rand(6);
        }
        let un = &mut self.units[t];
        let h = h.min(un.max_hp - un.hp).max(0);
        un.hp += h;
        format!("+{h}")
    }

    /// 施加状态异常（原版 FUN_004234bd）。显示文字
    fn set_status(&mut self, t: usize, bit: u8) -> String {
        self.units[t].status |= bit;
        match bit {
            status::POISON => "中毒",
            status::CONFUSE => "混乱",
            status::PARALYZE => "束缚",
            _ => "封策",
        }
        .to_string()
    }

    /// 对单个目标的效果（原版 FUN_00424b40 按结果代码处理）。返回：（显示文字，经验，结果演出）
    fn strat_hit(&mut self, u: usize, t: usize, sid: u8, eff: Effect, cat: u8) -> (String, u32, Option<u8>) {
        let hostile = self.units[t].side.hostile(self.units[u].side);
        let small = self.small_exp(u, t);
        let hp0 = self.units[t].hp;
        // 成功判定（FUN_0043d5c0 → FUN_0043d84f）。气合·冥想·霸气·八阵图·玄武无判定（八阵图毒伤害以 0x21 判定）
        let cheat = self.cheat && self.units[u].side != Side::Enemy;
        let roll = |b: &mut Self, rs: u8| matches!(rs, 0x26 | 61 | 62 | 63 | 66) || cheat || (b.rand(100) as u32) < b.strat_rate_for(u, t, rs);
        let mut dmg = 0;
        let mut fx = None;
        let fail = "失败".to_string();
        let text = match eff {
            // 伤害（FUN_004257d6 → FUN_0043e0ba：判定失败则 0 → 失败演出）
            Effect::Damage(pw) => {
                if sid == 0x26 || roll(self, sid) {
                    dmg = self.strat_damage(u, t, sid, pw, cat);
                }
                if dmg > 0 { format!("{dmg}") } else { fx = Some(45); fail }
            }
            Effect::Instant => {
                if roll(self, sid) {
                    dmg = self.units[t].hp.max(0);
                }
                if dmg > 0 { format!("{dmg}") } else { fx = Some(45); fail }
            }
            Effect::MpDamage(pw) => {
                let m = if roll(self, sid) { self.strat_damage(u, t, sid, pw, cat).max(1).min(self.units[t].mp) } else { 0 };
                self.units[t].mp -= m;
                // 谍报(0x16)：按夺取的 MP 恢复施法者 MP（原版 FUN_004255a5）
                if sid == 0x16 && m > 0 && u != t {
                    let mp_max = self.units[u].off.mp_max(&self.items) as i32;
                    let gain = m.min(mp_max - self.units[u].mp).max(0);
                    self.units[u].mp += gain;
                }
                if m > 0 { format!("MP-{m}") } else { fx = Some(45); fail }
            }
            // 状态异常（FUN_00425be1）：伤害（有威力则另行判定）与状态判定分开。状态仅在不因伤害倒下时生效
            Effect::Status(bit, pw) => {
                let rs = if sid == 0x26 { 0x21 } else { sid };
                if pw > 0 && roll(self, rs) {
                    dmg = self.strat_damage(u, t, rs, pw, cat);
                }
                let ok = sid == 0x26 || roll(self, sid);
                let mut txt = if dmg > 0 { format!("{dmg}") } else { String::new() };
                if ok && dmg < hp0 {
                    let n = self.set_status(t, bit);
                    fx = strategy::result_fx(eff);
                    txt = if txt.is_empty() { n } else { format!("{txt} {n}") };
                } else if dmg == 0 {
                    fx = Some(45);
                    txt = fail;
                }
                txt
            }
            // 能力提升·下降（FUN_004259f3）
            Effect::Buff(k, up) => {
                if roll(self, sid) {
                    self.stat_change(t, k, up);
                    fx = strategy::result_fx(eff);
                    let names = ["攻击", "防御", "精神", "爆发", "士气", "移动"];
                    let k = if k == 0 && self.mental_class(t) { 2 } else { k };
                    format!("{}{}", names[k as usize], if up { "↑" } else { "↓" })
                } else {
                    fx = Some(45);
                    fail
                }
            }
            Effect::BuffAll(up, mv) => {
                for k in [3, 4, 0, 1] {
                    self.stat_change(t, k, up);
                }
                if mv {
                    self.stat_change(t, 5, up);
                }
                if sid != 66 {
                    fx = strategy::result_fx(eff);
                }
                (if up { "能力↑" } else { "能力↓" }).to_string()
            }
            // 恢复（FUN_0043e658）：小 精神/10+40，大 精神/2+70。目标士气/200 概率 +5+0..5
            Effect::Heal(big) => self.strat_heal(u, t, big),
            // 白虎：判定（常为 100）后大恢复 + 治疗状态异常
            Effect::Byakko => {
                if roll(self, sid) {
                    self.units[t].status = 0;
                    self.strat_heal(u, t, true)
                } else {
                    fail
                }
            }
            Effect::HealFull => {
                let un = &mut self.units[t];
                let h = (un.max_hp - un.hp).max(0);
                un.hp += h;
                format!("+{h}")
            }
            // 劝说·献策：按该策略的 MP（至最大 MP）
            Effect::MpGift => {
                let n = self.strat(sid).map_or(0, |s| s.mp as i32);
                let items = self.items.clone();
                let un = &mut self.units[t];
                let m = n.min(un.off.mp_max(&items) as i32 - un.mp).max(0);
                un.mp += m;
                format!("MP+{m}")
            }
            Effect::Cure => {
                if roll(self, sid) {
                    self.units[t].status = 0;
                    fx = strategy::result_fx(eff);
                    "恢复".to_string()
                } else {
                    fx = Some(45);
                    fail
                }
            }
            // 回归：已行动部队再来一次（FUN_00406a10(部队, 6)，原版 DAT_004be984 = 1）
            Effect::ReAct => {
                if roll(self, sid) {
                    self.units[t].acted = false;
                    self.ai_dirty = true;
                    fx = strategy::result_fx(eff);
                    "再次行动".to_string()
                } else {
                    fx = Some(45);
                    fail
                }
            }
            // 冥想（FUN_00426404）：消耗 min(HP−1, 50) HP 并将其一半转为 MP（至最大 MP）
            Effect::Meditate => {
                let items = self.items.clone();
                let un = &mut self.units[t];
                let cost = if un.hp < 51 { un.hp - 1 } else { 50 };
                let m = (cost / 2).min(un.off.mp_max(&items) as i32 - un.mp).max(0);
                un.hp -= cost;
                un.mp += m;
                format!("MP+{m}")
            }
            Effect::Weather(_) | Effect::Genbu | Effect::None => String::new(),
        };
        if dmg > 0 {
            self.units[t].hp -= dmg.min(self.units[t].hp.max(0));
            // 诱惑(0x14)：按对敌造成的伤害吸收施法者 HP（原版 FUN_004255a5）
            if sid == 0x14 && u != t {
                let gain = dmg.min(self.units[u].max_hp - self.units[u].hp).max(0);
                self.units[u].hp += gain;
            }
            if hostile {
                // 受击方防具经验：施法者等级低则 3，否则 4
                let k = if self.units[u].level < self.units[t].level { 3 } else { 4 };
                self.gear_exp(t, 1, k);
            }
        }
        // 敌：被伤害策略击倒则大值（胜利目标武将则 2 倍），其他 小值
        let damage_kind = matches!(sid, 0..=0x15 | 0x21..=0x24 | 0x26 | 0x40 | 0x41);
        let e = if hostile && damage_kind && sid != 0x16 && dmg > 0 && dmg >= hp0 {
            let (lc, lt) = (self.units[u].level.max(1) as u32, self.units[t].level.max(1) as u32);
            let k = if lc < lt { ((lt - lc) * 8 + 32).min(200) } else { 32u32.saturating_sub((lc - lt) * 4).max(10) };
            if self.win_target == Some(self.units[t].person) { k * 2 } else { k }
        } else {
            small
        };
        (text, e, fx)
    }

    /// 策略演出。结束时 true（原版 FUN_004021bc：逐阶段绘制演出，标记 1 的阶段生效）
    pub fn cast_step(&mut self, u: usize, sid: u8, cell: (i32, i32), t: u32) -> bool {
        if t == 0 {
            self.popup = None;
            self.units[u].pose = Some(6);
            self.cast_fx = self.strat_area_cells(u, sid, cell);
            let name = self.strat(sid).map(|s| s.name.clone()).unwrap_or_default();
            self.cast_log.push(name.clone());
            self.message = Some((name, 40));
            self.cast_applied = false;
            self.cast_end = None;
            if cell.0 * CELL < self.cam.0 + 48 || cell.0 * CELL > self.cam.0 + self.view.0 - 96 || cell.1 * CELL < self.cam.1 + 48 || cell.1 * CELL > self.cam.1 + self.view.1 - 96 {
                self.focus(cell.0, cell.1);
            }
            self.cast_stages.clear();
            let id = super::fx::STRATEGY_FX.get(sid as usize).copied().unwrap_or(255);
            if id != 255 {
                let mid = |(x, y): (i32, i32)| (x * CELL + CELL / 2, y * CELL + CELL / 2);
                let at: Vec<(i32, i32)> = self.strat_victims(u, sid, cell).iter().map(|&i| mid((self.units[i].x, self.units[i].y))).collect();
                if id >= 100 {
                    // 原版 FUN_00423b57：MCALL 在首个目标位置（玄武·白虎在画面中央），之后每个目标 MEFF
                    let first = if matches!(sid, 0x42 | 0x43) { (self.cam.0 + self.view.0 / 2, self.cam.1 + self.view.1 / 2) } else { at.first().copied().unwrap_or(mid(cell)) };
                    self.fx_req = Some((id, vec![first]));
                    let follow = match sid {
                        3 => Some(1),
                        8 => Some(3),
                        0xD => Some(5),
                        0x12 => Some(7),
                        0x41 => Some(0x39),
                        0x43 => Some(10),
                        _ => None,
                    };
                    if let Some(m) = follow.filter(|_| !at.is_empty()) {
                        self.cast_stages.push_back((m, at));
                    }
                } else {
                    self.fx_req = Some((id, if at.is_empty() { vec![mid(cell)] } else { at }));
                }
            }
        }
        if self.fx_req.is_some() {
            return false;
        }
        if self.cast_end.is_none() {
            if let Some(mut f) = self.fx.take() {
                if f.sound_now() {
                    self.sounds.push(format!("SE_M_{:02}.WAV", f.sound));
                }
                // 效果在最后演出的标记阶段。八阵图·青龙·玄武在 MCALL 结束后决定结果并按结果演出（post_fx）
                let late = matches!(sid, 0x26 | 0x40 | 0x42);
                let hit = self.cast_stages.is_empty() && !late && (f.hit_now() || !f.has_hit() && f.step == 1);
                let done = f.advance();
                if (hit || done && late) && !self.cast_applied {
                    self.cast_apply(u, sid, cell);
                }
                if done && !self.cast_stages.is_empty() {
                    self.fx_req = self.cast_stages.pop_front();
                    return false;
                }
                if done {
                    if !self.cast_applied {
                        self.cast_apply(u, sid, cell);
                    }
                    self.cast_nums.clear();
                    self.cast_end = Some(t);
                } else {
                    self.fx = Some(f);
                    return false;
                }
            } else {
                // 无演出：旧时间表
                if t >= 14 && !self.cast_applied {
                    self.cast_apply(u, sid, cell);
                }
                if t < 30 {
                    return false;
                }
                // 天气条·失败等后续演出
                if let Some(n) = self.cast_stages.pop_front() {
                    self.fx_req = Some(n);
                    return false;
                }
                self.cast_nums.clear();
                self.cast_end = Some(t);
            }
        }
        // 直到窗全部显示（多个则依次，豆袋发动时伤害窗后立即豆使用演出·恢复窗）
        if self.step_bean_anim() {
            return false;
        }
        if self.dmg_win.is_none() && !self.dmg_queue.is_empty() {
            self.cast_nums.clear();
            self.dmg_win = self.dmg_queue.pop_front();
            return false;
        }
        if self.dmg_win.as_ref().is_some_and(|w| w.t < 40) {
            return false;
        }
        if let Some(bean) = self.dmg_win.as_mut().and_then(|w| w.after_bean.take()) {
            self.dmg_win = None;
            self.bean_queue.push_back(bean);
            let _ = self.step_bean_anim();
            return false;
        }
        if let Some(n) = self.dmg_queue.pop_front() {
            self.dmg_win = Some(n);
            return false;
        }
        self.dmg_win = None;
        if self.run_levelup() {
            return false;
        }
        self.cast_nums.clear();
        self.units[u].pose = None;
        self.cast_fx.clear();
        // 被击倒部队在事件检查后撤退（retreat_fallen）
        true
    }

    fn cast_apply(&mut self, u: usize, sid: u8, cell: (i32, i32)) {
        self.cast_applied = true;
        self.last_actor = Some(u);
        let before: Vec<(i32, i32)> = self.units.iter().map(|x| (x.hp, x.mp)).collect();
        let (ex0, lv0) = (self.units[u].off.exp, self.units[u].off.level);
        let (wex0, wlv0) = (self.units[u].off.gear_exp[0].min(100) as i32, self.units[u].off.weapon.map(|w| w.1));
        let cost = self.strat_mp(u, sid).min(self.units[u].mp);
        let res = self.apply_strategy(u, sid, cell);
        self.cast_log.push(format!("@  结果 {}（天气 {}）", res.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join(", "), WEATHER_NAME[self.weather() as usize]));
        let post = std::mem::take(&mut self.post_fx);
        self.cast_stages.extend(post);
        // 施法者为目标时（冥想·自我恢复）去除 MP 消耗并显示变化值窗口
        let mut before = before;
        before[u].1 -= cost;
        // 命中瞬间在目标格显示量（HP 变化，无则 MP 变化；诱惑·谍报吸收份在目标伤害后以窗口显示 — 原版 FUN_0042459c → FUN_00451ad1）
        self.cast_nums = (0..self.units.len())
            .filter_map(|i| {
                if i == u && matches!(sid, 0x14 | 0x16) {
                    return None;
                }
                let b = before.get(i)?;
                let (dh, dm) = (self.units[i].hp.max(0) - b.0.max(0), self.units[i].mp - b.1);
                if dh != 0 {
                    Some((i, dh.abs(), false))
                } else if dm != 0 {
                    Some((i, dm.abs(), true))
                } else {
                    None
                }
            })
            .collect();
        // 每个值变化的目标部队显示窗（原版 FUN_00424b40：每目标伤害窗 → 豆袋自动使用）
        let changed: Vec<usize> = (0..self.units.len())
            .filter(|&i| i != u && before.get(i).is_some_and(|b| *b != (self.units[i].hp, self.units[i].mp)))
            .collect();
        for &i in &changed {
            let hp_hit = self.units[i].hp.max(0);
            let mp_hit = self.units[i].mp;
            let ex = self.units[i].off.exp.min(100) as i32;
            let bean = if self.units[i].hp < before[i].0 && self.units[i].hp > 0 { self.trigger_bean(i) } else { None };
            let mut w = self.make_dmg_win(i, (before[i].0, hp_hit), (before[i].1, mp_hit), (ex, ex));
            w.after_bean = bean;
            self.dmg_queue.push_back(w);
        }
        // 施法者窗（原版 FUN_004255a5 → FUN_00452964）：因诱惑·谍报·冥想·自我恢复等 HP/MP 改变或
        // 曹操军经验（含武器经验）上升时，在目标窗之后只以一个窗口显示一次
        let wex1 = if self.units[u].off.weapon.map(|w| w.1) > wlv0 || self.units[u].off.gear_exp[0] == 0xFF {
            100
        } else {
            self.units[u].off.gear_exp[0].min(100) as i32
        };
        let caster_changed = before.get(u).is_some_and(|b| *b != (self.units[u].hp, self.units[u].mp));
        let lv_exp_up = (self.units[u].off.exp, self.units[u].off.level) != (ex0, lv0);
        let caster_exp = self.units[u].side == Side::Player && (lv_exp_up || wex1 != wex0);
        let caster_win = (caster_changed || caster_exp).then(|| {
            let hp_u = self.units[u].hp.max(0);
            let mp_u = self.units[u].mp;
            let bean = if self.units[u].hp < before[u].0 && self.units[u].hp > 0 && sid != 62 { self.trigger_bean(u) } else { None };
            let un = &self.units[u];
            let ex_pair = if caster_exp && lv_exp_up {
                let to = if un.off.level > lv0 || un.off.exp == 0xFF { 100 } else { un.off.exp.min(100) as i32 };
                (ex0.min(100) as i32, to)
            } else {
                let ex = un.off.exp.min(100) as i32;
                (ex, ex)
            };
            let mut w = self.make_dmg_win(u, (before[u].0, hp_u), (before[u].1, mp_u), ex_pair);
            w.wex = (wex0, wex1);
            w.after_bean = bean;
            w
        });
        self.dmg_queue.extend(caster_win);
        // 数字已浮在格上（cast_nums），故只显示无效果·未命中等文字
        let is_num_txt = |t: &str| {
            t.is_empty() || t.starts_with('+') || t.starts_with('-') || t.starts_with("MP") || t.chars().next().is_some_and(|c| c.is_ascii_digit())
        };
        if !changed.is_empty() || caster_changed {
            // 窗口在演出结束后（原版：演出 → FUN_00452964）
            if let Some(((x, y), txt)) = res.iter().find(|(_, t)| !is_num_txt(t)) {
                self.popup = Some((x * CELL + 4 - self.cam.0, y * CELL - 8 - self.cam.1, txt.clone(), 30));
            }
            return;
        }
        if let Some(((x, y), txt)) = res.iter().find(|(_, t)| !is_num_txt(t)) {
            self.popup = Some((x * CELL + 4 - self.cam.0, y * CELL - 8 - self.cam.1, txt.clone(), 30));
        }
    }

    /// 回合开始：状态异常（毒伤害，恢复概率 — 原版 FUN_0043e8e6）
    /// 排队状态变化演出（原版 FUN_0044080f：混乱 48 毒 49 束缚 50 封策 51 恢复 44，
    /// 能力下降 攻·精 39 防 40 敏 41 士 42 / 提升 34 35 34 36 37）
    pub fn queue_status_fx(&mut self, u: usize, id: u8) {
        let un = &self.units[u];
        if !un.visible {
            return;
        }
        self.fx_queue.push_back((id, vec![(un.x * CELL + CELL / 2, un.y * CELL + CELL / 2)], None));
    }

    /// 开始一个排队演出（原版 FUN_0044080f：画面移到该部队 → 播放）。没有则 false
    pub fn next_status_fx(&mut self) -> bool {
        self.apply_fx_after();
        let Some((id, c, eff)) = self.fx_queue.pop_front() else { return false };
        self.fx_after = eff;
        if let Some(&(x, y)) = c.first() {
            if x < self.cam.0 + 48 || x > self.cam.0 + self.view.0 - 48 || y < self.cam.1 + 48 || y > self.cam.1 + self.view.1 - 48 {
                self.focus(x / CELL, y / CELL);
            }
        }
        self.fx_req = Some((id, c));
        true
    }

    /// 应用演出附带的变化
    pub fn apply_fx_after(&mut self) {
        if let Some(e) = self.fx_after.take() {
            if let Some(un) = self.units.get_mut(e.u) {
                un.status = (un.status | e.set) & !e.clear;
                if let Some((k, v)) = e.stat {
                    un.state[k] = v;
                }
            }
        }
    }

    /// 排队带变化的演出（无演出则直接应用）
    pub fn queue_effect(&mut self, id: Option<u8>, e: FxEffect) {
        let un = &self.units[e.u];
        match id.filter(|_| un.visible) {
            Some(id) => self.fx_queue.push_back((id, vec![(un.x * CELL + CELL / 2, un.y * CELL + CELL / 2)], Some(e))),
            None => {
                self.fx_after = Some(e);
                self.apply_fx_after();
            }
        }
    }

    /// 施加状态异常演出编号（原版：2→50，4→51，8→48，0x10→49，高位优先）
    pub fn status_fx_id(bits: u8) -> Option<u8> {
        [(0x10u8, 49u8), (8, 48), (4, 51), (2, 50)].into_iter().find(|(b, _)| bits & b != 0).map(|x| x.1)
    }

    /// 能力状态演出编号（种类，提升？）
    pub fn stat_fx_id(k: u8, up: bool) -> u8 {
        let (down, upn) = match k {
            0 | 2 => (39, 34),
            1 => (40, 35),
            3 => (41, 36),
            _ => (42, 37),
        };
        if up { upn } else { down }
    }

    pub fn make_dmg_win(&self, u: usize, hp: (i32, i32), mp: (i32, i32), ex: (i32, i32)) -> DmgWin {
        let un = &self.units[u];
        let we = un.off.gear_exp[0].min(100) as i32;
        let ae = un.off.gear_exp[1].min(100) as i32;
        DmgWin { u, hp, mp, ex, wex: (we, we), aex: (ae, ae), t: 0, slow: false, note: None, after_bean: None }
    }

    pub fn start_side(&mut self, side: Side) {
        // 原版 FUN_00450dd9：曹操军回合开始时一起处理 0..0x22（曹操军 + 友军）恢复，敌军在敌军回合开始时（FUN_004508a8）
        let idx: Vec<usize> = self
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.visible && u.hp > 0 && (u.side == side || (side == Side::Player && u.side == Side::Ally)))
            .map(|(i, _)| i)
            .collect();
        self.turn_steps.clear();
        self.turn_hold = 0;
        let mut poisoned = Vec::new();
        for &i in &idx {
            // 状态异常恢复（原版 FUN_0043e8e6）：概率 = 基础士气（太平清领书 0x14 则 100）。
            // 束缚·封策·毒为该概率，混乱为 max(10, 士气−15)（100 则确定）
            let cure = if self.sp(i, 0x14).is_some() { 100 } else { self.units[i].off.base[4] as i32 };
            let mut cleared = 0u8;
            // 军乐队（原版 FUN_0043e8e6 → FUN_0043f218）：周围 8 格有同阵营兵种 12 则状态异常全部解除
            let (x, y) = (self.units[i].x, self.units[i].y);
            let band = self.units[i].status != 0
                && (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))).filter(|&d| d != (0, 0)).any(|(dx, dy)| {
                    self.at(x + dx, y + dy).is_some_and(|o| !self.units[o].side.hostile(self.units[i].side) && self.units[o].job < 0x27 && self.units[o].job / 3 == 12)
                });
            if band {
                cleared = self.units[i].status;
                self.queue_effect(Some(44), FxEffect { u: i, set: 0, clear: cleared, stat: None });
            }
            for bit in [status::PARALYZE, status::SEAL, status::CONFUSE, status::POISON] {
                if cleared & bit != 0 {
                    continue;
                }
                if self.units[i].status & bit == 0 {
                    continue;
                }
                let c = if bit == status::CONFUSE && cure != 100 { (cure - 15).max(10) } else { cure };
                if self.rand(100) < c {
                    // 恢复演出后解除（原版 FUN_0045ca55(..., 6, 0x80|位, 1) → MEFF 44）
                    cleared |= bit;
                    self.queue_effect(Some(44), FxEffect { u: i, set: 0, clear: bit, stat: None });
                }
            }
            if self.units[i].status & !cleared & status::POISON != 0 && self.units[i].hp > 1 {
                poisoned.push(i);
            }
            // 能力状态回归（原版 FUN_0043ea85，含移动 6 种）：0·1 → 升一档，5 以上 → 降一档，
            // 4 → 按士气概率（士气小于 51 则 60−士气 %，否则 10 %）回普通，2 → 基础士气 %（太平清领书则 100 — FUN_0043e848(部队, 1)）回普通
            let morale = self.units[i].off.base[4] as i32;
            let up_chance = if morale < 51 { (60 - morale).max(0) } else { 10 };
            let down_chance = cure;
            for k in 0..6 {
                let r = self.rand(100);
                let un = &mut self.units[i];
                let st = if k == 5 { &mut un.mv_state } else { &mut un.state[k] };
                match *st {
                    0 | 1 => *st += 1,
                    4 if r < up_chance => *st = 3,
                    2 if r < down_chance => *st = 3,
                    5.. => *st -= 1,
                    _ => {}
                }
            }
        }
        // 原版 FUN_00450dd9 / FUN_004508a8 顺序：先毒伤害(FUN_0044ffb8)，然后逐武将聚焦显示地形·物品恢复·经验(FUN_0043eeed)
        for i in poisoned {
            self.turn_steps.push_back(TurnStep::Poison(i));
        }
        for i in idx {
            self.turn_steps.push_back(TurnStep::Recover(i));
        }
    }

    /// 回合开始逐武将聚焦显示毒·地形·物品恢复及经验（进行中则 true）
    pub fn step_turn_events(&mut self) -> bool {
        if self.dmg_win.is_some() {
            if self.dmg_win.as_ref().is_some_and(|w| w.t < self.turn_hold) {
                return true;
            }
            self.dmg_win = None;
        }
        if self.run_levelup() {
            return true;
        }
        while let Some(step) = self.turn_steps.pop_front() {
            match step {
                TurnStep::Poison(i) => {
                    let Some(un) = self.units.get(i) else { continue };
                    if !un.visible || un.hp <= 1 || un.status & status::POISON == 0 {
                        continue;
                    }
                    let (x, y, hp0, max_hp, side) = (un.x, un.y, un.hp, un.max_hp, un.side);
                    let d = (max_hp / 10).max(1).min(hp0 - 1);
                    self.units[i].hp -= d;
                    self.cursor = (x, y);
                    self.focus(x, y);
                    let mp = self.units[i].mp;
                    let ex = self.units[i].off.exp.min(100) as i32;
                    let mut w = self.make_dmg_win(i, (hp0, hp0 - d), (mp, mp), (ex, ex));
                    w.slow = true;
                    self.dmg_win = Some(w);
                    self.turn_hold = if self.cheat { 6 } else if side == Side::Enemy { 36 } else { 54 };
                    return true;
                }
                TurnStep::Recover(i) => {
                    let Some(un) = self.units.get(i) else { continue };
                    if !un.visible || un.hp <= 0 {
                        continue;
                    }
                    let (x, y) = (un.x, un.y);
                    // 地形恢复（原版 FUN_0043eeed / FUN_0043f1c1）：地形 0x12 25 %，0x13·0x14·0x16 20 %，0x15 15 %
                    let pct = match self.terr(x, y) {
                        0x12 => 25,
                        0x13 | 0x14 | 0x16 => 20,
                        0x15 => 15,
                        _ => 0,
                    };
                    let max_hp = self.units[i].max_hp;
                    let mut heal = max_hp * pct / 100;
                    // 青囊书(0x12)：最大 HP / 特殊值，太平要术书(0x13)：MP + 特殊值
                    if let Some(v) = self.sp(i, 0x12).filter(|&v| v > 0) {
                        heal += max_hp / v as i32;
                    }
                    let mp_add = self.sp(i, 0x13).map_or(0, |v| v as i32);
                    let items = self.items.clone();
                    let un = &self.units[i];
                    let heal = heal.min(un.max_hp - un.hp).max(0);
                    let mp_add = mp_add.min(un.off.mp_max(&items) as i32 - un.mp).max(0);
                    // 孙子兵法书(0x15)·六韬(0x16)·三略(0x17)：按 基础值×特殊值/10 给予经验·武器·防具经验（仅曹操军，原版 FUN_0043eeed / FUN_00452016）
                    let mut exp_gain = 0u32;
                    let (mut wk, mut ak) = (0u32, 0u32);
                    let (mut wexp_gain, mut aexp_gain) = (0u32, 0u32);
                    if un.side == Side::Player {
                        let base = un.off.gear_base(&items);
                        if un.level < 50 && un.off.exp != 0xFF {
                            if let Some(v) = self.sp(i, 0x15) {
                                exp_gain = base * v as u32 / 10;
                            }
                        }
                        if let Some((wid, wlv)) = un.off.weapon {
                            if wlv < Officer::gear_max(&items, wid) && un.off.gear_exp[0] != 0xFF {
                                if let Some(v) = self.sp(i, 0x16) {
                                    wk = v as u32;
                                    wexp_gain = base * wk / 10;
                                }
                            }
                        }
                        if let Some((aid, alv)) = un.off.armor {
                            if alv < Officer::gear_max(&items, aid) && un.off.gear_exp[1] != 0xFF {
                                if let Some(v) = self.sp(i, 0x17) {
                                    ak = v as u32;
                                    aexp_gain = base * ak / 10;
                                }
                            }
                        }
                    }
                    if heal == 0 && mp_add == 0 && exp_gain == 0 && wexp_gain == 0 && aexp_gain == 0 {
                        continue;
                    }
                    let (hp0, mp0, side) = (un.hp, un.mp, un.side);
                    let (ex0, lv0) = (un.off.exp.min(100) as i32, un.off.level);
                    let (wex0, wlv0) = (un.off.gear_exp[0].min(100) as i32, un.off.weapon.map(|w| w.1));
                    let (aex0, alv0) = (un.off.gear_exp[1].min(100) as i32, un.off.armor.map(|a| a.1));
                    self.units[i].hp += heal;
                    self.units[i].mp += mp_add;
                    if exp_gain > 0 {
                        let jobs = self.jobs.clone();
                        let merit = self.merit_mode && side == Side::Player;
                        let ups = self.units[i].off.gain_exp_with_merit(&jobs, exp_gain, merit);
                        if ups > 0 {
                            let lv = self.units[i].off.level as i32;
                            self.levelups.push_back((i, lv));
                        }
                    }
                    if wk > 0 {
                        self.gear_exp(i, 0, wk);
                    }
                    if ak > 0 {
                        self.gear_exp(i, 1, ak);
                    }
                    self.cursor = (x, y);
                    self.focus(x, y);
                    let un = &self.units[i];
                    let ex1 = if un.off.level > lv0 || un.off.exp == 0xFF { 100 } else { un.off.exp as i32 };
                    let wex1 = if un.off.weapon.map(|w| w.1) > wlv0 || un.off.gear_exp[0] == 0xFF { 100 } else { un.off.gear_exp[0] as i32 };
                    let aex1 = if un.off.armor.map(|a| a.1) > alv0 || un.off.gear_exp[1] == 0xFF { 100 } else { un.off.gear_exp[1] as i32 };
                    self.dmg_win = Some(DmgWin {
                        u: i,
                        hp: (hp0, un.hp),
                        mp: (mp0, un.mp),
                        ex: (ex0, ex1),
                        wex: (wex0, wex1),
                        aex: (aex0, aex1),
                        t: 0,
                        slow: true,
                        note: None,
                        after_bean: None,
                    });
                    self.turn_hold = if self.cheat { 6 } else if side == Side::Enemy { 36 } else { 54 };
                    return true;
                }
            }
        }
        false
    }

    /// 地形表行 = 兵种（原版 FUN_00407bc0）
    fn group(&self, u: usize) -> usize {
        Self::move_row(self.units[u].job)
    }

    /// 物理伤害（原版 FUN_0043dd5b）。counter = 反击（×3/4）
    fn damage(&mut self, a: usize, d: usize, counter: bool) -> i32 {
        let dmg = self.damage_base(a, d, (self.units[a].x, self.units[a].y), counter);
        let r = self.rand(7) as u32;
        let mut dmg = if r < 3 { dmg.saturating_sub(r).max(1) } else { dmg - 2 + r };
        if self.cheat {
            dmg = if self.units[a].side == Side::Enemy { 1 } else { dmg * 4 };
        }
        (dmg as i32).min(self.units[d].hp.max(0))
    }

    /// 物理伤害，除去随机数（原版 FUN_0043dd5b(…, 随机数 0) — AI 评价也用这个）。apos = 攻击者站立的格（地形）
    fn damage_base(&self, a: usize, d: usize, apos: (i32, i32), counter: bool) -> u32 {
        let ea = self.terrain_bonus(self.units[a].job, apos.0, apos.1) as u32 / 10;
        let ed = self.terrain_bonus(self.units[d].job, self.units[d].x, self.units[d].y) as u32 / 10;
        let atk = self.val(a, 0) * ea / 10;
        let def = self.val(d, 1) * ed / 10;
        let mut dmg = self.units[a].level.max(1) as u32 + 25;
        if atk < def {
            dmg = dmg.saturating_sub((def - atk) >> 1).max(1);
        } else {
            dmg += (atk - def) >> 1;
        }
        let (ga, gd) = (self.group(a), self.group(d));
        match ga {
            1 => {
                if gd == 3 {
                    dmg = (dmg * 3 / 5).max(1);
                } else if gd == 2 || gd == 5 {
                    dmg = dmg * 3 >> 1;
                }
            }
            2 | 4 | 5 => {
                if gd == 3 || gd == 0x11 || gd == 0x10 {
                    dmg = dmg * 3 >> 1;
                }
                // 骑甲铠('=') 按特殊值 % 减少
                if let Some(v) = self.sp(d, 0x3D) {
                    dmg -= dmg * v as u32 / 100;
                }
            }
            _ => {}
        }
        // 青釭剑('-') 对组 3 对手多特殊值 %
        if gd == 3 {
            if let Some(v) = self.sp(a, 0x2D) {
                dmg += dmg * v as u32 / 100;
            }
        }
        if counter {
            dmg = (dmg * 3 >> 2).max(1);
        }
        dmg
    }

    /// 比率曲线（原版 FUN_00406046 / FUN_004060c9）：a ≥ 3d 100，≥ 2d 20+80(a−2d)/d，≥ d 2+18(a−d)/d，其他 1
    fn ratio_curve(a: u32, d: u32) -> u32 {
        let d = d.max(1);
        if a >= d * 3 {
            100
        } else if a >= d * 2 {
            (a - d * 2) * 80 / d + 20
        } else if a >= d {
            (a - d) * 18 / d + 2
        } else {
            1
        }
    }

    /// 命中率（原版 FUN_0043d61d，敏捷比较）
    fn hit_rate_st(&self, a: usize, d: usize, d_status: u8) -> u32 {
        // 镜铠('8') 不受远程（组 2·4·5）攻击（即使混乱），然后混乱的对方必定命中
        if self.sp(d, 0x38).is_some() && matches!(self.group(a), 2 | 4 | 5) {
            return 0;
        }
        if d_status & status::CONFUSE != 0 {
            return 100;
        }
        let mut r = self.hit_rate_base(a, d);
        if let Some(v) = self.sp(a, 0x27) {
            r = (r + v as u32).min(100);
        }
        for code in [0x35, 0x37] {
            if let Some(v) = self.sp(d, code) {
                r = r.saturating_sub(v as u32);
            }
        }
        r
    }

    fn hit_rate_base(&self, a: usize, d: usize) -> u32 {
        let (x, y) = (self.val(a, 3), self.val(d, 3).max(1));
        if x >= y * 2 {
            100
        } else if x >= y {
            (x - y) * 10 / y + 90
        } else if x >= y / 2 {
            (x - y / 2) * 30 / (y / 2).max(1) + 60
        } else {
            x.saturating_sub(y / 3) * 30 / (y / 3).max(1) + 30
        }
    }

    /// 一次攻击结果（命中，暴击 ×1.5，连击，范围攻击，反击 — 原版 FUN_00406851 / FUN_00406163 / FUN_00405be9 / FUN_004066fa）
    fn resolve(&mut self, a: usize, d: usize) {
        self.last_actor = Some(a);
        self.strikes.clear();
        let mut hp: std::collections::HashMap<usize, i32> = self.units.iter().enumerate().map(|(i, u)| (i, u.hp)).collect();
        let mut mp: std::collections::HashMap<usize, i32> = self.units.iter().enumerate().map(|(i, u)| (i, u.mp)).collect();
        let mut st_map: std::collections::HashMap<usize, u8> = self.units.iter().enumerate().map(|(i, u)| (i, u.status)).collect();
        let mut beans_left = self.inventory.iter().filter(|it| it.0 == 87).count();
        let roll_status = |b: &mut Self, x: usize| -> u8 {
            let mut bits = 0u8;
            for (code, bit) in [(0x23u8, status::CONFUSE), (0x24, status::POISON), (0x25, status::PARALYZE), (0x26, status::SEAL)] {
                if b.sp(x, code).is_some() {
                    bits |= bit;
                }
            }
            let job_bit = match b.units[x].job {
                0x32 => Some(status::CONFUSE),
                0x31 => Some(status::POISON),
                0x2A => Some(status::PARALYZE),
                _ => None,
            };
            if let Some(bit) = job_bit {
                if b.rand(100) < 60 {
                    bits |= bit;
                }
            }
            bits
        };
        let strike_one = |b: &mut Self,
                          x: usize,
                          y: usize,
                          counter: bool,
                          crit_ok: bool,
                          second: bool,
                          hp: &mut std::collections::HashMap<usize, i32>,
                          mp: &mut std::collections::HashMap<usize, i32>,
                          st_map: &mut std::collections::HashMap<usize, u8>,
                          beans_left: &mut usize|
         -> (StrikeHit, bool) {
            let cur_st = st_map.get(&y).copied().unwrap_or(0);
            let hit = (b.rand(100) as u32) < b.hit_rate_st(x, y, cur_st) || b.cheat && b.units[x].side != Side::Enemy;
            // 原版 FUN_00406163：与是否命中无关，主目标存活则先进行会心判定（玉玺 ')' 即使未命中也有 100% 会心蓄力演出·防御音 SE31）
            let rate = if b.sp(x, 0x29).is_some() { 100 } else { Self::ratio_curve(b.val(x, 4), b.val(y, 4)) };
            let crit = crit_ok && *hp.get(&y).unwrap_or(&0) > 0 && (b.rand(100) as u32) < rate;
            if !hit {
                return (StrikeHit { target: y, dmg: None, mp_dmg: false, set_status: 0 }, crit);
            }
            let mut dmg = b.damage(x, y, counter);
            if crit {
                // 黄金铠('9') 阻止暴击
                dmg = if b.sp(y, 0x39).is_some() { 0 } else { dmg * 3 / 2 };
            }
            // 连环铠(':') 阻止连击
            if second && b.sp(y, 0x3A).is_some() {
                dmg = 0;
            }
            // 龙鳞铠('<') 在剩余 MP 时以 MP 承受（原版 FUN_00406163：以上限为剩余 MP）
            let m = mp.get(&y).copied().unwrap_or(0);
            if b.sp(y, 0x3C).is_some() && m > 0 {
                let md = dmg.min(m).max(0);
                mp.insert(y, m - md);
                // 原版 FUN_00405be9：仅当实际伤害（HP 或 MP）生效且目标存活时触发武器·兵种状态异常
                let set_status = if md > 0 && *hp.get(&y).unwrap_or(&0) > 0 { roll_status(b, x) } else { 0 };
                if set_status != 0 {
                    *st_map.entry(y).or_insert(0) |= set_status;
                }
                return (StrikeHit { target: y, dmg: Some(md), mp_dmg: true, set_status }, crit);
            }
            let h = hp.entry(y).or_insert(0);
            let dmg = dmg.min(*h).max(0);
            *h -= dmg;
            let alive = *h > 0;
            // 豆袋('>')：受到 HP 伤害且存活时，在下一次打击·反击前自动计入恢复豆（+30）（原版 FUN_00406851 → FUN_00405be9）
            if dmg > 0 && alive && b.sp(y, 0x3E).is_some() && *h < b.units[y].max_hp {
                let free = b.units[y].side != Side::Player;
                if free || *beans_left > 0 {
                    if !free {
                        *beans_left -= 1;
                    }
                    *h = (*h + 30).min(b.units[y].max_hp);
                }
            }
            let set_status = if dmg > 0 && alive { roll_status(b, x) } else { 0 };
            if set_status != 0 {
                *st_map.entry(y).or_insert(0) |= set_status;
            }
            (StrikeHit { target: y, dmg: Some(dmg), mp_dmg: false, set_status }, crit)
        };
        // 原版 FUN_00406851：每次齐射打击攻击者仅挥砍一次（FUN_00405aa4），主目标 + 范围武器·兵种（蛇矛·重炮车·霹雳车·猛虎队）
        // 周围目标作为一个整体（Strike）处理。打击后状态异常（流星锤混乱等）立即生效，并应用于第 2 击命中率及无法反击判定
        let volley = |b: &mut Self,
                      x: usize,
                      y: usize,
                      counter: bool,
                      second: bool,
                      hp: &mut std::collections::HashMap<usize, i32>,
                      mp: &mut std::collections::HashMap<usize, i32>,
                      st_map: &mut std::collections::HashMap<usize, u8>,
                      beans_left: &mut usize| {
            let (xx, xy, yx, yy) = (b.units[x].x, b.units[x].y, b.units[y].x, b.units[y].y);
            let kind = b.splash_kind(x);
            let side = b.units[x].side;
            let mut ts = vec![y];
            if kind != 0 {
                for c in Self::area_cells(kind, (yx, yy), ((yx - xx).signum(), (yy - xy).signum())).into_iter().skip(1) {
                    if let Some(t) = b.at(c.0, c.1).filter(|&t| t != y && b.units[t].side.hostile(side) && hp[&t] > 0) {
                        ts.push(t);
                    }
                }
            }
            let mut targets = Vec::with_capacity(ts.len());
            let mut crit0 = false;
            for (k, t) in ts.into_iter().enumerate() {
                let (hit, crit) = strike_one(b, x, t, counter, k == 0, second, hp, mp, st_map, beans_left);
                if k == 0 {
                    crit0 = crit;
                }
                targets.push(hit);
            }
            if !targets.is_empty() {
                b.strikes.push_back(Strike { attacker: x, targets, crit: crit0 });
            }
        };
        volley(self, a, d, false, false, &mut hp, &mut mp, &mut st_map, &mut beans_left);
        if hp[&d] > 0 && (self.rand(100) as u32) < Self::ratio_curve(self.val(a, 3), self.val(d, 3)) {
            volley(self, a, d, false, true, &mut hp, &mut mp, &mut st_map, &mut beans_left);
        }
        // 反击（原版 FUN_004066fa）：受击方 x 对攻击方 y — 双方都存活，x 不混乱（含本次攻击因流星锤·人偶陷入的混乱），
        // y 不是青龙偃月刀(',')，且在射程内。雌雄双股剑·双鞭('(') 受到反击时再次反击
        let (ax, ay, dx, dy) = (self.units[a].x, self.units[a].y, self.units[d].x, self.units[d].y);
        let can_counter = |b: &Self,
                           x: usize,
                           y: usize,
                           (xx, xy): (i32, i32),
                           (yx, yy): (i32, i32),
                           hp: &std::collections::HashMap<usize, i32>,
                           st_map: &std::collections::HashMap<usize, u8>| {
            hp[&x] > 0
                && hp[&y] > 0
                && st_map.get(&x).copied().unwrap_or(0) & status::CONFUSE == 0
                && b.sp(y, 0x2C).is_none()
                && b.in_range(x, (xx, xy), (yx, yy))
        };
        if can_counter(self, d, a, (dx, dy), (ax, ay), &hp, &st_map) {
            volley(self, d, a, true, false, &mut hp, &mut mp, &mut st_map, &mut beans_left);
            if self.sp(a, 0x28).is_some() && can_counter(self, a, d, (ax, ay), (dx, dy), &hp, &st_map) {
                volley(self, a, d, true, false, &mut hp, &mut mp, &mut st_map, &mut beans_left);
            }
        }
    }

    /// 豆袋（'>'，原版 FUN_00405be9 物理 / FUN_00424b40 策略 → FUN_004201f7 → FUN_0041f22f → FUN_0041ecb2）：
    /// 受到 HP 伤害且存活时自动使用恢复豆（0x57=87，+30）（曹操军仅在持有品中有则消耗 1 个，敌·友军无限）
    fn trigger_bean(&mut self, y: usize) -> Option<(usize, i32, i32)> {
        if self.units[y].hp > 0 && self.sp(y, 0x3E).is_some() && self.units[y].hp < self.units[y].max_hp {
            let free = self.units[y].side != Side::Player;
            let have = self.inventory.iter().position(|it| it.0 == 87);
            if free || have.is_some() {
                if let (false, Some(k)) = (free, have) {
                    self.inventory.remove(k);
                }
                let hp0 = self.units[y].hp;
                let hp1 = (hp0 + 30).min(self.units[y].max_hp);
                self.units[y].hp = hp1;
                self.cast_log.push(format!("@豆袋 {} {hp0}→{hp1}", self.units[y].person));
                return Some((y, hp0, hp1));
            }
        }
        None
    }

    /// 豆袋自动使用演出进行（原版 FUN_0041ecb2 举起物品·SE41·渗入 + FUN_00452964 恢复窗）。进行中则 true
    fn step_bean_anim(&mut self) -> bool {
        if self.bean_anim.is_none() {
            let Some((u, hp0, hp1)) = self.bean_queue.pop_front() else { return false };
            if !self.units.get(u).is_some_and(|un| un.visible && un.hp > 0) {
                return !self.bean_queue.is_empty();
            }
            let (x, y) = (self.units[u].x, self.units[u].y);
            self.cursor = (x, y);
            if x * CELL < self.cam.0 + 48 || x * CELL > self.cam.0 + self.view.0 - 96 || y * CELL < self.cam.1 + TOP_BAR + 24 || y * CELL > self.cam.1 + self.view.1 - 96 {
                self.focus(x, y);
            }
            if self.cheat {
                return !self.bean_queue.is_empty();
            }
            self.units[u].dir = 0;
            self.units[u].pose = Some(6);
            self.bean_anim = Some((u, hp0, hp1, 0));
        }
        let (u, hp0, hp1, t) = self.bean_anim.unwrap();
        if t == 8 {
            self.sounds.push("SE41.WAV".into());
            self.units[u].pose = None;
            self.units[u].motion = Some((1, self.anim_tick));
        }
        if t == 23 {
            self.units[u].motion = None;
        }
        if t == 47 {
            let mp = self.units[u].mp;
            let ex = self.units[u].off.exp.min(100) as i32;
            let mut w = self.make_dmg_win(u, (hp0, hp1), (mp, mp), (ex, ex));
            w.slow = true;
            self.dmg_win = Some(w);
        }
        if t >= 47 + 40 {
            self.dmg_win = None;
            self.units[u].pose = None;
            self.units[u].motion = None;
            self.bean_anim = None;
            return !self.bean_queue.is_empty();
        }
        self.bean_anim = Some((u, hp0, hp1, t + 1));
        true
    }

    /// 经验（原版 FUN_00403afb）：击破 32+8×等级差（最大 200）/ 否则 8+2×等级差（最大 100）
    fn exp_for(la: i32, lt: i32, killed: bool) -> u32 {
        let (la, lt) = (la.max(1) as u32, lt.max(1) as u32);
        if killed {
            if la < lt { ((lt - la) * 8 + 32).min(200) } else { 32u32.saturating_sub((la - lt) * 4).max(10) }
        } else if la < lt {
            ((lt - la) * 2 + 8).min(100)
        } else {
            8u32.saturating_sub(la - lt).max(1)
        }
    }

    pub fn alive(&self, side: Side) -> impl Iterator<Item = usize> + '_ {
        self.units.iter().enumerate().filter(move |(_, u)| u.visible && u.hp > 0 && u.side == side).map(|(i, _)| i)
    }

    /// 更新逻辑视口（钳制相机到新范围）
    pub fn set_view(&mut self, view: (i32, i32)) {
        if self.view == view {
            return;
        }
        self.view = view;
        let (x0, x1, y0, y1) = self.cam_bounds();
        self.cam.0 = self.cam.0.clamp(x0, x1);
        self.cam.1 = self.cam.1.clamp(y0, y1);
    }

    /// 相机可取范围（地图比视口小时居中）
    fn cam_bounds(&self) -> (i32, i32, i32, i32) {
        let (mw, mh) = (self.cols * CELL, self.rows * CELL);
        let (vw, vh) = self.view;
        let (x0, x1) = if mw <= vw {
            let c = (mw - vw) / 2;
            (c, c)
        } else {
            (0, mw - vw)
        };
        let (y0, y1) = if !self.deploy_slots.is_empty() {
            let visible = vh - 104;
            if mh <= visible {
                let c = (mh - visible) / 2;
                (c, c)
            } else {
                (-TOP_BAR - 24, mh - visible)
            }
        } else if mh <= vh {
            let c = (mh - vh) / 2;
            (c, c)
        } else {
            (-TOP_BAR, mh - vh)
        };
        (x0, x1, y0, y1)
    }

    pub fn focus(&mut self, x: i32, y: i32) {
        let (vw, vh) = self.view;
        let (x0, x1, y0, y1) = self.cam_bounds();
        self.cam.0 = (x * CELL + 24 - vw / 2).clamp(x0, x1);
        self.cam.1 = (y * CELL + 24 - vh / 2).clamp(y0, y1);
    }

    /// 鼠标滚轮平移战场相机（像素级）。返回 true 表示地图已消费；
    /// 列表/菜单等模态阶段返回 false，由 Web 侧回退为列表滚轮步进。
    pub fn wheel_pan(&mut self, dx: i32, dy: i32) -> bool {
        let can = matches!(
            self.phase,
            Phase::Deploy | Phase::PlayerIdle | Phase::Selected { .. } | Phase::Peek { .. } | Phase::Targeting { .. } | Phase::StratTarget { .. } | Phase::ToolTarget { .. }
        );
        if !can {
            return false;
        }
        if dx == 0 && dy == 0 {
            return true;
        }
        let (x0, x1, y0, y1) = self.cam_bounds();
        self.cam.0 = (self.cam.0 + dx).clamp(x0, x1);
        self.cam.1 = (self.cam.1 + dy).clamp(y0, y1);
        true
    }

    /// 行走进行。全部站定则 true
    /// 开始离开演出（原版 FUN_004438a5 → FUN_00443b0b）。返回：所需 tick
    /// 0 撤退：SE16，每 3 单位闪烁两次后消失（12）/ 1 退场：SE06，4 单位后伴随 SE17 每 4px 下沉（16）/
    /// 2 死亡：跪倒每 3 单位 4 次·每 1 单位 6 次闪烁（36）→ SE22，变白 16 → 化为底色消失 16（68）。单位 = 原版 1/20 秒
    pub fn start_leave(&mut self, u: usize, kind: u8) -> u32 {
        if !self.units[u].visible {
            return 0;
        }
        self.units[u].leave = Some((kind, 0));
        if kind == 0 {
            self.sounds.push("SE16.WAV".into());
        } else if kind == 1 {
            self.sounds.push("SE06.WAV".into());
        }
        // 等到最后一张消失的 tick
        leave_units(kind) * 3 / 2 + 1
    }

    /// 行走音效（原版 FUN_004414fb）：到达格地形 2 → 27，7 → 26，9·13 → 29，10 → 28，
    /// 其他兵种组 0·3·4·11·13 → 24，5·21·22 → 25，20 → 无，其余 23
    fn step_sound(&self, u: usize) -> Option<u8> {
        let un = &self.units[u];
        match self.terr(un.x, un.y) {
            2 => Some(27),
            7 => Some(26),
            9 | 13 => Some(29),
            10 => Some(28),
            _ => match self.group(u) {
                0 | 3 | 4 | 11 | 13 => Some(24),
                5 | 21 | 22 => Some(25),
                20 => None,
                _ => Some(23),
            },
        }
    }

    pub fn animate(&mut self) -> bool {
        let mut idle = true;
        let mut stepped = Vec::new();
        let mut cam_step: Option<((i32, i32), (i32, i32))> = None;
        for (i, u) in self.units.iter_mut().enumerate() {
            if let Some(&(nx, ny)) = u.path.front() {
                idle = false;
                if u.visible && (u.px - (u.x * CELL) as f32).abs() < 0.1 && (u.py - (u.y * CELL) as f32).abs() < 0.1 && cam_step.is_none() {
                    cam_step = Some(((u.x, u.y), (nx, ny)));
                }
                let (tx, ty) = ((nx * CELL) as f32, (ny * CELL) as f32);
                let (dx, dy) = (tx - u.px, ty - u.py);
                u.dir = if dx.abs() > dy.abs() { if dx < 0.0 { 2 } else { 3 } } else if dy < 0.0 { 1 } else { 0 };
                // 原版 FUN_00444170（普通速度）：1 单位 12px，骑马兵种（FUN_004420cf：0·3·4·11·13·17·20）为 24px → 按 30 tick 计 8 / 16
                let fast = matches!(Self::move_row(u.job), 0 | 3 | 4 | 11 | 13 | 17 | 20);
                let sp = if fast { 16.0 } else { 8.0 };
                if dx.abs() <= sp && dy.abs() <= sp {
                    u.px = tx;
                    u.py = ty;
                    u.x = nx;
                    u.y = ny;
                    u.path.pop_front();
                    if u.path.is_empty() {
                        if let Some(d) = u.end_dir.take() {
                            u.dir = d;
                        }
                    }
                    if u.visible {
                        stepped.push(i);
                    }
                } else {
                    u.px += dx.signum() * sp.min(dx.abs());
                    u.py += dy.signum() * sp.min(dy.abs());
                }
            }
        }
        // 原版 FUN_00444170：部队走到画面边缘内侧 1 格时，画面也逐格推动跟随
        if let Some(((ox, oy), (nx, ny))) = cam_step {
            let (mw, mh) = (self.cols * CELL, self.rows * CELL);
            if nx * CELL < self.cam.0 || nx * CELL + CELL > self.cam.0 + self.view.0 || ny * CELL < self.cam.1 + TOP_BAR || ny * CELL + CELL > self.cam.1 + self.view.1 {
                self.focus(nx, ny);
            } else {
                let _ = (mw, mh);
                if ny < oy && ny > 0 && (ny - 1) * CELL < self.cam.1 + TOP_BAR {
                    self.cam.1 -= CELL;
                } else if ny > oy && ny + 1 < self.rows && (ny + 2) * CELL > self.cam.1 + self.view.1 {
                    self.cam.1 += CELL;
                }
                if nx < ox && nx > 0 && (nx - 1) * CELL < self.cam.0 {
                    self.cam.0 -= CELL;
                } else if nx > ox && nx + 1 < self.cols && (nx + 2) * CELL > self.cam.0 + self.view.0 {
                    self.cam.0 += CELL;
                }
                let (x0, x1, y0, y1) = self.cam_bounds();
                self.cam.0 = self.cam.0.clamp(x0, x1);
                self.cam.1 = self.cam.1.clamp(y0, y1);
            }
        }
        if let Some(w) = self.dmg_win.as_mut() {
            w.t += 1;
        }
        self.anim_tick = self.anim_tick.wrapping_add(1);
        if let Some(l) = self.lvup.as_mut() {
            l.t += 1;
        }
        let mut se = Vec::new();
        for un in &mut self.units {
            // 移动或进入攻击·受击姿势时重绘 → 动作姿势解除
            if un.motion.is_some() && (!un.path.is_empty() || un.pose.is_some()) {
                un.motion = None;
            }
            if let Some(t) = un.appear {
                un.appear = if t >= 18 { None } else { Some(t + 1) };
            }
            if let Some((k, t)) = un.leave {
                let end = leave_units(k) * 3 / 2;
                if k == 1 && t == 6 {
                    se.push("SE17.WAV");
                }
                if k == 2 && t == 54 {
                    se.push("SE22.WAV");
                }
                if t >= end {
                    un.leave = None;
                    un.visible = false;
                    un.gone = true;
                } else {
                    un.leave = Some((k, t + 1));
                }
            }
        }
        for x in se {
            self.sounds.push(x.into());
        }
        for i in stepped {
            if let Some(n) = self.step_sound(i) {
                self.sounds.push(format!("SE{n:02}.WAV"));
            }
        }
        if let Some((_, t)) = &mut self.message {
            *t = t.saturating_sub(1);
            if *t == 0 {
                self.message = None;
            }
        }
        if let Some(p) = &mut self.popup {
            p.3 = p.3.saturating_sub(1);
            if p.3 == 0 {
                self.popup = None;
            }
        }
        idle
    }

    pub fn walk_to(&mut self, ui: usize, x: i32, y: i32, end_dir: Option<u8>) {
        // 到达格有其他部队则去最近的空格（原版 FUN_0045b467 → FUN_004411b0）
        let (x, y) = if (self.units[ui].x, self.units[ui].y) == (x, y) { (x, y) } else { self.free_cell(ui, x, y) };
        let p = self.route(ui, (x, y), true);
        if p.is_empty() {
            if let Some(d) = end_dir {
                self.units[ui].dir = d;
            }
            self.units[ui].end_dir = None;
        } else {
            self.units[ui].end_dir = end_dir;
        }
        self.units[ui].path = p;
    }

    fn cell_at_screen(&self, mx: i32, my: i32) -> (i32, i32) {
        ((mx.clamp(0, self.view.0 - 1) + self.cam.0).div_euclid(CELL), (my.clamp(0, self.view.1 - 1) + self.cam.1).div_euclid(CELL))
    }

    /// 人回合输入/进行。返回：需要事件检查则 true
    /// 全图位置（右上 — 指令窗·策略/道具窗·菜单中或遮挡可选择格时暂时隐藏）
    fn minimap_rect(&self) -> Option<(i32, i32, i32, i32)> {
        let m = self.minimap.as_ref().filter(|_| self.show_minimap)?;
        if matches!(self.phase, Phase::Menu { .. } | Phase::StratList { .. } | Phase::ToolList { .. } | Phase::Sys { .. }) {
            return None;
        }
        let (mx, my, mw, mh) = (self.view.0 - m.w as i32 - 8, 30, m.w as i32, m.h as i32);
        if let Phase::Selected { cells, .. }
        | Phase::Targeting { cells, .. }
        | Phase::StratTarget { cells, .. }
        | Phase::ToolTarget { cells, .. } = &self.phase
        {
            let overlaps = |(gx, gy): (i32, i32)| {
                let (tx, ty) = (gx * CELL - self.cam.0, gy * CELL - self.cam.1);
                tx + CELL > mx - 4 && tx < mx + mw + 4 && ty + CELL > my - 4 && ty < my + mh + 4
            };
            if cells.iter().copied().any(overlaps) {
                return None;
            }
            if let (Phase::StratTarget { unit, sid, .. }, Some(aim)) = (&self.phase, self.strat_aim) {
                if self.strat_area_cells(*unit, *sid, aim).into_iter().any(overlaps) {
                    return None;
                }
            }
        }
        Some((mx, my, mw, mh))
    }

    /// 拖动移动画面（任何阶段）。返回：未拖动而松开的格（轻触）
    pub fn drag_input(&mut self, inp: &Input) -> Option<(i32, i32)> {
        if inp.cancel {
            self.drag = None;
            return None;
        }
        // 策略·道具列表打开时停止战场镜头移动，以免与列表自身拖动滚动冲突
        if matches!(self.phase, Phase::StratList { .. } | Phase::ToolList { .. }) {
            self.drag = None;
            return None;
        }
        let modal_sys = matches!(self.phase, Phase::Sys { .. });
        // 按全图则移动到该处
        if !modal_sys {
            if let (Some((mx, my)), Some((x, y, w, h))) = (inp.mouse, self.minimap_rect()) {
                if mx >= x && my >= y && mx < x + w && my < y + h {
                    if inp.held & (key::DECIDE | key::DRAG) != 0 || inp.tap {
                        let (cx, cy) = ((mx - x) / 6, (my - y) / 6);
                        self.focus(cx, cy);
                    }
                    self.drag = None;
                    return None;
                }
            }
        }
        let mut tapped = None;
        if let Some((mx, my)) = inp.mouse {
            if inp.held & (key::DECIDE | key::DRAG) != 0 {
                if self.drag.is_none() && (inp.click || inp.pressed & (key::DECIDE | key::DRAG) != 0) {
                    self.drag_begin(mx, my);
                }
                if let Some(drag) = &mut self.drag {
                    drag.legacy_decide |= inp.held & key::DECIDE != 0;
                }
                self.drag_pan(mx, my);
            } else if let Some(drag) = self.drag.take() {
                if !drag.moved && (inp.tap || drag.legacy_decide) {
                    tapped = Some(self.cell_at_screen(mx, my));
                }
            } else if inp.tap {
                // 按下到抬起之间没有跨过 tick 的极快轻触
                tapped = Some(self.cell_at_screen(mx, my));
            }
        }
        tapped
    }

    /// 指针移动事件即时更新拖动画面的相机（不等下一 tick），让手机触摸上下滑动更跟手。
    pub fn drag_pan(&mut self, mx: i32, my: i32) -> bool {
        if self.drag.is_none() || self.duel.is_some()
            || matches!(self.phase, Phase::StratList { .. } | Phase::ToolList { .. } | Phase::Sys { .. })
        {
            return false;
        }
        let (x0, x1, y0, y1) = self.cam_bounds();
        let drag = self.drag.as_mut().unwrap();
        if drag.menu { return false; }
        let dx = mx - drag.start.0;
        let dy = my - drag.start.1;
        if dx.abs() + dy.abs() > 12 { drag.moved = true; }
        if !drag.moved { return false; }
        self.cam.0 = (drag.camera.0 - dx).clamp(x0, x1);
        self.cam.1 = (drag.camera.1 - dy).clamp(y0, y1);
        true
    }

    /// 新一次按下开始前重置拖动起点（Web pointerdown 调用，避免沿用上一手势的 drag）。
    pub fn drag_begin(&mut self, mx: i32, my: i32) {
        self.drag = None;
        if self.duel.is_some() || matches!(self.phase, Phase::StratList { .. } | Phase::ToolList { .. } | Phase::Sys { .. }) {
            return;
        }
        // 必须按下时就排除 UI，快速拖动可能在第一个 tick 前已移出按钮。
        if my < TOP_BAR || (matches!(self.phase, Phase::Deploy) && mx >= self.view.0 - 232 && my >= self.view.1 - 96) {
            return;
        }
        if let Some((x, y, w, h)) = self.minimap_rect() {
            if (x..x + w).contains(&mx) && (y..y + h).contains(&my) {
                return;
            }
        }
        let menu = if let Phase::Menu { unit, .. } = self.phase {
            let (x, y) = self.menu_pos(unit);
            let h = self.menu_items(unit).len() as i32 * 30 + 4;
            (x..x + 120).contains(&mx) && (y..y + h).contains(&my)
        } else { false };
        self.drag = Some(Drag { start: (mx, my), camera: self.cam, moved: false, menu, legacy_decide: false });
    }

    /// 鼠标是否落在界面元素上（顶栏·全图·指令/列表窗·布置按钮）
    fn pointer_over_ui(&self, mx: i32, my: i32) -> bool {
        if my < TOP_BAR {
            return true;
        }
        if matches!(self.phase, Phase::StratList { .. } | Phase::ToolList { .. } | Phase::Sys { .. } | Phase::Menu { .. }) {
            return true;
        }
        if let Some((x, y, w, h)) = self.minimap_rect() {
            if mx >= x - 2 && my >= y - 2 && mx < x + w + 2 && my < y + h + 2 {
                return true;
            }
        }
        if matches!(self.phase, Phase::Deploy) && mx >= self.view.0 - 232 && my >= self.view.1 - 96 {
            return true;
        }
        false
    }

    pub fn update_player(&mut self, inp: &Input) -> bool {
        self.ui_input = inp.clone();
        // 混乱的曹操军部队无法操作（原版 FUN_00450130）
        for i in self.alive(Side::Player).collect::<Vec<_>>() {
            if self.units[i].status & status::CONFUSE != 0 {
                self.units[i].acted = true;
            }
        }
        // 若无可操作的曹操军部队（如首战第 1 回合尚未到达）则自动跳过回合
        if matches!(self.phase, Phase::PlayerIdle) && !self.alive(Side::Player).any(|i| !self.units[i].acted) {
            self.end_player_turn();
            return true;
        }
        let mut tapped = self.drag_input(inp);
        let prev_hover = self.hover_cell;
        self.hover_cell = if inp.hover { inp.mouse.map(|(mx, my)| self.cell_at_screen(mx, my)) } else { None };
        let modal_list = matches!(self.phase, Phase::StratList { .. } | Phase::ToolList { .. } | Phase::Sys { .. } | Phase::Menu { .. });
        // 鼠标悬停：光标跟随（界面区域除外；拖动地图时不移动光标；键盘移动后静止的鼠标不抢回光标）
        if inp.hover && inp.held & (key::DECIDE | key::DRAG) == 0 && !modal_list {
            if let Some((mx, my)) = inp.mouse {
                if !self.pointer_over_ui(mx, my) && self.hover_cell != prev_hover {
                    if let Some(c) = self.hover_cell {
                        self.cursor = (c.0.clamp(0, self.cols - 1), c.1.clamp(0, self.rows - 1));
                    }
                }
            }
        }
        // 鼠标靠近屏幕边缘时滚动战场（固定步长；拖动中·界面区域·弹窗中不滚动）
        let scroll_ok = matches!(
            self.phase,
            Phase::Deploy | Phase::PlayerIdle | Phase::Selected { .. } | Phase::Peek { .. } | Phase::Targeting { .. } | Phase::StratTarget { .. } | Phase::ToolTarget { .. }
        );
        if scroll_ok && inp.hover && !inp.tap && !inp.alt && !inp.cancel && self.drag.is_none() && inp.held & (key::DECIDE | key::DRAG) == 0 {
            if let Some((mx, my)) = inp.mouse {
                if !self.pointer_over_ui(mx, my) {
                    const EDGE: i32 = 48;
                    const STEP: i32 = 16;
                    let dx = if mx < EDGE { -STEP } else if mx >= self.view.0 - EDGE { STEP } else { 0 };
                    let dy = if my < EDGE { -STEP } else if my >= self.view.1 - EDGE { STEP } else { 0 };
                    if dx != 0 || dy != 0 {
                        let (x0, x1, y0, y1) = self.cam_bounds();
                        self.cam.0 = (self.cam.0 + dx).clamp(x0, x1);
                        self.cam.1 = (self.cam.1 + dy).clamp(y0, y1);
                    }
                }
            }
        }
        // 全图键盘光标：全图打开时方向键移动全图光标、确认跳转（与点击全图跳转等价）
        let map_open = self.minimap_rect().is_some();
        if !map_open { self.map_cur = None; }
        if map_open && matches!(self.phase, Phase::Deploy | Phase::PlayerIdle | Phase::Selected { .. } | Phase::Peek { .. }) && inp.mouse.is_none() && !modal_list {
            let mut mc = self.map_cur.unwrap_or(self.cursor);
            let mut moved = false;
            if inp.pressed & key::UP != 0 { mc.1 -= 1; moved = true; }
            if inp.pressed & key::DOWN != 0 { mc.1 += 1; moved = true; }
            if inp.pressed & key::LEFT != 0 { mc.0 -= 1; moved = true; }
            if inp.pressed & key::RIGHT != 0 { mc.0 += 1; moved = true; }
            if moved {
                mc = (mc.0.clamp(0, self.cols - 1), mc.1.clamp(0, self.rows - 1));
                self.map_cur = Some(mc);
            }
            if inp.pressed & key::DECIDE != 0 {
                let c = self.map_cur.unwrap_or(mc);
                self.cursor = (c.0.clamp(0, self.cols - 1), c.1.clamp(0, self.rows - 1));
                self.focus(c.0, c.1);
                self.map_cur = Some(self.cursor);
                return false;
            }
            if moved { return false; }
        }
        // 键盘（列表窗打开时方向键·滚轮不移动战场光标）
        let mut dc = (0, 0);
        if !modal_list {
            if inp.pressed & key::UP != 0 { dc.1 -= 1; }
            if inp.pressed & key::DOWN != 0 { dc.1 += 1; }
            if inp.pressed & key::LEFT != 0 { dc.0 -= 1; }
            if inp.pressed & key::RIGHT != 0 { dc.0 += 1; }
        }
        if dc != (0, 0) {
            self.cursor = ((self.cursor.0 + dc.0).clamp(0, self.cols - 1), (self.cursor.1 + dc.1).clamp(0, self.rows - 1));
            let c = self.cursor;
            if c.0 * CELL < self.cam.0 + 48 || c.0 * CELL > self.cam.0 + self.view.0 - 80 || c.1 * CELL < self.cam.1 + 48 || c.1 * CELL > self.cam.1 + self.view.1 - 80 {
                self.focus(c.0, c.1);
            }
        }
        if !modal_list && inp.mouse.is_none() && inp.pressed & key::DECIDE != 0 {
            tapped = Some(self.cursor);
        }
        let cancel = inp.pressed & key::CANCEL != 0;
        if let Some(c) = tapped {
            self.cursor = c;
        }
        // 键盘查看信息（等价右键/长按）：对光标所在格部队打开信息窗
        if inp.pressed & key::INFO != 0 && matches!(self.phase, Phase::Deploy | Phase::PlayerIdle | Phase::Selected { .. } | Phase::Peek { .. }) {
            let c = self.cursor;
            if let Some(u) = self.deploy_unit_at(c).or_else(|| self.at(c.0, c.1)) {
                self.phase = self.idle_phase();
                self.open_info = Some(u);
                self.drag = None;
                return false;
            }
        }
        // 长按·右键点击：该部队的武将信息（布置阶段也可确认援军·伏兵部队）；空闲时点空白 → 结束回合确认
        if inp.alt && matches!(self.phase, Phase::Deploy | Phase::PlayerIdle | Phase::Selected { .. } | Phase::Peek { .. }) {
            if let Some(u) = inp.mouse.and_then(|(mx, my)| {
                let c = self.cell_at_screen(mx, my);
                self.deploy_unit_at(c).or_else(|| self.at(c.0, c.1))
            }) {
                self.phase = self.idle_phase();
                self.open_info = Some(u);
                self.drag = None;
                return false;
            }
            // 空闲时右键·长按战场空白（界面区域除外）：弹出结束回合确认
            if matches!(self.phase, Phase::PlayerIdle)
                && inp.mouse.is_some_and(|(mx, my)| !self.pointer_over_ui(mx, my))
            {
                self.phase = self.sys_end_confirm(true);
                self.drag = None;
                return false;
            }
        }
        // 上方条 [菜单]（原版菜单栏）= Web 右侧菜单按钮：即使选择部队中·查看范围中·布置中也直接打开菜单
        if matches!(self.phase, Phase::Deploy | Phase::PlayerIdle | Phase::Selected { .. } | Phase::Peek { .. }) {
            let menu_tap = tapped.is_some() && inp.mouse.is_some_and(|(mx, my)| my < 26 && mx >= self.view.0 - 80);
            if menu_tap || std::mem::take(&mut self.open_menu) {
                self.phase = self.sys_menu();
                return false;
            }
        }
        match self.phase.clone() {
            Phase::Deploy => {
                self.deploy_hover_btn = None;
                if inp.hover && inp.held & (key::DECIDE | key::DRAG) == 0 {
                    if let Some((mx, my)) = inp.mouse {
                        self.deploy_hover_btn = self.deploy_btn_at(mx, my);
                        if self.deploy_hover_btn.is_none() && !(mx >= self.view.0 - 232 && my >= self.view.1 - 96) {
                            let c = self.cell_at_screen(mx, my);
                            if let Some(u) = self.deploy_unit_at(c).or_else(|| self.at(c.0, c.1)) {
                                self.info_unit = Some((u, 45));
                            }
                        }
                    }
                }
                if cancel {
                    if self.deploy_sel.take().is_some() {
                        self.sounds.push("SE01.WAV".into());
                    } else if inp.mouse.is_none() {
                        // 键盘专用操作：未选择任何内容时按取消键显示布置指令窗
                        self.phase = self.sys_deploy_menu();
                    }
                    return false;
                }
                if let Some(c) = tapped {
                    if let Some((mx, my)) = inp.mouse {
                        if let Some(btn) = self.deploy_btn_at(mx, my) {
                            match btn {
                                0 => self.reset_deploy_default(),
                                1 => self.randomize_deploy(),
                                2 => self.cycle_deploy_focus(),
                                _ => self.finish_deploy(),
                            }
                            return false;
                        }
                        if mx >= self.view.0 - 232 && my >= self.view.1 - 96 {
                            return false;
                        }
                        let box_u = self
                            .deploy_sel
                            .and_then(|i| self.deploy_slots.get(i))
                            .and_then(|s| s.cur_person)
                            .and_then(|p| self.unit_of(p))
                            .or_else(|| self.info_unit.map(|x| x.0));
                        if let Some((ubx, uby)) = box_u.and_then(|u| self.unit_box_pos(u)) {
                            if mx >= ubx && mx < ubx + 404 && my >= uby && my < uby + 96 {
                                return false;
                            }
                        }
                    }
                    if let Some(idx) = self.deploy_slots.iter().position(|s| s.x == c.0 && s.y == c.1) {
                        if let Some(pid) = self.deploy_slots[idx].cur_person {
                            if let Some(u) = self.unit_of(pid) {
                                self.info_unit = Some((u, 180));
                            }
                        }
                        if self.deploy_slots[idx].fixed {
                            self.sounds.push("SE01.WAV".into());
                            self.message = Some(("曹操及必须出击的武将位置已固定".into(), 50));
                        } else {
                            match self.deploy_sel {
                                None => {
                                    if self.deploy_slots[idx].cur_person.is_some() {
                                        self.deploy_sel = Some(idx);
                                        self.sounds.push("SE02.WAV".into());
                                    } else {
                                        self.message = Some(("请先选择要移动的武将".into(), 40));
                                    }
                                }
                                Some(prev) if prev == idx => {
                                    self.deploy_sel = None;
                                    self.sounds.push("SE01.WAV".into());
                                }
                                Some(prev) => {
                                    self.try_swap_deploy(prev, idx);
                                }
                            }
                        }
                    } else if let Some(u) = self.at(c.0, c.1) {
                        self.info_unit = Some((u, 150));
                        if self.deploy_sel.is_some() {
                            self.message = Some(("请选择蓝色可部署位置".into(), 40));
                        }
                    } else if self.deploy_sel.is_some() {
                        self.message = Some(("请选择蓝色可部署位置".into(), 40));
                    } else if inp.mouse.is_none() {
                        self.phase = self.sys_deploy_menu();
                    }
                }
            }
            Phase::PlayerIdle => {
                if let Some(c) = tapped {
                    if let Some(u) = self.at(c.0, c.1) {
                        self.unit_tapped = true;
                        let cells = self.reachable(u);
                        if self.units[u].side == Side::Player && !self.units[u].acted {
                            self.phase = Phase::Selected { unit: u, cells };
                        } else {
                            self.phase = Phase::Peek { unit: u, cells };
                        }
                    }
                }
            }
            Phase::Sys { kind, mut list, units } => {
                let tap_any = tapped.is_some() || inp.click || inp.tap || inp.pressed & key::DECIDE != 0;
                match list.update(inp, tap_any) {
                    super::ui::Pick::Cancel => {
                        self.phase = if kind == 0 || kind == 9 || kind == 11 { self.idle_phase() } else { self.sys_menu() };
                    }
                    super::ui::Pick::Row(k) if kind == 9 => {
                        self.phase = Phase::Deploy;
                        match k {
                            0 => self.finish_deploy(),
                            1 => self.randomize_deploy(),
                            2 => self.reset_deploy_default(),
                            3 => self.cycle_deploy_focus(),
                            _ => {}
                        }
                    }
                    super::ui::Pick::Row(k) if kind == 0 => {
                        self.phase = match k {
                            0 => self.sys_units(),
                            1 => self.sys_items(),
                            2 => self.sys_terrain(),
                            3 => self.sys_victory(),
                            // 战斗奖励（重制版追加）：需要读取脚本，故由引擎创建窗口（reward.rs）
                            4 => {
                                self.want_rewards = true;
                                self.idle_phase()
                            }
                            5 if self.deploy_slots.is_empty() => {
                                // 搜索未行动部队：下一个未行动的曹操军部队
                                let list: Vec<usize> = self.alive(Side::Player).filter(|&i| !self.units[i].acted).collect();
                                let cur = self.at(self.cursor.0, self.cursor.1);
                                let next = list.iter().copied().find(|&i| Some(i) > cur).or(list.first().copied());
                                if let Some(i) = next {
                                    let (x, y) = (self.units[i].x, self.units[i].y);
                                    self.cursor = (x, y);
                                    self.focus(x, y);
                                    self.info_unit = Some((i, 90));
                                }
                                Phase::PlayerIdle
                            }
                            6 if self.deploy_slots.is_empty() => self.sys_end_confirm(false),
                            _ => self.idle_phase(),
                        };
                    }
                    super::ui::Pick::Row(k) if kind == 10 || kind == 11 => {
                        if k == 0 {
                            self.end_player_turn();
                            return true;
                        }
                        self.phase = if kind == 11 { self.idle_phase() } else { self.sys_menu() };
                    }
                    super::ui::Pick::Row(k) if kind == 1 => {
                        // 在武将一览中选择则到该部队
                        if let Some(&i) = units.get(k) {
                            let (x, y) = (self.units[i].x, self.units[i].y);
                            self.cursor = (x, y);
                            if !self.deploy_slots.is_empty() {
                                self.focus_deploy(x, y);
                            } else {
                                self.focus(x, y);
                            }
                            self.info_unit = Some((i, 90));
                        }
                        self.phase = self.idle_phase();
                    }
                    super::ui::Pick::Row(k) if kind == 5 => {
                        // 战斗奖励：若为格条件则到该格
                        match units.get(k) {
                            Some(&c) if c != usize::MAX => {
                                let (x, y) = ((c >> 8) as i32, (c & 0xFF) as i32);
                                self.cursor = (x, y);
                                if !self.deploy_slots.is_empty() {
                                    self.focus_deploy(x, y);
                                } else {
                                    self.focus(x, y);
                                }
                                self.phase = self.idle_phase();
                            }
                            _ => self.phase = Phase::Sys { kind, list, units },
                        }
                    }
                    _ => self.phase = Phase::Sys { kind, list, units },
                }
            }
            // 下次按压（任意处）·取消时关闭（原版：空格 SE01，否则 SE02）
            Phase::Peek { .. } => {
                if cancel || tapped.is_some() {
                    self.sounds.push(if tapped.is_some_and(|c| self.at(c.0, c.1).is_some()) { "SE02.WAV" } else { "SE01.WAV" }.into());
                    self.phase = Phase::PlayerIdle;
                }
            }
            Phase::Selected { unit, cells } => {
                if cancel {
                    self.phase = Phase::PlayerIdle;
                } else if let Some(c) = tapped {
                    if cells.contains(&c) {
                        let from = (self.units[unit].x, self.units[unit].y);
                        let p = self.route(unit, c, false);
                        self.units[unit].path = p;
                        self.phase = Phase::Moving { unit, from };
                    } else {
                        self.phase = Phase::PlayerIdle;
                    }
                }
            }
            Phase::Moving { unit, from } => {
                if self.units[unit].path.is_empty() {
                    self.menu_sel = 0;
                    self.phase = Phase::Menu { unit, from };
                }
            }
            Phase::Menu { unit, from } => {
                let u = unit;
                let items = self.menu_items(u);
                let pos = self.menu_pos(u);
                if cancel {
                    let un = &mut self.units[u];
                    un.x = from.0;
                    un.y = from.1;
                    un.px = (from.0 * CELL) as f32;
                    un.py = (from.1 * CELL) as f32;
                    self.phase = Phase::PlayerIdle;
                } else {
                    // 选中行始终落在可用项上；上下键在可用项间循环移动
                    let n = items.len();
                    if n > 0 {
                        if self.menu_sel >= n || !items[self.menu_sel].1 {
                            self.menu_sel = items.iter().position(|s| s.1).unwrap_or(0);
                        }
                        if let Some(k) = super::ui::hover_selection(inp).and_then(|m| Self::menu_hit(pos, n, m)) {
                            if items[k].1 {
                                self.menu_sel = k;
                            }
                        }
                        if inp.pressed & (key::UP | key::DOWN) != 0 {
                            let step: i32 = if inp.pressed & key::DOWN != 0 { 1 } else { -1 };
                            let mut idx = self.menu_sel as i32;
                            for _ in 0..n {
                                idx = (idx + step + n as i32) % n as i32;
                                if items[idx as usize].1 {
                                    self.menu_sel = idx as usize;
                                    break;
                                }
                            }
                        }
                    }
                    // 鼠标/触摸确认走 tapped（松手）；键盘 Enter 仅在无鼠标指针时生效（Web 键盘输入会清鼠标）
                    let activate = tapped.is_some() || (inp.mouse.is_none() && inp.pressed & key::DECIDE != 0);
                    let pick = if activate {
                        match (inp.mouse, tapped.is_some()) {
                            (Some(m), true) => Self::menu_hit(pos, items.len(), m),
                            _ => Some(self.menu_sel),
                        }
                    } else {
                        None
                    };
                    if let Some(k) = pick.filter(|&k| items.get(k).is_some_and(|s| s.1)) {
                        match items.get(k).map(|s| s.0) {
                            Some("取消") => {
                                let un = &mut self.units[u];
                                un.x = from.0;
                                un.y = from.1;
                                un.px = (from.0 * CELL) as f32;
                                un.py = (from.1 * CELL) as f32;
                                self.phase = Phase::PlayerIdle;
                            }
                            Some("攻击") => {
                                let cells = self.attack_cells(u, (self.units[u].x, self.units[u].y));
                                self.phase = Phase::Targeting { unit: u, from, cells };
                            }
                            Some("策略") => {
                                let list = self.known_strategies(u);
                                self.list_top = 0;
                                self.list_sel = 0;
                                self.list_drag = None;
                                self.phase = Phase::StratList { unit: u, from, list };
                            }
                            Some("道具") => {
                                let list = self.tool_list();
                                self.list_top = 0;
                                self.list_sel = 0;
                                self.list_drag = None;
                                self.phase = Phase::ToolList { unit: u, from, list };
                            }
                            Some("待机") => {
                                self.units[u].acted = true;
                                self.phase = Phase::PlayerIdle;
                                self.after_player_action();
                                return true;
                            }
                            _ => {}
                        }
                    }
                }
            }
            Phase::StratList { unit, from, list } => {
                let tap_any = tapped.is_some() || inp.click || inp.tap || inp.pressed & key::DECIDE != 0;
                match self.step_popup_list(list.len(), inp, tap_any, cancel) {
                    PopupPick::Close => self.phase = Phase::Menu { unit, from },
                    PopupPick::Row(k) => {
                        if let Some(&sid) = list.get(k) {
                            let need = self.strat_mp(unit, sid);
                            if let Some(why) = self.strat_block(unit, sid) {
                                // 原版 FUN_00422439 → FUN_00431c4c(2)
                                self.message = Some((why, 60));
                            } else if self.units[unit].mp >= need {
                                let cells = self.strat_cells(unit, sid);
                                self.strat_aim = None;
                                self.phase = Phase::StratTarget { unit, from, sid, cells };
                            } else {
                                self.message = Some(("MP不足".into(), 40));
                            }
                        }
                    }
                    PopupPick::None => {}
                }
            }
            Phase::ToolList { unit, from, list } => {
                let tap_any = tapped.is_some() || inp.click || inp.tap || inp.pressed & key::DECIDE != 0;
                match self.step_popup_list(list.len(), inp, tap_any, cancel) {
                    PopupPick::Close => self.phase = Phase::Menu { unit, from },
                    PopupPick::Row(k) => {
                        if let Some(&inv) = list.get(k) {
                            let (x, y) = (self.units[unit].x, self.units[unit].y);
                            let cells: Vec<(i32, i32)> = [(0, 0), (0, -1), (0, 1), (-1, 0), (1, 0)].iter().map(|(dx, dy)| (x + dx, y + dy)).collect();
                            self.phase = Phase::ToolTarget { unit, from, inv, cells };
                        }
                    }
                    PopupPick::None => {}
                }
            }
            Phase::ToolTarget { unit, from, inv, cells } => {
                if cancel {
                    let list = self.tool_list();
                    self.clamp_popup_list(list.len());
                    self.phase = Phase::ToolList { unit, from, list };
                } else if let Some(c) = tapped {
                    if !cells.contains(&c) {
                        self.message = Some(("不在范围之内".into(), 40));
                    } else if let Some(t) = self.at(c.0, c.1) {
                        if self.units[t].side.hostile(Side::Player) {
                            self.message = Some(("只能对我方部队使用".into(), 40));
                        } else if !self.tool_ok(inv, t) {
                            self.message = Some(("没有目标".into(), 40));
                        } else if let Some(why) = self.tool_refusal(inv, t) {
                            self.message = Some((why, 60));
                        } else {
                            self.units[unit].dir = 0;
                            self.units[unit].pose = Some(6);
                            self.tool_pic = None;
                            self.phase = Phase::ToolUse { unit, target: t, inv, t: 0 };
                        }
                    } else {
                        self.message = Some(("没有目标".into(), 40));
                    }
                }
            }
            Phase::StratTarget { unit, from, sid, cells } => {
                if cancel {
                    let list = self.known_strategies(unit);
                    self.clamp_popup_list(list.len());
                    self.phase = Phase::StratList { unit, from, list };
                } else if let Some(c) = tapped {
                    // 范围策略先在按下的格显示效果范围，再次按同一格则施放（鼠标悬停即显示）
                    // 原版 FUN_0045731d + FUN_00422aba：主目标格必须有目标阵营部队（射程 11 除外）
                    let wide = self.strat_area_cells(unit, sid, c).len() > 1;
                    let err = if cells.contains(&c) { self.strat_aim_error(unit, sid, c) } else { Some("不在范围之内") };
                    if let Some(msg) = err {
                        self.message = Some((msg.into(), 40));
                        self.strat_aim = None;
                    } else if wide && self.strat_aim != Some(c) && !inp.hover {
                        self.strat_aim = Some(c);
                    } else {
                        self.strat_aim = None;
                        self.phase = Phase::Cast { unit, sid, cell: c, t: 0 };
                    }
                } else if inp.hover {
                    // 鼠标：仅在悬停在可成为目标的部队上时显示效果范围（原版 FUN_00456189）
                    self.strat_aim = inp
                        .mouse
                        .map(|(mx, my)| self.cell_at_screen(mx, my))
                        .filter(|c| cells.contains(c) && self.strat_can_aim(unit, sid, *c));
                }
            }
            Phase::Cast { unit, sid, cell, t } => {
                if self.cast_step(unit, sid, cell, t) {
                    self.units[unit].acted = true;
                    self.phase = Phase::PlayerIdle;
                    self.after_player_action();
                    return true;
                }
                self.phase = Phase::Cast { unit, sid, cell, t: t + 1 };
            }
            Phase::Targeting { unit, from, cells } => {
                if cancel {
                    self.phase = Phase::Menu { unit, from };
                } else if let Some(c) = tapped {
                    if !cells.contains(&c) {
                        self.message = Some(("不在范围之内".into(), 40));
                    } else if let Some(t) = self.at(c.0, c.1) {
                        if self.units[t].side.hostile(Side::Player) {
                            self.phase = Phase::Attack { unit, target: t, t: 0 };
                        } else {
                            self.message = Some(("不能攻击我军部队".into(), 40));
                        }
                    } else {
                        self.message = Some(("没有目标".into(), 40));
                    }
                }
            }
            Phase::ToolUse { unit, target, inv, t } => {
                // 原版单位 ×1.5：举起 5（8 tick）→ SE41，头顶 10（15 tick），渗入 16（24 tick）
                if t == 8 {
                    self.sounds.push("SE41.WAV".into());
                    self.units[unit].pose = None;
                    self.units[unit].motion = Some((1, self.anim_tick));
                }
                if t == 23 {
                    self.units[unit].motion = None;
                }
                if t == 47 && self.inventory.get(inv).is_some_and(|&(it, _)| self.items.get(it as usize * 25 + 17) == Some(&0x4C)) {
                    self.inventory.remove(inv);
                    self.tool_pic = None;
                    self.phase = Phase::Promote { unit, target, t: 0 };
                    return false;
                }
                if t == 47 {
                    let before = (self.units[target].hp, self.units[target].mp, self.units[target].off.exp.min(100) as i32, self.units[target].off.level);
                    let msg = self.use_tool(inv, target);
                    let un = &self.units[target];
                    let ex_to = if un.off.level > before.3 || un.off.exp == 0xFF { 100 } else { un.off.exp as i32 };
                    if (un.hp, un.mp, ex_to) != (before.0, before.1, before.2) {
                        self.dmg_win = Some(self.make_dmg_win(target, (before.0, un.hp), (before.1, un.mp), (before.2, ex_to)));
                    } else {
                        let (tx, ty) = (un.x, un.y);
                        self.popup = Some((tx * CELL + 4 - self.cam.0, ty * CELL - 8 - self.cam.1, msg, 30));
                    }
                }
                if t > 47 {
                    if self.fx_req.is_some() {
                        return false;
                    }
                    if let Some(mut f) = self.fx.take() {
                        if f.sound_now() {
                            self.sounds.push(format!("SE_M_{:02}.WAV", f.sound));
                        }
                        if !f.advance() {
                            self.fx = Some(f);
                            return false;
                        }
                    }
                }
                if t >= 47 + 40 {
                    self.dmg_win = None;
                    if self.run_levelup() {
                        return false;
                    }
                    self.tool_pic = None;
                    self.units[unit].acted = true;
                    self.phase = Phase::PlayerIdle;
                    self.after_player_action();
                    return true;
                }
                self.phase = Phase::ToolUse { unit, target, inv, t: t + 1 };
            }
            Phase::Promote { unit, target, t } => {
                if self.promote_step(target, t) {
                    self.units[unit].acted = true;
                    self.phase = Phase::PlayerIdle;
                    self.after_player_action();
                    return true;
                }
                // 等待新兵种图像
                if t != PROMO_SWAP || self.units[target].spc.is_some() {
                    self.phase = Phase::Promote { unit, target, t: t + 1 };
                }
            }
            Phase::Attack { unit, target, t } => {
                if self.attack_step(unit, target, t) {
                    self.units[unit].acted = true;
                    self.phase = Phase::PlayerIdle;
                    self.after_player_action();
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    /// 可使用的消耗品（持有品编号，同类仅一个）
    pub fn tool_list(&self) -> Vec<usize> {
        let mut seen = Vec::new();
        let mut out = Vec::new();
        for (i, &(it, _)) in self.inventory.iter().enumerate() {
            let t = self.items.get(it as usize * 25 + 17).copied().unwrap_or(0);
            if t >= 0x3F && !seen.contains(&it) {
                seen.push(it);
                out.push(i);
            }
        }
        out
    }

    /// 不能使用俘虏·经验果实的原因（原版 FUN_0041ea39 种类 0x4b·0x4c）
    pub(crate) fn tool_refusal(&self, inv: usize, t: usize) -> Option<String> {
        let &(it, _) = self.inventory.get(inv)?;
        let ty = self.items.get(it as usize * 25 + 17).copied()?;
        let o = &self.units[t].off;
        match ty {
            0x46..=0x4A if self.merit_mode => Some("功勋模式下能力果实无法提升能力（可出售）。".into()),
            0x4B => {
                if (o.person >= 0x1A && !o.trainer_exp) || o.level >= 50 {
                    Some("等级已无法再提升。".into())
                } else {
                    None
                }
            }
            0x4C => {
                if o.job >= 0x27 {
                    Some("该部队无法晋升职业。".into())
                } else if o.job % 3 == 2 {
                    Some("职业已无法再晋升。".into())
                } else if (o.level as u32) < (o.job as u32 % 3 + 1) * 15 {
                    Some(format!("下一职业需要等级 {} 以上。", (o.job as u32 % 3 + 1) * 15))
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// 俘虏晋升一步（原版 FUN_0041fa2b，单位 ×1.5）：最大 HP·MP +当前兵种宽×2 后填满，旋转 → SE33 变亮 16 单位 →
    /// 兵种 +1 → SE12 变暗 16 单位 → "%s%s %s%s 职业晋升了！" + 新兵种中初次可学且等级达标的策略。结束时 true
    fn promote_step(&mut self, target: usize, t: u32) -> bool {
        match t {
            0 => {
                let (jobs, items, tick) = (self.jobs.clone(), self.items.clone(), self.anim_tick);
                let merit = self.merit_mode;
                let un = &mut self.units[target];
                if !merit {
                    un.off.promote_gain(&jobs);
                }
                un.max_hp = un.off.hp_max(&items) as i32;
                un.hp = un.max_hp;
                un.mp = un.off.mp_max(&items) as i32;
                un.pose = None;
                un.motion = Some((11, tick));
            }
            PROMO_SPIN => {
                self.units[target].motion = None;
                self.sounds.push("SE33.WAV".into());
            }
            _ if t == PROMO_SWAP - 1 => {
                let merit = self.merit_mode;
                let jobs = self.jobs.clone();
                let items = self.items.clone();
                let un = &mut self.units[target];
                un.off.job += 1;
                if merit {
                    un.off.recalc_full(&jobs);
                    un.max_hp = un.off.hp_max(&items) as i32;
                    un.hp = un.max_hp;
                    un.mp = un.off.mp_max(&items) as i32;
                }
                un.job = un.off.job;
                un.sprite_idx = sprite_index(un.person, un.job, un.side);
                (un.sprite, un.atk, un.spc) = (None, None, None);
            }
            PROMO_SWAP if self.units[target].spc.is_some() => self.sounds.push("SE12.WAV".into()),
            PROMO_END => {
                let un = &self.units[target];
                let name: String = self.names.get(un.person).map_or("", |s| s.as_str()).chars().filter(|c| !c.is_ascii_digit()).collect();
                let job = self.job_names.get(un.job as usize).cloned().unwrap_or_default();
                let mut msgs = VecDeque::new();
                msgs.push_back(format!("{name}转职为{job}！"));
                for st in self.strategies.iter() {
                    let at = |j: u8| st.learn.get(j as usize).copied().unwrap_or(0);
                    if at(un.job - 1) == 0 && at(un.job) != 0 && at(un.job) <= un.off.level {
                        msgs.push_back(format!("学会了策略「{}」！", st.name));
                    }
                }
                self.cast_log.push(format!("@转职 {} → 兵种 {} HP {}", un.person, un.job, un.max_hp));
                // 跳过旋转·SE11
                self.lvup = Some(LvUp { u: target, msgs, t: 28 });
            }
            _ => {}
        }
        t >= PROMO_END && !self.run_levelup()
    }

    /// 使用消耗品（原版物品种类 0x3f HP，0x40 MP，0x41~0x45 状态治疗，0x46~0x4a 能力果实，0x4b 经验，0x4c 俘虏 = promote_step）
    /// 道具能否用于该部队（原版 FUN_0041ea39：药仅在该状态时）
    fn tool_ok(&self, inv: usize, t: usize) -> bool {
        let Some(&(it, _)) = self.inventory.get(inv) else { return false };
        let ty = self.items.get(it as usize * 25 + 17).copied().unwrap_or(0);
        let st = self.units[t].status;
        match ty {
            0x41 => st & status::CONFUSE != 0,
            0x42 => st & status::POISON != 0,
            0x43 => st & status::PARALYZE != 0,
            0x44 => st & status::SEAL != 0,
            0x45 => st != 0,
            _ => true,
        }
    }

    pub(crate) fn use_tool(&mut self, inv: usize, t: usize) -> String {
        let Some(&(it, _)) = self.inventory.get(inv) else { return String::new() };
        if self.merit_mode && (0x46..=0x4A).contains(&self.items.get(it as usize * 25 + 17).copied().unwrap_or(0)) {
            return "功勋模式下能力果实无法提升能力（可出售）".into();
        }
        self.inventory.remove(inv);
        let rec = |i: usize| self.items.get(it as usize * 25 + i).copied().unwrap_or(0);
        let (ty, v) = (rec(17), rec(21) as i32);
        let jobs = self.jobs.clone();
        let items = self.items.clone();
        let merit = self.merit_mode;
        let mid = (self.units[t].x * CELL + CELL / 2, self.units[t].y * CELL + CELL / 2);
        let un = &mut self.units[t];
        match ty {
            0x3F => {
                let h = if v == 0xFF { un.max_hp } else { v }.min(un.max_hp - un.hp).max(0);
                un.hp += h;
                format!("+{h}")
            }
            0x40 => {
                let m = v.min(un.off.mp_max(&items) as i32 - un.mp).max(0);
                un.mp += m;
                format!("MP+{m}")
            }
            0x41 => {
                un.status &= !status::CONFUSE;
                self.fx_req = Some((44, vec![mid]));
                "解除混乱".into()
            }
            0x42 => {
                un.status &= !status::POISON;
                self.fx_req = Some((44, vec![mid]));
                "解毒".into()
            }
            0x43 => {
                un.status &= !status::PARALYZE;
                self.fx_req = Some((44, vec![mid]));
                "解除束缚".into()
            }
            0x44 => {
                un.status &= !status::SEAL;
                self.fx_req = Some((44, vec![mid]));
                "解除封策".into()
            }
            0x45 => {
                un.status = 0;
                self.fx_req = Some((44, vec![mid]));
                "全部恢复".into()
            }
            0x46..=0x4A => {
                // 原版 FUN_0041f5d0：武力·智力·统率·敏捷·运果实提高基础值（+0x21..，上限 50 = 显示 100）加 v/2（+1 = 显示 +2）以提升成长等级，
                // 实际能力值（+0x15..，上限 255）也加 v/2（+1），并给予该能力临时提升 buff（FUN_00441aef）和 MEFF 34..37 演出
                let k = [0usize, 2, 1, 3, 4][(ty - 0x46) as usize];
                let add = (v / 2).max(1);
                un.off.stats[k] = (un.off.stats[k] + add as u16).min(255);
                un.off.base[k] = (un.off.base[k].saturating_add(add as u8)).min(50);
                un.state[k] = match un.state[k] {
                    0..=2 => 3,
                    _ => 6,
                };
                self.fx_req = Some((Self::stat_fx_id(k as u8, true), vec![mid]));
                let names = ["武力", "统率力", "智力", "敏捷性", "运气"];
                format!("{}+{v}", names[k])
            }
            0x4B => {
                // 原版 FUN_0041f929：经验果实经验+100（升级）同时将 HP·MP 也全部恢复到最大值
                let ups = un.off.gain_exp_with_merit(&jobs, v as u32, merit);
                un.max_hp = un.off.hp_max(&items) as i32;
                un.hp = un.max_hp;
                un.mp = un.off.mp_max(&items) as i32;
                if ups > 0 {
                    let lv = un.off.level as i32;
                    self.levelups.push_back((t, lv));
                }
                format!("经验+{v}")
            }
            _ => String::new(),
        }
    }

    /// 行动菜单项（名称，可使用）
    fn menu_items(&self, u: usize) -> Vec<(&'static str, bool)> {
        let (x, y) = (self.units[u].x, self.units[u].y);
        // 原版指令窗（对话框 279）：攻击·策略·道具·待机·取消 — 不可用则置灰
        vec![
            ("攻击", !self.targets_from(u, (x, y)).is_empty()),
            ("策略", !self.known_strategies(u).is_empty()),
            ("道具", self.units[u].side == Side::Player && !self.tool_list().is_empty()),
            ("待机", true),
            ("取消", true),
        ]
    }

    /// 策略·道具列表窗（x, y, 宽, 高）— 一屏最多显示 12 行，超出则滚动
    fn strat_box(&self, n: usize) -> (i32, i32, i32, i32) {
        let vis = n.clamp(1, LIST_VIS) as i32;
        let h = 32 + vis * LIST_ROW_H + 10;
        ((self.view.0 - 300) / 2, ((self.view.1 - 32 - h) / 2).max(TOP_BAR + 6), 300, h)
    }

    fn clamp_popup_list(&mut self, n: usize) {
        self.list_drag = None;
        if n == 0 {
            self.list_top = 0;
            self.list_sel = 0;
            return;
        }
        self.list_sel = self.list_sel.min(n - 1);
        let max_top = n.saturating_sub(LIST_VIS);
        self.list_top = self.list_top.min(max_top);
        if self.list_sel < self.list_top {
            self.list_top = self.list_sel;
        } else if self.list_sel >= self.list_top + LIST_VIS {
            self.list_top = self.list_sel + 1 - LIST_VIS;
        }
    }

    fn strat_available(&self, unit: usize, sid: u8) -> bool {
        self.strat(sid).is_some() && self.units[unit].mp >= self.strat_mp(unit, sid)
            && self.strat_block(unit, sid).is_none()
    }

    /// 处理策略·道具列表输入（支持拖动滚动·▲/▼ 按钮·滚动条轨道·鼠标滚轮·方向键）
    fn step_popup_list(&mut self, n: usize, inp: &Input, tap_any: bool, cancel: bool) -> PopupPick {
        if inp.cancel {
            self.list_drag = None;
            return PopupPick::None;
        }
        if cancel {
            self.list_drag = None;
            return PopupPick::Close;
        }
        if n == 0 {
            return if tap_any && !inp.click { PopupPick::Close } else { PopupPick::None };
        }
        let max_top = n.saturating_sub(LIST_VIS);
        self.list_sel = self.list_sel.min(n - 1);
        self.list_top = self.list_top.min(max_top);
        let (bx, by, w, h) = self.strat_box(n);
        let row_y0 = by + 30;
        let row_y1 = row_y0 + n.min(LIST_VIS) as i32 * LIST_ROW_H;
        let keys = inp.pressed & (key::DOWN | key::UP | key::PAGEUP | key::PAGEDOWN) != 0;
        if inp.pressed & key::DOWN != 0 {
            self.list_sel = (self.list_sel + 1) % n;
        }
        if inp.pressed & key::UP != 0 {
            self.list_sel = (self.list_sel + n - 1) % n;
        }
        if inp.pressed & key::PAGEDOWN != 0 {
            self.list_sel = (self.list_sel + LIST_VIS).min(n - 1);
        }
        if inp.pressed & key::PAGEUP != 0 {
            self.list_sel = self.list_sel.saturating_sub(LIST_VIS);
        }
        if keys {
            if self.list_sel < self.list_top {
                self.list_top = self.list_sel;
            }
            if self.list_sel >= self.list_top + LIST_VIS {
                self.list_top = self.list_sel + 1 - LIST_VIS;
            }
        }
        if self.list_drag.is_none() && !tap_any {
            if let Some((mx, my)) = super::ui::hover_selection(inp) {
                let rpad = if n > LIST_VIS { 30 } else { 12 };
                if mx >= bx && mx < bx + w - rpad && my >= row_y0 && my < row_y1 {
                    let k = self.list_top + ((my - row_y0) / LIST_ROW_H) as usize;
                    let valid = match &self.phase {
                        Phase::StratList { unit, list, .. } => self.strat_available(*unit, list[k]),
                        _ => true,
                    };
                    if valid {
                        self.list_sel = k;
                    }
                }
            }
        }
        if let Some(drag) = self.list_drag.take() {
            let ListDrag { start_y: sy, start_top: stop, moved, row: k, legacy_decide } = drag;
            match inp.mouse {
                Some((_, my)) if inp.held & (key::DECIDE | key::DRAG) != 0 => {
                    if k == usize::MAX && n > LIST_VIS {
                        // 直接拖动滚动条滑块
                        let th = (row_y1 - row_y0 - 40).max(1);
                        let pos = (my - (row_y0 + 20)).clamp(0, th);
                        self.list_top = ((pos as usize * max_top) / th as usize).min(max_top);
                        self.list_sel = self.list_sel.clamp(self.list_top, (self.list_top + LIST_VIS - 1).min(n - 1));
                        self.list_drag = Some(ListDrag { moved: true, ..drag });
                        return PopupPick::None;
                    }
                    let moved = moved || (n > LIST_VIS && (my - sy).abs() >= LIST_ROW_H / 2);
                    if moved && n > LIST_VIS {
                        let t = stop as i32 - (my - sy) / LIST_ROW_H;
                        self.list_top = t.clamp(0, max_top as i32) as usize;
                        self.list_sel = self.list_sel.clamp(self.list_top, (self.list_top + LIST_VIS - 1).min(n - 1));
                    } else if legacy_decide && n <= LIST_VIS && my >= row_y0 && my < row_y1 {
                        let cur_k = self.list_top + ((my - row_y0) / LIST_ROW_H) as usize;
                        if cur_k < n {
                            self.list_sel = cur_k;
                            self.list_drag = Some(ListDrag { row: cur_k, ..drag });
                            return PopupPick::None;
                        }
                    }
                    self.list_drag = Some(ListDrag { moved, ..drag });
                    return PopupPick::None;
                }
                _ => {
                    if !moved && (inp.tap || legacy_decide) {
                        let pick_k = inp
                            .mouse
                            .and_then(|(mx, my)| {
                                let right_limit = if n > LIST_VIS { bx + w - 28 } else { bx + w };
                                (mx >= bx && mx < right_limit && my >= row_y0 && my < row_y1)
                                    .then(|| self.list_top + ((my - row_y0) / LIST_ROW_H) as usize)
                            })
                            .unwrap_or(usize::MAX);
                        if pick_k < n && (legacy_decide || pick_k == k) {
                            self.list_sel = pick_k;
                            return PopupPick::Row(pick_k);
                        }
                    }
                    return PopupPick::None;
                }
            }
        }
        if tap_any {
            if let Some((mx, my)) = inp.mouse {
                if inp.click || inp.tap {
                    if mx < bx || mx >= bx + w || my < by || my >= by + h {
                        return if inp.tap { PopupPick::Close } else { PopupPick::None };
                    }
                    if n > LIST_VIS && mx >= bx + w - 28 {
                        if my < row_y0 + 20 {
                            self.list_top = self.list_top.saturating_sub(LIST_VIS / 2);
                            self.list_sel = self.list_top;
                        } else if my >= row_y1 - 20 {
                            self.list_top = (self.list_top + LIST_VIS / 2).min(max_top);
                            self.list_sel = (self.list_top + LIST_VIS - 1).min(n - 1);
                        } else {
                            let th = (row_y1 - row_y0 - 40).max(1);
                            let pos = (my - (row_y0 + 20)).clamp(0, th);
                            self.list_top = ((pos as usize * max_top) / th as usize).min(max_top);
                            self.list_sel = self.list_sel.clamp(self.list_top, (self.list_top + LIST_VIS - 1).min(n - 1));
                            if inp.click {
                                self.list_drag = Some(ListDrag {
                                    start_y: my, start_top: self.list_top, moved: true,
                                    row: usize::MAX, legacy_decide: false,
                                });
                            }
                        }
                        return PopupPick::None;
                    }
                    if my >= row_y0 && my < row_y1 {
                        let k = self.list_top + ((my - row_y0) / LIST_ROW_H) as usize;
                        if k < n {
                            self.list_sel = k;
                            if inp.tap { return PopupPick::Row(k); }
                            // 松手时确定（期间上下拖动则滚动，防止误点进入目标选择窗）
                            self.list_drag = Some(ListDrag {
                                start_y: my, start_top: self.list_top, moved: false,
                                row: k, legacy_decide: inp.held & key::DECIDE != 0,
                            });
                        }
                    }
                    return PopupPick::None;
                }
                // 鼠标光标存在时按键盘 Enter·Space 则确定当前高亮行
                return PopupPick::Row(self.list_sel);
            }
            return PopupPick::Row(self.list_sel);
        }
        PopupPick::None
    }

    fn menu_hit((bx, by): (i32, i32), n: usize, (mx, my): (i32, i32)) -> Option<usize> {
        if mx >= bx && mx < bx + 120 && my >= by && my < by + n as i32 * 30 + 4 {
            let k = ((my - by - 2).max(0) / 30) as usize;
            return (k < n).then_some(k);
        }
        None
    }

    /// 行动指令窗坐标：即使部队在画面最下·最右，整个窗（5 行=154px）也不被截断，且绝不与部队·信息窗重叠
    fn menu_pos(&self, u: usize) -> (i32, i32) {
        let (vw, vh) = self.view;
        let (sx, sy) = (self.units[u].x * CELL - self.cam.0, self.units[u].y * CELL - self.cam.1);
        let h = self.menu_items(u).len() as i32 * 30 + 4;
        let bx = if sx + 56 + 120 <= vw - 4 { sx + 56 } else { (sx - 128).max(4) };
        let deploy_left = if self.deploy_slots.is_empty() { vw } else { vw - 232 };
        let (min_y, max_y) = if bx < deploy_left {
            // 部队在下半部时信息窗移到上部，在上半部时信息窗放在下部（底边留出信息窗 96px）
            if sy >= vh / 2 {
                (TOP_BAR + 104, vh - h - 6)
            } else {
                (TOP_BAR + 4, vh - 100 - h)
            }
        } else {
            (TOP_BAR + 4, vh - h - 6)
        };
        let by = (sy - 8).clamp(min_y, max_y);
        (bx, by)
    }

    /// 部队信息窗(404×96) 自动避让布置：放在绝不与指令窗·策略/道具窗·移动/攻击/策略可选格重叠的位置，弹窗期间隐藏
    fn unit_box_pos(&self, u: usize) -> Option<(i32, i32)> {
        let un = self.units.get(u)?;
        let (vw, vh) = self.view;
        let bottom = vh - 96;
        let deploy_left = if self.deploy_slots.is_empty() { vw } else { vw - 232 };
        let (sx, sy) = (un.x * CELL - self.cam.0, un.y * CELL - self.cam.1);
        match &self.phase {
            // 策略·道具列表及系统菜单·移动演出期间不显示信息窗以免与弹窗/部队重叠
            Phase::StratList { .. } | Phase::ToolList { .. } | Phase::Sys { .. } | Phase::Moving { .. } => None,
            Phase::Menu { unit, .. } => {
                let usy = self.units[*unit].y * CELL - self.cam.1;
                Some(if usy >= vh / 2 { (0, TOP_BAR + 4) } else { (0, bottom) })
            }
            Phase::Deploy => {
                let slot_hits = |by: i32| -> usize {
                    let u_hit = usize::from(sx < deploy_left && sy + CELL > by - 4 && sy < by + 100);
                    let s_hit = self
                        .deploy_slots
                        .iter()
                        .filter(|s| {
                            let (tx, ty) = (s.x * CELL - self.cam.0, s.y * CELL - self.cam.1);
                            tx + CELL > -4 && tx < deploy_left && ty + CELL > by - 4 && ty < by + 100
                        })
                        .count();
                    u_hit * 100 + s_hit
                };
                Some(if slot_hits(bottom) == 0 || slot_hits(bottom) <= slot_hits(TOP_BAR + 4) {
                    (0, bottom)
                } else {
                    (0, TOP_BAR + 4)
                })
            }
            Phase::Selected { cells, .. }
            | Phase::Peek { cells, .. }
            | Phase::Targeting { cells, .. }
            | Phase::StratTarget { cells, .. }
            | Phase::ToolTarget { cells, .. } => {
                let mut guard: Vec<(i32, i32)> = Vec::with_capacity(cells.len() + 20);
                guard.push((un.x, un.y));
                if self.hover_cell.is_none() {
                    guard.push(self.cursor);
                }
                guard.extend(cells.iter().copied());
                if matches!(self.phase, Phase::Selected { .. } | Phase::Peek { .. }) {
                    guard.extend(self.attack_cells(u, (un.x, un.y)));
                }
                if let (Phase::StratTarget { unit, sid, .. }, Some(aim)) = (&self.phase, self.strat_aim) {
                    guard.extend(self.strat_area_cells(*unit, *sid, aim));
                }
                let mm = self.minimap_rect();
                let hits = |bx: i32, by: i32| -> bool {
                    if let Some((mx, my, mw, mh)) = mm {
                        if bx + 404 > mx - 4 && mx + mw > bx - 4 && by + 96 > my - 4 && my + mh > by - 4 {
                            return true;
                        }
                    }
                    guard.iter().any(|&(gx, gy)| {
                        let (tx, ty) = (gx * CELL - self.cam.0, gy * CELL - self.cam.1);
                        tx + CELL > bx - 4 && tx < bx + 408 && ty + CELL > by - 4 && ty < by + 100
                    })
                };
                for (bx, by) in [(0, bottom), (0, TOP_BAR + 4), (vw - 404, bottom), (vw - 404, TOP_BAR + 4)] {
                    if !hits(bx, by) {
                        return Some((bx, by));
                    }
                }
                if matches!(self.phase, Phase::Peek { .. }) {
                    Some(if sy >= vh / 2 { (0, TOP_BAR + 4) } else { (0, bottom) })
                } else {
                    // 广域射程覆盖画面四角可选格时，选格期间清空信息窗以露出所有格
                    None
                }
            }
            _ => Some(if sx < deploy_left && sy + CELL > vh - 100 { (0, TOP_BAR + 4) } else { (0, bottom) }),
        }
    }

    /// 攻击演出（原版 FUN_00405aa4 + FUN_00404849 + FUN_004044e6 + FUN_00405be9）。结束时 true
    pub fn attack_step(&mut self, a: usize, d: usize, t: u32) -> bool {
        if t == 0 {
            self.resolve(a, d);
            self.strike_t = 0;
            self.killed_by = None;
            self.chained = false;
            self.pending_flush = None;
            self.dmg_nums.clear();
            self.atk_exp = (self.units[a].side == Side::Player).then(|| (a, self.units[a].off.exp, self.units[a].off.level));
        }
        if let Phase::Attack { t: tt, .. } = &mut self.phase {
            *tt += 1;
        }
        if self.step_bean_anim() {
            return false;
        }
        // 依次进行范围物理攻击（蛇矛·重炮车等）的每目标伤害窗·豆袋及攻击者经验窗队列
        if self.strike_t == 0 {
            if self.dmg_win.is_some() {
                if self.dmg_win.as_ref().is_some_and(|w| w.t < 40) {
                    return false;
                }
                let bean_after = self.dmg_win.as_mut().and_then(|w| w.after_bean.take());
                self.dmg_win = None;
                if let Some(bean) = bean_after {
                    self.bean_queue.push_back(bean);
                    let _ = self.step_bean_anim();
                    return false;
                }
            }
            if let Some(next_w) = self.dmg_queue.pop_front() {
                let (wx, wy) = (self.units[next_w.u].x, self.units[next_w.u].y);
                if wx * CELL < self.cam.0 + 48 || wx * CELL > self.cam.0 + 544 || wy * CELL < self.cam.1 + TOP_BAR + 24 || wy * CELL > self.cam.1 + 384 {
                    self.focus(wx, wy);
                }
                self.dmg_win = Some(next_w);
                return false;
            }
            if let Some(fx_u) = self.pending_flush.take() {
                self.flush_exp(fx_u);
                if let Some(next_w) = self.dmg_queue.pop_front() {
                    self.dmg_win = Some(next_w);
                    return false;
                }
            }
        }
        if let Some(strike) = self.strikes.front().cloned() {
            let x = strike.attacker;
            let Some(first) = strike.targets.first() else {
                self.strikes.pop_front();
                return false;
            };
            let y0 = first.target;
            let crit = strike.crit;
            let multi = strike.targets.len() > 1;
            // 会心攻击呐喊（原版 FUN_00405aa4 → FUN_0040c4b2）：打击前以 25 % 概率说台词（即使未命中，会心判定为真也发动）
            if self.strike_t == 0 && crit && !self.shout_checked {
                self.shout_checked = true;
                if self.rand(100) < 25 {
                    self.shout = Some(self.units[x].person);
                    return false;
                }
            }
            // 原版单位 8（12 tick）：会心则蓄力 6 单位（9 tick，SE33），弓·弓骑兵（组 2·4）之后停顿 8 单位（12 tick）
            if self.strike_t == 12 {
                if crit && !self.charged {
                    self.charged = true;
                    self.charge = Some(0);
                    self.sounds.push("SE33.WAV".into());
                    let m = format!("@会心 {}", self.units[x].person);
                    self.cast_log.push(m);
                }
                if let Some(c) = self.charge {
                    if c < 9 {
                        self.charge = Some(c + 1);
                        return false;
                    }
                    self.charge = None;
                }
                if matches!(self.group(x), 2 | 4) && self.bow_hold < 12 {
                    self.bow_hold += 1;
                    return false;
                }
            }
            let st = self.strike_t;
            self.strike_t += 1;
            if st == 0 {
                self.charged = false;
                self.charge = None;
                self.bow_hold = 0;
                self.dmg_nums.clear();
                let (ux, uy, vx, vy) = (self.units[x].x, self.units[x].y, self.units[y0].x, self.units[y0].y);
                self.units[x].dir = if (vx - ux).abs() > (vy - uy).abs() { if vx < ux { 2 } else { 3 } } else if vy < uy { 1 } else { 0 };
                self.units[x].pose = Some(6);
                // 受击方看向攻击者（原版 FUN_004379c9 / FUN_004040e5，结束后还原）
                self.def_dirs.clear();
                let face_atk = match self.units[x].dir {
                    0 => 1,
                    1 => 0,
                    2 => 3,
                    _ => 2,
                };
                for hit in &strike.targets {
                    let yt = hit.target;
                    self.def_dirs.push((yt, self.units[yt].dir));
                    self.units[yt].dir = face_atk;
                }
                let tids: Vec<String> = strike.targets.iter().map(|h| self.units[h.target].person.to_string()).collect();
                let m = format!("@攻击 {}→{}", self.units[x].person, tids.join(","));
                self.cast_log.push(m);
            }
            // 原版 FUN_00404849 时间表（单位 1/20 秒 = 1.5 tick）：攻击者每次齐射打击仅挥砍一次
            if st == 3 {
                let g = self.group(x);
                let se = if matches!(g, 0 | 1 | 7 | 9 | 10 | 14 | 15 | 18) { 0x22 } else if matches!(g, 2 | 4) { 0x25 } else { 0x20 };
                self.sounds.push(format!("SE{se:02}.WAV"));
            }
            // 主目标 st=20 受击·st=26 显示数字（原版单位 13·17），周围目标接着每 4 tick 间隔受击·显示数字（原版 FUN_004044e6）
            for (k, hit) in strike.targets.iter().enumerate() {
                let hit_st = 20 + (k as u32) * 4;
                let num_st = if k == 0 { 26 } else { hit_st + 3 };
                let y = hit.target;
                let is_crit = crit && k == 0;
                if st == hit_st {
                    let (vx, vy) = (self.units[y].x, self.units[y].y);
                    let before = (
                        self.units[y].hp,
                        self.units[y].mp,
                        self.units[y].off.exp as i32,
                        self.units[y].off.gear_exp[1].min(100) as i32,
                    );
                    let mut hp_after_hit = self.units[y].hp;
                    let mut bean_after = None;
                    // 装备经验（原版 FUN_00406163 → FUN_00405fcc / FUN_00405be9）：
                    // 攻击者武器在整个打击中仅结算一次最大值，受击方防具按目标立即结算
                    let (lx, ly) = (self.units[x].level, self.units[y].level);
                    if self.weapon_stat(x) == Some(0) {
                        let wk = if hit.dmg.is_none() { 1 } else if ly < lx { 2 } else { 3 };
                        match self.strike_wexp.iter_mut().find(|r| r.0 == x) {
                            Some(r) => r.1 = r.1.max(wk),
                            None => self.strike_wexp.push((x, wk)),
                        }
                    }
                    let alv0 = self.units[y].off.armor.map(|a| a.1);
                    self.gear_exp(y, 1, if hit.dmg.is_none() { 1 } else if lx < ly { 3 } else { 4 });
                    // 受击音效（原版 FUN_004044e6：无实际伤害 30，受击 35，会心则 +1）
                    let dealt = hit.dmg.unwrap_or(0) > 0;
                    self.sounds.push(format!("SE{:02}.WAV", if dealt { 35 } else { 30 } + is_crit as u32));
                    let text = match hit.dmg {
                        None => {
                            self.units[y].pose = Some(2);
                            "未命中".to_string()
                        }
                        Some(v) if hit.mp_dmg => {
                            // 龙鳞铠：以 MP 承受
                            let m = v.min(self.units[y].mp).max(0);
                            self.units[y].mp -= m;
                            hp_after_hit = self.units[y].hp;
                            self.units[y].pose = Some(if m > 0 { 9 } else { 2 });
                            if hit.set_status != 0 && self.units[y].hp > 0 {
                                self.units[y].status |= hit.set_status;
                            }
                            format!("MP-{m}")
                        }
                        Some(v) => {
                            self.units[y].hp -= v;
                            hp_after_hit = self.units[y].hp;
                            self.units[y].pose = Some(if v > 0 { 9 } else { 2 });
                            if v > 0 && self.units[y].hp > 0 {
                                if hit.set_status != 0 {
                                    self.units[y].status |= hit.set_status;
                                }
                                if let Some(bean) = self.trigger_bean(y) {
                                    hp_after_hit = bean.1;
                                    bean_after = Some(bean);
                                }
                            }
                            if hp_after_hit <= 0 {
                                self.killed_by = Some(x);
                            }
                            if is_crit { format!("会心 {v}") } else { format!("{v}") }
                        }
                    };
                    // 经验（原版 FUN_00403afb，即使未命中）：击倒则大值（胜利目标武将则 2 倍），× 装备基础值/10。
                    // 攻击者与反击者都 — 取该部队打击中的最大值，在打击结束后一次结算
                    if self.units[x].side == Side::Player {
                        let killed = hp_after_hit <= 0;
                        let mut e = Self::exp_for(self.units[x].level, self.units[y].level, killed);
                        if killed && self.win_target == Some(self.units[y].person) {
                            e *= 2;
                        }
                        let e = self.units[x].off.gear_base(&self.items.clone()) * e / 10;
                        match self.strike_exp.iter_mut().find(|r| r.0 == x) {
                            Some(r) => r.1 = r.1.max(e),
                            None => self.strike_exp.push((x, e)),
                        }
                    }
                    if hit.dmg.is_some() {
                        let un = &self.units[y];
                        let mut w = self.make_dmg_win(y, (before.0, hp_after_hit.max(0)), (before.1, un.mp), (before.2.min(100), un.off.exp.min(100) as i32));
                        let aex_to = if un.off.armor.map(|a| a.1) > alv0 || un.off.gear_exp[1] == 0xFF { 100 } else { un.off.gear_exp[1].min(100) as i32 };
                        w.aex = (before.3, aex_to);
                        w.after_bean = bean_after;
                        if multi {
                            self.dmg_queue.push_back(w);
                        } else {
                            self.dmg_win = Some(w);
                        }
                    } else if !multi || k == 0 {
                        self.popup = Some((vx * CELL + 8 - self.cam.0, vy * CELL - 8 - self.cam.1, text, 24));
                    }
                }
                if st == num_st {
                    if let Some(v) = hit.dmg.filter(|&v| v > 0) {
                        self.dmg_nums.push((y, v, hit.mp_dmg));
                    }
                }
            }
            let end_swing = 38 + (strike.targets.len().saturating_sub(1) as u32) * 4;
            if st == end_swing {
                for hit in &strike.targets {
                    if self.units[hit.target].hp > 0 {
                        self.units[hit.target].pose = None;
                    }
                }
            }
            let finish_st = if !multi && self.dmg_win.is_some() { 60 } else { end_swing + 3 };
            if st >= finish_st {
                for (u_id, orig_dir) in self.def_dirs.drain(..) {
                    self.units[u_id].dir = orig_dir;
                    if self.units[u_id].pose == Some(2) {
                        self.units[u_id].pose = None;
                    }
                }
                let bean_after = self.dmg_win.as_mut().and_then(|w| w.after_bean.take());
                self.dmg_nums.clear();
                self.dmg_win = None;
                self.units[x].pose = None;
                for hit in &strike.targets {
                    self.units[hit.target].pose = None;
                }
                self.strikes.pop_front();
                self.strike_t = 0;
                self.shout_checked = false;
                self.strikes.retain_mut(|s| {
                    if self.units[s.attacker].hp <= 0 {
                        return false;
                    }
                    s.targets.retain(|h| self.units[h.target].hp > 0);
                    !s.targets.is_empty()
                });
                if let Some(bean) = bean_after {
                    self.bean_queue.push_back(bean);
                }
                // 先处理伤害窗队列·豆袋，再结算攻击者经验·武器经验（原版 FUN_00406851：FUN_00405be9 → FUN_00405fcc）
                let need_flush = self.strikes.front().map(|s| s.attacker) != Some(x);
                if !self.bean_queue.is_empty() || !self.dmg_queue.is_empty() {
                    if need_flush {
                        self.pending_flush = Some(x);
                    }
                    if !self.bean_queue.is_empty() {
                        let _ = self.step_bean_anim();
                    } else if let Some(next_w) = self.dmg_queue.pop_front() {
                        self.dmg_win = Some(next_w);
                    }
                } else if need_flush {
                    self.flush_exp(x);
                    if let Some(next_w) = self.dmg_queue.pop_front() {
                        self.dmg_win = Some(next_w);
                    }
                }
            }
            return false;
        }
        // 升级演出（经验窗后，原版 FUN_00408d42 → FUN_00407758）
        if self.run_levelup() {
            return false;
        }
        // 方天画戟('.'): 击倒主目标后继续攻击射程内其他敌人 — 仅一次（原版 FUN_0043cbeb / FUN_0043fbea）
        if !self.chained && self.units[d].hp <= 0 && self.units[a].hp > 0 && self.sp(a, 0x2E).is_some() {
            let from = (self.units[a].x, self.units[a].y);
            if let Some(n) = self.targets_from(a, from).into_iter().find(|&t| self.units[t].hp > 0) {
                let (nx, ny) = (self.units[n].x, self.units[n].y);
                if nx * CELL < self.cam.0 + 48 || nx * CELL > self.cam.0 + 544 || ny * CELL < self.cam.1 + TOP_BAR + 24 || ny * CELL > self.cam.1 + 384 {
                    self.focus(nx, ny);
                }
                self.killed_by = None;
                self.chained = true;
                self.resolve(a, n);
                self.strike_t = 0;
                return false;
            }
        }
        // 被击倒部队在事件检查后撤退（retreat_fallen）
        true
    }

    /// 一次结算部队 x 累计的经验·武器经验并将窗口加入队列（原版 FUN_00405fcc：FUN_00452964 → FUN_004086c6 / FUN_00408d42）
    fn flush_exp(&mut self, x: usize) {
        let e = self.strike_exp.iter().position(|r| r.0 == x).map(|i| self.strike_exp.remove(i).1).unwrap_or(0);
        let wk = self.strike_wexp.iter().position(|r| r.0 == x).map(|i| self.strike_wexp.remove(i).1).unwrap_or(0);
        if (e == 0 && wk == 0) || self.units[x].hp <= 0 {
            return;
        }
        let (ex0, lv0) = (self.units[x].off.exp, self.units[x].off.level);
        let (wex0, wlv0) = (self.units[x].off.gear_exp[0].min(100) as i32, self.units[x].off.weapon.map(|w| w.1));
        if wk > 0 {
            self.gear_exp(x, 0, wk);
        }
        if e > 0 {
            let m = format!("@经验 {} +{e}", self.units[x].person);
            self.cast_log.push(m);
            let jobs = self.jobs.clone();
            let merit = self.merit_mode && self.units[x].side == Side::Player;
            let ups = self.units[x].off.gain_exp_with_merit(&jobs, e, merit);
            if ups > 0 {
                let lv = self.units[x].off.level as i32;
                self.levelups.push_back((x, lv));
            }
        }
        let o = &self.units[x].off;
        let to = if o.level > lv0 { 100 } else { o.exp.min(100) as i32 };
        let wex_to = if o.weapon.map(|w| w.1) > wlv0 || o.gear_exp[0] == 0xFF { 100 } else { o.gear_exp[0].min(100) as i32 };
        if to != ex0.min(100) as i32 || wex_to != wex0 {
            let un = &self.units[x];
            let mut w = self.make_dmg_win(x, (un.hp, un.hp), (un.mp, un.mp), (ex0.min(100) as i32, to));
            w.wex = (wex0, wex_to);
            self.dmg_queue.push_back(w);
        }
    }

    /// 升级演出一步。进行中则 true
    pub fn run_levelup(&mut self) -> bool {
        if self.lvup.is_none() && self.run_gearup() {
            return true;
        }
        // 原版单位 → 30 tick：旋转 9 张 × 2 单位 = 27 tick，通知（消息速度 1 + 1）× 10 × 0.1 秒 = 60 tick（FUN_0042ec06）
        const SPIN: u32 = 27;
        const SHOW: u32 = 60;
        if self.lvup.is_none() {
            let Some((u, lv)) = self.levelups.pop_front() else { return false };
            // 等级·最大 HP 在此反映（经验窗之前仍是旧等级）
            let items = self.items.clone();
            let un = &mut self.units[u];
            let old_max = un.max_hp;
            un.max_hp = un.off.hp_max(&items) as i32;
            un.hp += un.max_hp - old_max;
            if self.merit_mode && un.side == Side::Player {
                un.hp = un.hp.clamp(1, un.max_hp.max(1));
                un.mp = un.mp.min(un.off.mp_max(&items) as i32);
            }
            un.level = lv;
            let un = &self.units[u];
            let name = self.unit_display_name(un.person);
            // 原版 "%s%s 等级 %u%s 变成了！" / "学会了策略「%s」%s！"
            let mut msgs = VecDeque::new();
            msgs.push_back(format!("{name}升到了 Lv{lv}！"));
            for st in self.strategies.iter() {
                if st.learn.get(un.job as usize).is_some_and(|&l| l as i32 == lv) {
                    msgs.push_back(format!("学会了策略「{}」！", st.name));
                }
            }
            let t = self.anim_tick;
            self.units[u].pose = None;
            self.units[u].motion = Some((11, t));
            self.cast_log.push(format!("@升级 {} → {lv}", self.units[u].person));
            self.lvup = Some(LvUp { u, msgs, t: 0 });
            return true;
        }
        let l = self.lvup.as_mut().unwrap();
        if l.t == SPIN {
            self.sounds.push("SE11.WAV".into());
        }
        if l.t >= SPIN + SHOW {
            l.msgs.pop_front();
            l.t = SPIN;
            if l.msgs.is_empty() {
                // 通知结束后恢复原图像（原版演出后重绘地图时回到普通姿势）
                let u = l.u;
                self.lvup = None;
                if matches!(self.units[u].motion, Some((11, _))) {
                    self.units[u].motion = None;
                }
            }
        }
        true
    }

    /// 装备升级演出一步（原版 FUN_004087df）。进行中则 true。
    /// 武器：旋转（动作 12）→ 挥砍 2 次（动作 7，SE07）→ 胜利姿势（动作 1，SE08）。防具：旋转 → 防御（动作 2）→ 防御 → 胜利姿势。
    /// 然后 SE13 + “武器等级提升！”/“防具等级提升！”通知，中央 256×96 结果窗（物品·Lv，武将“装备中”，能力 +前 -> +后）
    fn run_gearup(&mut self) -> bool {
        if self.gear_anim.is_none() {
            let Some(g) = self.gearups.pop_front() else { return false };
            if !self.units.get(g.u).is_some_and(|u| u.visible) {
                return true;
            }
            self.units[g.u].pose = None;
            // 原版 FUN_0045976f：移动画面到可见该部队
            let (x, y) = (self.units[g.u].x, self.units[g.u].y);
            if x * CELL < self.cam.0 + 48 || x * CELL > self.cam.0 + 544 || y * CELL < self.cam.1 + 48 || y * CELL > self.cam.1 + 384 {
                self.focus(x, y);
            }
            self.gear_anim = Some(g);
        }
        let mut g = self.gear_anim.unwrap();
        let t = g.t;
        let tick = self.anim_tick;
        let set = |b: &mut Self, m: u8| b.units[g.u].motion = Some((m, tick));
        if t == 0 {
            set(self, 12);
        }
        if g.slot == 0 {
            if t == 15 || t == 27 {
                set(self, 7);
                self.sounds.push("SE07.WAV".into());
            }
        } else if t == 15 || t == 30 {
            set(self, 2);
            self.sounds.push("SE08.WAV".into());
        } else if t == 27 {
            self.units[g.u].motion = None;
        }
        if t == g.msg_at() {
            set(self, 1);
            self.sounds.push("SE08.WAV".into());
            self.sounds.push("SE13.WAV".into());
        }
        g.t += 1;
        if g.t >= g.end_at() {
            self.units[g.u].motion = None;
            self.gear_anim = None;
        } else {
            self.gear_anim = Some(g);
        }
        true
    }

    /// 让被击倒但脚本未另行处理的部队撤退（原版：事件 → 默认撤退 FUN_004438a5）。
    /// 返回：所需 tick（0 = 无）
    fn leave_busy(&self) -> bool {
        // 仅在攻击·策略·豆袋演出结束且经过事件检查后
        !self.strikes.is_empty()
            || self.dmg_win.is_some()
            || !self.dmg_queue.is_empty()
            || self.bean_anim.is_some()
            || !self.bean_queue.is_empty()
            || self.attack_target.is_some()
            || matches!(self.phase, Phase::Attack { .. } | Phase::Cast { .. } | Phase::Ai { stage: 2 | 3, .. })
    }

    /// 要说撤退台词的武将（原版 FUN_004438a5：曹操军部队，主要武将 0..0x19 → IMSG 650+人物）。仅一次
    pub fn retire_speaker(&mut self) -> Option<usize> {
        if self.leave_busy() {
            return None;
        }
        let u = self.units.iter().find(|u| u.visible && u.hp <= 0 && u.leave.is_none() && u.side == Side::Player && u.person < 0x1A && !self.retire_said.contains(&u.person) && !self.no_retire_line.contains(&u.person))?;
        let p = u.person;
        self.retire_said.push(p);
        Some(p)
    }

    /// 如原版 FUN_004438a5 一支部队一支：在画面外则移到可见该部队（FUN_00456ef0）SE16 + 闪烁
    pub fn retreat_fallen(&mut self) -> u32 {
        if self.leave_busy() {
            return 0;
        }
        let Some(i) = (0..self.units.len()).find(|&i| self.units[i].visible && self.units[i].hp <= 0 && self.units[i].leave.is_none()) else { return 0 };
        let (x, y) = (self.units[i].x, self.units[i].y);
        if x * CELL < self.cam.0 || x * CELL + CELL > self.cam.0 + self.view.0 || y * CELL < self.cam.1 + TOP_BAR || y * CELL + CELL > self.cam.1 + self.view.1 {
            self.focus(x, y);
        }
        self.start_leave(i, 0)
    }

    /// 是否有被击倒但尚在撤退演出前的部队（期间不跳过回合）
    pub fn fallen_pending(&self) -> bool {
        self.units.iter().any(|u| u.visible && u.hp <= 0 && u.leave.is_none()) || self.units.iter().any(|u| u.leave.is_some())
    }

    fn after_player_action(&mut self) {
        // 若有被击倒部队，在撤退演出结束后于 update_player 开头跳过
        if self.alive(Side::Player).all(|i| self.units[i].acted) && !self.fallen_pending() {
            self.end_player_turn();
        }
    }

    pub fn end_player_turn(&mut self) {
        self.phase = Phase::TurnBanner { t: 0, side: Side::Ally };
    }

    /// 电脑回合一步。返回：（需要事件检查，回合结束）
    /// 兵种（原版 FUN_00407bc0：职业 < 0x27 则职业/3）
    fn class_of(&self, u: usize) -> u8 {
        let j = self.units[u].job;
        if j < 0x27 { j / 3 } else if j < 0x35 { j - 0x1A } else { 0x1B }
    }

    /// 负伤（原版 FUN_0043c2e4）：武将（人物 < 0xAE）HP ≤ 最大×2/5，普通士兵 HP ≤ 最大/5
    fn injured(&self, u: usize) -> bool {
        let un = &self.units[u];
        un.hp > 0 && if un.person < 0xAE { un.hp * 5 <= un.max_hp * 2 } else { un.hp * 5 <= un.max_hp }
    }

    /// 原版内部 AI 模式（表 0x498bf8：脚本 0→3，1→1，2→2，3·4→0，5·6→4）。无目标武将则 1（FUN_0043ce0c 开头）。
    /// 自动进行测试的曹操军为 1
    fn ai_mode(&self, u: usize) -> u8 {
        let un = &self.units[u];
        if un.side == Side::Player {
            if self.test_hold_ai {
                return 1;
            }
            return 1;
        }
        let m = [3, 1, 2, 0, 0, 4, 4][(un.ai as usize).min(6)];
        if matches!(un.ai, 3 | 5) && !un.ai_person.is_some_and(|p| self.units.iter().any(|o| o.person == p && o.visible && o.hp > 0)) {
            return 1;
        }
        m
    }

    /// 本回合行动顺序（原版 FUN_0044fad1）：恢复地形上 → 负伤 → 策士系（除风水师）→ 弓兵·弓骑兵·炮车 → 君主·骑兵类 → 其余
    fn ai_order(&self, side: Side) -> Vec<usize> {
        let list: Vec<usize> = self.alive(side).collect();
        let rank = |u: usize| -> u8 {
            let c = self.class_of(u);
            let (x, y) = (self.units[u].x, self.units[u].y);
            if (0x12..=0x16).contains(&self.terr(x, y)) {
                0
            } else if self.injured(u) {
                1
            } else if matches!(c, 8 | 10 | 11 | 0x12..=0x14) {
                2
            } else if matches!(c, 2 | 4 | 5) {
                3
            } else if matches!(c, 0 | 3 | 0xB | 0xD | 0x11) {
                4
            } else {
                5
            }
        };
        let mut v = list;
        v.sort_by_key(|&u| (rank(u), u));
        v
    }

    /// 攻击目标分数（原版 FUN_0043abc0）：击倒 80 / 伤害小于 10% 则目标 HP 小于 41% 16·模式 1 则 10·其他 2 / 其他 16。
    /// 混乱 +8，武将则曹操·首个敌方部队 +8 其他 +4，策士系小于 75 则 0，该格在目标反击范围内则 −1
    fn ai_attack_score(&self, u: usize, t: usize, c: (i32, i32), mode: u8) -> i32 {
        let tu = &self.units[t];
        let d = self.damage_base(u, t, c, false) as i32;
        let mut sc = if d >= tu.hp {
            80
        } else if d * 10 / tu.max_hp.max(1) == 0 {
            if tu.hp * 100 < tu.max_hp * 41 { 16 } else if mode == 1 { 10 } else { 2 }
        } else {
            16
        };
        if tu.status & status::CONFUSE != 0 {
            sc += 8;
        }
        if tu.person < 0xAE {
            let leader = self.units.iter().position(|o| o.side == Side::Enemy);
            sc += if tu.person == 0 || Some(t) == leader { 8 } else { 4 };
        }
        if matches!(self.class_of(u), 8..=11 | 0x12..=0x14) && sc < 75 {
            return 0;
        }
        // 若目标能攻击该格（反击）−1
        if sc > 1 && self.attack_cells(t, (tu.x, tu.y)).contains(&c) {
            sc -= 1;
        }
        sc
    }

    /// 策略目标分数（原版 FUN_0043b74e）。列表外的策略 AI 不使用
    fn ai_strat_score(&mut self, u: usize, sid: u8, from: (i32, i32), cell: (i32, i32)) -> i32 {
        let Some(st) = self.strat(sid).cloned() else { return 0 };
        let Some(t) = self.at(cell.0, cell.1) else { return 0 };
        // 测试外挂 999 HP：我军满上限且不会轻易被击倒，治疗策略不再浪费回合（改打伤害/非凡策略）
        if self.test_hold_ai && self.test_player_999 && self.units[t].side == Side::Player && matches!(sid, 39..=43) {
            return 0;
        }
        let victims = {
            let save = (self.units[u].x, self.units[u].y);
            self.units[u].x = from.0;
            self.units[u].y = from.1;
            let v = self.strat_victims(u, sid, cell);
            self.units[u].x = save.0;
            self.units[u].y = save.1;
            v
        };
        if !victims.contains(&t) {
            return 0;
        }
        let others: Vec<usize> = victims.iter().copied().filter(|&o| o != t).collect();
        let tu = self.units[t].clone();
        let pct = |b: &Self, o: usize, d: i32| d * 10 / b.units[o].max_hp.max(1);
        let mut sc = match sid {
            0..=8 | 0xA..=0xD | 0xF..=0x14 | 0x21..=0x24 => {
                // 原版 FUN_00422aba：AI 自身 HP 满时不使用诱惑(0x14)
                if sid == 0x14 && self.units[u].hp >= self.units[u].max_hp {
                    return 0;
                }
                let pw = strategy::power(sid);
                let ok = (self.rand(100) as u32) < self.strat_rate_for(u, t, sid);
                let d = if ok { self.strat_damage_base(u, t, sid, pw, st.cat) as i32 } else { 0 };
                let mut sc = if d == 0 { 0 } else if d >= tu.hp { 76 } else if pct(self, t, d) >= 3 { 30 } else if pct(self, t, d) >= 1 { 10 } else { 1 };
                if sc > 0 {
                    match sid {
                        0x14 => {
                            if self.units[u].hp < self.units[u].max_hp {
                                sc += 5;
                            }
                            if self.injured(u) {
                                sc += 10;
                            }
                        }
                        0x21 | 0x22 if tu.hp * 10 >= tu.max_hp * 4 => sc += 8,
                        0x23 | 0x24 => sc += 10,
                        _ => {}
                    }
                    // 范围：每个其他目标击倒 +10，10% 以上 +4，无其他目标则 −4（原版 FUN_0043af36）
                    if st.area > 0 {
                        if others.is_empty() {
                            sc -= 4;
                        }
                        for &o in &others {
                            let d = self.strat_damage_base(u, o, sid, pw, st.cat) as i32;
                            sc += if d >= self.units[o].hp { 10 } else if pct(self, o, d) >= 1 { 4 } else { 0 };
                        }
                    }
                }
                sc
            }
            0x16 => {
                if self.units[u].mp * 5 <= self.units[u].off.mp_max(&self.items) as i32 && tu.mp > 29 { 20 } else { 0 }
            }
            0x1F | 0x20 => {
                let mut sc = 0;
                if self.strat_rate_for(u, t, sid) > 34 {
                    sc = 15;
                    if tu.hp * 10 >= tu.max_hp * 8 {
                        sc = 30;
                    }
                    if st.area > 0 && others.is_empty() {
                        sc -= 4;
                    }
                }
                sc
            }
            0x25 => {
                if matches!(self.class_of(t), 8..=11 | 0x12..=0x14) && self.strat_rate_for(u, t, sid) > 59 {
                    if tu.hp * 10 >= tu.max_hp * 8 { 22 } else { 15 }
                } else {
                    0
                }
            }
            0x27 | 0x28 | 0x2B => {
                if self.injured(t) { [50, 55, 0, 0, 60][(sid - 0x27) as usize] } else { 0 }
            }
            0x29 | 0x2A => {
                if self.injured(t) {
                    50 + others.iter().filter(|&&o| self.units[o].hp * 10 < self.units[o].max_hp * 6).count() as i32 * 5
                } else {
                    0
                }
            }
            0x2C | 0x2D => {
                if tu.mp * 5 <= tu.off.mp_max(&self.items) as i32 && self.units[u].mp > 29 { 12 } else { 0 }
            }
            0x2E | 0x2F => {
                if tu.status == 0 {
                    0
                } else {
                    let m = self.ai_mode(t);
                    let mut sc = 5;
                    if tu.status & status::PARALYZE != 0 && !matches!(m, 2 | 3) {
                        sc += 25;
                    }
                    if tu.status & status::SEAL != 0 && matches!(self.class_of(t), 8..=11 | 0x12..=0x14) {
                        sc += 30;
                    }
                    if tu.status & status::CONFUSE != 0 {
                        sc += 35;
                    }
                    sc + others.iter().filter(|&&o| self.units[o].status != 0).count() as i32 * 3
                }
            }
            _ => 0,
        };
        // 若目标武将为自己则 +10
        if sc > 0 && self.units[u].ai_person == Some(tu.person) {
            sc += 10;
        }
        sc.clamp(0, 255)
    }

    /// 从目标格到部队 u 的反向移动消耗地图（原版 FUN_0043a4a8 标记 2：敌格阻挡，block_zoc 则在敌 ZOC 停止扩展，上限 0xFE）
    fn rev_cost_map(&self, u: usize, goal: (i32, i32), block_zoc: bool) -> Vec<i32> {
        let n = (self.cols * self.rows).max(0) as usize;
        let mut d = vec![0xFF; n];
        if goal.0 < 0 || goal.1 < 0 || goal.0 >= self.cols || goal.1 >= self.rows {
            return d;
        }
        let start = (self.units[u].x, self.units[u].y);
        if goal == start {
            d[(goal.1 * self.cols + goal.0) as usize] = 0;
            return d;
        }
        if self.move_cost_of(u, goal.0, goal.1).is_none() {
            return d;
        }
        let side = self.units[u].side;
        let mut q = VecDeque::new();
        d[(goal.1 * self.cols + goal.0) as usize] = 0;
        q.push_back(goal);
        while let Some((x, y)) = q.pop_front() {
            let c = d[(y * self.cols + x) as usize];
            if block_zoc && (x, y) != goal && self.zoc(u, x, y) {
                continue;
            }
            for (dx, dy) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= self.cols || ny >= self.rows {
                    continue;
                }
                let Some(step) = self.move_cost_of(u, nx, ny) else { continue };
                if let Some(o) = self.at(nx, ny) {
                    if self.units[o].side.hostile(side) {
                        continue;
                    }
                }
                let nc = c + step;
                let ni = (ny * self.cols + nx) as usize;
                if nc < 0xFF && nc < d[ni] {
                    d[ni] = nc;
                    q.push_back((nx, ny));
                }
            }
        }
        d
    }

    /// 散布目标周围分数（原版 FUN_0043a318）：空格则 +val，val ≥ 11 则周围 −10，< 11 则 −1（仅 9 以上，轻·重炮车 0x0f·0x10 不散布）
    fn add_goal_score(&self, base: &mut [i32], u: usize, pos: (i32, i32), val: i32) {
        if val < 9 || pos.0 < 0 || pos.1 < 0 || pos.0 >= self.cols || pos.1 >= self.rows {
            return;
        }
        let i = (pos.1 * self.cols + pos.0) as usize;
        let start = (self.units[u].x, self.units[u].y);
        if self.move_cost(self.units[u].job, pos.0, pos.1).is_some() && base[i] == 0 && (!self.occupied(pos.0, pos.1) || pos == start) {
            base[i] += val;
        }
        if (0x0F..=0x10).contains(&self.units[u].job) {
            return;
        }
        let next_val = if val < 11 { val - 1 } else { val - 10 };
        if next_val >= 9 {
            for (dx, dy) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                self.add_goal_score(base, u, (pos.0 + dx, pos.1 + dy), next_val);
            }
        }
    }

    /// 朝目标格按本回合移动力探路，给终点格分数（原版 FUN_0043a4a8 标记 2 + FUN_00439fce 标记 1）。
    /// 先找含 ZOC 的路径，受阻则找无视 ZOC 的路径。被敌·地形完全阻挡无法前进则 false
    fn ai_approach_goal(&self, base: &mut [i32], u: usize, goal: (i32, i32), mp: i32) -> bool {
        let start = (self.units[u].x, self.units[u].y);
        let si = (start.1 * self.cols + start.0) as usize;
        let mut rev = self.rev_cost_map(u, goal, true);
        if rev[si] >= 0xFF {
            rev = self.rev_cost_map(u, goal, false);
        }
        if rev[si] >= 0xFF {
            return false;
        }
        let mut cur = start;
        let mut rem = mp;
        while cur != goal {
            let mut best_rc = rev[(cur.1 * self.cols + cur.0) as usize];
            let mut next = None;
            for (dx, dy) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                let n = (cur.0 + dx, cur.1 + dy);
                if n.0 < 0 || n.1 < 0 || n.0 >= self.cols || n.1 >= self.rows {
                    continue;
                }
                if n != goal && self.zoc(u, n.0, n.1) {
                    continue;
                }
                let rc = rev[(n.1 * self.cols + n.0) as usize];
                if rc < best_rc {
                    if let Some(sc) = self.move_cost_of(u, n.0, n.1) {
                        if sc <= rem {
                            best_rc = rc;
                            next = Some((n, sc));
                        }
                    }
                }
            }
            match next {
                Some((n, sc)) => {
                    cur = n;
                    rem -= sc;
                }
                None => {
                    // 若停下的格有其他部队则给 20（周围 4 格 +10，其周围 +9）成群前进（原版 FUN_00439fce:333-338）
                    let v = if self.occupied(cur.0, cur.1) { 20 } else { 10 };
                    if cur != start && self.occupied(cur.0, cur.1) {
                        // 终点被友军占住时不能停在该格；返回 false 让调用方用最近的可行格推进
                        return false;
                    }
                    self.add_goal_score(base, u, cur, v);
                    break;
                }
            }
        }
        true
    }

    /// 模式 1：移动范围外时找可攻击格最近的敌靠近（原版 FUN_0043c8b9 + FUN_0043c37a）
    fn ai_mode1_approach(&self, base: &mut [i32], u: usize, mp: i32, attackable: bool) {
        if attackable {
            return;
        }
        let side = self.units[u].side;
        // 仅我方、以及带坐标目标的敌方 AI（4/6，如 S_21 逢纪）在通道被友军堵住时启用最近可达格推进；
        // 其他敌方保持原版行为，避免全体敌军因寻路增强而改变原作战斗节奏
        let assist = side == Side::Player || matches!(self.units[u].ai, 4 | 6);
        let cols = self.cols;
        let n = (self.cols * self.rows).max(0) as usize;
        let mut atk_foe: Vec<Option<usize>> = vec![None; n];
        for e in 0..self.units.len() {
            if self.units[e].visible && self.units[e].hp > 0 && self.units[e].side.hostile(side) {
                let ep = (self.units[e].x, self.units[e].y);
                for c in self.attack_cells(u, ep) {
                    if c.0 >= 0 && c.1 >= 0 && c.0 < self.cols && c.1 < self.rows {
                        let slot = &mut atk_foe[(c.1 * cols + c.0) as usize];
                        if slot.is_none() {
                            *slot = Some(e);
                        }
                    }
                }
            }
        }
        let dist = self.cost_map_with(u, 0xFE, true);
        let mut order: Vec<(i32, i32, i32)> = Vec::new();
        for y in 0..self.rows {
            for x in 0..self.cols {
                let c = dist[(y * cols + x) as usize];
                if c < i32::MAX && atk_foe[(y * cols + x) as usize].is_some() {
                    order.push((c, y, x));
                }
            }
        }
        order.sort_unstable();
        let mut picked = order.first().and_then(|&(_, y, x)| atk_foe[(y * cols + x) as usize]);
        // 被城门等阻挡时以地形距离最小的敌辅助推进
        if picked.is_none() && assist {
            let start = (self.units[u].x, self.units[u].y);
            let df = self.dist_field(self.units[u].job, start);
            picked = (0..self.units.len())
                .filter(|&o| self.units[o].visible && self.units[o].hp > 0 && self.units[o].side.hostile(side))
                .min_by_key(|&o| df[(self.units[o].y * cols + self.units[o].x) as usize]);
        }
        if let Some(e) = picked {
            let ep = (self.units[e].x, self.units[e].y);
            if !self.ai_approach_goal(base, u, ep, mp) && assist {
                let reach = self.reachable(u);
                if let Some(&best_c) = reach.iter().min_by_key(|&&c| ((c.0 - ep.0).abs() + (c.1 - ep.1).abs(), c.1, c.0)) {
                    self.add_goal_score(base, u, best_c, 10);
                }
            }
        }
    }

    /// 决定一支部队的行动（原版 FUN_0043ce0c → FUN_0043a4a8 标记 4 → FUN_0043c619）。返回：（去格，要做的事）
    /// 格分数 = 基础（靠近终点 +10·周围 +9 / 受阻终点则周围 +10·其周围 +9，射程内目标 +20→周围 +10·+9，负伤恢复地形 +50）
    /// + max(攻击, 策略) + 地形分数（恢复地形 8，其他 地形效果/10−10）（+原地·无物理攻击 1）。按移动消耗顺序只替换为更大分数
    /// 测试用（test_hold_ai）的我军威胁图：每格（最大预计伤害，可攻击到该格的敌人数）
    fn player_threat_map(&self, u: usize) -> (Vec<i32>, Vec<i32>) {
        let n = (self.cols * self.rows).max(0) as usize;
        let mut dmg = vec![0i32; n];
        let mut cnt = vec![0i32; n];
        for e in 0..self.units.len() {
            let un = &self.units[e];
            if !un.visible || un.hp <= 0 || un.side == Side::Player || un.status & status::CONFUSE != 0 || un.ai >= 7 {
                continue;
            }
            let reach = self.reachable(e);
            let d = self.damage_base(e, u, (un.x, un.y), false) as i32;
            // 敌方策略的射程也计入威胁（否则我方会站在敌方法师射程内）
            let mut cast_offs: Vec<(i32, i32)> = Vec::new();
            if un.status & status::SEAL == 0 {
                let strat_ids = self.known_strategies(e);
                for sid in strat_ids {
                    if self.strat_mp(e, sid) <= un.mp && self.strat_usable(e, sid) {
                        if let Some(st) = self.strat(sid) {
                            cast_offs.extend(Self::range_offsets(st.range));
                            if (st.target == 1 && sid != 57) || st.range == 11 {
                                cast_offs.push((0, 0));
                            }
                        }
                    }
                }
            }
            let mut marked = vec![false; n];
            for r in reach {
                for c in self.attack_cells(e, r) {
                    if c.0 < 0 || c.1 < 0 || c.0 >= self.cols || c.1 >= self.rows {
                        continue;
                    }
                    let i = (c.1 * self.cols + c.0) as usize;
                    if !marked[i] {
                        marked[i] = true;
                        cnt[i] += 1;
                        if d > dmg[i] {
                            dmg[i] = d;
                        }
                    }
                }
                for &(dx, dy) in &cast_offs {
                    let c = (r.0 + dx, r.1 + dy);
                    if c.0 < 0 || c.1 < 0 || c.0 >= self.cols || c.1 >= self.rows {
                        continue;
                    }
                    let i = (c.1 * self.cols + c.0) as usize;
                    if !marked[i] {
                        marked[i] = true;
                        cnt[i] += 1;
                        if d > dmg[i] {
                            dmg[i] = d;
                        }
                    }
                }
            }
        }
        (dmg, cnt)
    }

    /// 测试用（test_hold_ai）我军共同集火目标：离曹操（或我军重心）最近的敌人，近者中优先残血
    fn player_focus_enemy(&self) -> Option<usize> {
        // 胜利目标武将优先（原作 op45 参数 5）
        if let Some(p) = self.win_target {
            if let Some(i) = self.units.iter().position(|x| x.side == Side::Enemy && x.person == p && x.visible && x.hp > 0 && !x.gone) {
                return Some(i);
            }
        }
        if let Some(p) = self.test_focus_person {
            if let Some(i) = self.units.iter().position(|x| x.side == Side::Enemy && x.person == p && x.visible && x.hp > 0 && !x.gone) {
                return Some(i);
            }
        }
        let anchor_unit = self.units.iter().position(|x| x.side == Side::Player && x.person == 0 && x.visible && x.hp > 0)
            .or_else(|| self.units.iter().position(|x| x.side == Side::Player && x.visible && x.hp > 0));
        let anchor = if let Some(ai) = anchor_unit {
            (self.units[ai].x, self.units[ai].y)
        } else {
            let ps: Vec<&Unit> = self.units.iter().filter(|x| x.side == Side::Player && x.visible && x.hp > 0).collect();
            if ps.is_empty() { return None; }
            let sx: i32 = ps.iter().map(|p| p.x).sum();
            let sy: i32 = ps.iter().map(|p| p.y).sum();
            (sx / ps.len() as i32, sy / ps.len() as i32)
        };
        // 用实际地形路径距离（而非曼哈顿距离）选集火目标：避免追着被城墙/河隔开的近敌绕远路
        let job = anchor_unit.map_or(0, |ai| self.units[ai].job);
        let df = self.dist_field(job, anchor);
        // S_22（邺城，地图 22）：先清理西北区域（x<=7,y<=9）敌兵，触发袁尚援军/火计事件；之后再集火袁尚
        if self.map_no == 22 && self.turn <= 8 {
            if let Some((i, _)) = self.units.iter().enumerate()
                .filter(|(_, x)| x.visible && x.hp > 0 && x.side == Side::Enemy && x.x <= 7 && x.y <= 9)
                .min_by_key(|(_, x)| {
                    let d = df[(x.y * self.cols + x.x) as usize];
                    ((d as i64) * 1000 + x.hp as i64, x.y, x.x)
                }) { return Some(i); }
        }
        // 优先有名武将（人物编号 <200；常带关卡/撤退事件），同名中再取路径最近/残血
        let mut best = self.units.iter().enumerate()
            .filter(|(_, x)| x.visible && x.hp > 0 && x.side == Side::Enemy && x.person < 200 && self.map_no != 22)
            .min_by_key(|(_, x)| {
                let d = df[(x.y * self.cols + x.x) as usize];
                ((d as i64) * 1000 + x.hp as i64, x.y, x.x)
            }).map(|(i, _)| i);
        if best.is_none() {
            best = self.units.iter().enumerate()
                .filter(|(_, x)| x.visible && x.hp > 0 && x.side == Side::Enemy)
                .min_by_key(|(_, x)| {
                    let d = df[(x.y * self.cols + x.x) as usize];
                    ((d as i64) * 1000 + x.hp as i64, x.y, x.x)
                }).map(|(i, _)| i);
        }
        best
    }

    fn ai_decide(&mut self, u: usize) -> ((i32, i32), Option<AiPlan>) {
        let start = (self.units[u].x, self.units[u].y);
        let side = self.units[u].side;
        if self.units[u].status & status::CONFUSE != 0 || self.units[u].ai >= 7 {
            return (start, None);
        }
        // S_22 战术：暂缓辛毗（117）开内城门，先让 PLAYER 清完西北触发袁尚援军事件（否则袁尚不出场）
        if self.map_no == 22 && side == Side::Ally && self.units[u].person == 117 && self.turn <= 2 {
            return (start, None);
        }
        let mut mode = self.ai_mode(u);
        let mp = self.unit_mp(u);
        let cols = self.cols;
        let idx = |c: (i32, i32)| (c.1 * cols + c.0) as usize;
        let cost = self.cost_map(u, false);
        let mut cells: Vec<(i32, i32)> = if mode == 2 { vec![start] } else { self.reachable(u) };
        cells.sort_by_key(|&c| (cost[idx(c)], c.1, c.0));
        let mut base = vec![0i32; (self.cols * self.rows).max(0) as usize];
        let player_ai = side == Side::Player && self.test_hold_ai;
        if player_ai && self.test_wait_until_turn > 0 && self.turn <= self.test_wait_until_turn {
            return (start, None); // 等待剧本事件/选项触发，不主动出击
        }
        // 测试自动通关：可见敌军全灭但仍有隐藏伏兵时，向最近隐藏敌军位置搜索推进（触发登场/事件）
        if player_ai && !self.units.iter().any(|e| e.side == Side::Enemy && e.visible && e.hp > 0) {
            let here = (self.units[u].x, self.units[u].y);
            let job = self.units[u].job;
            let map57 = self.map_no == 57;
            let target = self.units.iter().filter(|e| e.side == Side::Enemy && e.hp > 0 && !e.gone).map(|e| (e.x, e.y)).min_by_key(|&(x, y)| {
                let df = self.dist_field(job, (x, y));
                let d = df[(here.1 * self.cols + here.0) as usize] as i64;
                let md = ((x - here.0).abs() + (y - here.1).abs()) as i64;
                (if !map57 || d < 100_000 { d } else { 100_000 + md }, y, x)
            });
            if let Some(tp) = target {
                let df = self.dist_field(job, tp);
                if let Some(c) = self.reachable(u).into_iter().min_by_key(|&(x, y)| {
                    let d = df[(y * self.cols + x) as usize] as i64;
                    let md = ((x - tp.0).abs() + (y - tp.1).abs()) as i64;
                    (if !map57 || d < 100_000 { d } else { 100_000 + md }, y, x)
                }) {
                    if c != start { return (c, None); }
                }
            }
        }
        if player_ai {
            if let (Some((bx, by)), true) = (self.test_beacon, self.turn <= self.test_beacon_turn) {
                let df = self.dist_field(self.units[u].job, (bx, by));
                let best = self.reachable(u).into_iter().min_by_key(|&(x, y)| {
                    let d = df[(y * self.cols + x) as usize] as i64;
                    let md = ((x - bx).abs() + (y - by).abs()) as i64;
                    (if d < 100_000 { d } else { 100_000 + md }, md, y, x)
                });
                if let Some(c) = best {
                    if c != start {
                        return (c, None);
                    }
                }
            }
        }
        if player_ai && self.ai_last_turn != self.turn {
            let total: i32 = self.units.iter().filter(|x| x.visible && x.hp > 0 && x.side == Side::Enemy).map(|x| x.hp).sum();
            let near = self.units.iter()
                .filter(|e| e.visible && e.hp > 0 && e.side == Side::Enemy)
                .flat_map(|e| self.units.iter().filter(move |p| p.side == Side::Player && p.visible && p.hp > 0).map(move |p| (e.x - p.x).abs() + (e.y - p.y).abs()))
                .min().unwrap_or(99);
            if self.ai_last_turn >= 0 && total >= self.ai_last_enemy_hp && near <= 14 {
                self.ai_stall = self.ai_stall.saturating_add(1);
            } else {
                self.ai_stall = 0;
            }
            self.ai_last_turn = self.turn;
            self.ai_last_enemy_hp = total;
            self.ai_last_near = near;
        }
        let ai_aggressive = player_ai && self.ai_stall >= 3;
        // 有友军（如需要保护的献帝·刘备军等）在场时不摆防守阵，积极进攻支援
        // 需要护送/保护的友军（献帝 149）：在其在场时全军优先靠拢支援
        let protect_ally = self.units.iter().any(|x| x.side == Side::Ally && x.visible && x.hp > 0 && x.person == 149);
        let cao_alive = self.units.iter().any(|x| x.side == Side::Player && x.person == 0 && x.visible && x.hp > 0);
        let carry_role = self.units[u].side == Side::Player && (self.units[u].person == 0 || !cao_alive || ai_aggressive);
        // 曹操·夏侯惇始终积极前压；回合过半后全军不再避险（避免堵路/超时）
        let is_vip = self.units[u].side == Side::Player && self.lose_target == Some(self.units[u].person);
        let is_spearhead = self.units[u].side == Side::Player && (self.units[u].person == 0 || (self.units[u].person == 1 && !is_vip));
        // 邺城（S_23，地图 23）地形狭窄容易堵路：回合过半后全军取消避险
        let urgent = self.map_no == 23 && self.turn_limit > 0 && self.turn * 2 >= self.turn_limit;
        let mut threat = if player_ai && !protect_ally && !ai_aggressive && !is_spearhead && !urgent { Some(self.player_threat_map(u)) } else { None };
        if player_ai && is_vip {
            threat = Some(self.player_threat_map(u)); // 失败条件武将（如 S_25 夏侯惇）必须保命，始终避险
        }
        let attackable = cells.iter().any(|&c| !self.targets_from(u, c).is_empty());
        // 有友军在场时，我军向最危险的友军（最靠近敌人的友军）靠拢护卫并迎击
        let protect_goal = if player_ai && protect_ally {
            let enemies: Vec<(i32, i32)> = self.units.iter().filter(|e| e.visible && e.hp > 0 && e.side == Side::Enemy).map(|e| (e.x, e.y)).collect();
            let ally = self.units.iter().filter(|a| a.side == Side::Ally && a.visible && a.hp > 0).min_by_key(|a| {
                let d = enemies.iter().map(|&(x, y)| (a.x - x).abs() + (a.y - y).abs()).min().unwrap_or(99);
                (d, a.hp)
            }).map(|a| (a.x, a.y));
            // 目标取友军周围最近的可通行空格（友军所在格被占，不能直接作为终点）
            ally.and_then(|(ax, ay)| {
                let job = self.units[u].job;
                let mut best: Option<(i32, (i32, i32))> = None;
                for dy in -4..=4 {
                    for dx in -4..=4 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let (x, y) = (ax + dx, ay + dy);
                        if x < 0 || y < 0 || x >= self.cols || y >= self.rows {
                            continue;
                        }
                        if self.occupied(x, y) || self.move_cost(job, x, y).is_none() {
                            continue;
                        }
                        let d = dx.abs() + dy.abs();
                        if best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, (x, y)));
                        }
                    }
                }
                best.map(|(_, c)| c)
            })
        } else {
            None
        };
        if std::env::var("EKD5_AI_DEBUG2").is_ok() && self.units[u].person == 0 && self.units[u].side == Side::Player {
            eprintln!("DEC t{} p0 start{:?} protect_ally{} protect_goal{:?} aggr{} threat{} attackable{} mode{}", self.turn, (self.units[u].x, self.units[u].y), protect_ally, protect_goal, ai_aggressive, threat.is_some(), attackable, mode);
        }
        // 我军保持队形：以曹操（不在时以我军重心）为锚点，避免各自追敌被各个击破
        let cohesion_anchor = if player_ai {
            self.units.iter().find(|x| x.side == Side::Player && x.person == 0 && x.visible && x.hp > 0).map(|c| (c.x, c.y)).or_else(|| {
                let ps: Vec<(i32, i32)> = self.units.iter().filter(|x| x.side == Side::Player && x.visible && x.hp > 0).map(|x| (x.x, x.y)).collect();
                if ps.is_empty() { None } else { Some((ps.iter().map(|p| p.0).sum::<i32>() / ps.len() as i32, ps.iter().map(|p| p.1).sum::<i32>() / ps.len() as i32)) }
            })
        } else {
            None
        };
        // 测试自动进行（曹操军）：目标区域，受伤的曹操不战斗
        let zone_goal = if side == Side::Player {
            if self.test_hold_ai && self.units[u].person != 0 {
                None // 目标区域是给曹操（主将）的；其他武将不要挤进去挡住主将
            } else if let Some((zx1, zy1, zx2, zy2)) = self.goal_zone {
                // 目标区域里选离当前位置最近的可通行格（城墙等不可通行格不能当目标）
                let (x1, x2) = (zx1.min(zx2), zx1.max(zx2));
                let (y1, y2) = (zy1.min(zy2), zy1.max(zy2));
                let job = self.units[u].job;
                let mut best: Option<(i32, (i32, i32))> = None;
                for y in y1..=y2 {
                    for x in x1..=x2 {
                        if self.move_cost(job, x, y).is_none() {
                            continue;
                        }
                        let d = (x - start.0).abs() + (y - start.1).abs();
                        if best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, (x, y)));
                        }
                    }
                }
                best.map(|(_, c)| c).or_else(|| self.goal_zone.map(|(a, b, c, d)| (start.0.clamp(a.min(c), a.max(c)), start.1.clamp(b.min(d), b.max(d)))))
            } else {
                None
            }
        } else {
            None
        };
        let cao_rest = side == Side::Player && self.units[u].person == 0 && !self.test_hold_ai && (zone_goal.is_some() || self.units[u].hp * 2 < self.units[u].max_hp);
        if side == Side::Player && zone_goal.is_some() && self.test_hold_ai {
            // 到达目标区域（逃出/突破）时主将不顾威胁直冲目标
            threat = None;
        }
        // 跟随的目标武将目的地（原版 DAT_004bd3b0：大将的预定到达格设为 0 分，避免部下踩住阻挡）
        let mut forbidden_cell: Option<(i32, i32)> = None;
        // 负伤后撤（原版 DAT_004bd39c&1，FUN_0043ce0c:728-767）：模式 2·4 及首个敌方部队除外，恢复地形 +50，朝大将
        let leader = if side == Side::Enemy {
            self.units.iter().position(|o| o.side == Side::Enemy)
        } else {
            self.units.iter().position(|o| o.person == 0 && o.side == Side::Player)
        };
        let retreat = side != Side::Player && self.injured(u) && !matches!(mode, 2 | 4) && leader != Some(u);
        if retreat {
            for &c in &cells {
                if (0x12..=0x16).contains(&self.terr(c.0, c.1)) {
                    base[idx(c)] += 50;
                }
            }
            match leader.filter(|&l| self.units[l].visible && self.units[l].hp > 0) {
                Some(l) => {
                    let lp = (self.units[l].x, self.units[l].y);
                    self.add_goal_score(&mut base, u, lp, 10);
                    if !self.ai_approach_goal(&mut base, u, lp, mp) {
                        self.ai_mode1_approach(&mut base, u, mp, attackable);
                    }
                }
                None => {
                    mode = 1;
                    self.ai_mode1_approach(&mut base, u, mp, attackable);
                }
            }
        } else {
            if let Some(g) = protect_goal {
                // 直接按地形距离梯度向友军靠拢（不受单位堵塞/ZOC 影响，避免原地不动）
                let df = self.dist_field(self.units[u].job, g);
                let d0 = df[idx(start)];
                if d0 < i32::MAX / 2 {
                    let mut progress = false;
                    for &c in &cells {
                        let d = df[idx(c)];
                        if d < d0 {
                            base[idx(c)] += ((d0 - d) * 30).min(240);
                            progress = true;
                        }
                    }
                    if !progress {
                        self.add_goal_score(&mut base, u, g, 10);
                        if !self.ai_approach_goal(&mut base, u, g, mp) {
                            self.ai_mode1_approach(&mut base, u, mp, attackable);
                        }
                    }
                }
            } else {
            match mode {
                0 | 4 => {
                    let tp_unit = self.units[u].ai_person.and_then(|p| self.units.iter().position(|o| o.person == p && o.visible && o.hp > 0));
                    if let Some(tu) = tp_unit {
                        if matches!(self.ai_mode(tu), 0 | 4) {
                            forbidden_cell = self.units[tu].ai_target;
                        }
                    }
                    let goal = tp_unit.map(|tu| (self.units[tu].x, self.units[tu].y)).or(self.units[u].ai_target);
                    if let Some(g) = goal {
                        let tp_in_range = tp_unit.is_some_and(|tu| cells.iter().any(|&c| self.targets_from(u, c).contains(&tu)));
                        if tp_in_range {
                            self.add_goal_score(&mut base, u, g, 20);
                        } else {
                            self.add_goal_score(&mut base, u, g, 10);
                            if !self.ai_approach_goal(&mut base, u, g, mp) {
                                // 若到目标武将·地点被敌或城门挡住无法前往则从眼前敌人开始攻击（原版 FUN_0043ce0c:672）
                                self.ai_mode1_approach(&mut base, u, mp, attackable);
                            }
                        }
                    } else {
                        self.ai_mode1_approach(&mut base, u, mp, attackable);
                    }
                }
                1 => {
                    if let Some(z) = zone_goal {
                        self.add_goal_score(&mut base, u, z, 10);
                        if !self.ai_approach_goal(&mut base, u, z, mp) {
                            if let Some(&best_c) = cells.iter().min_by_key(|&&c| ((c.0 - z.0).abs() + (c.1 - z.1).abs(), c.1, c.0)) {
                                self.add_goal_score(&mut base, u, best_c, 10);
                            }
                        }
                        // 逃出/突破关卡：按离目标区域的距离梯度大幅加分，避免恋战耽误
                        let df = self.dist_field(self.units[u].job, z);
                        let d0 = df[idx(start)];
                        if d0 < i32::MAX / 2 {
                            // 逃出/突破目标区域：给“更接近目标”的可达格极大优先分，攻击不得把主将拉离目标
                            let mut progress = false;
                            for &c in &cells {
                                let d = df[idx(c)];
                                if d < d0 {
                                    base[idx(c)] += 5000 + (d0 - d) * 60;
                                    progress = true;
                                }
                            }
                            if !progress {
                                if let Some(&best_c) = cells.iter().min_by_key(|&&c| (df[idx(c)], c.1, c.0)) {
                                    base[idx(best_c)] += 5000;
                                }
                            }
                        }
                    } else if player_ai {
                        if let Some(f) = self.player_focus_enemy() {
                            let fp = (self.units[f].x, self.units[f].y);
                            // 按地形最短路距离梯度推进（绕城墙/河流而不被友军堵死）
                            let df = self.dist_field(self.units[u].job, fp);
                            let d0 = df[idx(start)];
                            if d0 < i32::MAX / 2 {
                                let mut progress = false;
                                for &c in &cells {
                                    let d = df[idx(c)];
                                    if d < d0 {
                                        base[idx(c)] += ((d0 - d) * 80).min(400);
                                        progress = true;
                                    }
                                }
                                if !progress {
                                    // 局部被墙/友军堵住（需先绕路）时用真实寻路离开死角
                                    self.add_goal_score(&mut base, u, fp, 10);
                                    if !self.ai_approach_goal(&mut base, u, fp, mp) {
                                        self.ai_mode1_approach(&mut base, u, mp, attackable);
                                    }
                                }
                            } else {
                                self.add_goal_score(&mut base, u, fp, 10);
                                if !self.ai_approach_goal(&mut base, u, fp, mp) {
                                    self.ai_mode1_approach(&mut base, u, mp, attackable);
                                }
                            }
                        } else {
                            self.ai_mode1_approach(&mut base, u, mp, attackable);
                        }
                    } else {
                        self.ai_mode1_approach(&mut base, u, mp, attackable);
                    }
                }
                // 3：移动范围内无可攻击敌人则原地（不行动）
                3 if !attackable => return (start, None),
                _ => {}
            }
            }
        }
        let fight = mode != 4 && !cao_rest;
        let strats: Vec<u8> = if fight && self.units[u].status & status::SEAL == 0 {
            self.known_strategies(u).into_iter().filter(|&sid| self.strat_mp(u, sid) <= self.units[u].mp && self.strat_usable(u, sid)).collect()
        } else {
            Vec::new()
        };
        let mut best: Option<(i32, (i32, i32), Option<AiPlan>)> = None;
        let mut best_raw: Option<(i32, (i32, i32), Option<AiPlan>)> = None;
        for &c in &cells {
            let mut atk = (0, None);
            if fight {
                let avoid_win_targets = player_ai && self.units.iter().any(|e| e.side == Side::Enemy && e.person == 102 && e.hp > 0 && !e.gone);
                for t in self.targets_from(u, c) {
                    if avoid_win_targets && matches!(self.units[t].person, 113 | 114) { continue; }
                    let mut sc = self.ai_attack_score(u, t, c, mode);
                    let dmg = self.damage_base(u, t, c, false) as i32;
                    let can_kill = dmg >= self.units[t].hp;
                    if player_ai && can_kill {
                        sc += 180; // 能击倒优先集中击杀（不刻意让刀）
                    }
                    if player_ai && self.win_target == Some(self.units[t].person) {
                        sc += 80; // 胜利目标武将优先
                    }
                    if sc > atk.0 {
                        atk = (sc, Some(t));
                    }
                }
            }
            let mut stg = (0, None);
            for &sid in &strats {
                let Some(st) = self.strat(sid).cloned() else { continue };
                let mut offs = Self::range_offsets(st.range);
                if (st.target == 1 && sid != 57) || st.range == 11 {
                    offs.push((0, 0));
                }
                for (dx, dy) in offs {
                    let cell = (c.0 + dx, c.1 + dy);
                    if cell.0 < 0 || cell.1 < 0 || cell.0 >= self.cols || cell.1 >= self.rows {
                        continue;
                    }
                    let sc = self.ai_strat_score(u, sid, c, cell);
                    if sc > stg.0 {
                        stg = (sc, Some((sid, cell)));
                    }
                }
            }
            let (act, plan) = if stg.0 > atk.0 { (stg.0, stg.1.map(|(s, x)| AiPlan::Strat(s, x))) } else { (atk.0, atk.1.map(AiPlan::Attack)) };
            let mut sc = base[idx(c)] + act;
            // 地形分数（原版 FUN_0043c5af）：恢复地形 0x12..=0x16 为 +8，其他 max(0, 地形效果/10 − 10)
            if (0x12..=0x16).contains(&self.terr(c.0, c.1)) {
                sc += 8;
            } else {
                let eff = self.terrain_bonus(self.units[u].job, c.0, c.1) / 10;
                if eff > 10 {
                    sc += eff - 10;
                }
            }
            if c == start && atk.0 == 0 {
                sc += 1;
            }
            if let Some((td, tc)) = &threat {
                let i = idx(c);
                if tc[i] > 0 {
                    let hp = self.units[u].hp;
                    let maxhp = self.units[u].max_hp.max(1);
                    let risk = td[i] + (tc[i] - 1) * (td[i] * 3 / 4 + 4);
                    let lethal = hp <= risk + 3;
                    // 血量比例越低越保守；下一回合可能被击倒的格几乎不选
                    let pen = if lethal {
                        600 + risk
                    } else if hp * 5 <= maxhp * 2 {
                        risk * 2 + 80
                    } else if hp * 2 <= maxhp {
                        risk * 3 / 2 + 40
                    } else {
                        risk / 4
                    };
                    let mut pen = pen;
                    if self.units[u].person == 0 {
                        pen += 12; // 主将尽量别被围攻
                    }
                    sc -= pen;
                    // 受伤时恢复地形更有价值
                    if hp * 2 <= maxhp && (0x12..=0x16).contains(&self.terr(c.0, c.1)) {
                        sc += 40;
                    }
                }
            }
            if forbidden_cell == Some(c) {
                sc = 0;
            }
            if player_ai {
                sc += 4; // 保证总有可比较的格子（便于安全撤离）
                if let Some(a) = cohesion_anchor {
                    let d = (c.0 - a.0).abs() + (c.1 - a.1).abs();
                    if d > 5 {
                        sc -= (d - 5) * 8;
                    }
                }
            }
            let sc = sc.min(255);
            if (sc > 0 || player_ai) && best.as_ref().is_none_or(|b| sc > b.0 || (b.2.is_none() && plan.is_some())) {
                best = Some((sc, c, plan));
            }
        }
        match best {
            Some((_, c, plan)) => (c, plan),
            None => (start, None),
        }
    }

    pub fn reset_ai_order(&mut self) {
        self.ai_order_side = None;
        self.ai_dirty = false;
    }

    pub fn update_ai(&mut self) -> (bool, bool) {
        let Phase::Ai { side, mut idx, stage } = self.phase.clone() else { return (false, false) };
        // 行动顺序在回合开始时排定，途中若有登场·增援·AI 变更·回归则重排（原版 FUN_004508a8 → FUN_0044fad1）
        if stage == 0 && (self.ai_order_side != Some(side) || self.ai_dirty) {
            self.ai_order = self.ai_order(side);
            self.ai_order_side = Some(side);
            self.ai_dirty = false;
            idx = 0;
            self.phase = Phase::Ai { side, idx, stage: 0 };
        }
        if stage == 0 {
            while let Some(&u) = self.ai_order.get(idx) {
                if self.units[u].visible && self.units[u].hp > 0 && self.units[u].side == side && !self.units[u].acted && self.units[u].ai != 7 {
                    break;
                }
                idx += 1;
            }
            self.phase = Phase::Ai { side, idx, stage: 0 };
        }
        let Some(&u) = self.ai_order.get(idx) else {
            self.ai_order_side = None;
            return (false, true);
        };
        match stage {
            0 => {
                let (dest, plan) = self.ai_decide(u);
                if std::env::var("EKD5_AI_DEBUG").is_ok() {
                    eprintln!("AIDBG t{} {:?} person{} at{:?} mp{} cells{} dest{:?} plan{:?} status{} ai{}", self.turn, self.units[u].side, self.units[u].person, (self.units[u].x, self.units[u].y), self.unit_mp(u), self.reachable(u).len(), dest, plan, self.units[u].status, self.units[u].ai);
                }
                self.ai_plan = plan;
                let p = self.route(u, dest, false);
                self.units[u].path = p;
                if self.units[u].x * CELL < self.cam.0 || self.units[u].x * CELL > self.cam.0 + 592 || self.units[u].y * CELL < self.cam.1 || self.units[u].y * CELL > self.cam.1 + 432 {
                    let (x, y) = (self.units[u].x, self.units[u].y);
                    self.focus(x, y);
                }
                self.phase = Phase::Ai { side, idx, stage: 1 };
            }
            1 => {
                if self.units[u].path.is_empty() {
                    let (x, y) = (self.units[u].x, self.units[u].y);
                    match self.ai_plan.take() {
                        Some(AiPlan::Strat(sid, cell)) if !self.strat_victims(u, sid, cell).is_empty() => {
                            self.cast_t = 0;
                            self.phase = Phase::Ai { side, idx, stage: 3 };
                            self.ai_plan = Some(AiPlan::Strat(sid, cell));
                        }
                        other => {
                            // 到达地点 → 仅攻击范围内（原版 FUN_004423b3：模式 3 = 脚本 0）
                            if matches!(self.units[u].ai, 4 | 6) && self.units[u].ai_target == Some((x, y)) {
                                self.units[u].ai = 0;
                            }
                            // 既定目标不在范围内则不行动（原版 FUN_0043cbeb）
                            let t = match other {
                                Some(AiPlan::Attack(t)) if self.targets_from(u, (x, y)).contains(&t) => Some(t),
                                _ => None,
                            };
                            match t {
                                Some(t) if self.units[u].status & status::CONFUSE == 0 => {
                                    self.phase = Phase::Ai { side, idx, stage: 2 };
                                    self.attack_target = Some((t, 0));
                                }
                                _ => {
                                    self.units[u].acted = true;
                    self.phase = Phase::Ai { side, idx: idx + 1, stage: 0 };
                                    return (true, false);
                                }
                            }
                        }
                    }
                }
            }
            3 => {
                let Some(AiPlan::Strat(sid, cell)) = self.ai_plan.clone() else {
                    self.units[u].acted = true;
                    self.phase = Phase::Ai { side, idx: idx + 1, stage: 0 };
                    return (true, false);
                };
                let t = self.cast_t;
                self.cast_t += 1;
                if self.cast_step(u, sid, cell, t) {
                    self.ai_plan = None;
                    self.units[u].acted = true;
                    self.phase = Phase::Ai { side, idx: idx + 1, stage: 0 };
                    return (true, false);
                }
            }
            _ => {
                let Some((t, tt)) = self.attack_target else {
                    self.units[u].acted = true;
                    self.phase = Phase::Ai { side, idx: idx + 1, stage: 0 };
                    return (true, false);
                };
                let done = self.attack_step(u, t, tt);
                self.attack_target = Some((t, tt + 1));
                if done {
                    self.attack_target = None;
                    self.units[u].acted = true;
                    self.phase = Phase::Ai { side, idx: idx + 1, stage: 0 };
                    return (true, false);
                }
            }
        }
        (false, false)
    }

    /// 移动范围的地形适性百分比标签（屏幕坐标、文本、百分比值）。
    /// 仅对 Selected/Peek 的 unit 生效；跳过部队所在格和视野外格。
    fn terrain_pct_labels(&self, unit: usize, cells: &[(i32, i32)], compact: bool) -> Vec<(i32, i32, String, i32)> {
        if !self.show_terrain_pct {
            return Vec::new();
        }
        let Some(u) = self.units.get(unit) else { return Vec::new() };
        let mut out = Vec::new();
        for &(x, y) in cells {
            if (x, y) == (u.x, u.y) {
                continue;
            }
            let (sx, sy) = (x * CELL - self.cam.0, y * CELL - self.cam.1);
            if sx + CELL <= 0 || sx >= 640 || sy + CELL <= TOP_BAR || sy >= 480 {
                continue;
            }
            let pct = self.terrain_bonus(u.job, x, y);
            let s = format!("{pct}%");
            let tw = if compact { story::text_width_compact(&s) } else { story::text_width(&s) };
            let tx = sx + CELL - tw - 3;
            let ty = sy + CELL - 17;
            out.push((tx, ty, s, pct));
        }
        out
    }

    fn draw_move_terrain_pct(&self, scr: &mut Screen, f: &Font) {
        let (unit, cells) = match &self.phase {
            Phase::Selected { unit, cells } | Phase::Peek { unit, cells } => (*unit, cells),
            _ => return,
        };
        for (tx, ty, s, pct) in self.terrain_pct_labels(unit, cells, scr.hires) {
            // 加成暖金色，普通中性灰，减成冷蓝色；小号细字 + 轻阴影，放在格子右下角
            let col = if pct > 100 {
                crate::palette::nearest(&scr.pal, [255, 222, 120])
            } else if pct == 100 {
                crate::palette::nearest(&scr.pal, [190, 190, 180])
            } else {
                crate::palette::nearest(&scr.pal, [150, 205, 255])
            };
            story::draw_text_small(scr, f, tx, ty, &s, col, 0x1f);
        }
    }

    pub fn render(&mut self, scr: &mut Screen, font: Option<&Font>, tick: u32, ui_time_ms: f64) {
        self.pal_cache = scr.pal;
        scr.clear(0);
        self.ui_tick = self.ui_tick.wrapping_add(1);
        // 界面闪烁用真实时间（Web 每帧传入毫秒）；CLI/测试未设置时钟时按 60fps 渲染帧估算
        let ui_ms = if ui_time_ms > 0.0 { ui_time_ms } else { self.ui_tick as f64 * (1000.0 / 60.0) };
        let ui_blink = ui_blink_on(ui_ms);
        // 悬停仅视觉（输入来自 Web 每 tick 同步的 Input）
        let inp = self.ui_input.clone();
        let hover_m = super::ui::hover_mouse(&inp);
        let held = inp.held & (key::DECIDE | key::DRAG) != 0 && !inp.cancel;
        let hc = crate::palette::nearest(&scr.pal, [168, 162, 150]);
        if let Some(m) = &self.title_mask {
            // 原版 FUN_0044f0xx：上方 0x38 行以下区域 (0,56)-(640,480) 中央，64px 文字三层（0x18 +2, 0x15 +1, 最上层）
            scr.big_text(m, self.view.0 / 2 - m.w / 2, (TOP_BAR + self.view.1) / 2 - m.h / 2, &[(2, 0x18), (1, 0x15), (0, 0x12)]);
            return;
        }
        if let Some(m) = &self.map {
            scr.blit_rect(m, self.cam.0, self.cam.1, self.view.0, self.view.1, 0, 0, None);
        }
        // 叠加图像（原版 FUN_00454724：火 4 张，草堆·燃烧草堆各 2 张）
        if self.mark_tiles.len() >= 8 {
            for (i, &k) in self.overlay.iter().enumerate() {
                let idx = match k {
                    0 => (tick / 4 % 4) as usize,
                    1 => 4 + (tick / 8 % 2) as usize,
                    2 => 6 + (tick / 4 % 2) as usize,
                    _ => continue,
                };
                let (x, y) = (i as i32 % self.cols, i as i32 / self.cols);
                scr.blit(&self.mark_tiles[idx], x * CELL - self.cam.0, y * CELL - self.cam.1, Some(0));
            }
        }
        // 目标区域（闪烁的黄色边框）
        if let Some((x1, y1, x2, y2)) = self.goal_zone {
            if (tick / 15) % 2 == 0 {
                let c = self.col[5];
                for y in y1..=y2 {
                    for x in x1..=x2 {
                        let (sx, sy) = (x * CELL - self.cam.0, y * CELL - self.cam.1);
                        scr.fill(sx + 2, sy + 2, CELL - 4, 2, c);
                        scr.fill(sx + 2, sy + CELL - 4, CELL - 4, 2, c);
                        scr.fill(sx + 2, sy + 2, 2, CELL - 4, c);
                        scr.fill(sx + CELL - 4, sy + 2, 2, CELL - 4, c);
                    }
                }
            }
        }
        // 范围显示（点纹）
        let (cells, col): (Vec<(i32, i32)>, u8) = match &self.phase {
            Phase::Selected { cells, .. } => (cells.clone(), self.col[0]),
            // 原版 FUN_0045416f：可操作我军 0x3C，其他（敌·友军·行动结束）0x5A
            Phase::Peek { unit, cells } => (cells.clone(), if self.units[*unit].side == Side::Player { self.col[0] } else { 0x5A }),
            Phase::Targeting { cells, .. } | Phase::StratTarget { cells, .. } => (cells.clone(), self.col[1]),
            Phase::ToolTarget { cells, .. } => (cells.clone(), self.col[0]),
            Phase::Cast { .. } if self.fx.is_none() => (self.cast_fx.clone(), self.col[5]),
            _ => (Vec::new(), 0),
        };
        // 原版是隔格点点的棋盘（FUN_00453d9d）。手机上非整数倍拉伸时点会糊成一团，
        // 按原尺寸画面所见与底色各半混合（转换为 RGBA 时，上方绘制的部队保持原样）
        for (x, y) in cells {
            let (sx, sy) = (x * CELL - self.cam.0, y * CELL - self.cam.1);
            for yy in sy.max(0)..(sy + CELL).min(self.view.1) {
                for xx in sx.max(0)..(sx + CELL).min(self.view.0) {
                    scr.glaze_at(xx, yy, col);
                }
            }
        }
        // 选择部队时在当前所在可攻击格显示红色边框格（原版 FUN_0043f6xx → FUN_004559bc(位置, 攻击范围种类)，
        // 地图绘制 FUN_0045416f 中每个 DAT_004b9c20 格 MARK 0xCC0 48×48）
        if let Phase::Selected { unit, .. } | Phase::Peek { unit, .. } = &self.phase {
            let u = &self.units[*unit];
            for (x, y) in self.attack_cells(*unit, (u.x, u.y)) {
                self.mark_pic(scr, 0xCC0, 48, 48, x * CELL - self.cam.0, y * CELL - self.cam.1);
            }
        }
        // 选择策略目标：将光标格的效果范围显示为红色边框格（原版是射程·范围图 HITAREA/EFFAREA）
        if let (Phase::StratTarget { unit, sid, .. }, Some(c)) = (&self.phase, self.strat_aim) {
            for (x, y) in self.strat_area_cells(*unit, *sid, c) {
                self.mark_pic(scr, 0xCC0, 48, 48, x * CELL - self.cam.0, y * CELL - self.cam.1);
            }
        }
        // 战斗开始前显示可布置位·固定位·援军位
        if !self.deploy_slots.is_empty() {
            let c_tint = 9u8; // 天蓝色半透明底（固定系统调色板 [166,202,240]）
            let c_free = 254u8; // 鲜艳天蓝色边框（[0,255,255]）
            let c_fix = 251u8; // 鲜艳黄色固定边框（[255,255,0]）
            let c_sel = 250u8; // 鲜艳黄绿色选择边框（[0,255,0]）
            let pulse = ui_blink;
            for (idx, s) in self.deploy_slots.iter().enumerate() {
                let (sx, sy) = (s.x * CELL - self.cam.0, s.y * CELL - self.cam.1);
                if sx <= -CELL || sx >= self.view.0 || sy <= -CELL || sy >= self.view.1 {
                    continue;
                }
                if !s.fixed {
                    let tc = if self.deploy_sel == Some(idx) { c_sel } else { c_tint };
                    for yy in (sy + 2).max(0)..(sy + CELL - 2).min(self.view.1) {
                        for xx in (sx + 2).max(0)..(sx + CELL - 2).min(self.view.0) {
                            if ((xx + yy) & 1) == 0 || self.deploy_sel == Some(idx) {
                                scr.glaze_at(xx, yy, tc);
                            }
                        }
                    }
                }
                // 预览隐藏的援军·伏兵位部队（半透明）
                if s.hidden {
                    if let Some(u) = s.cur_person.and_then(|p| self.sortie_unit(p)) {
                        if let Some(sp) = &self.units[u].sprite {
                            let step = ((tick / 16) % 2) as usize;
                            let (fr, fl) = match s.dir {
                                0 => (step, false),
                                1 => (2 + step, false),
                                2 => (4 + step, false),
                                _ => (4 + step, true),
                            };
                            for yy in 0..48i32 {
                                for xx in 0..48i32 {
                                    let sxp = if fl { 47 - xx } else { xx };
                                    let c = sp.px.get(((fr as i32 * 48 + yy) * 48 + sxp) as usize).copied().unwrap_or(0);
                                    if c != 0 && sx + xx >= 0 && sx + xx < self.view.0 && sy + yy >= 0 && sy + yy < self.view.1 {
                                        scr.glaze_at(sx + xx, sy + yy, c);
                                    }
                                }
                            }
                        }
                    }
                }
                let bc = if self.deploy_sel == Some(idx) {
                    if pulse { 0x12 } else { c_sel }
                } else if s.fixed {
                    c_fix
                } else {
                    c_free
                };
                let bw = if self.deploy_sel == Some(idx) { 3 } else { 2 };
                scr.fill(sx, sy, CELL, bw, bc);
                scr.fill(sx, sy + CELL - bw, CELL, bw, bc);
                scr.fill(sx, sy, bw, CELL, bc);
                scr.fill(sx + CELL - bw, sy, bw, CELL, bc);
            }
        }
        // 变色表（原版 FUN_00432a30 变暗：各通道 −4 / FUN_00432aee 毒：红·蓝 −6，绿不变；4 位单位）
        let tint = |pal: &crate::palette::Palette, dr: u8, dg: u8, db: u8| -> Vec<u8> {
            (0..256usize)
                .map(|c| {
                    if c == 0 {
                        return 0u8;
                    }
                    let q = pal[c];
                    crate::palette::nearest(pal, [q[0].saturating_sub(dr * 16), q[1].saturating_sub(dg * 16), q[2].saturating_sub(db * 16)])
                })
                .collect()
        };
        let dark_lut = tint(&scr.pal, 4, 4, 4);
        let poison_lut = tint(&scr.pal, 6, 0, 6);
        let mut icons_at: Vec<(i32, i32, u8)> = Vec::new();
        // 部队
        let mut order: Vec<usize> = (0..self.units.len()).filter(|&i| self.units[i].visible).collect();
        order.sort_by(|&a, &b| self.units[a].py.partial_cmp(&self.units[b].py).unwrap_or(std::cmp::Ordering::Equal));
        for i in order {
            let u = &self.units[i];
            let Some(sp) = &u.sprite else { continue };
            if u.fade < 16 && (tick / 2) % 2 == 0 {
                continue;
            }
            // 离开演出
            let mut sink = 0;
            let mut dissolve = 0;
            let mut whiten = 0u8;
            if let Some((k, t)) = u.leave {
                // 换算为原版单位（1/20 秒）
                let n = t * 2 / 3;
                match k {
                    0 if (n / 3) % 2 == 0 => continue,
                    1 if n >= 4 => sink = ((n - 4) * 4).min(48) as i32,
                    2 if n < 24 => {
                        if (n / 3) % 2 == 0 {
                            continue;
                        }
                    }
                    2 if n < 36 => {
                        if (n - 24) % 2 == 0 {
                            continue;
                        }
                    }
                    2 if n < 52 => whiten = ((n - 36) / 2 + 1) as u8,
                    2 => dissolve = (n - 52) as i32 + 1,
                    _ => {}
                }
            }
            // 晋升：提亮坐姿图像（UNIT_SPC 第四张）（原版 FUN_00432970）— 前 16 单位 n/2+1，后 16 单位 (16−n)/2
            if let Phase::Promote { target, t, .. } = self.phase {
                if i == target && (PROMO_SPIN..PROMO_END).contains(&t) {
                    let n = (t - PROMO_SPIN) * 2 / 3;
                    let lv = if n < 16 { n / 2 + 1 } else { (32 - n.min(32)) / 2 } as u8;
                    let lut: Vec<u8> = (0..256usize)
                        .map(|c| {
                            let q = scr.pal[c];
                            let f = |v: u8| ((v / 16 + lv).min(15)) * 17;
                            if c == 0 { 0 } else { crate::palette::nearest(&scr.pal, [f(q[0]), f(q[1]), f(q[2])]) }
                        })
                        .collect();
                    let (sx, sy) = (u.px as i32 - self.cam.0, u.py as i32 - self.cam.1);
                    if let Some(spc) = &u.spc {
                        for yy in 0..48usize {
                            for xx in 0..48usize {
                                let c = spc.px.get(4 * 2304 + yy * 48 + xx).copied().unwrap_or(0);
                                if c != 0 {
                                    scr.fill(sx + xx as i32, sy + yy as i32, 1, 1, lut[c as usize]);
                                }
                            }
                        }
                    }
                    continue;
                }
            }
            // 死亡变白（原版 FUN_00432970：4 位通道 + n）
            let white_lut: Vec<u8> = if whiten > 0 {
                (0..256usize)
                    .map(|c| {
                        let q = scr.pal[c];
                        let f = |v: u8| ((v / 16 + whiten).min(15)) * 17;
                        if c == 0 { 0 } else { crate::palette::nearest(&scr.pal, [f(q[0]), f(q[1]), f(q[2])]) }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let walking = !u.path.is_empty();
            // 行走图像：原版格的前 24px 为第一张，后 24px 为第二张（FUN_00444170）
            let step = if walking {
                let rem = u.path.front().map_or(0.0, |&(nx, ny)| ((nx * CELL) as f32 - u.px).abs() + ((ny * CELL) as f32 - u.py).abs());
                if rem > 24.0 { 0 } else { 1 }
            } else {
                ((tick / 16) % 2) as i32
            };
            let (frame, flip) = match u.pose {
                Some(9) => (9 + step, false),
                Some(6) => (6 + (u.dir.min(2)) as i32, u.dir == 3),
                _ => match u.dir {
                    0 => (step, false),
                    1 => (2 + step, false),
                    2 => (4 + step, false),
                    _ => (4 + step, true),
                },
            };
            // 疲惫样子（原版 FUN_004422bb：HP < 最大 HP/5 — 攻击中短暂亮起的标记 0x20 属于攻击演出）
            let frame = if u.hp > 0 && u.hp < u.max_hp / 5 && u.pose.is_none() && !walking { 9 + step } else { frame };
            // 死亡：跪姿图像（原版 UNIT_MOV +0x5100）
            let frame = if matches!(u.leave, Some((2, _))) { 9 } else { frame };
            let (mut sx, mut sy) = (u.px as i32 - self.cam.0, u.py as i32 - self.cam.1);
            // 受击瞬间（主目标 20..23 tick，范围周围目标每 4 tick 间隔）朝攻击反方向被击退：防御 8px，受击 4px（会心 8px），受击则变白（FUN_00432970 +12）
            let mut hit_white = false;
            if let Some(strike) = self.strikes.front() {
                if strike.attacker != i && matches!(u.pose, Some(2) | Some(9)) {
                    if let Some((k_idx, hit)) = strike.targets.iter().enumerate().find(|(_, h)| h.target == i) {
                        let hit_st = 20 + (k_idx as u32) * 4;
                        if (hit_st..hit_st + 3).contains(&self.strike_t) {
                            let hurt = u.pose == Some(9);
                            let is_crit = strike.crit && k_idx == 0;
                            let k = if hurt { if is_crit { 8 } else { 4 } } else { 8 };
                            match u.dir {
                                0 => sy -= k,
                                1 => sy += k,
                                2 => sx += k,
                                _ => sx -= k,
                            }
                            hit_white = hurt && hit.dmg.is_some_and(|v| v > 0);
                        }
                    }
                }
            }
            // 行动结束 = 变暗（不分阵营·回合，直到该阵营回合再来），毒 = 4 tick 中 2 tick 绿光（原版 FUN_00440c8f）
            let lut_dark = u.acted && u.hp > 0;
            let lut_poison = u.status & status::POISON != 0 && (tick / 4) % 4 > 1;
            let reveal = u.appear.map_or(48, |t| (((t * 2 / 3) + 1) * 4).min(48) as i32);
            // 水战船只·地形遮挡（原版 FUN_0045335c）：部队中心格为大河(13)则用船体掩码遮住下半身，并在上面叠加 4 方向船只（MARK.E5）
            let tx = (u.px as i32 + 24).div_euclid(CELL);
            let ty = (u.py as i32 + 24).div_euclid(CELL);
            let terr_here = self.terr(tx, ty);
            let wave = ((tick / 16) & 1) as usize;
            let eff_dir = match (u.motion, u.pose, u.leave) {
                (Some((12, mst)), None, None | Some((0, _))) => [0u8, 2, 1, 3, 0][((self.anim_tick.wrapping_sub(mst) / 3) as usize).min(4)],
                (Some((11, mst)), None, None | Some((0, _))) => {
                    let e = self.anim_tick.wrapping_sub(mst);
                    if e < 27 { [0u8, 2, 1, 3][((e / 3) % 4) as usize] } else { u.dir }
                }
                _ => u.dir,
            };
            let blit_unit = |scr: &mut Screen, sp_px: &[u8], sz: i32, fr: usize, dx: i32, dy: i32, fl: bool, ov_lut: Option<&[u8]>| {
                let (mo, mflip) = if sz == 64 {
                    match terr_here {
                        13 => match eff_dir {
                            0 => (Some(0x12DC0 + wave * 0x1000), false),
                            1 => (Some(0x14DC0 + wave * 0x1000), false),
                            2 => (Some(0x16DC0 + wave * 0x1000), false),
                            _ => (Some(0x16DC0 + wave * 0x1000), true),
                        },
                        9 | 10 => (Some(0x4BC0), false),
                        2 => (Some(0x5BC0), false),
                        1 => (Some(0x6BC0), false),
                        7 => (Some(0x7BC0), false),
                        _ => (None, false),
                    }
                } else {
                    match terr_here {
                        13 => match eff_dir {
                            0 => (Some(0xF7C0 + wave * 0x900), false),
                            1 => (Some(0x109C0 + wave * 0x900), false),
                            2 => (Some(0x11BC0 + wave * 0x900), false),
                            _ => (Some(0x11BC0 + wave * 0x900), true),
                        },
                        9 | 10 => (Some(0x27C0), false),
                        2 => (Some(0x30C0), false),
                        1 => (Some(0x39C0), false),
                        7 => (Some(0x42C0), false),
                        _ => (None, false),
                    }
                };
                let mlen = (sz * sz) as usize;
                let mask = mo.and_then(|o| self.mark.get(o..o + mlen));
                let pad = (sz - 48) / 2;
                for yy in 0..sz {
                    let y48 = yy - pad;
                    if (sink > 0 && y48 >= 48 - sink) || (u.appear.is_some() && y48 >= reveal) {
                        continue;
                    }
                    for xx in 0..sz {
                        let mx = if mflip { sz - 1 - xx } else { xx };
                        if mask.is_some_and(|m| m[(yy * sz + mx) as usize] != 0) {
                            continue;
                        }
                        if dissolve > 0 && ((xx * 7 + yy * 13) % 16) < dissolve {
                            continue;
                        }
                        let sxp = if fl { sz - 1 - xx } else { xx };
                        let c = sp_px.get(((fr as i32 * sz + yy) * sz + sxp) as usize).copied().unwrap_or(0);
                        if c != 0 {
                            let c = if let Some(ov) = ov_lut {
                                ov[c as usize]
                            } else if !white_lut.is_empty() {
                                white_lut[c as usize]
                            } else if lut_dark {
                                dark_lut[c as usize]
                            } else if lut_poison {
                                poison_lut[c as usize]
                            } else {
                                c
                            };
                            scr.fill(dx + xx, dy + yy, 1, 1, c);
                        }
                    }
                }
            };
            let mut flash_lut: Option<Vec<u8>> = None;
            // 攻击动作（UNIT_ATK）·受击（UNIT_SPC 3）— 豆袋使用演出中保持正面姿势
            let striking = self.bean_anim.is_none() && self.strikes.front().is_some_and(|s| s.attacker == i && self.strike_t > 0);
            if let (Some(6), true, Some(atk)) = (u.pose, striking, &u.atk) {
                let base = match u.dir {
                    0 => 0,
                    1 => 4,
                    _ => 8,
                };
                // 原版 FUN_00404849：单位 0..11 第一张（弓·弓骑兵为 8.. 第二张），12 第二张，13 第三张，14.. 第四张
                let bow = matches!(self.group(i), 2 | 4);
                let k = base
                    + match self.strike_t * 2 / 3 {
                        0..=7 => 0,
                        8..=11 => bow as usize,
                        12 => 1,
                        13 => 2,
                        _ => 3,
                    };
                if let Some(c) = self.charge {
                    // 蓄力：4 位通道 + (单位/2 + 1) 提亮（FUN_00432970）
                    let lv = ((c * 2 / 3) / 2 + 1).min(3) as u8;
                    let lut: Vec<u8> = (0..256usize).map(|q| { let p = scr.pal[q]; let f = |v: u8| ((v / 16 + lv).min(15)) * 17; if q == 0 { 0 } else { crate::palette::nearest(&scr.pal, [f(p[0]), f(p[1]), f(p[2])]) } }).collect();
                    blit_unit(scr, &atk.px, 64, k, sx - 8, sy - 8, u.dir == 3, Some(&lut));
                    flash_lut = Some(lut);
                } else {
                    blit_unit(scr, &atk.px, 64, k, sx - 8, sy - 8, u.dir == 3, None);
                }
            } else if let (Some(9), Some(spc), true) = (u.pose, &u.spc, hit_white) {
                // 受击瞬间变白
                let lut: Vec<u8> = (0..256usize).map(|c| { let q = scr.pal[c]; let f = |v: u8| ((v / 16 + 12).min(15)) * 17; if c == 0 { 0 } else { crate::palette::nearest(&scr.pal, [f(q[0]), f(q[1]), f(q[2])]) } }).collect();
                blit_unit(scr, &spc.px, 48, 3, sx, sy, u.dir == 3, Some(&lut));
                flash_lut = Some(lut);
            } else if let (Some(9), Some(spc)) = (u.pose, &u.spc) {
                blit_unit(scr, &spc.px, 48, 3, sx, sy, u.dir == 3, None);
            } else if let (Some(2), Some(spc)) = (u.pose, &u.spc) {
                // 防御（UNIT_SPC 0 下 · 1 上 · 2 侧）
                let k = match u.dir {
                    0 => 0,
                    1 => 1,
                    _ => 2,
                };
                blit_unit(scr, &spc.px, 48, k, sx, sy, u.dir == 3, None);
            } else if let (Some((m, _)), None, None | Some((0, _))) = (u.motion, u.pose, u.leave) {
                // 脚本动作（原版 FUN_0045976f）：1 胜利 SPC4，2 防御 SPC0-2，3·10 受击 SPC3，4 跪姿 MOV9，
                // 5 攻击准备 ATK 第一张，6·7 攻击 ATK，8 侧步 MOV4-5，9 指示 MOV9-10，11 侧站 MOV8
                let flip = u.dir == 3;
                let dir_k = match u.dir {
                    0 => 0,
                    1 => 1,
                    _ => 2,
                };
                match m {
                    1 | 2 | 3 | 10 => {
                        if let Some(spc) = &u.spc {
                            let k = match m {
                                1 => 4,
                                2 => dir_k,
                                _ => 3,
                            };
                            blit_unit(scr, &spc.px, 48, k, sx, sy, flip && (m != 1), None);
                        }
                    }
                    5 | 6 | 7 => {
                        if let Some(atk) = &u.atk {
                            let base = dir_k * 4;
                            let k = if m == 5 { base } else { base + ((tick / 4) % 4) as usize };
                            blit_unit(scr, &atk.px, 64, k, sx - 8, sy - 8, flip, None);
                        }
                    }
                    _ => {
                        if m == 12 {
                            // 短旋转（原版 FUN_0045976f 12）：下 6 · 侧 8 · 上 7 · 侧 8 翻转 · 下 6 各 2 单位
                            let e = self.anim_tick.wrapping_sub(u.motion.map_or(0, |m| m.1));
                            let (k, fl) = [(6, false), (8, false), (7, false), (8, true), (6, false)][((e / 3) as usize).min(4)];
                            blit_unit(scr, &sp.px, 48, k, sx, sy, fl, None);
                        } else if m == 11 {
                            // 升级旋转（原版 FUN_0045976f 11）：下 6 · 侧 8 · 上 7 · 侧 8 翻转 各 2 tick 共 9 次，然后胜利姿势 SPC4
                            let e = self.anim_tick.wrapping_sub(u.motion.map_or(0, |m| m.1));
                            if e < 27 {
                                let (k, fl) = [(6, false), (8, false), (7, false), (8, true)][((e / 3) % 4) as usize];
                                blit_unit(scr, &sp.px, 48, k, sx, sy, fl, None);
                            } else if let Some(spc) = &u.spc {
                                blit_unit(scr, &spc.px, 48, 4, sx, sy, false, None);
                            }
                        } else {
                            let k = match m {
                                4 => 9,
                                8 => 4 + ((tick / 4) % 2) as usize,
                                9 => 9 + ((tick / 8) % 2) as usize,
                                _ => 8,
                            };
                            blit_unit(scr, &sp.px, 48, k, sx, sy, m == 8 && flip, None);
                        }
                    }
                }
            } else {
                blit_unit(scr, &sp.px, 48, frame as usize, sx, sy, flip, None);
            }
            // 在大河(13)上用 48×48 木船（MARK.E5 0xC1C0·0xD3C0·0xE5C0，水波 2 帧）叠加绘制在部队上（原版 FUN_0045335c）
            if terr_here == 13 {
                let (bo, bflip) = match eff_dir {
                    0 => (0xC1C0 + wave * 0x900, false),
                    1 => (0xD3C0 + wave * 0x900, false),
                    2 => (0xE5C0 + wave * 0x900, false),
                    _ => (0xE5C0 + wave * 0x900, true),
                };
                if let Some(boat) = self.mark.get(bo..bo + 2304) {
                    for yy in 0..48i32 {
                        if (sink > 0 && yy >= 48 - sink) || (u.appear.is_some() && yy >= reveal) {
                            continue;
                        }
                        for xx in 0..48i32 {
                            if dissolve > 0 && ((xx * 7 + yy * 13) % 16) < dissolve {
                                continue;
                            }
                            let bx = if bflip { 47 - xx } else { xx };
                            let c = boat[(yy * 48 + bx) as usize];
                            if c != 0 {
                                let c = if let Some(ov) = flash_lut.as_deref() {
                                    ov[c as usize]
                                } else if !white_lut.is_empty() {
                                    white_lut[c as usize]
                                } else if lut_dark {
                                    dark_lut[c as usize]
                                } else {
                                    c
                                };
                                scr.fill(sx + xx, sy + yy, 1, 1, c);
                            }
                        }
                    }
                }
            }
            if u.status & (status::CONFUSE | status::SEAL | status::PARALYZE) != 0 {
                icons_at.push((sx, sy, u.status));
            }
        }
        // 状态图标 16×16（1998 中文版 MARK.E5 比旧偏移多 0x300：混乱 0x1A2C0，封策 0x1A3C0，束缚 0x1A4C0）— 头顶，左右交替
        let blink = (tick / 16) as usize;
        for (sx, sy, st) in icons_at {
            let list: Vec<usize> = [(status::CONFUSE, 0x1A2C0usize), (status::SEAL, 0x1A3C0), (status::PARALYZE, 0x1A4C0)]
                .into_iter()
                .filter(|(b, _)| st & b != 0)
                .map(|x| x.1)
                .collect();
            let k = blink % list.len();
            let x = if list.len() == 1 { sx + 4 + (blink & 1) as i32 * 24 } else if k & 1 == 0 { sx + 28 } else { sx + 4 };
            self.mark_pic(scr, list[k], 16, 16, x, sy);
        }
        // 光标（回合开始恢复目标武将不闪烁而持续高亮）
        let (cx, cy) = (self.cursor.0 * CELL - self.cam.0, self.cursor.1 * CELL - self.cam.1);
        if ui_blink || self.dmg_win.as_ref().is_some_and(|w| w.slow) {
            scr.fill(cx, cy, 48, 2, 18);
            scr.fill(cx, cy + 46, 48, 2, 18);
            scr.fill(cx, cy, 2, 48, 18);
            scr.fill(cx + 46, cy, 2, 48, 18);
        }
        // 获得物品：从部队格（+8, +7）每单位 1px 浮起 8 单位后停止（原版 FUN_0045b8fb）
        if let (Some((u, _, t)), Some(pic)) = (self.item_rise, &self.item_pic) {
            let k = ((t * 2 / 3) as i32).min(7);
            let (sx, sy) = (self.units[u].px as i32 - self.cam.0 + 8, self.units[u].py as i32 - self.cam.1 + 7 - k);
            scr.blit(pic, sx, sy, Some(0));
        }
        // 使用道具 / 豆袋自动使用：物品图像（举起：部队前 / 头顶 / 渗入对方 — 原版 FUN_0043230a 16 阶段）
        if let (Phase::ToolUse { unit, target, t, .. }, Some(pic)) = (&self.phase, &self.tool_pic) {
            let (u, oy, fade) = if *t < 8 { (*unit, 16, 0) } else if *t < 23 { (*unit, 0, 0) } else { (*target, 0, ((*t - 23) * 16 / 24) as i32) };
            if *t < 47 {
                let (sx, sy) = (self.units[u].px as i32 - self.cam.0 + 8, self.units[u].py as i32 - self.cam.1 + oy);
                for yy in 0..pic.h as i32 {
                    for xx in 0..pic.w as i32 {
                        let c = pic.px[(yy as usize) * pic.w + xx as usize];
                        if c != 0 && ((xx * 7 + yy * 13) % 16) >= fade {
                            scr.fill(sx + xx, sy + yy, 1, 1, c);
                        }
                    }
                }
            }
        }
        if let Some((u, _, _, t)) = self.bean_anim.filter(|b| b.3 < 47) {
            if let Some(pic) = self.icons.item_big(&self.items, 87, &scr.pal) {
                let (oy, fade) = if t < 8 { (16, 0) } else if t < 23 { (0, 0) } else { (0, ((t - 23) * 16 / 24) as i32) };
                let (sx, sy) = (self.units[u].px as i32 - self.cam.0 + 8, self.units[u].py as i32 - self.cam.1 + oy);
                for yy in 0..pic.h as i32 {
                    for xx in 0..pic.w as i32 {
                        let c = pic.px[(yy as usize) * pic.w + xx as usize];
                        if c != 0 && ((xx * 7 + yy * 13) % 16) >= fade {
                            scr.fill(sx + xx, sy + yy, 1, 1, c);
                        }
                    }
                }
            }
        }
        let Some(f) = font else { return };
        // 移动范围每格地形适性%（原版 6.2 引擎 9 键功能的显示思路；非原版便利显示）
        self.draw_move_terrain_pct(scr, f);
        // 伤害数字：全角数字，文字 0x12 边框 0x18（MP 为 0x45）
        for &(u, v, mp) in &self.dmg_nums {
            if let Some(un) = self.units.get(u) {
                let s: String = v.to_string().chars().map(|c| char::from_u32(0xFF10 + c.to_digit(10).unwrap_or(0)).unwrap_or(c)).collect();
                let (x, y) = (un.px as i32 - self.cam.0, un.py as i32 - self.cam.1);
                story::draw_text_outlined(scr, f, x, y, &s, if mp { 0x45 } else { 0x12 }, 0x18);
            }
        }
        if let Some((x, y, s, _)) = &self.popup {
            draw_text(scr, f, *x, *y, s, 251);
        }
        // 战斗开始前布置格名牌·固定/援军标记
        if !self.deploy_slots.is_empty() {
            let c_free = 254u8;
            let c_fix = 251u8;
            let c_sel = 250u8;
            for (idx, s) in self.deploy_slots.iter().enumerate() {
                let (sx, sy) = (s.x * CELL - self.cam.0, s.y * CELL - self.cam.1);
                if sx <= -CELL || sx >= self.view.0 || sy < TOP_BAR - 8 || sy >= self.view.1 {
                    continue;
                }
                if s.fixed {
                    story::draw_text_outlined(scr, f, sx + 8, sy + 1, "固定", c_fix, 0x18);
                } else if s.hidden {
                    story::draw_text_outlined(scr, f, sx + 8, sy + 1, "援军", c_free, 0x18);
                }
                if let Some(pid) = s.cur_person {
                    let nm = self.unit_display_name(pid);
                    let nw = story::text_width(&nm);
                    let fg = if self.deploy_sel == Some(idx) { c_sel } else if s.fixed { c_fix } else { 0x12 };
                    story::draw_text_outlined(scr, f, sx + (48 - nw) / 2, sy + 31, &nm, fg, 0x18);
                } else if !s.fixed {
                    let nw = story::text_width("空位");
                    story::draw_text_outlined(scr, f, sx + (48 - nw) / 2, sy + 16, "空位", c_free, 0x18);
                }
            }
        }
        // 上方信息条
        frame_box(scr, 0, 0, self.view.0, 24);
        if !self.deploy_slots.is_empty() {
            let prompt = if let Some(sel_i) = self.deploy_sel {
                let who = self.deploy_slots.get(sel_i).and_then(|s| s.cur_person).map(|p| self.unit_display_name(p)).unwrap_or_default();
                format!("出击部署：[{who}] 已选中 — 请点击要交换的蓝色位置")
            } else {
                let n_mov = self.deploy_slots.iter().filter(|s| !s.fixed).count();
                format!("出击部署（自由 {n_mov} 格）— 点击蓝色格武将可更改位置")
            };
            draw_text(scr, f, 8, 4, &prompt, story::NAME);
        } else {
            let side_name = match &self.phase {
                Phase::Ai { side: Side::Enemy, .. } | Phase::TurnBanner { side: Side::Enemy, .. } => "敌军",
                Phase::Ai { side: Side::Ally, .. } | Phase::TurnBanner { side: Side::Ally, .. } => "友军",
                _ => "我军",
            };
            draw_text(scr, f, 8, 4, &format!("{}回合/{}  {}", self.turn, self.turn_limit, side_name), story::TEXT);
        }
        // 天气（原版是单独的 216×50 天气窗 — 为不遮挡地图缩小放入上方条内，4 张每 0.5 秒）
        if let Some((_, d)) = &self.weather_pic {
            let (wx, wy, ww, wh) = (self.view.0 - 160, WEATHER_WIN.1, WEATHER_WIN.2, WEATHER_WIN.3);
            let k = ((self.anim_tick / 15) % 4) as usize;
            for y in 0..wh {
                for x in 0..ww {
                    let c = d.get(k * 10800 + (y * 50 / wh) as usize * 216 + (x * 216 / ww) as usize).copied().unwrap_or(0);
                    scr.fill(wx + x, wy + y, 1, 1, c);
                }
            }
            super::sortie::rect(scr, wx - 1, wy - 1, ww + 2, wh + 2, 0x18);
        }
        if self.deploy_slots.is_empty() && !self.objective.is_empty() {
            let ow = story::text_width(&self.objective);
            let ox = (self.view.0 - 160 - 8 - ow).min(200).max(144);
            draw_text(scr, f, ox, 4, &self.objective, story::NAME);
        }
        if matches!(self.phase, Phase::Deploy | Phase::PlayerIdle | Phase::Selected { .. } | Phase::Peek { .. } | Phase::Sys { .. }) {
            let active = matches!(self.phase, Phase::Deploy | Phase::PlayerIdle | Phase::Selected { .. } | Phase::Peek { .. });
            let top_hover = active && hover_m.is_some_and(|(mx, my)| my < 26 && mx >= self.view.0 - 80);
            let top_down = active && held && inp.mouse.is_some_and(|(mx, my)| my < 26 && mx >= self.view.0 - 80);
            draw_text(scr, f, self.view.0 - 72, 4, "[菜单]", story::NAME);
            if top_hover && !top_down {
                super::ui::hover_frame(scr, self.view.0 - 80, 1, 80, 22, hc);
            }
        }
        // 已选部队信息
        let sel = match &self.phase {
            Phase::Deploy => self.deploy_sel.and_then(|i| self.deploy_slots.get(i)).and_then(|s| s.cur_person).and_then(|p| self.unit_of(p)),
            Phase::Selected { unit, .. } | Phase::Peek { unit, .. } | Phase::Menu { unit, .. } | Phase::Targeting { unit, .. } | Phase::Moving { unit, .. } | Phase::StratList { unit, .. } | Phase::StratTarget { unit, .. } | Phase::ToolList { unit, .. } | Phase::ToolTarget { unit, .. } => Some(*unit),
            _ => None,
        };
        let mut shown_unit_box = None;
        if let Some(u) = sel.or(self.info_unit.filter(|_| matches!(self.phase, Phase::Deploy | Phase::PlayerIdle) && self.dmg_win.is_none()).map(|x| x.0)) {
            if let Some((ubx, uby)) = self.unit_box_pos(u) {
                self.draw_unit_box(scr, f, u, ubx, uby);
                shown_unit_box = Some((ubx, uby, 404, 96));
            }
        }
        if let Some((u, t)) = self.info_unit {
            self.info_unit = (t > 1 && sel.is_none()).then_some((u, t - 1));
        }
        if matches!(self.phase, Phase::Deploy) {
            let acc = crate::palette::nearest(&scr.pal, [184, 136, 64]);
            let (ox, oy) = (self.view.0 - 232, self.view.1 - 96);
            frame_box(scr, ox, oy, 232, 96);
            for (bi, (bx, by, bw, bh, label, primary)) in [
                (0u8, (ox + 8, oy + 8, 104, 36, "默认部署", false)),
                (1u8, (ox + 120, oy + 8, 104, 36, "随机部署", false)),
                (2u8, (ox + 8, oy + 52, 104, 36, "下一位置", false)),
                (3u8, (ox + 120, oy + 52, 104, 36, "开始战斗", true)),
            ] {
                frame_box(scr, bx, by, bw, bh);
                let down = held && inp.mouse.is_some_and(|(mx, my)| mx >= bx && mx < bx + bw && my >= by && my < by + bh);
                if primary {
                    scr.fill(bx + 3, by + 3, bw - 6, bh - 6, acc);
                    super::sortie::rect(scr, bx + 2, by + 2, bw - 4, bh - 4, story::NAME);
                }
                if !down && self.deploy_hover_btn == Some(bi) {
                    super::ui::hover_frame(scr, bx + 4, by + 4, bw - 8, bh - 8, hc);
                }
                let tw = story::text_width(label);
                let col = if primary { 0x12 } else { story::TEXT };
                if primary {
                    story::draw_text_outlined(scr, f, bx + (bw - tw) / 2, by + 10, label, 0x12, 0x18);
                } else {
                    draw_text(scr, f, bx + (bw - tw) / 2, by + 10, label, col);
                }
            }
        }
        if let Phase::Menu { unit, .. } = &self.phase {
            let (bx, by) = self.menu_pos(*unit);
            let items = self.menu_items(*unit);
            let hi = crate::palette::nearest(&scr.pal, [208, 176, 112]);
            frame_box(scr, bx, by, 120, items.len() as i32 * 30 + 4);
            for (k, (name, ok)) in items.iter().enumerate() {
                let selected = k == self.menu_sel && *ok;
                if selected {
                    scr.fill(bx + 2, by + 2 + k as i32 * 30, 116, 28, hi);
                }
                // 指令图标（原版 CmdIcon.dll：攻击·策略·道具·待机）
                let ci = ["攻击", "策略", "道具", "待机"].iter().position(|x| x == name);
                if let Some(p) = ci.and_then(|i| self.icons.pic(super::icons::COMMAND, i, &scr.pal)) {
                    scr.blit(&p, bx + 10, by + 8 + k as i32 * 30, Some(0));
                }
                draw_text(scr, f, bx + 32, by + 8 + k as i32 * 30, name, if *ok { story::TEXT } else { 27 });
            }
        }
        let draw_popup_scrollbar = |scr: &mut Screen, bx: i32, row_y0: i32, w: i32, n: usize, top: usize, hi: u8| {
            if n <= LIST_VIS {
                return;
            }
            let row_y1 = row_y0 + LIST_VIS as i32 * LIST_ROW_H;
            let sx = bx + w - 24;
            let hm = hover_m.filter(|(mx, my)| *mx >= sx && *mx < sx + 24 && *my >= row_y0 && *my < row_y1);
            let up_h = top > 0 && hm.is_some_and(|(_, my)| my < row_y0 + 20);
            let down_h = top + LIST_VIS < n && hm.is_some_and(|(_, my)| my >= row_y1 - 20);
            let up_d = held && inp.mouse.is_some_and(|(mx, my)| mx >= sx && mx < sx + 24 && my >= row_y0 && my < row_y0 + 20);
            let down_d = held && inp.mouse.is_some_and(|(mx, my)| mx >= sx && mx < sx + 24 && my >= row_y1 - 20 && my < row_y1);
            draw_text(scr, f, sx, row_y0 + 2, "▲", if top > 0 { story::NAME } else { 27 });
            draw_text(scr, f, sx, row_y1 - 18, "▼", if top + LIST_VIS < n { story::NAME } else { 27 });
            if up_h && !up_d {
                super::ui::hover_frame(scr, sx - 2, row_y0 + 1, 22, 18, hc);
            }
            if down_h && !down_d {
                super::ui::hover_frame(scr, sx - 2, row_y1 - 19, 22, 18, hc);
            }
            let th = (row_y1 - row_y0 - 40).max(18);
            scr.fill(sx + 4, row_y0 + 20, 8, th, 31);
            let max_top = n - LIST_VIS;
            let bar_h = ((th as usize * LIST_VIS) / n).max(18) as i32;
            let bar_y = row_y0 + 20 + (((th - bar_h) as usize * top) / max_top) as i32;
            scr.fill(sx + 4, bar_y, 8, bar_h, hi);
            super::sortie::rect(scr, sx + 4, bar_y, 8, bar_h, 0x18);
            if hm.is_some_and(|(_, my)| my >= row_y0 + 20 && my < row_y1 - 20) {
                super::ui::hover_frame(scr, sx + 2, row_y0 + 20, 12, th, hc);
            }
        };
        if let Phase::ToolList { list, .. } = &self.phase {
            let n = list.len();
            let (bx, by, w, h) = self.strat_box(n);
            let hi = crate::palette::nearest(&scr.pal, [208, 176, 112]);
            frame_box(scr, bx, by, w, h);
            draw_text(scr, f, bx + 30, by + 8, "选择道具", story::NAME);
            if n > LIST_VIS {
                let info = format!("{}/{}", (self.list_sel + 1).min(n), n);
                let rw = story::text_width(&info);
                draw_text(scr, f, bx + w - 12 - rw, by + 8, &info, story::TEXT);
            }
            scr.fill(bx + 8, by + 27, w - 16, 1, 24);
            let row_y0 = by + 30;
            let rpad = if n > LIST_VIS { 30 } else { 12 };
            let top = self.list_top.min(n.saturating_sub(LIST_VIS));
            for (k, &inv) in list.iter().enumerate().skip(top).take(LIST_VIS) {
                let ry = row_y0 + (k - top) as i32 * LIST_ROW_H;
                if k == self.list_sel {
                    scr.fill(bx + 6, ry, w - 6 - rpad, LIST_ROW_H - 2, hi);
                }
                let it = self.inventory[inv].0;
                let cnt = self.inventory.iter().filter(|x| x.0 == it).count();
                if let Some(p) = self.icons.item(&self.items, it, &scr.pal) {
                    scr.blit(&p, bx + 10, ry + 3, Some(0));
                }
                draw_text(scr, f, bx + 30, ry + 4, &crate::officer::item_name(&self.items, it), story::TEXT);
                let cs = format!("×{cnt}");
                let cw = story::text_width(&cs);
                draw_text(scr, f, bx + w - rpad - 4 - cw, ry + 4, &cs, story::TEXT);
            }
            draw_popup_scrollbar(scr, bx, row_y0, w, n, top, hi);
        }
        if let Phase::StratList { unit, list, .. } = &self.phase {
            let n = list.len();
            let (bx, by, w, h) = self.strat_box(n);
            let hi = crate::palette::nearest(&scr.pal, [208, 176, 112]);
            frame_box(scr, bx, by, w, h);
            draw_text(scr, f, bx + 30, by + 8, "选择策略", story::NAME);
            let mp = self.units[*unit].mp;
            let max_mp = self.units[*unit].off.mp_max(&self.items) as i32;
            let mps = format!("MP {mp}/{max_mp}");
            let mpw = story::text_width(&mps);
            draw_text(scr, f, bx + w - 12 - mpw, by + 8, &mps, story::TEXT);
            scr.fill(bx + 8, by + 27, w - 16, 1, 24);
            let row_y0 = by + 30;
            let rpad = if n > LIST_VIS { 30 } else { 12 };
            let top = self.list_top.min(n.saturating_sub(LIST_VIS));
            for (k, sid) in list.iter().enumerate().skip(top).take(LIST_VIS) {
                let ry = row_y0 + (k - top) as i32 * LIST_ROW_H;
                if k == self.list_sel {
                    scr.fill(bx + 6, ry, w - 6 - rpad, LIST_ROW_H - 2, hi);
                }
                if let Some(st) = self.strat(*sid) {
                    let need = self.strat_mp(*unit, *sid);
                    let col = if self.strat_available(*unit, *sid) { story::TEXT } else { 27 };
                    // 策略图标（原版 MgcIcon.dll，系别编号）
                    if let Some(p) = self.icons.pic(super::icons::MAGIC, st.cat as usize * 2, &scr.pal) {
                        scr.blit(&p, bx + 10, ry + 3, Some(0));
                    }
                    draw_text(scr, f, bx + 30, ry + 4, &st.name, col);
                    let ns = format!("MP {:>2}", need);
                    let nw = story::text_width(&ns);
                    draw_text(scr, f, bx + w - rpad - 4 - nw, ry + 4, &ns, col);
                }
            }
            draw_popup_scrollbar(scr, bx, row_y0, w, n, top, hi);
        }
        if let Some((m, _)) = &self.message {
            let mw = (story::text_width(m) + 32).max(220).min(self.view.0 - 20);
            let mx = self.view.0 / 2 - mw / 2;
            let mut avoid: Vec<(i32, i32, i32, i32)> = Vec::with_capacity(4);
            if let Some(r) = shown_unit_box {
                avoid.push(r);
            }
            if !self.deploy_slots.is_empty() {
                avoid.push((0, self.view.1 - 96, self.view.0, 96));
            }
            match &self.phase {
                Phase::Menu { unit, .. } => {
                    let (bx, by) = self.menu_pos(*unit);
                    avoid.push((bx, by, 120, self.menu_items(*unit).len() as i32 * 30 + 4));
                }
                Phase::StratList { list, .. } => avoid.push(self.strat_box(list.len())),
                Phase::ToolList { list, .. } => avoid.push(self.strat_box(list.len())),
                Phase::Selected { .. } | Phase::Targeting { .. } | Phase::StratTarget { .. } | Phase::ToolTarget { .. } => {
                    if self.cursor.1 * CELL - self.cam.1 >= self.view.1 - 100 || self.hover_cell.is_some_and(|(_, cy)| cy * CELL - self.cam.1 >= self.view.1 - 100) {
                        avoid.push((0, self.view.1 - 140, self.view.0, 140));
                    }
                }
                _ => {}
            }
            let my = [self.view.1 - 40, self.view.1 - 136, TOP_BAR + 10, 132, self.view.1 / 2]
                .into_iter()
                .find(|&cy| !avoid.iter().any(|&(ax, ay, aw, ah)| mx < ax + aw + 4 && mx + mw > ax - 4 && cy < ay + ah + 4 && cy + 32 > ay - 4))
                .unwrap_or(132);
            frame_box(scr, mx, my, mw, 32);
            draw_text(scr, f, mx + 16, my + 8, m, story::TEXT);
        }
        match &self.phase {
            Phase::TurnBanner { side, t } if *side != Side::Ally && self.banner.is_some() && self.intro.is_none() => {
                // 原版 FUN_0044cc86：用棋盘覆盖地图（我军 0x2d / 敌军 0x3f），中央大字
                // 层 (2, 0x2a·0x3a) (1, 0x24·0x35) 上 0x12。我军在 10 单位后于下方显示“第 n 回合”(2, 0x1f) (1, 0x18)
                let enemy = *side == Side::Enemy;
                let tint = if enemy { 0x3f } else { 0x2d };
                for i in 0..(self.view.0 * self.view.1) as u32 {
                    scr.glaze_px(i, tint);
                }
                if let Some((m1, m2)) = &self.banner {
                    let (cx, cy) = (self.view.0 / 2, self.view.1 / 2);
                    let draw = |scr: &mut Screen, m: &super::duel::Mask, y: i32, layers: [(i32, u8); 3]| {
                        scr.big_text(m, cx - m.w / 2, y, &layers);
                    };
                    draw(scr, m1, cy - m1.h / 2, if enemy { [(2, 0x3a), (1, 0x35), (0, 0x12)] } else { [(2, 0x2a), (1, 0x24), (0, 0x12)] });
                    if let (Some(m2), true) = (m2, *t >= 15) {
                        // 将文字格上方下移 16 + 2h 居中 → 中央在下方 8 + h
                        draw(scr, m2, cy + 8 + m1.h - m2.h / 2, [(2, 0x1f), (1, 0x18), (0, 0x12)]);
                    }
                }
            }
            Phase::Over { won, .. } => {
                let s = if *won { "胜利！" } else { "失败……" };
                let (ox, oy) = (self.view.0 / 2 - 80, self.view.1 / 2 - 40);
                frame_box(scr, ox, oy, 160, 60);
                draw_text(scr, f, ox + 56, oy + 22, s, story::NAME);
            }
            _ => {}
        }
        if let Some(f) = &self.fx {
            f.render(scr, self.cam);
        }
        // 策略数字（原版 FUN_0042459c → FUN_00451ad1：全角描边数字，HP 0x12·MP 0x45·边框 0x18，直到演出结束）
        for &(i, v, mp) in &self.cast_nums {
            let un = &self.units[i];
            let s: String = v.to_string().chars().map(|c| char::from_u32(0xFF10 + c.to_digit(10).unwrap_or(0)).unwrap_or(c)).collect();
            let (x, y) = (un.x * CELL - self.cam.0, un.y * CELL - self.cam.1);
            story::draw_text_outlined(scr, f, x, y, &s, if mp { 0x45 } else { 0x12 }, 0x18);
        }
        // 全图（原版 FUN_0044c8e8：缩小图 + 部队 4×4 点 — 曹操军 0x2A，友军 0xAD，敌 0xAC — + 可见范围）
        if let (Some(m), Some((x, y, w, h))) = (&self.minimap, self.minimap_rect()) {
            scr.fill(x - 2, y - 2, w + 4, h + 4, self.col[6]);
            scr.blit(m, x, y, None);
            for u in self.units.iter().filter(|u| u.visible && u.hp > 0) {
                let c = match u.side {
                    Side::Player => 0x2A,
                    Side::Ally => 0xAD,
                    Side::Enemy => 0xAC,
                };
                scr.fill(x + u.x * 6 + 1, y + u.y * 6 + 1, 4, 4, c);
            }
            if !self.deploy_slots.is_empty() {
                let c_free = 254u8;
                for (idx, s) in self.deploy_slots.iter().enumerate() {
                    if s.hidden && !s.fixed {
                        scr.fill(x + s.x * 6 + 1, y + s.y * 6 + 1, 4, 4, c_free);
                    }
                    if self.deploy_sel == Some(idx) && ui_blink {
                        scr.fill(x + s.x * 6, y + s.y * 6, 6, 6, 0x12);
                    }
                }
            }
            let (vx, vy) = (x + self.cam.0 * 6 / CELL, y + self.cam.1 * 6 / CELL);
            let (vw, vh) = (self.view.0 * 6 / CELL, self.view.1 * 6 / CELL);
            let c = self.col[4];
            scr.fill(vx, vy, vw.min(w), 1, c);
            scr.fill(vx, vy + vh.min(h) - 1, vw.min(w), 1, c);
            scr.fill(vx, vy, 1, vh.min(h), c);
            scr.fill(vx + vw.min(w) - 1, vy, 1, vh.min(h), c);
            if let Some((mx, my)) = self.map_cur {
                let px = x + (mx * 6).clamp(0, (w - 6).max(0));
                let py = y + (my * 6).clamp(0, (h - 6).max(0));
                let kc = if ui_blink { 0x12 } else { self.col[4] };
                scr.fill(px, py, 6, 6, kc);
            }
        }
        if self.intro.is_some() {
            // 原版 FUN_0044db19：全图覆盖暗色棋盘（FUN_00453cca 0x1f）+“作战开始”（原版字符串 0x498a04，层 2·1·上）
            // （棋盘在手机放大时糊成一片，故像移动范围一样各半混合）
            for i in 0..(self.view.0 * self.view.1) as u32 {
                scr.glaze_px(i, 0x1f);
            }
            if let Some(m) = &self.intro_mask {
                scr.big_text(m, self.view.0 / 2 - m.w / 2, self.view.1 / 2 - m.h / 2, &[(2, 0x18), (1, 0x15), (0, 0x12)]);
            }
        }
        // 伤害·恢复窗
        // 升级通知窗（原版 FUN_00431a4d：中央，宽 = 按字数适配的 32 单位，高 48，文字 0xAC）
        if let Some(m) = self.lvup.as_ref().filter(|l| l.t >= 27).and_then(|l| l.msgs.front()) {
            let n = encoding_rs::GBK.encode(m).0.len();
            let chars = n.div_ceil(2);
            let (units, pad) = if chars % 2 == 0 { ((chars / 2 + 1).max(2), 16) } else { ((chars / 2 + 2).max(2), 24) };
            let x = self.view.0 / 2 - units as i32 * 16;
            let y = self.view.1 / 2 - 48;
            story::frame_box(scr, x, y, units as i32 * 32, 48);
            draw_text(scr, f, x + pad, y + 16, m, 0xAC);
        }
        // 装备升级：通知 → 结果窗（原版 FUN_004087df）
        if let Some(g) = self.gear_anim {
            if g.t >= g.msg_at() && g.t < g.win_at() {
                let m = if g.slot == 0 { "武器等级提升！" } else { "防具等级提升！" };
                let cx = self.view.0 / 2;
                let cy = self.view.1 / 2;
                let x = cx - 96;
                story::frame_box(scr, x, cy - 48, 192, 48);
                draw_text(scr, f, x + 96 - story::text_width(m) / 2, cy - 32, m, 0xAC);
            } else if g.t >= g.win_at() {
                let (cx, cy) = (self.view.0 / 2, self.view.1 / 2);
                let (wx, wy) = (cx - 0x80, cy - 0x30);
                story::frame_box(scr, wx, wy, 256, 96);
                if let Some(ic) = self.icons.item_big(&self.items, g.id, &scr.pal) {
                    scr.blit(&ic, cx - 0x70, cy - 0x20, Some(0));
                }
                let col = |n: i32| wx + n * 8;
                let bytes = |s: &str| encoding_rs::GBK.encode(s).0.len() as i32;
                let name = crate::officer::item_name(&self.items, g.id);
                draw_text(scr, f, col(9), cy - 0x24, &name, story::TEXT);
                draw_text(scr, f, col(11 + bytes(&name)), cy - 0x24, &format!("Lv {}", g.lv), story::TEXT);
                let who = self.unit_display_name(self.units[g.u].person);
                draw_text(scr, f, col(9), cy - 0xC, &who, 0x3A);
                draw_text(scr, f, col(10 + bytes(&who)), cy - 0xC, "装备中", story::TEXT);
                let label = if g.slot == 1 { "防御力" } else if crate::officer::item_stat(&self.items, g.id) == Some(2) { "精神力" } else { "攻击力" };
                draw_text(scr, f, col(6), cy + 0x14, label, story::TEXT);
                let p = |lv: u8| crate::officer::item_power(&self.items, g.id, lv);
                draw_text(scr, f, col(14), cy + 0x14, &format!("+{} ->", p(g.lv.saturating_sub(1))), story::TEXT);
                draw_text(scr, f, col(22), cy + 0x14, &format!("+{}", p(g.lv)), 0x2A);
            }
        }
        if let Some(w) = self.dmg_win.clone() {
            self.draw_dmg_win(scr, f, &w);
        }
        if let Some(d) = &self.duel {
            d.render(scr, f, &self.mark);
        }
        // 战斗菜单
        if let Phase::Sys { list, .. } = &self.phase {
            let hi = crate::palette::nearest(&scr.pal, [208, 176, 112]);
            list.render(scr, f, hi);
        }
        self.ui.cam = self.cam;
        self.ui.render_overlay(scr, Some(f), tick);
    }

    /// 原版计量条（FUN_0045317f）：宽 128·高 8，底 31 号，填充为 MARK 8×8 花纹（HP 0x80，MP 0x40，经验 0x140）
    fn gauge(&self, scr: &mut Screen, x: i32, y: i32, pat: usize, v: i32, max: i32) {
        scr.fill(x, y, 128, 8, 31);
        let w = if max > 0 { (v.max(0) * 100 / max * 128 / 100).min(128) } else { 0 };
        for yy in 0..8 {
            let c = self.mark.get(pat + yy as usize * 8).copied().unwrap_or(18);
            scr.fill(x, y + yy, w, 1, c);
        }
    }

    /// MARK 的一张图像（0 = 透明）
    fn mark_pic(&self, scr: &mut Screen, off: usize, w: i32, h: i32, x: i32, y: i32) {
        for yy in 0..h {
            for xx in 0..w {
                let c = self.mark.get(off + (yy * w + xx) as usize).copied().unwrap_or(0);
                if c != 0 {
                    scr.fill(x + xx, y + yy, 1, 1, c);
                }
            }
        }
    }

    fn center_list(&self, mut l: super::ui::ListBox) -> super::ui::ListBox {
        l.x = (self.view.0 - l.w) / 2;
        l
    }

    /// 原版战斗菜单（资源菜单：武将一览·持有物品一览·地形信息一览·胜利条件·未行动部队搜索·回合结束）
    fn sys_menu(&self) -> Phase {
        let mut l = self.center_list(super::ui::ListBox::new("菜单", 240));
        l.y = 80;
        let started_turn = self.deploy_slots.is_empty();
        for (k, t) in ["武将一览", "持有道具一览", "地形信息一览", "胜利条件", "战斗奖励", "查找未行动部队", "结束回合"].into_iter().enumerate() {
            l.push(t, "", k < 5 || started_turn);
        }
        Phase::Sys { kind: 0, list: Box::new(l), units: Vec::new() }
    }

    /// 结束回合二次确认（默认焦点在取消）。未行动提示并入标题，窗口内只有确认·取消两行按钮。
    /// quick = 战场右键·长按空白打开（取消回战场）；否则从菜单打开（取消回菜单）。
    fn sys_end_confirm(&self, quick: bool) -> Phase {
        let waiting = self.alive(Side::Player).filter(|&i| !self.units[i].acted).count();
        let title = if waiting > 0 {
            format!("结束回合（还有 {waiting} 支部队未行动）")
        } else {
            "结束回合（所有我方部队已行动）".into()
        };
        let mut l = self.center_list(super::ui::ListBox::new(&title, 300));
        l.y = 140;
        l.push("确认结束回合", "", true);
        l.push("取消", "", true);
        l.sel = 1;
        Phase::Sys { kind: if quick { 11 } else { 10 }, list: Box::new(l), units: Vec::new() }
    }

    fn sys_deploy_menu(&self) -> Phase {
        let mut l = self.center_list(super::ui::ListBox::new("出击部署", 220));
        l.y = 120;
        for t in ["开始战斗", "随机部署", "默认部署", "下一位置", "继续部署"] {
            l.push(t, "", true);
        }
        Phase::Sys { kind: 9, list: Box::new(l), units: Vec::new() }
    }

    pub fn idle_phase(&self) -> Phase {
        if self.deploy_slots.is_empty() {
            Phase::PlayerIdle
        } else {
            Phase::Deploy
        }
    }

    fn deploy_btn_at(&self, mx: i32, my: i32) -> Option<u8> {
        let (ox, oy) = (self.view.0 - 232, self.view.1 - 96);
        for (bi, (x, y, w, h)) in [
            (0u8, (ox + 8, oy + 8, 104, 36)),
            (1u8, (ox + 120, oy + 8, 104, 36)),
            (2u8, (ox + 8, oy + 52, 104, 36)),
            (3u8, (ox + 120, oy + 52, 104, 36)),
        ] {
            if mx >= x && mx < x + w && my >= y && my < y + h {
                return Some(bi);
            }
        }
        None
    }

    pub fn focus_deploy(&mut self, x: i32, y: i32) {
        let (x0, x1, y0, y1) = self.cam_bounds();
        self.cam.0 = (x * CELL + CELL / 2 - self.view.0 / 2).clamp(x0, x1);
        self.cam.1 = (y * CELL + CELL / 2 - (self.view.1 - 104) / 2).clamp(y0, y1);
    }

    fn deploy_unit_at(&self, c: (i32, i32)) -> Option<usize> {
        if self.deploy_slots.is_empty() {
            return None;
        }
        self.deploy_slots
            .iter()
            .find(|s| s.x == c.0 && s.y == c.1)
            .and_then(|s| s.cur_person)
            .and_then(|p| self.sortie_unit(p))
    }

    /// 战斗开始前布置阶段准备：若有可更换的非固定武将·位置则返回 true 并进入 Phase::Deploy
    pub fn start_deploy(&mut self, forced_pids: &[usize], max_slots: usize) -> bool {
        if std::env::var("EKD5_NODEPLOY").is_ok() {
            return false;
        }
        let mut slots = Vec::new();
        for (k, &pid) in self.sortie.iter().enumerate() {
            let Some(u) = self.sortie_unit(pid) else { continue };
            let un = &self.units[u];
            let fixed = pid == 0 || forced_pids.contains(&pid) || self.s0_scripted_pids.contains(&pid);
            slots.push(DeploySlot {
                sortie_idx: k,
                x: un.x,
                y: un.y,
                dir: un.dir,
                hidden: !un.visible,
                fixed,
                default_person: Some(pid),
                cur_person: Some(pid),
            });
        }
        let cap = max_slots.min(15);
        if self.sortie.len() < cap {
            for k in self.sortie.len()..cap {
                if !self.slot_used.get(k).copied().unwrap_or(false) {
                    continue;
                }
                let (mut x, mut y) = self.slot_pos.get(k).copied().unwrap_or_else(|| self.slots.get(k).copied().unwrap_or((0, 0)));
                let hidden = self.slot_cur_hidden.get(k).copied().unwrap_or(false);
                let dir = self.slot_dir.get(k).copied().unwrap_or(0);
                if !hidden && (self.occupied(x, y) || slots.iter().any(|s| !s.hidden && s.x == x && s.y == y)) {
                    let mut found = None;
                    for d in [(0, -1), (1, 0), (0, 1), (-1, 0), (-1, -1), (1, -1), (1, 1), (-1, 1)] {
                        let (nx, ny) = (x + d.0, y + d.1);
                        if nx >= 0
                            && ny >= 0
                            && nx < self.cols
                            && ny < self.rows
                            && !self.occupied(nx, ny)
                            && !slots.iter().any(|s| !s.hidden && s.x == nx && s.y == ny)
                        {
                            found = Some((nx, ny));
                            break;
                        }
                    }
                    let Some(pos) = found else { continue };
                    (x, y) = pos;
                }
                while self.sortie.len() <= k {
                    self.sortie.push(usize::MAX);
                }
                slots.push(DeploySlot {
                    sortie_idx: k,
                    x,
                    y,
                    dir,
                    hidden,
                    fixed: false,
                    default_person: None,
                    cur_person: None,
                });
            }
        }
        let mov_officers = slots.iter().filter(|s| !s.fixed && s.default_person.is_some()).count();
        let mov_slots = slots.iter().filter(|s| !s.fixed).count();
        if mov_officers == 0 || mov_slots < 2 {
            return false;
        }
        self.deploy_slots = slots;
        self.deploy_sel = None;
        self.deploy_focus_idx = 0;
        self.deploy_hover_btn = None;
        if let Some(first) = self.deploy_slots.iter().find(|s| !s.fixed && s.cur_person.is_some()).or_else(|| self.deploy_slots.first()).cloned() {
            self.cursor = (first.x, first.y);
            self.focus_deploy(first.x, first.y);
            if let Some(u) = first.cur_person.and_then(|p| self.sortie_unit(p)) {
                self.info_unit = Some((u, 180));
            }
        }
        self.phase = Phase::Deploy;
        true
    }

    fn can_occupy_slot(&self, pid: Option<usize>, slot: &DeploySlot) -> bool {
        let Some(pid) = pid else { return true };
        let Some(u) = self.sortie_unit(pid) else { return false };
        slot.hidden || self.move_cost_of(u, slot.x, slot.y).is_some()
    }

    pub fn apply_deploy_slots(&mut self) {
        let snap = self.deploy_slots.clone();
        for s in &snap {
            while self.sortie.len() <= s.sortie_idx {
                self.sortie.push(usize::MAX);
            }
            self.sortie[s.sortie_idx] = s.cur_person.unwrap_or(usize::MAX);
            if let Some(u) = s.cur_person.and_then(|p| self.sortie_unit(p)) {
                let un = &mut self.units[u];
                un.x = s.x;
                un.y = s.y;
                un.px = (s.x * CELL) as f32;
                un.py = (s.y * CELL) as f32;
                un.dir = s.dir;
                un.visible = !s.hidden;
                un.fade = 16;
                un.path.clear();
            }
        }
        self.ai_dirty = true;
    }

    pub fn try_swap_deploy(&mut self, a: usize, b: usize) -> bool {
        if a == b || a >= self.deploy_slots.len() || b >= self.deploy_slots.len() {
            self.deploy_sel = None;
            return false;
        }
        if self.deploy_slots[a].fixed || self.deploy_slots[b].fixed {
            self.sounds.push("SE01.WAV".into());
            self.message = Some(("固定部署的武将无法移动".into(), 45));
            return false;
        }
        let pa = self.deploy_slots[a].cur_person;
        let pb = self.deploy_slots[b].cur_person;
        if !self.can_occupy_slot(pa, &self.deploy_slots[b]) || !self.can_occupy_slot(pb, &self.deploy_slots[a]) {
            self.sounds.push("SE01.WAV".into());
            self.message = Some(("该兵种无法站立的地形".into(), 50));
            return false;
        }
        self.deploy_slots[a].cur_person = pb;
        self.deploy_slots[b].cur_person = pa;
        self.deploy_sel = None;
        self.apply_deploy_slots();
        let (bx, by) = (self.deploy_slots[b].x, self.deploy_slots[b].y);
        self.cursor = (bx, by);
        if let Some(u) = self.deploy_slots[b].cur_person.and_then(|p| self.sortie_unit(p)) {
            self.info_unit = Some((u, 180));
        }
        self.sounds.push("SE02.WAV".into());
        true
    }

    pub fn reset_deploy_default(&mut self) {
        for s in &mut self.deploy_slots {
            s.cur_person = s.default_person;
        }
        self.deploy_sel = None;
        self.apply_deploy_slots();
        self.sounds.push("SE02.WAV".into());
        self.message = Some(("已按原出击顺序部署".into(), 45));
    }

    pub fn randomize_deploy(&mut self) {
        let mov: Vec<usize> = (0..self.deploy_slots.len()).filter(|&i| !self.deploy_slots[i].fixed).collect();
        if mov.len() < 2 {
            return;
        }
        self.rng = self.rng.wrapping_add(self.anim_tick.wrapping_mul(0x9E37_79B9) | 1);
        let prev: Vec<Option<usize>> = mov.iter().map(|&i| self.deploy_slots[i].cur_person).collect();
        let mut chosen = prev.clone();
        let can_differ = {
            let mut distinct = prev.clone();
            distinct.dedup();
            distinct.len() >= 2
        };
        for attempt in 0..48 {
            let mut cand = prev.clone();
            for i in (1..cand.len()).rev() {
                let j = self.rand((i + 1) as i32) as usize;
                cand.swap(i, j);
            }
            let valid = mov.iter().zip(&cand).all(|(&si, &pid)| self.can_occupy_slot(pid, &self.deploy_slots[si]));
            if valid {
                chosen = cand;
                if !can_differ || chosen != prev || attempt >= 40 {
                    break;
                }
            }
        }
        for (&si, pid) in mov.iter().zip(chosen) {
            self.deploy_slots[si].cur_person = pid;
        }
        self.deploy_sel = None;
        self.apply_deploy_slots();
        self.sounds.push("SE02.WAV".into());
        self.message = Some(("已排除固定武将进行随机部署".into(), 45));
    }

    pub fn cycle_deploy_focus(&mut self) {
        let mov: Vec<usize> = (0..self.deploy_slots.len()).filter(|&i| !self.deploy_slots[i].fixed).collect();
        if mov.is_empty() {
            return;
        }
        self.deploy_focus_idx = (self.deploy_focus_idx + 1) % mov.len();
        let si = mov[self.deploy_focus_idx];
        let (x, y, pid) = (self.deploy_slots[si].x, self.deploy_slots[si].y, self.deploy_slots[si].cur_person);
        self.cursor = (x, y);
        self.focus_deploy(x, y);
        if let Some(u) = pid.and_then(|p| self.sortie_unit(p)) {
            self.info_unit = Some((u, 180));
        }
        self.sounds.push("SE02.WAV".into());
    }

    pub fn finish_deploy(&mut self) {
        self.apply_deploy_slots();
        self.deploy_slots.clear();
        self.deploy_sel = None;
        self.deploy_hover_btn = None;
        if let Some(u) = self.sortie_unit(0).filter(|&u| self.units[u].visible && self.units[u].hp > 0).or_else(|| self.alive(Side::Player).next()) {
            let (x, y) = (self.units[u].x, self.units[u].y);
            self.cursor = (x, y);
            self.focus(x, y);
        }
        if self.pending_intro && self.intro_mask.is_some() {
            self.pending_intro = false;
            self.intro = Some(0);
        }
        self.sounds.push("SE02.WAV".into());
        self.phase = Phase::TurnBanner { t: 0, side: Side::Player };
    }

    fn sys_units(&self) -> Phase {
        let mut l = self.center_list(super::ui::ListBox::new("武将一览", 520));
        l.y = 20;
        l.visible = 14;
        let mut units = Vec::new();
        for side in [Side::Player, Side::Ally, Side::Enemy] {
            for i in self.alive(side) {
                let u = &self.units[i];
                let name = self.unit_display_name(u.person);
                let job = self.job_names.get(u.job as usize).cloned().unwrap_or_default();
                let tag = match side {
                    Side::Player => if u.acted { "我军 ·" } else { "我军" },
                    Side::Ally => "友军",
                    Side::Enemy => "敌军",
                };
                l.push(format!("{tag} {name}"), format!("{job} Lv{:2} HP{:3}/{:3} MP{:3}", u.level, u.hp, u.max_hp, u.mp), true);
                units.push(i);
            }
        }
        l.footer = "选择后移动到该武将 · 取消返回菜单".into();
        Phase::Sys { kind: 1, list: Box::new(l), units }
    }

    fn sys_items(&self) -> Phase {
        let mut l = self.center_list(super::ui::ListBox::new("持有道具一览", 420));
        l.y = 30;
        let mut ids = Vec::new();
        for &(it, lv) in &self.inventory {
            let s = crate::officer::item_stat(&self.items, it).map_or(String::new(), |_| format!("Lv{lv}"));
            l.push(crate::officer::item_name(&self.items, it), s, false);
            ids.push(it);
        }
        if ids.is_empty() {
            l.push("（无）", "", false);
        }
        l.icons = ids.iter().map(|&i| self.icons.item(&self.items, i, &self.pal_cache)).collect();
        l.footer = "取消返回菜单".into();
        Phase::Sys { kind: 2, list: Box::new(l), units: Vec::new() }
    }

    fn sys_terrain(&self) -> Phase {
        // 对此地图上的每种地形：以曹操军武将们（不同职业）为基准取地形效果·移动消耗
        let mut l = self.center_list(super::ui::ListBox::new("地形信息一览", 560));
        l.y = 20;
        l.visible = 14;
        let mut seen: Vec<u8> = self.terrain.clone();
        seen.sort();
        seen.dedup();
        let mut jobs: Vec<(String, u8)> = Vec::new();
        for i in self.alive(Side::Player) {
            let j = self.units[i].job;
            if !jobs.iter().any(|x| x.1 / 3 == j / 3) && jobs.len() < 3 {
                jobs.push((self.job_names.get(j as usize).cloned().unwrap_or_default(), j));
            }
        }
        let head: Vec<String> = jobs.iter().map(|j| j.0.clone()).collect();
        l.title = format!("地形信息一览   {}", head.join(" / "));
        for t in seen {
            let name = self.terrain_names.get(t as usize).cloned().unwrap_or_else(|| format!("地形{t}"));
            let cols: Vec<String> = jobs
                .iter()
                .map(|(_, j)| {
                    let row = Self::move_row(*j);
                    let eff = self.terrain_tab.get(row * 60 + (t as usize).min(29)).map_or(0, |&v| v as i32 * 10);
                    match self.terrain_tab.get(row * 60 + 30 + (t as usize).min(29)) {
                        Some(&0xFF) | None => format!("{eff:3}% ×"),
                        Some(&c) => format!("{eff:3}% {c}"),
                    }
                })
                .collect();
            l.push(name, cols.join("  "), false);
        }
        l.footer = "效果 % · 移动消耗（× 不可通行） · 取消返回菜单".into();
        Phase::Sys { kind: 3, list: Box::new(l), units: Vec::new() }
    }

    fn sys_victory(&self) -> Phase {
        let mut l = self.center_list(super::ui::ListBox::new("胜利条件", 460));
        l.y = 60;
        let t = if self.victory_text.is_empty() { self.objective.clone() } else { self.victory_text.clone() };
        for line in t.split('\n') {
            l.push(line.to_string(), "", false);
        }
        l.footer = "取消返回菜单".into();
        Phase::Sys { kind: 4, list: Box::new(l), units: Vec::new() }
    }

    /// 原版 FUN_00407b47：用于显示部队的名称（去掉末尾编号 0..9，例："黄巾贼01" → "黄巾贼"）
    fn unit_display_name(&self, person: usize) -> String {
        self.names.get(person).map_or("", |s| s.as_str()).chars().filter(|c| !c.is_ascii_digit()).collect()
    }

    /// 伤害·恢复窗（原版 FUN_00452964：友军·敌 4×2 格 — 名字边框色 0xAD/0xAC，HP·MP /
    /// FUN_00452016：曹操军 4×3 格 — 名字边框 0x2A，HP·MP·经验 + 武器·防具经验）。部队右侧旁
    fn draw_dmg_win(&self, scr: &mut Screen, f: &Font, w: &DmgWin) {
        let un = &self.units[w.u];
        let player = un.side == Side::Player;
        let (vw, vh) = (scr.w as i32, scr.h as i32);
        let (ww, wh) = (192, if player { 144 } else { 96 });
        let (ux, uy) = (un.x * CELL - self.cam.0, un.y * CELL - self.cam.1);
        let wx = if ux + CELL + 8 + ww <= vw { ux + CELL + 8 } else { (ux - ww - 8).max(0) };
        let wy = uy.clamp(60, vh - wh);
        frame_box(scr, wx, wy, ww, wh);
        let nc = match un.side {
            Side::Player => 0x2A,
            Side::Ally => 0xAD,
            Side::Enemy => 0xAC,
        };
        let name = self.unit_display_name(un.person);
        story::draw_text_outlined(scr, f, wx + 8, wy + 8, &name, 0x12, nc);
        // 原版 MoveToXY(local_18 + 9) = wx + 80, MoveToXY(local_18 + 14) = wx + 120（Lv 两位与兵种名绝不重叠）
        draw_text(scr, f, wx + 80, wy + 8, &format!("Lv{:2}", un.level), story::TEXT);
        let job = self.job_names.get(un.job as usize).cloned().unwrap_or_default();
        draw_text(scr, f, wx + 120, wy + 8, &job, story::TEXT);
        let hp = w.at(w.hp);
        self.mark_pic(scr, 0x180, 24, 24, wx + 8, wy + 32);
        draw_text(scr, f, wx + 64, wy + 30, &format!("{hp:3}/{:3}", un.max_hp), story::TEXT);
        self.gauge(scr, wx + 40, wy + 48, 0x80, hp, un.max_hp);
        let mp = w.at(w.mp);
        self.mark_pic(scr, 0x3C0, 24, 24, wx + 8, wy + 56);
        let mp_max = un.off.mp_max(&self.items) as i32;
        draw_text(scr, f, wx + 64, wy + 54, &format!("{mp:3}/{mp_max:3}"), story::TEXT);
        self.gauge(scr, wx + 40, wy + 72, 0x40, mp, mp_max);
        if player {
            let ex_max = un.level >= 50 || un.off.exp == 0xFF;
            let ex = if ex_max { 100 } else { w.at(w.ex) };
            self.mark_pic(scr, 0x600, 24, 24, wx + 8, wy + 80);
            let ex_txt = if ex_max { "    MAX".to_string() } else { format!("{ex:3}/100") };
            draw_text(scr, f, wx + 64, wy + 78, &ex_txt, story::TEXT);
            self.gauge(scr, wx + 40, wy + 96, 0x140, ex, 100);
            // 武器·防具经验（1998 中文版偏移 +0x300：0x1A9C0 剑 / 0x1AAC0 铠甲，16×16）
            if let Some((wid, lv)) = un.off.weapon {
                self.mark_pic(scr, 0x1A9C0, 16, 16, wx + 16, wy + 112);
                let full = lv >= Officer::gear_max(&self.items, wid) || un.off.gear_exp[0] == 0xFF;
                let gt = if full { format!("Lv{lv} MAX") } else { format!("Lv{lv} {:2}", w.at(w.wex)) };
                draw_text(scr, f, wx + 36, wy + 112, &gt, story::TEXT);
            }
            if let Some((aid, lv)) = un.off.armor {
                self.mark_pic(scr, 0x1AAC0, 16, 16, wx + 104, wy + 112);
                let full = lv >= Officer::gear_max(&self.items, aid) || un.off.gear_exp[1] == 0xFF;
                let gt = if full { format!("Lv{lv} MAX") } else { format!("Lv{lv} {:2}", w.at(w.aex)) };
                draw_text(scr, f, wx + 124, wy + 112, &gt, story::TEXT);
            }
        }
        if let Some(note) = &w.note {
            let tw = story::text_width(note);
            let nx = (ux + 24 - tw / 2).clamp(4, 636 - tw);
            let ny = (uy - 18).max(26);
            story::draw_text_outlined(scr, f, nx, ny, note, 251, 0x18);
        }
    }

    /// 部队信息窗（原版 FUN_0044261e / FUN_0044250b：阵营色边框名字 + 兵种 + Lv，心·羽计量条，地形图）
    fn draw_unit_box(&self, scr: &mut Screen, f: &Font, u: usize, bx: i32, by: i32) {
        let un = &self.units[u];
        frame_box(scr, bx, by, 404, 96);
        let nc = match un.side {
            Side::Player => 0x2A,
            Side::Ally => 0xAD,
            Side::Enemy => 0xAC,
        };
        let name = self.unit_display_name(un.person);
        let job = self.job_names.get(un.job as usize).cloned().unwrap_or_default();
        story::draw_text_outlined(scr, f, bx + 12, by + 8, &name, 0x12, nc);
        draw_text(scr, f, bx + 92, by + 8, &job, story::TEXT);
        draw_text(scr, f, bx + 168, by + 8, &format!("Lv{:2}", un.level), story::TEXT);
        self.mark_pic(scr, 0x180, 24, 24, bx + 8, by + 28);
        self.gauge(scr, bx + 40, by + 36, 0x80, un.hp, un.max_hp);
        draw_text(scr, f, bx + 176, by + 32, &format!("{:3}/{:3}", un.hp.max(0), un.max_hp), story::TEXT);
        self.mark_pic(scr, 0x3C0, 24, 24, bx + 8, by + 54);
        let mp_max = un.off.mp_max(&self.items) as i32;
        self.gauge(scr, bx + 40, by + 62, 0x40, un.mp, mp_max);
        draw_text(scr, f, bx + 176, by + 58, &format!("{:3}/{mp_max:3}", un.mp.max(0)), story::TEXT);
        // 经验
        let ex_max = un.level >= 50 || un.off.exp == 0xFF;
        let ex_val = if un.side != Side::Player { 0 } else if ex_max { 100 } else { un.off.exp as i32 };
        self.gauge(scr, bx + 40, by + 84, 0x140, ex_val, 100);
        draw_text(scr, f, bx + 12, by + 78, "EXP", story::TEXT);
        let ex_txt = if un.side != Side::Player { "   ---".to_string() } else if ex_max { "   MAX".to_string() } else { format!("{ex_val:3}/100") };
        draw_text(scr, f, bx + 176, by + 78, &ex_txt, story::TEXT);
        // 地形图·效果
        let t = self.terr(un.x, un.y);
        if let Some(p) = self.icons.pic(super::icons::TERRAIN, t as usize, &scr.pal) {
            scr.blit(&p, bx + 290, by + 10, None);
        }
        let eff = self.terrain_bonus(un.job, un.x, un.y);
        draw_text(scr, f, bx + 280, by + 66, &format!("{eff:>3}%"), story::TEXT);
    }

}

/// 离开演出长度（原版单位 1/20 秒，FUN_00443b0b）
fn leave_units(kind: u8) -> u32 {
    match kind {
        0 => 12,
        1 => 16,
        _ => 68,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_blink_is_700ms_real_time() {
        assert!(ui_blink_on(0.0));
        assert!(ui_blink_on(349.9));
        assert!(!ui_blink_on(350.0));
        assert!(!ui_blink_on(699.9));
        assert!(ui_blink_on(700.0));
        assert!(!ui_blink_on(1050.0));
    }

    #[test]
    fn cursor_blink_uses_ui_time_not_game_speed() {
        let Some(mut b) = test_battle() else { return };
        b.cursor = (5, 5);
        b.cam = (0, 0);
        b.units.clear();
        b.phase = Phase::PlayerIdle;
        let (cx, cy) = (5 * CELL, 5 * CELL);
        let mut on = Screen::default();
        b.render(&mut on, None, 0, 700.0);
        assert_eq!(on.px[(cy * 640 + cx + 10) as usize], 18, "700ms 光标框应可见");
        let mut off = Screen::default();
        b.render(&mut off, None, 12345, 1050.0);
        assert_ne!(off.px[(cy * 640 + cx + 10) as usize], 18, "1050ms 光标框应熄灭");
        let mut on2 = Screen::default();
        b.render(&mut on2, None, 999999, 1400.0);
        assert_eq!(on2.px[(cy * 640 + cx + 10) as usize], 18, "1400ms 光标框应再次可见");
    }

    #[test]
    fn popup_fast_tap_uses_hit_row_and_drag_release_does_not_pick() {
        let mut b = Battle::new(0, Rc::new(vec![]), Rc::new(vec![]));
        let n = LIST_VIS + 3;
        let (x, y, _, _) = b.strat_box(n);
        let pos = Some((x + 40, y + 34 + 2 * LIST_ROW_H));
        let tap = Input { mouse: pos, tap: true, ..Default::default() };
        assert!(matches!(b.step_popup_list(n, &tap, true, false), PopupPick::Row(2)));
        let down = Input { mouse: pos, click: true, held: key::DRAG, ..Default::default() };
        assert!(matches!(b.step_popup_list(n, &down, true, false), PopupPick::None));
        let moved = Input { mouse: Some((x + 40, y + 34)), held: key::DRAG, ..Default::default() };
        assert!(matches!(b.step_popup_list(n, &moved, false, false), PopupPick::None));
        assert_eq!(b.list_top, 2);
        let up = Input { mouse: moved.mouse, ..Default::default() };
        assert!(matches!(b.step_popup_list(n, &up, false, false), PopupPick::None));
        assert!(b.list_drag.is_none());
        let outside = Input { mouse: Some((0, 0)), ..down };
        assert!(matches!(b.step_popup_list(n, &outside, true, false), PopupPick::None));
        let close = Input { mouse: outside.mouse, tap: true, ..Default::default() };
        assert!(matches!(b.step_popup_list(n, &close, true, false), PopupPick::Close));
    }

    #[test]
    fn one_tap_moves_after_selection_and_info_release_cannot_move() {
        let Some(mut b) = test_battle() else { return };
        let u = spawn(&mut b, 0, Side::Player, 0, 10, 4, 4);
        b.phase = Phase::PlayerIdle;
        let pos = |x: i32| Some((x * CELL + CELL / 2, 4 * CELL + CELL / 2));
        let tap = |x| Input { mouse: pos(x), tap: true, ..Default::default() };
        b.update_player(&tap(4));
        assert!(matches!(b.phase, Phase::Selected { .. }));
        b.update_player(&Input { mouse: pos(5), held: key::DRAG, click: true, ..Default::default() });
        b.update_player(&Input { mouse: pos(5), ..Default::default() });
        assert!(matches!(b.phase, Phase::Selected { .. }));
        b.update_player(&tap(5));
        assert!(matches!(b.phase, Phase::Moving { unit, .. } if unit == u));
        b.phase = Phase::PlayerIdle;
        b.update_player(&Input { mouse: pos(4), alt: true, ..Default::default() });
        assert_eq!(b.open_info.take(), Some(u));
        b.update_player(&tap(4));
        assert!(matches!(b.phase, Phase::Selected { .. }));
        b.update_player(&tap(5));
        assert!(matches!(b.phase, Phase::Moving { .. }));
    }

    #[test]
    fn immediate_drag_respects_ui_and_does_not_commit_cancelled_gestures() {
        let mut b = Battle::new(0, Rc::new(vec![]), Rc::new(vec![]));
        b.cols = 30;
        b.rows = 30;
        b.cam = (100, 100);
        b.phase = Phase::Deploy;
        b.show_minimap = true;
        b.minimap = Some(Rc::new(Pic::new(96, 96, vec![0; 96 * 96])));
        for (x, y) in [(600, 10), (580, 60), (570, 430)] {
            b.drag_begin(x, y);
            assert!(!b.drag_pan(300, 200));
            assert_eq!(b.cam, (100, 100));
        }
        b.drag_begin(320, 240);
        assert!(!b.drag_pan(318, 240));
        assert!(b.drag_pan(280, 190));
        assert_eq!(b.cam, (140, 150));
        b.drag_input(&Input { cancel: true, ..Default::default() });
        assert!(!b.drag_pan(200, 100));
        b.drag_begin(200, 200);
        assert_eq!(b.drag_input(&Input { mouse: Some((201, 200)), ..Default::default() }), None);
        b.drag_begin(200, 200);
        assert_eq!(b.drag_input(&Input { mouse: Some((201, 200)), tap: true, ..Default::default() }), Some(b.cell_at_screen(201, 200)));
    }

    #[test]
    fn expanded_viewport_allows_panning_and_anchors_deploy_panel() {
        let Some(mut b) = test_battle() else { return };
        b.cols = 30;
        b.rows = 30;
        b.terrain = vec![0; 900];
        b.overlay = vec![0xFF; 900];
        b.set_view((960, 720));
        b.cam = (0, 0);
        b.phase = Phase::PlayerIdle;
        assert!(b.wheel_pan(9999, 9999));
        assert_eq!(b.cam, (30 * CELL - 960, 30 * CELL - 720), "扩大视口后相机可平移到地图右下");
        assert_eq!(b.cell_at_screen(959, 719), (29, 29));
        // 布置按钮仍锚定到视口右下角（232×96 面板）
        assert_eq!(b.deploy_btn_at(960 - 232 + 20, 720 - 96 + 20), Some(0));
        assert_eq!(b.deploy_btn_at(960 - 232 + 140, 720 - 96 + 70), Some(3));
        assert_eq!(b.deploy_btn_at(700, 600), None);
        // 回到 640×480 时相机钳制回固定视口范围
        b.cam = (900, 1200);
        b.set_view((640, 480));
        assert_eq!(b.cam, (30 * CELL - 640, 30 * CELL - 480));
    }

    fn test_battle() -> Option<Battle> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/DATA.E5");
        let raw = std::fs::read(path).ok()?;
        let items = Rc::new(crate::ls12::get(&raw, 1)?);
        let jobs = Rc::new(crate::ls12::get(&raw, 3)?);
        let terrain_tab = Rc::new(crate::ls12::get(&raw, 4)?);
        let strategies = Rc::new(strategy::parse(&crate::ls12::get(&raw, 5)?));
        let mut b = Battle::new(0, jobs, terrain_tab);
        b.items = items;
        b.strategies = strategies;
        b.cols = 12;
        b.rows = 12;
        b.terrain = vec![0; 144];
        b.overlay = vec![0xFF; 144];
        Some(b)
    }

    fn spawn(b: &mut Battle, person: usize, side: Side, job: u8, lv: u8, x: i32, y: i32) -> usize {
        let mut off = Officer {
            person,
            job,
            level: lv,
            exp: 0,
            stats: [80, 80, 80, 80, 80],
            base: [80, 80, 80, 80, 80],
            max_hp: 200,
            max_mp: 100,
            weapon: None,
            armor: None,
            acc: None,
            gear_exp: [0; 2],
            test_999: false,
            merit_alloc: [0; 5],
            merit_spent: 0,
            raw_hp: 200,
            raw_mp: 100,
            trainer_exp: false,
        };
        let hp = off.hp_max(&b.items) as i32;
        let mp = off.mp_max(&b.items) as i32;
        off.exp = 10;
        let idx = b.units.len();
        b.units.push(Unit {
            person,
            side,
            x,
            y,
            px: (x * CELL) as f32,
            py: (y * CELL) as f32,
            path: VecDeque::new(),
            dir: 0,
            hp,
            max_hp: hp,
            level: lv as i32,
            job,
            off,
            mp,
            state: [3; 5],
            mv_state: 3,
            status: 0,
            acted: false,
            visible: true,
            gone: false,
            ai: if side == Side::Player { 7 } else { 1 },
            ai_person: None,
            ai_target: None,
            sprite: None,
            atk: None,
            spc: None,
            sprite_idx: 0,
            pose: None,
            fade: 0,
            leave: None,
            motion: None,
            appear: None,
            third: false,
            end_dir: None,
        });
        idx
    }

    #[test]
    fn meteor_mace_confuse_prevents_counterattack_and_zero_dmg_no_status() {
        let Some(mut b) = test_battle() else { return };
        // 貂蝉（舞女 job=36）+ 流星锤(item=30，混乱 '#') vs 相邻步兵(job=3)
        let diaochan = spawn(&mut b, 18, Side::Player, 36, 20, 5, 5);
        b.units[diaochan].off.weapon = Some((30, 3));
        b.units[diaochan].off.stats[3] = 200; // 保证命中
        let foe = spawn(&mut b, 50, Side::Enemy, 3, 20, 5, 6);
        b.units[foe].off.stats[3] = 50;

        for seed in 1..30 {
            b.rng = seed * 9973;
            b.units[diaochan].hp = 200;
            b.units[foe].hp = 200;
            b.units[foe].status = 0;
            b.resolve(diaochan, foe);
            assert!(!b.strikes.is_empty());
            assert_eq!(b.strikes[0].targets[0].set_status, status::CONFUSE);
            // 因流星锤第一击施加混乱，敌方的反击打击绝对不能有
            assert!(
                b.strikes.iter().all(|s| s.attacker == diaochan),
                "confused enemy must never counterattack (seed={seed}, strikes={:?})",
                b.strikes
            );
        }

        // 验证执行到实际 attack_step + animate 结束时混乱状态生效且反击 0 次
        b.units[diaochan].hp = 200;
        b.units[foe].hp = 200;
        b.units[foe].status = 0;
        b.cast_log.clear();
        let mut ticks = 0;
        while !b.attack_step(diaochan, foe, ticks) {
            b.animate();
            ticks += 1;
            assert!(ticks < 300);
        }
        assert_ne!(b.units[foe].status & status::CONFUSE, 0);
        assert_eq!(b.units[diaochan].hp, 200, "貂蝉不能受到反击伤害");

        // 黄金铠(45) + 玉玺(82，100% 会心) 组合使伤害被挡为 0 时，不应施加状态异常且应可反击（FUN_00405be9）
        b.units[diaochan].off.acc = Some(82);
        b.units[foe].off.armor = Some((45, 3));
        b.units[foe].hp = 200;
        b.units[foe].status = 0;
        b.units[diaochan].off.stats[3] = 60; // 避免触发连击
        b.units[foe].off.stats[3] = 60;
        b.rng = 42;
        b.resolve(diaochan, foe);
        assert_eq!(b.strikes[0].targets[0].dmg, Some(0));
        assert_eq!(b.strikes[0].targets[0].set_status, 0);
        assert!(b.strikes.iter().any(|s| s.attacker == foe), "0-damage blocked hit should not confuse, so foe counters");
    }

    #[test]
    fn snake_spear_and_catapult_swing_once_per_volley() {
        let Some(mut b) = test_battle() else { return };
        // 张飞（骑兵 job=9）+ 蛇矛(item=26, '+' splash=4) → 主目标(6,5) + 后方格(7,5) 同时打击
        let zhang = spawn(&mut b, 4, Side::Player, 9, 20, 5, 5);
        b.units[zhang].off.weapon = Some((26, 1));
        b.units[zhang].off.stats = [120, 100, 60, 80, 80];
        let e1 = spawn(&mut b, 51, Side::Enemy, 6, 20, 6, 5);
        let e2 = spawn(&mut b, 52, Side::Enemy, 6, 20, 7, 5);

        b.rng = 7;
        b.cast_log.clear();
        let mut ticks = 0;
        while !b.attack_step(zhang, e1, ticks) {
            b.animate();
            ticks += 1;
            assert!(ticks < 400);
        }
        let atk_logs: Vec<&String> = b.cast_log.iter().filter(|s| s.starts_with("@攻击")).collect();
        assert_eq!(atk_logs.len(), 1, "蛇矛 1 次攻击时攻击动作只能出现 1 次: {atk_logs:?}");
        assert_eq!(atk_logs[0], "@攻击 4→51,52");
        assert!(b.units[e1].hp < 200 && b.units[e2].hp < 200, "两个敌人均应受到伤害");
        assert_eq!(b.units[zhang].off.gear_exp[0], 3, "武器经验不按目标数重复累加，只按最大值增加 1 次");

        // 重炮车(job=0x10，splash=1 十字 5 格)：1 次射击打击中心+上下左右 5 支部队（确认修复过去挥砍 5 次的问题）
        let cat = spawn(&mut b, 10, Side::Player, 0x10, 20, 1, 9);
        b.units[cat].off.weapon = Some((12, 1));
        b.units[cat].off.acc = Some(71); // 用皮手套使命中 100%，敏捷设相等以验证单次打击
        let c0 = spawn(&mut b, 60, Side::Enemy, 3, 20, 5, 9);
        let c1 = spawn(&mut b, 61, Side::Enemy, 3, 20, 5, 8);
        let c2 = spawn(&mut b, 62, Side::Enemy, 3, 20, 6, 9);
        let c3 = spawn(&mut b, 63, Side::Enemy, 3, 20, 5, 10);
        let c4 = spawn(&mut b, 64, Side::Enemy, 3, 20, 4, 9);
        b.rng = 99;
        b.cast_log.clear();
        let mut ticks = 0;
        while !b.attack_step(cat, c0, ticks) {
            b.animate();
            ticks += 1;
            assert!(ticks < 600);
        }
        let atk_logs: Vec<&String> = b.cast_log.iter().filter(|s| s.starts_with("@攻击")).collect();
        assert_eq!(atk_logs.len(), 1, "重炮车 1 次炮击时攻击动作只能出现 1 次: {atk_logs:?}");
        for &u in &[c0, c1, c2, c3, c4] {
            assert!(b.units[u].hp < 200, "十字范围敌人 {u} 伤害遗漏");
        }
        assert_eq!(b.units[cat].off.gear_exp[0], 3, "重炮车武器经验也每次打击只增加 1 次");
    }

    #[test]
    fn temptation_absorbs_hp_and_dancer_doubles_damage_and_espionage_absorbs_mp() {
        let Some(mut b) = test_battle() else { return };
        let diaochan = spawn(&mut b, 18, Side::Player, 36, 20, 5, 5);
        let mage = spawn(&mut b, 7, Side::Player, 24, 20, 4, 5);
        let foe = spawn(&mut b, 70, Side::Enemy, 3, 20, 5, 6);
        b.units[diaochan].off.stats[2] = 92;
        b.units[mage].off.stats[2] = 92;
        b.units[foe].off.stats[2] = 60;

        let base_mage = b.strat_damage_base(mage, foe, 20, strategy::power(20), 7);
        let base_dancer = b.strat_damage_base(diaochan, foe, 20, strategy::power(20), 7);
        assert_eq!(base_dancer, base_mage * 2, "原版 FUN_0043e0ba：舞女系（兵种 12）的诱惑伤害正好 2 倍");
        assert!(
            b.strat_rate_for(diaochan, foe, 20) > b.strat_rate_for(mage, foe, 20),
            "原版 FUN_0043d84f：舞女系诱惑命中率 1.5 倍"
        );

        b.units[diaochan].hp = 80;
        b.units[diaochan].mp = 50;
        b.units[foe].hp = 200;
        b.dmg_queue.clear();
        b.rng = 123;
        b.cast_apply(diaochan, 20, (5, 6));
        let dealt = 200 - b.units[foe].hp;
        assert!(dealt > 50, "舞女诱惑伤害量确认: {dealt}");
        assert_eq!(b.units[diaochan].hp, (80 + dealt).min(200), "通过诱惑削减多少，自己的 HP 就应恢复多少");
        assert_eq!(b.units[diaochan].mp, 42, "诱惑消耗 MP 8");
        assert_eq!(b.dmg_queue.len(), 2, "敌方伤害窗后应接 1 个貂蝉恢复+经验窗");
        assert_eq!(b.dmg_queue[0].u, foe);
        assert_eq!(b.dmg_queue[1].u, diaochan);
        assert_eq!(b.dmg_queue[1].hp, (80, (80 + dealt).min(200)));

        let ai_dancer = spawn(&mut b, 71, Side::Enemy, 36, 20, 8, 8);
        let _p_target = spawn(&mut b, 0, Side::Player, 0, 20, 8, 9);
        assert_eq!(b.ai_strat_score(ai_dancer, 20, (8, 8), (8, 9)), 0);
        b.units[ai_dancer].hp = 100;
        b.rng = 1;
        assert!(b.ai_strat_score(ai_dancer, 20, (8, 8), (8, 9)) > 0);

        // 谍报(sid=22, 0x16)：夺取对方 MP 补充施法者 MP（FUN_004255a5）
        b.units[mage].mp = 20;
        b.units[foe].mp = 60;
        b.dmg_queue.clear();
        b.rng = 5;
        b.cast_apply(mage, 22, (5, 6));
        let drained = 60 - b.units[foe].mp;
        assert!(drained > 0);
        assert_eq!(b.units[mage].mp, 16 + drained);
        assert_eq!(b.dmg_queue.len(), 2);
        assert_eq!(b.dmg_queue[1].u, mage);
        assert_eq!(b.dmg_queue[1].mp, (16, 16 + drained));
    }

    #[test]
    fn strategy_ranges_areas_and_primary_target_rules() {
        let Some(mut b) = test_battle() else { return };
        let r4 = Battle::range_offsets(4);
        assert_eq!(r4.len(), 36);
        for p in [(-4, 0), (4, 0), (0, -4), (0, 4)] {
            assert!(r4.contains(&p), "kind=4 must contain {p:?}");
        }
        assert_eq!((b.strat(49).unwrap().range, b.strat(49).unwrap().area), (13, 1));
        assert_eq!((b.strat(51).unwrap().range, b.strat(51).unwrap().area), (13, 1));
        assert_eq!((b.strat(50).unwrap().range, b.strat(50).unwrap().area), (12, 2));
        assert_eq!((b.strat(52).unwrap().range, b.strat(52).unwrap().area), (12, 2));
        assert_eq!(Battle::area_cells(6, (5, 5), (0, 1)).len(), 25);

        let caster = spawn(&mut b, 0, Side::Player, 0, 30, 5, 5);
        let ally1 = spawn(&mut b, 1, Side::Player, 3, 20, 5, 7);
        let ally2 = spawn(&mut b, 2, Side::Player, 3, 20, 5, 8);
        assert!(!b.strat_can_aim(caster, 51, (5, 6)), "空格不能施放鼓舞");
        assert!(b.strat_can_aim(caster, 51, (5, 7)), "我军部队格可以施放鼓舞");
        assert_eq!(b.strat_victims(caster, 51, (5, 7)), vec![ally1, ally2]);

        let adj_ally = spawn(&mut b, 3, Side::Player, 3, 20, 6, 5);
        b.units[adj_ally].acted = true;
        assert!(!b.strat_cells(caster, 57).contains(&(5, 5)));
        assert!(!b.strat_can_aim(caster, 57, (5, 5)));
        assert!(b.strat_can_aim(caster, 57, (6, 5)));

        // 目标无效时的提示（原版：地形不符「不能在这里使用」，阵营不符「不能对我方部队使用」）
        let foe = spawn(&mut b, 9, Side::Enemy, 3, 20, 7, 5);
        b.terrain[5 * 12 + 7] = 20; // 鹿砦
        assert_eq!(b.strat_aim_error(caster, 10, (7, 5)), Some("不能在这里使用"), "旋风的建筑类地形限制");
        assert_eq!(b.strat_aim_error(caster, 49, (7, 5)), Some("只能对我方部队使用"), "友军目标策略不能对敌军使用");
        assert_eq!(b.strat_aim_error(caster, 10, (5, 7)), Some("不能对我方部队使用"), "敌军目标策略不能对我军使用");
        assert_eq!(b.strat_aim_error(caster, 10, (5, 6)), Some("没有目标"), "空格");
        b.terrain[5 * 12 + 7] = 0;
        assert_eq!(b.strat_aim_error(caster, 10, (7, 5)), None, "旋风可对平地上的敌军使用");
        assert_eq!(b.strat_victims(caster, 10, (7, 5)), vec![foe]);
    }

    #[test]
    fn fruits_and_exp_fruit_match_original_mechanics() {
        let Some(mut b) = test_battle() else { return };
        let u = spawn(&mut b, 0, Side::Player, 0, 20, 5, 5);
        b.units[u].off.base = [44, 40, 40, 40, 40]; // 武力 88（等级 3），吃 1 个果实则 45(90，最高等级 4!)
        b.units[u].off.stats[0] = 100;
        b.units[u].state[0] = 3;

        // 武力之果（item=98, kind=0x46, v=2）
        b.inventory.push((98, 1));
        let msg = b.use_tool(0, u);
        assert_eq!(msg, "武力+2");
        assert_eq!(b.units[u].off.base[0], 45, "内部基础值 +1（= 显示武力 +2，成长等级上升）");
        assert_eq!(b.units[u].off.stats[0], 101, "实际攻击力 +1");
        assert_eq!(b.units[u].state[0], 6, "赋予临时攻击力上升 buff");
        assert_eq!(b.fx_req.as_ref().map(|x| x.0), Some(34), "请求攻击力上升 MEFF 34");

        // 经验之果（item=103, kind=0x4B, v=100）：升级 + HP·MP 全恢复 + Lv50 不可用
        b.units[u].hp = 10;
        b.units[u].mp = 3;
        b.inventory.push((103, 1));
        assert!(b.tool_refusal(0, u).is_none());
        b.use_tool(0, u);
        assert_eq!(b.units[u].off.level, 21);
        assert_eq!(b.units[u].hp, b.units[u].max_hp, "使用经验之果时 HP 全恢复");
        assert_eq!(b.units[u].mp, b.units[u].off.mp_max(&b.items) as i32, "使用经验之果时 MP 全恢复");

        b.units[u].off.level = 50;
        b.inventory.push((103, 1));
        assert!(b.tool_refusal(0, u).is_some(), "Lv50 部队不能使用经验之果");
    }

    #[test]
    fn merit_flush_exp_does_not_recalculate_enemies() {
        let Some(mut b) = test_battle() else { return };
        let u = spawn(&mut b, 200, Side::Enemy, 0, 10, 5, 5);
        b.merit_mode = true;
        let mut expected = b.units[u].off.clone();
        expected.gain_exp(&b.jobs, 100);
        b.strike_exp.push((u, 100));
        b.flush_exp(u);
        let o = &b.units[u].off;
        assert_eq!(o.level, expected.level);
        assert_eq!(o.stats, expected.stats, "敌军升级不套用功勋重算");
        assert_eq!((o.max_hp, o.max_mp), (expected.max_hp, expected.max_mp));
    }

    #[test]
    fn trainer_promotion_reads_modified_growth_in_both_modes() {
        let Some(mut b) = test_battle() else { return };
        let u = spawn(&mut b, 0, Side::Player, 0, 15, 5, 5);
        let jobs = Rc::make_mut(&mut b.jobs);
        jobs[7] = 9;
        jobs[27 + 7] = 8;
        jobs[27 + 2] = 4;
        b.inventory.push((97, 1));
        assert!(b.tool_refusal(0, u).is_none());
        let before = b.units[u].off.clone();
        b.promote_step(u, 0);
        b.promote_step(u, PROMO_SWAP - 1);
        assert_eq!(b.units[u].off.max_hp, (before.max_hp + 18).min(500));
        b.units[u].off = before.clone();
        b.units[u].job = before.job;
        b.merit_mode = true;
        b.promote_step(u, 0);
        b.promote_step(u, PROMO_SWAP - 1);
        let o = &b.units[u].off;
        assert_eq!(o.job, 1);
        assert_eq!(o.max_hp, (before.raw_hp + 15 * 8).min(500));
        assert_eq!(o.stats[0], before.base[0] as u16 + 15 * ((4 + Officer::base_grade(before.base[0])) / 2));
    }

    #[test]
    fn merit_promotion_recalculates_new_job_without_promote_gain_bonus() {
        let Some(mut b) = test_battle() else { return };
        let u = spawn(&mut b, 0, Side::Player, 0, 15, 5, 5);
        b.merit_mode = true;
        let before = b.units[u].off.clone();
        let mut expected = before.clone();
        expected.job += 1;
        expected.recalc_full(&b.jobs);
        b.promote_step(u, 0);
        b.promote_step(u, PROMO_SWAP - 1);
        let un = &b.units[u];
        assert_eq!(un.off.job, expected.job);
        assert_eq!(un.off.stats, expected.stats, "晋升后按新兵种完全重算");
        assert_eq!((un.off.max_hp, un.off.max_mp), (expected.max_hp, expected.max_mp), "不叠加原版晋升 +2×HP/MP 成长");
        assert_eq!((un.job, un.max_hp), (expected.job, un.off.hp_max(&b.items) as i32));
    }

    #[test]
    fn merit_exp_recalculates_only_on_level_change_and_clamps_current_values() {
        let mut jobs = vec![0; 27];
        jobs[7] = 5;
        jobs[8] = 2;
        let mut b = Battle::new(0, Rc::new(jobs), Rc::new(vec![]));
        b.merit_mode = true;
        let u = spawn(&mut b, 0, Side::Player, 0, 10, 1, 1);
        let un = &mut b.units[u];
        un.off.raw_hp = 100;
        un.off.raw_mp = 30;
        un.hp = 10;
        b.strat_exp(u, 5);
        assert_eq!(b.units[u].off.max_hp, 200);
        b.strike_exp.push((u, 85));
        b.flush_exp(u);
        assert!(b.run_levelup());
        let un = &b.units[u];
        assert_eq!((un.level, un.max_hp, un.hp, un.mp), (11, 155, 1, 52));
    }

    #[test]
    fn merit_mode_rejects_ability_fruit_and_recalcs_exp_fruit() {
        let Some(mut b) = test_battle() else { return };
        let u = spawn(&mut b, 0, Side::Player, 0, 20, 5, 5);
        b.merit_mode = true;
        b.inventory.push((98, 1));
        assert!(b.tool_refusal(0, u).is_some(), "功勋模式禁止使用能力果实");
        let before = b.units[u].off.clone();
        let msg = b.use_tool(0, u);
        assert!(msg.contains("功勋模式"), "应给出拒绝提示: {msg}");
        assert_eq!(b.units[u].off.base, before.base, "能力果实不改变基础值");
        assert_eq!(b.inventory.len(), 1, "被拒绝的果实不消耗");

        b.inventory.clear();
        b.inventory.push((103, 1));
        assert!(b.tool_refusal(0, u).is_none(), "经验之果仍可正常使用");
        let mut expected = b.units[u].off.clone();
        expected.gain_exp(&b.jobs, 100);
        expected.recalc_full(&b.jobs);
        let msg = b.use_tool(0, u);
        assert!(msg.starts_with("经验+"), "经验之果仍按原版结算: {msg}");
        let o = &b.units[u].off;
        assert_eq!(o.level, expected.level);
        assert_eq!(o.stats, expected.stats, "升级后按当前 base/兵种完全重算");
        assert_eq!((o.max_hp, o.max_mp), (expected.max_hp, expected.max_mp));
    }

    #[test]
    fn menu_pos_strat_scroll_and_naval_boat_rendering() {
        let Some(mut b) = test_battle() else { return };
        let (lx, ly) = (b.cols - 1, b.rows - 1);
        let u = spawn(&mut b, 0, Side::Player, 27, 45, lx, ly);
        b.focus(lx, ly);
        let h = b.menu_items(u).len() as i32 * 30 + 4;
        let (bx, by) = b.menu_pos(u);
        assert!(bx >= 4 && bx + 120 <= 636, "最右端部队指令窗横向越界: bx={bx}");
        assert!(by >= TOP_BAR + 4 && by + h <= 480 - 6, "最下端部队指令窗纵向被截断: by={by}, h={h}");

        // 28 个策略列表：验证可用方向键·触摸拖动·滚动条滚动全部项并选择
        let list: Vec<u8> = (0..28u8).collect();
        b.phase = Phase::StratList { unit: u, from: (b.units[u].x, b.units[u].y), list: list.clone() };
        b.list_top = 0;
        b.list_sel = 0;
        let cam_before = b.cam;
        let cur_before = b.cursor;
        for _ in 0..15 {
            b.update_player(&Input { pressed: key::DOWN, held: key::DOWN, ..Default::default() });
        }
        assert_eq!(b.list_sel, 15);
        assert_eq!(b.list_top, 4, "选择第 16 项时滚动位置应跟随到 4");
        assert_eq!(b.cam, cam_before, "操作列表时战场镜头不能移动");
        assert_eq!(b.cursor, cur_before, "操作列表时战场光标不能移动");
        let (x, y, w, _) = b.strat_box(list.len());
        let mut mouse = Input { hover: true, mouse_moved: true, ..Default::default() };
        mouse.mouse = Some((x + 40, y + 35));
        b.units[u].mp = 0;
        b.update_player(&mouse);
        assert_eq!(b.list_sel, 15);
        b.units[u].mp = 250;
        let row = (0..LIST_VIS).find(|&i| b.strat_available(u, list[b.list_top + i])).unwrap();
        mouse.mouse = Some((x + 40, y + 35 + row as i32 * LIST_ROW_H));
        b.update_player(&mouse);
        assert_eq!(b.list_sel, 4 + row);
        mouse.mouse = Some((x + w - 10, y + 35 + ((row + 1) % LIST_VIS) as i32 * LIST_ROW_H));
        b.update_player(&mouse);
        assert_eq!(b.list_sel, 4 + row);
        b.list_sel = 15;


        // 触摸·鼠标拖动：按下列表中央向上拖 120px（5 行量）后松开，不选择仅滚动
        let (sbx, sby, _, _) = b.strat_box(list.len());
        let start_y = sby + 30 + 5 * LIST_ROW_H + 10;
        b.update_player(&Input {
            mouse: Some((sbx + 80, start_y)),
            click: true,
            pressed: key::DECIDE,
            held: key::DECIDE,
            ..Default::default()
        });
        b.update_player(&Input {
            mouse: Some((sbx + 80, start_y - 5 * LIST_ROW_H)),
            held: key::DECIDE,
            ..Default::default()
        });
        b.update_player(&Input {
            mouse: Some((sbx + 80, start_y - 5 * LIST_ROW_H)),
            ..Default::default()
        });
        assert_eq!(b.list_top, 9, "向上拖 5 行时 list_top 应滚动到 9");
        assert!(matches!(b.phase, Phase::StratList { .. }), "拖动后松手时不能误选策略");

        // 水战船只渲染（大河 terrain=13）：读取 MARK.E5，验证 4 个方向都绘制了木船像素
        let data_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if let Ok(mark) = std::fs::read(data_dir.join("MARK.E5")) {
            b.mark = mark.into();
            b.units[u].x = 2;
            b.units[u].y = 2;
            b.units[u].px = (2 * CELL) as f32;
            b.units[u].py = (2 * CELL) as f32;
            b.units[u].fade = 16;
            b.units[u].sprite = Some(Rc::new(Pic::new(48, 48 * 11, vec![18; 48 * 48 * 11])));
            b.cam = (0, 0);
            b.phase = Phase::PlayerIdle;
            let idx = (2 * b.cols + 2) as usize;
            for dir in 0..4u8 {
                b.units[u].dir = dir;
                b.terrain[idx] = 0;
                let mut scr_land = Screen::default();
                b.render(&mut scr_land, None, 0, 0.0);
                b.terrain[idx] = 13; // 大河（水战水面地形）
                let mut scr_water = Screen::default();
                b.render(&mut scr_water, None, 0, 0.0);
                let mut diff = 0usize;
                for yy in 0..48usize {
                    for xx in 0..48usize {
                        let p = (2 * 48 + yy) * 640 + (2 * 48 + xx);
                        if scr_land.px[p] != scr_water.px[p] {
                            diff += 1;
                        }
                    }
                }
                assert!(diff > 300, "在大河(13)上方向 {dir} 应渲染船只·船体掩码 (diff={diff})");
            }
        }
    }

    #[test]
    fn pre_battle_deploy_swap_random_default_and_fixed_rules() {
        let Some(mut b) = test_battle() else { return };
        // 曹操(0，固定) · 夏侯惇(1，必须固定) · 张辽(2，自由) · 郭嘉(22，自由) · 乐进(10，援军自由) · 刘晔(24，炮车自由) + 空第 6 槽
        let u_cao = spawn(&mut b, 0, Side::Player, 0, 20, 2, 2);
        let u_xia = spawn(&mut b, 1, Side::Player, 9, 20, 3, 2);
        let u_zl = spawn(&mut b, 2, Side::Player, 9, 20, 4, 2);
        let u_gj = spawn(&mut b, 22, Side::Player, 27, 20, 5, 2);
        let u_yj = spawn(&mut b, 10, Side::Player, 3, 20, 1, 8);
        let u_ly = spawn(&mut b, 24, Side::Player, 15, 20, 6, 2); // 轻炮车(15)
        b.units[u_zl].dir = 2;
        b.units[u_gj].dir = 3;
        b.units[u_yj].visible = false; // 稍后以 op4c 登场的援军位
        b.units[u_yj].dir = 1;
        b.sortie = vec![0, 1, 2, 22, 10, 24];
        b.slot_used[6] = true;
        b.slot_pos[6] = (7, 2);
        b.slot_dir[6] = 0;

        assert!(b.start_deploy(&[1], 7), "有可自由布置的武将，应进入 Phase::Deploy");
        assert_eq!(b.phase, Phase::Deploy);
        assert_eq!(b.deploy_slots.len(), 7);
        assert!(b.deploy_slots[0].fixed && b.deploy_slots[1].fixed, "曹操与必须出击武将是固定的");
        assert!(b.deploy_slots[2..].iter().all(|s| !s.fixed), "其余位置（含援军·空格）可自由布置");

        // 确认拒绝固定武将交换
        assert!(!b.try_swap_deploy(0, 2));
        assert!(!b.try_swap_deploy(1, 3));
        assert_eq!((b.units[u_cao].x, b.units[u_cao].y), (2, 2));
        assert_eq!((b.units[u_xia].x, b.units[u_xia].y), (3, 2));

        // 张辽（第 2 槽：(4,2) dir=2）↔ 郭嘉（第 3 槽：(5,2) dir=3）直接交换
        assert!(b.try_swap_deploy(2, 3));
        assert_eq!((b.units[u_zl].x, b.units[u_zl].y, b.units[u_zl].dir), (5, 2, 3));
        assert_eq!((b.units[u_gj].x, b.units[u_gj].y, b.units[u_gj].dir), (4, 2, 2));
        assert_eq!(b.sortie[2], 22);
        assert_eq!(b.sortie[3], 2);

        // 郭嘉（当前第 2 槽，地面）↔ 乐进（第 4 槽，援军隐藏）交换时同步可见性及出击槽
        assert!(b.try_swap_deploy(2, 4));
        assert!(!b.units[u_gj].visible && (b.units[u_gj].x, b.units[u_gj].y) == (1, 8));
        assert!(b.units[u_yj].visible && (b.units[u_yj].x, b.units[u_yj].y) == (4, 2));
        assert_eq!(b.sortie[4], 22);

        // 确认地形限制：将 (7,2) 空槽设为岩山（地形 5）则炮车（刘晔）不能移动
        let mtn_idx = (2 * b.cols + 7) as usize;
        b.terrain[mtn_idx] = 5;
        assert!(!b.try_swap_deploy(5, 6), "炮车不能布置在岩山地形槽");
        b.terrain[mtn_idx] = 0;
        assert!(b.try_swap_deploy(5, 6), "到平地空槽可自由移动");
        assert_eq!((b.units[u_ly].x, b.units[u_ly].y), (7, 2));
        assert_eq!(b.sortie[5], usize::MAX);
        assert_eq!(b.sortie[6], 24);

        // 随机布置：曹操·夏侯惇保持固定，非固定槽被打乱
        let before_rand: Vec<Option<usize>> = b.deploy_slots.iter().map(|s| s.cur_person).collect();
        b.anim_tick = 77;
        b.randomize_deploy();
        assert_eq!(b.deploy_slots[0].cur_person, Some(0));
        assert_eq!(b.deploy_slots[1].cur_person, Some(1));
        let after_rand: Vec<Option<usize>> = b.deploy_slots.iter().map(|s| s.cur_person).collect();
        assert_ne!(before_rand, after_rand, "随机布置时非固定布置应改变");

        // 恢复默认布置：100% 恢复到原出击顺序·坐标·隐藏状态
        b.reset_deploy_default();
        assert_eq!(&b.sortie[..6], &[0, 1, 2, 22, 10, 24]);
        assert_eq!((b.units[u_zl].x, b.units[u_zl].y, b.units[u_zl].visible), (4, 2, true));
        assert_eq!((b.units[u_yj].x, b.units[u_yj].y, b.units[u_yj].visible), (1, 8, false));

        // 确认战斗开始时进入作战开始演出及第 1 回合
        b.pending_intro = true;
        b.intro_mask = Some(crate::engine::duel::Mask { w: 64, h: 16, px: vec![1; 64 * 16], text: "作战开始".into(), size: 48 });
        b.finish_deploy();
        assert!(b.deploy_slots.is_empty());
        assert_eq!(b.intro, Some(0));
        assert_eq!(b.phase, Phase::TurnBanner { t: 0, side: Side::Player });
    }

    #[test]
    fn bottom_ui_never_overlaps_menu_selectable_tiles_or_popups() {
        let Some(mut b) = test_battle() else { return };
        b.cols = 16;
        b.rows = 14;
        b.terrain = vec![0; (16 * 14) as usize];
        b.overlay = vec![0xFF; (16 * 14) as usize];
        b.minimap = Some(Rc::new(Pic::new(16 * 6, 14 * 6, vec![1; 16 * 6 * 14 * 6])));
        b.show_minimap = true;

        let u = spawn(&mut b, 22, Side::Player, 27, 30, 0, 13); // 策士（郭嘉，持有大量策略）
        let _foe = spawn(&mut b, 80, Side::Enemy, 3, 20, 1, 13);

        // 1) 点击画面右下角边界像素(640,480)时准确转换为最后一格而非地图外(cols, rows)
        b.cam = (b.cols * CELL - 640, b.rows * CELL - 480);
        assert_eq!(b.cell_at_screen(640, 480), (b.cols - 1, b.rows - 1));

        // 2) 全数验证在每个格坐标，Phase::Menu 的指令窗(120×154)与部队信息窗(404×96)连 1px 都不重叠
        for y in 0..b.rows {
            for x in 0..b.cols {
                b.units[u].x = x;
                b.units[u].y = y;
                b.focus(x, y);
                b.phase = Phase::Menu { unit: u, from: (x, y) };
                let (mx, my) = b.menu_pos(u);
                let mh = b.menu_items(u).len() as i32 * 30 + 4;
                assert!(mx >= 4 && mx + 120 <= 636 && my >= TOP_BAR + 4 && my + mh <= 474);
                let (ubx, uby) = b.unit_box_pos(u).expect("Phase::Menu 中显示部队信息窗");
                let inter_x = mx < ubx + 404 && mx + 120 > ubx;
                let inter_y = my < uby + 96 && my + mh > uby;
                assert!(
                    !(inter_x && inter_y),
                    "部队({x},{y}) cam={:?} 中指令窗({mx},{my},120,{mh})与信息窗({ubx},{uby},404,96)重叠",
                    b.cam
                );
                assert!(b.minimap_rect().is_none(), "Phase::Menu 期间小地图不应遮挡指令窗");
            }
        }

        // 3) 在最下左侧(0,13)选择移动/攻击/策略目标格时信息窗移到上方，所有可选格 100% 露出
        b.units[u].x = 0;
        b.units[u].y = 13;
        b.focus(0, 13);
        let reach = b.reachable(u);
        b.phase = Phase::Selected { unit: u, cells: reach.clone() };
        if let Some((ubx, uby)) = b.unit_box_pos(u) {
            assert_eq!((ubx, uby), (0, TOP_BAR + 4), "选择左下部队时信息窗应移到左上");
            for &(cx, cy) in &reach {
                let (tx, ty) = (cx * CELL - b.cam.0, cy * CELL - b.cam.1);
                let hit = tx + CELL > ubx && tx < ubx + 404 && ty + CELL > uby && ty < uby + 96;
                assert!(!hit, "可移动格({cx},{cy})被信息窗({ubx},{uby})遮挡");
            }
        }

        // 4) 在最下部队指令窗按住“策略”并手指晃动 18px，镜头也不被拖动而打开策略列表
        b.phase = Phase::Menu { unit: u, from: (0, 13) };
        let (mx, my) = b.menu_pos(u);
        let strat_y = my + 2 + 1 * 30 + 6; // 第二行“策略”
        let cam0 = b.cam;
        b.update_player(&Input { mouse: Some((mx + 40, strat_y)), click: true, pressed: key::DECIDE, held: key::DECIDE, ..Default::default() });
        b.update_player(&Input { mouse: Some((mx + 44, strat_y + 18)), held: key::DECIDE, ..Default::default() });
        b.update_player(&Input { mouse: Some((mx + 44, strat_y + 18)), ..Default::default() });
        assert_eq!(b.cam, cam0, "指令窗内部触摸期间战场镜头不应被拖动");
        assert!(matches!(b.phase, Phase::StratList { .. }), "在最下指令窗手指细微晃动后也应打开策略窗");
        assert!(b.unit_box_pos(u).is_none(), "策略列表弹出期间下方信息窗应隐藏不重叠");
        assert!(b.minimap_rect().is_none(), "策略列表弹出期间小地图应隐藏");

        // 5) 12 个以下（无滚动）策略列表中手指晃动 14px，点击也不被吞掉并进入策略目标选择
        let short_list: Vec<u8> = b.known_strategies(u).into_iter().take(6).collect();
        if let Some(&first_sid) = short_list.first() {
            b.units[u].mp = 999;
            b.weather_pos = 0; // 保证晴天
            b.phase = Phase::StratList { unit: u, from: (0, 13), list: short_list.clone() };
            b.list_top = 0;
            b.list_sel = 0;
            let (sbx, sby, _, _) = b.strat_box(short_list.len());
            let row0_y = sby + 30 + 4;
            b.update_player(&Input { mouse: Some((sbx + 60, row0_y)), click: true, pressed: key::DECIDE, held: key::DECIDE, ..Default::default() });
            b.update_player(&Input { mouse: Some((sbx + 60, row0_y + 14)), held: key::DECIDE, ..Default::default() });
            b.update_player(&Input { mouse: Some((sbx + 60, row0_y + 14)), ..Default::default() });
            assert!(
                matches!(b.phase, Phase::StratTarget { sid, .. } if sid == first_sid),
                "无滚动策略列表中细微移动后松手时应正常选择策略: {:?}",
                b.phase
            );
        }
    }

    #[test]
    fn action_menu_keyboard_navigation_skips_disabled_and_keeps_map_cursor() {
        let Some(mut b) = test_battle() else { return };
        let u = spawn(&mut b, 22, Side::Player, 27, 30, 5, 5);
        let _foe = spawn(&mut b, 80, Side::Enemy, 3, 10, 6, 5);
        b.cursor = (1, 1);
        b.phase = Phase::Menu { unit: u, from: (5, 5) };
        b.update_player(&Input::default());
        let items = b.menu_items(u);
        let first = b.menu_sel;
        assert!(items[first].1, "初始选中行应是可用项");
        let (x, y) = b.menu_pos(u);
        let mut mouse = Input { hover: true, mouse_moved: true, ..Default::default() };
        mouse.mouse = Some((x + 20, y + 4 * 30 + 10));
        b.update_player(&mouse);
        assert_eq!(b.menu_sel, 4);
        mouse.mouse = Some((x + 20, y + 2 * 30 + 10));
        assert!(!items[2].1);
        b.update_player(&mouse);
        assert_eq!(b.menu_sel, 4);
        b.menu_sel = first;
        let cam = b.cam;
        let mut seen = vec![first];
        for _ in 0..items.len() {
            b.update_player(&Input { pressed: key::DOWN, held: key::DOWN, ..Default::default() });
            assert!(items[b.menu_sel].1, "方向键移动后的选中行必须是可用项: {:?}", items[b.menu_sel]);
            if !seen.contains(&b.menu_sel) {
                seen.push(b.menu_sel);
            }
        }
        assert!(seen.len() >= 2, "方向键应能在多个可用项间移动");
        assert_eq!(b.cursor, (1, 1), "行动菜单中方向键不能移动地图光标");
        assert_eq!(b.cam, cam, "行动菜单中方向键不能移动镜头");
        // 把选中行移到“取消”并用 Enter 确认
        for _ in 0..items.len() {
            if items[b.menu_sel].0 == "取消" {
                break;
            }
            b.update_player(&Input { pressed: key::DOWN, held: key::DOWN, ..Default::default() });
        }
        assert_eq!(items[b.menu_sel].0, "取消");
        b.update_player(&Input { pressed: key::DECIDE, held: key::DECIDE, ..Default::default() });
        assert!(matches!(b.phase, Phase::PlayerIdle), "Enter 应确认当前选中行");
    }

    #[test]
    fn right_click_empty_map_opens_end_turn_confirm_only_when_idle() {
        let Some(mut b) = test_battle() else { return };
        let u = spawn(&mut b, 22, Side::Player, 27, 30, 5, 5);
        let empty = (100, 300); // 画面左下空地（非部队·非界面）
        let alt_blank = Input { mouse: Some(empty), hover: true, alt: true, ..Default::default() };
        // 空闲：右键/长按空白 → 结束回合确认（提示并入标题，不再占第三行 footer）
        b.phase = Phase::PlayerIdle;
        b.update_player(&alt_blank);
        match &b.phase {
            Phase::Sys { kind: 11, list, .. } => {
                assert!(list.title.contains("还有 1 支部队未行动"), "title={}", list.title);
                assert!(list.footer.is_empty(), "未行动提示不应再作为底部第三行: {}", list.footer);
                assert_eq!(list.rows.len(), 2);
                assert_eq!(list.rows[0].0, "确认结束回合");
                assert_eq!(list.rows[1].0, "取消");
                assert_eq!(list.sel, 1, "默认焦点应在取消");
            }
            p => panic!("右键空白未打开结束回合确认: {p:?}"),
        }
        // 取消（右键/取消键）回战场，不进菜单
        b.update_player(&Input { pressed: key::CANCEL, ..Default::default() });
        assert_eq!(b.phase, Phase::PlayerIdle);
        // 再次右键 → ↑ 选第一行 → 确认 → 结束回合
        b.update_player(&alt_blank);
        assert!(matches!(b.phase, Phase::Sys { kind: 11, .. }));
        b.update_player(&Input { pressed: key::UP, ..Default::default() });
        b.update_player(&Input { pressed: key::DECIDE, ..Default::default() });
        assert!(matches!(b.phase, Phase::TurnBanner { side: Side::Ally, .. }), "{:?}", b.phase);

        // 有操作进行中（选中部队/查看范围）：空白处右键只取消/关闭，不弹结束回合
        b.phase = Phase::Selected { unit: u, cells: Vec::new() };
        b.update_player(&Input { mouse: Some(empty), hover: true, alt: true, pressed: key::CANCEL, ..Default::default() });
        assert_eq!(b.phase, Phase::PlayerIdle, "选择部队时右键空白应取消选择");
        b.phase = Phase::Peek { unit: u, cells: Vec::new() };
        b.update_player(&Input { mouse: Some(empty), hover: true, alt: true, pressed: key::CANCEL, ..Default::default() });
        assert_eq!(b.phase, Phase::PlayerIdle, "查看范围时右键空白应关闭查看");
        // 点部队：仍是武将情报
        b.phase = Phase::PlayerIdle;
        b.update_player(&Input { mouse: Some((5 * CELL + 4, 5 * CELL + 4)), hover: true, alt: true, ..Default::default() });
        assert_eq!(b.open_info, Some(u), "右键部队仍应打开武将情报");
        assert!(matches!(b.phase, Phase::PlayerIdle));
        b.open_info = None;

        // 菜单进入的确认窗取消仍回菜单（kind 10）
        b.phase = b.sys_end_confirm(false);
        b.update_player(&Input { pressed: key::CANCEL, ..Default::default() });
        assert!(matches!(b.phase, Phase::Sys { kind: 0, .. }), "菜单进入取消应回菜单: {:?}", b.phase);
    }

    #[test]
    fn terrain_pct_labels_show_on_selected_move_cells() {
        let Some(mut b) = test_battle() else { return };
        let u = spawn(&mut b, 0, Side::Player, 0, 10, 5, 5);
        b.cam = (144, 0);
        // (6,5) = 地形 2（树林）：应显示该兵种对此地形的适性%；(7,5) 100% 也要显示；出发格与视野外格不画
        b.terrain[5 * 12 + 6] = 2;
        let pct = b.terrain_bonus(0, 6, 5);
        assert_ne!(pct, 100, "测试格应是非 100 的地形");
        assert_eq!(b.terrain_bonus(0, 7, 5), 100);
        let s = format!("{pct}%");
        let cells = vec![(5, 5), (6, 5), (0, 5), (7, 5)];
        let labels = b.terrain_pct_labels(u, &cells, true);
        assert_eq!(labels.len(), 2);
        let (tx, ty, text, val) = &labels[0];
        assert_eq!(text, &s);
        assert_eq!(*val, pct);
        let sx = 6 * CELL - 144;
        assert_eq!(*tx, sx + CELL - story::text_width_compact(&s) - 3);
        assert_eq!(*ty, 5 * CELL + CELL - 17);
        assert_eq!(labels[1].2, "100%");
        assert_eq!(labels[1].3, 100);

        // 开关关闭时不产生标签
        b.show_terrain_pct = false;
        assert!(b.terrain_pct_labels(u, &cells, true).is_empty());
        b.show_terrain_pct = true;

        // 只有 Selected/Peek 阶段绘制：空字体 + 清晰文字记录验证真的送出数字
        let f = Font { all: Vec::new(), ank: Vec::new() };
        b.phase = Phase::PlayerIdle;
        let mut scr = Screen::default();
        scr.hires = true;
        b.draw_move_terrain_pct(&mut scr, &f);
        let _ = scr.rgba();
        assert!(scr.text_out.is_empty(), "非选择阶段不应绘制地形%");
        let mut scr = Screen::default();
        scr.hires = true;
        b.phase = Phase::Selected { unit: u, cells: cells.clone() };
        b.draw_move_terrain_pct(&mut scr, &f);
        let _ = scr.rgba();
        let got: String = scr
            .text_out
            .chunks_exact(16)
            .map(|r| char::from_u32(u32::from_le_bytes([r[12], r[13], r[14], r[15]])).unwrap_or('?'))
            .collect();
        assert_eq!(got, format!("{s}100%"));
        let recs: Vec<&[u8]> = scr.text_out.chunks_exact(16).collect();
        assert!(recs.iter().all(|r| r[8] == 4), "清晰文字地形%应使用紧凑小号模式");
        assert!(recs.iter().all(|r| r[4] == 6), "紧凑模式英数字格宽应为 6px");
        let xs: Vec<i16> = recs.iter().map(|r| i16::from_le_bytes([r[0], r[1]])).collect();
        assert_eq!(xs[1] - xs[0], 6, "紧凑模式字符间距应为 6px");
    }

    #[test]
    fn modified_job_and_terrain_tables_drive_combat_math() {
        let Some(mut b) = test_battle() else { return };
        b.terrain = vec![0; 144];
        b.terrain[5 * 12 + 7] = 1;
        let a = spawn(&mut b, 0, Side::Player, 0, 10, 5, 5);
        let d = spawn(&mut b, 1, Side::Enemy, 0, 10, 7, 5);
        let dmg0 = b.damage_base(a, d, (5, 5), false);
        let r0 = b.reachable(a).len();
        // 金手指：地形效果 100% → 200%，移动消耗 1 → 2
        let mut ter = (*b.terrain_tab).clone();
        ter[0] = 20;
        ter[30] = 2;
        b.terrain_tab = Rc::new(ter);
        assert_eq!(b.terrain_bonus(0, 5, 5), 200);
        assert!(b.damage_base(a, d, (5, 5), false) > dmg0, "地形效果修改应真实影响战斗伤害");
        // 金手指：兵种移动 6 → 5，武力成长 3 → 4，HP 成长 5 → 7
        let mut jobs = (*b.jobs).clone();
        jobs[0] = 5;
        jobs[2] = 4;
        jobs[7] = 7;
        b.jobs = Rc::new(jobs);
        assert_eq!(b.unit_mp(a), 5);
        assert!(b.reachable(a).len() < r0, "兵种移动/地形消耗修改应缩小移动范围");
        let before_stats = b.units[a].off.stats[0];
        let before_hp = b.units[a].off.max_hp;
        b.units[a].off.base = [45; 5];
        b.units[a].off.level_up(&b.jobs, 1);
        assert_eq!(b.units[a].off.stats[0], before_stats + ((4 + Officer::base_grade(45)) >> 1), "升级成长使用修改后的兵种成长档");
        assert_eq!(b.units[a].off.max_hp, (before_hp + 7).min(500), "升级 HP 成长使用修改后的 HP 成长");
    }
}
