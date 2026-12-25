//! 複数の規格の値を組み合わせたときに、規格のバイト列になることを公開 API で確かめる。
use terminal_control_functions::charset::Charset94;
use terminal_control_functions::ecma35::GraphicSet;
use terminal_control_functions::ecma48::{CsiKey, IndependentControl, C0, C1};
use terminal_control_functions::{dec, ecma48, finalterm, xterm};

// ECMA-35 の使用枠と文字集合の終端バイトを取り違えると、別の文字集合が選ばれる。
#[test]
fn charset_sequences() {
    assert_eq!(
        &b"\x1b)0"[..],
        &[
            u8::from(C0::Esc),
            GraphicSet::G1.designator_94(),
            u8::from(Charset94::DecSpecialGraphics),
        ]
    );
    assert_eq!(
        &b"\x1b(0"[..],
        &[
            u8::from(C0::Esc),
            GraphicSet::G0.designator_94(),
            u8::from(Charset94::DecSpecialGraphics),
        ]
    );
    assert_eq!(
        &b"\x1b(B"[..],
        &[
            u8::from(C0::Esc),
            GraphicSet::G0.designator_94(),
            u8::from(Charset94::Ascii),
        ]
    );
    assert_eq!(
        &b"\x1b(A"[..],
        &[
            u8::from(C0::Esc),
            GraphicSet::G0.designator_94(),
            u8::from(Charset94::Uk),
        ]
    );
    assert_eq!(
        &b"\x1b*B"[..],
        &[
            u8::from(C0::Esc),
            GraphicSet::G2.designator_94(),
            u8::from(Charset94::Ascii),
        ]
    );
    assert_eq!(
        &b"\x1b+A"[..],
        &[
            u8::from(C0::Esc),
            GraphicSet::G3.designator_94(),
            u8::from(Charset94::Uk),
        ]
    );
    assert_eq!(
        &b"\x1bn"[..],
        &[u8::from(C0::Esc), u8::from(IndependentControl::Ls2)]
    );
    assert_eq!(
        &b"\x1bo"[..],
        &[u8::from(C0::Esc), u8::from(IndependentControl::Ls3)]
    );
    assert_eq!(
        &b"\x1b7"[..],
        &[u8::from(C0::Esc), u8::from(dec::EscFinal::Decsc)]
    );
    assert_eq!(
        &b"\x1b8"[..],
        &[u8::from(C0::Esc), u8::from(dec::EscFinal::Decrc)]
    );
    assert_eq!(&b"\x0e"[..], &[u8::from(C0::So)]);
    assert_eq!(&b"\x0f"[..], &[u8::from(C0::Si)]);
}

// ECMA-48、DEC、xterm の CSI で、私用の印と中間バイトがパラメーターの正しい側に並ぶことを確かめる。
#[test]
fn csi_sequences() {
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
        (dec::ControlSequence::Decstr.key(), b"", b"\x1b[!p"),
        (dec::ControlSequence::Decsed.key(), b"2", b"\x1b[?2J"),
        (dec::ControlSequence::Decsel.key(), b"1", b"\x1b[?1K"),
        (dec::ControlSequence::Decsca.key(), b"1", b"\x1b[1\"q"),
        (dec::ControlSequence::Decic.key(), b"2", b"\x1b[2'}"),
        (dec::ControlSequence::Decdc.key(), b"2", b"\x1b[2'~"),
        (ecma48::ControlSequence::Sl.key(), b"3", b"\x1b[3 @"),
        (ecma48::ControlSequence::Sr.key(), b"3", b"\x1b[3 A"),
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
    for &(key, params, expected) in cases {
        let mut bytes = vec![u8::from(C0::Esc), C1::Csi.esc_final()];
        bytes.extend(key.private_marker);
        bytes.extend_from_slice(params);
        bytes.extend(key.intermediate);
        bytes.push(key.final_byte);
        assert_eq!(bytes, expected);
    }
}

/// 終わりの書き方。
#[derive(Clone, Copy)]
enum End {
    Bel,
    /// 7 ビットの ST（`ESC \`）。
    St,
}

// xterm と FinalTerm の OSC 番号と本文を ECMA-48 の制御文字で囲み、BEL と ST の両方で検査する。
#[test]
fn osc_sequences() {
    use finalterm::PromptMark as M;
    use xterm::OperatingSystemCommand as X;
    let cases: &[(u32, &[u8], End, &[u8])] = &[
        (u32::from(X::WindowTitle), b"u", End::Bel, b"\x1b]2;u\x07"),
        (
            u32::from(X::IconName),
            b"icon",
            End::St,
            b"\x1b]1;icon\x1b\\",
        ),
        (
            u32::from(X::IconNameAndWindowTitle),
            b"title",
            End::Bel,
            b"\x1b]0;title\x07",
        ),
        (
            u32::from(X::ChangeColourNumber),
            b"1;?",
            End::Bel,
            b"\x1b]4;1;?\x07",
        ),
        (
            u32::from(X::ChangeColourNumber),
            b"1;?",
            End::St,
            b"\x1b]4;1;?\x1b\\",
        ),
        (
            u32::from(X::ChangeForegroundColour),
            b"?;?",
            End::Bel,
            b"\x1b]10;?;?\x07",
        ),
        (
            u32::from(X::ChangeBackgroundColour),
            b"?",
            End::St,
            b"\x1b]11;?\x1b\\",
        ),
        (
            u32::from(X::ChangeCursorColour),
            b"?",
            End::Bel,
            b"\x1b]12;?\x07",
        ),
        (
            u32::from(X::ResetColourNumber),
            b"1",
            End::Bel,
            b"\x1b]104;1\x07",
        ),
        (
            u32::from(X::ManipulateSelectionData),
            b"c;aGk=",
            End::Bel,
            b"\x1b]52;c;aGk=\x07",
        ),
        (
            u32::from(finalterm::OperatingSystemCommand::SemanticPrompt),
            &[u8::from(M::PromptStart)],
            End::Bel,
            b"\x1b]133;A\x07",
        ),
        (
            u32::from(finalterm::OperatingSystemCommand::SemanticPrompt),
            &[u8::from(M::CommandExecuted)],
            End::St,
            b"\x1b]133;C\x1b\\",
        ),
    ];
    for &(number, body, end, expected) in cases {
        let mut bytes = vec![u8::from(C0::Esc), C1::Osc.esc_final()];
        bytes.extend_from_slice(number.to_string().as_bytes());
        bytes.push(b';');
        bytes.extend_from_slice(body);
        match end {
            End::Bel => bytes.push(u8::from(C0::Bel)),
            End::St => bytes.extend([u8::from(C0::Esc), C1::St.esc_final()]),
        }
        assert_eq!(bytes, expected);
    }

    // 本文を省略した場合は区切りのセミコロンも省く。
    let mut bytes = vec![u8::from(C0::Esc), C1::Osc.esc_final()];
    bytes.extend_from_slice(u32::from(X::ResetForegroundColour).to_string().as_bytes());
    bytes.push(u8::from(C0::Bel));
    assert_eq!(bytes, b"\x1b]110\x07");
}
