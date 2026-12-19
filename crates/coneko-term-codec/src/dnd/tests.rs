//! ドラッグとドロップの命令のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

use super::*;

fn packet_of(data: &[u8]) -> Option<Packet<'_>> {
    from_osc(data, false).expect("72").packet()
}

fn meta(data: &[u8]) -> Meta {
    packet_of(data).expect("読めるパケット").meta
}

fn written(f: impl FnOnce(&mut Vec<u8>)) -> String {
    let mut out = Vec::new();
    f(&mut out);
    String::from_utf8(out).unwrap()
}

#[test]
fn numbers_and_semicolon() {
    let c = from_osc(b"72;t=q;x", true).unwrap();
    assert_eq!(c.number(), 72);
    assert_eq!(c.text(), b"t=q;x");
    assert_eq!(c.data(), b"72;t=q;x");
    assert_eq!(c.terminator(), Terminator::Bel);
    for other in [&b"072;t=q"[..], b"71;t=q", b"", b"7"] {
        assert_eq!(from_osc(other, false), None, "{other:?}");
    }
    // `;` が無ければ読まない。`72;` は `t` を省いた `t=a` の空のパケット
    assert_eq!(packet_of(b"72"), None);
    let p = packet_of(b"72;").unwrap();
    assert_eq!(p.meta.kind, 'a');
    assert!(!p.meta.kind_given);
    assert_eq!(p.payload, b"");
}

#[test]
fn metadata_and_payload() {
    let p = packet_of(b"72;t=m:i=7:o=2:x=1:y=-2:X=30:Y=40:m=1;text/plain a;b").unwrap();
    assert_eq!(
        p.meta,
        Meta {
            kind: 'm',
            kind_given: true,
            more: true,
            id: 7,
            operation: Some(2),
            x: Some(1),
            y: Some(-2),
            pixel_x: Some(30),
            pixel_y: Some(40),
        }
    );
    assert_eq!(p.payload, b"text/plain a;b");
    assert_eq!(p.meta.event_type(), Some(EventType::DropMove));
}

#[test]
fn numbers_are_read_like_str_parse() {
    // `+` と先頭の `0` を受ける
    assert_eq!(meta(b"72;x=+5").x, Some(5));
    assert_eq!(meta(b"72;x=05").x, Some(5));
    assert_eq!(meta(b"72;y=-0").y, Some(0));
    // 読めない数・i32 に収まらない数・負の `i` は、パケットごと読まない
    for bad in [
        &b"72;x=a"[..],
        b"72;x=",
        b"72;x=2147483648",
        b"72;i=-1",
        b"72;o=1.5",
        b"72;x=++1",
    ] {
        assert_eq!(packet_of(bad), None, "{bad:?}");
    }
    assert_eq!(meta(b"72;x=-2147483648").x, Some(i32::MIN));
}

#[test]
fn more_is_exactly_one() {
    assert!(meta(b"72;m=1").more);
    for not_more in [
        &b"72;m=01"[..],
        b"72;m=2",
        b"72;m=",
        b"72;m=+1",
        b"72;m=0",
        b"72;m=x",
    ] {
        assert!(!meta(not_more).more, "{not_more:?}");
    }
    // 後のものを読む
    assert!(!meta(b"72;m=1:m=0").more);
}

#[test]
fn kind_is_one_char() {
    assert_eq!(meta(b"72;t=z").kind, 'z');
    assert_eq!(meta(b"72;t=z").event_type(), None);
    assert_eq!(meta("72;t=日".as_bytes()).kind, '日');
    assert_eq!(packet_of(b"72;t=ab"), None);
    assert_eq!(packet_of(b"72;t="), None);
    assert_eq!(packet_of(b"72;t=a\xff"), None);
}

#[test]
fn unknown_keys_and_items_without_equals_are_skipped() {
    let m = meta(b"72;t=r:zz=1:x:q=3:x=2");
    assert_eq!(m.kind, 'r');
    assert_eq!(m.x, Some(2));
    // 知らないキーの値は読まない（数でなくてよい）
    assert_eq!(meta(b"72;Z=abc").x, None);
}

#[test]
fn meta_helpers() {
    assert!(meta(b"72;t=p").carries_data());
    assert!(meta(b"72;t=e").carries_data());
    assert!(meta(b"72;t=k").carries_data());
    assert!(!meta(b"72;t=a").carries_data());
    assert!(meta(b"72;t=a:x=1").is_machine_id());
    assert!(!meta(b"72;t=a:x=2").is_machine_id());
    assert_eq!(
        meta(b"72;t=o:x=1").offer_switch(),
        Some(OfferSwitch::Enable)
    );
    assert_eq!(
        meta(b"72;t=o:x=2").offer_switch(),
        Some(OfferSwitch::Disable)
    );
    assert_eq!(meta(b"72;t=o:x=3").offer_switch(), None);
    assert_eq!(meta(b"72;t=o").offer_switch(), None);
    assert_eq!(meta(b"72;t=m").drop_operation(), Some(None));
    assert_eq!(
        meta(b"72;t=m:o=2").drop_operation(),
        Some(Some(DndOperation::Move))
    );
    assert_eq!(meta(b"72;t=m:o=3").drop_operation(), None);
    assert_eq!(meta(b"72;t=m:o=-1").drop_operation(), None);
    assert_eq!(
        meta(b"72;t=o:o=3").offered_operations(),
        Some(DndOperations {
            copy: true,
            r#move: true
        })
    );
    assert_eq!(meta(b"72;t=o").offered_operations(), None);
    assert_eq!(meta(b"72;t=o:o=256").offered_operations(), None);
    assert!(meta(b"72;t=P:x=-1").starts_drag());
    assert!(!meta(b"72;t=P").starts_drag());
    assert!(meta(b"72;t=E:y=-1").cancels_drag());
    assert!(!meta(b"72;t=E").cancels_drag());
}

#[test]
fn values() {
    assert_eq!(
        DragImageFormat::from_code(None),
        Some(DragImageFormat::Text)
    );
    assert_eq!(
        DragImageFormat::from_code(Some(24)),
        Some(DragImageFormat::Rgb)
    );
    assert_eq!(
        DragImageFormat::from_code(Some(32)),
        Some(DragImageFormat::Rgba)
    );
    assert_eq!(
        DragImageFormat::from_code(Some(100)),
        Some(DragImageFormat::Png)
    );
    assert_eq!(DragImageFormat::from_code(Some(1)), None);
    assert_eq!(DragImageFormat::from_code(Some(-24)), None);
    assert_eq!(opacity(None), Some(0));
    assert_eq!(opacity(Some(1024)), Some(1024));
    assert_eq!(opacity(Some(1025)), None);
    assert_eq!(opacity(Some(-1)), None);
    assert_eq!(DragEntryForm::from_code(None), Some(DragEntryForm::File));
    assert_eq!(
        DragEntryForm::from_code(Some(1)),
        Some(DragEntryForm::Symlink)
    );
    assert_eq!(
        DragEntryForm::from_code(Some(9)),
        Some(DragEntryForm::Directory(9))
    );
    assert_eq!(DragEntryForm::from_code(Some(-1)), None);
    assert!(DropForm::is_reserved_handle(0));
    assert!(DropForm::is_reserved_handle(1));
    assert!(!DropForm::is_reserved_handle(2));
    assert_eq!(DndOperations::from_bits(0), None);
    assert_eq!(DndOperations::from_bits(4), None);
    for bits in 1..=3 {
        assert_eq!(DndOperations::from_bits(bits).unwrap().bits(), bits);
    }
    assert_eq!(DndOperations::default().bits(), 0);
    assert_eq!(DndError::Eunknown.code(), "EUNKNOWN");
    assert_eq!(DndError::Emfile.code(), "EMFILE");
}

#[test]
fn drop_requests() {
    let req = |data: &[u8]| DropRequest::from_meta(&meta(data));
    assert_eq!(req(b"72;t=r:o=1"), None);
    assert_eq!(req(b"72;t=r:x=2"), Some(Ok(DropRequest::Data { index: 2 })));
    assert_eq!(
        req(b"72;t=r:x=2:y=3"),
        Some(Ok(DropRequest::Entry {
            index: 2,
            sub_index: 3
        }))
    );
    assert_eq!(
        req(b"72;t=r:Y=5:x=1"),
        Some(Ok(DropRequest::DirEntry {
            handle: 5,
            index: 1
        }))
    );
    assert_eq!(
        req(b"72;t=r:Y=5"),
        Some(Ok(DropRequest::DirClose { handle: 5 }))
    );
    assert_eq!(
        req(b"72;t=r:Y=-1"),
        Some(Ok(DropRequest::DirClose { handle: u32::MAX }))
    );
    assert_eq!(
        req(b"72;t=r:x=0:y=-1"),
        Some(Err(RejectedRequest {
            x: Some(0),
            y: Some(-1),
            pixel_y: None
        }))
    );
}

#[test]
fn payload_readers() {
    let mimes: Vec<&str> = mime_types(b" text/plain\timage/png  ").unwrap().collect();
    assert_eq!(mimes, ["text/plain", "image/png"]);
    assert!(mime_types(b"\xff").is_none());
    assert_eq!(join_mime_types(["a/b", "c/d"]), "a/b c/d");
    assert_eq!(join_mime_types([]), "");
    assert!(is_uri_list("text/uri-list"));
    assert!(!is_uri_list("text/plain"));
    assert_eq!(
        error_payload(b"ENOENT:no such file"),
        ("ENOENT".to_string(), "no such file".to_string())
    );
    assert_eq!(
        error_payload(b"e-x:a:b"),
        ("EUNKNOWN".to_string(), "a:b".to_string())
    );
    assert_eq!(error_payload(b""), ("EUNKNOWN".to_string(), String::new()));
    assert_eq!(error_payload(&[b'A'; 40]).0.len(), 32);
    assert_eq!(decode(b"YWJj=").unwrap(), b"abc");
    assert_eq!(decode(b"Y"), None);
}

#[test]
fn packets() {
    assert_eq!(written(|o| write_query_reply(o, 0)), "\x1b]72;t=q\x1b\\");
    assert_eq!(
        written(|o| write_query_reply(o, 7)),
        "\x1b]72;t=q:i=7\x1b\\"
    );
    let loc = DndLocation {
        x: 1,
        y: 2,
        pixel_x: 13,
        pixel_y: 45,
    };
    let both = DndOperations {
        copy: true,
        r#move: true,
    };
    assert_eq!(
        written(|o| write_drop_position(o, false, loc, both, 3, "text/plain")),
        "\x1b]72;t=m:x=1:y=2:X=13:Y=45:o=3:i=3;text/plain\x1b\\"
    );
    assert_eq!(
        written(|o| write_drop_position(
            o,
            true,
            DndLocation::LEFT_WINDOW,
            DndOperations::default(),
            0,
            ""
        )),
        "\x1b]72;t=M:x=-1:y=-1:X=0:Y=0:o=0\x1b\\"
    );
    assert_eq!(
        written(|o| write_drag_gesture(o, loc, 0)),
        "\x1b]72;t=o:x=1:y=2:X=13:Y=45\x1b\\"
    );
    assert_eq!(
        written(|o| write_remote_request(o, 4, 9)),
        "\x1b]72;t=k:x=4:i=9\x1b\\"
    );
    assert_eq!(
        written(|o| write_drag_started(o, 0)),
        "\x1b]72;t=E;OK\x1b\\"
    );
    assert_eq!(
        written(|o| write_drag_error(o, None, 0, DndError::Efbig, "")),
        "\x1b]72;t=E;EFBIG\x1b\\"
    );
    assert_eq!(
        written(|o| write_drag_error(o, Some(-1), 2, DndError::Eio, "bad")),
        "\x1b]72;t=E:y=-1:i=2;EIO:bad\x1b\\"
    );
}

#[test]
fn drag_notices() {
    let n = |notice| written(|o| write_drag_notice(o, notice, 0));
    assert_eq!(n(DragNotice::Accepted(2)), "\x1b]72;t=e:x=1:y=2\x1b\\");
    assert_eq!(
        n(DragNotice::ActionChanged(Some(DndOperation::Move))),
        "\x1b]72;t=e:x=2:o=2\x1b\\"
    );
    assert_eq!(
        n(DragNotice::ActionChanged(None)),
        "\x1b]72;t=e:x=2:o=0\x1b\\"
    );
    assert_eq!(n(DragNotice::Dropped), "\x1b]72;t=e:x=3\x1b\\");
    assert_eq!(
        n(DragNotice::Finished { canceled: false }),
        "\x1b]72;t=e:x=4:y=0\x1b\\"
    );
    assert_eq!(
        n(DragNotice::Finished { canceled: true }),
        "\x1b]72;t=e:x=4:y=1\x1b\\"
    );
    assert_eq!(n(DragNotice::DataRequest(5)), "\x1b]72;t=e:x=5:y=5\x1b\\");
}

#[test]
fn drop_errors() {
    let e = |keys, description| {
        written(|o| write_drop_error(o, keys, 4, DndError::Enoent, description))
    };
    assert_eq!(e(RequestKeys::None, ""), "\x1b]72;t=R:i=4;ENOENT\x1b\\");
    assert_eq!(
        e(
            RequestKeys::Request(DropRequest::DirEntry {
                handle: 5,
                index: 2
            }),
            "gone"
        ),
        "\x1b]72;t=R:Y=5:x=2:i=4;ENOENT:gone\x1b\\"
    );
    assert_eq!(
        e(
            RequestKeys::Rejected(RejectedRequest {
                x: Some(0),
                y: None,
                pixel_y: Some(-3)
            }),
            ""
        ),
        "\x1b]72;t=R:x=0:Y=-3:i=4;ENOENT\x1b\\"
    );
}

#[test]
fn drop_data_is_chunked() {
    let req = DropRequest::Entry {
        index: 1,
        sub_index: 2,
    };
    assert_eq!(
        written(|o| write_drop_data(o, &req, DropForm::Mime { remote: true }, 0, b"abc")),
        "\x1b]72;t=r:x=1:y=2:X=1:m=1;YWJj\x1b\\\x1b]72;t=r:x=1:y=2:X=1:m=0\x1b\\"
    );
    assert_eq!(
        written(|o| write_drop_data(o, &DropRequest::Data { index: 1 }, DropForm::File, 3, b"")),
        "\x1b]72;t=r:x=1:m=0:i=3\x1b\\"
    );
    assert_eq!(
        written(|o| write_drop_data(
            o,
            &DropRequest::Data { index: 1 },
            DropForm::Directory(7),
            0,
            b""
        )),
        "\x1b]72;t=r:x=1:X=7:m=0\x1b\\"
    );
    assert_eq!(
        written(|o| write_drop_data(
            o,
            &DropRequest::Data { index: 1 },
            DropForm::Symlink,
            0,
            b""
        )),
        "\x1b]72;t=r:x=1:X=1:m=0\x1b\\"
    );
    // 3072 バイトちょうどは 1 つ（base64 で 4096 字）、1 つ超えると 2 つ
    let s = written(|o| {
        write_drop_data(
            o,
            &DropRequest::Data { index: 1 },
            DropForm::File,
            0,
            &[0; 3072],
        )
    });
    assert_eq!(s.matches("m=1;").count(), 1);
    assert!(s.contains(&format!("m=1;{}\x1b\\", "A".repeat(4096))));
    let s = written(|o| {
        write_drop_data(
            o,
            &DropRequest::Data { index: 1 },
            DropForm::File,
            0,
            &[0; 3073],
        )
    });
    assert_eq!(s.matches("m=1;").count(), 2);
}

#[test]
fn text_is_split_at_4096_bytes_on_char_boundaries() {
    let loc = DndLocation::default();
    let ops = DndOperations::default();
    let exact = "a".repeat(4096);
    assert_eq!(
        written(|o| write_drop_position(o, false, loc, ops, 0, &exact)),
        format!("\x1b]72;t=m:x=0:y=0:X=0:Y=0:o=0;{exact}\x1b\\")
    );
    // 4095 バイトの後に 3 バイトの字: 字の前で分ける
    let text = format!("{}日", "a".repeat(4095));
    assert_eq!(
        written(|o| write_drop_position(o, false, loc, ops, 1, &text)),
        format!(
            "\x1b]72;t=m:x=0:y=0:X=0:Y=0:o=0:m=1:i=1;{}\x1b\\\x1b]72;t=m:x=0:y=0:X=0:Y=0:o=0:m=0:i=1;日\x1b\\",
            "a".repeat(4095)
        )
    );
}
