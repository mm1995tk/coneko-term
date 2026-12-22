//! ECMA-48 の APC と ST の間に kitty の画像制御データを組み合わせる。
use terminal_control_functions::ecma48::{C0, C1};
use terminal_control_functions::kitty::graphics::{
    self, Action, AnimationKey, CompositionKey, Compression, Delete, DeleteKey, DeleteTarget,
    DisplayKey, FrameKey, GeneralKey, ImageKey, Medium, TransmissionKey,
};

/// 制御データの `key=value` の並び。
type Keys<'a> = &'a [(u8, &'a [u8])];

/// 固定の列の 1 件（制御データ・本文・期待する列）。
type Case<'a> = (Keys<'a>, Option<&'a [u8]>, &'a [u8]);

// 画像の送信・表示・削除・アニメーションと返答で、キーの区切りと本文の境界を固定の列と比べる。
#[test]
fn graphics_sequences() {
    let a = u8::from(GeneralKey::Action);
    let i = u8::from(ImageKey::ImageId);
    let number = u8::from(ImageKey::ImageNumber);
    let error = [
        b'E',
        b'I',
        b'N',
        b'V',
        b'A',
        b'L',
        graphics::ERROR_SEPARATOR,
    ];
    // 本体の画像のテスト（`crates/coneko-term/tests/graphics/`）が使う列。
    let cases: &[Case] = &[
        (
            &[
                (a, &[u8::from(Action::TransmitAndDisplay)]),
                (u8::from(TransmissionKey::Format), b"100"),
                (i, b"1"),
            ],
            Some(b"AAAA"),
            b"\x1b_Ga=T,f=100,i=1;AAAA\x1b\\",
        ),
        (
            &[
                (a, &[u8::from(Action::Put)]),
                (i, b"1"),
                (u8::from(DisplayKey::CursorMovement), b"1"),
                (u8::from(DisplayKey::CellOffsetX), b"5"),
                (u8::from(DisplayKey::CellOffsetY), b"2"),
            ],
            None,
            b"\x1b_Ga=p,i=1,C=1,X=5,Y=2\x1b\\",
        ),
        (
            &[
                (a, &[u8::from(Action::Delete)]),
                (
                    u8::from(DeleteKey::Target),
                    &[u8::from(Delete {
                        target: DeleteTarget::All,
                        free: true,
                    })],
                ),
            ],
            None,
            b"\x1b_Ga=d,d=A\x1b\\",
        ),
        (
            &[
                (a, &[u8::from(Action::Delete)]),
                (
                    u8::from(DeleteKey::Target),
                    &[u8::from(Delete {
                        target: DeleteTarget::Image,
                        free: false,
                    })],
                ),
                (i, b"2"),
            ],
            None,
            b"\x1b_Ga=d,d=i,i=2\x1b\\",
        ),
        (
            &[
                (a, &[u8::from(Action::Animate)]),
                (i, b"1"),
                (u8::from(AnimationKey::State), b"3"),
                (u8::from(AnimationKey::Loops), b"1"),
            ],
            None,
            b"\x1b_Ga=a,i=1,s=3,v=1\x1b\\",
        ),
        (
            &[
                (a, &[u8::from(Action::Frame)]),
                (i, b"1"),
                (u8::from(FrameKey::Gap), b"-1"),
                (u8::from(FrameKey::CompositionMode), b"1"),
            ],
            Some(b""),
            b"\x1b_Ga=f,i=1,z=-1,X=1;\x1b\\",
        ),
        (
            &[
                (a, &[u8::from(Action::Compose)]),
                (i, b"1"),
                (u8::from(CompositionKey::SourceFrame), b"1"),
                (u8::from(CompositionKey::DestinationFrame), b"2"),
                (u8::from(CompositionKey::CompositionMode), b"1"),
            ],
            None,
            b"\x1b_Ga=c,i=1,r=1,c=2,C=1\x1b\\",
        ),
        (
            &[
                (
                    u8::from(TransmissionKey::Medium),
                    &[u8::from(Medium::Direct)],
                ),
                (
                    u8::from(TransmissionKey::Compression),
                    &[u8::from(Compression::Zlib)],
                ),
                (u8::from(TransmissionKey::More), b"1"),
                (u8::from(GeneralKey::Quiet), b"2"),
            ],
            Some(b"eJw="),
            b"\x1b_Gt=d,o=z,m=1,q=2;eJw=\x1b\\",
        ),
        // 返事。
        (
            &[(i, b"1"), (number, b"13")],
            Some(graphics::OK),
            b"\x1b_Gi=1,I=13;OK\x1b\\",
        ),
        (&[(i, b"2")], Some(&error), b"\x1b_Gi=2;EINVAL:\x1b\\"),
    ];

    for &(keys, body, expected) in cases {
        let mut bytes = vec![
            u8::from(C0::Esc),
            C1::Apc.esc_final(),
            graphics::APC_IDENTIFIER,
        ];
        for (i, &(key, value)) in keys.iter().enumerate() {
            if i > 0 {
                bytes.push(graphics::KEY_SEPARATOR);
            }
            bytes.extend([key, graphics::KEY_VALUE_SEPARATOR]);
            bytes.extend_from_slice(value);
        }
        if let Some(body) = body {
            bytes.push(graphics::CONTROL_DATA_END);
            bytes.extend_from_slice(body);
        }
        bytes.extend([u8::from(C0::Esc), C1::St.esc_final()]);
        assert_eq!(bytes, expected);
    }
}
