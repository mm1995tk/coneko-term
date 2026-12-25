//! スクロールバックの中の「同じ空の行の並び」。行を 1 行ずつ作らずに、見本の行 1 つと行数で持つ。
//!
//! 決まり:
//!
//! - 並びはスクロールバックの中にだけ置く。見えている画面の `rows` 行は、いつも `lines` の末尾の
//!   本物の行。
//! - 並びのすぐ前の行は、折り返していない。
//! - 並びは、複数のセルにまたがる字の四角をまたがない。見本の行には配置も、またがる字も無い。

use super::{Attrs, Buffer, Line};

/// 同じ空の行が `count` 行続く並び。
#[derive(Clone, Debug)]
pub(crate) struct Gap {
    /// すぐ後ろの本物の行の通し番号（`lines` の中の位置 + 先頭から捨てた本物の行の数）。
    at: u64,
    /// 前にある並びの行数の合計の通し番号（その合計 + 並びから先頭で捨てた行の数）。
    start: u64,
    count: usize,
    /// 並びの行。どの行もこれと同じ。
    line: Line,
}

impl Gap {
    /// 見本の行のセルの数（並びを解放するときの仕事量に使う）。
    pub(super) fn cells(&self) -> usize {
        self.line.cells.len()
    }
}

/// 本物の行の前にある並びの行の数を、前から順に数える。
pub(crate) struct BlankCounter {
    /// 並びのすぐ後ろの本物の行の位置と、並びの行数。
    gaps: Vec<(usize, usize)>,
    next: usize,
    sum: usize,
}

impl BlankCounter {
    /// `lines` の `i` 番目の行より前にある並びの行の数。`i` は前の呼び出し以上で呼ぶ。
    pub fn before(&mut self, i: usize) -> usize {
        while let Some(&(at, count)) = self.gaps.get(self.next) {
            if at > i {
                break;
            }
            self.sum += count;
            self.next += 1;
        }
        self.sum
    }
}

/// 見本の行どうしが同じか（「変わった」の印も含む）。
fn same_line(a: &Line, b: &Line) -> bool {
    a.cells == b.cells
        && a.wrapped == b.wrapped
        && a.input == b.input
        && a.prompt == b.prompt
        && a.dirty == b.dirty
        && a.placements.is_empty()
        && b.placements.is_empty()
        && !a.sized
        && !b.sized
}

impl Buffer {
    /// 並びのすぐ後ろの本物の行の、`lines` の中の位置。
    fn gap_real(&self, g: &Gap) -> usize {
        (g.at - self.real_popped) as usize
    }

    /// 並びより前にある並びの行の数。
    fn gap_before(&self, g: &Gap) -> usize {
        (g.start - self.gap_base) as usize
    }

    /// 並びの先頭の行の、全部の行の中での位置。
    fn gap_pos(&self, g: &Gap) -> usize {
        self.gap_real(g) + self.gap_before(g)
    }

    /// 並びの数。
    #[cfg(test)]
    pub(crate) fn gap_count(&self) -> usize {
        self.gaps.len()
    }

    /// 全部の行（スクロールバックと画面。並びの行も数える）の数。
    pub fn total_lines(&self) -> usize {
        self.lines.len() + self.blank_lines
    }

    /// 全部の行の `i` 番目。0 がスクロールバックの一番古い行。
    pub fn nth_line(&self, i: usize) -> &Line {
        let k = self
            .gaps
            .partition_point(|g| self.gap_pos(g) + g.count <= i);
        let before = match self.gaps.get(k) {
            Some(g) if self.gap_pos(g) <= i => return &g.line,
            Some(g) => self.gap_before(g),
            None => self.blank_lines,
        };
        &self.lines[i - before]
    }

    /// 全部の行を、古いほうから順に。並びの行は見本を行数ぶん返す。
    pub fn all_lines(&self) -> impl Iterator<Item = &Line> + '_ {
        let mut segs: Vec<(&Line, usize)> = Vec::with_capacity(self.lines.len() + self.gaps.len());
        let mut gaps = self.gaps.iter().peekable();
        for (i, line) in self.lines.iter().enumerate() {
            while let Some(g) = gaps.next_if(|g| self.gap_real(g) == i) {
                segs.push((&g.line, g.count));
            }
            segs.push((line, 1));
        }
        segs.into_iter()
            .flat_map(|(line, n)| std::iter::repeat_n(line, n))
    }

    /// 本物の行の前にある並びの行の数を数えるもの。
    pub(crate) fn blank_counter(&self) -> BlankCounter {
        BlankCounter {
            gaps: self
                .gaps
                .iter()
                .map(|g| (self.gap_real(g), g.count))
                .collect(),
            next: 0,
            sum: 0,
        }
    }

    /// 並びの見本の行を、それぞれ 1 回ずつ変える。
    pub(super) fn for_each_gap_line(&mut self, mut f: impl FnMut(&mut Line)) {
        for g in &mut self.gaps {
            f(&mut g.line);
        }
    }

    /// 先頭（スクロールバックの古いほう）から `n` 行（スクロールバックの行数まで）を捨てる。
    /// 並び 1 つと本物の行 1 行を、それぞれ 1 つと数えて、`max` 個まで外す。
    /// 捨てた行の数を `trimmed` に足し、（捨てた行の数, 捨てた本物の行の数, 外した数）を返す。
    pub(super) fn drop_front(&mut self, n: usize, max: usize) -> (usize, usize, usize) {
        let n = n.min(self.scrollback_len());
        let (mut dropped, mut real, mut parts) = (0, 0, 0);
        while dropped < n && parts < max {
            parts += 1;
            let at_front = self.gaps.front().is_some_and(|g| g.at == self.real_popped);
            if at_front {
                let g = self.gaps.front_mut().expect("front gap");
                let d = g.count.min(n - dropped);
                g.count -= d;
                g.start += d as u64;
                if g.count == 0 {
                    self.gaps.pop_front();
                }
                self.gap_base += d as u64;
                self.blank_lines -= d;
                dropped += d;
            } else {
                self.lines.pop_front();
                self.real_popped += 1;
                dropped += 1;
                real += 1;
            }
        }
        self.trimmed += dropped as u64;
        (dropped, real, parts)
    }

    /// 末尾の `n` 行（並びの行も数える）を、全部本物の行にする。作った行の数を返す。
    pub(super) fn materialize_last(&mut self, n: usize) -> usize {
        let from = self.total_lines().saturating_sub(n);
        let mut made = 0;
        while let Some(g) = self.gaps.back() {
            let pos = self.gap_pos(g);
            let end = pos + g.count;
            if end <= from {
                break;
            }
            let m = end - pos.max(from);
            let at = self.gap_real(g);
            let line = g.line.clone();
            let mut after = self.lines.split_off(at);
            self.lines.extend(std::iter::repeat_n(line, m));
            self.lines.append(&mut after);
            let g = self.gaps.back_mut().expect("last gap");
            g.count -= m;
            if g.count == 0 {
                self.gaps.pop_back();
            }
            self.blank_lines -= m;
            made += m;
        }
        made
    }

    /// 全部を本物の行にする。
    #[cfg(test)]
    pub(crate) fn materialize_all(&mut self) {
        let n = self.total_lines();
        self.materialize_last(n);
    }

    /// スクロールバックの末尾に、`erase` の属性の空の行を `k` 行足す（作らずに数える）。
    pub(super) fn push_blank_run(&mut self, k: usize, erase: Attrs) {
        if k == 0 {
            return;
        }
        let line = Line::blank(self.cols, erase);
        let at = self.real_popped + (self.lines.len() - self.rows) as u64;
        self.blank_lines += k;
        if let Some(g) = self.gaps.back_mut() {
            if g.at == at && same_line(&g.line, &line) {
                g.count += k;
                return;
            }
        }
        let start = self.gap_base + (self.blank_lines - k) as u64;
        self.gaps.push_back(Gap {
            at,
            start,
            count: k,
            line,
        });
    }

    /// 並びを全部外し、`lines` の中の位置と行数と見本の行の組にして返す（組み直し用）。
    pub(super) fn take_gaps(&mut self) -> Vec<(usize, usize, Line)> {
        let gaps = std::mem::take(&mut self.gaps);
        let out = gaps
            .into_iter()
            .map(|g| (self.gap_real(&g), g.count, g.line))
            .collect();
        self.blank_lines = 0;
        self.real_popped = 0;
        self.gap_base = 0;
        out
    }

    /// `take_gaps` の形の並びを置く。`lines` は置き直したあとのもので、並びは前から順に並んでいること。
    pub(super) fn set_gaps(&mut self, gaps: Vec<(usize, usize, Line)>) {
        self.gaps.clear();
        self.real_popped = 0;
        self.gap_base = 0;
        self.blank_lines = 0;
        for (at, count, line) in gaps {
            if count == 0 {
                continue;
            }
            self.gaps.push_back(Gap {
                at: at as u64,
                start: self.blank_lines as u64,
                count,
                line,
            });
            self.blank_lines += count;
        }
    }

    /// スクロールバックの最後の行が、折り返しの印の付いた本物の行か。
    pub(super) fn scrollback_ends_wrapped(&self) -> bool {
        let end = self.lines.len() - self.rows;
        if self.gaps.back().is_some_and(|g| self.gap_real(g) == end) {
            return false;
        }
        end > 0 && self.lines[end - 1].wrapped
    }
}
