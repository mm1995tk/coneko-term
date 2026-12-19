//! 色の命令のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

use super::*;

/// OSC の中身（BEL で終わったもの）を読んだ要求の並び。
fn requests(data: &[u8]) -> Vec<Request<'_>> {
    from_osc(data, true).expect("色の OSC").requests().collect()
}

fn set(target: Target, colour: Rgb) -> Request<'static> {
    Request::Set { target, colour }
}

fn xterm_query(target: XtermTarget) -> Request<'static> {
    Request::Query(Query::Xterm(target))
}

fn reset(target: Target) -> Request<'static> {
    Request::Reset { target }
}

#[test]
fn numbers_and_functions() {
    for (data, function, number) in [
        (&b"4;1;?"[..], Function::Palette, 4),
        (b"10;?", Function::Dynamic(Dynamic::Foreground), 10),
        (b"11;?", Function::Dynamic(Dynamic::Background), 11),
        (b"12;?", Function::Dynamic(Dynamic::Cursor), 12),
        (b"104", Function::ResetPalette, 104),
        (b"110", Function::ResetDynamic(Dynamic::Foreground), 110),
        (b"111;", Function::ResetDynamic(Dynamic::Background), 111),
        (b"112;x", Function::ResetDynamic(Dynamic::Cursor), 112),
        (b"21;foreground=?", Function::Control, 21),
    ] {
        let c = from_osc(data, false).expect("色の OSC");
        assert_eq!(c.function(), function, "{data:?}");
        assert_eq!(c.number(), number, "{data:?}");
        assert_eq!(c.data(), data);
        assert_eq!(c.terminator(), Terminator::St);
    }
    assert_eq!(from_osc(b"4", true).unwrap().terminator(), Terminator::Bel);
}

#[test]
fn other_numbers_are_not_colours() {
    for data in [
        &b"0004;?"[..],
        b"04;1;?",
        b"4?",
        b"40;?",
        b"013;?",
        b"13;?",
        b"113",
        b"021;x",
        b"22;x",
        b"30001",
        b"133;A",
        b";4",
        b"",
    ] {
        assert!(from_osc(data, true).is_none(), "{data:?}");
    }
}

#[test]
fn text_is_after_the_first_separator() {
    let text = |data: &'static [u8]| from_osc(data, true).unwrap().text();
    assert_eq!(text(b"4;1;?"), b"1;?");
    assert_eq!(text(b"104;"), b"");
    assert_eq!(text(b"104"), b"");
}

#[test]
fn requests_for_each_input() {
    let empty: Vec<Request<'_>> = vec![];
    // `;` の無いもの・項目の無いもの
    for data in [
        &b"4"[..],
        b"10",
        b"11",
        b"12",
        b"21",
        b"4;",
        b"10;",
        b"21;",
        b"21;;;",
    ] {
        assert_eq!(requests(data), empty, "{data:?}");
    }
    // 104 は、番号が無ければ 256 色すべて
    assert_eq!(requests(b"104"), vec![Request::ResetPalette]);
    assert_eq!(requests(b"104;"), vec![Request::ResetPalette]);
    assert_eq!(requests(b"104;;"), empty);
    assert_eq!(requests(b"104;x"), empty);
    assert_eq!(requests(b"104;256"), empty);
    assert_eq!(
        requests(b"104;1;+2;x;255"),
        vec![
            reset(Target::Palette(1)),
            reset(Target::Palette(2)),
            reset(Target::Palette(255)),
        ]
    );
    // 110〜112 は、後ろに何があっても戻す
    for data in [&b"110"[..], b"110;", b"110;x"] {
        assert_eq!(requests(data), vec![reset(Target::Foreground)], "{data:?}");
    }
    assert_eq!(requests(b"111"), vec![reset(Target::Background)]);
    assert_eq!(requests(b"112;1;2"), vec![reset(Target::Cursor)]);
}

#[test]
fn osc_4_reads_pairs() {
    assert_eq!(
        requests(b"4;1;?;2;red"),
        vec![
            xterm_query(XtermTarget::Palette(1)),
            set(Target::Palette(2), [255, 0, 0]),
        ]
    );
    // 読めない番号は組ごと飛ばし、読めない色は読み捨て、最後の余りは読み捨てる
    assert_eq!(
        requests(b"4;x;?;256;?;3;nonsense;+4;?;5"),
        vec![xterm_query(XtermTarget::Palette(4))]
    );
    assert_eq!(
        requests(b"4;007;?"),
        vec![xterm_query(XtermTarget::Palette(7))]
    );
    assert_eq!(requests(b"4;++1;?;-1;?;+;?"), vec![]);
}

#[test]
fn osc_10_to_12_continue_to_the_next_colour() {
    assert_eq!(
        requests(b"10;?;red;?;?"),
        vec![
            xterm_query(XtermTarget::Dynamic(Dynamic::Foreground)),
            set(Target::Background, [255, 0, 0]),
            xterm_query(XtermTarget::Dynamic(Dynamic::Cursor)),
        ]
    );
    assert_eq!(
        requests(b"11;nonsense;?;?"),
        vec![xterm_query(XtermTarget::Dynamic(Dynamic::Cursor))]
    );
    assert_eq!(
        requests(b"12;?;?"),
        vec![xterm_query(XtermTarget::Dynamic(Dynamic::Cursor))]
    );
}

#[test]
fn osc_21_reads_keys_and_values() {
    assert_eq!(
        requests(b"21;foreground=?;cursor;background=;007=#102030;selection_background=nonsense;xyz=1;;visual_bell"),
        vec![
            Request::Query(Query::Control {
                target: Target::Foreground,
                key: b"foreground",
            }),
            reset(Target::Cursor),
            Request::Dynamic {
                target: Target::Background,
            },
            set(Target::Palette(7), [0x10, 0x20, 0x30]),
            Request::Unknown { key: b"xyz" },
            reset(Target::VisualBell),
        ]
    );
    // 値は最初の `=` の後ろ全部
    assert_eq!(requests(b"21;cursor_text=a=b"), vec![]);
}

#[test]
fn osc_21_keys() {
    for (key, target) in [
        (&b"foreground"[..], Target::Foreground),
        (b"background", Target::Background),
        (b"selection_background", Target::SelectionBackground),
        (b"selection_foreground", Target::SelectionForeground),
        (b"cursor", Target::Cursor),
        (b"cursor_text", Target::CursorText),
        (b"visual_bell", Target::VisualBell),
        (b"0", Target::Palette(0)),
        (b"255", Target::Palette(255)),
        (
            b"transparent_background_color1",
            Target::TransparentBackground(1),
        ),
        (
            b"transparent_background_color07",
            Target::TransparentBackground(7),
        ),
        (
            b"transparent_background_color+3",
            Target::TransparentBackground(3),
        ),
    ] {
        assert_eq!(control_target(key), Some(target), "{key:?}");
    }
    for key in [
        &b"Foreground"[..],
        b"256",
        b"+1",
        b"-1",
        b"",
        b"transparent_background_color0",
        b"transparent_background_color8",
        b"transparent_background_color+0",
        b"transparent_background_color++1",
        b"transparent_background_color",
        b"\xff",
    ] {
        assert_eq!(control_target(key), None, "{key:?}");
    }
}

#[test]
fn colour_specs() {
    for (spec, rgb) in [
        (&b"rgb:ff/80/00"[..], [255, 128, 0]),
        (b"rgb:ffff/0000/8080", [255, 0, 128]),
        (b"RGB:F/8/0", [255, 136, 0]),
        (b"rgb:1/2/3", [0x11, 0x22, 0x33]),
        (b"#abc", [0xa0, 0xb0, 0xc0]),
        (b"#aabbcc", [0xaa, 0xbb, 0xcc]),
        (b"#AAABBBCCC", [0xaa, 0xbb, 0xcc]),
        (b"#3000a0007000", [0x30, 0xa0, 0x70]),
        (b"rgbi:1.0/0.5/0", [255, 128, 0]),
        (b"RGBI:2/-1/0", [255, 0, 0]),
        (b"rgbi:inf/0/0", [255, 0, 0]),
        (b"RED@0.5", [255, 0, 0]),
        (b"Maroon", [176, 48, 96]),
        (b"grey", [190, 190, 190]),
    ] {
        assert_eq!(parse_spec(spec), Some(rgb), "{spec:?}");
    }
    for spec in [
        &b""[..],
        b"#",
        b"#abcd",
        b"#1234567890123",
        b"#ggg",
        b"rgb:1/2/3/4",
        b"rgb:1/2",
        b"rgb:12345/0/0",
        b"rgb://",
        b"rgbi:nan/0/0",
        b"rgbi:0/0",
        b"rgbi:0/0/0/0",
        b"red@",
        b"red@x",
        b"red@\xff",
        b"r\xffd",
        b"nonsense",
    ] {
        assert_eq!(parse_spec(spec), None, "{spec:?}");
    }
}

#[test]
fn xterm_replies() {
    let mut out = Vec::new();
    write_query_reply(
        &mut out,
        XtermTarget::Palette(1),
        [0xcd, 0, 0],
        Terminator::Bel,
    );
    assert_eq!(out, b"\x1b]4;1;rgb:cdcd/0000/0000\x07");
    out.clear();
    write_query_reply(
        &mut out,
        XtermTarget::Dynamic(Dynamic::Foreground),
        [0xff, 0x01, 0x80],
        Terminator::St,
    );
    assert_eq!(out, b"\x1b]10;rgb:ffff/0101/8080\x1b\\");
    out.clear();
    write_query_reply(
        &mut out,
        XtermTarget::Dynamic(Dynamic::Background),
        [0; 3],
        Terminator::Bel,
    );
    write_query_reply(
        &mut out,
        XtermTarget::Dynamic(Dynamic::Cursor),
        [255; 3],
        Terminator::Bel,
    );
    assert_eq!(
        out,
        b"\x1b]11;rgb:0000/0000/0000\x07\x1b]12;rgb:ffff/ffff/ffff\x07"
    );
}

#[test]
fn control_replies() {
    let mut out = b"before".to_vec();
    let mut reply = ControlReply::new(&mut out);
    reply.colour(b"foreground", Some([0xff, 0, 0x0a]));
    reply.colour(b"cursor_text", None);
    reply.unknown(b"nonsense");
    reply.colour(b"007", Some([1, 2, 3]));
    assert!(reply.finish(Terminator::St));
    assert_eq!(
        out,
        b"before\x1b]21;foreground=rgb:ff/00/0a;cursor_text=;unknown=bm9uc2Vuc2U;007=rgb:01/02/03\x1b\\"
    );

    let mut out = Vec::new();
    let reply = ControlReply::new(&mut out);
    assert!(!reply.finish(Terminator::Bel));
    assert!(out.is_empty());
}

#[test]
fn unknown_keys_are_base64_without_padding() {
    for (key, encoded) in [
        (&b""[..], &b""[..]),
        (b"f", b"Zg"),
        (b"fo", b"Zm8"),
        (b"foo", b"Zm9v"),
        (b"256", b"MjU2"),
        (b"-1", b"LTE"),
        // 壊れた UTF-8 は U+FFFD（EF BF BD）にしてから
        (b"a\xffb", b"Ye+/vWI"),
        (b"x\xe3", b"eO+/vQ"),
        (b"\xe3\x81", b"77+9"),
    ] {
        let mut out = Vec::new();
        let mut reply = ControlReply::new(&mut out);
        reply.unknown(key);
        assert!(reply.finish(Terminator::Bel));
        let mut expected = b"\x1b]21;unknown=".to_vec();
        expected.extend_from_slice(encoded);
        expected.push(0x07);
        assert_eq!(out, expected, "{key:?}");
    }
}
