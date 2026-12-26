//! 別々のモジュールに分けて定義した値が、同じ名前空間の中で重ならないことを、公開 API で検査する。
use terminal_specs::spec::ecma48::CsiKey;
use terminal_specs::spec::{contour, dec, ecma48, finalterm, kitty, rex, xterm};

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
