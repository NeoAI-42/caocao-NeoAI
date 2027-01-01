//! 曹操传(1998) 数据格式与脚本的独立实现。
pub mod eex;
pub mod font;
pub mod officer;
pub mod engine;
pub mod ls12;
pub mod palette;
pub mod strategy;
pub mod vm;

/// IMSG.E5 记录长度：韩文版 216，简体中文版 200 — 按文件长度判定
pub fn imsg_stride(len: usize) -> usize {
    if len % 216 == 0 { 216 } else if len % 200 == 0 { 200 } else { 216 }
}

/// IMSG.E5 的第 i 条记录（含长度判定）
pub fn imsg_record(m: &[u8], i: usize) -> Option<&[u8]> {
    let s = imsg_stride(m.len());
    m.get(i * s..(i + 1) * s)
}
