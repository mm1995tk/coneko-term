//! ターミナルの出口。PTY へ送るバイト列、イベントの列、返答の残り枠をまとめて持つ。
//!
//! PTY へ送るバイト列には、出どころの違う 2 種類を、出た順に 1 本で入れる。
//!
//! - 自動応答（[`Outbox::reply`]・[`Outbox::reply_with`]）: ターミナルが入力に応じて自分で返す答え。
//!   返答の残り枠で絞る。枠に足りない答えは、途中で切ると壊れたシーケンスになるので、丸ごと捨てる。
//!   捨てても、作った長さは仕事量に数える（仕事量の欄を借用で受け取るので、数え忘れは型の上で起きない）。
//! - 呼び出し元の出力（[`Outbox::send`]・[`Outbox::send_with`]）: キー・貼り付け・マウスとフォーカスの
//!   報告・アプリケーションが答えるデータ。枠を見ない。
//!
//! 枠を増やすのは入力のバイト数に応じた [`Outbox::earn`] だけ、出口を空にするのは
//! [`Outbox::take_output`] と [`Outbox::take_events`] だけ。枠を満たす操作も、溜まったものを捨てる
//! 操作も作らない。これで、RIS と [`super::Terminal::reset`] が枠を補充せず、溜まった出力とイベントを
//! 残すことを、型の上で守る。

use super::Event;

/// 入力 1 バイトで増える、返答の残り枠のバイト数。
pub(super) const REPLY_BUDGET_PER_BYTE: usize = 16;

/// 返答の残り枠の上限（使わなかった分を持ち越せる量）。初めの枠もこの値。
pub(super) const MAX_REPLY_BUDGET: usize = 64 * 1024;

/// 返答の残り枠。自動応答に、いま使ってよいバイト数。
#[derive(Debug)]
struct ReplyBudget {
    left: usize,
}

impl Default for ReplyBudget {
    fn default() -> Self {
        ReplyBudget {
            left: MAX_REPLY_BUDGET,
        }
    }
}

impl ReplyBudget {
    /// 入力 `n` バイトぶん増やす。[`MAX_REPLY_BUDGET`] で止まる。
    fn earn(&mut self, n: usize) {
        self.left = self
            .left
            .saturating_add(n.saturating_mul(REPLY_BUDGET_PER_BYTE))
            .min(MAX_REPLY_BUDGET);
    }

    /// `n` バイトを使えれば使って `true`。足りなければ何も使わず `false`。
    fn spend(&mut self, n: usize) -> bool {
        if n > self.left {
            return false;
        }
        self.left -= n;
        true
    }
}

/// ターミナルの出口。
#[derive(Debug, Default)]
pub(super) struct Outbox {
    /// PTY へ送るバイト列。自動応答と呼び出し元の出力が、出た順に入っている。
    output: Vec<u8>,
    /// 呼ぶ側へ渡すイベント。古い順。
    events: Vec<Event>,
    budget: ReplyBudget,
}

impl Outbox {
    /// 入力 `n` バイトぶん、返答の残り枠を増やす。
    pub(super) fn earn(&mut self, n: usize) {
        self.budget.earn(n);
    }

    /// 自動応答を入れる。`bytes` の長さを `spent` に足してから、枠に足りなければ丸ごと捨てる。
    pub(super) fn reply(&mut self, spent: &mut u64, bytes: &[u8]) {
        *spent = spent.saturating_add(bytes.len() as u64);
        if self.budget.spend(bytes.len()) {
            self.output.extend_from_slice(bytes);
        }
    }

    /// 自動応答を、出口の末尾へ `write` に直接書かせて入れる。書いた長さを `spent` に足してから、
    /// 枠に足りなければ書いた分を切り詰めて捨てる。
    pub(super) fn reply_with(&mut self, spent: &mut u64, write: impl FnOnce(&mut Vec<u8>)) {
        let start = self.output.len();
        write(&mut self.output);
        let len = self.output.len() - start;
        *spent = spent.saturating_add(len as u64);
        if !self.budget.spend(len) {
            self.output.truncate(start);
        }
    }

    /// 呼び出し元の出力を入れる。枠は見ない。
    pub(super) fn send(&mut self, bytes: &[u8]) {
        self.output.extend_from_slice(bytes);
    }

    /// 呼び出し元の出力を、出口の末尾へ `write` に直接書かせて入れる。枠は見ない。
    pub(super) fn send_with<R>(&mut self, write: impl FnOnce(&mut Vec<u8>) -> R) -> R {
        write(&mut self.output)
    }

    /// イベントを入れる。
    pub(super) fn push_event(&mut self, event: Event) {
        self.events.push(event);
    }

    /// PTY へ送るバイト列を取り出す。出口は空になる。
    pub(super) fn take_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.output)
    }

    /// 溜まったイベントを取り出す。列は空になる。
    pub(super) fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// 返答の残り枠。
    #[cfg(test)]
    pub(super) fn reply_budget(&self) -> usize {
        self.budget.left
    }

    /// 返答の残り枠を 0 にする（テスト用）。
    #[cfg(test)]
    pub(super) fn exhaust_reply_budget(&mut self) {
        self.budget.left = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_over_budget_is_dropped_whole_but_counted() {
        let mut o = Outbox::default();
        o.exhaust_reply_budget();
        o.earn(1);
        let mut spent = 0;
        o.reply(&mut spent, &[b'x'; REPLY_BUDGET_PER_BYTE + 1]);
        assert!(o.take_output().is_empty());
        assert_eq!(spent, REPLY_BUDGET_PER_BYTE as u64 + 1);
        assert_eq!(o.reply_budget(), REPLY_BUDGET_PER_BYTE);
        o.reply(&mut spent, &[b'y'; REPLY_BUDGET_PER_BYTE]);
        assert_eq!(o.take_output(), vec![b'y'; REPLY_BUDGET_PER_BYTE]);
        assert_eq!(o.reply_budget(), 0);
    }

    #[test]
    fn reply_with_over_budget_is_truncated_but_counted() {
        let mut o = Outbox::default();
        o.send(b"key");
        o.exhaust_reply_budget();
        o.earn(1);
        let mut spent = 0;
        o.reply_with(&mut spent, |buf| {
            buf.extend_from_slice(&[b'x'; REPLY_BUDGET_PER_BYTE + 1])
        });
        assert_eq!(spent, REPLY_BUDGET_PER_BYTE as u64 + 1);
        assert_eq!(o.reply_budget(), REPLY_BUDGET_PER_BYTE);
        o.reply_with(&mut spent, |buf| buf.extend_from_slice(b"ok"));
        assert_eq!(o.take_output(), b"keyok");
        assert_eq!(spent, REPLY_BUDGET_PER_BYTE as u64 + 3);
    }

    #[test]
    fn send_ignores_budget_and_keeps_order() {
        let mut o = Outbox::default();
        o.exhaust_reply_budget();
        o.earn(1);
        let mut spent = 0;
        o.send(b"a");
        o.reply(&mut spent, b"b");
        o.send_with(|buf| buf.extend_from_slice(&[b'c'; 100]));
        o.reply_with(&mut spent, |buf| buf.push(b'd'));
        let mut want = b"ab".to_vec();
        want.extend_from_slice(&[b'c'; 100]);
        want.push(b'd');
        assert_eq!(o.take_output(), want);
        assert!(o.take_output().is_empty());
        assert_eq!(spent, 2);
    }

    #[test]
    fn earn_stops_at_max() {
        let mut o = Outbox::default();
        assert_eq!(o.reply_budget(), MAX_REPLY_BUDGET);
        o.earn(usize::MAX);
        assert_eq!(o.reply_budget(), MAX_REPLY_BUDGET);
    }

    #[test]
    fn events_keep_order_and_empty_after_take() {
        let mut o = Outbox::default();
        o.push_event(Event::Bell);
        o.push_event(Event::Title("t".into()));
        assert_eq!(o.take_events(), vec![Event::Bell, Event::Title("t".into())]);
        assert!(o.take_events().is_empty());
    }
}
