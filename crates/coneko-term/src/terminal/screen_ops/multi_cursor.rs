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
//! 値の定義は `terminal-control-functions` の `kitty::multi_cursor` を使う。読み取り（[`from_csi`]）と
//! 返答の書き出し（`write_*`）は、書かれたままの値を扱う。実行は、カーソルを画面のどこに置くか
//! （画面の外の座標を捨てる・四角を画面に収める）を決め、置いたカーソルと色を画面に持たせる。

/// 対応の問い合わせの返答に並べる項目（最初のパラメーターの値）。
pub(in crate::terminal) use terminal_control_functions::kitty::multi_cursor::Command as Capability;

use crate::screen::{ExtraCursorColor, ExtraCursorShape, Screen};
use crate::terminal::state::Sink;
use crate::terminal::work_meter::WorkMeter;
use crate::vt::parser::{Params, ParamsIter};
use crate::vt::sequence::{single_intermediate, write_csi_groups};
use terminal_control_functions::ecma48::CsiKey;
use terminal_control_functions::kitty::multi_cursor::{ColourSpace, CoordinateType};
use terminal_control_functions::kitty::ControlSequence;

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
    Place(Option<Shape>),
    /// 30・40。色を決める。
    SetColour {
        /// どの色か。
        target: ColourTarget,
        /// 色。
        colour: CursorColour,
    },
    /// 100。置いたカーソルを問い合わせる。
    QueryCursors,
    /// 101。色を問い合わせる。
    QueryColours,
}

/// カーソルの形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// 1。ブロック。
    Block,
    /// 2。縦棒。
    Beam,
    /// 3。下線。
    Underline,
    /// 29。主のカーソルと同じ形。
    FollowMain,
}

/// 決める色の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColourTarget {
    /// 30。カーソルの下の字の色。
    Text,
    /// 40。カーソルの色。
    Cursor,
}

/// 追加のカーソルの色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorColour {
    /// 0。主のカーソルと同じ。
    Unset,
    /// 1。反転のような特別の見せ方。
    Special,
    /// 2。RGB。
    Rgb(u8, u8, u8),
    /// 5。色の表の番号。
    Indexed(u8),
}

/// 形を当てる座標 1 つ。値は 1 から数えた、書かれたままのもの（画面に収めるのは端末本体）。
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
    pub(in crate::terminal) fn targets(self) -> Targets<'a> {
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

    /// 命令のキー（印・中間バイト・終端バイト）。
    #[allow(dead_code)] // #318: 使い道を最後の PR で決める
    pub(in crate::terminal) const fn key(self) -> CsiKey {
        ControlSequence::MultipleCursors.key()
    }
}

/// [`Command::targets`] のイテレーター。
#[derive(Clone)]
pub(in crate::terminal) struct Targets<'a> {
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
fn colour(spec: &[u32]) -> Option<CursorColour> {
    let byte = |v: u32| u8::try_from(v).ok();
    let (&space, values) = spec.split_first()?;
    match (ColourSpace::try_from(space).ok()?, values) {
        (ColourSpace::Unset, []) => Some(CursorColour::Unset),
        (ColourSpace::Special, []) => Some(CursorColour::Special),
        (ColourSpace::Rgb, &[r, g, b]) => Some(CursorColour::Rgb(byte(r)?, byte(g)?, byte(b)?)),
        (ColourSpace::Indexed, &[i]) => Some(CursorColour::Indexed(byte(i)?)),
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
pub(in crate::terminal) fn from_csi<'a>(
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
        Capability::Block => Function::Place(Some(Shape::Block)),
        Capability::Beam => Function::Place(Some(Shape::Beam)),
        Capability::Underline => Function::Place(Some(Shape::Underline)),
        Capability::FollowMain => Function::Place(Some(Shape::FollowMain)),
        Capability::TextColour => set_colour(ColourTarget::Text)?,
        Capability::CursorColour => set_colour(ColourTarget::Cursor)?,
        Capability::QueryCursors => Function::QueryCursors,
        Capability::QueryColours => Function::QueryColours,
    };
    Some(Command { function, params })
}

impl Shape {
    fn number(self) -> u32 {
        match self {
            Shape::Block => u32::from(Capability::Block),
            Shape::Beam => u32::from(Capability::Beam),
            Shape::Underline => u32::from(Capability::Underline),
            Shape::FollowMain => u32::from(Capability::FollowMain),
        }
    }
}

impl CursorColour {
    /// 色の欄の値（`色の種類 : 値…`）。
    fn values(self) -> impl Iterator<Item = u64> {
        let (space, values, len): (ColourSpace, [u8; 3], usize) = match self {
            CursorColour::Unset => (ColourSpace::Unset, [0; 3], 0),
            CursorColour::Special => (ColourSpace::Special, [0; 3], 0),
            CursorColour::Rgb(r, g, b) => (ColourSpace::Rgb, [r, g, b], 3),
            CursorColour::Indexed(i) => (ColourSpace::Indexed, [i, 0, 0], 1),
        };
        std::iter::once(u64::from(u32::from(space)))
            .chain(values.into_iter().take(len).map(u64::from))
    }
}

/// 対応の問い合わせへの返答（`CSI > Ps ; … SP q`）を `out` の後ろに書く。`supported` は対応する項目。
pub(in crate::terminal) fn write_support(out: &mut Vec<u8>, supported: &[Capability]) {
    write_csi_groups(
        out,
        ControlSequence::MultipleCursors.key(),
        supported.iter().map(|&c| [u64::from(u32::from(c))]),
    );
}

/// 置いたカーソルの問い合わせへの返答（`CSI > 100 ; 形:2:y:x ; … SP q`）を `out` の後ろに書く。
/// `cursors` は `(形, 行, 列)` で、行と列は 1 から数える。
pub(in crate::terminal) fn write_cursors(
    out: &mut Vec<u8>,
    cursors: impl IntoIterator<Item = (Shape, usize, usize)>,
) {
    let points = u64::from(u32::from(CoordinateType::Points));
    let head = Group::of(&[u32::from(Capability::QueryCursors).into()]);
    let cursors = cursors.into_iter().map(|(shape, row, column)| {
        Group::of(&[shape.number().into(), points, row as u64, column as u64])
    });
    write_csi_groups(
        out,
        ControlSequence::MultipleCursors.key(),
        std::iter::once(head).chain(cursors),
    );
}

/// 色の問い合わせへの返答（`CSI > 101 ; 30:色 ; 40:色 SP q`）を `out` の後ろに書く。
pub(in crate::terminal) fn write_colours(
    out: &mut Vec<u8>,
    text: CursorColour,
    cursor: CursorColour,
) {
    let field = |which: Capability, c: CursorColour| {
        let mut g = Group::of(&[u32::from(which).into()]);
        for v in c.values() {
            g.push(v);
        }
        g
    };
    write_csi_groups(
        out,
        ControlSequence::MultipleCursors.key(),
        [
            Group::of(&[u32::from(Capability::QueryColours).into()]),
            field(Capability::TextColour, text),
            field(Capability::CursorColour, cursor),
        ],
    );
}

/// 返答の欄 1 つ（`:` で区切る値。5 つまで）。確保しないよう、固定の長さの配列に置く。
struct Group {
    values: [u64; 5],
    len: usize,
}

impl Group {
    fn of(values: &[u64]) -> Group {
        let mut g = Group {
            values: [0; 5],
            len: 0,
        };
        for &v in values {
            g.push(v);
        }
        g
    }

    fn push(&mut self, v: u64) {
        self.values[self.len] = v;
        self.len += 1;
    }
}

impl AsRef<[u64]> for Group {
    fn as_ref(&self) -> &[u64] {
        &self.values[..self.len]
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

fn shape(s: Shape) -> ExtraCursorShape {
    match s {
        Shape::Block => ExtraCursorShape::Block,
        Shape::Beam => ExtraCursorShape::Bar,
        Shape::Underline => ExtraCursorShape::Underline,
        Shape::FollowMain => ExtraCursorShape::Follow,
    }
}

fn shape_of(s: ExtraCursorShape) -> Shape {
    match s {
        ExtraCursorShape::Block => Shape::Block,
        ExtraCursorShape::Bar => Shape::Beam,
        ExtraCursorShape::Underline => Shape::Underline,
        _ => Shape::FollowMain,
    }
}

fn color(c: CursorColour) -> ExtraCursorColor {
    match c {
        CursorColour::Unset => ExtraCursorColor::Unset,
        CursorColour::Special => ExtraCursorColor::Special,
        CursorColour::Rgb(r, g, b) => ExtraCursorColor::Rgb(r, g, b),
        CursorColour::Indexed(i) => ExtraCursorColor::Indexed(i),
    }
}

fn colour_of(c: ExtraCursorColor) -> CursorColour {
    match c {
        ExtraCursorColor::Special => CursorColour::Special,
        ExtraCursorColor::Rgb(r, g, b) => CursorColour::Rgb(r, g, b),
        ExtraCursorColor::Indexed(i) => CursorColour::Indexed(i),
        _ => CursorColour::Unset,
    }
}

/// `CSI > ... SP q`。画面の追加のカーソルを書き、問い合わせには返事を出す。
pub(in crate::terminal) fn multi_cursor(
    screen: &mut Screen,
    mut sink: Sink<'_>,
    command: Command<'_>,
) {
    let mut out = Vec::new();
    match command.function {
        Function::QuerySupport => write_support(&mut out, &SUPPORTED),
        Function::Place(s) => {
            let s = s.map(shape);
            for target in command.targets() {
                set_extra_cursors(screen, sink.work, s, target);
            }
        }
        Function::SetColour { target, colour } => {
            let cursors = &mut screen.extra_cursors;
            match target {
                ColourTarget::Text => cursors.text_color = color(colour),
                ColourTarget::Cursor => cursors.cursor_color = color(colour),
            }
        }
        Function::QueryCursors => {
            sink.charge(screen.extra_cursors.len());
            let cursors = screen.extra_cursors.iter();
            write_cursors(
                &mut out,
                cursors.map(|(x, y, s)| (shape_of(s), y + 1, x + 1)),
            );
        }
        Function::QueryColours => {
            let c = &screen.extra_cursors;
            write_colours(&mut out, colour_of(c.text_color), colour_of(c.cursor_color));
        }
    }
    if !out.is_empty() {
        sink.reply_bytes(&out);
    }
}

/// 座標 1 つに形を当てる。
fn set_extra_cursors(
    screen: &mut Screen,
    work: &mut WorkMeter,
    shape: Option<ExtraCursorShape>,
    target: Target,
) {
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
        } => set_rect(
            screen,
            work,
            shape,
            top as usize,
            left as usize,
            bottom as usize,
            right as usize,
        ),
        Target::Screen => set_rect(screen, work, shape, 1, 1, rows, cols),
    }
}

/// 1 始まりの四角（端を含む）のうち、画面と重なる範囲に形を当てる。
fn set_rect(
    screen: &mut Screen,
    work: &mut WorkMeter,
    shape: Option<ExtraCursorShape>,
    top: usize,
    left: usize,
    bottom: usize,
    right: usize,
) {
    let (rows, cols) = (screen.rows(), screen.cols());
    let (top, left) = (top.max(1), left.max(1));
    let (bottom, right) = (bottom.min(rows), right.min(cols));
    if top > bottom || left > right {
        return;
    }
    // 四角の中のセルを回るのは、カーソルの数が上限に達するまで。そのあと、置いてあるカーソルを全部見る。
    let area = (bottom - top + 1).saturating_mul(right - left + 1);
    let len = screen.extra_cursors.len();
    let room = crate::screen::MAX_EXTRA_CURSORS.saturating_sub(len);
    work.charge(2 * area.min(room + len + 1) + len);
    let cursors = &mut screen.extra_cursors;
    let Some(shape) = shape else {
        cursors.remove_rect(top - 1, left - 1, bottom - 1, right - 1);
        return;
    };
    // 上限に達したら、残りのセルを回らずに、置いてあるカーソルの形だけ変える。
    'fill: for y in top..=bottom {
        for x in left..=right {
            if cursors.is_full() {
                break 'fill;
            }
            cursors.set(x - 1, y - 1, Some(shape));
        }
    }
    cursors.reshape_rect(top - 1, left - 1, bottom - 1, right - 1, shape);
}

#[cfg(test)]
mod tests {
    //! 命令の読み取りと返答の書き出しのテストと、一覧の返事が返答の残り枠に収まるかの検査。枠の大きさは
    //! 公開しないため、ここで確かめる。追加のカーソルのほかの動きは `tests/terminal/multi_cursor.rs` にある。

    use crate::terminal::decode::testing::{decode_all_splits, ps, raw_csi, Ev};
    use crate::terminal::screen_ops::{cursor, multi_cursor};
    use crate::terminal::*;
    use cursor::Appearance;

    #[test]
    fn multi_cursor_replies() {
        use super::{Capability as C, CursorColour, Shape};
        let mut out = Vec::new();
        super::write_support(
            &mut out,
            &[
                C::Block,
                C::Beam,
                C::Underline,
                C::FollowMain,
                C::TextColour,
                C::CursorColour,
                C::QueryCursors,
                C::QueryColours,
            ],
        );
        assert_eq!(out, b"\x1b[>1;2;3;29;30;40;100;101 q");
        out.clear();
        super::write_cursors(&mut out, [(Shape::Block, 1, 2), (Shape::FollowMain, 3, 4)]);
        assert_eq!(out, b"\x1b[>100;1:2:1:2;29:2:3:4 q");
        out.clear();
        super::write_cursors(&mut out, [(Shape::Beam, 1, 1), (Shape::Underline, 2, 2)]);
        assert_eq!(out, b"\x1b[>100;2:2:1:1;3:2:2:2 q");
        out.clear();
        super::write_cursors(&mut out, []);
        assert_eq!(out, b"\x1b[>100 q");
        out.clear();
        super::write_colours(
            &mut out,
            CursorColour::Rgb(1, 2, 3),
            CursorColour::Indexed(9),
        );
        assert_eq!(out, b"\x1b[>101;30:2:1:2:3;40:5:9 q");
        out.clear();
        super::write_colours(&mut out, CursorColour::Special, CursorColour::Unset);
        assert_eq!(out, b"\x1b[>101;30:1;40:0 q");
    }

    /// 同じ空白と q で終わる命令を、印 > の有無で追加カーソルと通常のカーソルに振り分ける。
    /// 解釈できない指定は生の CSI に残す。
    #[test]
    fn multi_cursor_commands() {
        use multi_cursor::{ColourTarget, CursorColour, Function as F, Shape, Target as T};
        assert_eq!(
            decode_all_splits(b"\x1b[> q\x1b[>1;2:1:2:3;0;4;4:1:1:2:2:9;7:1 q\x1b[>29:5 q"),
            vec![
                Ev::MultiCursor {
                    function: F::QuerySupport,
                    targets: vec![],
                    params: vec![],
                },
                Ev::MultiCursor {
                    function: F::Place(Some(Shape::Block)),
                    targets: vec![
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
                    params: ps(&[
                        &[1],
                        &[2, 1, 2, 3],
                        &[0],
                        &[4],
                        &[4, 1, 1, 2, 2, 9],
                        &[7, 1]
                    ]),
                },
                Ev::MultiCursor {
                    function: F::Place(Some(Shape::FollowMain)),
                    targets: vec![],
                    params: ps(&[&[29, 5]]),
                },
            ]
        );
        assert_eq!(
            decode_all_splits(
                b"\x1b[>0;2:1:1 q\x1b[>30;2:1:2:3 q\x1b[>40;1 q\x1b[>100 q\x1b[>101;4 q"
            ),
            vec![
                Ev::MultiCursor {
                    function: F::Place(None),
                    targets: vec![T::Point { row: 1, column: 1 }],
                    params: ps(&[&[0], &[2, 1, 1]]),
                },
                Ev::MultiCursor {
                    function: F::SetColour {
                        target: ColourTarget::Text,
                        colour: CursorColour::Rgb(1, 2, 3),
                    },
                    targets: vec![],
                    params: ps(&[&[30], &[2, 1, 2, 3]]),
                },
                Ev::MultiCursor {
                    function: F::SetColour {
                        target: ColourTarget::Cursor,
                        colour: CursorColour::Special,
                    },
                    targets: vec![],
                    params: ps(&[&[40], &[1]]),
                },
                Ev::MultiCursor {
                    function: F::QueryCursors,
                    targets: vec![],
                    params: ps(&[&[100]]),
                },
                Ev::MultiCursor {
                    // 問い合わせの後の欄は座標として読まない
                    function: F::QueryColours,
                    targets: vec![],
                    params: ps(&[&[101], &[4]]),
                },
            ]
        );
        // 知らない値・読めない色・印の無いもの（DECSCUSR）・中間バイトが 2 つ
        assert_eq!(
            decode_all_splits(b"\x1b[>7 q\x1b[>40;5:300 q\x1b[>30 q\x1b[2 q\x1b[>! q"),
            vec![
                raw_csi(&[&[7]], b" ", Some(b'>'), b'q'),
                raw_csi(&[&[40], &[5, 300]], b" ", Some(b'>'), b'q'),
                raw_csi(&[&[30]], b" ", Some(b'>'), b'q'),
                Ev::CursorStyle {
                    appearance: Some(Appearance {
                        shape: cursor::Shape::Block,
                        blinking: false,
                    }),
                    params: ps(&[&[2]]),
                },
                raw_csi(&[], b"! ", Some(b'>'), b'q'),
            ]
        );
    }

    fn term(rows: usize, cols: usize) -> Terminal {
        Terminal::new(rows, cols)
    }

    fn w(t: &mut Terminal, s: &str) {
        t.write(s.as_bytes());
    }

    fn out(t: &mut Terminal) -> String {
        String::from_utf8(t.take_output()).unwrap()
    }

    #[test]
    fn list_replies_follow_the_reply_budget() {
        let mut t = term(50, 200);
        let fill = "\x1b[>1;4 q";
        w(&mut t, fill);
        let query = "\x1b[>100 q".repeat(4096);
        w(&mut t, &query);
        let o = t.take_output();
        let input = fill.len() + query.len();
        assert!(
            o.len() <= REPLY_BUDGET_PER_BYTE * input + MAX_REPLY_BUDGET,
            "{}",
            o.len()
        );
        // 返事は丸ごと入るか、入らないか
        assert!(o.ends_with(b" q"));
        // 短い返事は、それでも入る
        w(&mut t, "\x1b[>101 q");
        assert_eq!(out(&mut t), "\x1b[>101;30:0;40:0 q");
    }
}
