//! kitty の multiple cursors protocol（`CSI > ... SP q`）。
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
//! 命令の読み分けと返答のバイト列はコーデック（`coneko_term_codec::multi_cursor`）が受け持つ。ここは
//! カーソルを画面のどこに置くかを決め、置いたカーソルと色を持つ。

use super::State;
use crate::screen::{ExtraCursorColor, ExtraCursorShape};
use crate::work;
use coneko_term_codec::multi_cursor::{
    self, Capability, ColourTarget, CursorColour, Function, Shape, Target,
};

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

impl State {
    /// `CSI > ... SP q`。
    pub(super) fn multi_cursor(&mut self, command: multi_cursor::Command<'_>) {
        // `csi_dispatch` で数えていたのと同じ量
        self.charge(work::DISPATCH);
        let mut out = Vec::new();
        match command.function {
            Function::QuerySupport => multi_cursor::write_support(&mut out, &SUPPORTED),
            Function::Place(s) => {
                let s = s.map(shape);
                for target in command.targets() {
                    self.set_extra_cursors(s, target);
                }
            }
            Function::SetColour { target, colour } => {
                let cursors = &mut self.screen.extra_cursors;
                match target {
                    ColourTarget::Text => cursors.text_color = color(colour),
                    ColourTarget::Cursor => cursors.cursor_color = color(colour),
                }
            }
            Function::QueryCursors => {
                self.charge(self.screen.extra_cursors.len());
                let cursors = self.screen.extra_cursors.iter();
                multi_cursor::write_cursors(
                    &mut out,
                    cursors.map(|(x, y, s)| (shape_of(s), y + 1, x + 1)),
                );
            }
            Function::QueryColours => {
                let c = &self.screen.extra_cursors;
                multi_cursor::write_colours(
                    &mut out,
                    colour_of(c.text_color),
                    colour_of(c.cursor_color),
                );
            }
        }
        if !out.is_empty() {
            self.reply_bytes(&out);
        }
    }

    /// 座標 1 つに形を当てる。
    fn set_extra_cursors(&mut self, shape: Option<ExtraCursorShape>, target: Target) {
        let (rows, cols) = (self.screen.rows(), self.screen.cols());
        match target {
            Target::MainCursor => {
                let c = self.screen.cursor();
                self.screen.extra_cursors.set(c.x, c.y, shape);
            }
            Target::Point { row, column } => {
                let (y, x) = (row as usize, column as usize);
                if (1..=rows).contains(&y) && (1..=cols).contains(&x) {
                    self.screen.extra_cursors.set(x - 1, y - 1, shape);
                }
            }
            Target::Rectangle {
                top,
                left,
                bottom,
                right,
            } => self.set_rect(
                shape,
                top as usize,
                left as usize,
                bottom as usize,
                right as usize,
            ),
            Target::Screen => self.set_rect(shape, 1, 1, rows, cols),
        }
    }

    /// 1 始まりの四角（端を含む）のうち、画面と重なる範囲に形を当てる。
    fn set_rect(
        &mut self,
        shape: Option<ExtraCursorShape>,
        top: usize,
        left: usize,
        bottom: usize,
        right: usize,
    ) {
        let (rows, cols) = (self.screen.rows(), self.screen.cols());
        let (top, left) = (top.max(1), left.max(1));
        let (bottom, right) = (bottom.min(rows), right.min(cols));
        if top > bottom || left > right {
            return;
        }
        // 四角の中のセルを回るのは、カーソルの数が上限に達するまで。そのあと、置いてあるカーソルを全部見る。
        let area = (bottom - top + 1).saturating_mul(right - left + 1);
        let len = self.screen.extra_cursors.len();
        let room = crate::screen::MAX_EXTRA_CURSORS.saturating_sub(len);
        self.charge(2 * area.min(room + len + 1) + len);
        let cursors = &mut self.screen.extra_cursors;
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
}
