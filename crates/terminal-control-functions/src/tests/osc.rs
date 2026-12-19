//! xterm とシェル連携の OSC（#168）の識別子と値を、型から独立して書いた固定の値と比べる。

use crate::ecma48::{C0, C1};
use crate::{ecma48, finalterm, kitty, rex, xterm};

/// 終わりの書き方。
#[derive(Clone, Copy)]
enum End {
    Bel,
    /// 7 ビットの ST（`ESC \`）。
    St,
}

/// 7 ビットの `ESC ] 番号 ; 本文 終わり` を組み立てる。番号は 10 進で書く。
fn osc(number: u32, body: &[u8], end: End, out: &mut [u8; 64]) -> usize {
    out[0] = C0::Esc.byte();
    out[1] = C1::Osc.esc_final();
    let mut n = 2;
    let mut digits = [0u8; 10];
    let mut d = 0;
    let mut v = number;
    loop {
        digits[d] = b'0' + (v % 10) as u8;
        d += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    while d > 0 {
        d -= 1;
        out[n] = digits[d];
        n += 1;
    }
    out[n] = b';';
    n += 1;
    for &b in body {
        out[n] = b;
        n += 1;
    }
    match end {
        End::Bel => {
            out[n] = C0::Bel.byte();
            n += 1;
        }
        End::St => {
            out[n] = C0::Esc.byte();
            out[n + 1] = C1::St.esc_final();
            n += 2;
        }
    }
    n
}

#[test]
fn fixed_sequences() {
    use finalterm::PromptMark as M;
    use xterm::OperatingSystemCommand as X;
    // 本体のテストが使う列。
    let cases: &[(u32, &[u8], End, &[u8])] = &[
        (X::WindowTitle.number(), b"u", End::Bel, b"\x1b]2;u\x07"),
        (X::IconName.number(), b"icon", End::St, b"\x1b]1;icon\x1b\\"),
        (
            X::IconNameAndWindowTitle.number(),
            b"title",
            End::Bel,
            b"\x1b]0;title\x07",
        ),
        (
            X::ChangeColourNumber.number(),
            b"1;?",
            End::Bel,
            b"\x1b]4;1;?\x07",
        ),
        (
            X::ChangeColourNumber.number(),
            b"1;?",
            End::St,
            b"\x1b]4;1;?\x1b\\",
        ),
        (
            X::ChangeForegroundColour.number(),
            b"?;?",
            End::Bel,
            b"\x1b]10;?;?\x07",
        ),
        (
            X::ChangeBackgroundColour.number(),
            b"?",
            End::St,
            b"\x1b]11;?\x1b\\",
        ),
        (
            X::ChangeCursorColour.number(),
            b"?",
            End::Bel,
            b"\x1b]12;?\x07",
        ),
        (
            X::ResetColourNumber.number(),
            b"1",
            End::Bel,
            b"\x1b]104;1\x07",
        ),
        (
            X::ManipulateSelectionData.number(),
            b"c;aGk=",
            End::Bel,
            b"\x1b]52;c;aGk=\x07",
        ),
        (
            finalterm::OperatingSystemCommand::SemanticPrompt.number(),
            &[M::PromptStart.byte()],
            End::Bel,
            b"\x1b]133;A\x07",
        ),
        (
            finalterm::OperatingSystemCommand::SemanticPrompt.number(),
            &[M::CommandExecuted.byte()],
            End::St,
            b"\x1b]133;C\x1b\\",
        ),
    ];
    for &(number, body, end, expected) in cases {
        let mut out = [0u8; 64];
        let n = osc(number, body, end, &mut out);
        assert_eq!(&out[..n], expected);
    }

    // 本文のない列（OSC 104・110・111・112 の引数なし）。
    assert_eq!(
        [
            C0::Esc.byte(),
            C1::Osc.esc_final(),
            b'1',
            b'1',
            b'0',
            C0::Bel.byte()
        ],
        *b"\x1b]110\x07"
    );
    assert_eq!(X::ResetForegroundColour.number(), 110);
    assert_eq!(X::ResetBackgroundColour.number(), 111);
    assert_eq!(X::ResetCursorColour.number(), 112);

    // 問い合わせの字と、OSC 52 の選択の字。
    assert_eq!(xterm::QUERY, 0x3F);
    assert_eq!(
        [xterm::Selection::Clipboard.byte(), b';', xterm::QUERY],
        *b"c;?"
    );
    assert_eq!(
        [xterm::Selection::CutBuffer0.byte(); 3],
        *b"000",
        "本体のテストの `52;0000000000;?` の選択の字"
    );

    // 8 ビットの OSC と ST。
    assert_eq!(C1::Osc.byte(), 0x9D);
    assert_eq!(C1::St.byte(), 0x9C);
    assert_eq!(C1::Osc.esc_final(), b']');
    assert_eq!(C1::St.esc_final(), b'\\');
}

/// 0〜65535 と `u32::MAX` で `from_number` が `Some` になる値を、リテラルの一覧と比べる。
fn scan_numbers(expected: &[u32], from_number: fn(u32) -> bool) {
    for n in 0..=65535u32 {
        assert_eq!(from_number(n), expected.contains(&n), "{n}");
    }
    assert!(!from_number(u32::MAX));
    for &n in expected {
        assert!(!from_number(n + 65536), "{n}");
        assert!(!from_number(n + 131072), "{n}");
        assert!(!from_number(u32::MAX - 65535 + n), "{n}");
    }
}

#[test]
fn osc_numbers_scan() {
    let xterm_numbers = [0, 1, 2, 4, 10, 11, 12, 52, 104, 110, 111, 112];
    let finalterm_numbers = [133];
    let kitty_numbers = [21, 22, 66, 72, 99, 5113, 5522, 30001, 30101];
    let rex_numbers = [7501];
    scan_numbers(&xterm_numbers, |n| {
        xterm::OperatingSystemCommand::from_number(n).is_some()
    });
    scan_numbers(&finalterm_numbers, |n| {
        finalterm::OperatingSystemCommand::from_number(n).is_some()
    });
    scan_numbers(&kitty_numbers, |n| {
        kitty::OperatingSystemCommand::from_number(n).is_some()
    });
    scan_numbers(&rex_numbers, |n| {
        rex::OperatingSystemCommand::from_number(n).is_some()
    });

    // 出典の違う型どうしで番号が重ならない。
    for n in 0..=65535u32 {
        let found = [
            xterm::OperatingSystemCommand::from_number(n).is_some(),
            finalterm::OperatingSystemCommand::from_number(n).is_some(),
            kitty::OperatingSystemCommand::from_number(n).is_some(),
            rex::OperatingSystemCommand::from_number(n).is_some(),
        ];
        assert!(found.iter().filter(|&&f| f).count() <= 1, "{n}");
    }

    // 往復。
    for n in xterm_numbers {
        let x = xterm::OperatingSystemCommand::from_number(n).unwrap();
        assert_eq!(x.number(), n);
    }
    for n in finalterm_numbers {
        let x = finalterm::OperatingSystemCommand::from_number(n).unwrap();
        assert_eq!(x.number(), n);
    }
    for n in kitty_numbers {
        let x = kitty::OperatingSystemCommand::from_number(n).unwrap();
        assert_eq!(x.number(), n);
    }
    for n in rex_numbers {
        let x = rex::OperatingSystemCommand::from_number(n).unwrap();
        assert_eq!(x.number(), n);
    }
}

#[test]
fn osc_bytes_scan() {
    for b in 0u8..=255 {
        assert_eq!(
            xterm::Selection::from_byte(b).is_some(),
            b"cpqs01234567".contains(&b),
            "{b:#04x}"
        );
        assert_eq!(
            finalterm::PromptMark::from_byte(b).is_some(),
            b"ABCD".contains(&b),
            "{b:#04x}"
        );
    }
    for &b in b"cpqs01234567" {
        assert_eq!(xterm::Selection::from_byte(b).unwrap().byte(), b);
    }
    for &b in b"ABCD" {
        assert_eq!(finalterm::PromptMark::from_byte(b).unwrap().byte(), b);
    }
}

#[test]
fn same_value_in_different_contexts() {
    // `A` は OSC 133 の印で、OSC 52 の選択の字ではない。
    assert_eq!(
        finalterm::PromptMark::from_byte(b'A'),
        Some(finalterm::PromptMark::PromptStart)
    );
    assert_eq!(xterm::Selection::from_byte(b'A'), None);
    // `4` は OSC 番号では色の番号の変更、SGR では下線、OSC 52 では cut buffer 4。
    assert_eq!(
        xterm::OperatingSystemCommand::from_number(4),
        Some(xterm::OperatingSystemCommand::ChangeColourNumber)
    );
    assert_eq!(
        ecma48::Sgr::from_param(4),
        Some(ecma48::Sgr::SinglyUnderlined)
    );
    assert_eq!(
        xterm::Selection::from_byte(b'4'),
        Some(xterm::Selection::CutBuffer4)
    );
    // `?` は問い合わせの字で、選択の字でも印でもない。
    assert_eq!(xterm::Selection::from_byte(xterm::QUERY), None);
    assert_eq!(finalterm::PromptMark::from_byte(xterm::QUERY), None);
    // 133 は xterm の番号ではない。
    assert_eq!(xterm::OperatingSystemCommand::from_number(133), None);
}
