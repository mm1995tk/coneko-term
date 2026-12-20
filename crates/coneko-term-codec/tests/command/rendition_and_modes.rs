use super::*;

#[test]
fn rendition_attributes() {
    use Attribute as A;
    assert_eq!(
        decode_all_splits(b"\x1b[m\x1b[;1m\x1b[38;9;1;4:7;21;4:0;4m"),
        vec![
            Ev::Rendition {
                attributes: vec![A::Reset],
                params: vec![],
            },
            Ev::Rendition {
                attributes: vec![A::Reset, A::Bold],
                params: ps(&[&[0], &[1]]),
            },
            Ev::Rendition {
                // `38;9` は 9 を読み捨てる
                attributes: vec![
                    A::Bold,
                    A::Underline(UnderlineStyle::Other(7)),
                    A::Underline(UnderlineStyle::Double),
                    A::Underline(UnderlineStyle::None),
                    A::Underline(UnderlineStyle::Single),
                ],
                params: ps(&[&[38], &[9], &[1], &[4, 7], &[21], &[4, 0], &[4]]),
            },
        ]
    );
    assert_eq!(
        decode_all_splits(b"\x1b[38:2::1:2:3;48;5;300;58;5;9;3m\x1b[91;107;59;39;49;221;222;99m"),
        vec![
            Ev::Rendition {
                attributes: vec![
                    A::Foreground(Colour::Rgb(1, 2, 3)),
                    A::UnderlineColour(Colour::Indexed(9)),
                    A::Italic,
                ],
                params: ps(&[
                    &[38, 2, 0, 1, 2, 3],
                    &[48],
                    &[5],
                    &[300],
                    &[58],
                    &[5],
                    &[9],
                    &[3]
                ]),
            },
            Ev::Rendition {
                attributes: vec![
                    A::Foreground(Colour::Indexed(9)),
                    A::Background(Colour::Indexed(15)),
                    A::UnderlineColour(Colour::Default),
                    A::Foreground(Colour::Default),
                    A::Background(Colour::Default),
                    A::NotBold,
                    A::NotFaint,
                ],
                params: ps(&[&[91], &[107], &[59], &[39], &[49], &[221], &[222], &[99]]),
            },
        ]
    );
    // `;` 形式の数が足りない色・`:` 形式の 4 つの RGB・番号の色
    assert_eq!(
        decode_all_splits(b"\x1b[38:2:4:5:6;48:5:7;38;2;1;2m"),
        vec![Ev::Rendition {
            attributes: vec![
                A::Foreground(Colour::Rgb(4, 5, 6)),
                A::Background(Colour::Indexed(7)),
            ],
            params: ps(&[&[38, 2, 4, 5, 6], &[48, 5, 7], &[38], &[2], &[1], &[2]]),
        }]
    );
}

#[test]
fn rendition_with_marker_or_intermediate_stays_raw() {
    assert_eq!(
        decode_all_splits(b"\x1b[>4m\x1b[1$m\x1b[1!$m"),
        vec![
            raw_csi(&[&[4]], b"", Some(b'>'), b'm'),
            raw_csi(&[&[1]], b"$", None, b'm'),
            raw_csi(&[&[1]], b"!$", None, b'm'),
        ]
    );
}

#[test]
fn rect_commands() {
    use rect::{Area, Extent};
    use Attribute as A;
    let area = |top, left, bottom, right| Area {
        top,
        left,
        bottom,
        right,
    };
    assert_eq!(
        decode_all_splits(
            b"\x1b[1;2;3;4;7;38;9;1$r\x1b[0;0;0;0$t\x1b[1;1;1;1;38;9;1$t\x1b[*x\x1b[2*x\x1b[3*x"
        ),
        vec![
            Ev::Rect {
                op: RectOp::Change(area(1, 2, Some(3), Some(4)), vec![A::Inverse, A::Bold]),
                params: ps(&[&[1], &[2], &[3], &[4], &[7], &[38], &[9], &[1]]),
            },
            Ev::Rect {
                op: RectOp::Reverse(area(1, 1, None, None), vec![A::Reset]),
                params: ps(&[&[0], &[0], &[0], &[0]]),
            },
            Ev::Rect {
                // DECRARA は `38;9` の 9 を読み捨てない
                op: RectOp::Reverse(area(1, 1, Some(1), Some(1)), vec![A::CrossedOut, A::Bold]),
                params: ps(&[&[1], &[1], &[1], &[1], &[38], &[9], &[1]]),
            },
            Ev::Rect {
                op: RectOp::Extent(Extent::Stream),
                params: vec![],
            },
            Ev::Rect {
                op: RectOp::Extent(Extent::Rectangle),
                params: ps(&[&[2]]),
            },
            raw_csi(&[&[3]], b"*", None, b'x'),
        ]
    );
    assert_eq!(
        decode_all_splits(b"\x1b[?1$r\x1b[1!$t\x1b[$x"),
        vec![
            raw_csi(&[&[1]], b"$", Some(b'?'), b'r'),
            raw_csi(&[&[1]], b"!$", None, b't'),
            raw_csi(&[], b"$", None, b'x'),
        ]
    );
}

#[test]
fn mode_commands() {
    use PrivateMode as P;
    assert_eq!(
        decode_all_splits(b"\x1b[?1;25:1;9999h\x1b[4;20;25l\x1b[?s\x1b[?1000;1049r\x1b=\x1b>"),
        vec![
            Ev::Mode {
                op: ModeOp::Set(
                    Kind::Private,
                    vec![
                        Mode::Private(P::CursorKeys),
                        Mode::Private(P::CursorVisible),
                        Mode::Private(P::Other(9999)),
                    ]
                ),
                params: ps(&[&[1], &[25, 1], &[9999]]),
            },
            Ev::Mode {
                op: ModeOp::Reset(
                    Kind::Ansi,
                    vec![
                        Mode::Ansi(AnsiMode::Insert),
                        Mode::Ansi(AnsiMode::LinefeedNewline),
                        Mode::Ansi(AnsiMode::Other(25)),
                    ]
                ),
                params: ps(&[&[4], &[20], &[25]]),
            },
            Ev::Mode {
                op: ModeOp::Save(None),
                params: vec![],
            },
            Ev::Mode {
                op: ModeOp::Restore(Some(vec![
                    Mode::Private(P::NormalMouse),
                    Mode::Private(P::AlternateScreenSaveCursor),
                ])),
                params: ps(&[&[1000], &[1049]]),
            },
            Ev::Mode {
                op: ModeOp::Keypad(Keypad::Application),
                params: vec![],
            },
            Ev::Mode {
                op: ModeOp::Keypad(Keypad::Numeric),
                params: vec![],
            },
        ]
    );
    // 印・中間バイトの違うもの、中間バイト付きの ESC（SCOSC・DECSTBM は、型を割り当てた別の機能）
    assert_eq!(
        decode_all_splits(b"\x1b[>1h\x1b[?1!h\x1b[?1$h\x1b[s\x1b[r\x1b[>s\x1b#="),
        vec![
            raw_csi(&[&[1]], b"", Some(b'>'), b'h'),
            raw_csi(&[&[1]], b"!", Some(b'?'), b'h'),
            raw_csi(&[&[1]], b"$", Some(b'?'), b'h'),
            Ev::Cursor(cursor::Command::SaveSco),
            Ev::Scroll {
                function: scroll::Function::SetRegion(scroll::Region {
                    top: 1,
                    bottom: None,
                }),
                params: vec![],
            },
            raw_csi(&[], b"", Some(b'>'), b's'),
            Ev::Esc(b"#".to_vec(), b'='),
        ]
    );
}
