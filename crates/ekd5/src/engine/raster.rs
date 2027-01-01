//! 浏览器的最终帧。所有图元按调用顺序直接写入同一张 RGBA 画面。
use crate::palette::Palette;
use std::collections::{HashMap, HashSet};

pub type GlyphSource = fn(char, usize, usize, bool, &mut [u8]);
type Pixel = [u8; 4];

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub enum Texture {
    Face(u16),
}

const FACE_W: usize = 64;
const FACE_H: usize = 80;
const SCALE: usize = 2;

pub(super) struct Raster {
    pub pixels: Vec<Pixel>,
    pub scale: usize,
    stride: usize,
    colors: [Pixel; 256],
    enabled: bool,
    textures: HashMap<Texture, Vec<Pixel>>,
    requested: HashSet<Texture>,
    pending: Vec<u16>,
    glyphs: HashMap<(char, usize, usize, bool), Vec<u8>>,
    source: GlyphSource,
}

impl Raster {
    pub fn new(source: GlyphSource) -> Self {
        Self {
            pixels: Vec::new(),
            scale: 1,
            stride: 0,
            colors: [[0; 4]; 256],
            enabled: true,
            textures: HashMap::new(),
            requested: HashSet::new(),
            pending: Vec::new(),
            glyphs: HashMap::new(),
            source,
        }
    }

    pub fn enable(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn take_requests(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.pending)
    }

    pub fn provide_face(&mut self, id: u16, width: usize, height: usize, rgba: &[u8]) -> bool {
        if id >= 228
            || !(FACE_W..=FACE_W * 16).contains(&width)
            || height != width / FACE_W * FACE_H
            || width % FACE_W != 0
            || rgba.len() != width * height * 4
        {
            return false;
        }
        // 按像素覆盖面积缩小。透明像素的 RGB 不参与平均，避免轮廓出现色边。
        let mut pixels = Vec::with_capacity(FACE_W * FACE_H * SCALE * SCALE);
        let (out_w, out_h) = (FACE_W * SCALE, FACE_H * SCALE);
        for y in 0..out_h {
            for x in 0..out_w {
                let (x0, x1) = (x * width / out_w, (x + 1) * width / out_w);
                let (y0, y1) = (y * height / out_h, (y + 1) * height / out_h);
                if x0 == x1 || y0 == y1 {
                    let i = (y0 * width + x0) * 4;
                    pixels.push([rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]);
                    continue;
                }
                let mut sum = [0u32; 4];
                for row in y0..y1 {
                    let start = (row * width + x0) * 4;
                    for src in rgba[start..start + (x1 - x0) * 4].chunks_exact(4) {
                        let alpha = src[3] as u32;
                        for c in 0..3 {
                            sum[c] += alpha * src[c] as u32;
                        }
                        sum[3] += alpha;
                    }
                }
                let count = ((x1 - x0) * (y1 - y0)) as u32;
                let mut pixel = [0; 4];
                if sum[3] > 0 {
                    for c in 0..3 {
                        pixel[c] = ((sum[c] + sum[3] / 2) / sum[3]) as u8;
                    }
                    pixel[3] = ((sum[3] + count / 2) / count) as u8;
                }
                pixels.push(pixel);
            }
        }
        self.textures.insert(Texture::Face(id), pixels);
        true
    }

    pub fn begin(&mut self, w: usize, h: usize, pal: &Palette) {
        self.scale = if self.enabled && !self.textures.is_empty() {
            SCALE
        } else {
            1
        };
        self.stride = w * self.scale;
        self.pixels
            .resize(self.stride * h * self.scale, [0, 0, 0, 255]);
        for (dst, &rgb) in self.colors.iter_mut().zip(pal) {
            *dst = [rgb[0], rgb[1], rgb[2], 255];
        }
    }

    pub fn clear(&mut self, c: u8) {
        self.pixels.fill(self.colors[c as usize]);
    }

    #[inline]
    fn offset(&self, i: usize) -> usize {
        let w = self.stride / self.scale;
        (i / w * self.stride + i % w) * self.scale
    }

    #[inline]
    pub fn index(&mut self, i: usize, c: u8) {
        let color = self.colors[c as usize];
        if self.scale == 1 {
            self.pixels[i] = color;
        } else {
            let p = self.offset(i);
            self.pixels[p..p + 2].fill(color);
            self.pixels[p + self.stride..p + self.stride + 2].fill(color);
        }
    }

    // 地图和面板的整行复制只做一次坐标换算，第二行复用第一行的像素。
    pub fn indexed_row(&mut self, start: usize, src: &[u8]) {
        let p = self.offset(start);
        if self.scale == 1 {
            for (dst, &c) in self.pixels[p..p + src.len()].iter_mut().zip(src) {
                *dst = self.colors[c as usize];
            }
        } else {
            let end = p + src.len() * 2;
            for (dst, &c) in self.pixels[p..end].chunks_exact_mut(2).zip(src) {
                dst.fill(self.colors[c as usize]);
            }
            self.pixels.copy_within(p..end, p + self.stride);
        }
    }

    pub fn glaze(&mut self, i: usize, c: u8) {
        let s = self.scale;
        let p = self.offset(i);
        for y in 0..s {
            for x in 0..s {
                let pixel = &mut self.pixels[p + y * self.stride + x];
                for j in 0..3 {
                    pixel[j] = ((pixel[j] as u16 + self.colors[c as usize][j] as u16) / 2) as u8;
                }
            }
        }
    }

    pub fn has_texture(&mut self, texture: Texture) -> bool {
        if !self.enabled {
            return false;
        }
        if self.textures.contains_key(&texture) {
            return true;
        }
        if self.requested.insert(texture) {
            let Texture::Face(id) = texture;
            self.pending.push(id);
        }
        false
    }

    pub fn texture_pixel(&mut self, texture: Texture, src: usize, dest: usize) {
        let pixels = &self.textures[&texture];
        let x = src % FACE_W;
        let y = src / FACE_W;
        let offset = self.offset(dest);
        for row in 0..SCALE {
            let start = ((y * SCALE + row) * FACE_W + x) * SCALE;
            let target = offset + row * self.stride;
            for col in 0..SCALE {
                blend(&mut self.pixels[target + col], pixels[start + col]);
            }
        }
    }

    pub fn glyph(
        &mut self,
        ch: char,
        x: i32,
        y: i32,
        width: usize,
        height: usize,
        color: u8,
        fx: Option<(u8, u8)>,
    ) {
        let s = self.scale;
        let (w, h) = (width * s, height * s);
        let small = matches!(fx, Some((3 | 4, _)));
        let key = (ch, w, h, small);
        if self.glyphs.len() >= 4096 && !self.glyphs.contains_key(&key) {
            self.glyphs.clear();
        }
        let mask = self.glyphs.entry(key).or_insert_with(|| {
            let mut mask = vec![0; w * h];
            (self.source)(ch, w, h, small, &mut mask);
            mask
        });
        let mut paint = |dx: i32, dy: i32, c: u8, opacity: u16| {
            let mut ink = self.colors[c as usize];
            let left = x * s as i32 + dx;
            let top = y * s as i32 + dy;
            for row in 0..h {
                let ty = top + row as i32;
                if ty < 0 || ty as usize >= self.pixels.len() / self.stride {
                    continue;
                }
                for col in 0..w {
                    let tx = left + col as i32;
                    if tx < 0 || tx as usize >= self.stride {
                        continue;
                    }
                    ink[3] = (mask[row * w + col] as u16 * opacity / 255) as u8;
                    blend(
                        &mut self.pixels[ty as usize * self.stride + tx as usize],
                        ink,
                    );
                }
            }
        };
        let d = s as i32;
        if let Some((mode, edge)) = fx {
            if mode == 2 {
                for dy in [-d, 0, d] {
                    for dx in [-d, 0, d] {
                        if dx != 0 || dy != 0 {
                            paint(dx, dy, edge, 255);
                        }
                    }
                }
            } else {
                paint(1, 1, edge, if small { 153 } else { 255 });
            }
        }
        paint(0, 0, color, 255);
    }

    pub fn finish(&mut self, level: u8) -> &[u8] {
        if level < 16 {
            for pixel in &mut self.pixels {
                for channel in &mut pixel[..3] {
                    *channel = (*channel as u16 * level as u16 / 16) as u8;
                }
            }
        }
        self.pixels.as_flattened()
    }
}

fn blend(dst: &mut Pixel, src: Pixel) {
    let alpha = src[3] as u16;
    if alpha == 255 {
        *dst = src;
    } else if alpha != 0 {
        for j in 0..3 {
            dst[j] = ((dst[j] as u16 * (255 - alpha) + src[j] as u16 * alpha + 127) / 255) as u8;
        }
    }
}
