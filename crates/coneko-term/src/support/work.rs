//! 仕事量の数え方。予算つきの書き込み（[`crate::Terminal::write_budgeted`]）が、どこで戻るかを決めるのに使う。
//!
//! 単位は「セル 1 つぶんの処理」。入力の 1 バイトと、字を 1 つ書くことを 1 とする。時計は見ない
//! （同じ入力なら、いつも同じ所で区切れる）。
//!
//! 数える所は 4 つ。
//!
//! - 入力の 1 バイト: 書き込みの繰り返しの 1 か所。
//! - シーケンス 1 つの実行: [`DISPATCH`] を、命令の振り分け（`terminal::dispatch`）で足す。下の 2 つで数え忘れた
//!   操作があっても、1 回の書き込みで実行できる数がこれで押さえられる。
//! - 画面の基本の操作（字を書く・消す・埋める・挿す・削る・送る・作り直す）: 操作の中で、実際に触った
//!   セルと行から足す。
//! - 状態の大きさに比例する繰り返し（画像と配置の一覧・追加のカーソル・タブ位置など）: その場で、
//!   なめた要素の数から足す。
//!
//! 画面（`Screen` と `Buffer`）は「まだ回収していない量」を持ち、書き込みの繰り返しが 1 歩ごとに取り出す。
//! 画像（`Graphics`）は、命令 1 つの実行で使った量を出力に入れて返し、端末が計器に足す。
//!
//! 計器（[`WorkMeter`]）は、書き込み 1 回（[`crate::Terminal::write_budgeted`] か [`crate::Terminal::write`]）で
//! 使った仕事量を足し、予算に届いたかを見る。自動応答に使えるバイト数（返答の残り枠）は別の量で、端末の
//! 出口が持つ。
//!
//! この下（テストのときだけ）: 予算つきの書き込みの検査が使う、全機能にまたがる入力（`inputs`）、
//! 1 回の書き込みの仕事量の上限とどう区切っても同じ結果になることの検査（`bounds`）、同じ入力を使う
//! 変更の前後の比較（`before_after`）と計測（`bench`）。

#[cfg(test)]
mod before_after;
#[cfg(test)]
mod bench;
#[cfg(test)]
mod bounds;
#[cfg(test)]
mod inputs;

/// シーケンス 1 つ（C0 の制御・ESC・CSI・OSC・DCS・APC）の実行ごとに足す量。
pub(crate) const DISPATCH: usize = 8;

/// まとめて触るセル（消す・埋める・ずらす・作る・捨てる・調べる）は、字を 1 つ書くより軽い。
/// このセルの数で 1 と数える。
const CELLS_PER_UNIT: usize = 8;

/// まとめて触ったセル `n` 個の仕事量。0 個でも 1。
pub(crate) fn cells(n: usize) -> usize {
    n / CELLS_PER_UNIT + 1
}

/// 今の書き込みで使った仕事量。書き込みの初めに 0 にする。画面を作り直しても消えない。
#[derive(Debug, Default)]
pub(crate) struct WorkMeter {
    spent: u64,
    /// 書き込みの外（呼ぶ側の API）で使った量。次の書き込みの 1 歩目のあとに数える（[`WorkMeter::carry`]）。
    carried: u64,
}

impl WorkMeter {
    /// 書き込みの初めに 0 にする。
    pub(crate) fn start(&mut self) {
        self.spent = 0;
    }

    /// `n` を足す。あふれず、上限で止まる。
    pub(crate) fn charge(&mut self, n: usize) {
        self.add(n as u64);
    }

    /// 回収した量 `n` を足す。あふれず、上限で止まる。
    pub(crate) fn add(&mut self, n: u64) {
        self.spent = self.spent.saturating_add(n);
    }

    /// 書き込みの外で使った量 `n` を取っておく。画面の「まだ回収していない量」と同じく、次の書き込みの
    /// 1 歩目のあとに [`WorkMeter::collect_carried`] で数える。あふれず、上限で止まる。
    pub(crate) fn carry(&mut self, n: u64) {
        self.carried = self.carried.saturating_add(n);
    }

    /// 取っておいた量を、今の書き込みで使った量に足す。
    pub(crate) fn collect_carried(&mut self) {
        let n = std::mem::take(&mut self.carried);
        self.add(n);
    }

    /// 予算に届いたか。`budget` が `None`（予算なし）なら、いつも偽。
    pub(crate) fn reached(&self, budget: Option<u64>) -> bool {
        budget.is_some_and(|budget| self.spent >= budget)
    }

    /// 今の（直前の）書き込みで使った仕事量。
    #[cfg(test)]
    pub(crate) fn spent(&self) -> u64 {
        self.spent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_budget_is_reached_from_the_start() {
        let mut m = WorkMeter::default();
        m.start();
        assert!(m.reached(Some(0)));
        assert!(!m.reached(Some(1)));
        m.charge(1);
        assert!(m.reached(Some(1)));
    }

    #[test]
    fn no_budget_is_never_reached() {
        let mut m = WorkMeter::default();
        m.add(u64::MAX);
        m.charge(1);
        assert_eq!(m.spent(), u64::MAX);
        assert!(!m.reached(None));
        assert!(m.reached(Some(u64::MAX)));
    }

    #[test]
    fn start_clears_what_was_spent() {
        let mut m = WorkMeter::default();
        m.charge(5);
        m.start();
        assert_eq!(m.spent(), 0);
    }

    #[test]
    fn carried_work_survives_start_and_is_counted_once_when_collected() {
        let mut m = WorkMeter::default();
        m.carry(3);
        m.start();
        assert_eq!(m.spent(), 0);
        m.collect_carried();
        assert_eq!(m.spent(), 3);
        m.collect_carried();
        assert_eq!(m.spent(), 3);
    }
}
