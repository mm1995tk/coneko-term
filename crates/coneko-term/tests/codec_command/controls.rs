use super::*;

/// 不正な UTF-8 は置換文字にし、SOS と PM の中身は捨てる。
/// 各区間の直後の文字が欠けずに届くかを見る。
#[test]
fn text_resumes_after_invalid_utf8_and_discarded_strings() {
    assert_eq!(
        decode_all_splits(b"\xe6\x97a\x1bXsecret\x1b\\b\x1b^pm\x1b\\c"),
        vec![
            Ev::Print('\u{fffd}'),
            Ev::Print('a'),
            Ev::Print('b'),
            Ev::Print('c')
        ]
    );
}

/// 通常の文字に続く CR・LF・BEL が、それぞれカーソル・行送り・ベルの命令として入力順に届く。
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

/// G1 の文字集合を指定してから SO・SI で使用枠を切り替える。
/// 間にある文字と切り替えの順序を保つ。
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

/// ESC の中間バイトで指定先の枠が決まる。
/// 連続する指定でも、各枠と終端バイトの組が入れ替わらない。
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

/// 未知の文字集合でも指定の構文は成立する。
/// 呼び出し側が判断できるよう、枠と未知の終端バイトを渡す。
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

/// 未対応の文字集合指定を生の ESC として渡し、直後の画面調整命令は通常どおり認識する。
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

/// ESC で使用枠を切り替えた直後のリセットが、文字集合の命令に吸収されない。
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

/// 同じ終端バイト 7 でも、ESC 7 はカーソル保存、ESC ( 7 は文字集合指定として届く。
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

/// パーサーが分けた DCS のヘッダーと本文を、未対応の命令として欠落なく呼び出し側に渡す。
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

/// 画像以外の APC と空の APC が連続しても、独立した二つの生の命令として届く。
#[test]
fn apc_preserves_data() {
    assert_eq!(
        decode_all_splits(b"\x1b_Xa=q\x1b\\\x1b_\x1b\\"),
        vec![Ev::Apc(b"Xa=q".to_vec()), Ev::Apc(vec![])]
    );
}

/// G で始まる APC が画像命令になる。
/// 本文中のセミコロンを含め、制御部と画像データの境界を保つ。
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

/// CSI の途中で CAN が来たら、未完成の命令は発行せず、CAN と次の文字を順に渡す。
#[test]
fn can_cancels_sequence() {
    assert_eq!(
        decode_all_splits(b"\x1b[1\x18a"),
        vec![Ev::Control(0x18), Ev::Print('a')]
    );
}

/// Decoder に指定した長さの上限が内部のパーサーにも伝わり、呼び出し側に届く OSC の長さを制限する。
#[test]
fn string_length_is_capped() {
    let mut decoder = Decoder::with_max_string_len(4);
    let mut rec = Rec::default();
    decoder.advance(&mut rec, b"\x1b]9;abcdefgh\x07");
    assert_eq!(rec.0, vec![Ev::Osc(b"9;ab".to_vec(), true)]);
}
