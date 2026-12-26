//! kitty の追加のカーソル（kitty の文書「Multiple cursors protocol」、
//! <https://sw.kovidgoyal.net/kitty/multiple-cursors-protocol/>）の値。
//!
//! 列は `CSI > Ps ; 種類 : 座標… ; … SP q`（[`super::ControlSequence::MultipleCursors`]）。Ps は [`Command`]。
//! 形を置くとき（Ps が 0〜3・29）は、続く欄が `種類 : 座標…`（種類は [`CoordinateType`]）。色を決めるとき
//! （30・40）は、続く欄が `色の種類 : 値…`（[`ColourSpace`]）。座標は 1 始まり。
//!
//! Ps の無い `CSI > SP q` は対応の問い合わせで、返答は対応する Ps を並べた `CSI > Ps ; … SP q`。並べる値は
//! 端末が選ぶので持たない。置けるカーソルの数は仕様が決めていないので持たない。

use super::ControlSequence;
use crate::spec::ecma48::write_csi_groups;
use crate::support::WriteSequence;

/// 欄どうしの区切り。
pub const FIELD_SEPARATOR: u8 = b';';

/// 欄の中の値（種類と座標、色の種類と値）どうしの区切り。
pub const SUBFIELD_SEPARATOR: u8 = b':';

number_enum! {
    /// 最初のパラメーター。形の指定・色の指定・問い合わせが同じ位置に入る。
    pub enum Command {
        /// 0。続く座標のカーソルを消す。
        Remove = 0,
        /// 1。ブロックのカーソルを置く。
        Block = 1,
        /// 2。縦棒（beam）のカーソルを置く。
        Beam = 2,
        /// 3。下線のカーソルを置く。
        Underline = 3,
        /// 29。主のカーソルと同じ形のカーソルを置く。
        FollowMain = 29,
        /// 30。追加のカーソルの下の字の色を決める。
        TextColour = 30,
        /// 40。追加のカーソルの色を決める。
        CursorColour = 40,
        /// 100。置いたカーソルを問い合わせる。返答は `CSI > 100 ; 形:2:y:x ; … SP q`。
        QueryCursors = 100,
        /// 101。色を問い合わせる。返答は `CSI > 101 ; 30:色 ; 40:色 SP q`。
        QueryColours = 101,
    }
}

number_enum! {
    /// 座標の種類。
    pub enum CoordinateType {
        /// 0。主のカーソルの位置。座標は続かない。
        MainCursor = 0,
        /// 2。`y:x` の組（いくつでも）。
        Points = 2,
        /// 4。`上:左:下:右` の四角（端を含む。いくつでも）。数が無ければ画面全体。
        Rectangles = 4,
    }
}

number_enum! {
    /// 色の種類。SGR の色の指定（[`crate::spec::t416::ColourSpecification`]）とは 0・1 の意味が違う。
    pub enum ColourSpace {
        /// 0。主のカーソルと同じ。値は続かない。
        Unset = 0,
        /// 1。反転のような特別の見せ方。値は続かない。
        Special = 1,
        /// 2。sRGB。`r:g:b`（各 0〜255）が続く。
        Rgb = 2,
        /// 5。色の表の番号（0〜255）が続く。
        Indexed = 5,
    }
}

/// 追加のカーソルの形。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// ブロック。
    Block,

    /// 縦棒（beam）。
    Beam,

    /// 下線。
    Underline,

    /// 主のカーソルと同じ形。
    FollowMain,
}

impl From<Shape> for Command {
    fn from(shape: Shape) -> Self {
        match shape {
            Shape::Block => Self::Block,
            Shape::Beam => Self::Beam,
            Shape::Underline => Self::Underline,
            Shape::FollowMain => Self::FollowMain,
        }
    }
}

/// 追加のカーソルの色と、その下の字の色。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    /// 主のカーソルと同じ。
    Unset,

    /// 反転のような特別の見せ方。
    Special,

    /// sRGB の赤・緑・青。
    Rgb(u8, u8, u8),

    /// 色の表の番号。
    Indexed(u8),
}

/// 置いてあるカーソル 1 つ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacedCursor {
    /// 形。
    pub shape: Shape,

    /// 行。1 始まり。
    pub row: u64,

    /// 列。1 始まり。
    pub column: u64,
}

/// 対応の問い合わせへの返答（`CSI > Ps ; … SP q`）。値は、端末が対応する操作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SupportReport<'a>(pub &'a [Command]);

impl WriteSequence for SupportReport<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        write_fields(out, self.0.iter().map(|&command| field([number(command)])));
    }
}

/// 色の問い合わせへの返答（`CSI > 101 ; 30:色 ; 40:色 SP q`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColoursReport {
    /// カーソルの下の字の色。
    pub text: Colour,

    /// カーソルの色。
    pub cursor: Colour,
}

impl WriteSequence for ColoursReport {
    fn write(&self, out: &mut impl Extend<u8>) {
        let fields = [
            field([number(Command::QueryColours)]),
            colour_field(Command::TextColour, self.text),
            colour_field(Command::CursorColour, self.cursor),
        ];
        write_fields(out, fields);
    }
}

/// 置いたカーソルの問い合わせへの返答（`CSI > 100 ; 形:2:y:x ; … SP q`）を書く。
pub fn write_cursors_report(
    out: &mut impl Extend<u8>,
    cursors: impl IntoIterator<Item = PlacedCursor>,
) {
    let cursors = cursors.into_iter().map(|cursor| {
        field([
            number(Command::from(cursor.shape)),
            number(CoordinateType::Points),
            cursor.row,
            cursor.column,
        ])
    });
    let head = field([number(Command::QueryCursors)]);
    write_fields(out, core::iter::once(head).chain(cursors));
}

fn write_fields(out: &mut impl Extend<u8>, fields: impl IntoIterator<Item = Field>) {
    write_csi_groups(out, ControlSequence::MultipleCursors.key(), fields);
}

/// 返答の欄 1 つ。`:` で区切る値を 5 つまで持つ。
struct Field {
    values: [u64; 5],
    len: usize,
}

impl AsRef<[u64]> for Field {
    fn as_ref(&self) -> &[u64] {
        &self.values[..self.len]
    }
}

fn field<const N: usize>(values: [u64; N]) -> Field {
    let mut slots = [0; 5];
    for (slot, value) in slots.iter_mut().zip(values) {
        *slot = value;
    }
    Field {
        values: slots,
        len: N,
    }
}

fn colour_field(command: Command, colour: Colour) -> Field {
    let command = number(command);
    match colour {
        Colour::Unset => field([command, number(ColourSpace::Unset)]),
        Colour::Special => field([command, number(ColourSpace::Special)]),
        Colour::Rgb(red, green, blue) => field([
            command,
            number(ColourSpace::Rgb),
            red.into(),
            green.into(),
            blue.into(),
        ]),
        Colour::Indexed(index) => field([command, number(ColourSpace::Indexed), index.into()]),
    }
}

fn number(value: impl Into<u32>) -> u64 {
    value.into().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{check_numbers, written};

    #[test]
    fn numbers_match_the_fixed_lists() {
        check_numbers::<Command>(&[0, 1, 2, 3, 29, 30, 40, 100, 101]);
        check_numbers::<CoordinateType>(&[0, 2, 4]);
        check_numbers::<ColourSpace>(&[0, 1, 2, 5]);
    }

    #[test]
    fn replies_are_written() {
        assert_eq!(
            written(|out| SupportReport(&[Command::Block, Command::QueryColours]).write(out)),
            b"\x1b[>1;101 q"
        );

        let cursor = |shape, row, column| PlacedCursor { shape, row, column };
        assert_eq!(
            written(|out| write_cursors_report(
                out,
                [cursor(Shape::Beam, 1, 2), cursor(Shape::FollowMain, 3, 4)]
            )),
            b"\x1b[>100;2:2:1:2;29:2:3:4 q"
        );
        assert_eq!(written(|out| write_cursors_report(out, [])), b"\x1b[>100 q");

        let colours = |text, cursor| written(|out| ColoursReport { text, cursor }.write(out));
        assert_eq!(
            colours(Colour::Rgb(1, 2, 3), Colour::Indexed(9)),
            b"\x1b[>101;30:2:1:2:3;40:5:9 q"
        );
        assert_eq!(
            colours(Colour::Special, Colour::Unset),
            b"\x1b[>101;30:1;40:0 q"
        );
    }

    #[test]
    fn spec_constants() {
        assert_eq!(FIELD_SEPARATOR, b';');
        assert_eq!(SUBFIELD_SEPARATOR, b':');
    }
}
