//! KOEI Ls12 包（原作 FUN_004221f9 / FUN_00422147 / FUN_0042202a）。
//! "Ls12" + 空白 12 字节，0x10：字节替换字典 256，0x110：条目（BE u32 压缩大小, 原始大小, 偏移）… 压缩大小 0 = 结束。
//! 压缩：从 MSB 起读取的位流。符号 = （1 的个数 n + 0）与等长的 n+1 位 → 值 = 前部分 + 后部分。
//! 值 < 256 → 字典[值] 一个字节，否则 距离 = 值−256，长度 = 下一符号 + 3 复制。压缩大小 = 原始大小则未压缩。

pub fn is_ls12(d: &[u8]) -> bool {
    d.len() >= 0x110 && &d[..4] == b"Ls12"
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub packed: usize,
    pub size: usize,
    pub offset: usize,
}

fn be32(d: &[u8], p: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(p..p + 4)?.try_into().ok()?) as usize)
}

pub fn entries(d: &[u8]) -> Vec<Entry> {
    let mut out = Vec::new();
    if !is_ls12(d) {
        return out;
    }
    let mut p = 0x110;
    while let (Some(packed), Some(size), Some(offset)) = (be32(d, p), be32(d, p + 4), be32(d, p + 8)) {
        if packed == 0 {
            break;
        }
        out.push(Entry { packed, size, offset });
        p += 12;
    }
    out
}

struct Bits<'a> {
    d: &'a [u8],
    p: usize,
    b: u8,
}

impl Bits<'_> {
    fn bit(&mut self) -> u32 {
        let v = self.d.get(self.p).map_or(0, |&x| (x >> (7 - self.b)) & 1) as u32;
        self.b += 1;
        if self.b == 8 {
            self.b = 0;
            self.p += 1;
        }
        v
    }
    fn code(&mut self) -> u32 {
        let (mut c, mut n) = (0u32, 0);
        loop {
            let b = self.bit();
            c = (c << 1) | b;
            n += 1;
            if b == 0 || n > 24 {
                break;
            }
        }
        let mut c2 = 0;
        for _ in 0..n {
            c2 = (c2 << 1) | self.bit();
        }
        c + c2
    }
}

/// 解压一个条目
pub fn unpack(d: &[u8], e: Entry) -> Option<Vec<u8>> {
    if e.packed == e.size {
        return d.get(e.offset..e.offset + e.size).map(|s| s.to_vec());
    }
    let dic = d.get(0x10..0x110)?;
    let mut bs = Bits { d, p: e.offset, b: 0 };
    let mut o = Vec::with_capacity(e.size);
    while o.len() < e.size {
        if bs.p > d.len() {
            return None;
        }
        let c = bs.code();
        if c < 256 {
            o.push(dic[c as usize]);
        } else {
            let dist = (c - 256) as usize;
            let len = bs.code() as usize + 3;
            if dist == 0 || dist > o.len() {
                return None;
            }
            for _ in 0..len {
                let v = o[o.len() - dist];
                o.push(v);
            }
        }
    }
    o.truncate(e.size);
    Some(o)
}

/// 包内第 i 个条目
pub fn get(d: &[u8], i: usize) -> Option<Vec<u8>> {
    unpack(d, *entries(d).get(i)?)
}
