//! 文字セットの経路（#166）で使う識別子を、型から独立して書いた固定のバイト列と比べる。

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
    const EXPECTED: [u8; 12] = [
        0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x18, 0x1A, 0x1B,
    ];
    for b in 0u8..=255 {
        assert_eq!(C0::from_byte(b).is_some(), EXPECTED.contains(&b));
    }
    assert_eq!(C0::from_byte(0x07), Some(C0::Bel));
    assert_eq!(C0::from_byte(0x08), Some(C0::Bs));
    assert_eq!(C0::from_byte(0x09), Some(C0::Ht));
    assert_eq!(C0::from_byte(0x0A), Some(C0::Lf));
    assert_eq!(C0::from_byte(0x0B), Some(C0::Vt));
    assert_eq!(C0::from_byte(0x0C), Some(C0::Ff));
    assert_eq!(C0::from_byte(0x0D), Some(C0::Cr));
    assert_eq!(C0::from_byte(0x0E), Some(C0::So));
    assert_eq!(C0::from_byte(0x0F), Some(C0::Si));
    assert_eq!(C0::from_byte(0x18), Some(C0::Can));
    assert_eq!(C0::from_byte(0x1A), Some(C0::Sub));
    assert_eq!(C0::from_byte(0x1B), Some(C0::Esc));
}

/// VT パーサーの状態機械が使うバイトを、固定の値と比べる（#193）。
#[test]
fn parser_bytes() {
    use crate::ecma48::{sequence_byte as sb, C1, DEL};
    assert_eq!(
        [
            C0::Can.byte(),
            C0::Sub.byte(),
            C0::Esc.byte(),
            C0::Bel.byte(),
            DEL
        ],
        [0x18, 0x1A, 0x1B, 0x07, 0x7F]
    );
    // ESC のあとの終端バイト（7 ビットでの表し方）。
    assert_eq!(
        [
            C1::Csi.esc_final(),
            C1::Osc.esc_final(),
            C1::Dcs.esc_final(),
            C1::Apc.esc_final(),
            C1::Sos.esc_final(),
            C1::Pm.esc_final(),
            C1::St.esc_final(),
        ],
        *b"[]P_X^\\"
    );
    // 8 ビットでの表し方。
    assert_eq!(
        [
            C1::Dcs.byte(),
            C1::Sos.byte(),
            C1::Csi.byte(),
            C1::Pm.byte(),
            C1::Apc.byte()
        ],
        [0x90, 0x98, 0x9B, 0x9E, 0x9F]
    );
    assert_eq!(C1::from_byte(0x9B), Some(C1::Csi));
    assert_eq!(C1::from_esc_final(b'['), Some(C1::Csi));
    assert_eq!(C1::from_esc_final(b'\\'), Some(C1::St));
    // バイトの範囲。
    assert_eq!(
        (sb::INTERMEDIATE_FIRST, sb::INTERMEDIATE_LAST),
        (b' ', b'/')
    );
    assert_eq!((sb::PARAMETER_FIRST, sb::PARAMETER_LAST), (b'0', b'?'));
    assert_eq!((sb::DIGIT_FIRST, sb::DIGIT_LAST), (b'0', b'9'));
    assert_eq!((sb::SUB_SEPARATOR, sb::SEPARATOR), (b':', b';'));
    assert_eq!((sb::PRIVATE_FIRST, sb::PRIVATE_LAST), (b'<', b'?'));
    assert_eq!((sb::FINAL_FIRST, sb::FINAL_LAST), (b'@', b'~'));
}

#[test]
fn independent_control_from_byte() {
    const EXPECTED: [u8; 3] = *b"cno";
    for b in 0u8..=255 {
        assert_eq!(
            IndependentControl::from_byte(b).is_some(),
            EXPECTED.contains(&b)
        );
    }
    assert_eq!(
        IndependentControl::from_byte(b'c'),
        Some(IndependentControl::Ris)
    );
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
    const EXPECTED: [u8; 4] = *b"78=>";
    for b in 0u8..=255 {
        assert_eq!(dec::EscFinal::from_byte(b).is_some(), EXPECTED.contains(&b));
    }
    assert_eq!(dec::EscFinal::from_byte(b'7'), Some(dec::EscFinal::Decsc));
    assert_eq!(dec::EscFinal::from_byte(b'8'), Some(dec::EscFinal::Decrc));
    assert_eq!(dec::EscFinal::from_byte(b'='), Some(dec::EscFinal::Deckpam));
    assert_eq!(dec::EscFinal::from_byte(b'>'), Some(dec::EscFinal::Deckpnm));
}

#[test]
fn round_trip() {
    for x in [
        C0::Bel,
        C0::Bs,
        C0::Ht,
        C0::Lf,
        C0::Vt,
        C0::Ff,
        C0::Cr,
        C0::So,
        C0::Si,
        C0::Esc,
    ] {
        assert_eq!(C0::from_byte(x.byte()), Some(x));
    }
    for x in [
        IndependentControl::Ris,
        IndependentControl::Ls2,
        IndependentControl::Ls3,
    ] {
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
    for x in [
        dec::EscFinal::Decsc,
        dec::EscFinal::Decrc,
        dec::EscFinal::Deckpam,
        dec::EscFinal::Deckpnm,
    ] {
        assert_eq!(dec::EscFinal::from_byte(x.byte()), Some(x));
    }
}

#[test]
fn ranges() {
    for x in [
        C0::Bel,
        C0::Bs,
        C0::Ht,
        C0::Lf,
        C0::Vt,
        C0::Ff,
        C0::Cr,
        C0::So,
        C0::Si,
        C0::Esc,
    ] {
        assert!((0x00..=0x1F).contains(&x.byte()));
    }
    // lib.rs の「置き場」の規則を守る。独立した制御機能は Fs、DEC の私用の制御機能は Fp に置く。
    for x in [
        IndependentControl::Ris,
        IndependentControl::Ls2,
        IndependentControl::Ls3,
    ] {
        assert!((0x60..=0x7E).contains(&x.byte()));
    }
    for x in [
        dec::EscFinal::Decsc,
        dec::EscFinal::Decrc,
        dec::EscFinal::Deckpam,
        dec::EscFinal::Deckpnm,
    ] {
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
