//! クリップボード（OSC 52・5522）と通知（OSC 99）の、分けた入力・端末の上限・登録した OSC への転送のテスト。
//! 1 つの OSC の読み方と返答のバイト列は、`coneko_term_codec::command` の
//! `transfer::clipboard` と `window::notification` のテストが確かめる。

use super::{ClipboardReadRequest, ClipboardWriteError, Event, Terminal};

fn b64(s: &[u8]) -> String {
    super::transfer::clipboard::encode_base64(s)
}

/// 書いた後のイベント（`Debug` の書き方）と PTY への出力。
fn run(input: &[u8], cuts: impl IntoIterator<Item = usize>) -> (String, Vec<u8>) {
    let mut t = Terminal::new(5, 20);
    let mut from = 0;
    for cut in cuts.into_iter().chain([input.len()]) {
        t.write(&input[from..cut]);
        from = cut;
    }
    (format!("{:?}", t.take_events()), t.take_output())
}

fn events(t: &mut Terminal, input: &str) -> Vec<Event> {
    t.write(input.as_bytes());
    t.take_events()
}

/// 分けて送る書き込み・別名・不正な書き込み・読み取り・OSC 52・分けて送る通知・問い合わせを 1 つにしたもの。
const MIXED: &str = "\x1b]5522;type=write:id=w\x1b\\\
\x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;aG\x1b\\\
\x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;k=\x07\
\x1b]5522;type=walias:mime=dGV4dC9wbGFpbg==;VVRGOF9TVFJJTkc=\x1b\\\
\x1b]5522;type=wdata\x1b\\\
\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime=YQ==;!!!!\x1b\\\x1b]5522;type=wdata\x1b\\\
\x1b]5522;type=read:id=r;Lg==\x1b\\\
\x1b]52;c;aGk\x07\x1b]52;q;?\x1b\\\x1b]52;p;?\x07\
\x1b]99;i=n:d=0:t=dA==;Hel\x1b\\\x1b]99;i=n:p=body:e=1;d29y\x1b\\\
\x1b]99;i=q:p=?;\x07";

#[test]
fn split_input_gives_the_same_events_and_replies() {
    let input = MIXED.as_bytes();
    let whole = run(input, []);
    assert!(whole.0.contains("ClipboardWrite"), "{}", whole.0);
    assert!(whole.0.contains("Notification("), "{}", whole.0);
    assert!(!whole.1.is_empty());
    // 1 バイトずつ
    assert_eq!(run(input, 1..input.len()), whole);
    // どこで 2 つに分けても
    for cut in 0..=input.len() {
        assert_eq!(run(input, [cut]), whole, "{cut} で分割");
    }
}

#[test]
fn registered_clipboard_oscs_are_forwarded_without_being_assembled() {
    let mut t = Terminal::new(5, 20);
    t.register_osc(5522);
    t.register_osc(52);
    let ev = events(
        &mut t,
        "\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime=YQ==;!!!!\x1b\\\x1b]52;c;?\x07",
    );
    assert_eq!(
        ev,
        vec![
            Event::Osc {
                ident: 5522,
                data: b"type=write".to_vec()
            },
            Event::Osc {
                ident: 5522,
                data: b"type=wdata:mime=YQ==;!!!!".to_vec()
            },
            Event::Osc {
                ident: 52,
                data: b"c;?".to_vec()
            },
        ]
    );
    // 組み立てていないので、不正な書き込みの返事（EINVAL）も出ない
    assert!(t.take_output().is_empty());
    // 終わりのパケットが来ても、書き込みは始まっていない
    assert_eq!(
        events(&mut t, "\x1b]5522;type=wdata\x1b\\").len(),
        1,
        "転送だけ"
    );
}

#[test]
fn notifications_wait_for_the_last_chunk_and_registration_suppresses_them() {
    let mut t = Terminal::new(5, 20);
    assert!(events(&mut t, "\x1b]99;i=1:d=0;a\x1b\\").is_empty());
    assert!(
        events(&mut t, "\x1b]99;;\x1b\\").is_empty(),
        "題名も本文も空"
    );
    assert_eq!(events(&mut t, "\x1b]99;i=1;b\x1b\\").len(), 1);
    t.register_osc(99);
    assert_eq!(
        events(&mut t, "\x1b]99;i=2;c\x1b\\"),
        vec![Event::Osc {
            ident: 99,
            data: b"i=2;c".to_vec()
        }]
    );
}

#[test]
fn osc52_reads_waiting_for_an_answer_are_capped_at_64() {
    let mut t = Terminal::new(5, 20);
    let ids: Vec<String> = events(&mut t, &"\x1b]52;c;?\x07".repeat(65))
        .into_iter()
        .map(|e| match e {
            Event::ClipboardRead { id, .. } => id,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(ids.len(), 65);
    // いちばん古いものは忘れた
    t.clipboard_read_reply_types(&ids[0], &[]);
    assert!(t.take_output().is_empty());
    t.clipboard_read_reply_types(&ids[1], &[]);
    assert_eq!(t.take_output(), b"\x1b]52;c;\x07");
    t.clipboard_write_reply(&ids[2], Err(ClipboardWriteError::Eperm));
    assert!(
        t.take_output().is_empty(),
        "OSC 52 には書き込みの返事が無い"
    );
}

#[test]
fn read_mime_count_is_capped_at_256() {
    let mut t = Terminal::new(5, 20);
    let mimes = |n: usize| (0..n).map(|i| format!("a/{i}")).collect::<Vec<_>>();
    let read = |n: usize| {
        format!(
            "\x1b]5522;type=read;{}\x1b\\",
            b64(mimes(n).join(" ").as_bytes())
        )
    };
    match events(&mut t, &read(256)).as_slice() {
        [Event::ClipboardRead {
            request: ClipboardReadRequest::Mimes(m),
            ..
        }] => assert_eq!(m.len(), 256),
        other => panic!("{other:?}"),
    }
    assert!(events(&mut t, &read(257)).is_empty());
    assert!(t.take_output().is_empty(), "読み取りにはエラーの返事が無い");
}

#[test]
fn write_item_count_is_capped_at_256() {
    let write = |n: usize| {
        let mut s = String::from("\x1b]5522;type=write\x1b\\");
        for i in 0..n {
            s += &format!(
                "\x1b]5522;type=wdata:mime={};YQ==\x1b\\",
                b64(format!("a/{i}").as_bytes())
            );
        }
        s + "\x1b]5522;type=wdata\x1b\\"
    };
    let mut t = Terminal::new(5, 20);
    match events(&mut t, &write(256)).as_slice() {
        [Event::ClipboardWrite(w)] => assert_eq!(w.items.len(), 256),
        other => panic!("{other:?}"),
    }
    assert!(events(&mut t, &write(257)).is_empty());
    assert_eq!(t.take_output(), b"\x1b]5522;type=write:status=EFBIG\x1b\\");
}

#[test]
fn notifications_being_assembled_are_capped_at_16() {
    let mut t = Terminal::new(5, 20);
    let mut input = String::new();
    for i in 0..17 {
        input += &format!("\x1b]99;i=n{i}:d=0;t{i}\x1b\\");
    }
    assert!(events(&mut t, &input).is_empty());
    let title =
        |t: &mut Terminal, i: usize| match events(t, &format!("\x1b]99;i=n{i}:p=body;b\x1b\\"))
            .as_slice()
        {
            [Event::Notification(n)] => n.title.clone(),
            other => panic!("{other:?}"),
        };
    // 新しいものは残り、いちばん古いもの（n0）は捨てた
    assert_eq!(title(&mut t, 16), "t16");
    assert_eq!(title(&mut t, 0), "");
}

#[test]
fn notification_payload_is_capped_at_256_kib() {
    let mut t = Terminal::new(5, 20);
    let half = "x".repeat(128 * 1024);
    let ev = events(
        &mut t,
        &format!("\x1b]99;i=a:d=0;{half}\x1b\\\x1b]99;i=a:p=body;{half}\x1b\\"),
    );
    assert_eq!(ev.len(), 1, "ちょうど 256 KiB は受ける");
    let ev = events(
        &mut t,
        &format!("\x1b]99;i=a:d=0;{half}\x1b\\\x1b]99;i=a:p=body;{half}x\x1b\\"),
    );
    assert!(ev.is_empty(), "1 バイト超えは捨てる");
}
