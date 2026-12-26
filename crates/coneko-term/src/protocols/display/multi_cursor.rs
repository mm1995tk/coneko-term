//! kitty の multiple cursors protocol（`CSI > ... SP q`）の読み取りと返答の書き出し、その実行。
//! <https://sw.kovidgoyal.net/kitty/multiple-cursors-protocol/>
//!
//! - `CSI > SP q`: 対応の問い合わせ。`CSI > 1;2;3;29;30;40;100;101 SP q` と答える。
//! - `CSI > 形 ; 座標の種類 : 座標... ; ... SP q`: 形は 0（消す）・1（ブロック）・2（縦棒）・
//!   3（下線）・29（主のカーソルに従う）。種類は 0（主のカーソルの位置）・2（`y:x` の組）・
//!   4（`上:左:下:右` の四角。数が無ければ画面全体）。座標は 1 始まり。画面の外は捨てる。
//!   組や四角に足りない数は捨てる。
//! - `CSI > 30 ; 色 SP q`・`CSI > 40 ; 色 SP q`: カーソルの下の字の色・カーソルの色。
//!   色は `0`（主のカーソルと同じ）・`1`（反転）・`2:r:g:b`・`5:番号`。
//! - `CSI > 100 SP q`: 置いたカーソルを `CSI > 100 ; 形:2:y:x ; ... SP q` と答える。
//! - `CSI > 101 SP q`: 色を `CSI > 101 ; 30:色 ; 40:色 SP q` と答える。
//!
//! 知らない値は捨てて、何も変えない。
//!
//! 値の定義と返答の書き出しは `terminal-specs` の `kitty::multi_cursor` を使う。読み取り（[`from_csi`]）は、
//! 書かれたままの値を扱う。実行（[`apply`]）は、カーソルを画面のどこに置くか
//! （画面の外の座標を捨てる・四角を画面に収める）を決め、置いたカーソルと色を画面に持たせる。追加のカーソルの
//! 状態は画面（[`crate::screen::ExtraCursors`]）が持つ。問い合わせには返答（[`Reply`]）を値で返し、返答の残り枠に
//! 通して PTY へ書くのは入出力の係（`crate::driver`）。

// 対応の問い合わせの返答に並べる項目（最初のパラメーターの値）。
use terminal_specs::spec::kitty::multi_cursor::Command as Capability;

use crate::terminal::screen::{ExtraCursorColor, ExtraCursorShape, ExtraCursors, Screen};
use crate::vt::parser::{Params, ParamsIter};
use crate::vt::sequence::single_intermediate;
use terminal_specs::spec::ecma48::CsiKey;
use terminal_specs::spec::kitty::multi_cursor::{
    write_cursors_report, Colour, ColourSpace, ColoursReport, CoordinateType, PlacedCursors,
    Placement, Shape, SupportReport,
};
use terminal_specs::spec::kitty::ControlSequence;
use terminal_specs::WriteSequence;

/// 追加のカーソルの命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 何をするか。
    pub function: Function,
    /// 書かれたままのパラメーター（元の構文に戻すため）。
    pub params: &'a Params,
}

/// 追加のカーソルの操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// パラメーターが無い。対応の問い合わせ。
    QuerySupport,
    /// 0（`None`: 消す）・1・2・3・29。2 つ目以降の欄の座標（[`Command::targets`]）に形を当てる。
    Place(Option<ExtraCursorShape>),
    /// 30・40。色を決める。
    SetColour {
        /// どの色か。
        target: ColourTarget,
        /// 色。
        colour: ExtraCursorColor,
    },
    /// 100。置いたカーソルを問い合わせる。
    QueryCursors,
    /// 101。色を問い合わせる。
    QueryColours,
}

/// 決める色の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourTarget {
    /// 30。カーソルの下の字の色。
    Text,
    /// 40。カーソルの色。
    Cursor,
}

/// 形を当てる座標 1 つ。値は 1 から数えた、書かれたままのもの（画面に収めるのは [`apply`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// 種類 0。主のカーソルの位置。
    MainCursor,
    /// 種類 2 の `y:x` の組 1 つ。
    Point {
        /// 行。
        row: u32,
        /// 列。
        column: u32,
    },
    /// 種類 4 の `上:左:下:右` の四角 1 つ（端を含む）。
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
    /// 種類 4 で、数が無い。画面全体。
    Screen,
}

impl<'a> Command<'a> {
    /// [`Function::Place`] の座標を、書かれた順に読む（確保しない）。ほかの操作では空。
    ///
    /// 種類が定義に無い欄と、組や四角に足りない数は飛ばす。
    pub(crate) fn targets(self) -> Targets<'a> {
        let mut groups = self.params.iter();
        // 最初の欄は形。`Place` でなければ、欄を全部読み終えた形にする
        groups.next();
        if !matches!(self.function, Function::Place(_)) {
            groups.by_ref().for_each(drop);
        }
        Targets {
            groups,
            current: None,
        }
    }
}

/// [`Command::targets`] のイテレーター。
#[derive(Clone)]
pub(crate) struct Targets<'a> {
    groups: ParamsIter<'a>,
    /// 読んでいる途中の欄（種類と、残りの座標）。
    current: Option<(CoordinateType, &'a [u32])>,
}

impl Iterator for Targets<'_> {
    type Item = Target;

    fn next(&mut self) -> Option<Target> {
        loop {
            if let Some((kind, coords)) = self.current {
                match kind {
                    CoordinateType::Points => {
                        if let [row, column, rest @ ..] = coords {
                            self.current = Some((kind, rest));
                            return Some(Target::Point {
                                row: *row,
                                column: *column,
                            });
                        }
                    }
                    CoordinateType::Rectangles => {
                        if let [top, left, bottom, right, rest @ ..] = coords {
                            self.current = Some((kind, rest));
                            return Some(Target::Rectangle {
                                top: *top,
                                left: *left,
                                bottom: *bottom,
                                right: *right,
                            });
                        }
                    }
                    CoordinateType::MainCursor => {}
                }
                self.current = None;
            }
            let group = self.groups.next()?;
            let coords = &group[1..];
            match CoordinateType::try_from(group[0]) {
                Ok(CoordinateType::MainCursor) => return Some(Target::MainCursor),
                Ok(CoordinateType::Rectangles) if coords.is_empty() => return Some(Target::Screen),
                Ok(kind @ (CoordinateType::Points | CoordinateType::Rectangles)) => {
                    self.current = Some((kind, coords));
                }
                Err(_) => {}
            }
        }
    }
}

/// 色の欄（`色の種類 : 値…`）を読む。ちょうどの形でなければ `None`。
fn colour(spec: &[u32]) -> Option<ExtraCursorColor> {
    let byte = |v: u32| u8::try_from(v).ok();
    let (&space, values) = spec.split_first()?;
    match (ColourSpace::try_from(space).ok()?, values) {
        (ColourSpace::Unset, []) => Some(ExtraCursorColor::Unset),
        (ColourSpace::Special, []) => Some(ExtraCursorColor::Special),
        (ColourSpace::Rgb, &[r, g, b]) => Some(ExtraCursorColor::Rgb(byte(r)?, byte(g)?, byte(b)?)),
        (ColourSpace::Indexed, &[i]) => Some(ExtraCursorColor::Indexed(byte(i)?)),
        (
            ColourSpace::Unset | ColourSpace::Special | ColourSpace::Rgb | ColourSpace::Indexed,
            _,
        ) => None,
    }
}

/// CSI を追加のカーソルの命令にする。そうでなければ `None`。
///
/// 最初の値（サブパラメーターの先頭）が定義に無いとき・30・40 の色が読めないときも `None`（端末は何もしない）。
#[inline]
pub(crate) fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    if ControlSequence::from_key(key)? != ControlSequence::MultipleCursors {
        return None;
    }
    let Some(first) = params.get(0) else {
        return Some(Command {
            function: Function::QuerySupport,
            params,
        });
    };
    let set_colour = |target| {
        Some(Function::SetColour {
            target,
            colour: params.get(1).and_then(colour)?,
        })
    };
    let function = match Capability::try_from(first[0]).ok()? {
        Capability::Remove => Function::Place(None),
        Capability::Block => Function::Place(Some(ExtraCursorShape::Block)),
        Capability::Beam => Function::Place(Some(ExtraCursorShape::Bar)),
        Capability::Underline => Function::Place(Some(ExtraCursorShape::Underline)),
        Capability::FollowMain => Function::Place(Some(ExtraCursorShape::Follow)),
        Capability::TextColour => set_colour(ColourTarget::Text)?,
        Capability::CursorColour => set_colour(ColourTarget::Cursor)?,
        Capability::QueryCursors => Function::QueryCursors,
        Capability::QueryColours => Function::QueryColours,
    };
    Some(Command { function, params })
}

impl From<ExtraCursorShape> for Shape {
    fn from(shape: ExtraCursorShape) -> Shape {
        match shape {
            ExtraCursorShape::Block => Shape::Block,
            ExtraCursorShape::Bar => Shape::Beam,
            ExtraCursorShape::Underline => Shape::Underline,
            ExtraCursorShape::Follow => Shape::FollowMain,
        }
    }
}

impl From<ExtraCursorColor> for Colour {
    fn from(colour: ExtraCursorColor) -> Colour {
        match colour {
            ExtraCursorColor::Unset => Colour::Unset,
            ExtraCursorColor::Special => Colour::Special,
            ExtraCursorColor::Rgb(r, g, b) => Colour::Rgb(r, g, b),
            ExtraCursorColor::Indexed(i) => Colour::Indexed(i),
        }
    }
}

/// 対応の問い合わせに答える項目。
const SUPPORTED: [Capability; 8] = [
    Capability::Block,
    Capability::Beam,
    Capability::Underline,
    Capability::FollowMain,
    Capability::TextColour,
    Capability::CursorColour,
    Capability::QueryCursors,
    Capability::QueryColours,
];

/// 問い合わせへの返答。
#[derive(Debug, Clone, Copy)]
pub(crate) enum Reply<'a> {
    /// 対応の問い合わせへの返答（`CSI > 1;2;3;29;30;40;100;101 SP q`）。
    Support,
    /// 置いたカーソルの問い合わせへの返答（`CSI > 100 ; 形:2:y:x ; … SP q`）。画面の追加のカーソルを読んで書く。
    Cursors(&'a ExtraCursors),
    /// 色の問い合わせへの返答（`CSI > 101 ; 30:色 ; 40:色 SP q`）。
    Colours(ColoursReport),
}

impl WriteSequence for Reply<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        match *self {
            Reply::Support => SupportReport(&SUPPORTED).write(out),
            Reply::Cursors(cursors) => {
                let cursors = cursors.iter().map(|(x, y, shape)| PlacedCursors {
                    shape: shape.into(),
                    placement: Placement::Point {
                        row: y as u64 + 1,
                        column: x as u64 + 1,
                    },
                });
                write_cursors_report(out, cursors)
            }
            Reply::Colours(colours) => colours.write(out),
        }
    }
}

/// `CSI > ... SP q`。画面の追加のカーソルを書き、問い合わせには返答を返す。
pub(crate) fn apply<'s>(screen: &'s mut Screen, command: Command<'_>) -> Option<Reply<'s>> {
    match command.function {
        Function::QuerySupport => return Some(Reply::Support),
        Function::Place(s) => {
            for target in command.targets() {
                set_extra_cursors(screen, s, target);
            }
        }
        Function::SetColour { target, colour } => {
            let cursors = &mut screen.extra_cursors;
            match target {
                ColourTarget::Text => cursors.text_color = colour,
                ColourTarget::Cursor => cursors.cursor_color = colour,
            }
        }
        Function::QueryCursors => {
            return Some(Reply::Cursors(screen.list_extra_cursors()));
        }
        Function::QueryColours => {
            let c = &screen.extra_cursors;
            return Some(Reply::Colours(ColoursReport {
                text: c.text_color.into(),
                cursor: c.cursor_color.into(),
            }));
        }
    }
    None
}

/// 座標 1 つに形を当てる。命令の座標は 1 から数え、四角は端を含む（画面に収めるのは画面がする）。
fn set_extra_cursors(screen: &mut Screen, shape: Option<ExtraCursorShape>, target: Target) {
    let (rows, cols) = (screen.rows(), screen.cols());
    match target {
        Target::MainCursor => {
            let c = screen.cursor();
            screen.extra_cursors.set(c.x, c.y, shape);
        }
        Target::Point { row, column } => {
            let (y, x) = (row as usize, column as usize);
            if (1..=rows).contains(&y) && (1..=cols).contains(&x) {
                screen.extra_cursors.set(x - 1, y - 1, shape);
            }
        }
        Target::Rectangle {
            top,
            left,
            bottom,
            right,
        } => {
            // 1 から数えて端を含む `a..=b` は、0 から数えて `a - 1..b`。0 は 1 と同じに扱う
            let span = |a: u32, b: u32| (a as usize).saturating_sub(1)..b as usize;
            screen.set_extra_cursors_in(span(top, bottom), span(left, right), shape);
        }
        Target::Screen => screen.set_extra_cursors_in(0..rows, 0..cols, shape),
    }
}

#[cfg(test)]
mod tests {
    //! 命令の読み取りと返答の書き出しのテスト。一覧の返事が返答の残り枠に収まるかの検査は、枠の大きさを
    //! 持つ入出力の係（`crate::driver` の `budget.rs`）にある。追加のカーソルのほかの動きは
    //! `tests/terminal/multi_cursor.rs` にある。

    use crate::protocols::display::multi_cursor;
    use crate::vt::parser::read_csi;

    /// 読んだ操作・座標の並び・引数。追加のカーソルの命令でなければ `None`。
    type Read = Option<(
        multi_cursor::Function,
        Vec<multi_cursor::Target>,
        Vec<Vec<u32>>,
    )>;

    fn read(bytes: &[u8]) -> Vec<Read> {
        read_csi(bytes, |p, i, m, a| {
            multi_cursor::from_csi(p, i, m, a)
                .map(|c| (c.function, c.targets().collect(), c.params.to_groups()))
        })
    }

    fn ps(groups: &[&[u32]]) -> Vec<Vec<u32>> {
        groups.iter().map(|g| g.to_vec()).collect()
    }

    /// 同じ空白と q で終わる命令を、印 > の有無で追加カーソルと通常のカーソルに振り分ける。
    /// 解釈できない指定は生の CSI に残す。
    #[test]
    fn multi_cursor_commands() {
        use multi_cursor::{
            ColourTarget, ExtraCursorColor, ExtraCursorShape, Function as F, Target as T,
        };
        assert_eq!(
            read(b"\x1b[> q\x1b[>1;2:1:2:3;0;4;4:1:1:2:2:9;7:1 q\x1b[>29:5 q"),
            [
                Some((F::QuerySupport, vec![], vec![])),
                Some((
                    F::Place(Some(ExtraCursorShape::Block)),
                    vec![
                        T::Point { row: 1, column: 2 },
                        T::MainCursor,
                        T::Screen,
                        T::Rectangle {
                            top: 1,
                            left: 1,
                            bottom: 2,
                            right: 2
                        },
                    ],
                    ps(&[
                        &[1],
                        &[2, 1, 2, 3],
                        &[0],
                        &[4],
                        &[4, 1, 1, 2, 2, 9],
                        &[7, 1]
                    ]),
                )),
                Some((
                    F::Place(Some(ExtraCursorShape::Follow)),
                    vec![],
                    ps(&[&[29, 5]])
                )),
            ]
        );
        assert_eq!(
            read(b"\x1b[>0;2:1:1 q\x1b[>30;2:1:2:3 q\x1b[>40;1 q\x1b[>100 q\x1b[>101;4 q"),
            [
                Some((
                    F::Place(None),
                    vec![T::Point { row: 1, column: 1 }],
                    ps(&[&[0], &[2, 1, 1]]),
                )),
                Some((
                    F::SetColour {
                        target: ColourTarget::Text,
                        colour: ExtraCursorColor::Rgb(1, 2, 3),
                    },
                    vec![],
                    ps(&[&[30], &[2, 1, 2, 3]]),
                )),
                Some((
                    F::SetColour {
                        target: ColourTarget::Cursor,
                        colour: ExtraCursorColor::Special,
                    },
                    vec![],
                    ps(&[&[40], &[1]]),
                )),
                Some((F::QueryCursors, vec![], ps(&[&[100]]))),
                // 問い合わせの後の欄は座標として読まない
                Some((F::QueryColours, vec![], ps(&[&[101], &[4]]))),
            ]
        );
        // 知らない値・読めない色・印の無いもの（DECSCUSR。形の読み方はカーソルの命令のテストにある）・
        // 中間バイトが 2 つ
        assert_eq!(
            read(b"\x1b[>7 q\x1b[>40;5:300 q\x1b[>30 q\x1b[2 q\x1b[>! q"),
            [None, None, None, None, None]
        );
    }
}
