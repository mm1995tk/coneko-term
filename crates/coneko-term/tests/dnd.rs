//! kitty の drag and drop protocol（OSC 72）の結合テスト。公開 API（[`Terminal::write`] と
//! `drop_*`・`drag_*` のメソッド、イベント）だけを使う。
//!
//! 受ける側と始める側の状態遷移は、それぞれ `target`・`source` のモジュールで、分けて送らないパケットを
//! 書いて検査する。このファイルに直に置くのは、片側だけでは検査できないものに限る。各テストの頭の
//! コメントに、ここに置く理由を書く。
//!
//! - 共通側が受け持つもの: 問い合わせ（`t=q`）の返事、分けて送られるパケット（`m=1`）の組み立て、
//!   知らない・壊れたパケットの扱い、リセット。
//! - 分けて送られるパケットを片側の処理と一緒に検査するもの。片側のテストに見えても、組み立てを
//!   通すためにここに置く。
//! - `Terminal` の公開メソッドから型へのつなぎを、一通りの流れで確かめるもの。

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use coneko_term::dnd::{
    DndEvent, DndLocation, DndOperation, DndOperations, DragEntryForm, DragEntryKey, DragOffer,
    DropForm, DropRequest, DropRequestKind,
};
use coneko_term::{Event, Terminal};

#[path = "dnd/source.rs"]
mod source;
#[path = "dnd/target.rs"]
mod target;

fn term() -> Terminal {
    Terminal::new(10, 40)
}

fn send(t: &mut Terminal, meta: &str, payload: &str) {
    let sep = if payload.is_empty() { "" } else { ";" };
    t.write(format!("\x1b]72;{meta}{sep}{payload}\x1b\\").as_bytes());
}

fn out(t: &mut Terminal) -> String {
    String::from_utf8(t.take_output()).unwrap()
}

fn dnd(t: &mut Terminal) -> Vec<DndEvent> {
    t.take_events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Dnd(d) => Some(*d),
            _ => None,
        })
        .collect()
}

fn b64(s: &[u8]) -> String {
    BASE64.encode(s)
}

fn loc(x: i32, y: i32) -> DndLocation {
    DndLocation {
        x,
        y,
        pixel_x: x * 10 + 3,
        pixel_y: y * 20 + 5,
    }
}

const BOTH: DndOperations = DndOperations {
    copy: true,
    r#move: true,
};

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn enable_offers(t: &mut Terminal) {
    send(t, "t=o:x=1", "1:machine");
    assert_eq!(t.drag_machine_id(), Some("1:machine"));
    dnd(t);
}

/// 身振りから `t=P:x=-1` まで。
fn start_drag(t: &mut Terminal) -> Box<DragOffer> {
    enable_offers(t);
    assert!(t.drag_gesture(loc(5, 6)));
    assert_eq!(out(t), "\x1b]72;t=o:x=5:y=6:X=53:Y=125\x1b\\");
    send(t, "t=o:o=3", "text/plain text/uri-list");
    send(t, "t=p:x=0", &b64(b"hello"));
    send(t, "t=P:x=-1", "");
    match dnd(t).remove(0) {
        DndEvent::DragStart(o) => o,
        e => panic!("{e:?}"),
    }
}

// 問い合わせの返事は共通側が出し、ほかの返事（DA1）との順序は端末の返事の列で決まる。
#[test]
fn query_is_answered_before_da1() {
    let mut t = term();
    send(&mut t, "t=q:i=7", "");
    t.write(b"\x1b[c");
    assert_eq!(out(&mut t), "\x1b]72;t=q:i=7\x1b\\\x1b[?1;2c");
    send(&mut t, "t=q", "");
    assert_eq!(out(&mut t), "\x1b]72;t=q\x1b\\");
}

// 分けて送られる途中に問い合わせが割り込めることは、共通側の組み立てが受け持つ。
#[test]
fn query_is_answered_in_the_middle_of_a_chunked_transfer() {
    let mut t = term();
    send(&mut t, "t=a:m=1", "text/pl");
    send(&mut t, "t=q", "");
    send(&mut t, "m=0", "ain");
    assert_eq!(out(&mut t), "\x1b]72;t=q\x1b\\");
    assert_eq!(
        dnd(&mut t),
        vec![DndEvent::DropEnabled {
            mimes: s(&["text/plain"])
        }]
    );
}

// 途中のものを捨てたら、残りの続きを終わりまで読み飛ばすことは、共通側の組み立てが受け持つ。`t` を省いた
// `t=a` としては読まない。読み飛ばした後の `t` の無いパケットは、また `t=a` として読む。
#[test]
fn the_rest_of_a_dropped_chunked_transfer_is_ignored() {
    let too_long = "a/b ".repeat(300 * 1024);
    for start in [
        // 別の種類の割り込み
        &[("t=a:m=1", "text/pl"), ("t=A", "")][..],
        // 読めないパケット: 最初・途中・割り込み・メタデータの外の字
        &[("t=p:x=99999999999:m=1", "QUJD")],
        &[("t=a:m=1", "text/pl"), ("x=99999999999:m=1", "ai")],
        &[("t=a:m=1", "text/pl"), ("t=r:x=abc", "")],
        &[("m=1:t=ab", "x")],
        // 上限を超えた
        &[("t=a:m=1", "a/b"), ("m=1", &too_long)],
        &[("t=a:m=1", &too_long)],
    ] {
        let mut t = term();
        for (meta, payload) in start {
            send(&mut t, meta, payload);
        }
        send(&mut t, "m=1", "a/b ");
        send(&mut t, "t=q", "");
        send(&mut t, "m=0", "c/d");
        assert!(dnd(&mut t).is_empty(), "{start:.60?}");
        assert!(!t.drop_accepting());
        send(&mut t, "", "text/plain");
        assert_eq!(t.drop_accepted_mimes(), ["text/plain"], "{start:.60?}");
    }
    // 読めない最後のパケットで、並びは終わる
    let mut t = term();
    send(&mut t, "t=a:m=1", "text/pl");
    send(&mut t, "m=0:x=99999999999", "ain");
    assert!(dnd(&mut t).is_empty());
    send(&mut t, "m=1", "a/");
    send(&mut t, "m=0", "b");
    assert_eq!(t.drop_accepted_mimes(), ["a/b"]);
}

// 知らない `t`・読めないパケットを捨てることは、パケットの読み取りと共通側の振り分けが受け持つ。
#[test]
fn unknown_and_invalid_packets_are_dropped() {
    let mut t = term();
    for (meta, payload) in [
        ("t=Z", ""),
        ("t=ab", ""),
        ("t=r:x=abc", ""),
        ("x=99999999999", ""),
    ] {
        send(&mut t, meta, payload);
    }
    assert!(dnd(&mut t).is_empty());
    assert_eq!(out(&mut t), "");
}

// `i` の往復を、PTY からの返事と公開メソッドの出力の両方で、受ける側について確かめる。
#[test]
fn multiplexer_id_is_echoed() {
    let mut t = term();
    send(&mut t, "t=a:i=42", "");
    t.drop_move(loc(0, 0), &s(&[]), BOTH);
    assert_eq!(out(&mut t), "\x1b]72;t=m:x=0:y=0:X=3:Y=5:o=3:i=42\x1b\\");
    t.drop_drop(loc(0, 0), &s(&["text/plain"]), BOTH, false);
    out(&mut t);
    send(&mut t, "t=r:x=5", "");
    assert_eq!(out(&mut t), "\x1b]72;t=R:x=5:i=42;ENOENT\x1b\\");
    // 受け付けをやめたら忘れる。やめた後のパケットへの返事には、そのパケットの `i` を入れる。
    send(&mut t, "t=A:i=42", "");
    send(&mut t, "t=r:x=1:i=42", "");
    send(&mut t, "t=r:x=1", "");
    assert_eq!(
        out(&mut t),
        "\x1b]72;t=R:x=1:i=42;EPERM\x1b\\\x1b]72;t=R:x=1;EPERM\x1b\\"
    );
    // 受け付けのパケットに `i` が無ければ、前のものを使わない。機械の ID だけのパケットでは変わらない。
    send(&mut t, "t=a:i=42", "");
    send(&mut t, "t=a:x=1", "1:machine");
    t.drop_move(loc(0, 0), &s(&[]), BOTH);
    assert!(out(&mut t).ends_with(":i=42\x1b\\"));
    send(&mut t, "t=a", "");
    t.drop_move(loc(0, 0), &s(&[]), BOTH);
    assert_eq!(out(&mut t), "\x1b]72;t=m:x=0:y=0:X=3:Y=5:o=3\x1b\\");
}

// `i` の往復を、PTY からの返事と公開メソッドの出力の両方で、始める側について確かめる。
#[test]
fn multiplexer_id_is_echoed_on_the_drag_side() {
    let mut t = term();
    send(&mut t, "t=o:x=1:i=9", "");
    t.drag_gesture(loc(0, 0));
    assert_eq!(out(&mut t), "\x1b]72;t=o:x=0:y=0:X=3:Y=5:i=9\x1b\\");
    send(&mut t, "t=P:x=-1", "");
    assert_eq!(out(&mut t), "\x1b]72;t=E:i=9;EPERM\x1b\\");
    // 続く申し出に `i` が無くても変わらない。次の有効化に `i` が無ければ、前のものを使わない。
    send(&mut t, "t=o:o=1", "text/plain");
    assert_eq!(out(&mut t), "");
    send(&mut t, "t=P:x=-1", "");
    t.drag_started(1);
    assert_eq!(out(&mut t), "\x1b]72;t=E:i=9;OK\x1b\\");
    for start in ["t=o:x=1", "t=o:x=2:i=9"] {
        send(&mut t, "t=o:x=1:i=9", "");
        send(&mut t, start, "");
        send(&mut t, "t=P:x=-1", "");
        assert_eq!(out(&mut t), "\x1b]72;t=E;EPERM\x1b\\", "{start}");
    }
}

// 長い MIME の一覧を分けて送ることを、公開メソッドの出力（PTY へ出るバイト列）で確かめる。
#[test]
fn long_mime_list_is_chunked() {
    let mut t = term();
    send(&mut t, "t=a", "");
    let mimes: Vec<String> = (0..200)
        .map(|i| format!("application/x-long-type-{i:04}"))
        .collect();
    t.drop_move(loc(0, 0), &mimes, BOTH);
    let o = out(&mut t);
    let packets: Vec<&str> = o.split("\x1b\\").filter(|p| !p.is_empty()).collect();
    assert!(packets.len() > 1);
    assert!(packets[0].contains(":m=1;"));
    assert!(packets.last().unwrap().contains(":m=0;"));
}

// リセット（RIS）で両側が出すイベントの順序は、共通側が呼ぶ順で決まる。
#[test]
fn reset_reports_disabled_and_forgets() {
    let mut t = term();
    send(&mut t, "t=a", "");
    send(&mut t, "t=o:x=1", "");
    dnd(&mut t);
    t.write(b"\x1bc");
    assert_eq!(
        dnd(&mut t),
        vec![DndEvent::DropDisabled, DndEvent::DragDisabled]
    );
    assert!(!t.drop_accepting());
    assert!(!t.drag_offers_enabled());
}

// 始める側の入口（申し出・身振り・開始・受け入れ・データの頼み・終わり）を `Terminal` の公開メソッドで一通り通す。`t=e:m=1` で分けて送られたデータの組み立ても通す。
#[test]
fn full_drag_flow() {
    let mut t = term();
    let o = start_drag(&mut t);
    assert_eq!(
        *o,
        DragOffer {
            drag: 1,
            operations: BOTH,
            mimes: s(&["text/plain", "text/uri-list"]),
            data: vec![Some(b"hello".to_vec()), None],
            images: vec![],
            image: None,
            machine_id: Some("1:machine".to_string()),
        }
    );
    assert_eq!(out(&mut t), "");
    assert!(t.drag_started(1));
    assert_eq!(out(&mut t), "\x1b]72;t=E;OK\x1b\\");
    // 進み具合。
    assert!(t.drag_accepted(1, 1));
    assert!(t.drag_action(1, Some(DndOperation::Move)));
    assert!(t.drag_dropped(1));
    assert!(t.drag_data_request(1, 1));
    assert!(!t.drag_data_request(1, 2));
    assert_eq!(
        out(&mut t),
        "\x1b]72;t=e:x=1:y=1\x1b\\\x1b]72;t=e:x=2:o=2\x1b\\\x1b]72;t=e:x=3\x1b\\\x1b]72;t=e:x=5:y=1\x1b\\"
    );
    // データ。
    send(&mut t, "t=e:y=1:m=1", &b64(b"abc"));
    send(&mut t, "t=e:y=1:m=0", "");
    send(&mut t, "t=E:y=0", "ENOENT:gone");
    assert_eq!(
        dnd(&mut t),
        vec![
            DndEvent::DragData {
                index: 1,
                data: b"abc".to_vec()
            },
            DndEvent::DragDataError {
                index: 0,
                error: "ENOENT".to_string(),
                description: "gone".to_string()
            }
        ]
    );
    assert!(t.drag_finished(1, false));
    assert_eq!(out(&mut t), "\x1b]72;t=e:x=4:y=0\x1b\\");
    // 終わったあとは何も出ない。
    assert!(!t.drag_dropped(1));
}

// `t=p` を `m=1` で分けて送ったデータを、共通側の組み立てを通して確かめる。
#[test]
fn presented_data_can_be_chunked_and_empty() {
    let mut t = term();
    enable_offers(&mut t);
    t.drag_gesture(loc(0, 0));
    send(&mut t, "t=o:o=2", "text/plain text/uri-list");
    let all = b64(b"hello world");
    send(&mut t, "t=p:x=0:m=1", &all[..8]);
    send(&mut t, "m=1", &all[8..]);
    send(&mut t, "m=0", "");
    send(&mut t, "t=p:x=1:m=0", "");
    send(&mut t, "t=P:x=-1", "");
    let o = match dnd(&mut t).remove(0) {
        DndEvent::DragStart(o) => o,
        e => panic!("{e:?}"),
    };
    assert_eq!(o.data, vec![Some(b"hello world".to_vec()), Some(vec![])]);
    assert_eq!(
        o.operations,
        DndOperations {
            copy: false,
            r#move: true
        }
    );
}

// 最後のパケットが空ならデータの終わりの印、という判断は共通側の組み立てが渡す。
#[test]
fn kitten_style_end_of_data_is_an_empty_packet() {
    let mut t = term();
    enable_offers(&mut t);
    t.drag_gesture(loc(0, 0));
    out(&mut t);
    send(&mut t, "t=o:o=1", "text/plain text/uri-list");
    // データつきの `m=0` のあとに、空のパケット。先に送ったデータは消えない。
    send(&mut t, "t=p:x=0:m=0", &b64(b"hello"));
    send(&mut t, "t=p:x=0", "");
    send(&mut t, "t=p:x=1:m=0", &b64(b"a"));
    send(&mut t, "t=p:x=1:m=0", &b64(b"b"));
    send(&mut t, "t=p:x=1", "");
    // 画像も同じ。
    send(&mut t, "t=p:x=-1:y=32:X=1:Y=1:m=0", &b64(&[1, 2, 3, 4]));
    send(&mut t, "t=p:x=-1:y=32:X=1:Y=1", "");
    send(&mut t, "t=P:x=-1", "");
    assert_eq!(out(&mut t), "");
    let DndEvent::DragStart(o) = dnd(&mut t).remove(0) else {
        panic!()
    };
    assert_eq!(o.data, vec![Some(b"hello".to_vec()), Some(b"ab".to_vec())]);
    assert_eq!(o.images.len(), 1);
    assert_eq!(o.images[0].data, vec![1, 2, 3, 4]);
    t.drag_started(1);
    out(&mut t);
    // `y` が無ければ 0。分けて来たデータは、空のパケットでそろう。
    send(&mut t, "t=e:m=1", &b64(b"abc"));
    send(&mut t, "t=e:m=0", &b64(b"def"));
    send(&mut t, "t=e:y=1:m=0", &b64(b"x"));
    assert!(dnd(&mut t).is_empty());
    send(&mut t, "t=e", "");
    send(&mut t, "t=e:y=1", "");
    assert_eq!(
        dnd(&mut t),
        vec![
            DndEvent::DragData {
                index: 0,
                data: b"abcdef".to_vec()
            },
            DndEvent::DragData {
                index: 1,
                data: b"x".to_vec()
            },
        ]
    );
    assert_eq!(out(&mut t), "");
}

// `t=k` を `m=1` で分けて送った項目を、共通側の組み立てを通して確かめる。
#[test]
fn remote_drag_entries() {
    let mut t = term();
    start_drag(&mut t);
    t.drag_started(1);
    out(&mut t);
    assert!(t.drag_entry_request(1, 1));
    assert!(!t.drag_entry_request(1, 0));
    assert_eq!(out(&mut t), "\x1b]72;t=k:x=1\x1b\\");
    send(&mut t, "t=k:x=1:m=1", &b64(b"ab"));
    send(&mut t, "t=k:x=1:m=0", "");
    send(&mut t, "t=k:x=2:X=1:m=0", &b64(b"../x"));
    send(&mut t, "t=k:x=2:X=1", "");
    send(&mut t, "t=k:x=3:X=7:m=0", &b64(b"a\0b\0"));
    send(&mut t, "t=k:x=3:X=7", "");
    send(&mut t, "t=k:x=3:Y=7:y=2:m=0", &b64(b"data"));
    send(&mut t, "t=k:x=3:Y=7:y=2", "");
    send(&mut t, "t=k:x=4:X=-5", "");
    send(&mut t, "t=k:x=4:Y=4294967295:y=1", "");
    let key = |index, sub_index, parent| DragEntryKey {
        index,
        sub_index,
        parent,
    };
    assert_eq!(
        dnd(&mut t),
        vec![
            DndEvent::DragEntry {
                key: key(1, 0, 0),
                form: DragEntryForm::File,
                data: b"ab".to_vec()
            },
            DndEvent::DragEntry {
                key: key(2, 0, 0),
                form: DragEntryForm::Symlink,
                data: b"../x".to_vec()
            },
            DndEvent::DragEntry {
                key: key(3, 0, 0),
                form: DragEntryForm::Directory(7),
                data: b"a\0b\0".to_vec()
            },
            DndEvent::DragEntry {
                key: key(3, 2, 7),
                form: DragEntryForm::File,
                data: b"data".to_vec()
            },
            DndEvent::DragEntry {
                key: key(4, 0, 0),
                form: DragEntryForm::Directory(-5),
                data: Vec::new()
            },
            DndEvent::DragEntry {
                key: key(4, 1, 4294967295),
                form: DragEntryForm::File,
                data: Vec::new()
            },
        ]
    );
}

// 字の画像を `m=1` で分けて送ったときの UTF-8 の確かめを、共通側の組み立てを通して確かめる。分けて送る塊の
// 境目と、字の境目と、前のパケットの終わりは、どれも揃っていなくてよい。
#[test]
fn text_images_in_chunks_are_checked_as_a_whole() {
    // 「あ」は e3 81 82。base64 の 4 文字（3 バイト）ごとに切ると、字の途中で切れる
    let whole = b64(b"ab\xe3\x81\x82c");
    let (head, tail) = whole.split_at(4);
    let broken = b64(b"ab\xe3\xffbc");
    let (broken_head, broken_tail) = broken.split_at(4);
    let cut = b64(b"ab\xe3");
    let first = "t=p:x=-1:y=0:X=1:Y=1";
    let chunked = "t=p:x=-1:y=0:X=1:Y=1:m=1";
    // パケット（メタデータ、base64 のペイロード）の並び
    type Packets<'a> = Vec<(&'a str, String)>;
    let cases: [(&str, Packets, bool); 5] = [
        (
            "one image in two chunks",
            vec![(chunked, head.to_string()), ("m=0", tail.to_string())],
            true,
        ),
        (
            "a chunked packet continues a packet cut in a character",
            vec![
                (first, b64(b"\xe3")),
                ("t=p:x=-1:m=1", b64(b"\x81\x82a")),
                ("m=0", b64(b"bcd")),
            ],
            true,
        ),
        (
            "a broken byte in a later chunk",
            vec![
                (chunked, broken_head.to_string()),
                ("m=0", broken_tail.to_string()),
            ],
            false,
        ),
        (
            "chunks that end in a character",
            vec![
                (chunked, cut[..4].to_string()),
                ("m=0", cut[4..].to_string()),
            ],
            false,
        ),
        (
            "a chunked second image",
            vec![
                (first, b64(b"a")),
                ("t=p:x=-2:y=0:X=1:Y=1:m=1", head.to_string()),
                ("m=0", tail.to_string()),
            ],
            true,
        ),
    ];
    for (name, packets, valid) in cases {
        let mut t = term();
        enable_offers(&mut t);
        t.drag_gesture(loc(0, 0));
        out(&mut t);
        send(&mut t, "t=o:o=1", "text/plain");
        for (meta, payload) in &packets {
            send(&mut t, meta, payload);
        }
        send(&mut t, "t=P:x=-1", "");
        let started = dnd(&mut t)
            .iter()
            .any(|e| matches!(e, DndEvent::DragStart(_)));
        let got = out(&mut t);
        if valid {
            assert_eq!(got, "", "{name}");
            assert!(started, "{name}");
        } else {
            // 失敗のあとのパケットは、捨てたドラッグへのものなので断る
            assert!(
                got.starts_with("\x1b]72;t=E;EINVAL\x1b\\"),
                "{name}: {got:?}"
            );
            assert!(!started, "{name}");
        }
    }
}

// 終わりの印がまだ来ていない `t=k` の項目は 64 個まで。65 個目の新しい項目でドラッグを `EMFILE` で失敗にする。
// もうある項目の続きと終わりの印は、64 個ちょうどでも受ける。
#[test]
fn remote_drag_entries_waiting_for_their_end_are_limited() {
    let mut t = term();
    start_drag(&mut t);
    t.drag_started(1);
    out(&mut t);
    for i in 1..=64 {
        send(&mut t, &format!("t=k:x={i}:m=0"), &b64(b"a"));
    }
    assert_eq!(out(&mut t), "");
    // 続きと終わりの印
    send(&mut t, "t=k:x=1:m=0", &b64(b"b"));
    send(&mut t, "t=k:x=1", "");
    assert_eq!(out(&mut t), "");
    assert_eq!(
        dnd(&mut t),
        vec![DndEvent::DragEntry {
            key: DragEntryKey {
                index: 1,
                sub_index: 0,
                parent: 0
            },
            form: DragEntryForm::File,
            data: b"ab".to_vec()
        }]
    );
    // 1 つ終わったので、もう 1 つ受ける（溜めている途中は 64 個）
    send(&mut t, "t=k:x=65:m=0", &b64(b"a"));
    assert_eq!(out(&mut t), "");
    // 中身の無い項目（終わりの印だけ）は溜めないので、上限ちょうどでも受ける
    send(&mut t, "t=k:x=66", "");
    assert_eq!(out(&mut t), "");
    assert_eq!(dnd(&mut t).len(), 1);
    send(&mut t, "t=k:x=67:m=0", &b64(b"a"));
    assert_eq!(out(&mut t), "\x1b]72;t=E;EMFILE\x1b\\");
    assert_eq!(dnd(&mut t), vec![DndEvent::DragCanceled]);
}

// 分けて送られるデータが上限を超えたときに、共通側の組み立てが始める側のドラッグを `EFBIG` で失敗させる。
#[test]
fn too_much_presented_data_is_efbig() {
    let mut t = term();
    enable_offers(&mut t);
    t.drag_gesture(loc(0, 0));
    out(&mut t);
    send(&mut t, "t=o:o=1", "text/plain");
    let chunk = b64(&vec![0u8; 3072]);
    // 実装の上限の定数には頼らない。仕様は 64 MB 以上を受けることを求めるので、それを少し超える
    // 96 MB（3072 バイトの塊 32768 個）まで送っても `EFBIG` が出なければ失敗にする。
    let n = 32_768;
    let mut got = String::new();
    send(&mut t, "t=p:x=0:m=1", &chunk);
    for _ in 0..n {
        send(&mut t, "m=1", &chunk);
        got = out(&mut t);
        if !got.is_empty() {
            break;
        }
    }
    assert_eq!(got, "\x1b]72;t=E;EFBIG\x1b\\");
}

// 受ける側の入口（移動・答え・ドロップ・データの頼みと答え・終わり）を `Terminal` の公開メソッドで
// 一通り通す。`target` のモジュールは場面ごとに見るので、始めから終わりまでの流れはここで確かめる。
#[test]
fn full_drop_flow() {
    let mut t = term();
    send(&mut t, "t=a", "text/plain");
    assert!(t.drop_accepting());
    assert_eq!(t.drop_accepted_mimes(), ["text/plain"]);
    assert!(t.drop_move(loc(1, 2), &s(&["text/plain"]), BOTH));
    assert_eq!(
        out(&mut t),
        "\x1b]72;t=m:x=1:y=2:X=13:Y=45:o=3;text/plain\x1b\\"
    );
    send(&mut t, "t=m:o=1", "");
    assert!(t.drop_drop(loc(1, 2), &s(&["text/plain"]), BOTH, false));
    assert_eq!(
        out(&mut t),
        "\x1b]72;t=M:x=1:y=2:X=13:Y=45:o=3;text/plain\x1b\\"
    );
    send(&mut t, "t=r:x=1", "");
    let events = dnd(&mut t);
    assert_eq!(
        events,
        vec![
            DndEvent::DropEnabled {
                mimes: s(&["text/plain"])
            },
            DndEvent::DropResponse {
                operation: Some(DndOperation::Copy),
                mimes: None
            },
            DndEvent::DropRequest(DropRequest {
                drop: 1,
                kind: DropRequestKind::Data { index: 1 },
            }),
        ]
    );
    t.drop_data_reply(
        &DropRequest {
            drop: 1,
            kind: DropRequestKind::Data { index: 1 },
        },
        DropForm::Mime { remote: false },
        b"hi",
    );
    assert_eq!(
        out(&mut t),
        format!(
            "\x1b]72;t=r:x=1:m=1;{}\x1b\\\x1b]72;t=r:x=1:m=0\x1b\\",
            b64(b"hi")
        )
    );
    send(&mut t, "t=r:o=1", "");
    assert_eq!(
        dnd(&mut t),
        vec![DndEvent::DropFinished {
            operation: Some(DndOperation::Copy)
        }]
    );
    // 終わったあとの離脱は何もしない。
    assert!(!t.drop_leave());
    assert_eq!(out(&mut t), "");
}

// 受ける側と始める側を同時に使う。この窓から始めたドラッグをこの窓に落としても、両側の状態は互いに
// 影響せず、イベントは起きた順に 1 本の列に並ぶ。
#[test]
fn both_sides_at_once() {
    let mut t = term();
    send(&mut t, "t=a", "");
    start_drag(&mut t);
    assert!(t.drag_started(1));
    out(&mut t);
    assert!(t.drop_move(loc(0, 0), &s(&["text/plain"]), BOTH));
    assert!(t.drop_drop(loc(0, 0), &s(&["text/plain"]), BOTH, true));
    assert!(t.drag_dropped(1));
    out(&mut t);
    send(&mut t, "t=r:x=1", "");
    send(&mut t, "t=e:y=0", &b64(b"abc"));
    send(&mut t, "t=e:y=0", "");
    assert_eq!(
        dnd(&mut t),
        vec![
            DndEvent::DropRequest(DropRequest {
                drop: 1,
                kind: DropRequestKind::Data { index: 1 },
            }),
            DndEvent::DragData {
                index: 0,
                data: b"abc".to_vec()
            },
        ]
    );
    // 受ける側をやめても、始める側のドラッグは続く。
    send(&mut t, "t=A", "");
    assert_eq!(
        dnd(&mut t),
        vec![
            DndEvent::DropFinished { operation: None },
            DndEvent::DropDisabled
        ]
    );
    assert!(t.drag_offers_enabled());
    assert!(t.drag_finished(1, false));
    assert_eq!(out(&mut t), "\x1b]72;t=e:x=4:y=0\x1b\\");
    assert!(dnd(&mut t).is_empty());
}
