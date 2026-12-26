//! ホストが処理しない要求への既定の応答（[`Terminal::decline`]・[`Event::unhandled_reply`]）の結合テスト。
//!
//! クリップボード・drag and drop・ファイル転送の 3 つの機能をまたいで、端末への入力からイベント、
//! 既定の応答、PTY への出力までを公開 API だけで通す。答えの形そのものは各機能のテスト
//! （`tests/clipboard.rs`・`tests/dnd.rs`、`src/semantics/external/clipboard`・`src/semantics/external/dnd`・`src/semantics/external/file_transfer` と
//! `src/driver/input.rs` の単体テスト）で検査するので、ここでは次を確かめる。
//!
//! - 要求ごとに、`EPERM`・中身の無い返事・`CANCELED`・返事無し、のどれになるか。
//! - イベントを取り出すだけでは何も返さないこと（ホストが自分で答える・あとで答える場合に二重にしない）。
//! - 予算つきの書き込みは要求ごとに戻るので、その場で答えれば、続く入力への自動の返事より先に並ぶこと。
//! - 応答の順序（呼んだ順）、宛先（OSC 52 の場所と終わりの字）、quiet の指定に従うこと。

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use coneko_term::clipboard::ClipboardItem;
use coneko_term::dnd::{
    DndEvent, DndLocation, DndOperations, DropForm, DropRequest, DropRequestKind,
};
use coneko_term::{Event, Terminal, UnhandledReply};

fn term() -> Terminal {
    Terminal::new(10, 40)
}

fn st(s: &str) -> String {
    BASE64.encode(s.as_bytes())
}

fn out(t: &mut Terminal) -> String {
    String::from_utf8(t.take_output()).unwrap()
}

/// 入力を書き、出たイベントに既定の応答を返し、出力を返す。取り出しの直後に出力が空であることも確かめる。
fn decline_all(t: &mut Terminal, input: &str) -> (Vec<Event>, String) {
    t.write(input.as_bytes());
    let events = t.take_events();
    assert_eq!(out(t), "", "取り出すだけで答えてはいけない");
    for e in &events {
        t.decline(e);
    }
    (events, out(t))
}

const BOTH: DndOperations = DndOperations {
    copy: true,
    r#move: true,
};

fn loc() -> DndLocation {
    DndLocation {
        x: 1,
        y: 2,
        pixel_x: 13,
        pixel_y: 45,
    }
}

/// ドロップを受け付けて落とすところまで進める。
fn dropped(t: &mut Terminal) {
    t.write(b"\x1b]72;t=a;text/plain\x1b\\");
    assert!(t.drop_move(loc(), &["text/plain".to_string()], BOTH));
    assert!(t.drop_drop(loc(), &["text/plain".to_string()], BOTH, false));
    t.take_events();
    out(t);
}

#[test]
fn clipboard_writes_get_eperm_or_no_reply() {
    let mut t = term();
    let (events, reply) = decline_all(
        &mut t,
        "\x1b]5522;type=write:id=w1\x1b\\\
         \x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;aGk=\x1b\\\
         \x1b]5522;type=wdata\x1b\\\
         \x1b]52;c;aGk=\x07",
    );
    assert_eq!(events.len(), 2);
    // OSC 5522 は EPERM、OSC 52 の書き込みには返事が無い。
    assert_eq!(reply, "\x1b]5522;type=write:status=EPERM:id=w1\x1b\\");
}

#[test]
fn clipboard_reads_get_eperm_or_an_empty_reply_in_order() {
    let mut t = term();
    let (events, reply) = decline_all(
        &mut t,
        "\x1b]52;p;?\x07\
         \x1b]5522;type=read:id=r1;dGV4dC9wbGFpbg==\x1b\\\
         \x1b]52;c;?\x1b\\",
    );
    assert_eq!(events.len(), 3);
    // OSC 52 は中身の無い返事で、場所（Pc）と終わりの字は頼みに合わせる。順序は呼んだ順。
    assert_eq!(
        reply,
        "\x1b]52;p;\x07\
         \x1b]5522;type=read:status=EPERM:id=r1\x1b\\\
         \x1b]52;c;\x1b\\"
    );
}

#[test]
fn a_budgeted_write_returns_at_each_request_so_answers_keep_their_order() {
    let input = b"\x1b[c\x1b]52;c;?\x07\x1b[5n\x1b]5113;ac=cancel;id=c\x07\x07\x1b]2;t\x07\x1b[c";
    let canceled = format!("\x1b]5113;ac=status;id=c;st={}\x1b\\", st("CANCELED"));

    let mut t = term();
    let (mut rest, mut reads) = (&input[..], Vec::new());
    while !rest.is_empty() {
        let n = t.write_budgeted(rest, u64::MAX);
        reads.push(n);
        rest = &rest[n..];
        for e in t.take_events() {
            t.decline(&e);
        }
    }
    // 要求（クリップボードの読み取りと、ファイル転送の取り消し）の終わりで戻る。BEL と題名では戻らない。
    assert_eq!(reads, [12, 26, 10]);
    assert_eq!(
        out(&mut t),
        format!("\x1b[?1;2c\x1b]52;c;\x07\x1b[0n{canceled}\x1b[?1;2c")
    );

    // `write` は全部を処理してから戻るので、答えは自動の返事の後ろに並ぶ。
    let mut t = term();
    t.write(input);
    for e in t.take_events() {
        t.decline(&e);
    }
    assert_eq!(
        out(&mut t),
        format!("\x1b[?1;2c\x1b[0n\x1b[?1;2c\x1b]52;c;\x07{canceled}")
    );
}

#[test]
fn the_first_drop_request_gets_eperm_and_ends_the_drop() {
    let mut t = term();
    dropped(&mut t);
    // ディレクトリの handle 5 を開いておく（ホストが 1 つ目の頼みに答えた）。
    t.write(b"\x1b]72;t=r:x=1\x1b\\");
    t.take_events();
    t.drop_data_reply(
        &DropRequest {
            drop: 1,
            kind: DropRequestKind::Data { index: 1 },
        },
        DropForm::Directory(5),
        b"a\0",
    );
    out(&mut t);
    let request = |kind| {
        Event::Dnd(Box::new(DndEvent::DropRequest(DropRequest {
            drop: 1,
            kind,
        })))
    };
    let (events, reply) = decline_all(
        &mut t,
        "\x1b]72;t=r:Y=5:x=1\x1b\\\x1b]72;t=r:Y=5\x1b\\\x1b]72;t=r:x=1\x1b\\",
    );
    assert_eq!(
        events,
        vec![
            request(DropRequestKind::DirEntry {
                handle: 5,
                index: 1
            }),
            request(DropRequestKind::DirClose { handle: 5 }),
            request(DropRequestKind::Data { index: 1 }),
        ]
    );
    // 1 つ目を断るとドロップが終わるので、ほかの頼みには何も送らない。
    assert_eq!(reply, "\x1b]72;t=R:Y=5:x=1;EPERM\x1b\\");
    assert_eq!(
        t.take_events(),
        vec![Event::Dnd(Box::new(DndEvent::DropFinished {
            operation: None
        }))]
    );
}

#[test]
fn drag_start_gets_eperm_and_the_drag_is_dropped() {
    let mut t = term();
    t.write(b"\x1b]72;t=o:x=1;1:m\x1b\\");
    assert!(t.drag_gesture(loc()));
    out(&mut t);
    let (events, reply) = decline_all(
        &mut t,
        "\x1b]72;t=o:o=1;text/plain\x1b\\\x1b]72;t=p:x=0;aGk=\x1b\\\x1b]72;t=P:x=-1\x1b\\",
    );
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::Dnd(d) if matches!(**d, DndEvent::DragStart(_)))));
    assert_eq!(reply, "\x1b]72;t=E;EPERM\x1b\\");
    // 終わったドラッグの求めを断っても、次のドラッグは断らない。
    assert!(t.drag_gesture(loc()));
    t.write(b"\x1b]72;t=o:o=1;text/plain\x1b\\\x1b]72;t=P:x=-1\x1b\\");
    out(&mut t);
    for e in &events {
        t.decline(e);
    }
    assert_eq!(out(&mut t), "");
    assert!(t.drag_started(2));
    out(&mut t);
    // ドラッグの状態は捨ててあるので、続きの答えは何も出さない。
    assert!(!t.drag_started(1));
    assert_eq!(out(&mut t), "");
}

#[test]
fn file_transfers_are_refused_and_cancels_are_acknowledged() {
    let mut t = term();
    let (_, reply) = decline_all(
        &mut t,
        "\x1b]5113;ac=send;id=s\x1b\\\
         \x1b]5113;ac=receive;id=r\x1b\\\
         \x1b]5113;ac=cancel;id=c\x1b\\\
         \x1b]5113;ac=file;id=s;fid=f;n=YQ==\x1b\\",
    );
    let refused = st("EPERM:User refused the transfer");
    assert_eq!(
        reply,
        format!(
            "\x1b]5113;ac=status;id=s;st={refused}\x1b\\\
             \x1b]5113;ac=status;id=r;st={refused}\x1b\\\
             \x1b]5113;ac=status;id=c;st={}\x1b\\",
            st("CANCELED")
        )
    );
}

#[test]
fn file_transfer_replies_follow_quiet() {
    let mut t = term();
    // q=1 は成功（CANCELED を含む）を省き、エラーは返す。q=2 はどちらも省く。
    let (_, reply) = decline_all(
        &mut t,
        "\x1b]5113;ac=send;id=a;q=1\x1b\\\
         \x1b]5113;ac=send;id=b;q=2\x1b\\",
    );
    assert_eq!(
        reply,
        format!(
            "\x1b]5113;ac=status;id=a;st={}\x1b\\",
            st("EPERM:User refused the transfer")
        )
    );
    let (_, reply) = decline_all(
        &mut t,
        "\x1b]5113;ac=cancel;id=a\x1b\\\x1b]5113;ac=cancel;id=b\x1b\\",
    );
    assert_eq!(reply, "");
}

#[test]
fn events_without_a_pending_answer_have_no_default_reply() {
    let mut t = term();
    let (events, reply) = decline_all(
        &mut t,
        "\x07\x1b]2;title\x07\x1b]99;;hello\x1b\\\x1b]99;i=1:p=?;\x1b\\\x1b]72;t=a\x1b\\",
    );
    assert!(events.len() >= 4, "{events:?}");
    assert!(events.iter().all(|e| e.unhandled_reply().is_none()));
    assert_eq!(reply, "");
}

/// ホストがあとで答えるとき、既定の応答を返さなければ答えは 1 回だけになる。既定の応答はイベントを
/// 手放したあとでも返せる。
#[test]
fn a_host_answer_or_a_later_default_is_sent_once() {
    let mut t = term();
    t.write(b"\x1b]52;c;?\x07\x1b]5522;type=read:id=r2;dGV4dC9wbGFpbg==\x1b\\");
    let events = t.take_events();
    assert_eq!(out(&mut t), "");
    let Event::ClipboardRead { id, .. } = &events[0] else {
        panic!("{events:?}");
    };
    t.clipboard_read_reply_data(
        id,
        &[ClipboardItem {
            mime: "text/plain".into(),
            data: b"hi".to_vec(),
        }],
    );
    let later = events[1].unhandled_reply();
    assert_eq!(
        later,
        Some(UnhandledReply::ClipboardRead { id: "r2".into() })
    );
    drop(events);
    t.send_unhandled_reply(&later.unwrap());
    assert_eq!(
        out(&mut t),
        "\x1b]52;c;aGk=\x07\x1b]5522;type=read:status=EPERM:id=r2\x1b\\"
    );
}
