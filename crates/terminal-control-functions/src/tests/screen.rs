//! 画面操作・属性・モード・問い合わせ（#167）の識別子と値を、型から独立して書いた固定の値と比べる。

use crate::ecma48::{Colour, CsiKey, IndependentControl, C0};
use crate::{contour, dec, ecma48, kitty, t416, xterm};

fn csi(key: CsiKey, params: &[u8], out: &mut [u8; 16]) -> usize {
    out[0] = C0::Esc.byte();
    out[1] = b'[';
    let mut n = 2;
    if let Some(marker) = key.private_marker {
        out[n] = marker;
        n += 1;
    }
    for &param in params {
        out[n] = param;
        n += 1;
    }
    if let Some(intermediate) = key.intermediate {
        out[n] = intermediate;
        n += 1;
    }
    out[n] = key.final_byte;
    n + 1
}

#[test]
fn fixed_sequences() {
    // パラメーターの文字列も固定して、私用の印・中間バイト・終端バイトの順を確かめる。
    let cases: &[(CsiKey, &[u8], &[u8])] = &[
        (dec::ControlSequence::Decset.key(), b"1049", b"\x1b[?1049h"),
        (ecma48::ControlSequence::Sm.key(), b"4", b"\x1b[4h"),
        (ecma48::ControlSequence::Rm.key(), b"20", b"\x1b[20l"),
        (ecma48::ControlSequence::Ed.key(), b"2", b"\x1b[2J"),
        (ecma48::ControlSequence::Ed.key(), b"3", b"\x1b[3J"),
        (ecma48::ControlSequence::Ed.key(), b"22", b"\x1b[22J"),
        (ecma48::ControlSequence::El.key(), b"", b"\x1b[K"),
        (ecma48::ControlSequence::Tbc.key(), b"3", b"\x1b[3g"),
        (ecma48::ControlSequence::Dsr.key(), b"5", b"\x1b[5n"),
        (ecma48::ControlSequence::Dsr.key(), b"6", b"\x1b[6n"),
        (dec::ControlSequence::PrivateDsr.key(), b"6", b"\x1b[?6n"),
        (ecma48::ControlSequence::Dsr.key(), b"0", b"\x1b[0n"),
        (ecma48::ControlSequence::Da.key(), b"", b"\x1b[c"),
        (dec::ControlSequence::SecondaryDa.key(), b"", b"\x1b[>c"),
        (
            dec::ControlSequence::PrimaryDaReport.key(),
            b"1;2",
            b"\x1b[?1;2c",
        ),
        (ecma48::ControlSequence::Cpr.key(), b"3;5", b"\x1b[3;5R"),
        (dec::ControlSequence::Decxcpr.key(), b"3;5", b"\x1b[?3;5R"),
        (
            dec::ControlSequence::DecrqmPrivate.key(),
            b"1",
            b"\x1b[?1$p",
        ),
        (dec::ControlSequence::DecrqmAnsi.key(), b"4", b"\x1b[4$p"),
        (
            dec::ControlSequence::DecrpmPrivate.key(),
            b"1;2",
            b"\x1b[?1;2$y",
        ),
        (
            dec::ControlSequence::DecrpmAnsi.key(),
            b"4;1",
            b"\x1b[4;1$y",
        ),
        (dec::ControlSequence::Decscusr.key(), b"5", b"\x1b[5 q"),
        (
            dec::ControlSequence::Deccara.key(),
            b"1;1;2;2;1",
            b"\x1b[1;1;2;2;1$r",
        ),
        (
            dec::ControlSequence::Decrara.key(),
            b"1;1;2;2;7",
            b"\x1b[1;1;2;2;7$t",
        ),
        (dec::ControlSequence::Decsace.key(), b"2", b"\x1b[2*x"),
        (dec::ControlSequence::Decstbm.key(), b"1;24", b"\x1b[1;24r"),
        (xterm::ControlSequence::Xtsave.key(), b"1", b"\x1b[?1s"),
        (xterm::ControlSequence::Xtrestore.key(), b"1", b"\x1b[?1r"),
        (xterm::ControlSequence::Scosc.key(), b"", b"\x1b[s"),
        (xterm::ControlSequence::Scorc.key(), b"", b"\x1b[u"),
        (xterm::ControlSequence::Xtpushcolors.key(), b"", b"\x1b[#P"),
        (xterm::ControlSequence::Xtpopcolors.key(), b"", b"\x1b[#Q"),
        (
            xterm::ControlSequence::Xtreportcolors.key(),
            b"",
            b"\x1b[#R",
        ),
        (
            ecma48::ControlSequence::Sgr.key(),
            b"38:2:1:2:3",
            b"\x1b[38:2:1:2:3m",
        ),
        (ecma48::ControlSequence::Cuu.key(), b"3", b"\x1b[3A"),
        (ecma48::ControlSequence::Cup.key(), b"3;4", b"\x1b[3;4H"),
        (ecma48::ControlSequence::Rep.key(), b"5", b"\x1b[5b"),
        (ecma48::ControlSequence::Ech.key(), b"3", b"\x1b[3X"),
    ];
    let mut buf = [0; 16];
    for &(key, params, expected) in cases {
        let n = csi(key, params, &mut buf);
        assert_eq!(&buf[..n], expected);
    }
    assert_eq!(
        xterm::PrivateMode::from_number(1049),
        Some(xterm::PrivateMode::AlternateScreenSaveCursor)
    );
    assert_eq!(ecma48::Mode::from_number(4), Some(ecma48::Mode::Irm));
    assert_eq!(dec::Mode::from_number(20), Some(dec::Mode::Lnm));
    assert_eq!(
        ecma48::EraseInPage::from_number(2),
        Some(ecma48::EraseInPage::All)
    );
    assert_eq!(
        xterm::EraseInPage::from_number(3),
        Some(xterm::EraseInPage::SavedLines)
    );
    assert_eq!(
        kitty::EraseInPage::from_number(22),
        Some(kitty::EraseInPage::ScrollbackThenAll)
    );
    assert_eq!(
        ecma48::Sgr::from_param(38),
        Some(ecma48::Sgr::ForegroundT416)
    );
    assert_eq!(
        t416::ColourSpecification::from_number(2),
        Some(t416::ColourSpecification::Direct)
    );
    assert_eq!(
        xterm::CursorStyle::from_number(5),
        Some(xterm::CursorStyle::BlinkingBar)
    );

    assert_eq!(b"\x1bD", &[C0::Esc.byte(), dec::C1::Ind.esc_final()]);
    assert_eq!(b"\x1bE", &[C0::Esc.byte(), ecma48::C1::Nel.esc_final()]);
    assert_eq!(b"\x1bH", &[C0::Esc.byte(), ecma48::C1::Hts.esc_final()]);
    assert_eq!(b"\x1bM", &[C0::Esc.byte(), ecma48::C1::Ri.esc_final()]);
    assert_eq!(b"\x1bc", &[C0::Esc.byte(), IndependentControl::Ris.byte()]);
    assert_eq!(b"\x1b=", &[C0::Esc.byte(), dec::EscFinal::Deckpam.byte()]);
    assert_eq!(b"\x1b>", &[C0::Esc.byte(), dec::EscFinal::Deckpnm.byte()]);
    assert_eq!(
        b"\x1b#8",
        &[
            C0::Esc.byte(),
            dec::HashFinal::INTERMEDIATE,
            dec::HashFinal::Decaln.byte(),
        ]
    );
    assert_eq!(ecma48::C1::Nel.byte(), 0x85);
    assert_eq!(ecma48::C1::Hts.byte(), 0x88);
    assert_eq!(ecma48::C1::Ri.byte(), 0x8D);
    assert_eq!(dec::C1::Ind.byte(), 0x84);
    assert_eq!(
        [
            C0::Bel.byte(),
            C0::Bs.byte(),
            C0::Ht.byte(),
            C0::Lf.byte(),
            C0::Vt.byte(),
            C0::Ff.byte(),
            C0::Cr.byte(),
        ],
        [0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D]
    );
}

#[test]
fn csi_keys_scan() {
    const ECMA48: [(Option<u8>, Option<u8>, u8); 32] = [
        (None, None, b'@'),
        (None, None, b'A'),
        (None, None, b'B'),
        (None, None, b'C'),
        (None, None, b'D'),
        (None, None, b'E'),
        (None, None, b'F'),
        (None, None, b'G'),
        (None, None, b'H'),
        (None, None, b'I'),
        (None, None, b'J'),
        (None, None, b'K'),
        (None, None, b'L'),
        (None, None, b'M'),
        (None, None, b'P'),
        (None, None, b'R'),
        (None, None, b'S'),
        (None, None, b'T'),
        (None, None, b'X'),
        (None, None, b'Z'),
        (None, None, b'`'),
        (None, None, b'a'),
        (None, None, b'b'),
        (None, None, b'c'),
        (None, None, b'd'),
        (None, None, b'e'),
        (None, None, b'f'),
        (None, None, b'g'),
        (None, None, b'h'),
        (None, None, b'l'),
        (None, None, b'm'),
        (None, None, b'n'),
    ];
    const DEC: [(Option<u8>, Option<u8>, u8); 15] = [
        (None, None, b'r'),
        (Some(b'?'), None, b'h'),
        (Some(b'?'), None, b'l'),
        (None, Some(b'$'), b'p'),
        (Some(b'?'), Some(b'$'), b'p'),
        (None, Some(b'$'), b'y'),
        (Some(b'?'), Some(b'$'), b'y'),
        (None, Some(b' '), b'q'),
        (None, Some(b'$'), b'r'),
        (None, Some(b'$'), b't'),
        (None, Some(b'*'), b'x'),
        (Some(b'>'), None, b'c'),
        (Some(b'?'), None, b'c'),
        (Some(b'?'), None, b'n'),
        (Some(b'?'), None, b'R'),
    ];
    const XTERM: [(Option<u8>, Option<u8>, u8); 7] = [
        (None, None, b's'),
        (None, None, b'u'),
        (Some(b'?'), None, b's'),
        (Some(b'?'), None, b'r'),
        (None, Some(b'#'), b'P'),
        (None, Some(b'#'), b'Q'),
        (None, Some(b'#'), b'R'),
    ];
    const KITTY: [(Option<u8>, Option<u8>, u8); 6] = [
        (Some(b'>'), Some(b' '), b'q'),
        (None, Some(b'+'), b'T'),
        (Some(b'>'), None, b'u'),
        (Some(b'<'), None, b'u'),
        (Some(b'='), None, b'u'),
        (Some(b'?'), None, b'u'),
    ];
    let mut counts = [0usize; 4];
    for marker in [None, Some(b'<'), Some(b'='), Some(b'>'), Some(b'?')] {
        // 中間バイト無しと、0x20〜0x2F の 16 個。
        for i in 0u8..=16 {
            let intermediate = i.checked_sub(1).map(|d| 0x20 + d);
            for final_byte in 0x40..=0x7E {
                let key = CsiKey::new(marker, intermediate, final_byte);
                let tuple = (marker, intermediate, final_byte);
                let found = [
                    ecma48::ControlSequence::from_key(key).is_some(),
                    dec::ControlSequence::from_key(key).is_some(),
                    xterm::ControlSequence::from_key(key).is_some(),
                    kitty::ControlSequence::from_key(key).is_some(),
                ];
                assert!(found.iter().filter(|&&f| f).count() <= 1);
                assert_eq!(found[0], ECMA48.contains(&tuple));
                assert_eq!(found[1], DEC.contains(&tuple));
                assert_eq!(found[2], XTERM.contains(&tuple));
                assert_eq!(found[3], KITTY.contains(&tuple));
                for i in 0..4 {
                    counts[i] += found[i] as usize;
                }
            }
        }
    }
    assert_eq!(counts[0], ECMA48.len());
    assert_eq!(counts[1], DEC.len());
    assert_eq!(counts[2], XTERM.len());
    assert_eq!(counts[3], KITTY.len());
}

fn check_key_ranges(key: CsiKey) {
    assert!((0x40..=0x7E).contains(&key.final_byte));
    if let Some(intermediate) = key.intermediate {
        assert!((0x20..=0x2F).contains(&intermediate));
    }
    if let Some(marker) = key.private_marker {
        assert!((0x3C..=0x3F).contains(&marker));
    }
}

#[test]
fn csi_key_round_trip() {
    for x in [
        ecma48::ControlSequence::Ich,
        ecma48::ControlSequence::Cuu,
        ecma48::ControlSequence::Cud,
        ecma48::ControlSequence::Cuf,
        ecma48::ControlSequence::Cub,
        ecma48::ControlSequence::Cnl,
        ecma48::ControlSequence::Cpl,
        ecma48::ControlSequence::Cha,
        ecma48::ControlSequence::Cup,
        ecma48::ControlSequence::Cht,
        ecma48::ControlSequence::Ed,
        ecma48::ControlSequence::El,
        ecma48::ControlSequence::Il,
        ecma48::ControlSequence::Dl,
        ecma48::ControlSequence::Dch,
        ecma48::ControlSequence::Cpr,
        ecma48::ControlSequence::Su,
        ecma48::ControlSequence::Sd,
        ecma48::ControlSequence::Ech,
        ecma48::ControlSequence::Cbt,
        ecma48::ControlSequence::Hpa,
        ecma48::ControlSequence::Hpr,
        ecma48::ControlSequence::Rep,
        ecma48::ControlSequence::Da,
        ecma48::ControlSequence::Vpa,
        ecma48::ControlSequence::Vpr,
        ecma48::ControlSequence::Hvp,
        ecma48::ControlSequence::Tbc,
        ecma48::ControlSequence::Sm,
        ecma48::ControlSequence::Rm,
        ecma48::ControlSequence::Sgr,
        ecma48::ControlSequence::Dsr,
    ] {
        let key = x.key();
        assert_eq!(ecma48::ControlSequence::from_key(key), Some(x));
        check_key_ranges(key);
        assert_eq!(key.private_marker, None);
        assert_eq!(key.intermediate, None);
        assert!((0x40..=0x6F).contains(&key.final_byte));
    }
    for x in [
        dec::ControlSequence::Decstbm,
        dec::ControlSequence::Decset,
        dec::ControlSequence::Decrst,
        dec::ControlSequence::DecrqmAnsi,
        dec::ControlSequence::DecrqmPrivate,
        dec::ControlSequence::DecrpmAnsi,
        dec::ControlSequence::DecrpmPrivate,
        dec::ControlSequence::Decscusr,
        dec::ControlSequence::Deccara,
        dec::ControlSequence::Decrara,
        dec::ControlSequence::Decsace,
        dec::ControlSequence::SecondaryDa,
        dec::ControlSequence::PrimaryDaReport,
        dec::ControlSequence::PrivateDsr,
        dec::ControlSequence::Decxcpr,
    ] {
        assert_eq!(dec::ControlSequence::from_key(x.key()), Some(x));
        check_key_ranges(x.key());
    }
    for x in [
        xterm::ControlSequence::Scosc,
        xterm::ControlSequence::Scorc,
        xterm::ControlSequence::Xtsave,
        xterm::ControlSequence::Xtrestore,
        xterm::ControlSequence::Xtpushcolors,
        xterm::ControlSequence::Xtpopcolors,
        xterm::ControlSequence::Xtreportcolors,
    ] {
        assert_eq!(xterm::ControlSequence::from_key(x.key()), Some(x));
        check_key_ranges(x.key());
    }
    for x in [
        kitty::ControlSequence::MultipleCursors,
        kitty::ControlSequence::Unscroll,
        kitty::ControlSequence::PushKeyboardFlags,
        kitty::ControlSequence::PopKeyboardFlags,
        kitty::ControlSequence::SetKeyboardFlags,
        kitty::ControlSequence::QueryKeyboardFlags,
    ] {
        assert_eq!(kitty::ControlSequence::from_key(x.key()), Some(x));
        check_key_ranges(x.key());
    }
}

#[test]
fn kitty_key_report() {
    // キーの報告は `CSI … u`。SCORC とキーが重なるので、重なりの検査の対象にしない。
    let key = kitty::Report::Key.key();
    assert_eq!(key, CsiKey::new(None, None, b'u'));
    assert_eq!(
        xterm::ControlSequence::from_key(key),
        Some(xterm::ControlSequence::Scorc)
    );
    assert_eq!(kitty::ControlSequence::from_key(key), None);
    check_key_ranges(key);
}

pub(super) fn check(from: fn(u32) -> bool, expected: &[u32]) {
    for n in 0..=65535 {
        assert_eq!(from(n), expected.contains(&n));
    }
    assert!(!from(u32::MAX));
    // 下位の値が一致しても、上位のビットを切り捨てて受け取らない。
    for &e in expected {
        assert!(!from(e + 65536));
        assert!(!from(e + 131072));
        assert!(!from(u32::MAX - 65535 + e));
    }
}

#[test]
fn parameter_scans() {
    check(|n| ecma48::Mode::from_number(n).is_some(), &[4]);
    check(|n| dec::Mode::from_number(n).is_some(), &[20]);
    check(
        |n| dec::PrivateMode::from_number(n).is_some(),
        &[1, 6, 7, 25, 66],
    );
    check(
        |n| xterm::PrivateMode::from_number(n).is_some(),
        &[
            9, 12, 45, 47, 1000, 1002, 1003, 1004, 1005, 1006, 1015, 1016, 1047, 1048, 1049, 2004,
        ],
    );
    check(|n| contour::PrivateMode::from_number(n).is_some(), &[2026]);
    check(|n| kitty::PrivateMode::from_number(n).is_some(), &[5522]);
    check(
        |n| ecma48::Sgr::from_param(n).is_some(),
        &[
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 21, 22, 23, 24, 25, 27, 28, 29, 30, 31, 32, 33, 34, 35,
            36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49,
        ],
    );
    check(
        |n| xterm::Sgr::from_param(n).is_some(),
        &[
            90, 91, 92, 93, 94, 95, 96, 97, 100, 101, 102, 103, 104, 105, 106, 107,
        ],
    );
    check(|n| kitty::Sgr::from_param(n).is_some(), &[58, 59, 221, 222]);
    check(
        |n| kitty::UnderlineStyle::from_number(n).is_some(),
        &[0, 1, 2, 3, 4, 5],
    );
    check(
        |n| t416::ColourSpecification::from_number(n).is_some(),
        &[2, 5],
    );
    check(
        |n| ecma48::EraseInPage::from_number(n).is_some(),
        &[0, 1, 2],
    );
    check(|n| xterm::EraseInPage::from_number(n).is_some(), &[3]);
    check(|n| kitty::EraseInPage::from_number(n).is_some(), &[22]);
    check(
        |n| ecma48::EraseInLine::from_number(n).is_some(),
        &[0, 1, 2],
    );
    check(
        |n| ecma48::TabulationClear::from_number(n).is_some(),
        &[0, 3],
    );
    check(
        |n| ecma48::DeviceStatus::from_number(n).is_some(),
        &[0, 5, 6],
    );
    check(|n| dec::PrivateDeviceStatus::from_number(n).is_some(), &[6]);
    check(
        |n| dec::ModeStatus::from_number(n).is_some(),
        &[0, 1, 2, 3, 4],
    );
    check(
        |n| dec::CursorStyle::from_number(n).is_some(),
        &[0, 1, 2, 3, 4],
    );
    check(|n| xterm::CursorStyle::from_number(n).is_some(), &[5, 6]);
    check(
        |n| dec::AttributeChangeExtent::from_number(n).is_some(),
        &[0, 1, 2],
    );
}

#[test]
fn no_overlap_within_namespace() {
    for n in 0..=65535 {
        assert!(
            ecma48::Mode::from_number(n).is_some() as u8
                + dec::Mode::from_number(n).is_some() as u8
                <= 1
        );
        assert!(
            dec::PrivateMode::from_number(n).is_some() as u8
                + xterm::PrivateMode::from_number(n).is_some() as u8
                + contour::PrivateMode::from_number(n).is_some() as u8
                + kitty::PrivateMode::from_number(n).is_some() as u8
                <= 1
        );
        assert!(
            ecma48::Sgr::from_param(n).is_some() as u8
                + xterm::Sgr::from_param(n).is_some() as u8
                + kitty::Sgr::from_param(n).is_some() as u8
                <= 1
        );
        assert!(
            ecma48::EraseInPage::from_number(n).is_some() as u8
                + xterm::EraseInPage::from_number(n).is_some() as u8
                + kitty::EraseInPage::from_number(n).is_some() as u8
                <= 1
        );
        assert!(
            dec::CursorStyle::from_number(n).is_some() as u8
                + xterm::CursorStyle::from_number(n).is_some() as u8
                <= 1
        );
    }
}

#[test]
fn param_round_trip() {
    {
        let x = ecma48::Mode::Irm;
        assert_eq!(ecma48::Mode::from_number(x.number()), Some(x));
    }
    {
        let x = dec::Mode::Lnm;
        assert_eq!(dec::Mode::from_number(x.number()), Some(x));
    }
    for x in [
        dec::PrivateMode::Decckm,
        dec::PrivateMode::Decom,
        dec::PrivateMode::Decawm,
        dec::PrivateMode::Dectcem,
        dec::PrivateMode::Decnkm,
    ] {
        assert_eq!(dec::PrivateMode::from_number(x.number()), Some(x));
    }
    for x in [
        xterm::PrivateMode::X10Mouse,
        xterm::PrivateMode::BlinkingCursor,
        xterm::PrivateMode::ReverseWraparound,
        xterm::PrivateMode::AlternateScreen,
        xterm::PrivateMode::NormalMouse,
        xterm::PrivateMode::ButtonEventMouse,
        xterm::PrivateMode::AnyEventMouse,
        xterm::PrivateMode::FocusEvent,
        xterm::PrivateMode::Utf8Mouse,
        xterm::PrivateMode::SgrMouse,
        xterm::PrivateMode::UrxvtMouse,
        xterm::PrivateMode::SgrPixelsMouse,
        xterm::PrivateMode::AlternateScreenClear,
        xterm::PrivateMode::SaveCursor,
        xterm::PrivateMode::AlternateScreenSaveCursor,
        xterm::PrivateMode::BracketedPaste,
    ] {
        assert_eq!(xterm::PrivateMode::from_number(x.number()), Some(x));
    }
    {
        let x = contour::PrivateMode::SynchronizedOutput;
        assert_eq!(contour::PrivateMode::from_number(x.number()), Some(x));
    }
    {
        let x = kitty::PrivateMode::ClipboardPasteEvents;
        assert_eq!(kitty::PrivateMode::from_number(x.number()), Some(x));
    }

    for x in [
        ecma48::Sgr::Default,
        ecma48::Sgr::Bold,
        ecma48::Sgr::Faint,
        ecma48::Sgr::Italicized,
        ecma48::Sgr::SinglyUnderlined,
        ecma48::Sgr::SlowlyBlinking,
        ecma48::Sgr::RapidlyBlinking,
        ecma48::Sgr::NegativeImage,
        ecma48::Sgr::Concealed,
        ecma48::Sgr::CrossedOut,
        ecma48::Sgr::DoublyUnderlined,
        ecma48::Sgr::NormalIntensity,
        ecma48::Sgr::NotItalicized,
        ecma48::Sgr::NotUnderlined,
        ecma48::Sgr::Steady,
        ecma48::Sgr::PositiveImage,
        ecma48::Sgr::Revealed,
        ecma48::Sgr::NotCrossedOut,
        ecma48::Sgr::ForegroundT416,
        ecma48::Sgr::DefaultForeground,
        ecma48::Sgr::BackgroundT416,
        ecma48::Sgr::DefaultBackground,
    ] {
        assert_eq!(ecma48::Sgr::from_param(x.param()), Some(x));
    }
    // 色を持つ属性は、8 色全てを両方の出典と前景・背景で往復する。
    for colour in [
        Colour::Black,
        Colour::Red,
        Colour::Green,
        Colour::Yellow,
        Colour::Blue,
        Colour::Magenta,
        Colour::Cyan,
        Colour::White,
    ] {
        assert_eq!(Colour::from_index(colour.index()), Some(colour));
        for x in [
            ecma48::Sgr::Foreground(colour),
            ecma48::Sgr::Background(colour),
        ] {
            assert_eq!(ecma48::Sgr::from_param(x.param()), Some(x));
        }
        for x in [
            xterm::Sgr::BrightForeground(colour),
            xterm::Sgr::BrightBackground(colour),
        ] {
            assert_eq!(xterm::Sgr::from_param(x.param()), Some(x));
        }
    }
    for x in [
        kitty::Sgr::UnderlineColour,
        kitty::Sgr::DefaultUnderlineColour,
        kitty::Sgr::NotBold,
        kitty::Sgr::NotFaint,
    ] {
        assert_eq!(kitty::Sgr::from_param(x.param()), Some(x));
    }
    for x in [
        kitty::UnderlineStyle::None,
        kitty::UnderlineStyle::Straight,
        kitty::UnderlineStyle::Double,
        kitty::UnderlineStyle::Curly,
        kitty::UnderlineStyle::Dotted,
        kitty::UnderlineStyle::Dashed,
    ] {
        assert_eq!(kitty::UnderlineStyle::from_number(x.number()), Some(x));
    }
    for x in [
        t416::ColourSpecification::Direct,
        t416::ColourSpecification::Indexed,
    ] {
        assert_eq!(t416::ColourSpecification::from_number(x.number()), Some(x));
    }

    for x in [
        ecma48::EraseInPage::ToEnd,
        ecma48::EraseInPage::FromStart,
        ecma48::EraseInPage::All,
    ] {
        assert_eq!(ecma48::EraseInPage::from_number(x.number()), Some(x));
    }
    {
        let x = xterm::EraseInPage::SavedLines;
        assert_eq!(xterm::EraseInPage::from_number(x.number()), Some(x));
    }
    {
        let x = kitty::EraseInPage::ScrollbackThenAll;
        assert_eq!(kitty::EraseInPage::from_number(x.number()), Some(x));
    }
    for x in [
        ecma48::EraseInLine::ToEnd,
        ecma48::EraseInLine::FromStart,
        ecma48::EraseInLine::All,
    ] {
        assert_eq!(ecma48::EraseInLine::from_number(x.number()), Some(x));
    }
    for x in [
        ecma48::TabulationClear::CharacterAtActivePosition,
        ecma48::TabulationClear::AllCharacter,
    ] {
        assert_eq!(ecma48::TabulationClear::from_number(x.number()), Some(x));
    }
    for x in [
        ecma48::DeviceStatus::Ready,
        ecma48::DeviceStatus::StatusRequest,
        ecma48::DeviceStatus::PositionRequest,
    ] {
        assert_eq!(ecma48::DeviceStatus::from_number(x.number()), Some(x));
    }
    {
        let x = dec::PrivateDeviceStatus::ExtendedPositionRequest;
        assert_eq!(dec::PrivateDeviceStatus::from_number(x.number()), Some(x));
    }
    for x in [
        dec::ModeStatus::NotRecognized,
        dec::ModeStatus::Set,
        dec::ModeStatus::Reset,
        dec::ModeStatus::PermanentlySet,
        dec::ModeStatus::PermanentlyReset,
    ] {
        assert_eq!(dec::ModeStatus::from_number(x.number()), Some(x));
    }
    for x in [
        dec::CursorStyle::Default,
        dec::CursorStyle::BlinkingBlock,
        dec::CursorStyle::SteadyBlock,
        dec::CursorStyle::BlinkingUnderline,
        dec::CursorStyle::SteadyUnderline,
    ] {
        assert_eq!(dec::CursorStyle::from_number(x.number()), Some(x));
    }
    for x in [
        xterm::CursorStyle::BlinkingBar,
        xterm::CursorStyle::SteadyBar,
    ] {
        assert_eq!(xterm::CursorStyle::from_number(x.number()), Some(x));
    }
    for x in [
        dec::AttributeChangeExtent::Default,
        dec::AttributeChangeExtent::Stream,
        dec::AttributeChangeExtent::Rectangle,
    ] {
        assert_eq!(dec::AttributeChangeExtent::from_number(x.number()), Some(x));
    }
}

#[test]
fn sgr_colours() {
    assert_eq!(
        ecma48::Sgr::from_param(31),
        Some(ecma48::Sgr::Foreground(Colour::Red))
    );
    assert_eq!(
        ecma48::Sgr::from_param(47),
        Some(ecma48::Sgr::Background(Colour::White))
    );
    assert_eq!(
        xterm::Sgr::from_param(90),
        Some(xterm::Sgr::BrightForeground(Colour::Black))
    );
    assert_eq!(
        xterm::Sgr::from_param(107),
        Some(xterm::Sgr::BrightBackground(Colour::White))
    );
    assert_eq!(Colour::from_index(8), None);
    for i in 0..8u8 {
        assert_eq!(Colour::from_index(i).unwrap().index(), i);
    }
}

#[test]
fn c1_scan() {
    for b in 0u8..=255 {
        assert_eq!(
            ecma48::C1::from_byte(b).is_some(),
            [0x85, 0x88, 0x8D, 0x90, 0x98, 0x9B, 0x9C, 0x9D, 0x9E, 0x9F].contains(&b)
        );
        assert_eq!(dec::C1::from_byte(b).is_some(), b == 0x84);
        assert_eq!(
            ecma48::C1::from_esc_final(b).is_some(),
            b"EHMP[X\\]^_".contains(&b)
        );
        assert_eq!(dec::C1::from_esc_final(b).is_some(), b == b'D');
        assert_eq!(dec::HashFinal::from_byte(b).is_some(), b == b'8');
    }
    for x in [
        ecma48::C1::Nel,
        ecma48::C1::Hts,
        ecma48::C1::Ri,
        ecma48::C1::St,
        ecma48::C1::Osc,
        ecma48::C1::Dcs,
        ecma48::C1::Sos,
        ecma48::C1::Csi,
        ecma48::C1::Pm,
        ecma48::C1::Apc,
    ] {
        assert!((0x40..=0x5F).contains(&x.esc_final()));
        assert_eq!(ecma48::C1::from_esc_final(x.esc_final()), Some(x));
        assert_eq!(ecma48::C1::from_byte(x.byte()), Some(x));
    }
    {
        let x = dec::C1::Ind;
        assert!((0x40..=0x5F).contains(&x.esc_final()));
        assert_eq!(dec::C1::from_esc_final(x.esc_final()), Some(x));
        assert_eq!(dec::C1::from_byte(x.byte()), Some(x));
    }
    assert_eq!(
        dec::HashFinal::from_byte(dec::HashFinal::Decaln.byte()),
        Some(dec::HashFinal::Decaln)
    );
}

#[test]
fn context_distinguishes_same_value() {
    assert_eq!(ecma48::Mode::from_number(4), Some(ecma48::Mode::Irm));
    assert_eq!(
        ecma48::Sgr::from_param(4),
        Some(ecma48::Sgr::SinglyUnderlined)
    );
    assert_eq!(dec::PrivateMode::from_number(4), None);
    assert_eq!(xterm::PrivateMode::from_number(4), None);

    assert_eq!(
        dec::PrivateMode::from_number(6),
        Some(dec::PrivateMode::Decom)
    );
    assert_eq!(
        ecma48::DeviceStatus::from_number(6),
        Some(ecma48::DeviceStatus::PositionRequest)
    );
    assert_eq!(
        ecma48::Sgr::from_param(6),
        Some(ecma48::Sgr::RapidlyBlinking)
    );
    assert_eq!(
        dec::PrivateDeviceStatus::from_number(6),
        Some(dec::PrivateDeviceStatus::ExtendedPositionRequest)
    );

    assert_eq!(
        xterm::PrivateMode::from_number(47),
        Some(xterm::PrivateMode::AlternateScreen)
    );
    assert_eq!(
        ecma48::Sgr::from_param(47),
        Some(ecma48::Sgr::Background(Colour::White))
    );

    // 同じ終端でも、私用の印と中間バイトによって機能が変わる。
    assert_eq!(
        dec::ControlSequence::from_key(CsiKey::new(None, None, b'r')),
        Some(dec::ControlSequence::Decstbm)
    );
    assert_eq!(
        dec::ControlSequence::from_key(CsiKey::new(None, Some(b'$'), b'r')),
        Some(dec::ControlSequence::Deccara)
    );
    assert_eq!(
        xterm::ControlSequence::from_key(CsiKey::new(Some(b'?'), None, b'r')),
        Some(xterm::ControlSequence::Xtrestore)
    );
    assert_eq!(
        xterm::ControlSequence::from_key(CsiKey::new(None, None, b's')),
        Some(xterm::ControlSequence::Scosc)
    );
    assert_eq!(
        xterm::ControlSequence::from_key(CsiKey::new(Some(b'?'), None, b's')),
        Some(xterm::ControlSequence::Xtsave)
    );
    assert_eq!(dec::HashFinal::INTERMEDIATE, b'#');
    assert_eq!(
        xterm::ControlSequence::Xtpushcolors.key().intermediate,
        Some(b'#')
    );

    // CSI の終端と ESC Fe の終端は、同じバイトでも別の型で引く。
    assert_eq!(
        ecma48::ControlSequence::from_key(CsiKey::new(None, None, 0x44)),
        Some(ecma48::ControlSequence::Cub)
    );
    assert_eq!(dec::C1::from_esc_final(0x44), Some(dec::C1::Ind));
}
