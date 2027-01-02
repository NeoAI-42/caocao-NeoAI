//! 武将能力（原作武将记录 0x48 字节 @0x4ac2e0，初始化 FUN_00406f?? / 升级 FUN_00407758 / 装备修正 FUN_00407ffe）。
//! DATA.E5[0] 32 字节：0..12 名称，13-14 头像，15 图，18..22 能力 5 项（攻击·防御·精神·爆发·士气），
//! 23-24 最大 HP，25 最大 MP，26 职业，27 等级，28 经验值，29 武器，30 防具，31 辅助（0xFF 无）。
//! DATA.E5[1] 物品 25 字节：0..16 名称，+17 种类，+18 特殊种类，+19 价格，+20 图，+21 基础值，+22 特殊值，+23 成长值，+24 区分。
//! DATA.E5[3] 职业 27 字节：+0 移动力，+1 攻击范围种类，+2..6 能力成长等级，+7 HP 等级，+8 MP 等级，+9.. 可装备。

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Officer {
    pub person: usize,
    pub job: u8,
    pub level: u8,
    pub exp: u8,
    /// 攻击·防御·精神·爆发·士气
    pub stats: [u16; 5],
    /// 初始能力（用于计算成长等级，原作 +0x21..）
    pub base: [u8; 5],
    pub max_hp: u16,
    pub max_mp: u16,
    /// 武器、防具（物品, 等级）、辅助
    pub weapon: Option<(u8, u8)>,
    pub armor: Option<(u8, u8)>,
    pub acc: Option<u8>,
    /// 武器·防具经验值（原作 +0x30, +0x33）
    pub gear_exp: [u8; 2],
    /// 测试外挂：HP/MP 上限固定 999（仅自动通关测试设置，正常流程恒为 false）
    #[serde(default)]
    pub test_999: bool,
    /// 功勋模式：各项已投入的内部能力点（用于显示与重置）
    #[serde(default, skip_serializing_if = "no_allocation")]
    pub merit_alloc: [u8; 5],
    /// 功勋模式：这些投入实际支付的功勋（用于精确返还）
    #[serde(default, skip_serializing_if = "is_zero")]
    pub merit_spent: u32,
    /// DATA 中的人物原始 HP / MP 上限（完全重算用；旧存档缺省 0，仅功勋模式会使用）
    #[serde(default, skip_serializing_if = "is_zero")]
    pub raw_hp: u16,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub raw_mp: u16,
    /// 金手指加入的非主要武将也可获得经验（仅经金手指加入/修改的存档写入，未修改存档不出现）
    #[serde(default, skip_serializing_if = "is_false")]
    pub trainer_exp: bool,
}

fn no_allocation(points: &[u8; 5]) -> bool {
    *points == [0; 5]
}

fn is_zero<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// 物品能力种类（原作 FUN_00406bba）：0 攻击 1 防御 2 精神 3 爆发 4 士气 5 HP 6 MP 7 移动 8 其他
pub fn item_stat(items: &[u8], id: u8) -> Option<u8> {
    let t = *items.get(id as usize * 25 + 17)?;
    Some(match t {
        0..=9 | 0x18 => 0,
        0xA..=0xD | 0x19 => 2,
        0xE..=0x11 | 0x1A => 1,
        0x1B => 3,
        0x1C => 4,
        0x1D => 5,
        0x1E => 6,
        0x20 => 7,
        0x1F => 8,
        _ => return None,
    })
}

pub fn item_name(items: &[u8], id: u8) -> String {
    let o = id as usize * 25;
    let Some(r) = items.get(o..o + 17) else { return String::new() };
    let e = r.iter().position(|&b| b == 0).unwrap_or(17);
    encoding_rs::GBK.decode(&r[..e]).0.to_string()
}

/// 物品大类（原作 FUN_0040cb6d）：0 武器 1 防具 2 辅助 3 消耗品
pub fn item_cat(t: u8) -> u8 {
    match t {
        0..=0x0D => 0,
        0x0E..=0x11 => 1,
        0x12..=0x3E => 2,
        _ => 3,
    }
}

/// 固有武器·防具（原作 FUN_0040cbf1：武器·防具中种类为奇数）
pub fn item_unique(items: &[u8], id: u8) -> bool {
    let t = items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
    t < 0x12 && t & 1 == 1
}

/// 兵种（原作 FUN_00407bc0 / FUN_00406ca6）：职业小于 0x27 为 /3（0 君主系 .. 12 舞姬系）
pub fn job_group(job: u8) -> usize {
    if job < 0x27 { job as usize / 3 } else if job < 0x35 { job as usize - 0x1A } else { 0x1B }
}

/// 武器·防具等级修正值（原作 FUN_0040caf7）：基础值加上成长值 等级−1 次（不超过 255）
pub fn item_power(items: &[u8], id: u8, lv: u8) -> u16 {
    let rec = |i: usize| items.get(id as usize * 25 + i).copied().unwrap_or(0) as u16;
    if item_cat(rec(17) as u8) >= 2 {
        return rec(21);
    }
    let mut v = rec(21);
    for _ in 1..lv.max(1) {
        v = (v + rec(23)).min(255);
    }
    v
}

/// 一件物品为能力 stat 增加的值（原作 FUN_00463dfb）：种类能力相同则 item_power（辅助为基础值），
/// 固有武器·防具则在特殊种类(+18) 0x18..0x20 指向的能力上再加特殊值(+22)（FUN_00406b2e）
pub fn item_bonus(items: &[u8], id: u8, lv: u8, stat: u8) -> u16 {
    let mut b = 0;
    if item_stat(items, id) == Some(stat) {
        b += item_power(items, id, lv);
    }
    if item_unique(items, id) {
        let r = |i: usize| items.get(id as usize * 25 + i).copied().unwrap_or(0);
        let ks = match r(18) {
            0x18 => 0,
            0x19 => 2,
            0x1A => 1,
            0x1B => 3,
            0x1C => 4,
            0x1D => 5,
            0x1E => 6,
            0x1F => 8,
            0x20 => 7,
            _ => 0xFF,
        };
        if ks == stat {
            b += r(22) as u16;
        }
    }
    b
}

impl Officer {
    pub fn from_data(person: usize, r: &[u8]) -> Self {
        let g = |i: usize| r.get(i).copied().unwrap_or(0);
        let item = |v: u8| if v == 0xFF { None } else { Some((v, 1)) };
        let base = [g(18), g(19), g(20), g(21), g(22)];
        let raw_hp = g(23) as u16 | (g(24) as u16) << 8;
        let raw_mp = g(25) as u16;
        Officer {
            person,
            job: g(26),
            level: g(27).max(1),
            exp: g(28).min(99),
            stats: base.map(|v| v as u16),
            base,
            max_hp: raw_hp.min(500),
            max_mp: raw_mp.min(250),
            weapon: item(g(29)),
            armor: item(g(30)),
            acc: if g(31) == 0xFF { None } else { Some(g(31)) },
            gear_exp: [0; 2],
            test_999: false,
            merit_alloc: [0; 5],
            merit_spent: 0,
            raw_hp,
            raw_mp,
            trainer_exp: false,
        }
    }

    /// 初始能力等级（原作 FUN_0040769c）：<25 1, <35 2, <45 3, 其余 4
    pub fn base_grade(v: u8) -> u16 {
        match v {
            0..=24 => 1,
            25..=34 => 2,
            35..=44 => 3,
            _ => 4,
        }
    }

    /// 提升 n 级（原作 FUN_00407758，最大 50）
    pub fn level_up(&mut self, jobs: &[u8], n: u8) {
        let n = n.min(50u8.saturating_sub(self.level));
        let jt = |i: usize| jobs.get(self.job as usize * 27 + 2 + i).copied().unwrap_or(0) as u16;
        for _ in 0..n {
            for i in 0..5 {
                let g = (jt(i) + Self::base_grade(self.base[i])) >> 1;
                self.stats[i] = (self.stats[i] + g).min(255);
            }
            if !self.test_999 {
                self.max_hp = (self.max_hp + jt(5)).min(500);
                self.max_mp = (self.max_mp + jt(6)).min(250);
            }
        }
        self.level += n;
    }

    /// 将等级设为 target（不会下降）
    pub fn set_level(&mut self, jobs: &[u8], target: u8) {
        if target > self.level {
            self.level_up(jobs, target - self.level);
        }
    }

    /// 功勋模式完全重算：当前基础能力 / 等级 / 当前兵种代入原版成长公式，
    /// 五项能力与 HP·MP 上限全部替换（可升可降，不保留原值），见设计文档 §2.3。
    /// 注意：加入路径 enlist 从等级 0 起累计 lv 次成长，所以这里用 level（L）而不是 L−1。
    pub fn recalc_full(&mut self, jobs: &[u8]) {
        let jt = |i: usize| jobs.get(self.job as usize * 27 + 2 + i).copied().unwrap_or(0) as u16;
        for i in 0..5 {
            let g = (jt(i) + Self::base_grade(self.base[i])) >> 1;
            self.stats[i] = (self.base[i] as u16 + self.level as u16 * g).min(255);
        }
        if !self.test_999 {
            self.max_hp = self.raw_hp.saturating_add(self.level as u16 * jt(5)).min(500);
            self.max_mp = self.raw_mp.saturating_add(self.level as u16 * jt(6)).min(250);
        }
    }

    pub(crate) fn clear_merit_ledger(&mut self) {
        self.merit_alloc = [0; 5];
        self.merit_spent = 0;
    }

    pub(crate) fn clear_merit_data(&mut self) {
        self.clear_merit_ledger();
        self.raw_hp = 0;
        self.raw_mp = 0;
    }

    pub(crate) fn gain_exp_with_merit(&mut self, jobs: &[u8], e: u32, merit: bool) -> u8 {
        let ups = self.gain_exp(jobs, e);
        if merit && ups > 0 {
            self.recalc_full(jobs);
        }
        ups
    }

    /// 装备修正（原作 FUN_00407ffe）：武器·防具·辅助各自 item_bonus 之和
    pub fn equip_bonus(&self, items: &[u8], stat: u8) -> u16 {
        let mut b = 0;
        for (id, lv) in [self.weapon, self.armor].into_iter().flatten() {
            b += item_bonus(items, id, lv, stat);
        }
        if let Some(id) = self.acc {
            b += item_bonus(items, id, 1, stat);
        }
        // 原作按单字节累加（FUN_00407ffe：char 求和）— 超过 255 则从 0 重新开始
        b & 0xFF
    }

    /// 计入装备的最大 HP·MP（原作 FUN_004075bb / FUN_004075ea：修正 5·6，上限 500·250）
    pub fn hp_max(&self, items: &[u8]) -> u16 {
        if self.test_999 {
            return 999;
        }
        (self.max_hp + self.equip_bonus(items, 5)).min(500)
    }

    pub fn mp_max(&self, items: &[u8]) -> u16 {
        if self.test_999 {
            return 999;
        }
        (self.max_mp + self.equip_bonus(items, 6)).min(250)
    }

    /// 该武将能否装备（原作 FUN_00407cf7）：消耗品不可，辅助要求 +23 限制部队（0xFF 全部）与兵种相同，
    /// 武器·防具查职业表 +9+种类
    pub fn can_equip(&self, items: &[u8], jobs: &[u8], id: u8) -> bool {
        let Some(r) = items.get(id as usize * 25..id as usize * 25 + 25) else { return false };
        match item_cat(r[17]) {
            3 => false,
            2 => r[23] == 0xFF || r[23] as usize == job_group(self.job),
            _ => jobs.get(self.job as usize * 27 + 9 + r[17] as usize).copied().unwrap_or(0) != 0,
        }
    }

    /// 实际能力值（上限 400，士气·爆发 300）
    pub fn value(&self, items: &[u8], stat: u8) -> u16 {
        let cap = if stat >= 3 { 300 } else { 400 };
        (self.stats[stat as usize] + self.equip_bonus(items, stat)).min(cap)
    }

    /// 增加经验值（原作 FUN_00408d42：每 100 升一级，仅主要武将(0..25)）。返回：提升的等级数
    pub fn gain_exp(&mut self, jobs: &[u8], e: u32) -> u8 {
        if (self.person >= 0x1A && !self.trainer_exp) || self.level >= 50 {
            return 0;
        }
        let mut total = self.exp as u32 + e;
        let mut ups = 0;
        while total >= 100 && self.level < 50 {
            total -= 100;
            self.level_up(jobs, 1);
            ups += 1;
        }
        self.exp = if self.level >= 50 { 0 } else { total as u8 };
        ups
    }

    /// 装备经验值基础值（原作 FUN_0040765d）：辅助装备“其他”值，最小 10
    pub fn gear_base(&self, items: &[u8]) -> u32 {
        (self.equip_bonus(items, 8) as u32).max(10)
    }

    /// 装备最大等级（原作 FUN_004086c6 / FUN_0040cbf1）：武器·防具中种类为奇数则 9，否则 3
    pub fn gear_max(items: &[u8], id: u8) -> u8 {
        let k = items.get(id as usize * 25 + 17).copied().unwrap_or(0);
        if k < 0x12 && k & 1 == 1 { 9 } else { 3 }
    }

    /// 增加武器(0)·防具(1)经验值（原作 FUN_004086c6：每 100 升一级）。返回：是否升级
    pub fn gain_gear_exp(&mut self, items: &[u8], slot: usize, e: u32) -> bool {
        let g = if slot == 0 { &mut self.weapon } else { &mut self.armor };
        let Some((id, lv)) = g.as_mut() else { return false };
        let cap = Self::gear_max(items, *id);
        if *lv >= cap || e == 0 {
            return false;
        }
        let mut total = self.gear_exp[slot] as u32 + e;
        let mut up = false;
        while total >= 100 && *lv < cap {
            total -= 100;
            *lv += 1;
            up = true;
        }
        self.gear_exp[slot] = if *lv >= cap { 0 } else { total as u8 };
        up
    }

    /// 脚本装备指定（原作 FUN_004081dc）：栏 0 武器 = 值 − 2，1 防具 = 值 + 36，2 辅助 = 值 + 51。
    /// 物品种类不属于该栏或职业无法使用则忽略。等级 0 = 自动（普通：等级 < 36 则 (等级%12)/4+1，否则 3 /
    /// 固有：等级/4+1，最大 9），其他 = 至最大等级
    pub fn script_equip(&mut self, items: &[u8], jobs: &[u8], slot: u8, v: i32, lv: i32) {
        let id = match slot {
            0 => v - 2,
            1 => v + 0x24,
            _ => v + 0x33,
        };
        if !(0..0x68).contains(&id) {
            return;
        }
        let id = id as u8;
        let t = items.get(id as usize * 25 + 17).copied().unwrap_or(0xFF);
        let cat = if t < 0x0E { 0 } else if t < 0x12 { 1 } else if t < 0x3F { 2 } else { 3 };
        if cat != slot {
            return;
        }
        if !self.can_equip(items, jobs, id) {
            return;
        }
        let unique = t < 0x12 && t & 1 == 1;
        let max = if unique { 9 } else { 3 };
        let level = if lv == 0 {
            if !unique {
                if self.level < 36 { (self.level % 12) / 4 + 1 } else { 3 }
            } else {
                (self.level / 4 + 1).min(9)
            }
        } else {
            (lv.clamp(1, 255) as u8).min(max)
        };
        match slot {
            0 => {
                self.weapon = Some((id, level));
                self.gear_exp[0] = 0;
            }
            1 => {
                self.armor = Some((id, level));
                self.gear_exp[1] = 0;
            }
            _ => self.acc = Some(id),
        }
    }

    /// 修正旧版直接套用脚本装备编号而错误写入的装备（读取存档时）
    pub fn fix_legacy_gear(&mut self) {
        match self.person {
            // R_00 op3e [0, 25]：倚天剑 (23) 却成了青龙偃月刀 (25)
            0 if self.weapon.map(|w| w.0) == Some(25) => self.weapon = self.weapon.map(|w| (23, w.1)),
            // R_48 op3e [3, 27, .., 11]：青龙偃月刀 (25) + 赤兔马 (62)
            3 => {
                if self.weapon.map(|w| w.0) == Some(27) {
                    self.weapon = self.weapon.map(|w| (25, w.1));
                }
                if self.acc == Some(11) {
                    self.acc = Some(62);
                }
            }
            // R_22 op3e [8, .., 23]：孟德新书 (74)
            8 if self.acc == Some(23) => self.acc = Some(74),
            // R_33·R_46 op3e [9, .., 15]：铁头盔 (66)
            9 if self.acc == Some(15) => self.acc = Some(66),
            _ => {}
        }
    }

    /// 与等级对应的基础装备（原作 FUN_004083d7）：从职业可用的首个武器系列(职业 +9..+22) / 防具系列(+23..+26) 中
    /// 等阶 = min(等级/12, 2)，物品等级 = 等级 < 36 则 (等级%12)/4+1，否则 3。武器 = 系列/2×3+等阶，防具 = 0x26 + 同式
    pub fn auto_equip(&mut self, jobs: &[u8], slot: u8) {
        self.equip_tiered(jobs, slot, false);
    }

    /// lower（FUN_004083d7 参数 1，加入时）：低一阶 — 等级减一，若为 0 则首阶为 Lv1，其上为下一阶 Lv3
    fn equip_tiered(&mut self, jobs: &[u8], slot: u8, lower: bool) {
        let mut tier = (self.level / 12).min(2);
        let mut lv = if self.level < 36 { (self.level % 12) / 4 + 1 } else { 3 };
        if lower {
            lv -= 1;
            if lv == 0 {
                lv = if tier == 0 { 1 } else { 3 };
                tier = tier.saturating_sub(1);
            }
        }
        let can = |k: usize| jobs.get(self.job as usize * 27 + 9 + k).copied().unwrap_or(0) != 0;
        let (range, base) = if slot == 0 { (0..14, 0u8) } else { (14..18, 0x26u8) };
        let start = range.start;
        if let Some(k) = range.clone().find(|&k| can(k)) {
            let id = base + ((k - start) / 2) as u8 * 3 + tier;
            let g = Some((id, lv));
            if slot == 0 {
                self.weapon = g;
            } else {
                self.armor = g;
            }
            self.gear_exp[slot as usize] = 0;
        }
    }

    /// 列表部队（原作 FUN_0044ecdc → FUN_004449e5）：根据原始资料状态确定兵种和等级。晋升值 1 = Lv15 +1，2 = Lv15 +1 / Lv30 +2。
    /// 普通士兵（人物超过 0xAD）不使用晋升值而按章（0 无，1 → 1，2·3 → 2）。能力增加 FUN_00408dbd 的量
    pub fn deploy(&mut self, jobs: &[u8], rank: u8, chapter: u8, lv: u8) {
        let rank = if self.person > 0xAD {
            match chapter {
                0 => 0,
                1 => 1,
                2 | 3 => 2,
                _ => rank,
            }
        } else {
            rank
        };
        if self.job < 0x27 {
            self.job += match rank {
                1 if lv > 14 => 1,
                2 if lv >= 30 => 2,
                2 if lv > 14 => 1,
                _ => 0,
            };
        }
        self.level = lv;
        for i in 0..7 {
            let v = self.deploy_gain(jobs, i);
            match i {
                0..=4 => self.stats[i] = (self.stats[i] + v).min(255),
                5 => self.max_hp = (self.max_hp + v).min(500),
                _ => self.max_mp = (self.max_mp + v).min(250),
            }
        }
    }

    /// 每升一级能力 i 的增幅（原作 FUN_00407758）：兵种表，能力 5 项为初始能力等级与均值
    fn gain_of(&self, jobs: &[u8], job: u8, i: usize) -> u16 {
        let j = jobs.get(job as usize * 27 + 2 + i).copied().unwrap_or(0) as u16;
        if i < 5 { (j + Self::base_grade(self.base[i])) >> 1 } else { j }
    }

    /// 到当前等级能力 i 的增长量（原作 FUN_00408dbd）：晋升兵种每前 15 级使用下一兵种的增幅（原作如此，2 阶也直接取下一兵种）
    fn deploy_gain(&self, jobs: &[u8], i: usize) -> u16 {
        let mut n = self.level.saturating_sub(1) as u16;
        let mut v = 0;
        if self.job < 0x27 {
            let k = self.job % 3;
            if k == 2 && self.level >= 30 {
                v += self.gain_of(jobs, self.job - 1, i) * 15;
                n = n.saturating_sub(15);
            }
            if k != 0 && n + 1 > 14 {
                v += self.gain_of(jobs, self.job - 1, i) * 15;
                n = n.saturating_sub(15);
            }
        }
        v + n * self.gain_of(jobs, self.job, i)
    }

    /// 招收晋升（原作 FUN_0041fa2b）：HP·MP 为当前兵种增幅的 2 倍
    pub fn promote_gain(&mut self, jobs: &[u8]) {
        self.max_hp = (self.max_hp + self.gain_of(jobs, self.job, 5) * 2).min(500);
        self.max_mp = (self.max_mp + self.gain_of(jobs, self.job, 6) * 2).min(250);
    }

    /// 加入时培养（原作 FUN_0040c70f）：从等级 0 升 lv 次（增幅按初始兵种），之后兵种晋升 Lv15 +1 / Lv30 +2，
    /// 武器·防具比该等级自动装备低一阶（FUN_004083d7 参数 1）
    pub fn enlist(&mut self, jobs: &[u8], lv: u8) {
        self.level = 0;
        self.level_up(jobs, lv);
        if self.job < 0x27 {
            self.job += if lv < 15 { 0 } else if lv < 30 { 1 } else { 2 };
        }
        self.equip_tiered(jobs, 0, true);
        self.equip_tiered(jobs, 1, true);
    }

    /// 装备特殊效果（原作 FUN_00407df9 / FUN_00407ee2）：武器·防具为特殊武器（种类奇数，小于 0x12）时
    /// +18 特殊种类等于 code 则 +22 特殊值，辅助 +17 种类等于 code 则 +21 基础值。没有则 None
    pub fn special(&self, items: &[u8], code: u8) -> Option<u8> {
        let rec = |id: u8| items.get(id as usize * 25..id as usize * 25 + 25);
        let mut v = None;
        for (id, _) in [self.weapon, self.armor].into_iter().flatten() {
            if let Some(r) = rec(id) {
                if r[17] < 0x12 && r[17] & 1 == 1 && r[18] == code {
                    v = Some(r[22]);
                }
            }
        }
        if let Some(r) = self.acc.and_then(rec) {
            if r[17] == code {
                v = Some(r[21]);
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_officer_without_test_999_deserializes() {
        // 442e48e 之前写入的旧存档没有 test_999 字段
        let s = r#"{"person":6,"job":12,"level":3,"exp":0,"stats":[58,46,37,39,48],"base":[46,40,31,33,39],"max_hp":120,"max_mp":20,"weapon":null,"armor":null,"acc":null,"gear_exp":[0,0]}"#;
        let o: Officer = serde_json::from_str(s).unwrap();
        assert!(!o.test_999);
        assert_eq!(o.hp_max(&[]), 120);
        assert_eq!(o.mp_max(&[]), 20);
        assert_eq!(o.merit_alloc, [0; 5]);
        assert_eq!(o.merit_spent, 0);
        assert_eq!(o.raw_hp, 0);
        assert_eq!(o.raw_mp, 0);
    }

    #[test]
    fn base_grade_thresholds_and_from_data_raw_caps() {
        for (v, g) in [(0, 1), (24, 1), (25, 2), (34, 2), (35, 3), (44, 3), (45, 4), (50, 4)] {
            assert_eq!(Officer::base_grade(v), g, "base_grade({v})");
        }
        let mut r = vec![0u8; 32];
        r[18..23].copy_from_slice(&[24, 25, 34, 35, 44]);
        r[23] = 0x58;
        r[24] = 0x02; // 600
        r[25] = 255;
        r[26] = 0;
        r[27] = 1;
        r[29] = 255;
        r[30] = 255;
        r[31] = 255;
        let o = Officer::from_data(0, &r);
        assert_eq!(o.base, [24, 25, 34, 35, 44]);
        assert_eq!((o.raw_hp, o.max_hp), (600, 500));
        assert_eq!((o.raw_mp, o.max_mp), (255, 250));
    }

    #[test]
    fn gain_exp_with_merit_only_recalculates_when_level_changes() {
        let mut jobs = vec![0u8; 27];
        for i in 0..5 {
            jobs[2 + i] = 4;
        }
        jobs[7] = 5;
        jobs[8] = 2;
        let mut o = Officer {
            person: 0, job: 0, level: 10, exp: 0,
            stats: [200; 5], base: [45; 5], max_hp: 400, max_mp: 200,
            weapon: None, armor: None, acc: None, gear_exp: [0; 2], test_999: false,
            merit_alloc: [0; 5], merit_spent: 0, raw_hp: 100, raw_mp: 30,
            trainer_exp: false,
        };
        assert_eq!(o.gain_exp_with_merit(&jobs, 50, true), 0);
        assert_eq!(o.stats, [200; 5], "经验未满 100 时不重算");
        assert_eq!(o.level, 10);
        assert_eq!(o.gain_exp_with_merit(&jobs, 50, true), 1);
        assert_eq!(o.stats, [89; 5], "升级后 base45 + 11 × 4 = 89");
        assert_eq!((o.max_hp, o.max_mp), (155, 52));
        o.level = 50;
        o.stats = [200; 5];
        assert_eq!(o.gain_exp_with_merit(&jobs, 100, true), 0);
        assert_eq!(o.stats, [200; 5], "满级不再触发重算");
    }

    #[test]
    fn recalc_full_uses_current_job_level_and_raw_hp_mp() {
        // job0: 五维成长档 4 / HP 5 / MP 2；job1: 五维成长档 3 / HP 2 / MP 1
        let mut jobs = vec![0u8; 54];
        for i in 0..5 {
            jobs[2 + i] = 4;
            jobs[27 + 2 + i] = 3;
        }
        jobs[7] = 5;
        jobs[8] = 2;
        jobs[27 + 7] = 2;
        jobs[27 + 8] = 1;
        let mut o = Officer {
            person: 0, job: 0, level: 10, exp: 0,
            stats: [200; 5], base: [45; 5], max_hp: 400, max_mp: 200,
            weapon: None, armor: None, acc: None, gear_exp: [0; 2], test_999: false,
            merit_alloc: [0; 5], merit_spent: 0, raw_hp: 100, raw_mp: 30,
            trainer_exp: false,
        };
        o.recalc_full(&jobs);
        assert_eq!(o.stats, [85; 5], "base45(档4)+job档4 => 成长4，Lv10 累加40；旧 stats 被完全替换");
        assert_eq!((o.max_hp, o.max_mp), (150, 50));
        o.job = 1;
        o.recalc_full(&jobs);
        assert_eq!(o.stats, [75; 5], "当前兵种 job1 档3 => (3+4)/2=3");
        assert_eq!((o.max_hp, o.max_mp), (120, 40));
        o.level = 50;
        o.base = [50; 5];
        o.raw_hp = 1000;
        o.raw_mp = 300;
        o.job = 0;
        o.recalc_full(&jobs);
        assert_eq!(o.stats, [250; 5]);
        assert_eq!((o.max_hp, o.max_mp), (500, 250), "上限截断");
        o.raw_hp = u16::MAX;
        o.raw_mp = u16::MAX;
        o.recalc_full(&jobs);
        assert_eq!((o.max_hp, o.max_mp), (500, 250));
        o.test_999 = true;
        o.max_hp = 999;
        o.max_mp = 999;
        o.recalc_full(&jobs);
        assert_eq!((o.max_hp, o.max_mp), (999, 999));
    }

    #[test]
    fn test_999_round_trips() {
        let s = r#"{"person":0,"job":0,"level":1,"exp":0,"stats":[1,1,1,1,1],"base":[1,1,1,1,1],"max_hp":100,"max_mp":50,"weapon":null,"armor":null,"acc":null,"gear_exp":[0,0],"test_999":true}"#;
        let o: Officer = serde_json::from_str(s).unwrap();
        assert!(o.test_999);
        assert_eq!(o.hp_max(&[]), 999);
        assert_eq!(o.mp_max(&[]), 999);
        let out = serde_json::to_string(&o).unwrap();
        assert!(out.contains("\"test_999\":true"));
    }
}
