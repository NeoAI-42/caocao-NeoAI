//! 策略（DATA.E5[5]，70 字节 × 73 — 原作 0x4b9c38）。
//! 0..11 名称，+12 目标（0 敌，1 友军，2 天气），+13 射程种类（同攻击范围表），+14 效果范围（0 一格，1 十字，2 3×3），
//! +15 MP，+16 系统，+17+职业 = 该职业学会的等级（0 = 不能学）。
//! 伤害（原作 FUN_0043e0ba）：(等级+25 ± 精神力差/3) × 威力/10 ± 随机数。恢复（FUN_0043e658）：精神力/10+40，大恢复 精神力/2+70。

#[derive(Clone, Debug)]
pub struct Strategy {
    pub id: u8,
    pub name: String,
    pub target: u8,
    pub range: u8,
    pub area: u8,
    pub mp: u8,
    pub cat: u8,
    pub learn: Vec<u8>,
}

/// 效果种类（原作 FUN_00427cbf 按策略分类 → FUN_00424b40 的结果代码）
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    /// 伤害（威力 ×10%）
    Damage(u32),
    /// 目标 HP 全部（原作 9 海啸 / 21 蛊惑 — 成功率低）
    Instant,
    /// MP 伤害（原作 22 谍报）
    MpDamage(u32),
    /// 恢复：小（精神力/10+40）/ 大（精神力/2+70）
    Heal(bool),
    /// 给予 MP：等于该策略的 MP 消耗（原作 FUN_0043e658 0x2c/0x2d）
    MpGift,
    /// 能力状态（0 攻击（策士系为精神）1 防御 3 爆发 4 士气 5 移动，提升？）
    Buff(u8, bool),
    /// 状态异常（位）+ 伤害威力
    Status(u8, u32),
    /// 治疗状态异常
    Cure,
    /// 攻击·防御·爆发·士气全部（提升？、移动也？）— 霸气·八阵图·玄武（原作 0x6f / 0xaf）
    BuffAll(bool, bool),
    /// 补满 HP — 八阵图·玄武（原作 FUN_0043e658 0x26/0x42：最大 HP − HP）
    HealFull,
    /// 再行动一次（原作 57 回归，0xb8 → FUN_00406a10(部队, 6)）
    ReAct,
    /// 改变天气（原作 FUN_004261c7）：0 晴 1 阴 2 雨
    Weather(u8),
    /// HP 转为 MP（原作 62 冥想，FUN_00426404）
    Meditate,
    /// 玄武：对地图上所有部队施加随机效果（FUN_00426ea8）
    Genbu,
    /// 白虎：所有友军大恢复 + 治疗（FUN_00426bab）
    Byakko,
    None,
}

/// 状态异常位（原作 FUN_00422aba / FUN_0043e8e6）
pub mod status {
    /// 束缚（无法移动）
    pub const PARALYZE: u8 = 2;
    /// 封策（不能使用策略）
    pub const SEAL: u8 = 4;
    /// 混乱（无法行动）
    pub const CONFUSE: u8 = 8;
    /// 中毒（每回合 HP 减少）
    pub const POISON: u8 = 0x10;
}

/// 策略成功率倍率 %（原作 FUN_0043d84f 的 switch）
pub fn rate_scale(id: u8) -> u32 {
    match id {
        1 | 2 | 6 | 7 | 0xB | 0xD | 0xE | 0x10 | 0x16 | 0x17 | 0x19 | 0x21 | 0x2F | 0x32 | 0x34 => 90,
        3 | 8 | 0x12 | 0x18 | 0x1A | 0x1B | 0x1D | 0x1F | 0x22 | 0x23 | 0x25 | 0x36 | 0x38 => 80,
        4 | 0x14 | 0x1C | 0x1E | 0x24 => 60,
        0x20 => 50,
        _ => 100,
    }
}

/// 成功率恒为 100 的策略（原作 FUN_0043d84f：八阵图·恢复·建言·强行·奋起·坚固·回归·白虎·觉醒）
pub fn rate_always(id: u8) -> bool {
    matches!(id, 0x26..=0x2E | 0x30 | 0x35 | 0x37 | 0x39 | 0x43)
}

/// 各系统地形限制（原作 FUN_00422aba：火 0-4，水 5-9，风 10-14，地 15-19）
pub fn terrain_ok(id: u8, t: u8) -> bool {
    match id {
        0..=4 => matches!(t, 0 | 1 | 2 | 8 | 0x10 | 0x12..=0x18),
        5..=9 => (7..=10).contains(&t) || t == 0xD,
        10..=14 => matches!(t, 0 | 1 | 3 | 4 | 7 | 8 | 9 | 10 | 0xD),
        15..=19 => (3..=4).contains(&t),
        _ => true,
    }
}

/// 伤害策略威力（原作 FUN_0043e0ba 的 switch）
pub fn power(id: u8) -> u32 {
    match id {
        0 | 3 | 5 | 8 | 0xB | 0xF | 0x11 | 0x14 | 0x21 | 0x40 => 7,
        1 | 4 | 6 | 0x10 | 0x12 => 9,
        2 | 7 | 0xA | 0xD | 0x16 | 0x23 => 5,
        0xC | 0x22 => 4,
        0xE | 0x24 => 2,
        0x13 | 0x26 => 12,
        0x41 => 10,
        _ => 0,
    }
}

pub fn effect(id: u8) -> Effect {
    use status::*;
    match id {
        9 | 21 => Effect::Instant,
        0..=20 | 38 | 64 | 65 => Effect::Damage(power(id)),
        22 => Effect::MpDamage(power(id)),
        31 | 32 => Effect::Status(CONFUSE, 0),
        33 | 34 => Effect::Status(POISON, power(id)),
        35 | 36 => Effect::Status(PARALYZE, power(id)),
        37 => Effect::Status(SEAL, 0),
        // 下降（FUN_0042334a）：钝兵 爆发，虚脱 士气，压迫 攻击（策士为精神），辱骂 防御
        23 | 24 => Effect::Buff(3, false),
        25 | 26 => Effect::Buff(4, false),
        27 | 28 => Effect::Buff(0, false),
        29 | 30 => Effect::Buff(1, false),
        39 | 41 => Effect::Heal(false),
        40 | 42 | 43 => Effect::Heal(true),
        44 | 45 => Effect::MpGift,
        46 | 47 => Effect::Cure,
        // 提升：强行 移动，练兵 爆发，昂扬 士气，奋起·气合 攻击（策士为精神），坚固 防御
        48 => Effect::Buff(5, true),
        49 | 50 => Effect::Buff(3, true),
        51 | 52 => Effect::Buff(4, true),
        53 | 54 | 61 => Effect::Buff(0, true),
        55 | 56 => Effect::Buff(1, true),
        57 => Effect::ReAct,
        58 => Effect::Weather(2),
        59 => Effect::Weather(0),
        60 => Effect::Weather(1),
        62 => Effect::Meditate,
        63 => Effect::BuffAll(true, false),
        66 => Effect::Genbu,
        67 => Effect::Byakko,
        _ => Effect::None,
    }
}

/// 策略结果演出（原作 FUN_00424b40：结果代码 → MEFF）。失败 45
pub fn result_fx(e: Effect) -> Option<u8> {
    match e {
        Effect::Buff(k, false) => Some([39, 40, 39, 41, 42, 0][k as usize]).filter(|&v| v != 0),
        Effect::Buff(k, true) => Some([34, 35, 34, 36, 37, 46][k as usize]),
        Effect::BuffAll(false, _) => Some(43),
        Effect::BuffAll(true, _) => Some(38),
        Effect::Status(b, _) => match b {
            status::CONFUSE => Some(48),
            status::POISON => Some(49),
            status::PARALYZE => Some(50),
            _ => Some(51),
        },
        Effect::Cure | Effect::ReAct => Some(44),
        _ => None,
    }
}

pub fn parse(d: &[u8]) -> Vec<Strategy> {
    d.chunks(70)
        .enumerate()
        .take(68)
        .map(|(i, r)| {
            let e = r[..12].iter().position(|&b| b == 0).unwrap_or(12);
            Strategy {
                id: i as u8,
                name: encoding_rs::GBK.decode(&r[..e]).0.to_string(),
                target: r[12],
                range: r[13],
                area: r[14],
                mp: r[15],
                cat: r[16],
                learn: r[17..70].to_vec(),
            }
        })
        .collect()
}

impl Strategy {
    /// 该职业·等级能否使用
    pub fn known(&self, job: u8, level: u8) -> bool {
        let l = self.learn.get(job as usize).copied().unwrap_or(0);
        l != 0 && l <= level && effect(self.id) != Effect::None
    }

    /// 效果范围格（以目标格为基准，原作 FUN_00437ea6：0 一格，1 十字 5 格，2 3×3 9 格，3 3×3+距离2 十字 13 格，6 5×5 去角+距离3 十字 25 格）
    pub fn area_offsets(&self) -> Vec<(i32, i32)> {
        match self.area {
            0 => vec![(0, 0)],
            1 => vec![(0, 0), (0, -1), (0, 1), (-1, 0), (1, 0)],
            2 => (-1..=1).flat_map(|y| (-1..=1).map(move |x| (x, y))).collect(),
            3 => {
                let mut v: Vec<(i32, i32)> = (-1..=1).flat_map(|y| (-1..=1).map(move |x| (x, y))).collect();
                v.extend([(2, 0), (-2, 0), (0, 2), (0, -2)]);
                v
            }
            6 => {
                let mut v = Vec::new();
                for y in -3i32..=3 {
                    for x in -3i32..=3 {
                        if (x.abs() <= 2 && y.abs() <= 2 && (x.abs() < 2 || y.abs() < 2)) || (x == 0 && y.abs() == 3) || (y == 0 && x.abs() == 3) {
                            v.push((x, y));
                        }
                    }
                }
                v
            }
            _ => vec![(0, 0)],
        }
    }
}
