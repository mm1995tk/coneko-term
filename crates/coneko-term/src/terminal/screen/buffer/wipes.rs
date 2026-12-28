//! 画面全体を消した記録（[`Wipes`]）: 前に覚えた行の字が、その後に消されたかを知る。

use std::collections::VecDeque;

/// [`Wipes`] が持つ記録の数の上限。
const MAX_WIPES: usize = 256;

/// 画面全体を消した記録。行は通し番号（位置 + [`super::Buffer::trimmed`]）で表す。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wipes {
    /// 古いほうから順に。画面の一番上の行が行送りの合計が同じ間は、1 つにまとめる。
    list: VecDeque<Wipe>,
    /// 消した回数。
    count: u64,
    /// 上限を超えて捨てた記録が表す回数。
    forgotten: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Wipe {
    /// この記録までに消した回数。
    until: u64,
    /// 消したときの、画面の一番上の行の通し番号。
    top: u64,
    /// 消したときの、[`super::Pushes::total`]。`top` と比べる行を、このときの通し番号に直すのに使う。
    pushed: u64,
}

impl Wipes {
    /// 消した回数。行と一緒に覚えておき、[`Wipes::erased`] に渡す。
    pub(crate) fn count(&self) -> u64 {
        self.count
    }

    /// 回数が `seen` だった後に、ある行が消されたか。もう分からなければ真。
    ///
    /// `row_at` は、[`super::Pushes::total`] が引数の値だったときの、その行の通し番号（分からなければ `None`）。
    /// 画面の一番上の行の通し番号は、スクロールバックの行を画面に戻すと減るので、`seen` の後の記録を全部見る。
    pub(crate) fn erased(&self, seen: u64, row_at: impl Fn(u64) -> Option<u64>) -> bool {
        if seen < self.forgotten {
            return true;
        }
        let first = self.list.partition_point(|w| w.until <= seen);
        self.list
            .range(first..)
            .any(|w| row_at(w.pushed).is_none_or(|row| row >= w.top))
    }

    pub(crate) fn add(&mut self, top: u64, pushed: u64) {
        self.count += 1;
        match self.list.back_mut() {
            Some(last) if last.top == top && last.pushed == pushed => last.until = self.count,
            _ => {
                if self.list.len() == MAX_WIPES {
                    if let Some(old) = self.list.pop_front() {
                        self.forgotten = old.until;
                    }
                }
                self.list.push_back(Wipe {
                    until: self.count,
                    top,
                    pushed,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_erased_by_any_wipe_after_it_was_seen() {
        let mut w = Wipes::default();
        w.add(0, 0);
        let seen = w.count();
        assert!(!w.erased(seen, |_| Some(5)));
        w.add(3, 0);
        w.add(3, 0);
        w.add(9, 0);
        assert!(!w.erased(seen, |_| Some(2)));
        assert!(w.erased(seen, |_| Some(3)));
        assert!(!w.erased(seen + 2, |_| Some(8)));
        assert!(w.erased(seen + 2, |_| Some(9)));
        assert!(!w.erased(w.count(), |_| Some(9)));
        let seen = w.count();
        w.add(12, 0);
        w.add(11, 0);
        assert!(w.erased(seen, |_| Some(11)));
        assert!(!w.erased(seen, |_| Some(10)));
    }

    #[test]
    fn the_records_are_bounded_and_a_forgotten_one_counts_as_erased() {
        let mut w = Wipes::default();
        for top in 0..=MAX_WIPES as u64 {
            w.add(top + 10, 0);
        }
        assert_eq!(w.list.len(), MAX_WIPES);
        assert!(w.erased(0, |_| Some(0)));
        assert!(!w.erased(1, |_| Some(0)));
    }
}
