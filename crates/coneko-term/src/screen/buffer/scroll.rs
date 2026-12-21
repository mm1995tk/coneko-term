//! 範囲を上下へ送る処理（SU・SD・IL・DL・IND・RI・LF の行送り）と、スクロールバック（履歴）の更新
//! （押し出した行を残す・上限を超えた分を捨てる・kitty の unscrolling で戻す・全部捨てる）。
//!
//! 行の並びと空の行の並び（[`super::gaps`]）は親の [`Buffer`] が持ち、ここは行の動かし方だけを
//! 受け持つ。何行もの行送りを区切って進める手続きは [`super::feed`] にある。

use super::{Attrs, Buffer, Line};
use crate::work;

impl Buffer {
    /// `lines` の `t..=b` を `k` 行ぶん上へ回す（`t + k` 番目の行が `t` 番目に来る）。ほかの行は動かさない。
    fn rotate_up(&mut self, t: usize, b: usize, k: usize) {
        match k % (b - t + 1) {
            0 => {}
            1 => {
                let line = self.lines.remove(t).expect("line in range");
                self.lines.insert(b, line);
            }
            k => {
                self.reverse(t, t + k - 1);
                self.reverse(t + k, b);
                self.reverse(t, b);
            }
        }
    }

    /// `lines` の `lo..=hi` の順を逆にする。
    fn reverse(&mut self, mut lo: usize, mut hi: usize) {
        while lo < hi {
            self.lines.swap(lo, hi);
            lo += 1;
            hi -= 1;
        }
    }

    /// 範囲 `top..=bottom` を送った仕事量を足す。`made` は作った空の行と捨てた行の数（桁数ずつ）、
    /// `moved` は外して戻した行の数。終わりに範囲の全部の行に「変わった」の印を付ける分も足す。
    /// 切れた四角を調べる分は [`Buffer::repair_sized_abs`] が足す。
    fn charge_scroll(&mut self, top: usize, bottom: usize, made: usize, moved: usize) {
        self.charge(made.saturating_mul(work::cells(self.cols)));
        self.charge_cells(moved);
        self.charge_cells(bottom - top + 1);
    }

    /// 範囲 `top..=bottom` を `n` 行ぶん上へ送る。`top == 0` なら、押し出された行は
    /// スクロールバックに残る（xterm.js と同じ。下端が画面の下端でなくてもよい）。
    pub fn scroll_up(&mut self, top: usize, bottom: usize, n: usize, pen: &Attrs) {
        self.scroll_up_impl(top, bottom, n, pen, top == 0);
    }

    /// `scroll_up` と同じだが、押し出された行はスクロールバックに残さず捨てる（SU、DL）。
    pub fn scroll_up_discard(&mut self, top: usize, bottom: usize, n: usize, pen: &Attrs) {
        self.scroll_up_impl(top, bottom, n, pen, false);
    }

    /// `n` 行（範囲の高さまで）を、1 行ずつ送ったときと同じ並びになるよう、まとめて動かす。
    /// 動かすのは範囲の上端（スクロールバックに残すときは下端のすぐ下）から後ろの行だけ。
    fn scroll_up_impl(&mut self, top: usize, bottom: usize, n: usize, pen: &Attrs, history: bool) {
        let n = n.min(bottom - top + 1);
        let erase = Self::erase_attrs(pen);
        if history && self.max_scrollback > 0 {
            // 範囲の下端のすぐ下に空の行を入れ、上限を超えた分を先頭から捨てる。
            let blanks = (0..n).map(|_| Line::blank(self.cols, erase));
            let at = self.idx(bottom) + 1;
            let moved = self.lines.len() - at;
            if moved == 0 {
                self.lines.extend(blanks);
            } else {
                let mut below = self.lines.split_off(at);
                self.lines.extend(blanks);
                self.lines.append(&mut below);
            }
            let excess = self
                .total_lines()
                .saturating_sub(self.rows + self.max_scrollback);
            let (_, real, parts) = self.drop_front(excess, usize::MAX);
            self.charge(parts);
            self.charge_scroll(top, bottom, n + real, moved);
            self.repair_sized_top();
        } else {
            // 範囲を `n` 行ぶん上へ回し、下の `n` 行を空の行にする。
            let (t, b) = (self.idx(top), self.idx(bottom));
            self.rotate_up(t, b, n);
            for line in self.lines.range_mut(b + 1 - n..=b) {
                *line = Line::blank(self.cols, erase);
            }
            self.charge_scroll(top, bottom, 2 * n, bottom - top + 1);
        }
        for y in top..=bottom {
            self.line_mut(y);
        }
        self.repair_sized(top, bottom);
    }

    /// 範囲 `top..=bottom` を `n` 行ぶん下へ送る。
    pub fn scroll_down(&mut self, top: usize, bottom: usize, n: usize, pen: &Attrs) {
        let n = n.min(bottom - top + 1);
        let erase = Self::erase_attrs(pen);
        // 範囲を `n` 行ぶん下へ回し、上の `n` 行を空の行にする。
        let (t, b) = (self.idx(top), self.idx(bottom));
        let height = bottom - top + 1;
        self.rotate_up(t, b, height - n);
        for line in self.lines.range_mut(t..t + n) {
            *line = Line::blank(self.cols, erase);
        }
        self.charge_scroll(top, bottom, 2 * n, height);
        for y in top..=bottom {
            self.line_mut(y);
        }
        self.repair_sized(top, bottom);
    }

    /// 範囲 `top..=bottom` を `n` 行ぶん下へ送り、上にできた空きにスクロールバックの最後の行から戻す
    /// （kitty の unscrolling）。スクロールバックが足りない分は空の行。
    pub fn unscroll(&mut self, top: usize, bottom: usize, n: usize, pen: &Attrs) {
        let n = n.min(bottom - top + 1);
        let erase = Self::erase_attrs(pen);
        let back = n.min(self.scrollback_len());
        // 戻す行が空の行の並びの中なら、その分を本物の行にする。
        let made = self.materialize_last(self.rows + back);
        self.charge(made.saturating_mul(work::cells(self.cols)));
        // スクロールバックの最後の `back` 行から後ろを外し、
        // 「範囲より上の行・空の行・戻す行・範囲の上の行・範囲より下の行」の順に戻す。
        let start = self.lines.len() - self.rows - back;
        let mut tail = self.lines.split_off(start);
        let moved = tail.len();
        let mut screen = tail.split_off(back);
        let mut region = screen.split_off(top);
        let mut rest = region.split_off(bottom - top + 1);
        region.truncate(bottom - top + 1 - n);
        for line in &mut tail {
            line.dirty = true;
        }
        self.lines.append(&mut screen);
        self.lines
            .extend((0..n - back).map(|_| Line::blank(self.cols, erase)));
        self.lines.append(&mut tail);
        self.lines.append(&mut region);
        self.lines.append(&mut rest);
        self.charge_scroll(top, bottom, 2 * n, moved);
        for y in top..=bottom {
            self.line_mut(y);
        }
        self.repair_sized_top();
        self.repair_sized(top, bottom);
    }

    /// 1 行下へ（LF）。範囲の下端ならスクロールする。
    pub fn index(&mut self, pen: &Attrs) {
        self.cursor.pending_wrap = false;
        if self.cursor.y == self.scroll_bottom {
            self.scroll_up(self.scroll_top, self.scroll_bottom, 1, pen);
        } else if self.cursor.y + 1 < self.rows {
            self.cursor.y += 1;
        }
    }

    /// 1 行上へ（RI）。範囲の上端ならスクロールする。
    pub fn reverse_index(&mut self, pen: &Attrs) {
        self.cursor.pending_wrap = false;
        if self.cursor.y == self.scroll_top {
            self.scroll_down(self.scroll_top, self.scroll_bottom, 1, pen);
        } else if self.cursor.y > 0 {
            self.cursor.y -= 1;
        }
    }

    /// スクロールバックを捨てる。
    pub fn clear_scrollback(&mut self) {
        let n = self.scrollback_len();
        let (_, real, parts) = self.drop_front(n, usize::MAX);
        self.charge(parts);
        self.charge_cells(real.saturating_mul(self.cols));
        self.repair_sized_top();
    }
}
