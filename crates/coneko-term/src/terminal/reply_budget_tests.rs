//! 返事の予算（ターミナルが自分で返す答えの量を、入力の量で決める）のテスト。
//!
//! 確かめることは 4 つ。
//!
//! - どんな入力を、どう区切って書いても、返事の合計が
//!   「[`REPLY_BUDGET_PER_BYTE`] × 入力の合計 + [`MAX_REPLY_BUDGET`]」を超えない。
//! - 長さ L の問い合わせへの返事は、合計が min(16 × L, 64 KiB) 以下なら、それまでに何を書いていても
//!   出る（予算を使い切った直後でも）。
//! - 返事の出口を通らない出力（キー・マウス・フォーカス・アプリケーションが答えるデータ）は、予算に
//!   関係なく出る。
//! - RIS と [`Terminal::reset`] では、予算は戻らない。

use super::{Terminal, MAX_REPLY_BUDGET, REPLY_BUDGET_PER_BYTE};
use crate::mouse::{MouseAction, MouseButton, MouseEvent};
use crate::screen::MAX_EXTRA_CURSORS;
use crate::terminal::{ClipboardWriteError, DndLocation, DndOperations};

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
            || Terminal::new(5, 20),
            b"\x1b]5522;type=write:loc=nowhere\x07",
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
    let rgb = |a: &str| a.len() == "\x1b]4;;rgb:0000/0000/0000".len() + a[4..].find(';').unwrap();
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
    // 報告と受け付けを有効にする
    t.write(b"\x1b[?1004h\x1b[?1003h\x1b[?1016h\x1b]72;t=a\x1b\\");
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
