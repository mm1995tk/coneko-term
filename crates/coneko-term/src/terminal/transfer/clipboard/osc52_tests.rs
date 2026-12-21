//! OSC 52 の状態（[`Osc52`]）の単体テスト。
//!
//! `Terminal` を通さず、型を直に動かして、出したイベントと返事を見る。シーケンスは仕様の形の文字列から
//! コーデックで読む。`Pc` の読み方と返事のバイト列の書き方はコーデックのテストが確かめるので、ここでは
//! どの場所をイベントにするか・捨てるかと、読み取りと答えの対応付けを見る。`Terminal` の入力から
//! 呼ぶ側の答えまでの流れは結合テスト（`tests/clipboard.rs`）に置く。

use coneko_term_codec::command::transfer::clipboard::{self as codec, Request};

use super::osc52::{Osc52, MAX_READS};
use super::*;

/// `52;` に続く文字列を 1 つのシーケンスとして渡す。`bell` は BEL で終わったか。
fn send(c: &mut Osc52, body: &str, bell: bool) -> Option<Output> {
    let data = format!("52;{body}");
    let command = codec::from_osc(data.as_bytes(), bell).expect("OSC 52");
    match command.request() {
        Some(Request::Selection(s)) => c.command(s, command.terminator()),
        None => None,
        Some(other) => panic!("OSC 52 として読めない: {other:?}"),
    }
}

/// 読み取りを頼み、イベントに付いた `id` を返す。
fn read(c: &mut Osc52, body: &str, bell: bool) -> String {
    match send(c, body, bell) {
        Some(Output::Event(Event::ClipboardRead { id, .. })) => id,
        other => panic!("expected a read, got {other:?}"),
    }
}

#[test]
fn write_selection_and_padding() {
    let mut c = Osc52::default();
    let mut loc = |s: &str| match send(&mut c, s, true) {
        Some(Output::Event(Event::ClipboardWrite(w))) => {
            assert_eq!(w.items.len(), 1);
            assert_eq!(w.items[0].mime, "text/plain");
            Some((w.location, w.items[0].data.clone()))
        }
        None => None,
        other => panic!("{other:?}"),
    };
    // `Pc` が空でも主のクリップボード。
    assert_eq!(
        loc(";YWI="),
        Some((ClipboardLocation::Clipboard, b"ab".to_vec()))
    );
    assert_eq!(
        loc("sc;YQ==").map(|l| l.0),
        Some(ClipboardLocation::Clipboard)
    );
    assert_eq!(loc("p;YQ==").map(|l| l.0), Some(ClipboardLocation::Primary));
    assert_eq!(loc("s;YQ==").map(|l| l.0), Some(ClipboardLocation::Primary));
    // `q`（secondary selection）が混ざっても、`c` があれば主のクリップボード。
    assert_eq!(
        loc("cq;YQ==").map(|l| l.0),
        Some(ClipboardLocation::Clipboard)
    );
    // 詰め物を省いた base64 も受ける。
    assert_eq!(
        loc("c;YWI"),
        Some((ClipboardLocation::Clipboard, b"ab".to_vec()))
    );
    // secondary selection・cut buffer だけ・知らない字・読めない base64 は捨てる。
    for bad in ["0;YQ==", "q;YQ==", "x;YQ==", "c;Y", "c;!!!!"] {
        assert_eq!(loc(bad), None, "{bad}");
    }
}

#[test]
fn ids_are_numbered_and_marked() {
    let mut c = Osc52::default();
    let a = read(&mut c, "c;?", true);
    let b = read(&mut c, "c;?", true);
    assert_ne!(a, b);
    assert!(osc52::is_osc52_id(&a) && osc52::is_osc52_id(&b));
    // OSC 5522 の `id` には `:` が入らないので、OSC 52 のものと見なさない。
    assert!(!osc52::is_osc52_id(&codec::clean_id("osc52:1")));
}

#[test]
fn a_read_is_answered_once_with_its_selection_and_terminator() {
    let mut c = Osc52::default();
    let bel = read(&mut c, "c;?", true);
    let st = read(&mut c, "p;?", false);
    // 答える順は頼みの順でなくてよい。
    assert_eq!(c.answer(&st, b"x"), b"\x1b]52;p;eA==\x1b\\");
    assert_eq!(c.answer(&bel, b"ab"), b"\x1b]52;c;YWI=\x07");
    // 2 度目の答えと、知らない `id` には何も出さない。
    assert_eq!(c.answer(&bel, b"ab"), b"");
    assert_eq!(c.answer("osc52:999", b"ab"), b"");
}

#[test]
fn answer_items_picks_text_plain() {
    let mut c = Osc52::default();
    let id = read(&mut c, "c;?", true);
    let out = c.answer_items(
        &id,
        &[
            ClipboardItem {
                mime: "image/png".into(),
                data: vec![1, 2],
            },
            ClipboardItem {
                mime: " Text/Plain ; charset=utf-8".into(),
                data: b"ab".to_vec(),
            },
        ],
    );
    assert_eq!(out, b"\x1b]52;c;YWI=\x07");
    // `text/plain` が無ければ中身の無い返事。
    let id = read(&mut c, "c;?", true);
    assert_eq!(c.answer_items(&id, &[]), b"\x1b]52;c;\x07");
}

#[test]
fn a_read_of_an_unhandled_selection_is_answered_at_once() {
    let mut c = Osc52::default();
    assert_eq!(
        send(&mut c, "0;?", true),
        Some(Output::Reply(b"\x1b]52;0;\x07".to_vec()))
    );
    assert_eq!(
        send(&mut c, "q;?", false),
        Some(Output::Reply(b"\x1b]52;q;\x1b\\".to_vec()))
    );
}

#[test]
fn the_oldest_read_is_forgotten_past_the_limit() {
    let mut c = Osc52::default();
    let first = read(&mut c, "c;?", true);
    let second = read(&mut c, "c;?", true);
    for _ in 1..MAX_READS {
        read(&mut c, "c;?", true);
    }
    assert_eq!(c.answer(&first, b""), b"");
    assert_eq!(c.answer(&second, b""), b"\x1b]52;c;\x07");
}

#[test]
fn clear_forgets_the_reads() {
    let mut c = Osc52::default();
    let id = read(&mut c, "c;?", true);
    c.clear();
    assert_eq!(c.answer(&id, b"x"), b"");
    // 通し番号は続くので、前の `id` に答えが混ざらない。
    assert_ne!(read(&mut c, "c;?", true), id);
}
