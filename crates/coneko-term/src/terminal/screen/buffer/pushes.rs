//! 下に動かない行を残した行送りの記録（[`Pushes`]）: 前に覚えた行の通し番号を、今の番号に直す。

use std::collections::VecDeque;

/// [`Pushes`] が持つ記録の数の上限。
const MAX_PUSHES: usize = 256;

/// 下に動かない行を残して、行を画面の上端から押し出した行送りの記録（`apt` の進み具合の行のように、スクロール
/// 範囲の下に行があるとき）。上の行の通し番号（位置 + [`super::Buffer::trimmed`]）は変わらないが、動かない行の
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
        self.follow_to(seen, self.total, serial)
    }

    /// 合計が `seen` だったときの通し番号 `serial` の、合計が `to` だったときの通し番号。
    /// もう分からないか、`to` が `seen` より前なら `None`。
    pub(crate) fn follow_to(&self, seen: u64, to: u64, serial: u64) -> Option<u64> {
        if seen == to {
            return Some(serial);
        }
        if to < seen {
            return None;
        }
        let first = self.list.partition_point(|p| p.before + p.count <= seen);
        if self.list.get(first).is_none_or(|p| p.before > seen) {
            return None;
        }
        let last = self.list.partition_point(|p| p.before < to);
        Some(self.list.range(first..last).fold(serial, |serial, p| {
            let done = seen.saturating_sub(p.before);
            if serial >= p.fixed + done {
                serial + p.count.min(to - p.before) - done
            } else {
                serial
            }
        }))
    }

    pub(super) fn add(&mut self, fixed: u64, count: u64) {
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
    pub(super) fn forget(&mut self) {
        self.list.clear();
        self.total += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 覚えた合計より前には戻せない。
    #[test]
    fn a_total_before_the_seen_one_is_unknown() {
        let mut pushes = Pushes::default();
        pushes.add(2, 1);
        pushes.add(3, 2);
        pushes.add(9, 1);
        assert_eq!(pushes.follow_to(3, 1, 5), None);
        assert_eq!(pushes.follow_to(1, 3, 5), Some(7));
    }
}
