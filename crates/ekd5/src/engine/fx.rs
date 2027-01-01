//! 计略·地图演出动画（原版 MEFF.E5 包 / MCALLnn.E5 单独文件，FUN_00401360 / FUN_004021bc / FUN_004025df）。
//! 头部 20 字节：+0 阶段数，+1 图像数，+2 叠加图像数，+3 调色板数，+4 延迟（×50），+8 宽，+12 高，+16 音效（SE_M_nn）。
//! 阶段 20 字节：+0 图像，+1 调色板（0x28 以上 = 画面调色板），+2 混合方式（使用叠加图像时为叠加图像编号），+3 强度，
//! +4 使用叠加图像，+8 dx，+12 dy，
//! +16 标记（若第 0 阶段不是 2 则在第 0 阶段发声，3 = 在该阶段发声，1 = 目标命中的瞬间）。
//! 之后是图像（宽×高）×（图像数 + 叠加图像数），调色板 768 字节（R,G,B）× 调色板数。

use super::screen::Screen;
use std::rc::Rc;

/// 计略编号 → 演出（原版表 0x48f718：小于 100 = MEFF 项，100 以上 = MCALL(n−100)，255 = 无）
pub const STRATEGY_FX: [u8; 68] = [
    0, 1, 0, 100, 57, 2, 3, 2, 101, 3, 4, 5, 4, 102, 4, 6, 7, 6, 103, 8, 31, 24, 32, 20, 20, 21, 21, 18, 18, 19, 19, 25, 25, 23, 23, 26, 26, 27, 104, 9, 10, 9, 10, 10, 11, 12, 28,
    28, 30, 15, 15, 16, 16, 13, 13, 14, 14, 29, 255, 255, 255, 13, 31, 17, 106, 105, 107, 108,
];

pub struct Fx {
    data: Rc<Vec<u8>>,
    steps: usize,
    imgs: usize,
    masks: usize,
    w: usize,
    h: usize,
    delay: u32,
    pub sound: u8,
    /// 自身调色板（4 位 RGB）
    pals: Vec<[[u8; 3]; 256]>,
    /// 画面调色板（4 位 RGB）
    scr: [[u8; 3]; 256],
    /// 4 位 RGB → 画面颜色编号（原版 0x4bc2a0 色立方体）
    cube: Vec<u8>,
    /// 绘制中心（地图坐标像素）
    pub centers: Vec<(i32, i32)>,
    pub step: usize,
    /// 从开始起经过的 tick
    t: u32,
    /// 本 tick 是否进入新阶段
    fresh: bool,
}

impl Fx {
    pub fn parse(data: Rc<Vec<u8>>, scr_pal: &crate::palette::Palette, centers: Vec<(i32, i32)>) -> Option<Fx> {
        let d = &data;
        let u32at = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
        let (steps, imgs, masks, pals) = (*d.first()? as usize, *d.get(1)? as usize, *d.get(2)? as usize, *d.get(3)? as usize);
        let (w, h) = (u32at(8)?, u32at(12)?);
        if w == 0 || h == 0 || w > 640 || h > 480 {
            return None;
        }
        let delay = (u32at(4)? / 50).max(1) as u32;
        let pal_at = 20 + steps * 20 + (imgs + masks) * w * h;
        // 原版调色板为 4 位（0..15）。也有文件用高 4 位存放，两种都接受。顺序 B,R,G
        let v = |x: u8| if x < 16 { x } else { x >> 4 };
        let pals = (0..pals)
            .map(|k| {
                let mut p = [[0u8; 3]; 256];
                for (i, c) in p.iter_mut().enumerate() {
                    let o = pal_at + k * 0x300 + i * 3;
                    let s = d.get(o..o + 3).unwrap_or(&[0, 0, 0]);
                    *c = [v(s[1]), v(s[2]), v(s[0])];
                }
                p
            })
            .collect();
        let scr = std::array::from_fn(|i| scr_pal[i].map(|x| x >> 4));
        let cube = (0..4096u32).map(|i| crate::palette::nearest(scr_pal, [((i >> 8) as u8) << 4, (((i >> 4) & 15) as u8) << 4, ((i & 15) as u8) << 4])).collect();
        Some(Fx { sound: *d.get(16)?, data, steps, imgs, masks, w, h, delay, pals, scr, cube, centers, step: 0, t: 0, fresh: true })
    }

    fn rec(&self, i: usize, k: usize) -> u8 {
        self.data.get(20 + i * 20 + k).copied().unwrap_or(0)
    }

    fn rec_i32(&self, i: usize, k: usize) -> i32 {
        let o = 20 + i * 20 + k;
        self.data.get(o..o + 4).map_or(0, |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// 本阶段的声音
    pub fn sound_now(&self) -> bool {
        self.fresh && ((self.step == 0 && self.rec(0, 16) != 2) || self.rec(self.step, 16) == 3)
    }

    /// 本阶段命中的瞬间
    pub fn hit_now(&self) -> bool {
        self.fresh && self.rec(self.step, 16) == 1
    }

    pub fn has_hit(&self) -> bool {
        (0..self.steps).any(|i| self.rec(i, 16) == 1)
    }

    /// 一个 tick。结束时返回 true。每个阶段的延迟 × 1/20 秒（= 1.5 tick）累积换算
    pub fn advance(&mut self) -> bool {
        self.t += 1;
        let step = (self.t * 2 / (self.delay * 3)) as usize;
        self.fresh = step != self.step;
        self.step = step;
        self.step >= self.steps
    }

    /// 绘制（原版 FUN_004025df → FUN_0043230a / 叠加图像时为 FUN_00432678）。
    /// 原版颜色每通道 4 位。用图像亮度 L = (R+G+B)/3 决定底色透出量 k 并混合：
    /// k = 方式 × (256 − L × 强度) / 16（叠加图像：(256 − 叠加) × (256 − L × 强度) / 256），
    /// 结果 = (底色 × k + 图像 × (256 − k × (16 − 强度) / 16)) / 256，超过 15 则取 15。
    /// 方式 16·强度 16 时，只有明亮处浓重、暗色边缘透出底色的加法合成。
    pub fn render(&self, scr: &mut Screen, cam: (i32, i32)) {
        if self.step >= self.steps {
            return;
        }
        let img = self.rec(self.step, 0) as usize;
        if img >= self.imgs {
            return;
        }
        let (mode, level) = (self.rec(self.step, 2) as u32, self.rec(self.step, 3) as u32);
        let masked = self.rec_i32(self.step, 4) != 0;
        let pal_no = self.rec(self.step, 1) as usize;
        let pal = if pal_no < 0x28 { self.pals.get(pal_no) } else { None };
        let (dx, dy) = (self.rec_i32(self.step, 8), self.rec_i32(self.step, 12));
        let base = 20 + self.steps * 20 + img * self.w * self.h;
        let mask_base = (masked && (mode as usize) < self.masks).then(|| 20 + self.steps * 20 + (self.imgs + mode as usize) * self.w * self.h);
        if masked && mask_base.is_none() {
            return;
        }
        // 直接覆盖（原版 FUN_004025df：方式为 0 且无自身调色板时只排除透明色后复制）
        let plain = !masked && mode == 0 && pal.is_none();
        let (sw, sh) = (scr.w as i32, scr.h as i32);
        for &(cx, cy) in &self.centers {
            let (x0, y0) = (cx - cam.0 - self.w as i32 / 2 + dx, cy - cam.1 - self.h as i32 / 2 + dy);
            for y in 0..self.h {
                let ty = y0 + y as i32;
                if ty < 0 || ty >= sh {
                    continue;
                }
                for x in 0..self.w {
                    let tx = x0 + x as i32;
                    if tx < 0 || tx >= sw {
                        continue;
                    }
                    let Some(&c) = self.data.get(base + y * self.w + x) else { return };
                    if c == 0 {
                        continue;
                    }
                    let at = ty as usize * scr.w + tx as usize;
                    if plain {
                        scr.set_index(at, c);
                        continue;
                    }
                    let s = pal.map_or(self.scr[c as usize], |p| p[c as usize]);
                    let lum = (s[0] as u32 + s[1] as u32 + s[2] as u32) / 3;
                    let k = if let Some(mb) = mask_base {
                        let m = self.data.get(mb + y * self.w + x).copied().unwrap_or(0) as u32;
                        if m == 0 && level == 0 {
                            continue;
                        }
                        if m == 0xFF {
                            0
                        } else {
                            (0x100 - m) * (0x100 - lum * level) >> 8
                        }
                    } else {
                        if mode == 0x10 && level == 0 {
                            continue;
                        }
                        mode * (0x100 - lum * level) >> 4
                    };
                    let out = if k == 0 {
                        s
                    } else {
                        let b = self.scr[scr.px[at] as usize];
                        let ws = 0x100u32.wrapping_sub(k * (0x10 - level) >> 4);
                        std::array::from_fn(|i| ((b[i] as u32 * k).wrapping_add(s[i] as u32 * ws) >> 8).min(15) as u8)
                    };
                    scr.set_index(at, self.cube[(out[0] as usize) << 8 | (out[1] as usize) << 4 | out[2] as usize]);
                }
            }
        }
    }
}
