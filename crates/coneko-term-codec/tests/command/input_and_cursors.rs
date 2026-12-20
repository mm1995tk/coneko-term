use super::*;

#[test]
fn multi_cursor_commands() {
    use multi_cursor::{ColourTarget, CursorColour, Function as F, Shape, Target as T};
    assert_eq!(
        decode_all_splits(b"\x1b[> q\x1b[>1;2:1:2:3;0;4;4:1:1:2:2:9;7:1 q\x1b[>29:5 q"),
        vec![
            Ev::MultiCursor {
                function: F::QuerySupport,
                targets: vec![],
                params: vec![],
            },
            Ev::MultiCursor {
                function: F::Place(Some(Shape::Block)),
                targets: vec![
                    T::Point { row: 1, column: 2 },
                    T::MainCursor,
                    T::Screen,
                    T::Rectangle {
                        top: 1,
                        left: 1,
                        bottom: 2,
                        right: 2
                    },
                ],
                params: ps(&[
                    &[1],
                    &[2, 1, 2, 3],
                    &[0],
                    &[4],
                    &[4, 1, 1, 2, 2, 9],
                    &[7, 1]
                ]),
            },
            Ev::MultiCursor {
                function: F::Place(Some(Shape::FollowMain)),
                targets: vec![],
                params: ps(&[&[29, 5]]),
            },
        ]
    );
    assert_eq!(
        decode_all_splits(b"\x1b[>0;2:1:1 q\x1b[>30;2:1:2:3 q\x1b[>40;1 q\x1b[>100 q\x1b[>101;4 q"),
        vec![
            Ev::MultiCursor {
                function: F::Place(None),
                targets: vec![T::Point { row: 1, column: 1 }],
                params: ps(&[&[0], &[2, 1, 1]]),
            },
            Ev::MultiCursor {
                function: F::SetColour {
                    target: ColourTarget::Text,
                    colour: CursorColour::Rgb(1, 2, 3),
                },
                targets: vec![],
                params: ps(&[&[30], &[2, 1, 2, 3]]),
            },
            Ev::MultiCursor {
                function: F::SetColour {
                    target: ColourTarget::Cursor,
                    colour: CursorColour::Special,
                },
                targets: vec![],
                params: ps(&[&[40], &[1]]),
            },
            Ev::MultiCursor {
                function: F::QueryCursors,
                targets: vec![],
                params: ps(&[&[100]]),
            },
            Ev::MultiCursor {
                // 問い合わせの後の欄は座標として読まない
                function: F::QueryColours,
                targets: vec![],
                params: ps(&[&[101], &[4]]),
            },
        ]
    );
    // 知らない値・読めない色・印の無いもの（DECSCUSR）・中間バイトが 2 つ
    assert_eq!(
        decode_all_splits(b"\x1b[>7 q\x1b[>40;5:300 q\x1b[>30 q\x1b[2 q\x1b[>! q"),
        vec![
            raw_csi(&[&[7]], b" ", Some(b'>'), b'q'),
            raw_csi(&[&[40], &[5, 300]], b" ", Some(b'>'), b'q'),
            raw_csi(&[&[30]], b" ", Some(b'>'), b'q'),
            Ev::CursorStyle {
                appearance: Some(Appearance {
                    shape: cursor::Shape::Block,
                    blinking: false,
                }),
                params: ps(&[&[2]]),
            },
            raw_csi(&[], b"! ", Some(b'>'), b'q'),
        ]
    );
}

#[test]
fn keyboard_commands() {
    use keyboard::{Function as F, SetMode};
    let k = |function, params| Ev::Keyboard { function, params };
    assert_eq!(
        decode_all_splits(
            b"\x1b[>u\x1b[>1;2u\x1b[>3:5u\x1b[<u\x1b[<0u\x1b[<7u\x1b[=5u\x1b[=5;0u\x1b[=5;2u\x1b[=5:9;3:1u\x1b[=1;4u\x1b[=u\x1b[?u\x1b[?5u\x1b[>1 u\x1b[u\x1b[>4294967295u"
        ),
        vec![
            k(F::Push { flags: 0 }, vec![]),
            k(F::Push { flags: 1 }, ps(&[&[1], &[2]])),
            k(F::Push { flags: 3 }, ps(&[&[3, 5]])),
            k(F::Pop { count: 1 }, vec![]),
            k(F::Pop { count: 1 }, ps(&[&[0]])),
            k(F::Pop { count: 7 }, ps(&[&[7]])),
            k(
                F::Set {
                    flags: 5,
                    mode: SetMode::Replace
                },
                ps(&[&[5]])
            ),
            k(
                F::Set {
                    flags: 5,
                    mode: SetMode::Replace
                },
                ps(&[&[5], &[0]])
            ),
            k(
                F::Set {
                    flags: 5,
                    mode: SetMode::Set
                },
                ps(&[&[5], &[2]])
            ),
            k(
                F::Set {
                    flags: 5,
                    mode: SetMode::Reset
                },
                ps(&[&[5, 9], &[3, 1]])
            ),
            // 定義に無い mode は型にしない
            raw_csi(&[&[1], &[4]], b"", Some(b'='), b'u'),
            k(
                F::Set {
                    flags: 0,
                    mode: SetMode::Replace
                },
                vec![]
            ),
            k(F::Query, vec![]),
            k(F::Query, ps(&[&[5]])),
            // 中間バイトが付いたものと、印の無い `CSI u`（SCORC）は別のもの
            raw_csi(&[&[1]], b" ", Some(b'>'), b'u'),
            Ev::Cursor(cursor::Command::RestoreSco),
            // 対応しないビットも書かれたまま渡す（捨てるのは端末本体）
            k(F::Push { flags: 4294967295 }, ps(&[&[4294967295]])),
        ]
    );
}
