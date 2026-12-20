//! 同じ名前空間の重複と、別の文脈で許される値の重なりを公開 API で検査する。
use terminal_control_functions::charset::Charset94;
use terminal_control_functions::ecma35::GraphicSet;
use terminal_control_functions::ecma48::{Colour, CsiKey, IndependentControl, C0};
use terminal_control_functions::{contour, dec, ecma48, finalterm, kitty, rex, xterm};

// 制御命令と問い合わせの返答は、私用の印・中間バイト・終端バイトの組で一意に決まる。
// キーが重なってもよい入力報告はここでは数えない。
#[test]
fn csi_keys_do_not_overlap() {
    for marker in [None, Some(b'<'), Some(b'='), Some(b'>'), Some(b'?')] {
        // 中間バイト無しと、0x20〜0x2F の 16 個。
        for i in 0u8..=16 {
            let intermediate = i.checked_sub(1).map(|d| 0x20 + d);
            for final_byte in 0x40..=0x7E {
                let key = CsiKey::new(marker, intermediate, final_byte);
                let found = [
                    ecma48::ControlSequence::from_key(key).is_some(),
                    dec::ControlSequence::from_key(key).is_some(),
                    xterm::ControlSequence::from_key(key).is_some(),
                    kitty::ControlSequence::from_key(key).is_some(),
                ];
                assert!(found.iter().filter(|&&f| f).count() <= 1, "{key:?}");
            }
        }
    }
}

// 受信する命令と送信する入力報告を同じ名前空間に入れると、CSI u と CSI M が衝突する。
#[test]
fn input_reports_share_keys_with_commands() {
    let key = kitty::Report::Key.key();
    assert_eq!(key, CsiKey::new(None, None, b'u'));
    assert_eq!(
        xterm::ControlSequence::from_key(key),
        Some(xterm::ControlSequence::Scorc)
    );
    assert_eq!(kitty::ControlSequence::from_key(key), None);
    assert_eq!(
        ecma48::ControlSequence::from_key(xterm::Report::Mouse.key()),
        Some(ecma48::ControlSequence::Dl)
    );
}

// kitty のウィンドウ退出を示すビットは xterm の拡張ボタン番号にも使われる。
#[test]
fn mouse_leave_shares_extended_button_bit() {
    assert_eq!(kitty::MOUSE_LEAVE, u32::from(xterm::MouseButton::Button8));
    // ボタンを押さずに窓から出たときは、移動と退出のビットを両方立てる。
    assert_eq!(
        kitty::MOUSE_LEAVE | xterm::MOUSE_MOTION | u32::from(xterm::MouseButton::Release),
        163
    );
}

// 同じ機能で別の規格が同じパラメーターを受け付けると、命令の解釈が処理順に依存する。
#[test]
fn no_overlap_within_namespace() {
    for n in 0..=65535 {
        assert!(
            ecma48::Mode::try_from(n).is_ok() as u8 + dec::Mode::try_from(n).is_ok() as u8 <= 1
        );
        assert!(
            dec::PrivateMode::try_from(n).is_ok() as u8
                + xterm::PrivateMode::try_from(n).is_ok() as u8
                + contour::PrivateMode::try_from(n).is_ok() as u8
                + kitty::PrivateMode::try_from(n).is_ok() as u8
                <= 1
        );
        assert!(
            ecma48::Sgr::from_param(n).is_some() as u8
                + xterm::Sgr::from_param(n).is_some() as u8
                + kitty::Sgr::try_from(n).is_ok() as u8
                <= 1
        );
        assert!(
            ecma48::EraseInPage::try_from(n).is_ok() as u8
                + xterm::EraseInPage::try_from(n).is_ok() as u8
                + kitty::EraseInPage::try_from(n).is_ok() as u8
                <= 1
        );
        assert!(
            dec::CursorStyle::try_from(n).is_ok() as u8
                + xterm::CursorStyle::try_from(n).is_ok() as u8
                <= 1
        );
    }
}

// OSC は番号だけで処理先を選ぶため、出典が異なっても番号は共有できない。
#[test]
fn osc_numbers_do_not_overlap() {
    for n in 0..=65535u32 {
        let found = [
            xterm::OperatingSystemCommand::try_from(n).is_ok(),
            finalterm::OperatingSystemCommand::try_from(n).is_ok(),
            kitty::OperatingSystemCommand::try_from(n).is_ok(),
            rex::OperatingSystemCommand::try_from(n).is_ok(),
        ];
        assert!(found.iter().filter(|&&f| f).count() <= 1, "{n}");
    }
}

// 文字集合の指定、中間バイトのない ESC、単独の制御文字の値を混同しない。
#[test]
fn context_distinguishes_same_byte() {
    assert_eq!(Charset94::try_from(0x30), Ok(Charset94::DecSpecialGraphics));
    assert_eq!(dec::EscFinal::try_from(0x30), Err(0x30));
    assert_eq!(IndependentControl::try_from(0x30), Err(0x30));
    assert_eq!(C0::try_from(0x30), Err(0x30));
    assert_eq!(GraphicSet::from_designator_94(0x30), None);

    assert_eq!(dec::EscFinal::try_from(0x37), Ok(dec::EscFinal::Decsc));
    assert_eq!(Charset94::try_from(0x37), Err(0x37));
    assert_eq!(IndependentControl::try_from(0x37), Err(0x37));

    assert_eq!(Charset94::try_from(0x41), Ok(Charset94::Uk));
    assert_eq!(dec::EscFinal::try_from(0x41), Err(0x41));
    assert_eq!(IndependentControl::try_from(0x41), Err(0x41));
}

// 同じ番号や終端バイトでも、機能や私用の印、中間バイトが異なれば意味が変わる。
#[test]
fn control_sequences_distinguish_context() {
    assert_eq!(ecma48::Mode::try_from(4), Ok(ecma48::Mode::Irm));
    assert_eq!(
        ecma48::Sgr::from_param(4),
        Some(ecma48::Sgr::SinglyUnderlined)
    );
    assert_eq!(dec::PrivateMode::try_from(4), Err(4));
    assert_eq!(xterm::PrivateMode::try_from(4), Err(4));

    assert_eq!(dec::PrivateMode::try_from(6), Ok(dec::PrivateMode::Decom));
    assert_eq!(
        ecma48::DeviceStatus::try_from(6),
        Ok(ecma48::DeviceStatus::PositionRequest)
    );
    assert_eq!(
        ecma48::Sgr::from_param(6),
        Some(ecma48::Sgr::RapidlyBlinking)
    );
    assert_eq!(
        dec::PrivateDeviceStatus::try_from(6),
        Ok(dec::PrivateDeviceStatus::ExtendedPositionRequest)
    );

    assert_eq!(
        xterm::PrivateMode::try_from(47),
        Ok(xterm::PrivateMode::AlternateScreen)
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

// OSC の番号、選択先、シェルの区切り記号はそれぞれ独立した値として解釈する。
#[test]
fn osc_values_distinguish_context() {
    // `A` は OSC 133 の印で、OSC 52 の選択の字ではない。
    assert_eq!(
        finalterm::PromptMark::try_from(b'A'),
        Ok(finalterm::PromptMark::PromptStart)
    );
    assert_eq!(xterm::Selection::try_from(b'A'), Err(b'A'));
    // `4` は OSC 番号では色の番号の変更、SGR では下線、OSC 52 では cut buffer 4。
    assert_eq!(
        xterm::OperatingSystemCommand::try_from(4),
        Ok(xterm::OperatingSystemCommand::ChangeColourNumber)
    );
    assert_eq!(
        ecma48::Sgr::from_param(4),
        Some(ecma48::Sgr::SinglyUnderlined)
    );
    assert_eq!(
        xterm::Selection::try_from(b'4'),
        Ok(xterm::Selection::CutBuffer4)
    );
    // `?` は問い合わせの字で、選択の字でも印でもない。
    assert_eq!(xterm::Selection::try_from(xterm::QUERY), Err(xterm::QUERY));
    assert_eq!(
        finalterm::PromptMark::try_from(xterm::QUERY),
        Err(xterm::QUERY)
    );
    // 133 は xterm の番号ではない。
    assert_eq!(xterm::OperatingSystemCommand::try_from(133), Err(133));
}
