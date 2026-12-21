//! カーソルの移動先を決める計算と、画面への反映。
//!
//! 移動先を決める計算（[`destination`]・[`backspace_destination`]・[`restrict_to_region`]）は、
//! 画面の大きさ・スクロール範囲・原点モード・今のカーソルの位置だけを見る純粋な関数で、画面も端末の
//! 状態も借りない。文字セットなど、位置と関係のない状態は見ない。画面への反映（[`apply`]）は、
//! 決まった移動先を画面に書くだけで、移動先は決めない。
//! 折り返し待ちは、移動先へ動かすと必ず解ける（[`Screen::set_cursor`]・[`Screen::carriage_return`]）。

use crate::screen::Screen;
use coneko_term_codec::command::screen::cursor::Motion;

/// 移動先の計算が読む画面の情報とモード。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::terminal) struct Limits {
    pub rows: usize,
    /// スクロール範囲の上端の行（0 始まり）。
    pub top: usize,
    /// スクロール範囲の下端の行（0 始まり）。
    pub bottom: usize,
    /// 原点モード（6）。
    pub origin: bool,
}

impl Limits {
    pub(in crate::terminal) fn of(screen: &Screen, origin: bool) -> Self {
        let (top, bottom) = screen.scroll_region();
        Self {
            rows: screen.rows(),
            top,
            bottom,
            origin,
        }
    }

    /// 1 から数えた行の指定を、画面の行（0 始まり）にする。原点モードでは範囲の中に収める。
    pub(in crate::terminal) fn row_from_param(&self, n: usize) -> usize {
        if self.origin {
            self.top.saturating_add(n - 1).min(self.bottom)
        } else {
            n - 1
        }
    }
}

/// カーソルの位置（0 始まり）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::terminal) struct Pos {
    pub x: usize,
    pub y: usize,
}

/// 決まった移動先。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::terminal) struct Dest {
    pub pos: Pos,
    /// 先頭の桁へも動かす（CNL・CPL）。
    pub to_line_start: bool,
}

/// `n` 行上へ。範囲の中にいれば範囲の上端で、範囲より上にいれば画面の上端で止まる。
fn up(y: usize, n: usize, limits: Limits) -> usize {
    let limit = if y >= limits.top { limits.top } else { 0 };
    y.saturating_sub(n).max(limit)
}

/// `n` 行下へ。範囲の中にいれば範囲の下端で、範囲より下にいれば画面の下端で止まる。
fn down(y: usize, n: usize, limits: Limits) -> usize {
    let limit = if y <= limits.bottom {
        limits.bottom
    } else {
        limits.rows - 1
    };
    y.saturating_add(n).min(limit)
}

/// 移動の命令の移動先。タブ位置が要る CHT・CBT は、ここでは決められないので `None`。
/// 右端・下端を越える分は、画面が収める（[`Screen::set_cursor`]）。
pub(in crate::terminal) fn destination(motion: Motion, from: Pos, limits: Limits) -> Option<Dest> {
    // 数と位置は 1 以上（コーデックが省略値を当てている）
    let count = |n: u32| n as usize;
    let at = |x: usize, y: usize| Dest {
        pos: Pos { x, y },
        to_line_start: false,
    };
    Some(match motion {
        Motion::Up(n) => at(from.x, up(from.y, count(n), limits)),
        Motion::Down(n) => at(from.x, down(from.y, count(n), limits)),
        Motion::Forward(n) => at(from.x.saturating_add(count(n)), from.y),
        Motion::Backward(n) => at(from.x.saturating_sub(count(n)), from.y),
        Motion::NextLine(n) => Dest {
            to_line_start: true,
            ..at(from.x, down(from.y, count(n), limits))
        },
        Motion::PrecedingLine(n) => Dest {
            to_line_start: true,
            ..at(from.x, up(from.y, count(n), limits))
        },
        Motion::Column(n) => at(count(n) - 1, from.y),
        Motion::Row(n) => at(from.x, limits.row_from_param(count(n))),
        Motion::Position { row, column } => {
            at(count(column) - 1, limits.row_from_param(count(row)))
        }
        Motion::ForwardTab(_) | Motion::BackwardTab(_) => return None,
    })
}

/// 位置を画面に反映する。折り返し待ちは解ける。
pub(in crate::terminal) fn apply(screen: &mut Screen, dest: Dest) {
    screen.set_cursor(dest.pos.x, dest.pos.y);
    if dest.to_line_start {
        screen.carriage_return();
    }
}

/// BS の移動先。逆方向の折り返し（45）では、前の行から折り返された行の行頭から、前の行の末尾へ
/// 戻る。`prev_row_wrapped` は 1 行上が折り返された行か。そうでなければ 1 つ左（左端で止まる）。
pub(in crate::terminal) fn backspace_destination(
    from: Pos,
    cols: usize,
    top: usize,
    reverse_wraparound: bool,
    prev_row_wrapped: impl FnOnce() -> bool,
) -> Pos {
    if reverse_wraparound && from.x == 0 && from.y > top && prev_row_wrapped() {
        Pos {
            x: cols - 1,
            y: from.y - 1,
        }
    } else {
        Pos {
            x: from.x.saturating_sub(1),
            y: from.y,
        }
    }
}

/// DECRC のあと、原点モードでは、カーソルはスクロール範囲の外に出ない（xterm.js の `_restrictCursor`）。
pub(in crate::terminal) fn restrict_to_region(y: usize, limits: Limits) -> usize {
    if limits.origin {
        y.clamp(limits.top, limits.bottom)
    } else {
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        rows: 10,
        top: 2,
        bottom: 6,
        origin: false,
    };
    const AT: fn(usize, usize) -> Pos = |x, y| Pos { x, y };

    fn to(motion: Motion, from: Pos, limits: Limits) -> Option<(usize, usize, bool)> {
        destination(motion, from, limits).map(|d| (d.pos.x, d.pos.y, d.to_line_start))
    }

    #[test]
    fn up_stops_at_region_top_inside_and_screen_top_above() {
        assert_eq!(to(Motion::Up(9), AT(3, 4), LIMITS), Some((3, 2, false)));
        assert_eq!(to(Motion::Up(9), AT(3, 1), LIMITS), Some((3, 0, false)));
    }

    #[test]
    fn down_stops_at_region_bottom_inside_and_screen_bottom_below() {
        assert_eq!(to(Motion::Down(9), AT(3, 4), LIMITS), Some((3, 6, false)));
        assert_eq!(to(Motion::Down(9), AT(3, 8), LIMITS), Some((3, 9, false)));
    }

    #[test]
    fn next_and_preceding_line_go_to_line_start() {
        assert_eq!(
            to(Motion::NextLine(1), AT(3, 4), LIMITS),
            Some((3, 5, true))
        );
        assert_eq!(
            to(Motion::PrecedingLine(1), AT(3, 4), LIMITS),
            Some((3, 3, true))
        );
    }

    #[test]
    fn horizontal_moves_do_not_look_at_the_region() {
        assert_eq!(
            to(Motion::Backward(9), AT(3, 4), LIMITS),
            Some((0, 4, false))
        );
        assert_eq!(
            to(Motion::Forward(2), AT(3, 4), LIMITS),
            Some((5, 4, false))
        );
        assert_eq!(to(Motion::Column(7), AT(3, 4), LIMITS), Some((6, 4, false)));
    }

    #[test]
    fn origin_mode_keeps_row_positions_in_the_region() {
        let origin = Limits {
            origin: true,
            ..LIMITS
        };
        assert_eq!(to(Motion::Row(1), AT(3, 4), origin), Some((3, 2, false)));
        assert_eq!(to(Motion::Row(99), AT(3, 4), origin), Some((3, 6, false)));
        assert_eq!(
            to(Motion::Position { row: 2, column: 4 }, AT(0, 0), origin),
            Some((3, 3, false))
        );
        assert_eq!(to(Motion::Row(99), AT(3, 4), LIMITS), Some((3, 98, false)));
    }

    #[test]
    fn tabs_are_left_to_the_screen() {
        assert_eq!(to(Motion::ForwardTab(1), AT(0, 0), LIMITS), None);
        assert_eq!(to(Motion::BackwardTab(1), AT(0, 0), LIMITS), None);
    }

    #[test]
    fn backspace_wraps_back_only_from_a_wrapped_row_below_the_top() {
        let b = |from, rw, wrapped| backspace_destination(from, 80, 2, rw, || wrapped);
        assert_eq!(b(AT(0, 5), true, true), AT(79, 4));
        assert_eq!(b(AT(0, 5), true, false), AT(0, 5));
        assert_eq!(b(AT(0, 5), false, true), AT(0, 5));
        assert_eq!(b(AT(0, 2), true, true), AT(0, 2));
        assert_eq!(b(AT(5, 5), true, true), AT(4, 5));
    }

    #[test]
    fn restore_clamps_into_the_region_only_in_origin_mode() {
        let origin = Limits {
            origin: true,
            ..LIMITS
        };
        assert_eq!(restrict_to_region(9, origin), 6);
        assert_eq!(restrict_to_region(0, origin), 2);
        assert_eq!(restrict_to_region(9, LIMITS), 9);
    }
}
