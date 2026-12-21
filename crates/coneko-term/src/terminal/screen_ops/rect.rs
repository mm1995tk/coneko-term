//! 矩形の領域への属性（kitty の「Setting text styles/colors in arbitrary regions of the screen」）。
//! DECCARA（`CSI Pt;Pl;Pb;Pr;Ps... $ r`）で属性を付け、DECRARA（`CSI Pt;Pl;Pb;Pr;Ps... $ t`）で
//! 属性を反転し、DECSACE（`CSI Ps * x`）で範囲が矩形か行の流れかを選ぶ。
//!
//! 範囲と属性の読み分けはコーデック（`coneko_term_codec::command::text::rect`）が受け持つ。ここは範囲を画面に当て
//! （原点モード・スクロール範囲・画面の大きさ）、どの属性を反転するかを決める。

use crate::screen::cell::{AttrFlags, Attrs, UnderlineStyle};
use crate::screen::Screen;
use crate::terminal::text::sgr;
use crate::terminal::work_meter::WorkMeter;
use crate::terminal::Modes;
use crate::work;
use coneko_term_codec::command::text::rect::{self, Area, Extent, Function};
use coneko_term_codec::command::text::rendition::{self, Attribute, Attributes};

/// 矩形の領域の命令が借りる状態。画面と範囲の選び方（DECSACE）を書き、モードは読むだけ。属性を当てた
/// セルの数を仕事量に数える。
pub(in crate::terminal) struct RectArea<'a> {
    pub(in crate::terminal) screen: &'a mut Screen,
    pub(in crate::terminal) rect_extent: &'a mut bool,
    pub(in crate::terminal) modes: &'a Modes,
    pub(in crate::terminal) work: &'a mut WorkMeter,
}

impl RectArea<'_> {
    /// DECCARA・DECRARA・DECSACE。
    pub(in crate::terminal) fn rect(&mut self, command: rect::Command<'_>) {
        match command.function {
            Function::Change { area, attributes } => self.deccara(area, attributes, false),
            Function::Reverse { area, attributes } => self.deccara(area, attributes, true),
            Function::SelectExtent(extent) => *self.rect_extent = extent == Extent::Rectangle,
        }
    }

    /// DECCARA（`reverse` が偽）と DECRARA（真）。範囲は 1 から数える（原点モードでは、スクロール範囲の
    /// 左上からの位置）。
    fn deccara(&mut self, area: Area, attributes: Attributes<'_>, reverse: bool) {
        let rows = self.screen.rows();
        let cols = self.screen.cols();
        let (first, last) = if self.modes.origin {
            self.screen.scroll_region()
        } else {
            (0, rows - 1)
        };
        // 行は 0 始まりの画面の行。範囲より下は、範囲の最後の行に収める。
        let top = first.saturating_add(area.top as usize - 1);
        let bottom = match area.bottom {
            None => last,
            Some(v) => first.saturating_add(v as usize - 1).min(last),
        };
        let left = area.left as usize - 1;
        let right = match area.right {
            None => cols - 1,
            Some(v) => (v as usize - 1).min(cols - 1),
        };
        if top > bottom || left >= cols {
            return;
        }
        let rect = *self.rect_extent;
        if (rect || top == bottom) && left > right {
            return;
        }
        // セルごとに読み直さないよう、属性は 1 回だけ集める（仕事量はパラメーターの数で数える）
        let params = attributes.param_count();
        let list: Vec<Attribute> = attributes.into_iter().collect();
        for y in top..=bottom {
            // セル 1 つごとに、属性の指定を全部当てる（セルの数は画面の側が足す）
            self.work.charge(work::cells(cols.saturating_mul(params)));
            let (x0, x1) = if rect || top == bottom {
                (left, right + 1)
            } else {
                // 行の流れ: 最初の行は左から行末、最後の行は行頭から右まで、間は行全体。
                (
                    if y == top { left } else { 0 },
                    if y == bottom { right + 1 } else { cols },
                )
            };
            if reverse {
                self.screen
                    .update_attrs(y, x0, x1, |a| list.iter().for_each(|&l| reverse_attr(a, l)));
            } else {
                self.screen
                    .update_attrs(y, x0, x1, |a| list.iter().for_each(|&l| sgr::apply(a, l)));
            }
        }
    }
}

/// DECRARA。属性 1 つを反転する。`0`（と省略）は、DEC の決まりの太字・下線・点滅・反転。色と、
/// 属性をやめる指定は反転しない。
/// セルごとに呼ぶので、呼ぶ所に展開させる。
#[inline]
fn reverse_attr(attrs: &mut Attrs, a: Attribute) {
    match a {
        Attribute::Reset => toggle_dec(attrs),
        Attribute::Bold => toggle(attrs, AttrFlags::BOLD),
        Attribute::Faint => toggle(attrs, AttrFlags::DIM),
        Attribute::Italic => toggle(attrs, AttrFlags::ITALIC),
        Attribute::Underline(style) => toggle_underline(attrs, style),
        Attribute::SlowBlink | Attribute::RapidBlink => toggle(attrs, AttrFlags::BLINK),
        Attribute::Inverse => toggle(attrs, AttrFlags::INVERSE),
        Attribute::Conceal => toggle(attrs, AttrFlags::INVISIBLE),
        Attribute::CrossedOut => toggle(attrs, AttrFlags::STRIKETHROUGH),
        _ => {}
    }
}

fn toggle_dec(attrs: &mut Attrs) {
    toggle(attrs, AttrFlags::BOLD);
    toggle_underline(attrs, rendition::UnderlineStyle::Single);
    toggle(attrs, AttrFlags::BLINK);
    toggle(attrs, AttrFlags::INVERSE);
}

fn toggle(attrs: &mut Attrs, flag: AttrFlags) {
    if attrs.flags.contains(flag) {
        attrs.flags.remove(flag);
    } else {
        attrs.flags.insert(flag);
    }
}

/// 下線があれば消し、無ければ `style` の下線を付ける。`style` が「下線なし」（`4:0`）なら 1 本線。
fn toggle_underline(attrs: &mut Attrs, style: rendition::UnderlineStyle) {
    if attrs.underline.style != UnderlineStyle::None {
        attrs.underline.style = UnderlineStyle::None;
        return;
    }
    attrs.underline.style = match sgr::underline_style(style) {
        UnderlineStyle::None => UnderlineStyle::Single,
        s => s,
    };
}
