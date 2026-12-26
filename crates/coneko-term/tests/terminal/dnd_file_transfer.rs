//! drag and drop（OSC 72）と file transfer（OSC 5113）の、`;` の有無・数の読み方・分けた入力・登録した OSC への
//! 転送・自動の返事と呼ぶ側の出力の区別のテスト。後半は、file transfer の命令がイベントになることと、
//! `Terminal::file_transfer_*` の答えのバイト列（期待値はバイトのリテラルで書き、テストする側のコードから
//! 作らない）。1 つの OSC の読み方・パケットのバイト列・quiet の数の上限は、`src/protocols/external/dnd/packet.rs`・
//! `dnd/send.rs` と `src/protocols/external/file_transfer.rs` の単体テストが確かめる。

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use coneko_term::dnd::DndEvent;
use coneko_term::file_transfer::{
    FileCompression, FileTransferData, FileTransferError, FileTransferEvent, FileTransferFile,
    FileTransferListing, FileTransferStart, FileTransmission, FileType,
};
use coneko_term::{Event, Terminal};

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

fn dnd(t: &mut Terminal) -> Vec<DndEvent> {
    t.take_events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Dnd(d) => Some(*d),
            _ => None,
        })
        .collect()
}

fn file_transfer(t: &mut Terminal) -> Vec<FileTransferEvent> {
    t.take_events()
        .into_iter()
        .filter_map(|e| match e {
            Event::FileTransfer(f) => Some(*f),
            _ => None,
        })
        .collect()
}

/// 問い合わせ・分けて送る受け付け（途中の問い合わせと割り込み）・ドロップの前の頼み・組めない頼み・申し出・
/// 身振りの前の申し出・始まる前のデータ・file transfer のセッションを 1 つにしたもの。
const MIXED: &str = "\x1b]72;t=q:i=7\x07\
\x1b]72;t=a:i=3:m=1;text/pl\x1b\\\x1b]72;t=q\x1b\\\x1b]72;m=0;ain image/png\x1b\\\
\x1b]72;t=z:m=1;abc\x1b\\\x1b]72;t=a;text/plain\x1b\\\
\x1b]72;t=r:x=1\x1b\\\x1b]72;t=r:x=0:y=-1\x07\x1b]72;t=r:o=1\x1b\\\
\x1b]72;t=o:x=1:i=9;1:mid\x1b\\\x1b]72;t=o:o=3;text/plain\x1b\\\x1b]72;t=e;YQ==\x1b\\\
\x1b]5113;ac=send;id=s;q=1\x1b\\\x1b]5113;ac=file;id=s;fid=f;n=YQ==;sz=3\x07\
\x1b]5113;ac=data;id=s;fid=f;d=AQID\x1b\\\x1b]5113;ac=end_data;id=s;fid=f\x1b\\\
\x1b]5113;ac=finish;id=s\x1b\\";

#[test]
fn split_input_gives_the_same_events_and_replies() {
    let input = MIXED.as_bytes();
    let whole = run(input, []);
    assert!(whole.0.contains("DropEnabled"), "{}", whole.0);
    assert!(whole.0.contains("DragEnabled"), "{}", whole.0);
    assert!(whole.0.contains("FileTransfer(Data"), "{}", whole.0);
    assert_eq!(
        String::from_utf8(whole.1.clone()).unwrap(),
        "\x1b]72;t=q:i=7\x1b\\\x1b]72;t=q\x1b\\\
\x1b]72;t=R:x=1;EPERM\x1b\\\x1b]72;t=R:x=0:y=-1;EPERM\x1b\\\x1b]72;t=R;EPERM\x1b\\\
\x1b]72;t=E:i=9;EPERM\x1b\\\x1b]72;t=E:i=9;EINVAL\x1b\\"
    );
    // 1 バイトずつ
    assert_eq!(run(input, 1..input.len()), whole);
    // どこで 2 つに分けても
    for cut in 0..=input.len() {
        assert_eq!(run(input, [cut]), whole, "{cut} で分割");
    }
}

#[test]
fn osc_72_without_semicolon_does_nothing_but_empty_text_accepts() {
    let mut t = Terminal::new(5, 20);
    t.write(b"\x1b]72\x1b\\\x1b]72\x07");
    assert!(t.take_events().is_empty());
    assert!(t.take_output().is_empty());
    assert!(!t.drop_accepting());
    // `;` の後ろが空なら、`t` を省いた `t=a`（MIME の種類は無し）
    t.write(b"\x1b]72;\x1b\\");
    assert_eq!(dnd(&mut t), vec![DndEvent::DropEnabled { mimes: vec![] }]);
    assert!(t.drop_accepting());
    assert!(t.take_output().is_empty());
}

#[test]
fn osc_5113_without_semicolon_does_nothing() {
    let mut t = Terminal::new(5, 20);
    t.write(b"\x1b]5113\x1b\\\x1b]5113;\x1b\\");
    assert!(t.take_events().is_empty());
    assert!(t.take_output().is_empty());
}

#[test]
fn more_other_than_zero_continues_the_chunks() {
    let mut t = Terminal::new(5, 20);
    // `m=2` も続きあり
    t.write(b"\x1b]72;t=a:m=2;a/\x1b\\");
    assert!(dnd(&mut t).is_empty());
    t.write(b"\x1b]72;m=0;b\x1b\\");
    assert_eq!(
        dnd(&mut t),
        vec![DndEvent::DropEnabled {
            mimes: vec!["a/b".into()]
        }]
    );
    // 数でない `m` は続きなし
    t.write(b"\x1b]72;t=a:m=1;c/\x1b\\\x1b]72;m=x;d\x1b\\");
    assert_eq!(
        dnd(&mut t),
        vec![DndEvent::DropEnabled {
            mimes: vec!["c/d".into()]
        }]
    );
    // `+` の付いた数は読まない
    t.write(b"\x1b]72;t=r:x=+5\x1b\\");
    assert_eq!(t.take_output(), b"");
    // ドロップの前の頼みなので、キーを付けて断る
    t.write(b"\x1b]72;t=r:x=5\x1b\\");
    assert_eq!(t.take_output(), b"\x1b]72;t=R:x=5;EPERM\x1b\\");
}

#[test]
fn file_transfer_commands_with_unreadable_numbers_are_ignored() {
    let mut t = Terminal::new(5, 20);
    t.write(
        b"\x1b]5113;ac=send;id=a;q=x\x1b\\\x1b]5113;ac=send;id=b;q=\x1b\\\x1b]5113;ac=receive;id=c;sz=--3\x1b\\",
    );
    assert!(file_transfer(&mut t).is_empty());
    t.write(b"\x1b]5113;ac=receive;id=c;sz=03;q=2\x1b\\");
    let evs = file_transfer(&mut t);
    assert!(matches!(
        evs.as_slice(),
        [FileTransferEvent::Receive(s)] if s.paths == Some(3) && s.quiet == 2
    ));
    // `q=2` なので、成功もエラーも省く
    t.file_transfer_ok("c", None, None, None);
    t.file_transfer_refuse("c");
    assert!(t.take_output().is_empty());
}

#[test]
fn registered_numbers_are_forwarded_without_changing_state() {
    let mut t = Terminal::new(5, 20);
    t.register_osc(72);
    t.register_osc(5113);
    t.write(b"\x1b]72;t=a;text/plain\x1b\\\x1b]72;t=q\x1b\\\x1b]5113;ac=finish;id=s\x07");
    assert_eq!(
        t.take_events(),
        vec![
            Event::Osc {
                ident: 72,
                data: b"t=a;text/plain".to_vec()
            },
            Event::Osc {
                ident: 72,
                data: b"t=q".to_vec()
            },
            Event::Osc {
                ident: 5113,
                data: b"ac=finish;id=s".to_vec()
            },
        ]
    );
    assert!(t.take_output().is_empty());
    assert!(!t.drop_accepting());
}

// ---- file transfer のセッションと答え ----

fn b64(s: &str) -> String {
    BASE64.encode(s)
}

/// `input` を書いた端末と、出た file transfer のイベント。
fn transfer(input: &str) -> (Terminal, Vec<FileTransferEvent>) {
    let mut t = Terminal::new(5, 20);
    t.write(input.as_bytes());
    let evs = file_transfer(&mut t);
    (t, evs)
}

fn osc(body: &str) -> String {
    format!("\x1b]5113;{body}\x1b\\")
}

fn out(t: &mut Terminal) -> String {
    String::from_utf8(t.take_output()).unwrap()
}

#[test]
fn spec_example_serialization() {
    let (_, evs) = transfer(&osc("ac=send;id=test;n=c29tZWZpbGU=;sz=3;d=AQID"));
    assert_eq!(
        evs,
        vec![FileTransferEvent::Send(FileTransferStart {
            id: "test".into(),
            bypass: None,
            quiet: 0,
            paths: Some(3),
        })]
    );
}

#[test]
fn send_session_runs_to_the_end() {
    let input = [
        osc("ac=send;id=s1"),
        osc(&format!(
            "ac=file;id=s1;fid=f1;n={};mod=1700000000000000000;prm=420;zip=zlib;tt=rsync",
            b64("/tmp/a.txt")
        )),
        osc(&format!(
            "ac=file;id=s1;fid=f2;n={};ft=directory",
            b64("~/d")
        )),
        osc("ac=data;id=s1;fid=f1;d=AQID"),
        osc("ac=end_data;id=s1;fid=f1;d=BAU="),
        osc("ac=finish;id=s1"),
    ]
    .concat();
    let (mut t, evs) = transfer(&input);
    assert_eq!(evs.len(), 6);
    assert!(matches!(&evs[0], FileTransferEvent::Send(s) if s.id == "s1"));
    assert_eq!(
        evs[1],
        FileTransferEvent::File(FileTransferFile {
            id: "s1".into(),
            file_id: "f1".into(),
            name: "/tmp/a.txt".into(),
            file_type: FileType::Regular,
            compression: FileCompression::Zlib,
            transmission: FileTransmission::Rsync,
            mtime: Some(1_700_000_000_000_000_000),
            permissions: Some(420),
            size: None,
            parent: None,
        })
    );
    assert!(matches!(
        &evs[2],
        FileTransferEvent::File(f) if f.file_type == FileType::Directory && f.name == "~/d"
    ));
    assert_eq!(
        evs[3],
        FileTransferEvent::Data(FileTransferData {
            id: "s1".into(),
            file_id: "f1".into(),
            data: vec![1, 2, 3],
            end: false,
        })
    );
    assert!(matches!(&evs[4], FileTransferEvent::Data(d) if d.end && d.data == [4, 5]));
    assert_eq!(evs[5], FileTransferEvent::Finish { id: "s1".into() });

    // 答え
    t.file_transfer_ok("s1", None, None, None);
    t.file_transfer_started("s1", "f1", true);
    t.file_transfer_ok("s1", Some("f2"), None, None);
    t.file_transfer_progress("s1", "f1", 3);
    t.file_transfer_ok("s1", Some("f1"), Some(5), None);
    t.file_transfer_error("s1", Some("f1"), FileTransferError::Eio, "Failed to write");
    assert_eq!(
        out(&mut t),
        [
            osc(&format!("ac=status;id=s1;st={}", b64("OK"))),
            osc(&format!(
                "ac=status;id=s1;fid=f1;st={};tt=rsync",
                b64("STARTED")
            )),
            osc(&format!("ac=status;id=s1;fid=f2;st={}", b64("OK"))),
            osc(&format!(
                "ac=status;id=s1;fid=f1;st={};sz=3",
                b64("PROGRESS")
            )),
            osc(&format!("ac=status;id=s1;fid=f1;st={};sz=5", b64("OK"))),
            osc(&format!(
                "ac=status;id=s1;fid=f1;st={}",
                b64("EIO:Failed to write")
            )),
        ]
        .concat()
    );
}

#[test]
fn receive_session_runs_to_the_end() {
    let input = [
        osc("ac=receive;id=r1;sz=1"),
        osc(&format!("ac=file;id=r1;fid=f1;n={}", b64("/some/dir"))),
    ]
    .concat();
    let (mut t, evs) = transfer(&input);
    assert!(matches!(&evs[0], FileTransferEvent::Receive(s) if s.paths == Some(1)));
    assert!(matches!(&evs[1], FileTransferEvent::File(f) if f.name == "/some/dir"));

    t.file_transfer_ok("r1", None, None, None);
    t.file_transfer_listing(
        "r1",
        &FileTransferListing {
            request_id: "f1".into(),
            entry_id: "e1".into(),
            name: "/some/dir".into(),
            file_type: FileType::Directory,
            mtime: Some(5),
            permissions: Some(493),
            size: None,
            parent: None,
            data: None,
        },
    );
    t.file_transfer_listing(
        "r1",
        &FileTransferListing {
            request_id: "f1".into(),
            entry_id: "e2".into(),
            name: "/some/dir/l".into(),
            file_type: FileType::Symlink,
            parent: Some("e1".into()),
            data: Some(b"e1".to_vec()),
            ..Default::default()
        },
    );
    t.file_transfer_ok("r1", None, None, Some("/home/u"));
    t.file_transfer_error(
        "r1",
        Some("f9"),
        FileTransferError::Enoent,
        "Does not exist",
    );
    t.file_transfer_data("r1", "e2", b"hello", true);
    assert_eq!(
        out(&mut t),
        [
            osc(&format!("ac=status;id=r1;st={}", b64("OK"))),
            osc(&format!(
                "ac=file;id=r1;fid=f1;st={};n={};ft=directory;mod=5;prm=493",
                b64("e1"),
                b64("/some/dir")
            )),
            osc(&format!(
                "ac=file;id=r1;fid=f1;st={};n={};ft=symlink;pr=e1;d={}",
                b64("e2"),
                b64("/some/dir/l"),
                b64("e1")
            )),
            osc(&format!(
                "ac=status;id=r1;st={};n={}",
                b64("OK"),
                b64("/home/u")
            )),
            osc(&format!(
                "ac=status;id=r1;fid=f9;st={}",
                b64("ENOENT:Does not exist")
            )),
            osc(&format!("ac=end_data;id=r1;fid=e2;d={}", b64("hello"))),
        ]
        .concat()
    );
}

#[test]
fn cancel_is_answered_with_canceled() {
    let (mut t, evs) = transfer(&osc("ac=cancel;id=c1"));
    assert_eq!(evs, vec![FileTransferEvent::Cancel { id: "c1".into() }]);
    t.file_transfer_canceled("c1");
    assert_eq!(
        out(&mut t),
        osc(&format!("ac=status;id=c1;st={}", b64("CANCELED")))
    );
}

#[test]
fn refuse_is_eperm() {
    let (mut t, _) = transfer(&osc("ac=send;id=x"));
    t.file_transfer_refuse("x");
    assert_eq!(
        out(&mut t),
        osc(&format!(
            "ac=status;id=x;st={}",
            b64("EPERM:User refused the transfer")
        ))
    );
}

#[test]
fn bypass_password_is_decoded() {
    let pw = b64("sha256:abc");
    let (_, evs) = transfer(&osc(&format!("ac=send;id=b;pw={pw};q=2")));
    assert!(matches!(
        &evs[0],
        FileTransferEvent::Send(s) if s.bypass.as_deref() == Some("sha256:abc") && s.quiet == 2
    ));
}

#[test]
fn quiet_levels_drop_replies() {
    let (mut t, _) = transfer(
        &[
            osc("ac=send;id=q1;q=1"),
            osc("ac=send;id=q2;q=2"),
            osc("ac=send;id=q3"),
        ]
        .concat(),
    );
    t.file_transfer_ok("q1", None, None, None);
    t.file_transfer_progress("q1", "f", 1);
    t.file_transfer_canceled("q1");
    t.file_transfer_error("q1", None, FileTransferError::Eio, "");
    t.file_transfer_error("q2", None, FileTransferError::Eio, "");
    t.file_transfer_ok("q2", None, None, None);
    // 他のセッションと、データは省かない。
    t.file_transfer_ok("q3", None, None, None);
    t.file_transfer_data("q1", "f", b"x", false);
    assert_eq!(
        out(&mut t),
        [
            osc(&format!("ac=status;id=q1;st={}", b64("EIO"))),
            osc(&format!("ac=status;id=q3;st={}", b64("OK"))),
            osc(&format!("ac=data;id=q1;fid=f;d={}", b64("x"))),
        ]
        .concat()
    );
}

#[test]
fn data_is_chunked_at_4096_bytes() {
    let (mut t, _) = transfer(&osc("ac=receive;id=d"));
    t.file_transfer_data("d", "f", &vec![7u8; 4096 * 2 + 1], true);
    let s = out(&mut t);
    let packets: Vec<_> = s.split("\x1b\\").filter(|p| !p.is_empty()).collect();
    assert_eq!(packets.len(), 3);
    assert!(packets[0].contains("ac=data;"));
    assert!(packets[1].contains("ac=data;"));
    assert!(packets[2].contains("ac=end_data;"));
    let len = |p: &str| BASE64.decode(p.rsplit_once("d=").unwrap().1).unwrap().len();
    assert_eq!(
        (len(packets[0]), len(packets[1]), len(packets[2])),
        (4096, 4096, 1)
    );

    // 空のデータは、データの無い end_data 1 つ。
    t.file_transfer_data("d", "f", b"", true);
    assert_eq!(out(&mut t), osc("ac=end_data;id=d;fid=f"));
    // last でない空のデータは何も出さない。
    t.file_transfer_data("d", "f", b"", false);
    assert!(out(&mut t).is_empty());
}

#[test]
fn unknown_and_malformed_packets_are_dropped() {
    let cases = [
        "ac=status;id=a;st=T0s=",
        "ac=bogus;id=a",
        "id=a",
        "ac=send",
        "ac=send;id= ",
        "ac=send;id=a;q=x",
        "ac=send;id=a;pw=!!!",
        "ac=send;id=a;sz=x",
        "ac=file;id=a;n=Zg==",
        "ac=file;id=a;fid=f",
        "ac=file;id=a;fid=f;n=%%%",
        "ac=file;id=a;fid=f;n=Zg==;ft=device",
        "ac=file;id=a;fid=f;n=Zg==;zip=gzip",
        "ac=file;id=a;fid=f;n=Zg==;tt=magic",
        "ac=file;id=a;fid=f;n=Zg==;mod=1.5",
        "ac=file;id=a;fid=f;n=/w==",
        "ac=data;id=a;d=AQID",
        "ac=data;id=a;fid=f;d=A",
        "ac=finish",
    ];
    for c in cases {
        let (mut t, evs) = transfer(&osc(c));
        assert!(evs.is_empty(), "{c}");
        assert!(out(&mut t).is_empty(), "{c}");
    }
}

#[test]
fn unknown_keys_are_ignored_and_unspecified_is_none() {
    let (_, evs) = transfer(&osc(&format!(
        "ac=file;id=a;fid=f;n={};zzz=1;mod=-1;prm=-1;sz=-1;zip=none;tt=simple;ft=link",
        b64("/x")
    )));
    assert_eq!(
        evs,
        vec![FileTransferEvent::File(FileTransferFile {
            id: "a".into(),
            file_id: "f".into(),
            name: "/x".into(),
            file_type: FileType::Link,
            ..Default::default()
        })]
    );
}

/// 始まっていないセッション・リセットの前のセッションの答えは出さない。`q` は開き直すと決め直す。
#[test]
fn answers_go_only_to_open_sessions() {
    let mut t = Terminal::new(5, 20);
    t.file_transfer_ok("never", None, None, None);
    for quiet in ["", ";q=2"] {
        for reset in [
            |t: &mut Terminal| t.reset(),
            |t: &mut Terminal| {
                t.write(b"\x1bc");
            },
        ] {
            t.write(osc(&format!("ac=send;id=a{quiet}")).as_bytes());
            reset(&mut t);
            t.file_transfer_ok("a", None, None, None);
            t.file_transfer_error("a", Some("f"), FileTransferError::Eio, "");
            t.file_transfer_listing(
                "a",
                &FileTransferListing {
                    request_id: "f".into(),
                    ..FileTransferListing::default()
                },
            );
            t.file_transfer_data("a", "f", b"x", true);
            assert_eq!(out(&mut t), "");
        }
    }
    t.write(osc("ac=send;id=a").as_bytes());
    t.file_transfer_ok("a", None, None, None);
    assert!(!out(&mut t).is_empty());
}

/// `finish` のあとの答えは出す。取り消しに答えたあとは、もう出さない（もう 1 度取り消されたら、`q` のとおりに答える）。
#[test]
fn a_canceled_session_ends_with_its_answer_and_a_finished_one_does_not() {
    let (mut t, _) = transfer(&[osc("ac=send;id=a"), osc("ac=finish;id=a")].concat());
    t.file_transfer_error("a", None, FileTransferError::Enospc, "");
    t.file_transfer_error("a", Some("f"), FileTransferError::Eio, "");
    assert_eq!(out(&mut t).matches("ac=status;id=a;").count(), 2);

    t.write(osc("ac=cancel;id=a").as_bytes());
    t.file_transfer_progress("a", "f", 1);
    t.file_transfer_canceled("a");
    assert_eq!(out(&mut t).matches("ac=status;id=a;").count(), 2);
    t.file_transfer_canceled("a");
    t.file_transfer_progress("a", "f", 2);
    assert_eq!(out(&mut t), "");

    t.write(
        [osc("ac=send;id=b;q=2"), osc("ac=cancel;id=b")]
            .concat()
            .as_bytes(),
    );
    t.file_transfer_canceled("b");
    t.write(osc("ac=cancel;id=b").as_bytes());
    t.file_transfer_canceled("b");
    assert_eq!(out(&mut t), "");
}

/// 開いているセッションの答えは、あとから多くのセッションが始まって終わっても出す。
#[test]
fn a_long_session_outlives_many_finished_ones() {
    let (mut t, _) = transfer(&osc("ac=send;id=long;q=1"));
    for i in 0..100 {
        t.write(
            [
                osc(&format!("ac=send;id=s{i}")),
                osc(&format!("ac=finish;id=s{i}")),
            ]
            .concat()
            .as_bytes(),
        );
    }
    t.file_transfer_ok("long", None, None, None);
    t.file_transfer_ok("never", None, None, None);
    assert_eq!(out(&mut t), "");
    t.file_transfer_error("long", Some("f"), FileTransferError::Eio, "");
    assert!(!out(&mut t).is_empty());
}
