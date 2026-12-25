//! カーソルの移動先の規則と、その移動（[`Screen::move_cursor`]・[`Screen::step_back`]・
//! [`Screen::restrict_cursor_to_region`]）。
//!
//! 移動先を決める計算（[`destination`]・[`backspace_destination`]・[`restrict_to_region`]）は、画面の大きさ・
//! スクロール範囲・原点モード・今のカーソルの位置だけを見る純粋な関数で、画面を借りない。メソッドは、決まった
//! 移動先を画面に書くだけ。タブ位置への移動は、タブ位置を持つ画面がする。
//! 折り返し待ちは、移動先へ動かすと解ける（[`Screen::set_cursor`]・[`Screen::carriage_return`]）。解けないのは、
//! 右端からは動かない、次のタブ位置への移動だけ（[`Screen::tab`]）。
//!
//! 命令の書き方（パラメーターの省略値・1 から数える位置）は知らない。数は 1 以上、位置は 0 から数えて受け取る。
//! CR・BS・カーソルの移動は熱い経路なので、どれも呼ぶ所に展開させる。

use super::Screen;

/// カーソルの移動。数は 1 以上、位置は 0 から数える。行の位置は、原点モードではスクロール範囲の上端から数える。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Motion {
    /// `n` 行上へ。範囲の中にいれば範囲の上端で、範囲より上にいれば画面の上端で止まる。
    Up(usize),
    /// `n` 行下へ。範囲の中にいれば範囲の下端で、範囲より下にいれば画面の下端で止まる。
    Down(usize),
    /// `n` 桁右へ。
    Forward(usize),
    /// `n` 桁左へ。左端で止まる。
    Backward(usize),
    /// `n` 行下へ動かして行頭へ。
    NextLine(usize),
    /// `n` 行上へ動かして行頭へ。
    PrecedingLine(usize),
    /// 同じ行の、その桁へ。
    Column(usize),
    /// 同じ桁の、その行へ。
    Row(usize),
    /// その行と桁へ。
    Position {
        /// 行。
        y: usize,
        /// 桁。
        x: usize,
    },
    /// 次のタブ位置へ、その回数（桁の数で止める）。
    ForwardTab(usize),
    /// 前のタブ位置へ、その回数（桁の数で止める）。
    BackwardTab(usize),
}

/// 移動先の計算が読む画面の情報とモード。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Limits {
    rows: usize,
    /// スクロール範囲の上端の行（0 始まり）。
    top: usize,
    /// スクロール範囲の下端の行（0 始まり）。
    bottom: usize,
    /// 原点モード（6）。
    origin: bool,
}

impl Limits {
    #[inline]
    fn of(screen: &Screen, origin: bool) -> Self {
        let (top, bottom) = screen.scroll_region();
        Self {
            rows: screen.rows(),
            top,
            bottom,
            origin,
        }
    }

    /// 行の位置（0 始まり）を、画面の行にする。原点モードでは範囲の中に収める。
    #[inline]
    fn row(&self, y: usize) -> usize {
        if self.origin {
            self.top.saturating_add(y).min(self.bottom)
        } else {
            y
        }
    }
}

/// カーソルの位置（0 始まり）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pos {
    x: usize,
    y: usize,
}

/// 決まった移動先。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Dest {
    pos: Pos,
    /// 先頭の桁へも動かす（NextLine・PrecedingLine）。
    to_line_start: bool,
}

/// `n` 行上へ。範囲の中にいれば範囲の上端で、範囲より上にいれば画面の上端で止まる。
#[inline]
fn up(y: usize, n: usize, limits: Limits) -> usize {
    let limit = if y >= limits.top { limits.top } else { 0 };
    y.saturating_sub(n).max(limit)
}

/// `n` 行下へ。範囲の中にいれば範囲の下端で、範囲より下にいれば画面の下端で止まる。
#[inline]
fn down(y: usize, n: usize, limits: Limits) -> usize {
    let limit = if y <= limits.bottom {
        limits.bottom
    } else {
        limits.rows - 1
    };
    y.saturating_add(n).min(limit)
}

/// 移動の移動先。タブ位置が要る移動は、ここでは決められないので `None`。
/// 右端・下端を越える分は、画面が収める（[`Screen::set_cursor`]）。
#[inline]
fn destination(motion: Motion, from: Pos, limits: Limits) -> Option<Dest> {
    let at = |x: usize, y: usize| Dest {
        pos: Pos { x, y },
        to_line_start: false,
    };
    Some(match motion {
        Motion::Up(n) => at(from.x, up(from.y, n, limits)),
        Motion::Down(n) => at(from.x, down(from.y, n, limits)),
        Motion::Forward(n) => at(from.x.saturating_add(n), from.y),
        Motion::Backward(n) => at(from.x.saturating_sub(n), from.y),
        Motion::NextLine(n) => Dest {
            to_line_start: true,
            ..at(from.x, down(from.y, n, limits))
        },
        Motion::PrecedingLine(n) => Dest {
            to_line_start: true,
            ..at(from.x, up(from.y, n, limits))
        },
        Motion::Column(x) => at(x, from.y),
        Motion::Row(y) => at(from.x, limits.row(y)),
        Motion::Position { y, x } => at(x, limits.row(y)),
        Motion::ForwardTab(_) | Motion::BackwardTab(_) => return None,
    })
}

/// BS の移動先。逆方向の折り返し（45）では、前の行から折り返された行の行頭から、前の行の末尾へ
/// 戻る。`prev_row_wrapped` は 1 行上が折り返された行か。そうでなければ 1 つ左（左端で止まる）。
#[inline]
fn backspace_destination(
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
#[inline]
fn restrict_to_region(y: usize, limits: Limits) -> usize {
    if limits.origin {
        y.clamp(limits.top, limits.bottom)
    } else {
        y
    }
}

impl Screen {
    /// カーソルを動かす。`origin` は原点モード（行の位置をスクロール範囲の上端から数え、範囲の中に収める）。
    /// 折り返し待ちは解ける（次のタブ位置への移動だけは、解かない）。
    #[inline]
    pub(crate) fn move_cursor(&mut self, motion: Motion, origin: bool) {
        let c = self.cursor();
        let from = Pos { x: c.x, y: c.y };
        if let Some(dest) = destination(motion, from, Limits::of(self, origin)) {
            self.set_cursor(dest.pos.x, dest.pos.y);
            if dest.to_line_start {
                self.carriage_return();
            }
            return;
        }
        // タブ位置への移動は、タブ位置を見ながら 1 つずつ進める
        match motion {
            Motion::ForwardTab(n) => {
                for _ in 0..n.min(self.cols()) {
                    self.tab();
                }
            }
            Motion::BackwardTab(n) => {
                for _ in 0..n.min(self.cols()) {
                    self.back_tab();
                }
            }
            _ => {}
        }
    }

    /// BS。1 つ左へ（左端で止まる）。`reverse_wraparound`（45）では、前の行から折り返された行の行頭から、
    /// 前の行の末尾へ戻る（スクロール範囲の上端より上へは戻らない）。折り返し待ちは解ける。
    #[inline]
    pub(crate) fn step_back(&mut self, reverse_wraparound: bool) {
        let c = self.cursor();
        let to = backspace_destination(
            Pos { x: c.x, y: c.y },
            self.cols(),
            self.scroll_region().0,
            reverse_wraparound,
            || self.row(c.y - 1).is_wrapped(),
        );
        self.set_cursor(to.x, to.y);
    }

    /// DECRC のあとに呼ぶ。`origin`（原点モード）では、カーソルの行をスクロール範囲に収め、折り返し待ちを解く。
    /// 原点モードでなければ何もしない。
    #[inline]
    pub(crate) fn restrict_cursor_to_region(&mut self, origin: bool) {
        if origin {
            let c = self.cursor();
            let y = restrict_to_region(c.y, Limits::of(self, origin));
            self.set_cursor(c.x, y);
        }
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
        assert_eq!(to(Motion::Column(6), AT(3, 4), LIMITS), Some((6, 4, false)));
    }

    #[test]
    fn origin_mode_keeps_row_positions_in_the_region() {
        let origin = Limits {
            origin: true,
            ..LIMITS
        };
        assert_eq!(to(Motion::Row(0), AT(3, 4), origin), Some((3, 2, false)));
        assert_eq!(to(Motion::Row(98), AT(3, 4), origin), Some((3, 6, false)));
        assert_eq!(
            to(Motion::Position { y: 1, x: 3 }, AT(0, 0), origin),
            Some((3, 3, false))
        );
        assert_eq!(to(Motion::Row(98), AT(3, 4), LIMITS), Some((3, 98, false)));
    }

    /// 原点モードで、どれだけ大きな行の位置も範囲の下端に収まる（足し算があふれない）。
    #[test]
    fn origin_mode_huge_row_stays_in_region() {
        let origin = Limits {
            origin: true,
            ..LIMITS
        };
        assert_eq!(origin.row(usize::MAX), 6);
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
