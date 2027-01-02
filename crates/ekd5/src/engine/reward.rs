//! 战斗奖励说明（重制版追加 — 原版没有）：在当前战斗脚本的第 1 节事件块中
//! 查找 op59（战斗奖励：金钱·物品）· op3d（获得物品），用文字解说明该块头部条件与内部 op01 条件。
//! 旗标条件（op05）若开启该旗标之处在选项（op12 → op13 分支）内，则解为“选择‘…’”，其余（只运行一次的标记等）则省略。
//! 块头部的“必须关闭”旗标中，若该块正文会开启的旗标当前已开启，则视为已领取的奖励。

use super::{battle, Assets, Engine};
use crate::vm::{Arg, Vm};
use std::collections::HashMap;

#[derive(Clone)]
enum C {
    Raw(u16, Vec<Arg>),
    Choice(String),
    Else(Vec<C>),
}

struct Entry {
    what: String,
    cell: Option<(i32, i32)>,
    conds: Vec<C>,
    guards: Vec<i32>,
}

fn arg(args: &[Arg], i: usize) -> i32 {
    args.get(i).map_or(0, |a| a.i())
}

/// op05 → （开启列表，关闭列表）
fn flags_of(args: &[Arg]) -> (Vec<i32>, Vec<i32>) {
    let n1 = arg(args, 0).max(0) as usize;
    let n2 = arg(args, 1 + n1).max(0) as usize;
    let on = args.get(1..1 + n1).map_or(Vec::new(), |s| s.iter().map(|a| a.i()).collect());
    let off = args.get(2 + n1..2 + n1 + n2).map_or(Vec::new(), |s| s.iter().map(|a| a.i()).collect());
    (on, off)
}

struct Walk<'a> {
    vm: Vm,
    items: &'a [u8],
    lv: i32,
    choices: Vec<String>,
    /// 旗标 → 开启它的选项（在选项外也会开启或其他选项也会开启则为 None = 不说明）
    origin: HashMap<i32, Option<String>>,
    out: Vec<Entry>,
    /// 当前块正文会开启的旗标
    sets: Vec<i32>,
}

impl Walk<'_> {
    fn set_choices(&mut self, args: &[Arg]) {
        let (t, _, _) = encoding_rs::GBK.decode(args.first().map_or(&[][..], |a| a.bytes()));
        self.choices = t.split('\n').map(|s| s.trim().trim_end_matches('.').to_string()).filter(|s| !s.is_empty()).collect();
    }

    fn choice_text(&self, k: i32) -> String {
        self.choices.get((k - 1).max(0) as usize).cloned().unwrap_or_else(|| format!("选项 {k}"))
    }

    /// 条件列表（至 op00）
    fn conds(&mut self, ctx_choice: &mut Option<String>) -> Option<Vec<C>> {
        let mut v = Vec::new();
        loop {
            let (op, args) = self.vm.fetch().ok()?;
            match op {
                0 => return Some(v),
                0x13 => {
                    let t = self.choice_text(arg(&args, 0));
                    *ctx_choice = Some(t.clone());
                    v.push(C::Choice(t));
                }
                _ => v.push(C::Raw(op, args)),
            }
        }
    }

    /// 正文（至 end）。ctx = 外层条件
    fn body(&mut self, end: usize, ctx: &[C], choice: Option<&str>) -> Option<()> {
        let mut prev: Vec<C> = Vec::new();
        while self.vm.pc < end {
            let (op, args) = self.vm.fetch().ok()?;
            match op {
                1 => {
                    // 内部 if：一条条件指令 → u16 长度 → 正文（末尾 op00）。op03 = 前一个 if 的反面，op12 = 选项（正文内 op13 分支）
                    let mut ch = choice.map(|s| s.to_string());
                    let (cop, cargs) = self.vm.fetch().ok()?;
                    let cs = match cop {
                        3 => vec![C::Else(prev.clone())],
                        0x12 => {
                            self.set_choices(&cargs);
                            Vec::new()
                        }
                        0x13 => {
                            let t = self.choice_text(arg(&cargs, 0));
                            ch = Some(t.clone());
                            vec![C::Choice(t)]
                        }
                        _ => vec![C::Raw(cop, cargs)],
                    };
                    let len = self.vm.read_u16().ok()? as usize;
                    let e = self.vm.pc + len;
                    let mut inner = ctx.to_vec();
                    inner.extend(cs.iter().cloned());
                    self.body(e, &inner, ch.as_deref())?;
                    self.vm.pc = e;
                    prev = cs;
                }
                0x12 => self.set_choices(&args),
                0x0B => {
                    let f = arg(&args, 0);
                    if arg(&args, 1) != 0 {
                        self.sets.push(f);
                        let c = choice.map(|c| c.to_string());
                        let e = self.origin.entry(f).or_insert_with(|| c.clone());
                        if *e != c {
                            *e = None;
                        }
                    }
                }
                0x59 => {
                    let money = self.lv * 100 + 700 + arg(&args, 0);
                    self.push(format!("奖励金 {money}"), ctx);
                    for k in [1, 3, 5] {
                        let it = arg(&args, k);
                        if (0..0x68).contains(&it) {
                            self.push(crate::officer::item_name(self.items, it as u8), ctx);
                        }
                    }
                }
                0x3D => {
                    let it = arg(&args, 0);
                    if (0..0x68).contains(&it) {
                        self.push(crate::officer::item_name(self.items, it as u8), ctx);
                    }
                }
                _ => {}
            }
        }
        Some(())
    }

    fn push(&mut self, what: String, ctx: &[C]) {
        let cell = ctx.iter().find_map(|c| match c {
            C::Raw(0x25, a) => Some((arg(a, 1), arg(a, 2))),
            C::Raw(0x26, a) => Some(((arg(a, 1) + arg(a, 3)) / 2, (arg(a, 2) + arg(a, 4)) / 2)),
            _ => None,
        });
        self.out.push(Entry { what, cell, conds: ctx.to_vec(), guards: Vec::new() });
    }

    /// 一个块：头部条件 → 正文
    fn block(&mut self, start: usize) -> Option<()> {
        self.vm.pc = start;
        self.vm.ends.clear();
        let mut ch = None;
        let head = self.conds(&mut ch)?;
        // 失败事件没有奖励
        if head.iter().any(|c| matches!(c, C::Raw(0x43, _))) {
            return Some(());
        }
        let len = self.vm.read_u16().ok()? as usize;
        let end = self.vm.pc + len;
        let first = self.out.len();
        self.sets.clear();
        self.body(end, &head, ch.as_deref())?;
        let off: Vec<i32> = head.iter().filter_map(|c| if let C::Raw(5, a) = c { Some(flags_of(a).1) } else { None }).flatten().collect();
        let guards: Vec<i32> = off.into_iter().filter(|f| self.sets.contains(f)).collect();
        for e in &mut self.out[first..] {
            e.guards = guards.clone();
        }
        Some(())
    }
}

impl<A: Assets> Engine<A> {
    /// 战斗菜单“战斗奖励”窗口
    pub fn reward_view(&mut self) -> Option<battle::Phase> {
        let script = self.vm.as_ref()?.script.clone();
        let lv = self.officer(0).level as i32;
        let mut w = Walk { vm: Vm::new(script), items: &self.items, lv, choices: Vec::new(), origin: HashMap::new(), out: Vec::new(), sets: Vec::new() };
        // 第一轮：选项会开启的旗标（所有节）/ 第二轮：第 1 节奖励
        let n = w.vm.sections();
        for s in 0..n {
            for (start, _) in w.vm.blocks(s).unwrap_or_default() {
                let _ = w.block(start);
            }
        }
        w.out.clear();
        if n > 1 {
            for (start, _) in w.vm.blocks(1).unwrap_or_default() {
                let _ = w.block(start);
            }
        }
        let mut entries = std::mem::take(&mut w.out);
        // 踩格获得的隐藏物品（op25）放后面 — 让胜利·撤退奖励先显示
        entries.sort_by_key(|e| e.conds.iter().any(|c| matches!(c, C::Raw(0x25, _))));
        let origin: HashMap<i32, String> = std::mem::take(&mut w.origin).into_iter().filter_map(|(f, c)| Some((f, c?))).collect();
        drop(w);

        let done = |e: &Entry| e.guards.iter().any(|&f| self.flags.get(f as usize).copied().unwrap_or(false));
        let (l, cells) = reward_list(&entries, |c| self.cond_text(c, &origin), done);
        Some(battle::Phase::Sys { kind: 5, list: Box::new(l), units: cells })
    }

    fn who(&self, w: i32) -> String {
        match w {
            0x400 => "任意".into(),
            0x401 => "我军".into(),
            0x402 => "敌军".into(),
            p => self.persons.get(p as usize).map_or_else(|| format!("人物{p}"), |p| p.name.clone()),
        }
    }

    fn cond_text(&self, c: &C, origin: &HashMap<i32, String>) -> Option<String> {
        let cmp = |k: i32, n: i32, unit: &str| match k {
            0 => format!("{n}{unit}以上"),
            1 => format!("{n}{unit}以下"),
            _ => format!("{n}{unit}"),
        };
        Some(match c {
            C::Choice(t) => format!("选择“{t}”"),
            C::Else(prev) => {
                let p: Vec<String> = prev.iter().filter_map(|c| self.cond_text(c, origin)).collect();
                if p.is_empty() {
                    "其他情况".into()
                } else if p.len() == 1 && !p[0].contains(" · ") && p[0].ends_with(" 不选择") {
                    p[0].trim_end_matches(" 不").to_string()
                } else if p.len() == 1 && !p[0].contains(" · ") && p[0].ends_with(" 选择") {
                    format!("不{}", p[0])
                } else {
                    format!("非（{}）时", p.join(" · "))
                }
            }
            C::Raw(op, a) => {
                let a = |i: usize| arg(a, i);
                match *op {
                    0x42 => "胜利".into(),
                    0x3F => match a(1) {
                        0 => format!("{}回合以后", a(0)),
                        1 => format!("{}回合以前", a(0)),
                        _ => format!("第{}回合", a(0)),
                    },
                    0x25 => format!("{} ({},{}) 格到达", self.who(a(0)), a(1), a(2)),
                    0x26 => format!("{} ({},{})-({},{}) 进入", self.who(a(0)), a(1), a(2), a(3), a(4)),
                    0x2E => format!("{}·{} 相邻", self.who(a(0)), self.who(a(1))),
                    0x36 if a(1) == 7 && a(2) == 0 && a(3) == 2 => format!("{} 撤退", self.who(a(0))),
                    0x36 => return None,
                    0x41 => {
                        let camp = match a(0) {
                            0 => "我军",
                            1 => "友军",
                            2 | 5 => "敌军",
                            4 => "我军·友军",
                            _ => "部队",
                        };
                        let area = if a(3) == 1 { format!("({},{})-({},{}) ", a(4), a(5), a(6), a(7)) } else { String::new() };
                        if a(1) == 0 && a(2) == 2 {
                            format!("{area}{camp} 全灭")
                        } else {
                            format!("{area}{camp} {}", cmp(a(2), a(1), "名"))
                        }
                    }
                    5 => {
                        let (on, off) = if let C::Raw(_, args) = c { flags_of(args) } else { unreachable!() };
                        let mut v: Vec<String> = on.iter().filter_map(|f| origin.get(f)).map(|t| format!("选择“{t}”")).collect();
                        v.extend(off.iter().filter_map(|f| origin.get(f)).map(|t| format!("不选择“{t}”")));
                        if v.is_empty() {
                            return None;
                        }
                        v.join(" · ")
                    }
                    _ => return None,
                }
            }
        })
    }
}

/// 按字符数换行（优先在空格处断开）
fn wrap(s: &str, n: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in s.split(' ') {
        let add = if cur.is_empty() { word.chars().count() } else { cur.chars().count() + 1 + word.chars().count() };
        if add > n && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
        while cur.chars().count() > n {
            let head: String = cur.chars().take(n).collect();
            let rest: String = cur.chars().skip(n).collect();
            out.push(head);
            cur = rest;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// 战斗奖励列表：主行（道具/奖励金）与其下的条件说明行都指向同一个格子，
/// 这样点说明文字本身也能跳到该格（原来只有主行可点，点说明行没反应）。
fn reward_list(
    entries: &[Entry],
    mut cond_text: impl FnMut(&C) -> Option<String>,
    mut done: impl FnMut(&Entry) -> bool,
) -> (super::ui::ListBox, Vec<usize>) {
    let mut l = super::ui::ListBox::new("战斗奖励", 580);
    l.y = 20;
    l.visible = 14;
    let mut cells = Vec::new();
    for e in entries {
        let cell = e.cell.map_or(usize::MAX, |(x, y)| ((x as usize) << 8) | y as usize);
        let jump = cell != usize::MAX;
        l.push(e.what.clone(), if done(e) { "已领取" } else { "" }, jump);
        cells.push(cell);
        let words: Vec<String> = e.conds.iter().filter_map(|c| cond_text(c)).collect();
        let text = if words.is_empty() { "无条件".to_string() } else { words.join(" · ") };
        for (i, line) in wrap(&text, 26).into_iter().enumerate() {
            l.push(format!("{}{line}", if i == 0 { "  └ " } else { "     " }), "", jump);
            cells.push(cell);
        }
    }
    if entries.is_empty() {
        l.push("本次战斗没有奖励事件", "", false);
        cells.push(usize::MAX);
    }
    l.footer = "选择格子条件会跳到该格 · 奖励金按当前曹操等级计算".into();
    (l, cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(what: &str, cell: Option<(i32, i32)>) -> Entry {
        Entry { what: what.into(), cell, conds: vec![C::Raw(0x25, Vec::new())], guards: Vec::new() }
    }

    #[test]
    fn condition_row_jumps_like_main_row() {
        let entries = vec![
            entry("恢复用豆", Some((13, 12))),
            Entry { what: "奖励金 1000".into(), cell: None, conds: Vec::new(), guards: Vec::new() },
        ];
        let (l, cells) = reward_list(&entries, |_| Some("我军 (13,12) 格到达".into()), |_| false);
        let cell = (13usize << 8) | 12;
        // 第一项：主行 + 1 行条件说明，都可点且指向同一格
        assert_eq!(l.rows[0].0, "恢复用豆");
        assert!(l.rows[0].2 && l.rows[1].2, "主行与条件说明行都应可选择");
        assert!(l.rows[1].0.contains("格到达"));
        assert_eq!(&cells[0..2], &[cell, cell]);
        // 第二项：无格子条件（奖励金 + 无条件说明），不可跳转
        assert_eq!(l.rows[2].0, "奖励金 1000");
        assert!(!l.rows[2].2 && !l.rows[3].2);
        assert_eq!(&cells[2..4], &[usize::MAX, usize::MAX]);
        assert_eq!(cells.len(), l.rows.len());
    }

    #[test]
    fn empty_rewards_show_placeholder_without_jump() {
        let (l, cells) = reward_list(&[], |_| None, |_| false);
        assert_eq!(l.rows.len(), 1);
        assert_eq!(l.rows[0].0, "本次战斗没有奖励事件");
        assert!(!l.rows[0].2);
        assert_eq!(cells, vec![usize::MAX]);
    }
}
