//! 矩形の領域への属性（kitty の「Setting text styles/colors in arbitrary regions of the screen」）の命令の
//! 読み取りと、その実行。DECCARA（`CSI Pt;Pl;Pb;Pr;Ps... $ r`）で属性を付け、DECRARA（`CSI Pt;Pl;Pb;Pr;Ps... $ t`）で
//! 属性を反転し、DECSACE（`CSI Ps * x`）で範囲が矩形か行の流れかを選ぶ。
//!
//! 値の定義は `terminal-control-functions` の `dec` のものを使う。読み取り（[`from_csi`]）は、範囲と属性を
//! 書かれたまま読み分ける。実行は範囲を画面に当て（原点モード・スクロール範囲・画面の大きさ）、DECRARA で
//! どの属性を反転するかを決める。

use crate::codec::command::text::rendition::{self, Attribute, Attributes, ColourRule};
use crate::screen::cell::{AttrFlags, Attrs, UnderlineStyle};
use crate::screen::Screen;
use crate::terminal::text::sgr;
use crate::terminal::work_meter::WorkMeter;
use crate::terminal::Modes;
use crate::vt::parser::Params;
use crate::vt::sequence::{first_param, param, single_intermediate};
use crate::work;
use terminal_control_functions::dec::{AttributeChangeExtent, ControlSequence};
use terminal_control_functions::ecma48::CsiKey;

/// 矩形の範囲の属性の命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 何をするか。値の読み取りはここで済んでいる。
    pub function: Function<'a>,
    /// 書かれたままのパラメーター（元の構文に戻すため）。
    pub params: &'a Params,
}

/// 矩形の範囲の属性の操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function<'a> {
    /// DECCARA（`CSI Pt;Pl;Pb;Pr;Ps… $ r`）。範囲に属性を当てる。属性は 5 つ目からを SGR と同じに読む。
    Change {
        /// 範囲。
        area: Area,
        /// 当てる属性。
        attributes: Attributes<'a>,
    },
    /// DECRARA（`CSI Pt;Pl;Pb;Pr;Ps… $ t`）。範囲の属性を反転する。属性は 5 つ目から。色の指定の
    /// `;` 形式で 2 つ目が 5・2 以外のときは、SGR と違ってそれを読み捨てない。
    Reverse {
        /// 範囲。
        area: Area,
        /// 反転する属性。
        attributes: Attributes<'a>,
    },
    /// DECSACE（`CSI Ps * x`）。DECCARA・DECRARA の範囲の形を選ぶ。
    SelectExtent(Extent),
}

/// DECCARA・DECRARA の範囲。1 から数えた、書かれたままの位置（原点モードでの読み替えは端末本体）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    /// 上の行。省略か 0 なら 1。
    pub top: u32,
    /// 左の列。省略か 0 なら 1。
    pub left: u32,
    /// 下の行。省略か 0 なら `None`（範囲の下端まで）。
    pub bottom: Option<u32>,
    /// 右の列。省略か 0 なら `None`（右端まで）。
    pub right: Option<u32>,
}

/// DECSACE で選ぶ範囲の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// 省略・0・1。始めの位置から終わりの位置まで、行をまたいで続ける。
    Stream,
    /// 2。矩形。
    Rectangle,
}

impl Function<'_> {
    /// この操作のキー（印・中間バイト・終端バイト）。
    #[allow(dead_code)] // #318: 使い道を最後の PR で決める
    pub(in crate::terminal) const fn key(self) -> CsiKey {
        match self {
            Function::Change { .. } => ControlSequence::Deccara.key(),
            Function::Reverse { .. } => ControlSequence::Decrara.key(),
            Function::SelectExtent(_) => ControlSequence::Decsace.key(),
        }
    }
}

/// 範囲の 4 つのパラメーター。
const AREA_PARAMS: usize = 4;

fn area(params: &Params) -> Area {
    let at_least_one = |i| param(params, i).filter(|&v| v != 0).unwrap_or(1);
    let edge = |i| param(params, i).filter(|&v| v != 0);
    Area {
        top: at_least_one(0),
        left: at_least_one(1),
        bottom: edge(2),
        right: edge(3),
    }
}

/// CSI を矩形の範囲の属性の命令にする。そうでなければ `None`。
///
/// 私用の印が無く、中間バイトが 1 つのものだけを受ける。DECSACE の値が定義に無ければ `None`
/// （端末は何もしない）。
#[inline]
pub(in crate::terminal) fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    let attributes = |rule| Attributes {
        params,
        skip: AREA_PARAMS,
        rule,
    };
    let function = match ControlSequence::from_key(key)? {
        ControlSequence::Deccara => Function::Change {
            area: area(params),
            attributes: attributes(ColourRule::Sgr),
        },
        ControlSequence::Decrara => Function::Reverse {
            area: area(params),
            attributes: attributes(ColourRule::Decrara),
        },
        ControlSequence::Decsace => Function::SelectExtent(match AttributeChangeExtent::try_from(
            first_param(params),
        )
        .ok()?
        {
            AttributeChangeExtent::Default | AttributeChangeExtent::Stream => Extent::Stream,
            AttributeChangeExtent::Rectangle => Extent::Rectangle,
        }),
        _ => return None,
    };
    Some(Command { function, params })
}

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
    pub(in crate::terminal) fn rect(&mut self, command: Command<'_>) {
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

#[cfg(test)]
mod tests {
    use crate::codec::command::text::rendition::Attribute;
    use crate::terminal::decode::testing::{decode_all_splits, ps, raw_csi, Ev, RectOp};
    use crate::terminal::screen_ops::rect;

    /// 矩形の座標と後続の属性を分け、変更と反転で異なる属性の解釈を選ぶ。
    /// 未対応の組み合わせは生の CSI に戻す。
    #[test]
    fn rect_commands() {
        use rect::{Area, Extent};
        use Attribute as A;
        let area = |top, left, bottom, right| Area {
            top,
            left,
            bottom,
            right,
        };
        assert_eq!(
            decode_all_splits(
                b"\x1b[1;2;3;4;7;38;9;1$r\x1b[0;0;0;0$t\x1b[1;1;1;1;38;9;1$t\x1b[*x\x1b[2*x\x1b[3*x"
            ),
            vec![
                Ev::Rect {
                    op: RectOp::Change(area(1, 2, Some(3), Some(4)), vec![A::Inverse, A::Bold]),
                    params: ps(&[&[1], &[2], &[3], &[4], &[7], &[38], &[9], &[1]]),
                },
                Ev::Rect {
                    op: RectOp::Reverse(area(1, 1, None, None), vec![A::Reset]),
                    params: ps(&[&[0], &[0], &[0], &[0]]),
                },
                Ev::Rect {
                    // DECRARA は `38;9` の 9 を読み捨てない
                    op: RectOp::Reverse(area(1, 1, Some(1), Some(1)), vec![A::CrossedOut, A::Bold]),
                    params: ps(&[&[1], &[1], &[1], &[1], &[38], &[9], &[1]]),
                },
                Ev::Rect {
                    op: RectOp::Extent(Extent::Stream),
                    params: vec![],
                },
                Ev::Rect {
                    op: RectOp::Extent(Extent::Rectangle),
                    params: ps(&[&[2]]),
                },
                raw_csi(&[&[3]], b"*", None, b'x'),
            ]
        );
        assert_eq!(
            decode_all_splits(b"\x1b[?1$r\x1b[1!$t\x1b[$x"),
            vec![
                raw_csi(&[&[1]], b"$", Some(b'?'), b'r'),
                raw_csi(&[&[1]], b"!$", None, b't'),
                raw_csi(&[], b"$", None, b'x'),
            ]
        );
    }
}
