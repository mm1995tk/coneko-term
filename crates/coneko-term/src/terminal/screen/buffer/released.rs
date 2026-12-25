//! 画面から外した行の解放（[`Released`]）: 画面からはその場で外し、メモリの解放だけを少しずつ進める。

use std::collections::VecDeque;

use super::gaps::Gap;
use super::{Buffer, Line};
use crate::support::work;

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
