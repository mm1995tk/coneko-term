//! ターミナルの出口。PTY へ送るバイト列、イベントの列、返答の残り枠をまとめて持つ。
//!
//! PTY へ送るバイト列には、出どころの違う 2 種類を、出た順に 1 本で入れる。
//!
//! - 自動応答（[`Outbox::reply`]・[`Outbox::reply_bytes`]）: ターミナルが入力に応じて自分で返す答え。
//!   返答の残り枠で絞る。枠に足りない答えは、途中で切ると壊れたシーケンスになるので、丸ごと捨てる。
//!   捨てても、作った長さは仕事量に数える（仕事量の欄を借用で受け取るので、数え忘れは型の上で起きない）。
//! - 呼び出し元の出力（[`Outbox::send`]・[`Outbox::send_bytes`]・[`Outbox::send_with`]）: キー・貼り付け・マウスとフォーカスの
//!   報告・アプリケーションが答えるデータ。枠を見ない。
//!
//! 枠を増やすのは入力のバイト数に応じた [`Outbox::earn`] だけ、出口を空にするのは
//! [`Outbox::take_output`] と [`Outbox::take_events`] だけ。枠を満たす操作も、溜まったものを捨てる
//! 操作も作らない。これで、RIS と [`super::Terminal::reset`] が枠を補充せず、溜まった出力とイベントを
//! 残すことを、型の上で守る。
//!
//! 出口と仕事量をいっしょに借りる [`Sink`]（返事を出す操作が受け取る）と、各機能が返した出力を
//! イベントにして出口に入れる関数（プログラムの状態・drag and drop・呼ぶ側が拾う OSC）もここに置く。

use super::Event;
use crate::semantics::external::dnd::DndEvent;
use crate::semantics::external::program_status::ProgramStatusChange;
use crate::support::work::WorkMeter;
use terminal_specs::WriteSequence;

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

    /// 自動応答のバイト列を入れる。枠に足りなければ丸ごと捨てる。作った返答の長さ（捨てた分も含む）を返す。
    /// 仕事量に数えるのは呼ぶ側（出口は返答の残り枠だけを扱い、仕事量は知らない）。
    #[must_use = "返答の長さは仕事量に数える"]
    pub(super) fn reply_bytes(&mut self, bytes: &[u8]) -> usize {
        if self.budget.spend(bytes.len()) {
            self.output.extend_from_slice(bytes);
        }
        bytes.len()
    }

    /// 自動応答を、出口の末尾に直接書いて入れる。枠に足りなければ書いた分を切り詰めて捨てる。
    /// 書いた長さ（捨てた分も含む）を返す。仕事量に数えるのは呼ぶ側。
    #[must_use = "返答の長さは仕事量に数える"]
    pub(super) fn reply(&mut self, reply: &impl WriteSequence) -> usize {
        let start = self.output.len();
        reply.write(&mut self.output);
        let len = self.output.len() - start;
        if !self.budget.spend(len) {
            self.output.truncate(start);
        }
        len
    }

    /// 呼び出し元の出力を、出口の末尾に直接書いて入れる。枠は見ない。
    pub(super) fn send(&mut self, value: &impl WriteSequence) {
        value.write(&mut self.output);
    }

    /// 呼び出し元の出力のバイト列を入れる。枠は見ない。
    pub(super) fn send_bytes(&mut self, bytes: &[u8]) {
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

    /// 溜まっているイベントのうち、古いほうの `n` 個より後ろ。
    #[inline]
    pub(super) fn events_after(&self, n: usize) -> &[Event] {
        &self.events[n..]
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

/// 出口と仕事量を借りたもの。返事を出す操作が受け取る。返事は、捨てるときも作った長さを仕事量に数える
/// ので、2 つを一緒に借りる。
pub(super) struct Sink<'a> {
    pub(super) outbox: &'a mut Outbox,
    pub(super) work: &'a mut WorkMeter,
}

/// 入出力の係の状態（`State`）の出口と仕事量だけを借りて [`Sink`] にする。マクロなのは、ほかの項目と同時に借りるため
/// （メソッドにすると `State` 全体を借りてしまう）。
macro_rules! sink {
    ($state:expr) => {
        $crate::driver::outbox::Sink {
            outbox: &mut $state.outbox,
            work: &mut $state.work,
        }
    };
}
pub(super) use sink;

impl Sink<'_> {
    /// 入力への返事（自動応答）のバイト列を出口に入れる（[`Outbox::reply_bytes`]）。返答の残り枠に足りなければ、
    /// その返事は丸ごと捨てる。捨てる返事も、作った長さを仕事量に数える。呼ぶ側が起こした出力
    /// （キー・マウス・フォーカス・アプリケーションが答えるデータ）は、[`Outbox::send`] で入れる。
    pub(super) fn reply_bytes(&mut self, bytes: &[u8]) {
        let len = self.outbox.reply_bytes(bytes);
        self.work.charge(len);
    }

    /// 入力への返事（自動応答）を、出口の末尾に直接書いて入れる（[`Outbox::reply`]）。
    /// 枠に足りなければ書いた分を捨て、捨てても書いた長さを仕事量に数える。
    pub(super) fn reply(&mut self, reply: &impl WriteSequence) {
        let len = self.outbox.reply(reply);
        self.work.charge(len);
    }

    /// イベントを入れる。
    pub(super) fn push_event(&mut self, event: Event) {
        self.outbox.push_event(event);
    }
}

/// プログラムの状態の記録の変化（[`crate::semantics::external::program_status`] が返したもの）を、イベントにして出口に入れる。
pub(super) fn push_program_status(outbox: &mut Outbox, changes: Vec<ProgramStatusChange>) {
    for c in changes {
        outbox.push_event(Event::ProgramStatus(Box::new(c)));
    }
}

/// drag and drop（OSC 72）の状態が返したイベントを、イベントの列へ入れる。PTY からの入力のあとと、リセットのあとに呼ぶ。
pub(super) fn push_dnd_events(outbox: &mut Outbox, events: impl IntoIterator<Item = DndEvent>) {
    for ev in events {
        outbox.push_event(Event::Dnd(Box::new(ev)));
    }
}

/// 呼ぶ側が OSC の番号 `ident` を登録していれば（`register_osc`）、`text`（最初の `;` の後ろ）を
/// [`Event::Osc`] にして出し、真を返す。
pub(super) fn forward_osc(handlers: &[u32], outbox: &mut Outbox, ident: u32, text: &[u8]) -> bool {
    if !handlers.contains(&ident) {
        return false;
    }
    outbox.push_event(Event::Osc {
        ident,
        data: text.to_vec(),
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::Terminal;
    use crate::semantics::external::clipboard::ClipboardWriteError;
    use crate::semantics::external::dnd::{DndLocation, DndOperations};
    use crate::semantics::input::mouse::{MouseAction, MouseButton, MouseEvent};
    use crate::terminal::screen::MAX_EXTRA_CURSORS;

    /// そのまま書き出すバイト列。
    struct Raw<'a>(&'a [u8]);

    impl WriteSequence for Raw<'_> {
        fn write(&self, out: &mut impl Extend<u8>) {
            out.extend(self.0.iter().copied());
        }
    }

    #[test]
    fn reply_over_budget_is_dropped_whole_but_its_length_is_returned() {
        let mut o = Outbox::default();
        o.exhaust_reply_budget();
        o.earn(1);
        assert_eq!(
            o.reply_bytes(&[b'x'; REPLY_BUDGET_PER_BYTE + 1]),
            REPLY_BUDGET_PER_BYTE + 1
        );
        assert!(o.take_output().is_empty());
        assert_eq!(o.reply_budget(), REPLY_BUDGET_PER_BYTE);
        assert_eq!(
            o.reply_bytes(&[b'y'; REPLY_BUDGET_PER_BYTE]),
            REPLY_BUDGET_PER_BYTE
        );
        assert_eq!(o.take_output(), vec![b'y'; REPLY_BUDGET_PER_BYTE]);
        assert_eq!(o.reply_budget(), 0);
    }

    #[test]
    fn written_reply_over_budget_is_truncated_but_its_length_is_returned() {
        let mut o = Outbox::default();
        o.send_bytes(b"key");
        o.exhaust_reply_budget();
        o.earn(1);
        let len = o.reply(&Raw(&[b'x'; REPLY_BUDGET_PER_BYTE + 1]));
        assert_eq!(len, REPLY_BUDGET_PER_BYTE + 1);
        assert_eq!(o.reply_budget(), REPLY_BUDGET_PER_BYTE);
        assert_eq!(o.reply(&Raw(b"ok")), 2);
        assert_eq!(o.take_output(), b"keyok");
    }

    #[test]
    fn send_ignores_budget_and_keeps_order() {
        let mut o = Outbox::default();
        o.exhaust_reply_budget();
        o.earn(1);
        o.send_bytes(b"a");
        assert_eq!(o.reply_bytes(b"b"), 1);
        o.send_with(|buf| buf.extend_from_slice(&[b'c'; 100]));
        assert_eq!(o.reply(&Raw(b"d")), 1);
        let mut want = b"ab".to_vec();
        want.extend_from_slice(&[b'c'; 100]);
        want.push(b'd');
        assert_eq!(o.take_output(), want);
        assert!(o.take_output().is_empty());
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

    // ---- 端末を通した返事の予算 ----
    //
    // 端末が自分で返す答えの量を、入力の量で決める。確かめることは 4 つ。
    //
    // - どんな入力を、どう区切って書いても、返事の合計が
    //   「`REPLY_BUDGET_PER_BYTE` × 入力の合計 + `MAX_REPLY_BUDGET`」を超えない。
    // - 長さ L の問い合わせへの返事は、合計が min(16 × L, 64 KiB) 以下なら、それまでに何を書いていても
    //   出る（予算を使い切った直後でも）。
    // - 返事の出口を通らない出力（キー・マウス・フォーカス・アプリケーションが答えるデータ）は、予算に
    //   関係なく出る。
    // - RIS と `Terminal::reset` では、予算は戻らない。
    //
    // 枠の大きさと枠を使い切る道具は公開しないため、結合テストではなくここで確かめる。

    /// 追加のカーソルを画面いっぱい（上限まで）に置く入力。
    const FILL_CURSORS: &[u8] = b"\x1b[>1;4 q";
    /// 追加のカーソルの一覧の問い合わせ。
    const LIST_CURSORS: &[u8] = b"\x1b[>100 q";

    /// 返事の合計が守る上限。
    fn limit(input: usize) -> usize {
        REPLY_BUDGET_PER_BYTE * input + MAX_REPLY_BUDGET
    }

    /// 追加のカーソルを上限まで置いたターミナル。出口と予算は、置いたあとの状態のまま。
    fn with_cursors() -> Terminal {
        let mut t = Terminal::new(50, 200);
        t.write(FILL_CURSORS);
        assert_eq!(t.screen().extra_cursors.len(), MAX_EXTRA_CURSORS);
        t
    }

    /// 追加のカーソルを上限まで置いたときの、一覧の問い合わせ 1 つへの返事。
    fn list_reply() -> Vec<u8> {
        let mut t = with_cursors();
        t.take_output();
        t.write(LIST_CURSORS);
        t.take_output()
    }

    /// いろいろな問い合わせを混ぜた入力。
    fn mixed_queries(n: usize) -> Vec<u8> {
        let parts: [&[u8]; 8] = [
            LIST_CURSORS,
            b"\x1b[c",
            b"\x1b[>c",
            b"\x1b[5n",
            b"\x1b[6n",
            b"\x1b]7501;?\x07",
            b"\x1b]4;1;?;2;?;3;?\x07",
            LIST_CURSORS,
        ];
        let mut out = Vec::new();
        for i in 0..n {
            out.extend_from_slice(parts[i % parts.len()]);
        }
        out
    }

    /// `input` を `chunk` バイトずつ `write` し、出た返事の合計を返す。
    fn replies_in_chunks(t: &mut Terminal, input: &[u8], chunk: usize) -> usize {
        let mut total = 0;
        for part in input.chunks(chunk) {
            t.write(part);
            total += t.take_output().len();
        }
        total
    }

    /// `input` を、仕事量の予算 `budget` の `write_budgeted` で書き切り、出た返事の合計を返す。
    fn replies_budgeted(t: &mut Terminal, input: &[u8], budget: u64) -> usize {
        let mut total = 0;
        let mut rest = input;
        while !rest.is_empty() || t.write_pending() {
            let n = t.write_budgeted(rest, budget);
            rest = &rest[n..];
            total += t.take_output().len();
        }
        total
    }

    #[test]
    fn replies_stay_within_the_input_bound_however_the_input_is_split() {
        let inputs = [LIST_CURSORS.repeat(4096), mixed_queries(4096)];
        for input in &inputs {
            let mut whole = FILL_CURSORS.to_vec();
            whole.extend_from_slice(input);
            for chunk in [1, 7, 4096, 64 * 1024, whole.len()] {
                let mut t = Terminal::new(50, 200);
                let got = replies_in_chunks(&mut t, &whole, chunk);
                assert!(got <= limit(whole.len()), "chunk {chunk}: {got}");
                // 予算が尽きるまでは、返事が出ている
                assert!(got > MAX_REPLY_BUDGET / 2, "chunk {chunk}: {got}");
            }
            for budget in [0, 1, 100, 16 * 1024] {
                let mut t = Terminal::new(50, 200);
                let got = replies_budgeted(&mut t, &whole, budget);
                assert!(got <= limit(whole.len()), "budget {budget}: {got}");
            }
        }
    }

    #[test]
    fn every_reply_is_whole() {
        let mut t = with_cursors();
        t.take_output();
        t.write(&LIST_CURSORS.repeat(4096));
        let out = t.take_output();
        let one = list_reply();
        assert!(!out.is_empty());
        // 出たのは、一覧の返事を丸ごといくつか（途中で切れた返事は無い）
        assert_eq!(out.len() % one.len(), 0);
        assert!(out.chunks(one.len()).all(|c| c == one.as_slice()));
    }

    #[test]
    fn the_budget_comes_back_with_more_input() {
        let mut t = with_cursors();
        t.exhaust_reply_budget();
        t.write(LIST_CURSORS);
        assert!(t.take_output().is_empty());
        // 一覧の返事に足りる入力を書けば、また返る
        let one = list_reply();
        t.write(&vec![b'a'; one.len() / REPLY_BUDGET_PER_BYTE + 1]);
        t.write(LIST_CURSORS);
        assert_eq!(t.take_output(), one);
    }

    #[test]
    fn the_budget_is_capped() {
        let mut t = Terminal::new(5, 20);
        assert_eq!(t.reply_budget(), MAX_REPLY_BUDGET);
        t.write(&vec![b'a'; 100_000]);
        assert_eq!(t.reply_budget(), MAX_REPLY_BUDGET);
        t.exhaust_reply_budget();
        t.write(b"abc");
        assert_eq!(t.reply_budget(), 3 * REPLY_BUDGET_PER_BYTE);
    }

    /// 予算を使い切った直後に `query` を書いても、答えが出る。答えは `query` の長さの 16 倍以下。
    fn answered_after_exhaustion(t: &mut Terminal, query: &[u8]) -> Vec<u8> {
        t.take_output();
        t.exhaust_reply_budget();
        t.write(query);
        let out = t.take_output();
        assert!(
            !out.is_empty(),
            "no reply to {:?}",
            String::from_utf8_lossy(query)
        );
        assert!(
            out.len() <= REPLY_BUDGET_PER_BYTE * query.len(),
            "{:?}: {}",
            String::from_utf8_lossy(query),
            out.len()
        );
        out
    }

    #[test]
    fn short_replies_are_never_dropped() {
        let queries: &[&[u8]] = &[
            b"\x1b[c",
            b"\x1b[>c",
            b"\x1b[5n",
            b"\x1b[6n",
            b"\x1b[?6n",
            b"\x1b[?25$p",
            b"\x1b[4$p",
            b"\x1b[#R",
            b"\x1b[?u",
            b"\x1b[> q",
            b"\x1b]10;?\x07",
            b"\x1b]11;?\x1b\\",
            b"\x1b]12;?\x07",
            b"\x1b]4;1;?\x07",
            b"\x1b]21;foreground=?\x07",
            b"\x1b]22;?__current__\x07",
            b"\x1b]7501;?\x07",
            b"\x1b_Ga=q,i=31,s=1,v=2,t=d,f=24;AAAAAAAA\x1b\\",
        ];
        for q in queries {
            let mut t = with_cursors();
            answered_after_exhaustion(&mut t, q);
        }
    }

    #[test]
    fn short_replies_are_never_dropped_whatever_came_before() {
        // 一覧の問い合わせで予算を使い切ったあとでも
        let mut t = with_cursors();
        t.write(&LIST_CURSORS.repeat(64));
        t.take_output();
        assert!(t.reply_budget() < list_reply().len());
        t.write(b"\x1b[c");
        assert_eq!(t.take_output(), b"\x1b[?1;2c");
        t.write(LIST_CURSORS);
        assert!(t.take_output().is_empty());
        // 1 回の書き込みで、出口に 1 MiB を超えて溜まっても
        let mut t = Terminal::new(5, 20);
        let n = 200_000;
        t.write(&b"\x1b[c".repeat(n));
        assert_eq!(t.take_output(), b"\x1b[?1;2c".repeat(n));
    }

    /// `query` を処理させるバイト（BEL、または ST の `ESC`）の前で予算を 0 にしてから書き終えると、
    /// 答えは出ない。答えが、その残りのバイトで増える予算より長いときに使う。
    fn dropped_without_budget(t: &mut Terminal, query: &[u8], answer: &[u8]) {
        t.take_output();
        let tail = if query.ends_with(b"\x1b\\") { 2 } else { 1 };
        assert!(answer.len() > REPLY_BUDGET_PER_BYTE * tail);
        let (head, last) = query.split_at(query.len() - tail);
        t.write(head);
        t.exhaust_reply_budget();
        t.write(last);
        assert!(
            t.take_output().is_empty(),
            "{:?}",
            String::from_utf8_lossy(query)
        );
    }

    const LOC: DndLocation = DndLocation {
        x: 1,
        y: 1,
        pixel_x: 13,
        pixel_y: 25,
    };

    const BOTH: DndOperations = DndOperations {
        copy: true,
        r#move: true,
    };

    /// OSC 72 で受け付けて、ドラッグが窓の上にあるターミナル。
    fn accepting_drop() -> Terminal {
        let mut t = Terminal::new(10, 40);
        t.write(b"\x1b]72;t=a\x1b\\");
        t.take_events();
        assert!(t.drop_move(LOC, &["text/plain".to_string()], BOTH));
        t
    }

    /// OSC 72 で、ドラッグを申し出たターミナル。
    fn offering_drag() -> Terminal {
        let mut t = Terminal::new(10, 40);
        t.write(b"\x1b]72;t=o:x=1;1:machine\x1b\\");
        t.take_events();
        assert!(t.drag_gesture(LOC));
        t.write(b"\x1b]72;t=o:o=1;text/plain\x1b\\");
        t
    }

    type OtherPathCase = (fn() -> Terminal, &'static [u8], &'static [u8]);

    /// 返事の出口（`State::reply`）を通らずに出口へ書いていた経路（OSC 72・OSC 5522・OSC 52・
    /// kitty graphics）の答え。前の準備と、問い合わせと、答え。
    fn other_path_cases() -> Vec<OtherPathCase> {
        vec![
            (
                || Terminal::new(10, 40),
                b"\x1b]72;t=q:i=1234567\x07",
                b"\x1b]72;t=q:i=1234567\x1b\\",
            ),
            (
                accepting_drop,
                b"\x1b]72;t=r:x=1\x07",
                b"\x1b]72;t=R:x=1;EPERM\x1b\\",
            ),
            (
                offering_drag,
                b"\x1b]72;t=p:x=1;eA==\x07",
                b"\x1b]72;t=E;EINVAL\x1b\\",
            ),
            (
                || {
                    let mut t = Terminal::new(5, 20);
                    t.write(b"\x1b]5522;type=write\x07");
                    t
                },
                b"\x1b]5522;type=walias\x07",
                b"\x1b]5522;type=write:status=EINVAL\x1b\\",
            ),
            (
                || Terminal::new(5, 20),
                b"\x1b]52;0000000000;?\x07",
                b"\x1b]52;0000000000;\x07",
            ),
            (
                || Terminal::new(5, 20),
                b"\x1b_Ga=q,i=1234567,s=1,v=2,t=d,f=99;AAAAAAAA\x1b\\",
                b"\x1b_Gi=1234567;EINVAL:unknown format\x1b\\",
            ),
        ]
    }

    #[test]
    fn replies_from_other_paths_are_never_dropped() {
        for (setup, query, answer) in other_path_cases() {
            let mut t = setup();
            assert_eq!(answered_after_exhaustion(&mut t, query), answer);
        }
    }

    #[test]
    fn replies_from_other_paths_use_the_budget() {
        for (setup, query, answer) in other_path_cases() {
            let mut t = setup();
            dropped_without_budget(&mut t, query, answer);
        }
    }

    #[test]
    fn a_long_query_drops_only_what_does_not_fit() {
        // 1 つの OSC 4 に、色の問い合わせをたくさん並べる
        let n = 8000;
        let mut q = b"\x1b]4".to_vec();
        for i in 0..n {
            q.extend_from_slice(format!(";{};?", i % 256).as_bytes());
        }
        q.extend_from_slice(b"\x1b\\");
        let mut t = Terminal::new(5, 20);
        t.write(&q);
        let out = t.take_output();
        assert!(out.len() <= MAX_REPLY_BUDGET.min(REPLY_BUDGET_PER_BYTE * q.len()));
        // 丸ごとの返事だけが出る。予算が尽きるまでは、問い合わせの順に全部が出る
        let text = String::from_utf8(out).unwrap();
        let answers: Vec<&str> = text.split_terminator("\x1b\\").collect();
        assert!(
            answers.len() > 100 && answers.len() < n,
            "{}",
            answers.len()
        );
        let rgb =
            |a: &str| a.len() == "\x1b]4;;rgb:0000/0000/0000".len() + a[4..].find(';').unwrap();
        assert!(answers
            .iter()
            .all(|a| a.starts_with("\x1b]4;") && a.contains(";rgb:") && rgb(a)));
        let answered = MAX_REPLY_BUDGET / "\x1b]4;255;rgb:0000/0000/0000\x1b\\".len();
        for (i, a) in answers.iter().take(answered).enumerate() {
            assert!(
                a.starts_with(&format!("\x1b]4;{};rgb:", i % 256)),
                "{i} {a:?}"
            );
        }
    }

    #[test]
    fn output_outside_the_budget_is_never_dropped() {
        let mut t = Terminal::new(10, 40);
        // 報告と受け付けを有効にし、クリップボードへの書き込みとファイル転送の取り消しを答え待ちにする
        t.write(b"\x1b[?1004h\x1b[?1003h\x1b[?1016h\x1b]72;t=a\x1b\\");
        t.write(b"\x1b]5522;type=write:id=w\x1b\\\x1b]5522;type=wdata\x1b\\");
        t.write(b"\x1b]5113;ac=cancel;id=f\x1b\\");
        t.take_output();
        t.take_events();
        t.exhaust_reply_budget();

        let big = vec![b'x'; 2 * MAX_REPLY_BUDGET];
        t.queue_output(&big);
        assert_eq!(t.take_output(), big);

        t.set_focus(true);
        t.set_focus(false);
        assert_eq!(t.take_output(), b"\x1b[I\x1b[O");

        let ev = MouseEvent {
            button: MouseButton::Left,
            action: MouseAction::Press,
            col: 1,
            row: 1,
            x: 13,
            y: 25,
            shift: false,
            alt: false,
            ctrl: false,
        };
        assert!(t.report_mouse(&ev));
        assert!(!t.take_output().is_empty());
        assert!(t.report_mouse_leave());
        assert_eq!(t.take_output(), b"\x1b[<163;0;0M");

        t.clipboard_write_reply("w", Err(ClipboardWriteError::Eio));
        assert!(!t.take_output().is_empty());
        t.notification_closed("n");
        assert!(!t.take_output().is_empty());
        t.file_transfer_canceled("f");
        assert!(!t.take_output().is_empty());
        assert!(t.drop_move(LOC, &["text/plain".to_string()], BOTH));
        assert!(!t.take_output().is_empty());
        assert_eq!(t.reply_budget(), 0);
    }

    #[test]
    fn reset_does_not_refill_the_budget() {
        let mut t = Terminal::new(5, 20);
        t.exhaust_reply_budget();
        t.write(b"\x1bc");
        assert_eq!(t.reply_budget(), 2 * REPLY_BUDGET_PER_BYTE);
        t.reset();
        assert_eq!(t.reply_budget(), 2 * REPLY_BUDGET_PER_BYTE);
    }
}
