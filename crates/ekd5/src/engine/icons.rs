//! 图标（原作 ItemIcon/MgcIcon/CmdIcon/MapAtr.dll 位图，提取时汇总为 data/ICONS.BIN）。
//! 分组：0 物品（图编号 k → 小 2k / 大 2k+1），1 策略，2 命令，3 地形(48×48)，4 本阵按钮（EKD5.EXE 0x155 出击·0x156 卖出·0x157 购买·0x158 装备）。颜色 0 = 透明。

use super::screen::Pic;
use crate::palette::{nearest, Palette};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub const ITEM: u8 = 0;
pub const MAGIC: u8 = 1;
pub const COMMAND: u8 = 2;
pub const TERRAIN: u8 = 3;
pub const CAMP: u8 = 4;

struct Img {
    w: usize,
    h: usize,
    pal: Vec<u8>,
    px: Vec<u8>,
}

#[derive(Default)]
pub struct Icons {
    groups: Vec<Vec<Img>>,
    /// 适配画面调色板的图片（调色板变化时清空）
    cache: RefCell<(u64, HashMap<(u8, usize), Rc<Pic>>)>,
}

impl Icons {
    pub fn parse(d: &[u8]) -> Icons {
        let mut groups = Vec::new();
        if d.get(..4) != Some(b"ICON") {
            return Icons::default();
        }
        let mut o = 4;
        let u16at = |o: usize| d.get(o..o + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
        for _ in 0..5 {
            if o + 2 > d.len() {
                break;
            }
            let n = u16at(o);
            o += 2;
            let mut g = Vec::new();
            for _ in 0..n {
                let (w, h) = (u16at(o), u16at(o + 2));
                o += 4;
                let pal = d.get(o..o + 768).map(|b| b.to_vec()).unwrap_or_default();
                o += 768;
                let px = d.get(o..o + w * h).map(|b| b.to_vec()).unwrap_or_default();
                o += w * h;
                g.push(Img { w, h, pal, px });
            }
            groups.push(g);
        }
        Icons { groups, cache: Default::default() }
    }

    /// 转换为画面调色板的图片（透明 = 0）
    pub fn pic(&self, group: u8, idx: usize, pal: &Palette) -> Option<Rc<Pic>> {
        self.build(group, idx, pal, false)
    }

    /// 本阵按钮：去掉位图中烘焙的文字像素（保留图形与米黄底纹转透明），供清晰文字模式叠加 draw_text
    pub fn camp_textless(&self, idx: usize, pal: &Palette) -> Option<Rc<Pic>> {
        self.build(CAMP, idx, pal, true)
    }

    fn build(&self, group: u8, idx: usize, pal: &Palette, textless: bool) -> Option<Rc<Pic>> {
        let img = self.groups.get(group as usize)?.get(idx)?;
        let cache_key = (group, if textless { idx + 0x10000 } else { idx });
        let sum = pal.iter().enumerate().fold(0u64, |a, (i, c)| a.wrapping_mul(31).wrapping_add((c[0] as u64) << 16 | (c[1] as u64) << 8 | c[2] as u64).wrapping_add(i as u64));
        let mut cache = self.cache.borrow_mut();
        if cache.0 != sum {
            *cache = (sum, HashMap::new());
        }
        if let Some(p) = cache.1.get(&cache_key) {
            return Some(p.clone());
        }
        // 本阵按钮不透明（颜色 0 也绘制）
        let opaque = group == CAMP;
        let mut map = [0u8; 256];
        for (c, m) in map.iter_mut().enumerate().skip(if opaque { 0 } else { 1 }) {
            let q = img.pal.get(c * 3..c * 3 + 3).unwrap_or(&[0, 0, 0]);
            *m = nearest(pal, [q[0], q[1], q[2]]).max(1);
        }
        // 本阵按钮原图自带米黄底纹；把两种底纹色转为透明，露出统一的灰白窗口底
        let bg = |c: u8| {
            let q = img.pal.get(c as usize * 3..c as usize * 3 + 3).unwrap_or(&[0, 0, 0]);
            q == [217, 208, 171] || q == [186, 176, 136]
        };
        let mut px: Vec<u8> = img.px.iter().map(|&c| if (c == 0 && !opaque) || (opaque && bg(c)) { 0 } else { map[c as usize] }).collect();
        if textless && group == CAMP {
            // 48×48 图内文字区域（四张图实测均在 x 4..44、y 14..35 内）
            for y in 14..35.min(img.h) {
                for x in 4..44.min(img.w) {
                    px[y * img.w + x] = 0;
                }
            }
        }
        let p = Rc::new(Pic::new(img.w, img.h, px));
        cache.1.insert(cache_key, p.clone());
        Some(p)
    }

    /// 物品小图标（物品 +20 图编号）
    pub fn item(&self, items: &[u8], id: u8, pal: &Palette) -> Option<Rc<Pic>> {
        let k = *items.get(id as usize * 25 + 20)? as usize;
        self.pic(ITEM, k * 2, pal)
    }

    /// 物品大图标 32×32（小图标的下一个编号）
    pub fn item_big(&self, items: &[u8], id: u8, pal: &Palette) -> Option<Rc<Pic>> {
        let k = *items.get(id as usize * 25 + 20)? as usize;
        self.pic(ITEM, k * 2 + 1, pal)
    }
}
