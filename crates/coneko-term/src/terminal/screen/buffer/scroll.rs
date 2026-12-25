//! 範囲を上下へ送る処理（SU・SD・IL・DL・IND・RI・LF の行送り）と、スクロールバック（履歴）の更新
//! （押し出した行を残す・上限を超えた分を捨てる・kitty の unscrolling で戻す・全部捨てる）。
//!
//! 行の並びと空の行の並び（[`super::gaps`]）は親の [`Buffer`] が持ち、ここは行の動かし方だけを
//! 受け持つ。何行もの行送りを区切って進める手続きは [`super::feed`] にある。

use std::collections::VecDeque;

use super::gaps::Gap;
use super::{Attrs, Buffer, Line};
use crate::support::work;

/// [`Pushes`] が持つ記録の数の上限。
const MAX_PUSHES: usize = 256;

/// 下に動かない行を残して、行を画面の上端から押し出した行送りの記録（`apt` の進み具合の行のように、スクロール
/// 範囲の下に行があるとき）。上の行の通し番号（位置 + [`Buffer::trimmed`]）は変わらないが、動かない行の
/// 通し番号は、押し出した行の数だけ増える。前に覚えた通し番号（選択の端）を、今の番号に直すのに使う。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pushes {
    /// 古いほうから順に。同じ境目での行送りが続く間は、1 つにまとめる。
    list: VecDeque<Push>,
    /// 押し出した行の数の合計。
    total: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Push {
    /// この記録より前に押し出した行の数の合計。
    before: u64,
    /// 押し出す前の、動かない行のうち一番上の行の通し番号。
    fixed: u64,
    /// 押し出した行の数。
    count: u64,
}

impl Pushes {
    /// 押し出した行の数の合計。通し番号と一緒に覚えておき、[`Pushes::follow`] に渡す。
    pub(crate) fn total(&self) -> u64 {
        self.total
    }

    /// 合計が `seen` だったときの通し番号 `serial` の、今の通し番号。もう分からなければ `None`。
    pub(crate) fn follow(&self, seen: u64, serial: u64) -> Option<u64> {
        if seen == self.total {
            return Some(serial);
        }
        let first = self.list.partition_point(|p| p.before + p.count <= seen);
        if self.list.get(first).is_none_or(|p| p.before > seen) {
            return None;
        }
        Some(self.list.range(first..).fold(serial, |serial, p| {
            let done = seen.saturating_sub(p.before);
            if serial >= p.fixed + done {
                serial + p.count - done
            } else {
                serial
            }
        }))
    }

    fn add(&mut self, fixed: u64, count: u64) {
        match self.list.back_mut() {
            Some(last) if last.fixed + last.count == fixed => last.count += count,
            _ => {
                if self.list.len() == MAX_PUSHES {
                    self.list.pop_front();
                }
                self.list.push_back(Push {
                    before: self.total,
                    fixed,
                    count,
                });
            }
        }
        self.total += count;
    }

    /// 行の順が変わり、前に覚えた通し番号を直せなくなった。
    fn forget(&mut self) {
        self.list.clear();
        self.total += 1;
    }
}

impl Buffer {
    /// 範囲 `0..=bottom` の行を `n` 行、画面の上端から押し出す前に呼び、下に動かない行があれば記録する。
    pub(super) fn record_push(&mut self, bottom: usize, n: usize) {
        if bottom + 1 < self.rows {
            let fixed = self.trimmed + (self.scrollback_len() + bottom + 1) as u64;
            self.pushes.add(fixed, n as u64);
        }
    }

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
        if n == 0 {
            return;
        }
        if history {
            self.record_push(bottom, n);
        }
        // 範囲の下端の行の下には空の行が入る。
        self.line_mut(bottom).wrapped = false;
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
            self.unlink_above(top);
            if history {
                self.trimmed += n as u64;
            }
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
        if n == 0 {
            return;
        }
        let erase = Self::erase_attrs(pen);
        // 範囲を `n` 行ぶん下へ回し、上の `n` 行を空の行にする。
        let (t, b) = (self.idx(top), self.idx(bottom));
        let height = bottom - top + 1;
        self.rotate_up(t, b, height - n);
        for line in self.lines.range_mut(t..t + n) {
            *line = Line::blank(self.cols, erase);
        }
        self.unlink_above(top);
        self.line_mut(bottom).wrapped = false;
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
        if n == 0 {
            return;
        }
        let erase = Self::erase_attrs(pen);
        let back = n.min(self.scrollback_len());
        if back > 0 && (top > 0 || bottom + 1 < self.rows) {
            // 戻した行と、範囲の上や下の動かない行とで、通し番号の順が入れ替わる
            self.pushes.forget();
        }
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
        self.line_mut(bottom).wrapped = false;
        if top > 0 {
            // スクロールバックと画面の間・範囲の上・戻した行と範囲の行の間は、続きの行ではない。
            self.unlink_above(0);
            self.unlink_above(top);
            self.unlink_above(top + n);
        }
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

/// 画面から外した行（スクロールバックを捨てる ED 3 と、作り直す RIS）。画面の状態はその場で変え、行の解放だけを
/// [`Released::step`] で少しずつする。外した行は、もう画面のどこからも見えない。
#[derive(Debug, Default)]
pub(crate) struct Released {
    /// 外した行の並び。後ろから順に空にする。
    lines: Vec<VecDeque<Line>>,
    /// 外した空の行の並び（見本の行を 1 つずつ持つ）。
    gaps: Vec<VecDeque<Gap>>,
}

impl Released {
    /// バッファ `b` の行と並びを全部持つ（RIS で、作り直す前のバッファ）。
    pub fn take_all(&mut self, b: Buffer) {
        self.lines.push(b.lines);
        self.gaps.push(b.gaps);
    }

    /// 解放するものが残っていないか。
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(VecDeque::is_empty) && self.gaps.iter().all(VecDeque::is_empty)
    }

    /// 解放したセルの数が `cells` に届くまで（少なくとも 1 行）行を解放し、その仕事量を返す。
    pub fn step(&mut self, cells: usize) -> usize {
        let (mut freed, mut parts) = (0usize, 0usize);
        while parts == 0 || freed < cells {
            if let Some(q) = self.lines.last_mut() {
                match q.pop_front() {
                    Some(line) => {
                        freed += line.cells.len();
                        parts += 1;
                    }
                    None => {
                        self.lines.pop();
                    }
                }
            } else if let Some(q) = self.gaps.last_mut() {
                match q.pop_front() {
                    Some(gap) => {
                        freed += gap.cells();
                        parts += 1;
                    }
                    None => {
                        self.gaps.pop();
                    }
                }
            } else {
                break;
            }
        }
        work::cells(freed) + parts
    }
}

impl Buffer {
    /// スクロールバックを、行を解放せずに外して返す（ED 3）。スクロールバックが無ければ `None`。
    /// 画面の状態は [`Buffer::clear_scrollback`] のあとと同じになる。動かすのは見えている画面の行だけ。
    pub fn take_scrollback(&mut self) -> Option<Released> {
        let n = self.scrollback_len();
        if n == 0 {
            return None;
        }
        let real = self.lines.len() - self.rows;
        let visible = self.lines.split_off(real);
        let old = std::mem::replace(&mut self.lines, visible);
        let gaps = std::mem::take(&mut self.gaps);
        self.real_popped += real as u64;
        self.gap_base += self.blank_lines as u64;
        self.blank_lines = 0;
        self.trimmed += n as u64;
        self.charge_cells(self.rows);
        self.repair_sized_top();
        Some(Released {
            lines: vec![old],
            gaps: vec![gaps],
        })
    }
}

#[cfg(test)]
pub(super) mod tests {
    //! 範囲の送り（[`super::super::scroll`]）が、1 行ずつ動かす参照の実装と同じ結果（行の中身・dirty の印・
    //! 捨てた行の数・カーソル）になるか。まとめて動かす処理と 1 行ずつの処理を比べる。
    //!
    //! 参照の実装と試す状態（字・全角の字・折り返し・画像の配置・大きさを変えた字・空の行の並びを含む主画面）は、
    //! 行送りの検査（[`super::super::feed`] の中のテスト）も使う。

    use super::super::*;
    use crate::terminal::screen::{Align, Screen, SizedBlock};

    // ---- 参照の実装（1 行ずつ動かす） ----

    fn ref_scroll_up(
        b: &mut Buffer,
        top: usize,
        bottom: usize,
        n: usize,
        pen: &Attrs,
        history: bool,
    ) {
        let n = n.min(bottom - top + 1);
        let erase = Buffer::erase_attrs(pen);
        for _ in 0..n {
            if history {
                b.record_push(bottom, 1);
            }
            b.line_mut(bottom).wrapped = false;
            if history && b.max_scrollback > 0 {
                let at = b.idx(bottom) + 1;
                b.lines.insert(at, Line::blank(b.cols, erase));
                while b.lines.len() > b.rows + b.max_scrollback {
                    b.lines.pop_front();
                    b.trimmed += 1;
                }
                b.repair_sized_top();
            } else {
                let (t, bt) = (b.idx(top), b.idx(bottom));
                if t > 0 {
                    b.lines[t - 1].wrapped = false;
                }
                b.trimmed += u64::from(history);
                b.lines.remove(t);
                b.lines.insert(bt, Line::blank(b.cols, erase));
            }
        }
        for y in top..=bottom {
            b.line_mut(y);
        }
        b.repair_sized(top, bottom);
    }

    fn ref_scroll_down(b: &mut Buffer, top: usize, bottom: usize, n: usize, pen: &Attrs) {
        let n = n.min(bottom - top + 1);
        let erase = Buffer::erase_attrs(pen);
        for _ in 0..n {
            let (t, bt) = (b.idx(top), b.idx(bottom));
            b.lines.remove(bt);
            b.lines.insert(t, Line::blank(b.cols, erase));
            b.lines[bt].wrapped = false;
            if t > 0 {
                b.lines[t - 1].wrapped = false;
            }
        }
        for y in top..=bottom {
            b.line_mut(y);
        }
        b.repair_sized(top, bottom);
    }

    fn ref_unscroll(b: &mut Buffer, top: usize, bottom: usize, n: usize, pen: &Attrs) {
        let n = n.min(bottom - top + 1);
        let erase = Buffer::erase_attrs(pen);
        if n > 0 && b.scrollback_len() > 0 && (top > 0 || bottom + 1 < b.rows) {
            b.pushes.forget();
        }
        for i in 0..n {
            let sb = b.scrollback_len();
            let (t, bt) = (b.idx(top), b.idx(bottom));
            b.lines.remove(bt);
            if sb > 0 {
                let mut line = b.lines.remove(sb - 1).expect("scrollback line");
                line.dirty = true;
                // 範囲が画面の上端からでなければ、戻した最後の行の続きは、範囲の行ではない
                line.wrapped &= top == 0 || i > 0;
                b.lines.insert(sb - 1 + top, line);
            } else {
                b.lines.insert(t, Line::blank(b.cols, erase));
            }
            b.line_mut(bottom).wrapped = false;
        }
        if n > 0 && top > 0 {
            for y in [0, top] {
                let i = b.idx(y);
                if i > 0 {
                    b.lines[i - 1].wrapped = false;
                }
            }
        }
        for y in top..=bottom {
            b.line_mut(y);
        }
        b.repair_sized_top();
        b.repair_sized(top, bottom);
    }

    pub(in crate::terminal::screen::buffer) fn ref_index(b: &mut Buffer, pen: &Attrs) {
        b.cursor.pending_wrap = false;
        if b.cursor.y == b.scroll_bottom {
            let (t, bt) = (b.scroll_top, b.scroll_bottom);
            ref_scroll_up(b, t, bt, 1, pen, t == 0);
        } else if b.cursor.y + 1 < b.rows {
            b.cursor.y += 1;
        }
    }

    // ---- 比べるもの ----

    pub(in crate::terminal::screen::buffer) type LineState = (
        Vec<Cell>,
        bool,
        bool,
        bool,
        Option<usize>,
        bool,
        Vec<Placement>,
        bool,
    );

    /// 全部の行（スクロールバックを含む）と、捨てた行の数と、動かない行を残した行送りの記録と、カーソル。
    pub(in crate::terminal::screen::buffer) fn state(
        b: &Buffer,
    ) -> (Vec<LineState>, u64, Pushes, usize, usize, bool) {
        let lines = b
            .all_lines()
            .map(|l| {
                (
                    l.cells.clone(),
                    l.wrapped,
                    l.ends_with_leftover(),
                    l.input,
                    l.prompt,
                    l.dirty,
                    l.placements.clone(),
                    l.sized,
                )
            })
            .collect();
        (
            lines,
            b.trimmed,
            b.pushes.clone(),
            b.cursor.x,
            b.cursor.y,
            b.cursor.pending_wrap,
        )
    }

    // ---- 試す状態 ----

    pub(in crate::terminal::screen::buffer) const ROWS: usize = 6;
    pub(in crate::terminal::screen::buffer) const COLS: usize = 8;

    /// 字・全角の字・折り返した行・画像の配置・大きさを変えた字を書いた主画面。`lines` は書く行の数。
    /// 最後に、画面の上から 3 行にまたがる字を書いて 1 行送るので、スクロールバックがあれば、その字は
    /// スクロールバックの最後の行と画面の上の 2 行にまたがる。
    pub(in crate::terminal::screen::buffer) fn filled(
        max_scrollback: usize,
        lines: usize,
    ) -> Buffer {
        let mut s = Screen::with_scrollback(ROWS, COLS, max_scrollback);
        for i in 0..lines {
            if i > 0 {
                s.carriage_return();
                s.index();
            }
            match i % 5 {
                0 => s.print_str(&format!("r{i}\u{3042}")),
                1 => s.print_str(&format!("long line {i} wraps")),
                2 => {
                    // 字のあとに、カーソルの位置から 2 x 2 セルの画像の配置（カーソルは動かさない）
                    s.print_str(&format!("i{i}"));
                    let col = s.cursor().x;
                    s.add_placement(image(col));
                }
                3 => {
                    s.print_str(&format!("s{i}"));
                    print_sized(&mut s, "X", 2);
                }
                _ => s.print_str(&format!("t{i}")),
            }
        }
        // 画面の 3 行目から 3 行にまたがる字（範囲の下端・上端で切れうる）
        s.set_cursor(4, 2);
        print_sized(&mut s, "M", 3);
        // 画面の上から 3 行にまたがる字を書いて 1 行送る
        s.set_cursor(0, 0);
        print_sized(&mut s, "T", 3);
        s.set_cursor(0, ROWS - 1);
        s.index();
        s.buffers.main
    }

    /// 1 x 1 画素の画像を、列 `col` から 2 x 2 セルに引き伸ばして置く配置。
    fn image(col: usize) -> Placement {
        Placement {
            image_id: 1,
            placement_id: 0,
            col,
            src_x: 0,
            src_y: 0,
            src_w: 1,
            src_h: 1,
            offset_x: 0,
            offset_y: 0,
            cols: 2,
            rows: 2,
            z: 0,
            native_size: false,
            dest_size: None,
            auto_side: None,
        }
    }

    /// 大きさ `scale`、幅 `scale` セルの字（OSC 66 の `s=scale`）を書く。
    fn print_sized(s: &mut Screen, text: &str, scale: u8) {
        s.print_sized(SizedBlock {
            text: text.into(),
            cols: scale,
            scale,
            numerator: 0,
            denominator: 0,
            vertical: Align::default(),
            horizontal: Align::default(),
        });
    }

    /// 試す状態。スクロールバックの上限と、書いた行の数。
    pub(in crate::terminal::screen::buffer) fn states() -> Vec<(usize, usize, Buffer)> {
        let mut v = Vec::new();
        for max in [0, 2, ROWS, 40] {
            for lines in [3, ROWS + 3, 3 * ROWS] {
                v.push((max, lines, filled(max, lines)));
            }
        }
        v
    }

    pub(in crate::terminal::screen::buffer) fn regions() -> Vec<(usize, usize)> {
        vec![(0, ROWS - 1), (0, 3), (1, ROWS - 1), (2, 4), (3, 3), (0, 0)]
    }

    pub(in crate::terminal::screen::buffer) fn counts(height: usize) -> Vec<usize> {
        let mut v = vec![0, 1, 2, height.saturating_sub(1), height, height + 1, 13];
        v.sort_unstable();
        v.dedup();
        v
    }

    pub(in crate::terminal::screen::buffer) fn pen() -> Attrs {
        Attrs {
            bg: crate::terminal::screen::Color::Palette(4),
            ..Attrs::default()
        }
    }

    /// 範囲・行数・ペンを受ける基本操作。
    type Op = fn(&mut Buffer, usize, usize, usize, &Attrs);

    /// `filled` に、画像の配置と同じ行送り（空の行の並びができる）と字の行を交互に足した主画面。
    fn with_blank_runs(max_scrollback: usize, lines: usize, feed: usize) -> Buffer {
        let mut s = Screen::with_scrollback(ROWS, COLS, max_scrollback);
        s.pen = pen();
        s.buffers.main = filled(max_scrollback, lines);
        for i in 0..3 {
            s.buffers.main.cursor.y = ROWS - 1;
            s.index_n(feed);
            for c in format!("g{i}").chars() {
                s.print(c);
            }
            s.index();
        }
        s.buffers.main
    }

    /// 空の行の並びを含む主画面と、その並びを全部本物の行にした参照の主画面の組。
    /// 名前・スクロールバックの上限・主画面・参照の主画面を返す。並びが本当にできていることも確かめる。
    pub(in crate::terminal::screen::buffer) fn blank_run_states(
    ) -> Vec<(String, usize, Buffer, Buffer)> {
        let mut v = Vec::new();
        let mut runs = 0;
        for max in [2, ROWS, 40] {
            for lines in [3, 3 * ROWS] {
                for feed in [ROWS + 2, 3 * ROWS, 200] {
                    let base = with_blank_runs(max, lines, feed);
                    runs += base.gap_count();
                    let mut reference = base.clone();
                    reference.materialize_all();
                    assert_eq!(reference.gap_count(), 0);
                    assert_eq!(state(&base), state(&reference));
                    let what = format!("scrollback {max}, {lines} lines, feed {feed}");
                    v.push((what, max, base, reference));
                }
            }
        }
        assert!(runs > 0);
        v
    }

    // ---- 範囲の送りの検査 ----

    /// 基本操作を、すべての状態・範囲・行数で、参照の実装と比べる。
    fn check(
        name: &str,
        new: impl Fn(&mut Buffer, usize, usize, usize, &Attrs),
        reference: impl Fn(&mut Buffer, usize, usize, usize, &Attrs),
    ) {
        let pen = pen();
        for (max, lines, base) in states() {
            for (top, bottom) in regions() {
                for n in counts(bottom - top + 1) {
                    let mut a = base.clone();
                    let mut b = base.clone();
                    new(&mut a, top, bottom, n, &pen);
                    reference(&mut b, top, bottom, n, &pen);
                    assert_eq!(
                        state(&a),
                        state(&b),
                        "{name}: scrollback {max}, {lines} lines, region {top}..={bottom}, n {n}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_states_have_text_that_crosses_the_edge_of_the_scrollback() {
        // 試す状態に、スクロールバックの最後の行と画面の 1 行目にまたがる字が本当にあるか
        let b = filled(40, 3 * ROWS);
        let last = b.lines.len() - ROWS - 1;
        assert!(b.lines[last].sized && b.lines[last + 1].sized);
        assert!(b.lines.iter().any(|l| !l.placements.is_empty()));
        assert!(b.lines.iter().any(|l| l.wrapped));
    }

    #[test]
    fn scroll_up_keeping_lines_is_line_by_line() {
        // LF・IND（範囲の下端で）、CSI 22 J、大きさを変えた字の行送り。上端が 0 ならスクロールバックに残す
        check(
            "scroll up",
            |b, t, bt, n, p| b.scroll_up(t, bt, n, p),
            |b, t, bt, n, p| ref_scroll_up(b, t, bt, n, p, t == 0),
        );
    }

    #[test]
    fn scroll_up_discarding_lines_is_line_by_line() {
        // SU、DL（上端がカーソルの行）
        check(
            "scroll up discard",
            |b, t, bt, n, p| b.scroll_up_discard(t, bt, n, p),
            |b, t, bt, n, p| ref_scroll_up(b, t, bt, n, p, false),
        );
    }

    #[test]
    fn scroll_down_is_line_by_line() {
        // SD、RI（範囲の上端で）、IL（上端がカーソルの行）
        check(
            "scroll down",
            |b, t, bt, n, p| b.scroll_down(t, bt, n, p),
            ref_scroll_down,
        );
    }

    #[test]
    fn unscroll_is_line_by_line() {
        // CSI n + T
        check(
            "unscroll",
            |b, t, bt, n, p| b.unscroll(t, bt, n, p),
            ref_unscroll,
        );
    }

    #[test]
    fn text_across_the_edge_of_the_scrollback_stays_when_lines_go_up() {
        // 上端が 0 の範囲を送っても、スクロールバックの最後の行と画面の 1 行目の境は切れない
        let pen = pen();
        let base = filled(40, 3 * ROWS);
        let crossing = |b: &Buffer| {
            b.lines
                .iter()
                .flat_map(|l| l.cells.iter())
                .filter(
                    |c| matches!(&c.content, Content::Sized { block, .. } if &*block.text == "T"),
                )
                .count()
        };
        let before = crossing(&base);
        assert_eq!(before, 9);
        // LF（範囲の下端で）、CSI 22 J（画面全体）、CSI n + T
        for (name, op) in [("line feed", 0), ("move to scrollback", 1), ("unscroll", 2)] {
            for n in 1..=ROWS {
                let mut a = base.clone();
                let mut b = base.clone();
                match op {
                    0 => {
                        a.scroll_up(0, ROWS - 1, n, &pen);
                        ref_scroll_up(&mut b, 0, ROWS - 1, n, &pen, true);
                    }
                    1 => {
                        a.scroll_up(0, ROWS - 1, ROWS, &pen);
                        ref_scroll_up(&mut b, 0, ROWS - 1, ROWS, &pen, true);
                    }
                    _ => {
                        a.unscroll(0, ROWS - 1, n, &pen);
                        ref_unscroll(&mut b, 0, ROWS - 1, n, &pen);
                    }
                }
                assert_eq!(state(&a), state(&b), "{name}, n {n}");
                if op < 2 {
                    assert_eq!(crossing(&a), before, "{name}, n {n}");
                }
            }
        }
    }

    #[test]
    fn operations_over_blank_runs_are_line_by_line() {
        // スクロールバックに空の行の並びがあっても、並びを全部本物の行にしてから 1 行ずつ動かしたのと同じ
        let pen = pen();
        for (what, _, base, reference) in blank_run_states() {
            for (top, bottom) in regions() {
                for n in counts(bottom - top + 1) {
                    let ops: [(&str, Op); 4] = [
                        ("scroll up", |b, t, bt, n, p| b.scroll_up(t, bt, n, p)),
                        ("scroll up discard", |b, t, bt, n, p| {
                            b.scroll_up_discard(t, bt, n, p)
                        }),
                        ("scroll down", |b, t, bt, n, p| b.scroll_down(t, bt, n, p)),
                        ("unscroll", |b, t, bt, n, p| b.unscroll(t, bt, n, p)),
                    ];
                    let refs: [Op; 4] = [
                        |b, t, bt, n, p| ref_scroll_up(b, t, bt, n, p, t == 0),
                        |b, t, bt, n, p| ref_scroll_up(b, t, bt, n, p, false),
                        ref_scroll_down,
                        ref_unscroll,
                    ];
                    for ((name, op), r) in ops.into_iter().zip(refs) {
                        let mut a = base.clone();
                        let mut b = reference.clone();
                        op(&mut a, top, bottom, n, &pen);
                        r(&mut b, top, bottom, n, &pen);
                        assert_eq!(
                            state(&a),
                            state(&b),
                            "{name}: {what}, region {top}..={bottom}, n {n}"
                        );
                    }
                }
            }
            let mut a = base.clone();
            let mut b = reference.clone();
            a.clear_scrollback();
            b.clear_scrollback();
            assert_eq!(state(&a), state(&b), "clear scrollback: {what}");
            assert_eq!(a.gap_count(), 0);
        }
    }
}
