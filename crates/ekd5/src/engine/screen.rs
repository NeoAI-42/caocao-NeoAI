//! 8 位索引画面 640x480 + 256 色调色板（与原版 DIB 段结构相同）

use crate::palette::Palette;
use super::raster::{GlyphSource, Raster, Texture};

pub const W: usize = 640;
pub const H: usize = 480;

/// 8 位图像
#[derive(Clone)]
pub struct Pic {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
    texture: Option<Texture>,
}

impl Pic {
    pub fn face(id: u16, px: Vec<u8>) -> Self {
        Self { texture: Some(Texture::Face(id)), ..Self::new(64, 80, px) }
    }

    pub fn new(w: usize, h: usize, px: Vec<u8>) -> Self {
        let mut px = px;
        px.resize(w * h, 0);
        Self { w, h, px, texture: None }
    }
}

pub struct Screen {
    pub px: Vec<u8>,
    /// 逻辑画面尺寸（默认 640×480；战场扩展视口时可更大）
    pub w: usize,
    pub h: usize,
    pub pal: Palette,
    /// 亮度 0..=16（16 = 原样）。原版调色板淡入淡出
    pub level: u8,
    rgba: Vec<u8>,
    raster: Option<Raster>,
    /// 窗口底纹（MARK.E5 0x1ac00，32×48 灰白底纹；Windows 原版界面底图）
    pub window_tex: Option<Pic>,
    /// 半透明涂抹（像素编号，涂抹时的像素颜色，混合颜色，绘制序号）：转换为 RGBA 时各取一半混合。此后覆盖绘制的像素保持原样
    pub glaze: Vec<(u32, u8, u8, u64)>,
    /// 绘制序号（文字与半透明涂抹共用，判断文字是否在涂抹之上）
    order: u64,
    /// 清晰文字（CLI 导出）：draw_text 逐字记录 → rgba() 时未被遮挡的文字从位图擦除并交给 text_out（CLI 导出字形信息）
    pub hires: bool,
    chars: Vec<TextChar>,
    /// 每个像素最后绘制的文字编号 +1（0 = 无）/ 该文字记录内的像素序号
    tmark: Vec<u32>,
    tidx: Vec<u16>,
    /// CLI 导出的文字：每 16 字节（x i16, y i16, 宽度 u8, 文字颜色 rgb, 是否有阴影 u8, 阴影 rgb, Unicode u32）
    pub text_out: Vec<u8>,
    /// 大文字（x, y, 宽度, 高度, 字高, 层（偏移, 颜色）, 文字）
    bigs: Vec<(i32, i32, i32, i32, i32, Vec<(i32, u8)>, String)>,
    /// CLI 导出的大文字：每行 "x\ty\t宽度\t高度\t字高\t偏移,r,g,b;…\t文字"
    pub big_out: String,
}

struct TextChar {
    x: i32,
    y: i32,
    w: i32,
    ch: char,
    col: u8,
    /// None = 无效果，Some((1, 颜色)) = 阴影，Some((2, 颜色)) = 描边
    fx: Option<(u8, u8)>,
    /// (像素, 当前应有的颜色, 绘制前的颜色)
    pix: Vec<(u32, u8, u8)>,
    /// 开始绘制该字时的绘制序号（晚于它的涂抹才会遮住它）
    order: u64,
}

impl Default for Screen {
    fn default() -> Self {
        Self { px: vec![0; W * H], w: W, h: H, pal: [[0; 3]; 256], level: 16, raster: None, rgba: vec![0; W * H * 4], window_tex: None, glaze: Vec::new(), order: 0, hires: false, chars: Vec::new(), tmark: vec![0; W * H], tidx: vec![0; W * H], text_out: Vec::new(), bigs: Vec::new(), big_out: String::new() }
    }
}

impl Screen {
    pub fn use_raster(&mut self, source: GlyphSource) {
        self.install_raster(Raster::new(source));
    }

    fn install_raster(&mut self, raster: Raster) {
        self.raster = Some(raster);
        self.rgba = Vec::new();
        self.tmark = Vec::new();
        self.tidx = Vec::new();
    }

    pub fn inherit_renderer(&mut self, old: &mut Self) {
        if let Some(raster) = old.raster.take() {
            self.install_raster(raster);
        }
        self.hires = old.hires;
    }

    pub fn use_textures(&mut self, enabled: bool) {
        if let Some(raster) = &mut self.raster {
            raster.enable(enabled);
        }
    }

    pub fn take_face_requests(&mut self) -> Vec<u16> {
        self.raster.as_mut().map_or_else(Vec::new, Raster::take_requests)
    }

    pub fn provide_face(&mut self, id: u16, width: usize, height: usize, rgba: &[u8]) -> bool {
        self.raster.as_mut().is_some_and(|r| r.provide_face(id, width, height, rgba))
    }

    pub fn output_scale(&self) -> usize {
        self.raster.as_ref().map_or(1, |r| r.scale)
    }

    pub(super) fn begin_frame(&mut self) {
        if let Some(raster) = &mut self.raster {
            raster.begin(self.w, self.h, &self.pal);
        }
    }

    pub(super) fn set_index(&mut self, i: usize, c: u8) {
        self.px[i] = c;
        if let Some(raster) = &mut self.raster {
            raster.index(i, c);
        } else if self.hires {
            self.tmark[i] = 0;
        }
    }

    /// 浏览器提供单个字形的覆盖率，引擎在当前位置直接绘制。
    pub(super) fn draw_glyph(&mut self, ch: char, x: i32, y: i32, w: i32, c: u8, fx: Option<(u8, u8)>) -> bool {
        let Some(raster) = &mut self.raster else { return false };
        raster.glyph(ch, x, y, w as usize, 16, c, fx);
        true
    }

    /// 调整逻辑画面尺寸（仅在变化时重分配）
    pub fn resize(&mut self, w: usize, h: usize) {
        let (w, h) = (w.max(1), h.max(1));
        if self.w == w && self.h == h {
            return;
        }
        self.w = w;
        self.h = h;
        self.px.clear();
        self.px.resize(w * h, 0);
        if self.raster.is_some() {
            return;
        }
        self.rgba.clear();
        self.rgba.resize(w * h * 4, 0);
        self.tmark.clear();
        self.tmark.resize(w * h, 0);
        self.tidx.clear();
        self.tidx.resize(w * h, 0);
        self.chars.clear();
        self.glaze.clear();
        self.bigs.clear();
        self.text_out.clear();
        self.big_out.clear();
    }

    pub fn idx(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && x < self.w as i32 && y < self.h as i32).then(|| y as usize * self.w + x as usize)
    }

    /// 半透明涂抹一个画面坐标像素
    pub fn glaze_at(&mut self, x: i32, y: i32, col: u8) {
        if let Some(i) = self.idx(x, y) {
            self.glaze_px(i as u32, col);
        }
    }

    pub fn clear(&mut self, c: u8) {
        self.px.fill(c);
        if let Some(raster) = &mut self.raster {
            raster.clear(c);
        } else if self.hires {
            self.tmark.fill(0);
        }
    }

    /// 半透明涂抹一个像素（混合色 col）。记录当时的像素颜色与绘制序号，供 rgba() 混合与文字遮挡判断
    pub fn glaze_px(&mut self, i: u32, col: u8) {
        let idx = i as usize;
        if idx >= self.px.len() {
            return;
        }
        if let Some(raster) = &mut self.raster {
            raster.glaze(idx, col);
            return;
        }
        self.order += 1;
        self.glaze.push((i, self.px[idx], col, self.order));
    }

    /// 图像复制。key = 透明色编号
    pub fn blit(&mut self, p: &Pic, dx: i32, dy: i32, key: Option<u8>) {
        self.blit_rect(p, 0, 0, p.w as i32, p.h as i32, dx, dy, key);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn blit_rect(&mut self, p: &Pic, sx: i32, sy: i32, w: i32, h: i32, dx: i32, dy: i32, key: Option<u8>) {
        let texture = p.texture.filter(|&id| self.raster.as_mut().is_some_and(|r| r.has_texture(id)));
        for y in 0..h {
            let (ty, yy) = (dy + y, sy + y);
            if ty < 0 || ty >= self.h as i32 || yy < 0 || yy >= p.h as i32 {
                continue;
            }
            if key.is_none() && texture.is_none() {
                if let Some(raster) = &mut self.raster {
                    let left = 0.max(-dx).max(-sx);
                    let right = w.min(self.w as i32 - dx).min(p.w as i32 - sx);
                    if left < right {
                        let src = yy as usize * p.w + (sx + left) as usize;
                        let dst = ty as usize * self.w + (dx + left) as usize;
                        let len = (right - left) as usize;
                        let row = &p.px[src..src + len];
                        self.px[dst..dst + len].copy_from_slice(row);
                        raster.indexed_row(dst, row);
                    }
                    continue;
                }
            }
            for x in 0..w {
                let (tx, xx) = (dx + x, sx + x);
                if tx < 0 || tx >= self.w as i32 || xx < 0 || xx >= p.w as i32 {
                    continue;
                }
                let src = yy as usize * p.w + xx as usize;
                let c = p.px[src];
                if Some(c) == key {
                    continue;
                }
                let idx = ty as usize * self.w + tx as usize;
                self.set_index(idx, c);
                if let (Some(texture), Some(raster)) = (texture, &mut self.raster) {
                    raster.texture_pixel(texture, src, idx);
                }
            }
        }
    }

    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: u8) {
        for ty in y.max(0)..(y + h).min(self.h as i32) {
            for tx in x.max(0)..(x + w).min(self.w as i32) {
                let idx = ty as usize * self.w + tx as usize;
                self.set_index(idx, c);
            }
        }
    }

    /// 大文字（宿主绘制的形状 Mask）按层以（偏移, 颜色）绘制。清晰文字用宿主字形
    pub fn big_text(&mut self, m: &super::duel::Mask, x: i32, y: i32, layers: &[(i32, u8)]) {
        if self.hires && !m.text.is_empty() {
            if let Some(raster) = &mut self.raster {
                let width = m.w.min(536);
                let height = m.size.min(m.h * width / m.w.max(1)).max(1);
                let left = if m.w > 536 { (self.w as i32 - width) / 2 } else { x };
                let units: i32 = m.text.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
                for &(offset, color) in layers {
                    let mut pos = 0;
                    for ch in m.text.chars() {
                        let start = pos * width / units;
                        pos += if ch.is_ascii() { 1 } else { 2 };
                        let cell = pos * width / units - start;
                        if ch != ' ' && cell > 0 {
                            raster.glyph(ch, left + start + offset, y + offset + (m.h - height) / 2, cell as usize, height as usize, color, None);
                        }
                    }
                }
                return;
            }
            self.bigs.push((x, y, m.w, m.h, m.size, layers.to_vec(), m.text.clone()));
            return;
        }
        for &(k, c) in layers {
            for yy in 0..m.h {
                for xx in 0..m.w {
                    if m.px[(yy * m.w + xx) as usize] != 0 {
                        self.fill(x + xx + k, y + yy + k, 1, 1, c);
                    }
                }
            }
        }
    }

    /// 开始一个字（draw_text）。记录编号
    pub fn text_begin(&mut self, x: i32, y: i32, w: i32, ch: char, col: u8, fx: Option<(u8, u8)>) -> Option<usize> {
        if !self.hires || self.raster.is_some() {
            return None;
        }
        self.order += 1;
        self.chars.push(TextChar { x, y, w, ch, col, fx, pix: Vec::new(), order: self.order });
        Some(self.chars.len() - 1)
    }

    /// 位图字体不存在时（中文版 = GDI 系统字体）只放入清晰文字列表的不可见像素
    pub fn text_ghost(&mut self, id: Option<usize>, x: i32, y: i32) {
        let Some(i) = self.idx(x, y) else { return };
        if let Some(id) = id {
            let c = self.px[i];
            let tc = &mut self.chars[id];
            if self.tmark[i] == id as u32 + 1 {
                if let Some(e) = tc.pix.get_mut(self.tidx[i] as usize) {
                    e.1 = c;
                }
            } else {
                self.tmark[i] = id as u32 + 1;
                self.tidx[i] = tc.pix.len().min(u16::MAX as usize) as u16;
                tc.pix.push((i as u32, c, c));
            }
        }
    }

    /// 写入文字像素（同时记录）
    pub fn text_px(&mut self, id: Option<usize>, x: i32, y: i32, c: u8) {
        let Some(i) = self.idx(x, y) else { return };
        if let Some(id) = id {
            let tc = &mut self.chars[id];
            if self.tmark[i] == id as u32 + 1 {
                if let Some(e) = tc.pix.get_mut(self.tidx[i] as usize) {
                    e.1 = c;
                }
            } else {
                self.tmark[i] = id as u32 + 1;
                self.tidx[i] = tc.pix.len().min(u16::MAX as usize) as u16;
                tc.pix.push((i as u32, c, self.px[i]));
            }
        }
        self.px[i] = c;
        if let Some(raster) = &mut self.raster {
            raster.index(i, c);
        }
    }

    /// 在位图中擦除未被遮挡的文字并放入 text_out（从后绘制的文字开始检查，交付时按绘制顺序）
    fn take_text(&mut self) {
        self.text_out.clear();
        self.big_out.clear();
        let l = self.level.min(16) as u32;
        for (x, y, w, h, size, layers, text) in std::mem::take(&mut self.bigs) {
            let ls: Vec<String> = layers
                .iter()
                .map(|&(k, c)| {
                    let p = self.pal[c as usize];
                    format!("{k},{},{},{}", p[0] as u32 * l / 16, p[1] as u32 * l / 16, p[2] as u32 * l / 16)
                })
                .collect();
            self.big_out.push_str(&format!("{x}\t{y}\t{w}\t{h}\t{size}\t{}\t{}\n", ls.join(";"), text.replace(['\t', '\n'], " ")));
        }
        let chars = std::mem::take(&mut self.chars);
        if chars.is_empty() {
            return;
        }
        // 每像素最后涂抹的绘制序号（0 = 未涂抹）
        let mut glazed: Vec<u64> = Vec::new();
        if !self.glaze.is_empty() {
            glazed = vec![0; self.w * self.h];
            for &(i, at, _, ord) in &self.glaze {
                // 仅当该像素仍保持被半透明覆盖时的原色才算遮挡；之后又被不透明 UI 覆盖的旧记录不应吞掉文字
                if self.px[i as usize] == at && ord > glazed[i as usize] {
                    glazed[i as usize] = ord;
                }
            }
        }
        let mut vis = vec![false; chars.len()];
        for id in (0..chars.len()).rev() {
            let tc = &chars[id];
            let ok = !tc.pix.is_empty()
                && tc.pix.iter().all(|&(i, want, _)| {
                    let i = i as usize;
                    // 只有晚于该字绘制（画在字上面）的涂抹才遮住文字；先前已有的涂抹在字下方，不影响清晰文字
                    if glazed.get(i).copied().unwrap_or(0) > tc.order {
                        return false;
                    }
                    if self.px[i] == want && self.tmark[i] == id as u32 + 1 {
                        return true;
                    }
                    // 若被后绘制的文字覆盖，仅当该文字可见时（若该文字已擦除，我的颜色就恢复）
                    let m = self.tmark[i] as usize;
                    m > id + 1 && vis[m - 1] && self.px[i] == want
                });
            if ok {
                vis[id] = true;
                for &(i, _, old) in &tc.pix {
                    self.px[i as usize] = old;
                }
            }
        }
        for (id, tc) in chars.iter().enumerate() {
            for &(i, _, _) in &tc.pix {
                self.tmark[i as usize] = 0;
            }
            if !vis[id] {
                continue;
            }
            let l = self.level.min(16) as u32;
            let rgb = |c: u8| {
                let p = self.pal[c as usize];
                [(p[0] as u32 * l / 16) as u8, (p[1] as u32 * l / 16) as u8, (p[2] as u32 * l / 16) as u8]
            };
            let o = &mut self.text_out;
            o.extend_from_slice(&(tc.x as i16).to_le_bytes());
            o.extend_from_slice(&(tc.y as i16).to_le_bytes());
            o.push(tc.w as u8);
            o.extend_from_slice(&rgb(tc.col));
            let (mode, fcol) = tc.fx.unwrap_or((0, 0));
            o.push(mode);
            o.extend_from_slice(&rgb(fcol));
            o.extend_from_slice(&(tc.ch as u32).to_le_bytes());
        }
    }

    pub fn rgba(&mut self) -> &[u8] {
        if self.raster.is_some() {
            return self.raster.as_mut().unwrap().finish(self.level);
        }
        self.indexed_rgba()
    }

    fn indexed_rgba(&mut self) -> &[u8] {
        self.take_text();
        let l = self.level.min(16) as u32;
        for (i, &c) in self.px.iter().enumerate() {
            let p = self.pal[c as usize];
            let o = i * 4;
            self.rgba[o] = (p[0] as u32 * l / 16) as u8;
            self.rgba[o + 1] = (p[1] as u32 * l / 16) as u8;
            self.rgba[o + 2] = (p[2] as u32 * l / 16) as u8;
            self.rgba[o + 3] = 255;
        }
        for (i, at, col, _) in std::mem::take(&mut self.glaze) {
            if self.px[i as usize] != at {
                continue;
            }
            let k = self.pal[col as usize];
            let o = i as usize * 4;
            for j in 0..3 {
                self.rgba[o + j] = ((self.rgba[o + j] as u32 + k[j] as u32 * l / 16) / 2) as u8;
            }
        }
        &self.rgba
    }
}

impl std::fmt::Debug for Pic {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Pic({}×{})", self.w, self.h)
    }
}

#[cfg(test)]
mod tests {
    use super::super::story::{draw_text_outlined, text_width};
    use super::*;
    use crate::font::Font;

    fn text_out_string(scr: &Screen) -> String {
        scr.text_out
            .chunks_exact(16)
            .map(|r| char::from_u32(u32::from_le_bytes([r[12], r[13], r[14], r[15]])).unwrap_or('?'))
            .collect()
    }

    #[test]
    fn portrait_sampling_clipping_and_later_drawing_share_one_frame() {
        let mut screen = Screen::default();
        screen.use_raster(|_, _, _, _, mask| mask.fill(255));
        screen.resize(8, 6);
        screen.pal[1] = [10, 20, 30];
        screen.pal[2] = [200, 210, 220];
        let face = Pic::face(3, vec![1; 64 * 80]);
        screen.begin_frame();
        screen.blit(&face, 0, 0, None);
        screen.blit(&face, 0, 0, None);
        assert_eq!(screen.take_face_requests(), [3]);
        assert_eq!(&screen.rgba()[..4], &[10, 20, 30, 255]);

        let mut data = vec![0; 512 * 640 * 4];
        for (i, p) in data.chunks_exact_mut(4).enumerate() {
            p.copy_from_slice(&[(i % 512) as u8, (i / 512) as u8, 100, 255]);
        }
        for row in 0..4 {
            for col in 4..8 {
                data[(row * 512 + col) * 4 + 3] = 0;
            }
        }
        assert!(!screen.provide_face(3, 512, 640, &data[..20]));
        assert!(screen.provide_face(3, 512, 640, &data));
        screen.begin_frame();
        screen.clear(2);
        screen.blit_rect(&face, 0, 0, 5, 4, -1, 1, None);
        screen.fill(1, 1, 1, 1, 2);
        screen.glaze_at(2, 1, 2);
        screen.draw_glyph('字', 3, 1, 1, 2, None);
        screen.level = 8;
        let frame = screen.rgba();
        assert_eq!(frame.len(), 16 * 12 * 4);
        let pixel = |x: usize, y: usize| &frame[(y * 16 + x) * 4..][..4];
        assert_eq!(pixel(0, 2), [5, 1, 50, 255]);
        assert_eq!(pixel(1, 3), [7, 3, 50, 255]);
        assert_eq!(pixel(2, 2), [100, 105, 110, 255]);
        assert_eq!(pixel(4, 2), [56, 53, 80, 255]);
        assert_eq!(pixel(6, 2), [100, 105, 110, 255]);
        assert_eq!(pixel(8, 2), [100, 105, 110, 255]);
        assert!(screen.take_face_requests().is_empty());

        screen.use_textures(false);
        screen.begin_frame();
        screen.blit(&face, 0, 0, None);
        assert_eq!(screen.output_scale(), 1);
        assert_eq!(&screen.rgba()[..4], &[5, 10, 15, 255]);
        screen.use_textures(true);
        screen.begin_frame();
        screen.blit(&face, 0, 0, None);
        assert_eq!(&screen.rgba()[..8], &[1, 1, 50, 255, 5, 10, 15, 255]);
    }

    #[test]
    fn original_mode_matches_indexed_pixels_after_clipped_blit() {
        let mut screen = Screen::default();
        screen.use_raster(|_, _, _, _, _| {});
        screen.resize(7, 5);
        screen.use_textures(false);
        let mut original = Screen::default();
        original.resize(7, 5);
        let pic = Pic::new(4, 4, (1..=16).collect());
        for target in [&mut screen, &mut original] {
            for (i, color) in target.pal.iter_mut().enumerate() {
                *color = [i as u8, 40, 200];
            }
            target.begin_frame();
            target.clear(10);
            target.blit_rect(&pic, -1, 1, 6, 4, 2, -1, None);
            target.blit(&pic, -2, 3, Some(5));
            target.fill(5, 2, 2, 2, 18);
            target.level = 9;
        }
        assert_eq!(screen.rgba(), original.rgba());
    }

    #[test]
    fn resize_changes_logical_frame_and_tracking_buffers() {
        let mut scr = Screen::default();
        assert_eq!((scr.w, scr.h), (W, H));
        scr.hires = true;
        scr.resize(960, 720);
        assert_eq!((scr.w, scr.h), (960, 720));
        assert_eq!(scr.px.len(), 960 * 720);
        scr.fill(950, 710, 4, 4, 18);
        assert_eq!(scr.px[710 * 960 + 950], 18);
        let rgba = scr.rgba();
        assert_eq!(rgba.len(), 960 * 720 * 4);
        scr.resize(640, 480);
        assert_eq!((scr.w, scr.h), (640, 480));
        assert_eq!(scr.px.len(), 640 * 480);
    }

    #[test]
    fn hires_text_above_earlier_glaze_stays_visible_but_later_glaze_hides_it() {
        let mut scr = Screen::default();
        scr.hires = true;
        scr.px.fill(1);
        let f = Font { all: Vec::new(), ank: Vec::new() };
        // 出击部署格：先铺棋盘半透明，再绘姓名（同战斗布置画面）
        let (sx, sy): (i32, i32) = (100, 101);
        for yy in (sy + 2)..(sy + 46) {
            for xx in (sx + 2)..(sx + 46) {
                if (xx + yy) & 1 == 0 {
                    scr.glaze_at(xx, yy, 9);
                }
            }
        }
        let name = "曹仁";
        let nw = text_width(name);
        draw_text_outlined(&mut scr, &f, sx + (48 - nw) / 2, sy + 31, name, 0x12, 0x18);
        let _ = scr.rgba();
        assert_eq!(text_out_string(&scr), name, "文字在涂抹之上时应完整送出");

        // 之后再加的涂抹盖在文字上：保留位图（不送出清晰文字）
        let mut scr = Screen::default();
        scr.hires = true;
        scr.px.fill(1);
        draw_text_outlined(&mut scr, &f, 8, 31, "曹仁", 0x12, 0x18);
        for (x, y) in [(8, 31), (24, 31)] {
            scr.glaze_at(x, y, 9);
        }
        let _ = scr.rgba();
        assert!(scr.text_out.is_empty(), "之后覆盖的涂抹应遮住文字");
    }
}
