use super::*;

#[test]
fn prints_ascii_and_utf8() {
    assert_eq!(
        decode_all_splits(b"abc"),
        vec![Ev::Print('a'), Ev::Print('b'), Ev::Print('c')]
    );
    assert_eq!(
        decode_all_splits("aé日😀".as_bytes()),
        vec![
            Ev::Print('a'),
            Ev::Print('é'),
            Ev::Print('日'),
            Ev::Print('😀')
        ]
    );
}

#[test]
fn invalid_utf8_becomes_replacement_char() {
    assert_eq!(
        decode_all_splits(b"\xe6\x97a"),
        vec![Ev::Print('\u{FFFD}'), Ev::Print('a')]
    );
}

#[test]
fn c0_is_control() {
    assert_eq!(
        decode_all_splits(b"a\r\n\x07"),
        vec![
            Ev::Print('a'),
            Ev::Cursor(cursor::Command::CarriageReturn),
            Ev::Index(index::Command::LineFeed(index::Control::Lf)),
            Ev::Terminal(terminal::Command::Bell),
        ]
    );
}

fn designate(set: GraphicSet, final_byte: u8) -> Ev {
    Ev::Charset(charset::Command::Designate(Designation { set, final_byte }))
}

fn select(shift: LockingShift) -> Ev {
    Ev::Charset(charset::Command::Select(shift))
}

#[test]
fn designation_and_shift_controls() {
    assert_eq!(
        decode_all_splits(b"\x1b)0\x0ex\x0fx"),
        vec![
            designate(GraphicSet::G1, b'0'),
            select(LockingShift::Ls1),
            Ev::Print('x'),
            select(LockingShift::Ls0),
            Ev::Print('x'),
        ]
    );
}

#[test]
fn designation_to_each_set() {
    assert_eq!(
        decode_all_splits(b"\x1b(B\x1b)A\x1b*0\x1b+B"),
        vec![
            designate(GraphicSet::G0, b'B'),
            designate(GraphicSet::G1, b'A'),
            designate(GraphicSet::G2, b'0'),
            designate(GraphicSet::G3, b'B'),
        ]
    );
}

#[test]
fn designated_charset() {
    let charset_of = |input: &[u8]| match decode(input).as_slice() {
        [Ev::Charset(charset::Command::Designate(d))] => d.charset(),
        other => panic!("指定ではない: {other:?}"),
    };
    assert_eq!(
        charset_of(b"\x1b)0"),
        Some(charset::Charset94::DecSpecialGraphics)
    );
    assert_eq!(charset_of(b"\x1b(A"), Some(charset::Charset94::Uk));
    assert_eq!(charset_of(b"\x1b(B"), Some(charset::Charset94::Ascii));
    assert_eq!(charset_of(b"\x1b(C"), None);
}

#[test]
fn unsupported_designation_keeps_final_byte() {
    assert_eq!(
        decode_all_splits(b"\x1b(C\x1b)Z"),
        vec![
            designate(GraphicSet::G0, b'C'),
            designate(GraphicSet::G1, b'Z')
        ]
    );
}

#[test]
fn other_designations_stay_raw() {
    // 中間バイトが 2 つの指定と、96 文字集合の指定は、型を割り当てない
    assert_eq!(
        decode_all_splits(b"\x1b(%5\x1b-A\x1b#8"),
        vec![
            Ev::Esc(b"(%".to_vec(), b'5'),
            Ev::Esc(b"-".to_vec(), b'A'),
            Ev::Terminal(terminal::Command::AlignmentTest),
        ]
    );
}

#[test]
fn locking_shifts_by_escape() {
    assert_eq!(
        decode_all_splits(b"\x1bn\x1bo\x1bc"),
        vec![
            select(LockingShift::Ls2),
            select(LockingShift::Ls3),
            Ev::Terminal(terminal::Command::FullReset),
        ]
    );
}

#[test]
fn cursor_save_and_restore() {
    assert_eq!(
        decode_all_splits(b"\x1b7a\x1b8\x1b(7"),
        vec![
            Ev::Cursor(cursor::Command::Save),
            Ev::Print('a'),
            Ev::Cursor(cursor::Command::Restore),
            designate(GraphicSet::G0, b'7'),
        ]
    );
}

#[test]
fn dcs_preserves_header_and_data() {
    assert_eq!(
        decode_all_splits(b"\x1bP1;2$qm\x1b\\"),
        vec![Ev::Dcs {
            params: vec![vec![1], vec![2]],
            inter: b"$".to_vec(),
            marker: None,
            action: b'q',
            data: b"m".to_vec(),
        }]
    );
}

#[test]
fn apc_preserves_data() {
    assert_eq!(
        decode_all_splits(b"\x1b_Xa=q\x1b\\\x1b_\x1b\\"),
        vec![Ev::Apc(b"Xa=q".to_vec()), Ev::Apc(vec![])]
    );
}

#[test]
fn kitty_graphics_is_typed() {
    assert_eq!(
        decode_all_splits(b"\x1b_Ga=q\x1b\\\x1b_Ga=T,f=100;iVBO;Rw==\x1b\\\x1b_G\x1b\\"),
        vec![
            Ev::Graphics(b"a=q".to_vec(), None),
            Ev::Graphics(b"a=T,f=100".to_vec(), Some(b"iVBO;Rw==".to_vec())),
            Ev::Graphics(vec![], None),
        ]
    );
}

#[test]
fn sos_and_pm_are_discarded() {
    assert_eq!(
        decode_all_splits(b"\x1bXsecret\x1b\\a"),
        vec![Ev::Print('a')]
    );
    assert_eq!(decode_all_splits(b"\x1b^pm\x1b\\a"), vec![Ev::Print('a')]);
}

#[test]
fn can_cancels_sequence() {
    assert_eq!(
        decode_all_splits(b"\x1b[1\x18a"),
        vec![Ev::Control(0x18), Ev::Print('a')]
    );
}

#[test]
fn string_length_is_capped() {
    let mut decoder = Decoder::with_max_string_len(4);
    let mut rec = Rec::default();
    decoder.advance(&mut rec, b"\x1b]9;abcdefgh\x07");
    assert_eq!(rec.0, vec![Ev::Osc(b"9;ab".to_vec(), true)]);
}
