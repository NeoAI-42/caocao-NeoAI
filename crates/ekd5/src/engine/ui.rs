//! 公共列表窗口（本阵菜单、商店、装备、出击选择）。触摸/方向键/确定·取消。

use super::screen::{Pic, Screen};
use super::story::{draw_text, frame_box, NAME, TEXT};
use super::{key, Input};
use crate::font::Font;

/// 1px 描边
pub fn hover_frame(scr: &mut Screen, x: i32, y: i32, w: i32, h: i32, c: u8) {
    if w <= 0 || h <= 0 {
        return;
    }
    scr.fill(x, y, w, 1, c);
    scr.fill(x, y + h - 1, w, 1, c);
    scr.fill(x, y, 1, h, c);
    scr.fill(x + w - 1, y, 1, h, c);
}

/// 仅当鼠标悬停且非鼠标/键盘按下、非拖动时返回鼠标坐标（触摸不产生 hover）
pub fn hover_mouse(inp: &Input) -> Option<(i32, i32)> {
    if inp.hover && !inp.click && inp.held & (key::DECIDE | key::DRAG) == 0 && !inp.cancel {
        inp.mouse
    } else {
        None
    }
}

/// 列表选择只响应实际移动，按钮反馈仍使用当前鼠标位置。
pub(super) fn hover_selection(inp: &Input) -> Option<(i32, i32)> {
    hover_mouse(inp).filter(|_| inp.mouse_moved && inp.held == 0 && inp.pressed == 0 && !inp.tap && !inp.alt)
}

#[derive(Clone, Debug)]
pub struct ListBox {
    pub title: String,
    /// （左侧文字，右侧文字，可选择，勾选标记）
    pub rows: Vec<(String, String, bool, bool)>,
    pub sel: usize,
    pub top: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub visible: usize,
    /// 底部附带的帮助
    pub footer: String,
    /// 每行图标（原版 ImageList）
    pub icons: Vec<Option<std::rc::Rc<Pic>>>,
    /// 鼠标悬停翻页箭头（-1 上，+1 下）
    pub hover_arrow: Option<i8>,
    /// 手指拖动翻页（按下 y，当时 top，是否移动，按下的行）— 松手时若未移动则选择该行
    drag: Option<(i32, usize, bool, usize)>,
}

impl PartialEq for ListBox {
    fn eq(&self, o: &Self) -> bool {
        self.title == o.title && self.rows == o.rows && self.sel == o.sel && self.top == o.top
    }
}

pub const ROW: i32 = 28;

/// 结果
pub enum Pick {
    None,
    Row(usize),
    Cancel,
}

impl ListBox {
    pub fn new(title: &str, w: i32) -> Self {
        Self { title: title.into(), rows: Vec::new(), sel: 0, top: 0, x: 320 - w / 2, y: 60, w, visible: 12, footer: String::new(), icons: Vec::new(), hover_arrow: None, drag: None }
    }

    pub fn push(&mut self, l: impl Into<String>, r: impl Into<String>, ok: bool) {
        self.rows.push((l.into(), r.into(), ok, false));
    }

    fn height(&self) -> i32 {
        let more = if !self.footer.is_empty() { 24 } else if self.rows.len() > self.visible { 14 } else { 0 };
        self.rows.len().min(self.visible) as i32 * ROW + 40 + more
    }

    pub fn update(&mut self, inp: &Input, tapped: bool) -> Pick {
        let n = self.rows.len();
        self.hover_arrow = None;
        if n == 0 {
            return if inp.pressed & key::CANCEL != 0 || (tapped && !inp.click) { Pick::Cancel } else { Pick::None };
        }
        let keys = inp.pressed & (key::DOWN | key::UP | key::PAGEUP | key::PAGEDOWN) != 0;
        if inp.pressed & key::DOWN != 0 {
            self.sel = (self.sel + 1) % n;
        }
        if inp.pressed & key::UP != 0 {
            self.sel = (self.sel + n - 1) % n;
        }
        let page = self.visible.max(1);
        if inp.pressed & key::PAGEDOWN != 0 {
            self.sel = (self.sel + page).min(n - 1);
        }
        if inp.pressed & key::PAGEUP != 0 {
            self.sel = self.sel.saturating_sub(page);
        }
        if inp.cancel {
            self.drag = None;
            return Pick::None;
        }
        // 仅用键盘移动时让选中行可见（拖动翻页后保持不变）
        if keys {
            if self.sel < self.top {
                self.top = self.sel;
            }
            if self.sel >= self.top + self.visible {
                self.top = self.sel + 1 - self.visible;
            }
        }
        // 翻页箭头持续显示悬停反馈，行选择只随指针移动。
        if let Some(m) = hover_mouse(inp) {
            if self.drag.is_none() {
                let top_y = self.y + 32;
                let bottom = top_y + self.rows.len().min(self.visible) as i32 * ROW;
                let arrow_area = m.0 >= self.x + self.w - 40 && m.0 < self.x + self.w;
                if arrow_area && m.1 >= self.y && m.1 < self.y + 28 && self.top > 0 {
                    self.hover_arrow = Some(-1);
                } else if arrow_area && m.1 >= bottom && m.1 < bottom + 24 && self.top + self.visible < n {
                    self.hover_arrow = Some(1);
                } else if m.0 >= self.x && m.0 < self.x + self.w && m.1 >= top_y && m.1 < bottom {
                    let k = self.top + ((m.1 - top_y) / ROW) as usize;
                    if k < n && self.rows[k].2 && hover_selection(inp).is_some() && !tapped {
                        self.sel = k;
                    }
                }
            }
        }
        // 手指（鼠标）拖动：按住并移动时翻动列表，未移动就松开则选择按下的行
        if let Some((sy, stop, moved, k)) = self.drag {
            match inp.mouse {
                Some((_, my)) if inp.held & (key::DECIDE | key::DRAG) != 0 => {
                    let moved = moved || (my - sy).abs() > 10;
                    if moved && n > self.visible {
                        let t = stop as i32 - (my - sy) / ROW;
                        self.top = t.clamp(0, (n - self.visible) as i32) as usize;
                    }
                    self.drag = Some((sy, stop, moved, k));
                    return Pick::None;
                }
                _ => {
                    self.drag = None;
                    if !moved && inp.tap && k < n && inp.mouse.is_some_and(|(x, y)| {
                        let row_y = self.y + 32 + (k - self.top) as i32 * ROW;
                        (self.x..self.x + self.w).contains(&x) && (row_y..row_y + ROW).contains(&y)
                    }) {
                        self.sel = k;
                        return if self.rows[k].2 { Pick::Row(k) } else { Pick::None };
                    }
                    return Pick::None;
                }
            }
        }
        if inp.pressed & key::CANCEL != 0 {
            return Pick::Cancel;
        }
        if tapped {
            if let Some((mx, my)) = inp.mouse {
                let top_y = self.y + 32;
                // 上/下翻页箭头
                if mx >= self.x + self.w - 40 && mx < self.x + self.w && my >= self.y && my < self.y + 28 && self.top > 0 {
                    if inp.click { return Pick::None; }
                    self.top = self.top.saturating_sub(self.visible);
                    self.sel = self.top;
                    return Pick::None;
                }
                let bottom = top_y + self.rows.len().min(self.visible) as i32 * ROW;
                if mx >= self.x + self.w - 40 && mx < self.x + self.w && my >= bottom && my < bottom + 24 && self.top + self.visible < n {
                    if inp.click { return Pick::None; }
                    self.top = (self.top + self.visible).min(n - 1);
                    self.sel = self.top;
                    return Pick::None;
                }
                if mx >= self.x && mx < self.x + self.w && my >= top_y && my < bottom {
                    let k = self.top + ((my - top_y) / ROW) as usize;
                    if k < n {
                        // 手指/鼠标按下：等待松开（期间拖动则翻页）
                        if inp.click {
                            self.sel = k;
                            self.drag = Some((my, self.top, false, k));
                            return Pick::None;
                        }
                        self.sel = k;
                        return if self.rows[k].2 { Pick::Row(k) } else { Pick::None };
                    }
                }
                if mx < self.x || mx >= self.x + self.w || my < self.y || my >= self.y + self.height() {
                    return if inp.click { Pick::None } else { Pick::Cancel };
                }
                return Pick::None;
            }
            return if self.rows[self.sel].2 { Pick::Row(self.sel) } else { Pick::None };
        }
        Pick::None
    }

    pub fn render(&self, scr: &mut Screen, f: &Font, hi: u8) {
        let h = self.height();
        let hc = crate::palette::nearest(&scr.pal, [158, 153, 144]);
        frame_box(scr, self.x, self.y, self.w, h);
        draw_text(scr, f, self.x + 28, self.y + 8, &self.title, NAME);
        let top_y = self.y + 32;
        for (i, (l, r, ok, chk)) in self.rows.iter().enumerate().skip(self.top).take(self.visible) {
            let y = top_y + (i - self.top) as i32 * ROW;
            if i == self.sel {
                scr.fill(self.x + 6, y - 2, self.w - 12, ROW - 2, hi);
            }
            let col = if *ok { TEXT } else { 27 };
            if let Some(Some(p)) = self.icons.get(i) {
                scr.blit(p, self.x + 8, y + (ROW - 2 - p.h as i32) / 2 - 1, Some(0));
            }
            if *chk {
                draw_text(scr, f, self.x + 10, y + 6, "●", NAME);
            }
            draw_text(scr, f, self.x + 28, y + 6, l, col);
            if !r.is_empty() {
                let rw = r.chars().map(|c| if c.is_ascii() { 8 } else { 16 }).sum::<i32>();
                draw_text(scr, f, self.x + self.w - 14 - rw, y + 6, r, col);
            }
        }
        if self.top > 0 {
            let c = NAME;
            draw_text(scr, f, self.x + self.w - 34, self.y + 8, "▲", c);
            if self.hover_arrow == Some(-1) {
                hover_frame(scr, self.x + self.w - 40, self.y + 2, 36, 22, hc);
            }
        }
        let bottom = top_y + self.rows.len().min(self.visible) as i32 * ROW;
        if self.top + self.visible < self.rows.len() {
            let c = NAME;
            draw_text(scr, f, self.x + self.w - 34, bottom + 2, "▼", c);
            if self.hover_arrow == Some(1) {
                hover_frame(scr, self.x + self.w - 40, bottom, 36, 22, hc);
            }
        }
        if !self.footer.is_empty() {
            draw_text(scr, f, self.x + 28, self.y + h - 24, &self.footer, TEXT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input_at(x: i32, y: i32) -> Input {
        Input { mouse: Some((x, y)), hover: true, mouse_moved: true, ..Default::default() }
    }

    #[test]
    fn listbox_only_commits_a_tap_and_closes_on_release() {
        let mut list = ListBox::new("测试", 200);
        list.push("甲", "", true);
        let row = Some((list.x + 20, list.y + 36));
        let down = Input { mouse: row, click: true, held: key::DRAG, ..Default::default() };
        assert!(matches!(list.update(&down, true), Pick::None));
        assert!(matches!(list.update(&Input { mouse: row, ..Default::default() }, false), Pick::None));
        assert!(matches!(list.update(&Input { mouse: row, tap: true, ..Default::default() }, true), Pick::Row(0)));
        let outside = Some((0, 0));
        assert!(matches!(list.update(&Input { mouse: outside, ..down }, true), Pick::None));
        assert!(matches!(list.update(&Input { mouse: outside, tap: true, ..Default::default() }, true), Pick::Cancel));
    }

    #[test]
    fn listbox_hover_moves_selection_only_on_valid_motion() {
        let mut l = ListBox::new("测试", 200);
        l.push("甲", "", true);
        l.push("乙", "", false);
        l.push("丙", "", true);
        let row0 = (l.x + 20, l.y + 32 + 5);
        let row1 = (l.x + 20, l.y + 32 + ROW + 5);
        let row2 = (l.x + 20, l.y + 32 + ROW * 2 + 5);
        let mut mouse = input_at(row2.0, row2.1);
        assert!(matches!(l.update(&mouse, false), Pick::None));
        assert_eq!(l.sel, 2);
        mouse.mouse_moved = false;
        mouse.pressed = key::DOWN;
        l.update(&mouse, false);
        mouse.pressed = 0;
        l.update(&mouse, false);
        assert_eq!(l.sel, 0);

        l.update(&input_at(row1.0, row1.1), false);
        assert_eq!(l.sel, 0);
        mouse.mouse_moved = true;
        mouse.held = key::DRAG;
        l.update(&mouse, false);
        assert_eq!(l.sel, 0);
        mouse.held = 0;
        mouse.hover = false;
        l.update(&mouse, false);
        assert_eq!(l.sel, 0);

        l.visible = 2;
        let mut press = input_at(row0.0, row0.1);
        press.click = true;
        press.held = key::DECIDE;
        l.update(&press, true);
        let mut drag = input_at(row0.0, row0.1 - ROW);
        drag.held = key::DRAG;
        l.update(&drag, false);
        assert_eq!(l.top, 1);
        assert!(matches!(l.update(&input_at(row1.0, row1.1), false), Pick::None));
        assert_eq!(l.sel, 0);
        l.update(&input_at(row1.0, row1.1 + 1), false);
        assert_eq!(l.sel, 2);
    }
}
