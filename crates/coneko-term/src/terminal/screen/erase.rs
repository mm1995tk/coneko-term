//! 行と画面の消去（[`Screen::erase`]）: 何を消すか（[`Erase`]）から、消す範囲と操作の順序を決めて、その通りに消す。
//!
//! 何を消すかを決める計算（[`plan`]）は、カーソルの位置（と折り返し待ちか）と画面の大きさだけを見る純粋な関数で、画面を借りない。
//! 決まった計画（[`Plan`]）の通りに画面を変える所（`Screen::run`）は、範囲を決めない。
//! 消す仕事量（カーソル・背景色・画像配置・追加カーソル）は、計画の中身から決まる。
//!
//! 命令の書き方（ED・EL・ECH の値、省略値、定義に無い値）は知らない。定義に無い値は、呼ぶ側が何も消さない。

use super::{Cell, Released, Screen};
use crate::support::work;

/// 何を消すか。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Erase {
    /// カーソルの位置から行の終わりまで（カーソルの位置を含む。折り返し待ちなら、行に消すものは無い）。
    LineRight,
    /// 行の始めからカーソルの位置まで（カーソルの位置を含む）。
    LineLeft,
    /// カーソルの行全体。
    Line,
    /// カーソルの位置から画面の終わりまで（カーソルの行は [`Erase::LineRight`] と同じ）。
    Below,
    /// 画面の始めからカーソルの位置まで（カーソルの位置を含む）。
    Above,
    /// 画面全体。画面に見えている画像の配置と、追加のカーソルも消す。
    Page,
    /// 画面の内容（字と画像）をスクロールバックへ移してから、画面全体を消す（[`Erase::Page`] と同じ）。
    PageToScrollback,
    /// スクロールバックと、追加のカーソルを消す。画面は変えない。
    Scrollback,
    /// カーソルの位置から `n` 個のセル（カーソルも右のセルも動かさない）。
    Chars(usize),
}

/// 1 行の中で消す桁の範囲 `x0..x1`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    y: usize,
    x0: usize,
    x1: usize,
}

/// 消す内容と、その順序。上から順に行う。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Plan {
    /// 先に、画面の内容（字と画像）をスクロールバックへ移す。
    to_scrollback: bool,
    /// 画面に見えている画像の配置を消す。
    clear_placements: bool,
    /// 追加カーソルを消す。
    clear_extra_cursors: bool,
    /// スクロールバックを消す。
    clear_scrollback: bool,
    /// カーソルの行より上の、行全体を消す行 `0..rows_before`。
    rows_before: usize,
    /// カーソルの行の中で消す範囲。
    span: Option<Span>,
    /// カーソルの行より下の、行全体を消す行 `rows_after..rows`（空なら `rows_after == rows`）。
    rows_after: usize,
    /// 画面の行数。
    rows: usize,
    /// 画面の桁数。
    cols: usize,
}

/// カーソルの位置（0 始まり）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cursor {
    x: usize,
    y: usize,
    /// 行末まで書いて、次の字で折り返す状態。
    pending_wrap: bool,
}

impl Cursor {
    /// 次の字を書く桁。ここから右を消す。折り返し待ちなら最後の桁の右なので、行に消すものは無く、
    /// 書いたばかりの字が残る（xterm.js・kitty と同じ）。
    fn right_from(self, size: Size) -> usize {
        if self.pending_wrap {
            size.cols
        } else {
            self.x
        }
    }
}

/// 画面の大きさ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Size {
    rows: usize,
    cols: usize,
}

fn nothing(size: Size) -> Plan {
    Plan {
        rows: size.rows,
        cols: size.cols,
        rows_after: size.rows,
        ..Plan::default()
    }
}

/// カーソルの行の中の `x0..x1` だけを消す計画。
fn in_line(at: Cursor, x0: usize, x1: usize, size: Size) -> Plan {
    Plan {
        span: Some(Span { y: at.y, x0, x1 }),
        ..nothing(size)
    }
}

/// 消す計画。
fn plan(erase: Erase, at: Cursor, size: Size) -> Plan {
    let base = nothing(size);
    match erase {
        Erase::LineRight => in_line(at, at.right_from(size), size.cols, size),
        Erase::LineLeft => in_line(at, 0, at.x + 1, size),
        Erase::Line => in_line(at, 0, size.cols, size),
        Erase::Chars(n) => in_line(at, at.x, at.x.saturating_add(n), size),
        Erase::Below => Plan {
            span: Some(Span {
                y: at.y,
                x0: at.right_from(size),
                x1: size.cols,
            }),
            rows_after: at.y + 1,
            ..base
        },
        Erase::Above => Plan {
            rows_before: at.y,
            span: Some(Span {
                y: at.y,
                x0: 0,
                x1: at.x + 1,
            }),
            ..base
        },
        Erase::Page | Erase::PageToScrollback => Plan {
            to_scrollback: erase == Erase::PageToScrollback,
            clear_placements: true,
            clear_extra_cursors: true,
            rows_before: size.rows,
            ..base
        },
        Erase::Scrollback => Plan {
            clear_extra_cursors: true,
            clear_scrollback: true,
            ..base
        },
    }
}

impl Plan {
    /// 画面の全部のセルを消すか。
    fn covers_page(&self) -> bool {
        let first = match self.span {
            Some(s) if s.x0 == 0 && s.x1 >= self.cols && s.y == self.rows_before => s.y + 1,
            _ => self.rows_before,
        };
        first >= self.rows_after || first >= self.rows
    }
}

impl Screen {
    /// 消す。背景色は `pen` のものを使う。追加のカーソルを消すときは、消す数を仕事量に数える。
    /// スクロールバックを消す（ED 3）ときは、外した行を返す（解放は [`Screen::release_step`] で少しずつ）。
    /// `selective` なら、消去から守る印（[`super::AttrFlags::PROTECTED`]）の付いた字を残す。
    pub(crate) fn erase(&mut self, erase: Erase, selective: bool) -> Option<Released> {
        let c = self.cursor();
        let at = Cursor {
            x: c.x,
            y: c.y,
            pending_wrap: c.pending_wrap,
        };
        let size = Size {
            rows: self.rows(),
            cols: self.cols(),
        };
        self.run(&plan(erase, at, size), selective)
    }

    /// 計画の通りに消す。`to_scrollback` を先に、`clear_placements` はその後に行う（画像もスクロールバックへ
    /// 移るため）。
    fn run(&mut self, plan: &Plan, selective: bool) -> Option<Released> {
        let erase_cells = if selective {
            Screen::erase_unprotected
        } else {
            Screen::erase_cells
        };
        if plan.clear_extra_cursors {
            self.charge(work::cells(self.extra_cursors.len()));
            self.extra_cursors.clear();
        }
        if plan.to_scrollback {
            self.move_to_scrollback();
        }
        if plan.clear_placements {
            self.clear_visible_placements();
        }
        let released = if plan.clear_scrollback {
            self.take_scrollback()
        } else {
            None
        };
        if !selective && plan.covers_page() {
            self.record_wipe();
        }
        for y in 0..plan.rows_before {
            erase_cells(self, y, 0, plan.cols);
        }
        if let Some(s) = plan.span {
            erase_cells(self, s.y, s.x0, s.x1);
        }
        for y in plan.rows_after..plan.rows {
            erase_cells(self, y, 0, plan.cols);
        }
        released
    }

    /// 行 `y` の `x0..x1` のうち、守られていないセルの続く所ごとに [`Screen::erase_cells`] で消す。守られた字が
    /// 残った行は、行の一部を消したときと同じく、折り返しなどの印も残る。
    fn erase_unprotected(&mut self, y: usize, x0: usize, x1: usize) {
        let x1 = x1.min(self.cols());
        self.charge(work::cells(x1 - x0));
        let mut start = x0;
        while start < x1 {
            let cells = &self.row(y).cells()[start..x1];
            let end = start
                + cells
                    .iter()
                    .position(Cell::is_protected)
                    .unwrap_or(cells.len());
            self.erase_cells(y, start, end);
            start = end + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size { rows: 5, cols: 10 };
    const AT: Cursor = Cursor {
        x: 3,
        y: 2,
        pending_wrap: false,
    };

    fn span(y: usize, x0: usize, x1: usize) -> Option<Span> {
        Some(Span { y, x0, x1 })
    }

    #[test]
    fn line_ranges_include_the_cursor_cell() {
        assert_eq!(plan(Erase::LineRight, AT, SIZE).span, span(2, 3, 10));
        assert_eq!(plan(Erase::LineLeft, AT, SIZE).span, span(2, 0, 4));
        assert_eq!(plan(Erase::Line, AT, SIZE).span, span(2, 0, 10));
    }

    #[test]
    fn line_erase_touches_only_the_line() {
        let p = plan(Erase::Line, AT, SIZE);
        assert_eq!((p.rows_before, p.rows_after), (0, SIZE.rows));
        assert!(!p.clear_placements && !p.clear_extra_cursors && !p.clear_scrollback);
    }

    /// 字の数で消す範囲は、カーソルの位置から数え、あふれない（画面の端で切るのは行の側）。
    #[test]
    fn chars_start_at_the_cursor_and_touch_only_the_line() {
        let p = plan(Erase::Chars(4), AT, SIZE);
        assert_eq!(
            p,
            Plan {
                span: span(2, 3, 7),
                ..nothing(SIZE)
            }
        );
        assert_eq!(
            plan(Erase::Chars(usize::MAX), AT, SIZE).span,
            span(2, 3, usize::MAX)
        );
    }

    #[test]
    fn page_to_end_and_from_start_split_at_the_cursor_row() {
        let p = plan(Erase::Below, AT, SIZE);
        assert_eq!(
            (p.rows_before, p.span, p.rows_after),
            (0, span(2, 3, 10), 3)
        );
        let p = plan(Erase::Above, AT, SIZE);
        assert_eq!(
            (p.rows_before, p.span, p.rows_after),
            (2, span(2, 0, 4), SIZE.rows)
        );
    }

    #[test]
    fn only_a_plan_that_erases_every_cell_covers_the_page() {
        let home = Cursor { x: 0, y: 0, ..AT };
        let end = Cursor { x: 9, y: 4, ..AT };
        for (erase, at, covers) in [
            (Erase::Page, AT, true),
            (Erase::PageToScrollback, AT, true),
            (Erase::Below, home, true),
            (Erase::Below, Cursor { x: 1, ..home }, false),
            (Erase::Below, Cursor { y: 1, ..home }, false),
            (Erase::Above, end, true),
            (Erase::Above, Cursor { x: 8, ..end }, false),
            (Erase::Line, home, false),
            (Erase::Scrollback, AT, false),
        ] {
            assert_eq!(
                plan(erase, at, SIZE).covers_page(),
                covers,
                "{erase:?} {at:?}"
            );
        }
    }

    #[test]
    fn page_to_end_on_the_last_row_has_no_rows_after() {
        let at = Cursor { x: 0, y: 4, ..AT };
        assert_eq!(plan(Erase::Below, at, SIZE).rows_after, 5);
    }

    /// 折り返し待ちなら、右を消す範囲は最後の桁の右から（空）。ほかの範囲は、最後の桁にあるときと同じ。
    #[test]
    fn the_pending_wrap_moves_only_the_start_of_the_ranges_to_the_right() {
        let last = Cursor { x: 9, ..AT };
        let pending = Cursor {
            pending_wrap: true,
            ..last
        };
        assert_eq!(plan(Erase::LineRight, pending, SIZE).span, span(2, 10, 10));
        let below = plan(Erase::Below, pending, SIZE);
        assert_eq!((below.span, below.rows_after), (span(2, 10, 10), 3));
        for erase in [Erase::LineLeft, Erase::Line, Erase::Above, Erase::Chars(1)] {
            assert_eq!(plan(erase, pending, SIZE), plan(erase, last, SIZE));
        }
    }

    #[test]
    fn whole_page_clears_images_and_cursors_and_22_moves_history_first() {
        let p = plan(Erase::Page, AT, SIZE);
        assert!(p.clear_placements && p.clear_extra_cursors);
        assert!(!p.to_scrollback && !p.clear_scrollback);
        assert_eq!((p.rows_before, p.span), (5, None));
        let p = plan(Erase::PageToScrollback, AT, SIZE);
        assert!(p.to_scrollback && p.clear_placements && p.clear_extra_cursors);
    }

    #[test]
    fn saved_lines_clears_only_history_and_cursors() {
        let p = plan(Erase::Scrollback, AT, SIZE);
        assert!(p.clear_scrollback && p.clear_extra_cursors);
        assert!(!p.clear_placements && !p.to_scrollback);
        assert_eq!((p.rows_before, p.span, p.rows_after), (0, None, SIZE.rows));
    }
}
