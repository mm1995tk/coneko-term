//! 型から独立して書いた固定のバイト列と定義を比べ、値の誤った変更を検出する。

use crate::charset::Charset94;
use crate::dec;
use crate::ecma35::GraphicSet;
use crate::ecma48::{IndependentControl, LockingShift, C0};

#[test]
fn fixed_sequences() {
    // 本体の文字セットのテスト（`terminal/tests.rs` の `\x1b(0lqk\x1b(Bq`・`\x1b)0x\x0ex\x0fx`・
    // `a\x1b(0\x1b7\x1b(Bq\x1b8q`）が使う列を、1 つずつ型から組み立てて比べる。
    assert_eq!(
        &b"\x1b)0"[..],
        &[
            C0::Esc.byte(),
            GraphicSet::G1.designator_94(),
            Charset94::DecSpecialGraphics.final_byte(),
        ]
    );
    assert_eq!(
        &b"\x1b(0"[..],
        &[
            C0::Esc.byte(),
            GraphicSet::G0.designator_94(),
            Charset94::DecSpecialGraphics.final_byte(),
        ]
    );
    assert_eq!(
        &b"\x1b(B"[..],
        &[
            C0::Esc.byte(),
            GraphicSet::G0.designator_94(),
            Charset94::Ascii.final_byte(),
        ]
    );
    assert_eq!(
        &b"\x1b(A"[..],
        &[
            C0::Esc.byte(),
            GraphicSet::G0.designator_94(),
            Charset94::Uk.final_byte(),
        ]
    );
    assert_eq!(
        &b"\x1b*B"[..],
        &[
            C0::Esc.byte(),
            GraphicSet::G2.designator_94(),
            Charset94::Ascii.final_byte(),
        ]
    );
    assert_eq!(
        &b"\x1b+A"[..],
        &[
            C0::Esc.byte(),
            GraphicSet::G3.designator_94(),
            Charset94::Uk.final_byte(),
        ]
    );
    assert_eq!(
        &b"\x1bn"[..],
        &[C0::Esc.byte(), IndependentControl::Ls2.byte()]
    );
    assert_eq!(
        &b"\x1bo"[..],
        &[C0::Esc.byte(), IndependentControl::Ls3.byte()]
    );
    assert_eq!(
        &b"\x1b7"[..],
        &[C0::Esc.byte(), dec::EscFinal::Decsc.byte()]
    );
    assert_eq!(
        &b"\x1b8"[..],
        &[C0::Esc.byte(), dec::EscFinal::Decrc.byte()]
    );
    assert_eq!(&b"\x0e"[..], &[C0::So.byte()]);
    assert_eq!(&b"\x0f"[..], &[C0::Si.byte()]);
}

#[test]
fn c0_from_byte() {
    const EXPECTED: [u8; 3] = [0x0E, 0x0F, 0x1B];
    for b in 0u8..=255 {
        assert_eq!(C0::from_byte(b).is_some(), EXPECTED.contains(&b));
    }
    assert_eq!(C0::from_byte(0x0E), Some(C0::So));
    assert_eq!(C0::from_byte(0x0F), Some(C0::Si));
    assert_eq!(C0::from_byte(0x1B), Some(C0::Esc));
}

#[test]
fn independent_control_from_byte() {
    const EXPECTED: [u8; 2] = *b"no";
    for b in 0u8..=255 {
        assert_eq!(
            IndependentControl::from_byte(b).is_some(),
            EXPECTED.contains(&b)
        );
    }
    assert_eq!(
        IndependentControl::from_byte(b'n'),
        Some(IndependentControl::Ls2)
    );
    assert_eq!(
        IndependentControl::from_byte(b'o'),
        Some(IndependentControl::Ls3)
    );
}

#[test]
fn graphic_set_from_designator_94() {
    const EXPECTED: [u8; 4] = *b"()*+";
    for b in 0u8..=255 {
        assert_eq!(
            GraphicSet::from_designator_94(b).is_some(),
            EXPECTED.contains(&b)
        );
    }
    assert_eq!(GraphicSet::from_designator_94(b'('), Some(GraphicSet::G0));
    assert_eq!(GraphicSet::from_designator_94(b')'), Some(GraphicSet::G1));
    assert_eq!(GraphicSet::from_designator_94(b'*'), Some(GraphicSet::G2));
    assert_eq!(GraphicSet::from_designator_94(b'+'), Some(GraphicSet::G3));
}

#[test]
fn charset94_from_final() {
    const EXPECTED: [u8; 3] = *b"0AB";
    for b in 0u8..=255 {
        assert_eq!(Charset94::from_final(b).is_some(), EXPECTED.contains(&b));
    }
    assert_eq!(
        Charset94::from_final(b'0'),
        Some(Charset94::DecSpecialGraphics)
    );
    assert_eq!(Charset94::from_final(b'A'), Some(Charset94::Uk));
    assert_eq!(Charset94::from_final(b'B'), Some(Charset94::Ascii));
}

#[test]
fn dec_esc_final_from_byte() {
    const EXPECTED: [u8; 2] = *b"78";
    for b in 0u8..=255 {
        assert_eq!(dec::EscFinal::from_byte(b).is_some(), EXPECTED.contains(&b));
    }
    assert_eq!(dec::EscFinal::from_byte(b'7'), Some(dec::EscFinal::Decsc));
    assert_eq!(dec::EscFinal::from_byte(b'8'), Some(dec::EscFinal::Decrc));
}

#[test]
fn round_trip() {
    for x in [C0::So, C0::Si, C0::Esc] {
        assert_eq!(C0::from_byte(x.byte()), Some(x));
    }
    for x in [IndependentControl::Ls2, IndependentControl::Ls3] {
        assert_eq!(IndependentControl::from_byte(x.byte()), Some(x));
    }
    for x in [
        GraphicSet::G0,
        GraphicSet::G1,
        GraphicSet::G2,
        GraphicSet::G3,
    ] {
        assert_eq!(GraphicSet::from_designator_94(x.designator_94()), Some(x));
    }
    for x in [
        Charset94::DecSpecialGraphics,
        Charset94::Uk,
        Charset94::Ascii,
    ] {
        assert_eq!(Charset94::from_final(x.final_byte()), Some(x));
    }
    for x in [dec::EscFinal::Decsc, dec::EscFinal::Decrc] {
        assert_eq!(dec::EscFinal::from_byte(x.byte()), Some(x));
    }
}

#[test]
fn ranges() {
    // lib.rs の「置き場」の規則を守る。独立した制御機能は Fs、DEC の私用の制御機能は Fp に置く。
    for x in [IndependentControl::Ls2, IndependentControl::Ls3] {
        assert!((0x60..=0x7E).contains(&x.byte()));
    }
    for x in [dec::EscFinal::Decsc, dec::EscFinal::Decrc] {
        assert!((0x30..=0x3F).contains(&x.byte()));
    }
}

#[test]
fn context_distinguishes_same_byte() {
    assert_eq!(
        Charset94::from_final(0x30),
        Some(Charset94::DecSpecialGraphics)
    );
    assert_eq!(dec::EscFinal::from_byte(0x30), None);
    assert_eq!(IndependentControl::from_byte(0x30), None);
    assert_eq!(C0::from_byte(0x30), None);
    assert_eq!(GraphicSet::from_designator_94(0x30), None);

    assert_eq!(dec::EscFinal::from_byte(0x37), Some(dec::EscFinal::Decsc));
    assert_eq!(Charset94::from_final(0x37), None);
    assert_eq!(IndependentControl::from_byte(0x37), None);

    assert_eq!(Charset94::from_final(0x41), Some(Charset94::Uk));
    assert_eq!(dec::EscFinal::from_byte(0x41), None);
    assert_eq!(IndependentControl::from_byte(0x41), None);
}

#[test]
fn locking_shift() {
    assert_eq!(LockingShift::from_c0(C0::Si), Some(LockingShift::Ls0));
    assert_eq!(LockingShift::Ls0.invokes(), GraphicSet::G0);
    assert_eq!(LockingShift::from_c0(C0::So), Some(LockingShift::Ls1));
    assert_eq!(LockingShift::Ls1.invokes(), GraphicSet::G1);
    assert_eq!(LockingShift::from_c0(C0::Esc), None);
    assert_eq!(
        LockingShift::from_independent_control(IndependentControl::Ls2),
        Some(LockingShift::Ls2)
    );
    assert_eq!(LockingShift::Ls2.invokes(), GraphicSet::G2);
    assert_eq!(
        LockingShift::from_independent_control(IndependentControl::Ls3),
        Some(LockingShift::Ls3)
    );
    assert_eq!(LockingShift::Ls3.invokes(), GraphicSet::G3);
}
