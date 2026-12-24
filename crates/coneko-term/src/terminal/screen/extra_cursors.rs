//! 追加のカーソル（kitty の multiple cursors protocol）。
//! <https://sw.kovidgoyal.net/kitty/multiple-cursors-protocol/>
//!
//! 主のカーソル（`Buffer` のカーソル）とは別に、画面のセルごとに形を持つ。位置は画面の上の
//! 位置で、スクロールでは動かない（仕様どおり）。主画面と代替画面で 1 つの集まりを共有し、
//! 切り替えで空になる。色の組は、追加のカーソルすべてで 1 つ。

use super::Screen;
use std::collections::BTreeMap;
use std::ops::Range;

/// 追加のカーソルの数の上限。超える分は置かない。
pub const MAX_EXTRA_CURSORS: usize = 1024;

/// 追加のカーソルの形。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExtraCursorShape {
    /// ブロック。
    Block,
    /// 縦棒。
    Bar,
    /// 下線。
    Underline,
    /// 主のカーソルの形に従う。
    Follow,
}

/// 追加のカーソルの色（カーソルの色か、カーソルの下の字の色）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExtraCursorColor {
    /// 主のカーソルと同じ。
    #[default]
    Unset,
    /// 反転（カーソルの色がセルの前景色、字の色がセルの背景色になる）。
    Special,
    /// sRGB。
    Rgb(u8, u8, u8),
    /// パレットの番号。
    Indexed(u8),
}

/// 追加のカーソルの集まりと、その色の組。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtraCursors {
    /// `(y, x)`（0 始まり）から形へ。
    cells: BTreeMap<(usize, usize), ExtraCursorShape>,
    /// カーソルの下の字の色（`CSI > 30 ; ... q`）。
    pub text_color: ExtraCursorColor,
    /// カーソルの色（`CSI > 40 ; ... q`）。
    pub cursor_color: ExtraCursorColor,
}

impl ExtraCursors {
    /// 追加のカーソルを `(x, y, 形)` で、上の行から左の列の順に返す。
    pub fn iter(&self) -> impl Iterator<Item = (usize, usize, ExtraCursorShape)> + '_ {
        self.cells.iter().map(|(&(y, x), &s)| (x, y, s))
    }

    /// 追加のカーソルの数。
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// 追加のカーソルが 1 つも無いか。
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// `(x, y)` に形 `shape` のカーソルを置く。`None` なら消す。
    /// 数が [`MAX_EXTRA_CURSORS`] に達していれば、新しい位置には置かない（置いてある位置の形は変える）。
    pub fn set(&mut self, x: usize, y: usize, shape: Option<ExtraCursorShape>) {
        match shape {
            Some(s) => {
                if let Some(old) = self.cells.get_mut(&(y, x)) {
                    *old = s;
                } else if self.cells.len() < MAX_EXTRA_CURSORS {
                    self.cells.insert((y, x), s);
                }
            }
            None => {
                self.cells.remove(&(y, x));
            }
        }
    }

    /// 数が [`MAX_EXTRA_CURSORS`] に達しているか。
    pub fn is_full(&self) -> bool {
        self.cells.len() >= MAX_EXTRA_CURSORS
    }

    /// 行 `rows`・列 `cols` の四角の中のセルに [`ExtraCursors::set`] をするのと同じ。四角の中のセルを回るのは、
    /// カーソルの数が上限に達するまで。達したら、残りのセルを回らずに、置いてあるカーソルの形だけ変える。
    fn set_in(&mut self, rows: Range<usize>, cols: Range<usize>, shape: Option<ExtraCursorShape>) {
        let Some(shape) = shape else {
            self.cells
                .retain(|(y, x), _| !(rows.contains(y) && cols.contains(x)));
            return;
        };
        'fill: for y in rows.clone() {
            for x in cols.clone() {
                if self.is_full() {
                    break 'fill;
                }
                self.set(x, y, Some(shape));
            }
        }
        for ((y, x), s) in &mut self.cells {
            if rows.contains(y) && cols.contains(x) {
                *s = shape;
            }
        }
    }

    /// 追加のカーソルをすべて消す。色の組は変えない。
    pub fn clear(&mut self) {
        self.cells.clear();
    }

    /// `rows` 行 `cols` 列の画面からはみ出したカーソルを消す。
    pub(crate) fn retain_within(&mut self, rows: usize, cols: usize) {
        self.cells.retain(|&(y, x), _| y < rows && x < cols);
    }
}

impl Screen {
    /// 行 `rows`・列 `cols`（0 始まり）の四角のうち、画面と重なる範囲のセルに、追加のカーソルを形 `shape` で置く。
    /// `None` なら消す。数が上限に達したら、残りのセルには置かず、置いてあるカーソルの形だけ変える。
    pub(crate) fn set_extra_cursors_in(
        &mut self,
        rows: Range<usize>,
        cols: Range<usize>,
        shape: Option<ExtraCursorShape>,
    ) {
        let rows = rows.start..rows.end.min(self.rows());
        let cols = cols.start..cols.end.min(self.cols());
        if rows.is_empty() || cols.is_empty() {
            return;
        }
        // 回るセルは、置ける残りの数か、四角のセルの数まで。そのあと、置いてあるカーソルを全部見る。
        let area = rows.len().saturating_mul(cols.len());
        let len = self.extra_cursors.len();
        let room = MAX_EXTRA_CURSORS.saturating_sub(len);
        self.charge(2 * area.min(room + len + 1) + len);
        self.extra_cursors.set_in(rows, cols, shape);
    }

    /// 追加のカーソルを全部読むために借りる（一覧の返事）。その数を仕事量に数える。
    pub(crate) fn list_extra_cursors(&mut self) -> &ExtraCursors {
        self.charge(self.extra_cursors.len());
        &self.extra_cursors
    }
}
