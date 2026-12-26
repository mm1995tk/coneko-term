//! 通知（kitty の desktop notifications、OSC 99）の検査。塊の組み立てと通知のイベント、上限、登録した OSC への
//! 転送、呼ぶ側の答えのバイト列を見る。命令の読み取りと返答の書き出しは `src/protocols/external/notification.rs` の
//! 単体テストが確かめる。

use super::*;
use coneko_term::notification::{Actions, Notification, NotificationSupport, When};
use coneko_term::Event;

/// 新しい端末に `input` を書き、端末と出たイベントを返す。
fn events(input: &str) -> (Terminal, Vec<Event>) {
    let mut t = Terminal::new(5, 20);
    t.write(input.as_bytes());
    let ev = t.take_events();
    (t, ev)
}

/// `input` を書いて出た、ただ 1 つの通知。
fn one(input: &str) -> Notification {
    match events(input).1.as_slice() {
        [Event::Notification(n)] => (**n).clone(),
        other => panic!("expected one notification, got {other:?}"),
    }
}

/// 題名だけの通知は、ほかの項目を既定の値にした 1 つのイベントになる。
#[test]
fn simple_title() {
    let n = one("\x1b]99;;Hello world\x1b\\");
    assert_eq!(n.title, "Hello world");
    assert_eq!(n.body, "");
    assert_eq!(n.id, "");
    assert_eq!(n.actions, Actions::default());
    assert_eq!(n.when, When::Always);
    assert_eq!(n.urgency, None);
}

/// 題名は `;` を含んでよく、BEL で終わってもよい。
#[test]
fn title_may_contain_semicolon_and_bel_terminates() {
    assert_eq!(one("\x1b]99;;a;b\x07").title, "a;b");
}

/// `d=0` で分けた題名と本文は、そろったところで 1 つのイベントになる（仕様の例）。
#[test]
fn chunked_title_and_body_make_one_event() {
    // 仕様の例: 題名を d=0 で送り、本文で終わる。
    let (_, ev) = events("\x1b]99;i=1:d=0;Hello\x1b\\\x1b]99;i=1:p=body;This is a body\x1b\\");
    assert_eq!(ev.len(), 1);
    let Event::Notification(n) = &ev[0] else {
        panic!()
    };
    assert_eq!((n.id.as_str(), n.title.as_str()), ("1", "Hello"));
    assert_eq!(n.body, "This is a body");
}

/// `d=0` の塊だけでは、まだイベントにしない。
#[test]
fn no_event_until_done() {
    assert!(events("\x1b]99;i=1:d=0;Hel\x1b\\").1.is_empty());
}

/// 題名の塊は、つないで 1 つの題名にする。
#[test]
fn title_chunks_are_concatenated() {
    let n = one("\x1b]99;i=a:d=0;Hel\x1b\\\x1b]99;i=a:d=0;lo \x1b\\\x1b]99;i=a;world\x1b\\");
    assert_eq!(n.title, "Hello world");
}

/// `i=` の無い塊どうしも、1 つの通知に組み立てる。
#[test]
fn chunks_without_id_are_one_notification() {
    let n = one("\x1b]99;d=0;Hel\x1b\\\x1b]99;;lo\x1b\\");
    assert_eq!(n.title, "Hello");
}

/// `i=` の違う塊を交互に送っても、通知ごとに分けて組み立てる。
#[test]
fn interleaved_ids_stay_separate() {
    let (_, ev) = events("\x1b]99;i=a:d=0;A\x1b\\\x1b]99;i=b;B\x1b\\\x1b]99;i=a;1\x1b\\");
    let titles: Vec<_> = ev
        .iter()
        .map(|e| match e {
            Event::Notification(n) => n.title.clone(),
            _ => panic!(),
        })
        .collect();
    assert_eq!(titles, ["B", "A1"]);
}

/// 各キーの値が、通知のイベントの項目になる。
#[test]
fn keys_are_read() {
    let n = one(
        "\x1b]99;i=x:u=2:a=-focus,report:o=unfocused:c=1:w=500:s=aW5mbw==:g=ic1:f=a2l0dHk=:t=aW0=:n=Zm9v;hi\x1b\\",
    );
    assert_eq!(n.id, "x");
    assert_eq!(n.urgency, Some(2));
    assert_eq!(
        n.actions,
        Actions {
            focus: false,
            report: true
        }
    );
    assert_eq!(n.when, When::Unfocused);
    assert!(n.report_close);
    assert_eq!(n.timeout, Some(500));
    assert_eq!(n.sound.as_deref(), Some("info"));
    assert_eq!(n.icon_cache_id.as_deref(), Some("ic1"));
    assert_eq!(n.app_name.as_deref(), Some("kitty"));
    assert_eq!(n.types, ["im"]);
    assert_eq!(n.icon_names, ["foo"]);
}

/// `e=1` の中身は base64 として戻す。`e` の無い塊は、前の塊と同じに読む。
#[test]
fn base64_payload() {
    // "Hello, 世界" in base64.
    let n = one("\x1b]99;e=1;SGVsbG8sIOS4lueVjA==\x1b\\");
    assert_eq!(n.title, "Hello, 世界");
    // 分けて送り、後の塊に e が無くても、つなげて戻す。
    let n = one("\x1b]99;i=q:e=1:d=0;SGVsbG8s\x1b\\\x1b]99;i=q;IOS4lueVjA==\x1b\\");
    assert_eq!(n.title, "Hello, 世界");
}

/// 塊ごとに詰め物の付いた base64 も戻せる。
#[test]
fn padded_chunks_are_decoded() {
    // エンコードしてから分割: 塊ごとに詰め物が付く。
    let n = one("\x1b]99;i=p:e=1:d=0;SGVsbG8=\x1b\\\x1b]99;i=p:e=1;IHdvcmxk\x1b\\");
    assert_eq!(n.title, "Hello world");
    let n = one(
        "\x1b]99;i=p:e=1:d=0;SGVsbG8=\x1b\\\x1b]99;i=p:e=1:d=0;IHdvcmxk\x1b\\\x1b]99;i=p;\x1b\\",
    );
    assert_eq!(n.title, "Hello world");
}

/// `e` は塊ごとに読む。base64 の塊と、そのままの字の塊を混ぜてよい。続いた base64 の塊は、4 の倍数でない所や
/// UTF-8 の字の途中で分けてもよい。
#[test]
fn each_chunk_is_read_by_its_own_encoding() {
    let osc = |body: &str| format!("\x1b]99;{body}\x1b\\");
    let title = |chunks: &[&str]| one(&chunks.iter().copied().map(osc).collect::<String>()).title;
    assert_eq!(title(&["i=m:d=0;Build ", "i=m:e=1;5a6M5LqG"]), "Build 完了");
    assert_eq!(
        title(&["i=m:d=0:e=1;5a6M5LqG", "i=m:e=0; done"]),
        "完了 done"
    );
    // 「完了」の base64 を 1・3・4 字に分け、間に本文の塊を挟み、そのままの字を続ける
    let n = one(&[
        "i=m:d=0:e=1;5",
        "i=m:d=0:p=body;b",
        "i=m:d=0:e=1;a6M",
        "i=m:d=0:e=1;5LqG",
        "i=m:e=0;!",
    ]
    .map(osc)
    .concat());
    assert_eq!((n.title.as_str(), n.body.as_str()), ("完了!", "b"));
    // 途中で終わった base64 は戻せないので、通知ごと捨てる
    let cut = ["i=m:d=0:e=1;5a6M5", "i=m:d=0:e=0;x", "i=m:e=0;y"].map(osc);
    assert!(events(&cut.concat()).1.is_empty());
}

/// `i=` の無い `p=close` は何もしない。
#[test]
fn close_without_id_is_noop() {
    assert!(events("\x1b]99;p=close;\x1b\\").1.is_empty());
}

/// 対応を答えるとき、`o=` は既定で `always` を書く。
#[test]
fn query_reply_defaults_when() {
    let mut t = Terminal::new(5, 20);
    t.notification_query_reply("", &NotificationSupport::default());
    assert_eq!(
        String::from_utf8(t.take_output()).unwrap(),
        "\x1b]99;p=?;o=always:p=title\x1b\\"
    );
}

/// 戻せない base64 の通知は捨てる。
#[test]
fn bad_base64_is_dropped() {
    assert!(events("\x1b]99;e=1;!!!\x1b\\").1.is_empty());
}

/// `p=buttons` の中身は、U+2028 で区切ったボタンの名前になる。
#[test]
fn buttons_are_read() {
    let n = one("\x1b]99;i=b:d=0;T\x1b\\\x1b]99;i=b:p=buttons;Yes\u{2028}No\x1b\\");
    assert_eq!(n.title, "T");
    assert_eq!(n.buttons, ["Yes", "No"]);
}

/// 空の通知と読めない塊は捨てる。範囲の外の値は無視して、通知は出す。
#[test]
fn empty_and_invalid_are_dropped() {
    assert!(events("\x1b]99;;\x1b\\").1.is_empty());
    assert!(events("\x1b]99;i=a b;x\x1b\\").1.is_empty());
    assert!(events("\x1b]99;i=\x1b;x\x1b\\").1.is_empty());
    assert!(events("\x1b]99;p=bogus;x\x1b\\").1.is_empty());
    assert!(events("\x1b]99\x1b\\").1.is_empty());
    // 読めない値は無視して通知は出す。
    let n = one("\x1b]99;u=9:o=never:w=-5;x\x1b\\");
    assert_eq!((n.urgency, n.when, n.timeout), (None, When::Always, None));
}

/// 題名の無い通知は、本文を題名にする。
#[test]
fn a_body_without_a_title_becomes_the_title() {
    let n = one("\x1b]99;p=body;text\x1b\\");
    assert_eq!((n.title.as_str(), n.body.as_str()), ("text", ""));
}

/// `p=icon` の塊は無視する。
#[test]
fn icon_payload_is_ignored() {
    assert!(events("\x1b]99;p=icon:i=1;AAAA\x1b\\").1.is_empty());
}

/// アイコンの塊が最後でも通知は出て、その塊の鍵も使う。
#[test]
fn an_icon_chunk_can_finish_the_notification() {
    let n = one("\x1b]99;i=1:d=0;Title\x1b\\\x1b]99;i=1:g=cached:p=icon:e=1;AAAA\x1b\\");
    assert_eq!(n.title, "Title");
    assert_eq!(n.icon_cache_id.as_deref(), Some("cached"));
}

/// 種類とアイコンの名前が、数（64）か長さ（4096 バイト）の上限を超えた通知は捨てる。
#[test]
fn too_many_types_and_icon_names_are_dropped() {
    // d=0 の塊で、種類とアイコンの名前が足され続ける
    let mut input = String::new();
    for _ in 0..64 {
        input.push_str("\x1b]99;i=a:d=0:t=eHl6:n=eHl6;\x1b\\");
    }
    input.push_str("\x1b]99;i=a;hi\x1b\\");
    assert!(events(&input).1.is_empty());
    // 上限までなら通知になる
    assert_eq!(
        events("\x1b]99;i=b:d=0:t=eHl6;\x1b\\\x1b]99;i=b:t=eHl6:n=eHl6;hi\x1b\\")
            .1
            .len(),
        1
    );
    // base64 で 4 文字が 3 バイト
    let long = "cXFx".repeat(4096 / 3 + 1);
    assert!(events(&format!("\x1b]99;t={long};hi\x1b\\")).1.is_empty());
}

/// 中身が 256 KiB を超える通知は捨てる。
#[test]
fn too_big_is_dropped() {
    let big = "x".repeat(256 * 1024 + 1);
    assert!(events(&format!("\x1b]99;;{big}\x1b\\")).1.is_empty());
}

/// `p=close`・`p=?`・`p=alive` は、それぞれのイベントになる。
#[test]
fn close_query_alive_become_events() {
    let (_, ev) = events("\x1b]99;i=7:p=close;\x1b\\\x1b]99;i=8:p=?;\x1b\\\x1b]99;p=alive;\x1b\\");
    assert_eq!(
        ev,
        [
            Event::NotificationClose { id: "7".into() },
            Event::NotificationQuery { id: "8".into() },
            Event::NotificationAlive { id: String::new() },
        ]
    );
}

/// 呼ぶ側の答えが、決まったバイト列で出口に入る。送れない `i=` の答えは出さない。
#[test]
fn replies() {
    let mut t = Terminal::new(5, 20);
    t.notification_activated("1", None);
    t.notification_activated("1", Some(2));
    t.notification_closed("1");
    t.notification_alive_reply("9", &["a".into(), "b c".into(), "d".into()]);
    t.notification_activated("bad\x1b", None);
    t.notification_activated("", None);
    t.notification_closed("");
    assert_eq!(
        String::from_utf8(t.take_output()).unwrap(),
        "\x1b]99;i=1;\x1b\\\x1b]99;i=1;2\x1b\\\x1b]99;i=1:p=close;\x1b\\\x1b]99;i=9:p=alive;a,d\x1b\\\x1b]99;i=0;\x1b\\\x1b]99;i=0:p=close;\x1b\\"
    );
}

/// 対応の答えは、キーを決まった順に並べる。
#[test]
fn query_reply_shape() {
    let mut t = Terminal::new(5, 20);
    let s = NotificationSupport {
        actions: vec!["focus".into(), "report".into()],
        when: vec!["always".into(), "unfocused".into(), "invisible".into()],
        payloads: vec!["title".into(), "body".into(), "?".into(), "close".into()],
        urgencies: vec![0, 1, 2],
        close_report: true,
        timeout: false,
        sounds: vec![],
        types: vec![],
    };
    t.notification_query_reply("q", &s);
    assert_eq!(
        String::from_utf8(t.take_output()).unwrap(),
        "\x1b]99;i=q:p=?;a=focus,report:c=1:o=always,unfocused,invisible:p=title,body,?,close:u=0,1,2\x1b\\"
    );
}

/// RIS は組み立て中の通知を捨てる。
#[test]
fn reset_drops_pending() {
    let mut t = Terminal::new(5, 20);
    t.write(b"\x1b]99;i=1:d=0;a\x1b\\\x1bc\x1b]99;i=1;b\x1b\\");
    let ev = t.take_events();
    let [Event::Notification(n)] = ev.as_slice() else {
        panic!()
    };
    assert_eq!(n.title, "b");
}

/// 同じ端末に書き足して、そのぶんのイベントを取り出す。
fn write_events(t: &mut Terminal, input: &str) -> Vec<Event> {
    t.write(input.as_bytes());
    t.take_events()
}

// ---- 分けて送る通知の組み立てと、端末が持つ上限 ----

/// 最後の塊を待ってから通知にし、99 を登録したあとは OSC のイベントとして渡す。
#[test]
fn notifications_wait_for_the_last_chunk_and_registration_suppresses_them() {
    let mut t = Terminal::new(5, 20);
    assert!(write_events(&mut t, "\x1b]99;i=1:d=0;a\x1b\\").is_empty());
    assert!(
        write_events(&mut t, "\x1b]99;;\x1b\\").is_empty(),
        "題名も本文も空"
    );
    assert_eq!(write_events(&mut t, "\x1b]99;i=1;b\x1b\\").len(), 1);
    t.register_osc(99);
    assert_eq!(
        write_events(&mut t, "\x1b]99;i=2;c\x1b\\"),
        vec![Event::Osc {
            ident: 99,
            data: b"i=2;c".to_vec()
        }]
    );
}

/// 組み立て中の通知は 16 まで持ち、超えたらいちばん古いものを捨てる。
#[test]
fn notifications_being_assembled_are_capped_at_16() {
    let mut t = Terminal::new(5, 20);
    let mut input = String::new();
    for i in 0..17 {
        input += &format!("\x1b]99;i=n{i}:d=0;t{i}\x1b\\");
    }
    assert!(write_events(&mut t, &input).is_empty());
    let title = |t: &mut Terminal, i: usize| match write_events(
        t,
        &format!("\x1b]99;i=n{i}:p=body;b\x1b\\"),
    )
    .as_slice()
    {
        [Event::Notification(n)] => n.title.clone(),
        other => panic!("{other:?}"),
    };
    // 新しいものは残り、いちばん古いもの（n0）は捨てた
    assert_eq!(title(&mut t, 16), "t16");
    assert_eq!(title(&mut t, 0), "b");
}

/// 中身はちょうど 256 KiB まで受け、1 バイトでも超えたら捨てる。
#[test]
fn notification_payload_is_capped_at_256_kib() {
    let mut t = Terminal::new(5, 20);
    let half = "x".repeat(128 * 1024);
    let ev = write_events(
        &mut t,
        &format!("\x1b]99;i=a:d=0;{half}\x1b\\\x1b]99;i=a:p=body;{half}\x1b\\"),
    );
    assert_eq!(ev.len(), 1, "ちょうど 256 KiB は受ける");
    let ev = write_events(
        &mut t,
        &format!("\x1b]99;i=a:d=0;{half}\x1b\\\x1b]99;i=a:p=body;{half}x\x1b\\"),
    );
    assert!(ev.is_empty(), "1 バイト超えは捨てる");
}
