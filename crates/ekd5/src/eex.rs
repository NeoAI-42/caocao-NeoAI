//! EEX 脚本（原作 FUN_00412643 / FUN_00412471 / FUN_00412978 / FUN_00412dbf）。
//! 头部："EEX\0" 版本(1) 子版本(2) + 数据块（u16 种类, u16 长度, 数据）… 种类 0 = 结束。
//! 接着是 u32 节偏移表（个数 = 首偏移−头部末尾 / 4）。节：u16 块数，块 = u16 长度 + [头部条件指令…op0] + u16 正文长度 + 正文。
//! 正文：指令…op0。op1(IF) 后跟一个条件指令，接着 u16 长度 + 嵌套正文。
//! 指令 = u16 编号 + 参数。参数 = u16 标记 + 值（标记 4 = u32，5 = C 字符串，其余 u16）。标记 1 = 无标记的 u16。

#[derive(Debug, Clone)]
pub struct Script {
    pub data: Vec<u8>,
    pub sections: Vec<usize>,
}

pub fn parse(d: Vec<u8>) -> Option<Script> {
    if d.get(..4)? != b"EEX\0" {
        return None;
    }
    let mut p = 6;
    loop {
        let t = u16::from_le_bytes(d.get(p..p + 2)?.try_into().ok()?);
        let l = u16::from_le_bytes(d.get(p + 2..p + 4)?.try_into().ok()?) as usize;
        p += 4 + l;
        if t == 0 {
            break;
        }
    }
    let first = u32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?) as usize;
    let n = first.checked_sub(p)? / 4;
    let sections = (0..n).map(|i| u32::from_le_bytes(d[p + i * 4..p + i * 4 + 4].try_into().unwrap()) as usize).collect();
    Some(Script { data: d, sections })
}
