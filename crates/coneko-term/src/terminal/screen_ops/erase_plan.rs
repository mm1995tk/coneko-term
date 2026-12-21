//! 行と画面の消去（EL・ED）の対象範囲と操作の順序を決める計算と、画面への反映。
//!
//! 何を消すかを決める計算（[`in_line`]・[`in_page`]）は、カーソルの位置と画面の大きさだけを見る
//! 純粋な関数で、画面も端末の状態も借りない。省略引数や未知の値の解釈はコーデックで済んでいる。
//! 画面への反映（[`apply`]）は、決まった計画の通りに画面を変えるだけで、範囲は決めない。
//! 消す仕事量（カーソル・背景色・画像配置・追加カーソル）は、計画の中身から決まる。

use crate::screen::Screen;
use coneko_term_codec::command::screen::erase::{InLine, InPage};

/// 1 行の中で消す桁の範囲 `x0..x1`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::terminal) struct Span {
    pub y: usize,
    pub x0: usize,
    pub x1: usize,
}

/// 消す内容と、その順序。上から順に行う。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::terminal) struct Plan {
    /// 先に、画面の内容（字と画像）をスクロールバックへ移す（kitty の `CSI 22 J`）。
    pub to_scrollback: bool,
    /// 画面に見えている画像の配置を消す。
    pub clear_placements: bool,
    /// 追加カーソルを消す。
    pub clear_extra_cursors: bool,
    /// スクロールバックを消す（`CSI 3 J`）。
    pub clear_scrollback: bool,
    /// カーソルの行より上の、行全体を消す行 `0..rows_before`。
    pub rows_before: usize,
    /// カーソルの行の中で消す範囲。
    pub span: Option<Span>,
    /// カーソルの行より下の、行全体を消す行 `rows_after..rows`（空なら `rows_after == rows`）。
    pub rows_after: usize,
    /// 画面の行数。
    pub rows: usize,
    /// 画面の桁数。
    pub cols: usize,
}

/// カーソルの位置（0 始まり）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::terminal) struct Cursor {
    pub x: usize,
    pub y: usize,
}

/// 画面の大きさ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::terminal) struct Size {
    pub rows: usize,
    pub cols: usize,
}

fn nothing(size: Size) -> Plan {
    Plan {
        rows: size.rows,
        cols: size.cols,
        rows_after: size.rows,
        ..Plan::default()
    }
}

/// EL の計画。カーソルの位置を含む範囲を消す。
pub(in crate::terminal) fn in_line(range: InLine, at: Cursor, size: Size) -> Plan {
    let (x0, x1) = match range {
        InLine::ToEnd => (at.x, size.cols),
        InLine::FromStart => (0, at.x + 1),
        InLine::All => (0, size.cols),
        InLine::Other(_) => return nothing(size),
    };
    Plan {
        span: Some(Span { y: at.y, x0, x1 }),
        ..nothing(size)
    }
}

/// ED の計画。
pub(in crate::terminal) fn in_page(range: InPage, at: Cursor, size: Size) -> Plan {
    let base = nothing(size);
    match range {
        InPage::ToEnd => Plan {
            span: Some(Span {
                y: at.y,
                x0: at.x,
                x1: size.cols,
            }),
            rows_after: at.y + 1,
            ..base
        },
        InPage::FromStart => Plan {
            rows_before: at.y,
            span: Some(Span {
                y: at.y,
                x0: 0,
                x1: at.x + 1,
            }),
            ..base
        },
        InPage::All | InPage::ScrollbackThenAll => Plan {
            to_scrollback: range == InPage::ScrollbackThenAll,
            clear_placements: true,
            clear_extra_cursors: true,
            rows_before: size.rows,
            ..base
        },
        InPage::SavedLines => Plan {
            clear_extra_cursors: true,
            clear_scrollback: true,
            ..base
        },
        InPage::Other(_) => base,
    }
}

/// 計画のうち、画面だけで済む操作を順に行う。追加カーソルは端末が持つので、呼ぶ側が
/// `plan.clear_extra_cursors` を見て消す（消す数を仕事量に数えるため）。
/// `to_scrollback` を先に、`clear_placements` はその後に行う（画像もスクロールバックへ移るため）。
pub(in crate::terminal) fn apply(plan: &Plan, screen: &mut Screen) {
    if plan.to_scrollback {
        screen.move_to_scrollback();
    }
    if plan.clear_placements {
        screen.clear_visible_placements();
    }
    if plan.clear_scrollback {
        screen.clear_scrollback();
    }
    for y in 0..plan.rows_before {
        screen.erase_cells(y, 0, plan.cols);
    }
    if let Some(s) = plan.span {
        screen.erase_cells(s.y, s.x0, s.x1);
    }
    for y in plan.rows_after..plan.rows {
        screen.erase_cells(y, 0, plan.cols);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size { rows: 5, cols: 10 };
    const AT: Cursor = Cursor { x: 3, y: 2 };

    fn span(y: usize, x0: usize, x1: usize) -> Option<Span> {
        Some(Span { y, x0, x1 })
    }

    #[test]
    fn line_ranges_include_the_cursor_cell() {
        assert_eq!(in_line(InLine::ToEnd, AT, SIZE).span, span(2, 3, 10));
        assert_eq!(in_line(InLine::FromStart, AT, SIZE).span, span(2, 0, 4));
        assert_eq!(in_line(InLine::All, AT, SIZE).span, span(2, 0, 10));
    }

    #[test]
    fn line_erase_touches_only_the_line() {
        let p = in_line(InLine::All, AT, SIZE);
        assert_eq!((p.rows_before, p.rows_after), (0, SIZE.rows));
        assert!(!p.clear_placements && !p.clear_extra_cursors && !p.clear_scrollback);
    }

    #[test]
    fn unknown_values_plan_nothing() {
        assert_eq!(in_line(InLine::Other(3), AT, SIZE), nothing(SIZE));
        assert_eq!(in_page(InPage::Other(9), AT, SIZE), nothing(SIZE));
    }

    #[test]
    fn page_to_end_and_from_start_split_at_the_cursor_row() {
        let p = in_page(InPage::ToEnd, AT, SIZE);
        assert_eq!(
            (p.rows_before, p.span, p.rows_after),
            (0, span(2, 3, 10), 3)
        );
        let p = in_page(InPage::FromStart, AT, SIZE);
        assert_eq!(
            (p.rows_before, p.span, p.rows_after),
            (2, span(2, 0, 4), SIZE.rows)
        );
    }

    #[test]
    fn page_to_end_on_the_last_row_has_no_rows_after() {
        let p = in_page(InPage::ToEnd, Cursor { x: 0, y: 4 }, SIZE);
        assert_eq!(p.rows_after, 5);
    }

    #[test]
    fn whole_page_clears_images_and_cursors_and_22_moves_history_first() {
        let p = in_page(InPage::All, AT, SIZE);
        assert!(p.clear_placements && p.clear_extra_cursors);
        assert!(!p.to_scrollback && !p.clear_scrollback);
        assert_eq!((p.rows_before, p.span), (5, None));
        let p = in_page(InPage::ScrollbackThenAll, AT, SIZE);
        assert!(p.to_scrollback && p.clear_placements && p.clear_extra_cursors);
    }

    #[test]
    fn saved_lines_clears_only_history_and_cursors() {
        let p = in_page(InPage::SavedLines, AT, SIZE);
        assert!(p.clear_scrollback && p.clear_extra_cursors);
        assert!(!p.clear_placements && !p.to_scrollback);
        assert_eq!((p.rows_before, p.span, p.rows_after), (0, None, SIZE.rows));
    }
}
