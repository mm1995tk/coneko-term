//! 書き込み 1 回（[`super::Terminal::write_budgeted`] か [`super::Terminal::write`]）で使った仕事量の計器。
//!
//! 数え方の規則（何をいくつと数えるか）は [`crate::work`] と、画面・画像の側にある。計器は、足すことと
//! 予算に届いたかを見ることだけをする。自動応答に使えるバイト数（返答の残り枠）は別の量で、出口
//! （[`super::outbox::Outbox`]）が持つ。

/// 今の書き込みで使った仕事量。書き込みの初めに 0 にする。画面を作り直しても消えない。
#[derive(Debug, Default)]
pub(super) struct WorkMeter {
    spent: u64,
}

impl WorkMeter {
    /// 書き込みの初めに 0 にする。
    pub(super) fn start(&mut self) {
        self.spent = 0;
    }

    /// `n` を足す。あふれず、上限で止まる。
    pub(super) fn charge(&mut self, n: usize) {
        self.add(n as u64);
    }

    /// 回収した量 `n` を足す。あふれず、上限で止まる。
    pub(super) fn add(&mut self, n: u64) {
        self.spent = self.spent.saturating_add(n);
    }

    /// 予算に届いたか。`budget` が `None`（予算なし）なら、いつも偽。
    pub(super) fn reached(&self, budget: Option<u64>) -> bool {
        budget.is_some_and(|budget| self.spent >= budget)
    }

    /// 今の（直前の）書き込みで使った仕事量。
    #[cfg(test)]
    pub(super) fn spent(&self) -> u64 {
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
}
