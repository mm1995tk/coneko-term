//! 行送り（IND）を何回もする手続きを、仕事量が画面の大きさまでの歩みに区切って進める
//! （画像の配置の後の行送りなど、回数が大きくなりうるもの）。結果は IND を同じ回数したのと同じ。
//!
//! 1 歩ごとの送りは [`super::scroll`] の [`Buffer::scroll_up`] を使い、送り切った空の行は
//! スクロールバックの空の行の並び（[`super::gaps`]）として数える。

use super::{Attrs, Buffer, Cell, Line};
use crate::support::work;

/// `index` を何回もする手続きの残り（[`Buffer::feed_start`]・[`Buffer::feed_step`]）。
#[derive(Clone, Debug)]
pub(crate) struct Feed {
    /// あと何回 `index` をするか。
    pub left: usize,
    /// 今の画面の形（`shape`）のまま続けて送った行数。
    real: usize,
    shape: FeedShape,
    /// 代替画面で始めたか（[`crate::screen::Screen`] が見る）。
    pub alt: bool,
}

impl Feed {
    /// 終わったか。
    pub fn is_done(&self) -> bool {
        self.left == 0
    }

    /// 続けて送った行数を 0 から数え直す（別の画面に移ったとき）。
    pub fn restart(&mut self) {
        self.real = 0;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FeedShape {
    rows: usize,
    cols: usize,
    top: usize,
    bottom: usize,
    max_scrollback: usize,
}

impl Buffer {
    /// `index` を `n` 回する手続きを始める。スクロールしない所（カーソルを下げる所）だけをして、
    /// 残り（[`Feed`]）を返す。残りは [`Buffer::feed_step`] で 1 歩ずつ進める。
    pub fn feed_start(&mut self, n: usize) -> Feed {
        let mut feed = Feed {
            left: n,
            real: 0,
            shape: self.feed_shape(),
            alt: false,
        };
        if n > 0 {
            self.cursor.pending_wrap = false;
            self.feed_cursor(&mut feed);
        }
        feed
    }

    /// [`Feed`] を 1 歩進める。カーソルが範囲の下端に無ければカーソルを下げ、下端にあれば範囲の高さ
    /// までの行数を送る。スクロールバックに残す範囲が送り切って全部空の行になったら、そこからは
    /// 空の行を作らず、スクロールバックの末尾の並びとして数える（1 歩の仕事は画面の大きさまで）。
    /// 結果は、`index` を同じ回数したのと同じ。
    pub fn feed_step(&mut self, feed: &mut Feed, pen: &Attrs) {
        if feed.left == 0 {
            return;
        }
        self.cursor.pending_wrap = false;
        let shape = self.feed_shape();
        if shape != feed.shape {
            feed.shape = shape;
            feed.real = 0;
        }
        if self.cursor.y != self.scroll_bottom {
            self.feed_cursor(feed);
            self.charge(1);
            return;
        }
        let (top, bottom) = (self.scroll_top, self.scroll_bottom);
        let history = top == 0 && self.max_scrollback > 0;
        let k = if history && feed.real > bottom - top && self.region_is_blank(bottom, pen) {
            self.feed_blank(feed.left, bottom, pen)
        } else {
            let k = feed.left.min(bottom - top + 1);
            self.scroll_up(top, bottom, k, pen);
            k
        };
        feed.left -= k;
        feed.real = feed.real.saturating_add(k);
        // 送り切った行は全部空の行になり、そこから先の行送りは、スクロールバックの上から捨てる行が
        // 増えるだけ。その分は数として足して終える。
        let limit = if history {
            self.rows + self.max_scrollback
        } else {
            bottom - top + 1
        };
        if feed.left > 0 && feed.real >= limit {
            if top == 0 {
                self.record_push(bottom, feed.left);
                self.trimmed += feed.left as u64;
            }
            feed.left = 0;
            self.charge(1);
        }
    }

    /// 範囲 `0..=bottom` の行が全部、`pen` で消した空の行と同じで、スクロールバックの最後の行が
    /// 折り返していないか。そのとき、範囲を送ることは、スクロールバックの末尾に空の行を足すことと同じ。
    fn region_is_blank(&mut self, bottom: usize, pen: &Attrs) -> bool {
        self.charge_cells((bottom + 1).saturating_mul(self.cols));
        let blank = Cell::blank(Self::erase_attrs(pen));
        let blank_line = |l: &Line| {
            !l.wrapped
                && !l.input
                && l.prompt.is_none()
                && !l.sized
                && l.placements.is_empty()
                && l.cells.iter().all(|c| *c == blank)
        };
        (0..=bottom).all(|y| blank_line(self.line(y))) && !self.scrollback_ends_wrapped()
    }

    /// 範囲 `0..=bottom` が全部空の行のとき、IND を `left` 回まで（1 歩の仕事が画面の大きさで
    /// 収まる回数まで）したのと同じにする。空の行は作らず、スクロールバックの末尾の並びとして数える。
    /// した回数を返す。
    fn feed_blank(&mut self, left: usize, bottom: usize, pen: &Attrs) -> usize {
        let room = (self.rows + self.max_scrollback).saturating_sub(self.total_lines());
        let need = left.saturating_sub(room);
        let (dropped, real, parts) = self.drop_front(need, self.rows);
        self.charge(parts);
        self.charge(real.saturating_mul(work::cells(self.cols)));
        if real > 0 {
            self.repair_sized_top();
        }
        let k = (room + dropped).min(left);
        self.record_push(bottom, k);
        self.push_blank_run(k, Self::erase_attrs(pen));
        self.charge_cells(bottom + 1);
        for y in 0..=bottom {
            self.line_mut(y);
        }
        k
    }

    /// カーソルを、範囲の下端か画面の最後の行まで下げる（スクロールしない所）。
    fn feed_cursor(&mut self, feed: &mut Feed) {
        while feed.left > 0 && self.cursor.y != self.scroll_bottom {
            if self.cursor.y + 1 >= self.rows {
                // 範囲より下の最後の行: これ以上は動かない
                feed.left = 0;
                return;
            }
            let to = if self.cursor.y < self.scroll_bottom {
                self.scroll_bottom
            } else {
                self.rows - 1
            };
            let k = feed.left.min(to - self.cursor.y);
            self.cursor.y += k;
            feed.left -= k;
        }
    }

    /// 打ち切りの行数を決める画面の形。
    fn feed_shape(&self) -> FeedShape {
        FeedShape {
            rows: self.rows,
            cols: self.cols,
            top: self.scroll_top,
            bottom: self.scroll_bottom,
            max_scrollback: self.max_scrollback,
        }
    }
}

#[cfg(test)]
mod tests {
    //! 区切って進める行送り（[`super::super::feed`]）が、IND を 1 行ずつ同じ回数した参照の実装と同じ結果
    //! （行の中身・dirty の印・捨てた行の数・カーソル）になるか。1 歩の仕事量が画面の大きさで収まるかも見る。

    use super::super::scroll::tests::*;
    use crate::terminal::screen::Screen;

    #[test]
    fn index_n_is_index_repeated_line_by_line() {
        let pen = pen();
        for (max, lines, base) in states() {
            for (top, bottom) in regions() {
                for y in 0..ROWS {
                    let height = bottom - top + 1;
                    let mut ns = counts(height);
                    ns.extend([ROWS + max, ROWS + max + 1, ROWS + max + 7, 200]);
                    for n in ns {
                        let mut s = Screen::with_scrollback(ROWS, COLS, max);
                        s.pen = pen;
                        s.buffers.main = base.clone();
                        s.buffers.main.scroll_top = top;
                        s.buffers.main.scroll_bottom = bottom;
                        s.buffers.main.cursor.y = y;
                        s.buffers.main.cursor.x = 3;
                        let mut b = s.buffers.main.clone();
                        s.index_n(n);
                        for _ in 0..n {
                            ref_index(&mut b, &pen);
                        }
                        assert_eq!(
                            state(&s.buffers.main),
                            state(&b),
                            "scrollback {max}, {lines} lines, region {top}..={bottom}, y {y}, n {n}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn feed_steps_are_bounded_by_the_screen() {
        // 1 歩の仕事は画面の大きさまで。打ち切った後も、IND を同じ回数したのと同じ
        let pen = pen();
        let base = filled(40, 3 * ROWS);
        let mut s = Screen::with_scrollback(ROWS, COLS, 40);
        s.pen = pen;
        s.buffers.main = base.clone();
        s.buffers.main.cursor.y = ROWS - 1;
        let mut b = s.buffers.main.clone();
        let mut feed = s.feed_start(10_000);
        let mut steps = 0;
        while !feed.is_done() {
            s.take_work();
            s.feed_step(&mut feed);
            let work = s.take_work();
            assert!(work <= (2 * ROWS * COLS + 1024) as u64, "{work}");
            steps += 1;
        }
        assert!(steps <= (ROWS + 40) / ROWS + 2, "{steps} steps");
        for _ in 0..10_000 {
            ref_index(&mut b, &pen);
        }
        assert_eq!(state(&s.buffers.main), state(&b));
    }

    #[test]
    fn index_n_over_blank_runs_is_line_by_line() {
        // スクロールバックに空の行の並びがあっても、並びを全部本物の行にしてから IND を同じ回数したのと同じ
        let pen = pen();
        for (what, max, base, reference) in blank_run_states() {
            for (top, bottom) in regions() {
                for n in [1, ROWS, ROWS + max + 1, 200] {
                    let mut s = Screen::with_scrollback(ROWS, COLS, max);
                    s.pen = pen;
                    s.buffers.main = base.clone();
                    s.buffers.main.scroll_top = top;
                    s.buffers.main.scroll_bottom = bottom;
                    s.buffers.main.cursor.y = bottom;
                    let mut b = reference.clone();
                    b.scroll_top = top;
                    b.scroll_bottom = bottom;
                    b.cursor.y = bottom;
                    s.index_n(n);
                    for _ in 0..n {
                        ref_index(&mut b, &pen);
                    }
                    assert_eq!(
                        state(&s.buffers.main),
                        state(&b),
                        "index {n}: {what}, region {top}..={bottom}"
                    );
                }
            }
        }
    }

    #[test]
    fn index_n_split_into_two_is_index_n_at_once() {
        // 行送りを 2 回に分けても（画像の後の行送りが書き込みの途中で区切れたときなど）、1 回でしたのと同じ。
        // 仕事量の合計も、打ち切った後の行数によらない
        let pen = pen();
        for (max, lines, base) in states() {
            for n in [ROWS, ROWS + max + 1, 200] {
                for first in [0, 1, ROWS - 1, n / 2, n] {
                    let start = |s: &mut Screen| {
                        s.pen = pen;
                        s.buffers.main = base.clone();
                        s.buffers.main.cursor.y = ROWS - 1;
                    };
                    let mut whole = Screen::with_scrollback(ROWS, COLS, max);
                    start(&mut whole);
                    whole.index_n(n);
                    let mut split = Screen::with_scrollback(ROWS, COLS, max);
                    start(&mut split);
                    split.index_n(first);
                    split.index_n(n - first);
                    assert_eq!(
                        state(&whole.buffers.main),
                        state(&split.buffers.main),
                        "scrollback {max}, {lines} lines, n {n}, first {first}"
                    );
                }
            }
            let work = |n: usize| {
                let mut s = Screen::with_scrollback(ROWS, COLS, max);
                s.pen = pen;
                s.buffers.main = base.clone();
                s.buffers.main.cursor.y = ROWS - 1;
                s.take_work();
                s.index_n(n);
                s.take_work()
            };
            assert_eq!(
                work(10_000),
                work(1_000_000),
                "scrollback {max}, {lines} lines"
            );
        }
    }
}
