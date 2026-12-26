//! 矩形の領域への属性（kitty の「Setting text styles/colors in arbitrary regions of the screen」）の命令の
//! 読み取りと、その実行。DECCARA（`CSI Pt;Pl;Pb;Pr;Ps... $ r`）で属性を付け、DECRARA（`CSI Pt;Pl;Pb;Pr;Ps... $ t`）で
//! 属性を反転し、DECSACE（`CSI Ps * x`）で範囲が矩形か行の流れかを選ぶ。
//!
//! 値の定義は `terminal-specs` の `dec` のものを使う。読み取り（[`from_csi`]）は、範囲と属性を
//! 書かれたまま読み分ける。実行（[`apply`]）は、範囲を画面の型（[`crate::screen::Area`]。位置は 0 から数える）に
//! 読み替え、DECRARA でどの属性を反転するかを決めて、画面に渡す。範囲を原点モード・スクロール範囲・画面の大きさに
//! 当ててセルにするのは、画面（`Screen::change_attrs_in`）がする。DECSACE で選んだ範囲の形（[`crate::screen::Extent`]）は
//! この機能の状態で、端末の状態（`crate::terminal`）が持ち、RIS で行の流れに戻す。原点モード（DECOM）は値で受け取る。

use super::sgr::{self, Attribute, Attributes, ColourRule};
use crate::terminal::screen::{self, Extent, Screen};
use crate::terminal::screen::{AttrFlags, Attrs, UnderlineStyle};
use crate::vt::parser::Params;
use crate::vt::sequence::{first_param, param, single_intermediate};
use terminal_specs::spec::dec::{AttributeChangeExtent, ControlSequence};
use terminal_specs::spec::ecma48::CsiKey;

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
    /// DECSACE（`CSI Ps * x`）。DECCARA・DECRARA の範囲の形を選ぶ。省略・0・1 は行の流れ
    /// （[`Extent::Stream`]）、2 は矩形（[`Extent::Rectangle`]）。
    SelectExtent(Extent),
}

/// DECCARA・DECRARA の範囲。1 から数えた、書かれたままの位置（0 から数える画面の型への読み替えは [`apply`]、
/// 原点モードでの読み替えは画面）。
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
/// 私用の印が無く、中間バイトが 1 つのものだけを受ける。DECSACE の値が定義に無いときと、
/// 範囲の 4 つか DECSACE の値にサブパラメーターがあるときも `None`（端末は何もしない）。
#[inline]
pub(crate) fn from_csi<'a>(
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
    let function = ControlSequence::from_key(key)?;
    if params.iter().take(AREA_PARAMS).any(|p| p.len() > 1) {
        return None;
    }
    let function = match function {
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

/// DECCARA・DECRARA・DECSACE を当てる。`extent` は DECSACE で選んだ範囲の形（この機能の状態）、`origin` は
/// 原点モード（DECOM）。属性を当てたセルの数は、画面が仕事量に数える。
pub(crate) fn apply(extent: &mut Extent, screen: &mut Screen, origin: bool, command: Command<'_>) {
    match command.function {
        Function::Change { area, attributes } => {
            change(screen, *extent, origin, area, attributes, false)
        }
        Function::Reverse { area, attributes } => {
            change(screen, *extent, origin, area, attributes, true)
        }
        Function::SelectExtent(selected) => *extent = selected,
    }
}

/// DECCARA（`reverse` が偽）と DECRARA（真）。範囲は 1 から数える（原点モードでは、スクロール範囲の
/// 左上からの位置）。
fn change(
    screen: &mut Screen,
    extent: Extent,
    origin: bool,
    area: Area,
    attributes: Attributes<'_>,
    reverse: bool,
) {
    let area = screen::Area {
        top: area.top as usize - 1,
        left: area.left as usize - 1,
        bottom: area.bottom.map(|v| v as usize - 1),
        right: area.right.map(|v| v as usize - 1),
    };
    // セルごとに読み直さないよう、属性は 1 回だけ集める。セル 1 つごとに属性の指定を全部当てるので、
    // 仕事の重さはパラメーターの数
    let weight = attributes.param_count();
    let list: Vec<Attribute> = attributes.into_iter().collect();
    if reverse {
        screen.change_attrs_in(area, extent, origin, weight, |a| {
            list.iter().for_each(|&l| reverse_attr(a, l))
        });
    } else {
        screen.change_attrs_in(area, extent, origin, weight, |a| {
            list.iter().for_each(|&l| sgr::apply(a, l))
        });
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
    toggle_underline(attrs, UnderlineStyle::Single);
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
fn toggle_underline(attrs: &mut Attrs, style: UnderlineStyle) {
    if attrs.underline.style != UnderlineStyle::None {
        attrs.underline.style = UnderlineStyle::None;
        return;
    }
    attrs.underline.style = match style {
        UnderlineStyle::None => UnderlineStyle::Single,
        s => s,
    };
}

#[cfg(test)]
mod tests {
    use crate::protocols::display::text::rect;
    use crate::protocols::display::text::sgr::Attribute;
    use crate::terminal::screen::Extent;
    use crate::vt::parser::read_csi;

    /// 矩形の範囲の属性の命令（属性の並びは読んだもの）。
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Op {
        Change(rect::Area, Vec<Attribute>),
        Reverse(rect::Area, Vec<Attribute>),
        Extent(Extent),
    }

    /// 読んだ命令と引数。矩形の命令でなければ `None`。
    fn read(bytes: &[u8]) -> Vec<Option<(Op, Vec<Vec<u32>>)>> {
        read_csi(bytes, |p, i, m, a| {
            rect::from_csi(p, i, m, a).map(|c| {
                let op = match c.function {
                    rect::Function::Change { area, attributes } => {
                        Op::Change(area, attributes.into_iter().collect())
                    }
                    rect::Function::Reverse { area, attributes } => {
                        Op::Reverse(area, attributes.into_iter().collect())
                    }
                    rect::Function::SelectExtent(e) => Op::Extent(e),
                };
                (op, c.params.to_groups())
            })
        })
    }

    /// 矩形の座標と後続の属性を分け、変更と反転で異なる属性の解釈を選ぶ。
    /// 未対応の組み合わせは生の CSI に戻す。
    #[test]
    fn rect_commands() {
        use rect::Area;
        use Attribute as A;
        let area = |top, left, bottom, right| Area {
            top,
            left,
            bottom,
            right,
        };
        let ps =
            |groups: &[&[u32]]| -> Vec<Vec<u32>> { groups.iter().map(|g| g.to_vec()).collect() };
        assert_eq!(
            read(b"\x1b[1;2;3;4;7;38;9;1$r\x1b[0;0;0;0$t\x1b[1;1;1;1;38;9;1$t\x1b[*x\x1b[2*x\x1b[3*x"),
            [
                Some((
                    Op::Change(area(1, 2, Some(3), Some(4)), vec![A::Inverse, A::Bold]),
                    ps(&[&[1], &[2], &[3], &[4], &[7], &[38], &[9], &[1]]),
                )),
                Some((
                    Op::Reverse(area(1, 1, None, None), vec![A::Reset]),
                    ps(&[&[0], &[0], &[0], &[0]]),
                )),
                Some((
                    // DECRARA は `38;9` の 9 を読み捨てない
                    Op::Reverse(area(1, 1, Some(1), Some(1)), vec![A::CrossedOut, A::Bold]),
                    ps(&[&[1], &[1], &[1], &[1], &[38], &[9], &[1]]),
                )),
                Some((Op::Extent(Extent::Stream), vec![])),
                Some((Op::Extent(Extent::Rectangle), ps(&[&[2]]))),
                None,
            ]
        );
        assert_eq!(read(b"\x1b[?1$r\x1b[1!$t\x1b[$x"), [None, None, None]);
    }
}
