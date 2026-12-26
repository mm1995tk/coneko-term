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

impl Colour {
    /// 色を決める命令（[`Command::TextColour`]・[`Command::CursorColour`]）の欄 `色の種類 : 値…` を読む。
    ///
    /// 種類が [`ColourSpace`] に無い、値の数が種類に合わない、値が 255 を超えるときは `None`。
    pub fn from_field(field: &[u32]) -> Option<Self> {
        let byte = |value: u32| u8::try_from(value).ok();
        let (&space, values) = field.split_first()?;
        match (ColourSpace::try_from(space).ok()?, values) {
            (ColourSpace::Unset, []) => Some(Self::Unset),
            (ColourSpace::Special, []) => Some(Self::Special),
            (ColourSpace::Rgb, &[red, green, blue]) => {
                Some(Self::Rgb(byte(red)?, byte(green)?, byte(blue)?))
            }
            (ColourSpace::Indexed, &[index]) => Some(Self::Indexed(byte(index)?)),
            (
                ColourSpace::Unset | ColourSpace::Special | ColourSpace::Rgb | ColourSpace::Indexed,
                _,
            ) => None,
        }
    }
}

/// 形を当てる命令が指す所。行と列は 1 始まりで、書かれたままの値。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// 主のカーソルの位置。
    MainCursor,

    /// セル 1 つ。
    Point {
        /// 行。
        row: u32,

        /// 列。
        column: u32,
    },

    /// 四角の中のすべてのセル。端を含む。
    Rectangle {
        /// 上の行。
        top: u32,

        /// 左の列。
        left: u32,

        /// 下の行。
        bottom: u32,

        /// 右の列。
        right: u32,
    },

    /// 画面全体。
    Screen,
}

impl Target {
    /// `rows` 行 `columns` 列の画面の中にある部分。無ければ `None`。
    ///
    /// 四角は画面と重なる部分だけを残し、画面の外のセルは無視する。
    pub fn within(self, rows: u32, columns: u32) -> Option<Self> {
        match self {
            Self::MainCursor | Self::Screen => Some(self),
            Self::Point { row, column } => {
                let inside = (1..=rows).contains(&row) && (1..=columns).contains(&column);
                inside.then_some(self)
            }
            Self::Rectangle {
                top,
                left,
                bottom,
                right,
            } => {
                let (top, left) = (top.max(1), left.max(1));
                let (bottom, right) = (bottom.min(rows), right.min(columns));
                (top <= bottom && left <= right).then_some(Self::Rectangle {
                    top,
                    left,
                    bottom,
                    right,
                })
            }
        }
    }
}

/// 形を当てる命令の欄 `座標の種類 : 座標…` が指す所を、書かれた順に返す。組や四角に足りない数は無視する。
pub fn targets(
    coordinate_type: CoordinateType,
    coordinates: &[u32],
) -> impl Iterator<Item = Target> + '_ {
    let (whole, coordinates, size) = match coordinate_type {
        CoordinateType::MainCursor => (Some(Target::MainCursor), &[][..], 1),
        CoordinateType::Points => (None, coordinates, 2),
        CoordinateType::Rectangles => {
            let screen = coordinates.is_empty().then_some(Target::Screen);
            (screen, coordinates, 4)
        }
    };
    let cells = coordinates
        .chunks_exact(size)
        .filter_map(|chunk| match *chunk {
            [row, column] => Some(Target::Point { row, column }),
            [top, left, bottom, right] => Some(Target::Rectangle {
                top,
                left,
                bottom,
                right,
            }),
            _ => None,
        });
    whole.into_iter().chain(cells)
}

/// 追加のカーソルを置いてある所。行と列は 1 始まり。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// 主のカーソルの位置。
    MainCursor,

    /// セル 1 つ。
    Point {
        /// 行。
        row: u64,

        /// 列。
        column: u64,
    },

    /// 四角の中のすべてのセル。端を含む。
    Rectangle {
        /// 上の行。
        top: u64,

        /// 左の列。
        left: u64,

        /// 下の行。
        bottom: u64,

        /// 右の列。
        right: u64,
    },
}

/// 置いてあるカーソル。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacedCursors {
    /// 形。
    pub shape: Shape,

    /// 置いてある所。
    pub placement: Placement,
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

/// 置いたカーソルの問い合わせへの返答（`CSI > 100 ; 形:座標の種類:座標 ; … SP q`）を書く。
pub fn write_cursors_report(
    out: &mut impl Extend<u8>,
    cursors: impl IntoIterator<Item = PlacedCursors>,
) {
    let cursors = cursors
        .into_iter()
        .map(|PlacedCursors { shape, placement }| {
            let shape = number(Command::from(shape));
            match placement {
                Placement::MainCursor => field([shape, number(CoordinateType::MainCursor)]),
                Placement::Point { row, column } => {
                    field([shape, number(CoordinateType::Points), row, column])
                }
                Placement::Rectangle {
                    top,
                    left,
                    bottom,
                    right,
                } => field([
                    shape,
                    number(CoordinateType::Rectangles),
                    top,
                    left,
                    bottom,
                    right,
                ]),
            }
        });
    let head = field([number(Command::QueryCursors)]);
    write_fields(out, core::iter::once(head).chain(cursors));
}

fn write_fields(out: &mut impl Extend<u8>, fields: impl IntoIterator<Item = Field>) {
    write_csi_groups(out, ControlSequence::MultipleCursors.key(), fields);
}

/// 返答の欄 1 つ。`:` で区切る値を 6 つまで持つ。
struct Field {
    values: [u64; 6],
    len: usize,
}

impl AsRef<[u64]> for Field {
    fn as_ref(&self) -> &[u64] {
        &self.values[..self.len]
    }
}

fn field<const N: usize>(values: [u64; N]) -> Field {
    let mut slots = [0; 6];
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
    fn colours_are_read() {
        for (field, expected) in [
            (&[0][..], Some(Colour::Unset)),
            (&[1], Some(Colour::Special)),
            (&[2, 1, 2, 255], Some(Colour::Rgb(1, 2, 255))),
            (&[5, 9], Some(Colour::Indexed(9))),
            (&[], None),
            (&[0, 1], None),
            (&[2, 1, 2], None),
            (&[2, 1, 2, 256], None),
            (&[5], None),
            (&[3, 1], None),
        ] {
            assert_eq!(Colour::from_field(field), expected, "{field:?}");
        }
    }

    #[test]
    fn incomplete_coordinates_are_ignored() {
        let point = |row, column| Target::Point { row, column };
        let rectangle = Target::Rectangle {
            top: 1,
            left: 2,
            bottom: 3,
            right: 4,
        };
        for (kind, coordinates, expected) in [
            (
                CoordinateType::MainCursor,
                &[][..],
                &[Target::MainCursor][..],
            ),
            (
                CoordinateType::Points,
                &[1, 2, 3, 4, 5],
                &[point(1, 2), point(3, 4)],
            ),
            (CoordinateType::Points, &[], &[]),
            (CoordinateType::Rectangles, &[], &[Target::Screen]),
            (
                CoordinateType::Rectangles,
                &[1, 2, 3, 4, 5, 6, 7],
                &[rectangle],
            ),
            (CoordinateType::Rectangles, &[1, 2, 3], &[]),
        ] {
            assert!(
                targets(kind, coordinates).eq(expected.iter().copied()),
                "{coordinates:?}"
            );
        }
    }

    #[test]
    fn replies_are_written() {
        assert_eq!(
            written(|out| SupportReport(&[Command::Block, Command::QueryColours]).write(out)),
            b"\x1b[>1;101 q"
        );

        let cursors = |shape, placement| PlacedCursors { shape, placement };
        let point = Placement::Point { row: 1, column: 2 };
        let rectangle = Placement::Rectangle {
            top: 3,
            left: 4,
            bottom: 5,
            right: 6,
        };
        assert_eq!(
            written(|out| write_cursors_report(
                out,
                [
                    cursors(Shape::Beam, point),
                    cursors(Shape::FollowMain, rectangle),
                    cursors(Shape::Block, Placement::MainCursor),
                ]
            )),
            b"\x1b[>100;2:2:1:2;29:4:3:4:5:6;1:0 q"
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

    #[test]
    fn targets_keep_only_the_part_on_the_screen() {
        let point = |row, column| Target::Point { row, column };
        assert_eq!(point(24, 80).within(24, 80), Some(point(24, 80)));
        for outside in [point(0, 1), point(1, 0), point(25, 1), point(1, 81)] {
            assert_eq!(outside.within(24, 80), None, "{outside:?}");
        }

        let rectangle = |top, left, bottom, right| Target::Rectangle {
            top,
            left,
            bottom,
            right,
        };
        for (target, expected) in [
            (rectangle(2, 3, 4, 5), Some(rectangle(2, 3, 4, 5))),
            (rectangle(0, 0, 99, 99), Some(rectangle(1, 1, 24, 80))),
            (rectangle(25, 1, 30, 5), None),
            (rectangle(4, 1, 2, 5), None),
        ] {
            assert_eq!(target.within(24, 80), expected, "{target:?}");
        }
    }
}
