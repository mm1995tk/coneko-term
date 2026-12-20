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
    let a = GeneralKey::Action.byte();
    let i = ImageKey::ImageId.byte();
    let number = ImageKey::ImageNumber.byte();
    let error = [
        b'E',
        b'I',
        b'N',
        b'V',
        b'A',
        b'L',
        graphics::ERROR_SEPARATOR,
    ];
    // 本体の画像のテスト（`graphics/tests.rs`）が使う列。
    let cases: &[Case] = &[
        (
            &[
                (a, &[Action::TransmitAndDisplay.byte()]),
                (TransmissionKey::Format.byte(), b"100"),
                (i, b"1"),
            ],
            Some(b"AAAA"),
            b"\x1b_Ga=T,f=100,i=1;AAAA\x1b\\",
        ),
        (
            &[
                (a, &[Action::Put.byte()]),
                (i, b"1"),
                (DisplayKey::CursorMovement.byte(), b"1"),
                (DisplayKey::CellOffsetX.byte(), b"5"),
                (DisplayKey::CellOffsetY.byte(), b"2"),
            ],
            None,
            b"\x1b_Ga=p,i=1,C=1,X=5,Y=2\x1b\\",
        ),
        (
            &[
                (a, &[Action::Delete.byte()]),
                (
                    DeleteKey::Target.byte(),
                    &[Delete {
                        target: DeleteTarget::All,
                        free: true,
                    }
                    .byte()],
                ),
            ],
            None,
            b"\x1b_Ga=d,d=A\x1b\\",
        ),
        (
            &[
                (a, &[Action::Delete.byte()]),
                (
                    DeleteKey::Target.byte(),
                    &[Delete {
                        target: DeleteTarget::Image,
                        free: false,
                    }
                    .byte()],
                ),
                (i, b"2"),
            ],
            None,
            b"\x1b_Ga=d,d=i,i=2\x1b\\",
        ),
        (
            &[
                (a, &[Action::Animate.byte()]),
                (i, b"1"),
                (AnimationKey::State.byte(), b"3"),
                (AnimationKey::Loops.byte(), b"1"),
            ],
            None,
            b"\x1b_Ga=a,i=1,s=3,v=1\x1b\\",
        ),
        (
            &[
                (a, &[Action::Frame.byte()]),
                (i, b"1"),
                (FrameKey::Gap.byte(), b"-1"),
                (FrameKey::CompositionMode.byte(), b"1"),
            ],
            Some(b""),
            b"\x1b_Ga=f,i=1,z=-1,X=1;\x1b\\",
        ),
        (
            &[
                (a, &[Action::Compose.byte()]),
                (i, b"1"),
                (CompositionKey::SourceFrame.byte(), b"1"),
                (CompositionKey::DestinationFrame.byte(), b"2"),
                (CompositionKey::CompositionMode.byte(), b"1"),
            ],
            None,
            b"\x1b_Ga=c,i=1,r=1,c=2,C=1\x1b\\",
        ),
        (
            &[
                (TransmissionKey::Medium.byte(), &[Medium::Direct.byte()]),
                (
                    TransmissionKey::Compression.byte(),
                    &[Compression::Zlib.byte()],
                ),
                (TransmissionKey::More.byte(), b"1"),
                (GeneralKey::Quiet.byte(), b"2"),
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
            C0::Esc.byte(),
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
        bytes.extend([C0::Esc.byte(), C1::St.esc_final()]);
        assert_eq!(bytes, expected);
    }
}
