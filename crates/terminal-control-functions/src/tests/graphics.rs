//! kitty graphics protocol（#169）の識別子と値を、型から独立して書いた固定の値と比べる。

use crate::ecma48::{C0, C1};
use crate::kitty::graphics::{
    self, Action, AnimationKey, AnimationState, CompositionKey, CompositionMode, Compression,
    CursorMovement, Delete, DeleteKey, DeleteTarget, DisplayKey, Format, FrameKey, GeneralKey,
    ImageKey, Medium, More, PlacementKind, Quiet, TransmissionKey,
};

/// APC の 7 ビットの導入（`ESC _`）。APC は規格定義の crate にまだ無いので、固定の字で書く。
const APC_FINAL: u8 = b'_';

/// 制御データの `key=value` の並び。
type Keys<'a> = &'a [(u8, &'a [u8])];

/// 固定の列の 1 件（制御データ・本文・期待する列）。
type Case<'a> = (Keys<'a>, Option<&'a [u8]>, &'a [u8]);

/// 字の集合を作る関数。
type Group = fn() -> [bool; 256];

/// `ESC _ G <キー>=<値>,… ; <本文> ESC \` を組み立てる。
fn apc(keys: Keys, body: Option<&[u8]>, out: &mut [u8; 64]) -> usize {
    let mut n = 0;
    let mut put = |b: u8| {
        out[n] = b;
        n += 1;
    };
    put(C0::Esc.byte());
    put(APC_FINAL);
    put(graphics::APC_IDENTIFIER);
    for (i, &(key, value)) in keys.iter().enumerate() {
        if i > 0 {
            put(graphics::KEY_SEPARATOR);
        }
        put(key);
        put(graphics::KEY_VALUE_SEPARATOR);
        value.iter().for_each(|&b| put(b));
    }
    if let Some(body) = body {
        put(graphics::CONTROL_DATA_END);
        body.iter().for_each(|&b| put(b));
    }
    put(C0::Esc.byte());
    put(C1::St.esc_final());
    n
}

#[test]
fn fixed_sequences() {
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
        let mut out = [0; 64];
        let n = apc(keys, body, &mut out);
        assert_eq!(&out[..n], expected);
    }
}

/// `from_byte` が `Some` になる字を 0x00〜0xFF で集め、往復を確かめる。
fn bytes_of<T: Copy>(from: fn(u8) -> Option<T>, to: fn(T) -> u8) -> [bool; 256] {
    let mut defined = [false; 256];
    for b in 0..=u8::MAX {
        if let Some(v) = from(b) {
            assert_eq!(to(v), b);
            defined[b as usize] = true;
        }
    }
    defined
}

fn set(bytes: &[u8]) -> [bool; 256] {
    let mut s = [false; 256];
    for &b in bytes {
        assert!(!s[b as usize], "duplicate {}", b as char);
        s[b as usize] = true;
    }
    s
}

const GENERAL: &[u8] = b"aqe";
const IMAGE: &[u8] = b"iIp";
const TRANSMISSION: &[u8] = b"ftsvSOomN";
const DISPLAY: &[u8] = b"xywhXYcrCUzPQHV";
const FRAME: &[u8] = b"xycrzXY";
const COMPOSITION: &[u8] = b"crxywhXYC";
const ANIMATION: &[u8] = b"srzcv";
const DELETE: &[u8] = b"dxyz";

fn general() -> [bool; 256] {
    bytes_of(GeneralKey::from_byte, GeneralKey::byte)
}
fn image() -> [bool; 256] {
    bytes_of(ImageKey::from_byte, ImageKey::byte)
}
fn transmission() -> [bool; 256] {
    bytes_of(TransmissionKey::from_byte, TransmissionKey::byte)
}
fn display() -> [bool; 256] {
    bytes_of(DisplayKey::from_byte, DisplayKey::byte)
}
fn frame() -> [bool; 256] {
    bytes_of(FrameKey::from_byte, FrameKey::byte)
}
fn composition() -> [bool; 256] {
    bytes_of(CompositionKey::from_byte, CompositionKey::byte)
}
fn animation() -> [bool; 256] {
    bytes_of(AnimationKey::from_byte, AnimationKey::byte)
}
fn delete() -> [bool; 256] {
    bytes_of(DeleteKey::from_byte, DeleteKey::byte)
}

#[test]
fn keys_match_the_fixed_lists() {
    assert_eq!(general(), set(GENERAL));
    assert_eq!(image(), set(IMAGE));
    assert_eq!(transmission(), set(TRANSMISSION));
    assert_eq!(display(), set(DISPLAY));
    assert_eq!(frame(), set(FRAME));
    assert_eq!(composition(), set(COMPOSITION));
    assert_eq!(animation(), set(ANIMATION));
    assert_eq!(delete(), set(DELETE));
}

#[test]
fn keys_used_by_one_action_do_not_overlap() {
    // 動作ごとに使う区分（モジュールの説明の表）。
    let groups: &[(&[u8], &[Group])] = &[
        (b"tq", &[general, image, transmission]),
        (b"T", &[general, image, transmission, display]),
        (b"p", &[general, image, display]),
        (b"f", &[general, image, transmission, frame]),
        (b"c", &[general, image, composition]),
        (b"a", &[general, image, animation]),
        (b"d", &[general, image, delete]),
    ];
    let mut actions = [false; 256];
    for &(names, sets) in groups {
        for &name in names {
            assert!(Action::from_byte(name).is_some());
            actions[name as usize] = true;
        }
        let mut seen = [false; 256];
        for group in sets {
            for (b, &defined) in group().iter().enumerate() {
                if defined {
                    assert!(!seen[b], "{} in a={:?}", b as u8 as char, names);
                    seen[b] = true;
                }
            }
        }
    }
    // 8 種の動作がどれも一覧にある。
    assert_eq!(actions, bytes_of(Action::from_byte, Action::byte));
}

#[test]
fn image_keys_are_not_in_other_groups() {
    for &b in IMAGE {
        for group in [
            general,
            transmission,
            display,
            frame,
            composition,
            animation,
            delete,
        ] {
            assert!(!group()[b as usize], "{}", b as char);
        }
    }
}

#[test]
fn same_key_means_different_things_by_context() {
    assert_eq!(DisplayKey::from_byte(b'c'), Some(DisplayKey::Columns));
    assert_eq!(FrameKey::from_byte(b'c'), Some(FrameKey::BaseFrame));
    assert_eq!(
        CompositionKey::from_byte(b'c'),
        Some(CompositionKey::DestinationFrame)
    );
    assert_eq!(
        AnimationKey::from_byte(b'c'),
        Some(AnimationKey::CurrentFrame)
    );

    assert_eq!(DisplayKey::from_byte(b'r'), Some(DisplayKey::Rows));
    assert_eq!(FrameKey::from_byte(b'r'), Some(FrameKey::EditedFrame));
    assert_eq!(
        CompositionKey::from_byte(b'r'),
        Some(CompositionKey::SourceFrame)
    );
    assert_eq!(AnimationKey::from_byte(b'r'), Some(AnimationKey::Frame));

    assert_eq!(
        TransmissionKey::from_byte(b's'),
        Some(TransmissionKey::Width)
    );
    assert_eq!(AnimationKey::from_byte(b's'), Some(AnimationKey::State));
    assert_eq!(
        TransmissionKey::from_byte(b'v'),
        Some(TransmissionKey::Height)
    );
    assert_eq!(AnimationKey::from_byte(b'v'), Some(AnimationKey::Loops));

    assert_eq!(DisplayKey::from_byte(b'x'), Some(DisplayKey::SourceLeft));
    assert_eq!(FrameKey::from_byte(b'x'), Some(FrameKey::Left));
    assert_eq!(
        CompositionKey::from_byte(b'x'),
        Some(CompositionKey::DestinationLeft)
    );
    assert_eq!(DeleteKey::from_byte(b'x'), Some(DeleteKey::X));

    assert_eq!(DisplayKey::from_byte(b'X'), Some(DisplayKey::CellOffsetX));
    assert_eq!(FrameKey::from_byte(b'X'), Some(FrameKey::CompositionMode));
    assert_eq!(
        CompositionKey::from_byte(b'X'),
        Some(CompositionKey::SourceLeft)
    );
    assert_eq!(DisplayKey::from_byte(b'Y'), Some(DisplayKey::CellOffsetY));
    assert_eq!(FrameKey::from_byte(b'Y'), Some(FrameKey::BackgroundColour));

    assert_eq!(
        DisplayKey::from_byte(b'C'),
        Some(DisplayKey::CursorMovement)
    );
    assert_eq!(
        CompositionKey::from_byte(b'C'),
        Some(CompositionKey::CompositionMode)
    );

    assert_eq!(DisplayKey::from_byte(b'z'), Some(DisplayKey::ZIndex));
    assert_eq!(FrameKey::from_byte(b'z'), Some(FrameKey::Gap));
    assert_eq!(AnimationKey::from_byte(b'z'), Some(AnimationKey::Gap));
    assert_eq!(DeleteKey::from_byte(b'z'), Some(DeleteKey::Z));

    // `q` は全体の区分の返事の抑え方で、`Q` は表示の区分の親の配置。
    assert_eq!(GeneralKey::from_byte(b'q'), Some(GeneralKey::Quiet));
    assert_eq!(
        DisplayKey::from_byte(b'Q'),
        Some(DisplayKey::ParentPlacementId)
    );
}

/// `from_number` が `Some` になる値を 0〜65535 と、定義した値 + 65536 などで確かめる。
fn check_numbers<T: Copy + core::fmt::Debug + PartialEq>(
    from: fn(u32) -> Option<T>,
    to: fn(T) -> u32,
    expected: &[u32],
) {
    for n in 0..=u16::MAX as u32 {
        let v = from(n);
        assert_eq!(v.is_some(), expected.contains(&n), "{n}");
        if let Some(v) = v {
            assert_eq!(to(v), n);
        }
    }
    assert_eq!(from(u32::MAX), None);
    for &n in expected {
        assert_eq!(from(n + 65536), None);
        assert_eq!(from(n + 131072), None);
        assert_eq!(from(u32::MAX - 65535 + n), None);
    }
}

#[test]
fn numbers_match_the_fixed_lists() {
    check_numbers(Quiet::from_number, Quiet::number, &[0, 1, 2]);
    check_numbers(Format::from_number, Format::number, &[8, 16, 24, 32, 100]);
    check_numbers(More::from_number, More::number, &[0, 1]);
    check_numbers(CursorMovement::from_number, CursorMovement::number, &[0, 1]);
    check_numbers(PlacementKind::from_number, PlacementKind::number, &[0, 1]);
    check_numbers(
        CompositionMode::from_number,
        CompositionMode::number,
        &[0, 1],
    );
    check_numbers(
        AnimationState::from_number,
        AnimationState::number,
        &[1, 2, 3],
    );

    assert_eq!(Format::Rgb.number(), 24);
    assert_eq!(Format::Rgba.number(), 32);
    assert_eq!(Format::Png.number(), 100);
    assert_eq!(Quiet::ReportFailures.number(), 1);
    assert_eq!(Quiet::ReportNothing.number(), 2);
    assert_eq!(AnimationState::Stop.number(), 1);
    assert_eq!(AnimationState::Loading.number(), 2);
    assert_eq!(AnimationState::Run.number(), 3);
    assert_eq!(graphics::INFINITE_LOOPS, 1);
    assert_eq!(graphics::USAGE_HINT_TRANSIENT, 1);
    assert_eq!(graphics::BELOW_BACKGROUND_Z_INDEX, i32::MIN / 2);
}

#[test]
fn letters_match_the_fixed_lists() {
    assert_eq!(bytes_of(Action::from_byte, Action::byte), set(b"tTqpdfac"));
    assert_eq!(bytes_of(Medium::from_byte, Medium::byte), set(b"dfts"));
    assert_eq!(
        bytes_of(Compression::from_byte, Compression::byte),
        set(b"z")
    );
    assert_eq!(
        bytes_of(DeleteTarget::from_byte, DeleteTarget::byte),
        set(b"aincfpqrxyz")
    );
    assert_eq!(
        bytes_of(Delete::from_byte, Delete::byte),
        set(b"aAiInNcCfFpPqQrRxXyYzZ")
    );
    for b in 0..=u8::MAX {
        if let Some(d) = Delete::from_byte(b) {
            assert_eq!(d.free, b.is_ascii_uppercase());
            assert_eq!(d.target.byte(), b.to_ascii_lowercase());
        }
    }
    assert_eq!(graphics::APC_IDENTIFIER, b'G');
    assert_eq!(graphics::OK, b"OK");
}

#[test]
fn same_value_means_different_things_by_context() {
    assert_eq!(Quiet::from_number(1), Some(Quiet::ReportFailures));
    assert_eq!(More::from_number(1), Some(More::Remaining));
    assert_eq!(CursorMovement::from_number(1), Some(CursorMovement::Stay));
    assert_eq!(PlacementKind::from_number(1), Some(PlacementKind::Virtual));
    assert_eq!(
        CompositionMode::from_number(1),
        Some(CompositionMode::Overwrite)
    );
    assert_eq!(AnimationState::from_number(1), Some(AnimationState::Stop));

    assert_eq!(Action::from_byte(b'c'), Some(Action::Compose));
    assert_eq!(DeleteTarget::from_byte(b'c'), Some(DeleteTarget::Cursor));
    assert_eq!(Action::from_byte(b'f'), Some(Action::Frame));
    assert_eq!(Medium::from_byte(b'f'), Some(Medium::File));
    assert_eq!(DeleteTarget::from_byte(b'f'), Some(DeleteTarget::Frames));
    assert_eq!(Action::from_byte(b't'), Some(Action::Transmit));
    assert_eq!(Medium::from_byte(b't'), Some(Medium::TemporaryFile));
    // `T` は動作では送って表示するで、`d=` には無い。
    assert_eq!(Action::from_byte(b'T'), Some(Action::TransmitAndDisplay));
    assert_eq!(Delete::from_byte(b'T'), None);
}

#[test]
fn placeholder_and_diacritics() {
    assert_eq!(graphics::PLACEHOLDER as u32, 0x10EEEE);
    let table = &graphics::ROW_COLUMN_DIACRITICS;
    assert_eq!(table.len(), 297);
    // 字の小さい順で、重複が無い（二分探索の前提）。
    assert!(table.windows(2).all(|w| w[0] < w[1]));
    // kitty の `rowcolumn-diacritics.txt` の固定の値。
    let fixed: &[(u32, u32)] = &[
        (0, 0x0305),
        (1, 0x030D),
        (2, 0x030E),
        (99, 0x074A),
        (295, 0x1D243),
        (296, 0x1D244),
    ];
    for &(n, c) in fixed {
        assert_eq!(graphics::diacritic(n).map(|c| c as u32), Some(c));
    }
    // 表の全部の字の符号位置の和。表の値が 1 つでも変われば変わる。
    assert_eq!(table.iter().map(|&c| c as u32).sum::<u32>(), 4_545_336);
    for (n, &c) in table.iter().enumerate() {
        assert_eq!(graphics::diacritic(n as u32), Some(c));
        assert_eq!(graphics::diacritic_number(c), Some(n as u32));
    }
    assert_eq!(graphics::diacritic(297), None);
    assert_eq!(graphics::diacritic(u32::MAX), None);
    assert_eq!(graphics::diacritic_number('a'), None);
    assert_eq!(graphics::diacritic_number(graphics::PLACEHOLDER), None);
    assert_eq!(graphics::diacritic_number('\u{0306}'), None);
}
