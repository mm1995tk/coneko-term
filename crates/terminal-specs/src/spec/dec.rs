//! DEC が決めた私用の制御機能の識別子と値（DEC STD 070、VT100・VT510 の手引き）。

use crate::spec::ecma48::CsiKey;

byte_enum! {
    /// 中間バイトの無い `ESC Fp` の Fp（03/00〜03/15、ECMA-35 13.3.3 の私用）のうち、DEC が決めたもの。
    pub enum EscFinal {
        /// DECSC（`ESC 7`）。カーソルと、それに付く状態（文字集合の指定と選択を含む）を保存する。
        Decsc = 0x37,
        /// DECRC（`ESC 8`）。DECSC で保存したものを戻す。
        Decrc = 0x38,
        /// DECKPAM（`ESC =`）。キーパッドをアプリケーションの形にする。
        Deckpam = 0x3D,
        /// DECKPNM（`ESC >`）。キーパッドを数字の形にする。
        Deckpnm = 0x3E,
    }
}

byte_enum! {
    /// `ESC # F`（中間バイト `#`、02/03）の終端バイト F のうち、DEC が決めたもの。
    pub enum HashFinal {
        /// DECALN（`ESC # 8`）。画面を `E` で埋める（画面の位置合わせの試験）。
        Decaln = 0x38,
    }
}

impl HashFinal {
    /// 中間バイト `#`。
    pub const INTERMEDIATE: u8 = 0x23;
}

byte_enum! {
    /// C1 制御文字のうち、ECMA-48 第 5 版に無く DEC が使い続けているもの。値は 8 ビットでの 1 バイトの表し方。
    ///
    /// 7 ビットでは `ESC Fe`（Fe = 値 − 0x40）で表す。
    pub enum C1 {
        /// IND（INDEX、08/04 または `ESC D`）。ECMA-48 は第 5 版で削除した（付属書 F.8.2）。VT100 の手引きが定義する。
        Ind = 0x84,
    }
}

impl C1 {
    /// 7 ビットの表し方 `ESC Fe` の Fe。
    pub const fn esc_final(self) -> u8 {
        self as u8 - 0x40
    }

    /// `ESC Fe` の Fe に当たる制御文字。ここで定義していない値なら `None`。
    pub fn from_esc_final(byte: u8) -> Option<Self> {
        match byte {
            0x40..=0x5F => Self::try_from(byte + 0x40).ok(),
            _ => None,
        }
    }
}

/// DEC が決めた制御シーケンス（VT510 の手引き）。
///
/// 1 つのキーを 1 つの variant にし、端末が受けるか送るかは型に持たせない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlSequence {
    /// DECSTBM（`CSI Pt;Pb r`）。上下のスクロール範囲を決める。
    Decstbm,
    /// DECSET（`CSI ? Pm h`）。DEC の私用のモードを立てる。パラメーターは [`PrivateMode`] など。
    Decset,
    /// DECRST（`CSI ? Pm l`）。DEC の私用のモードを下ろす。
    Decrst,
    /// DECRQM（`CSI Pa $ p`）。ANSI のモードの状態を問い合わせる。
    DecrqmAnsi,
    /// DECRQM（`CSI ? Pd $ p`）。DEC の私用のモードの状態を問い合わせる。
    DecrqmPrivate,
    /// DECRPM（`CSI Pa;Ps $ y`）。ANSI のモードの状態の報告。状態は [`ModeStatus`]。
    DecrpmAnsi,
    /// DECRPM（`CSI ? Pd;Ps $ y`）。DEC の私用のモードの状態の報告。
    DecrpmPrivate,
    /// DECSCUSR（`CSI Ps SP q`）。カーソルの形を決める。パラメーターは [`CursorStyle`] など。
    Decscusr,
    /// DECCARA（`CSI Pt;Pl;Pb;Pr;Ps… $ r`）。矩形の範囲の属性を変える。
    Deccara,
    /// DECRARA（`CSI Pt;Pl;Pb;Pr;Ps… $ t`）。矩形の範囲の属性を反転する。
    Decrara,
    /// DECSACE（`CSI Ps * x`）。DECCARA・DECRARA の範囲の形を決める。パラメーターは [`AttributeChangeExtent`]。
    Decsace,
    /// Secondary DA（`CSI > Ps c`）。問い合わせと、その返答（`CSI > Pp;Pv;Pc c`）の両方に使う。
    SecondaryDa,
    /// Primary DA の返答（`CSI ? Ps… c`）。問い合わせは ECMA-48 の DA（`CSI c`）。
    PrimaryDaReport,
    /// DSR の DEC の私用の形（`CSI ? Ps n`）。パラメーターは [`PrivateDeviceStatus`]。
    PrivateDsr,
    /// DECXCPR（`CSI ? Pl;Pc R`）。`CSI ? 6 n` への返答で、カーソルの位置を報告する。
    Decxcpr,
    /// DECSTR（`CSI ! p`）。画面の内容とカーソルの位置を残して、端末の設定を初期に戻す。
    Decstr,
    /// DECSED（`CSI ? Ps J`）。ED と同じ範囲のうち、DECSCA で守られていない字を消す。パラメーターは
    /// [`crate::spec::ecma48::EraseInPage`]。
    Decsed,
    /// DECSEL（`CSI ? Ps K`）。EL と同じ範囲のうち、DECSCA で守られていない字を消す。パラメーターは
    /// [`crate::spec::ecma48::EraseInLine`]。
    Decsel,
    /// DECSCA（`CSI Ps " q`）。続けて書く字を、DECSED・DECSEL から守るか。パラメーターは [`CharacterProtection`]。
    Decsca,
    /// DECIC（`CSI Pn ' }`）。スクロール範囲のすべての行で、カーソルの列に空の列を挿入する。
    Decic,
    /// DECDC（`CSI Pn ' ~`）。スクロール範囲のすべての行で、カーソルの列から列を削除する。
    Decdc,
}

impl ControlSequence {
    /// この機能のキー。
    pub const fn key(self) -> CsiKey {
        let (marker, intermediate, final_byte) = match self {
            Self::Decstbm => (None, None, b'r'),
            Self::Decset => (Some(b'?'), None, b'h'),
            Self::Decrst => (Some(b'?'), None, b'l'),
            Self::DecrqmAnsi => (None, Some(b'$'), b'p'),
            Self::DecrqmPrivate => (Some(b'?'), Some(b'$'), b'p'),
            Self::DecrpmAnsi => (None, Some(b'$'), b'y'),
            Self::DecrpmPrivate => (Some(b'?'), Some(b'$'), b'y'),
            Self::Decscusr => (None, Some(b' '), b'q'),
            Self::Deccara => (None, Some(b'$'), b'r'),
            Self::Decrara => (None, Some(b'$'), b't'),
            Self::Decsace => (None, Some(b'*'), b'x'),
            Self::SecondaryDa => (Some(b'>'), None, b'c'),
            Self::PrimaryDaReport => (Some(b'?'), None, b'c'),
            Self::PrivateDsr => (Some(b'?'), None, b'n'),
            Self::Decxcpr => (Some(b'?'), None, b'R'),
            Self::Decstr => (None, Some(b'!'), b'p'),
            Self::Decsed => (Some(b'?'), None, b'J'),
            Self::Decsel => (Some(b'?'), None, b'K'),
            Self::Decsca => (None, Some(b'"'), b'q'),
            Self::Decic => (None, Some(b'\''), b'}'),
            Self::Decdc => (None, Some(b'\''), b'~'),
        };
        CsiKey::new(marker, intermediate, final_byte)
    }

    /// キーに当たる機能。ここで定義していないキーなら `None`。
    pub const fn from_key(key: CsiKey) -> Option<Self> {
        match (key.private_marker, key.intermediate, key.final_byte) {
            (None, None, b'r') => Some(Self::Decstbm),
            (Some(b'?'), None, b'h') => Some(Self::Decset),
            (Some(b'?'), None, b'l') => Some(Self::Decrst),
            (None, Some(b'$'), b'p') => Some(Self::DecrqmAnsi),
            (Some(b'?'), Some(b'$'), b'p') => Some(Self::DecrqmPrivate),
            (None, Some(b'$'), b'y') => Some(Self::DecrpmAnsi),
            (Some(b'?'), Some(b'$'), b'y') => Some(Self::DecrpmPrivate),
            (None, Some(b' '), b'q') => Some(Self::Decscusr),
            (None, Some(b'$'), b'r') => Some(Self::Deccara),
            (None, Some(b'$'), b't') => Some(Self::Decrara),
            (None, Some(b'*'), b'x') => Some(Self::Decsace),
            (Some(b'>'), None, b'c') => Some(Self::SecondaryDa),
            (Some(b'?'), None, b'c') => Some(Self::PrimaryDaReport),
            (Some(b'?'), None, b'n') => Some(Self::PrivateDsr),
            (Some(b'?'), None, b'R') => Some(Self::Decxcpr),
            (None, Some(b'!'), b'p') => Some(Self::Decstr),
            (Some(b'?'), None, b'J') => Some(Self::Decsed),
            (Some(b'?'), None, b'K') => Some(Self::Decsel),
            (None, Some(b'"'), b'q') => Some(Self::Decsca),
            (None, Some(b'\''), b'}') => Some(Self::Decic),
            (None, Some(b'\''), b'~') => Some(Self::Decdc),
            _ => None,
        }
    }
}

number_enum! {
    /// SM・RM の ANSI のモードのうち、ECMA-48 第 5 版に無く DEC が定義しているもの。
    ///
    /// ECMA-48 第 5 版にあるものは [`crate::spec::ecma48::Mode`] に置く。
    pub enum Mode {
        /// LNM（20）。LF・VT・FF で左端にも戻る。ECMA-48 は第 5 版で削除した（7.2 の 20、付属書 F.5.2）。
        /// VT100 の手引きが ANSI のモード 20 として定義する。
        Lnm = 20,
    }
}

number_enum! {
    /// DEC の私用のモード（`CSI ? Pm h` など）のうち、DEC が決めたもの。
    ///
    /// 同じ名前空間の、ほかの出典の値は [`crate::spec::xterm::PrivateMode`]・[`crate::spec::contour::PrivateMode`]・
    /// [`crate::spec::kitty::PrivateMode`] に置く。
    pub enum PrivateMode {
        /// DECCKM（1）。カーソルキーをアプリケーションの形にする。
        Decckm = 1,
        /// DECOM（6）。カーソルの位置をスクロール範囲の左上から数える。
        Decom = 6,
        /// DECAWM（7）。右端で自動で折り返す。
        Decawm = 7,
        /// DECTCEM（25）。カーソルを表示する。
        Dectcem = 25,
        /// DECNKM（66）。キーパッドをアプリケーションの形にする（`ESC =`・`ESC >` と同じ状態）。
        Decnkm = 66,
    }
}

number_enum! {
    /// DSR の DEC の私用の形（`CSI ? Ps n`）のパラメーター。
    pub enum PrivateDeviceStatus {
        /// 6。カーソルの位置を DECXCPR で報告するよう要求する。
        ExtendedPositionRequest = 6,
    }
}

number_enum! {
    /// DECRPM で報告するモードの状態。
    pub enum ModeStatus {
        /// 0。そのモードを知らない。
        NotRecognized = 0,
        /// 1。立っている。
        Set = 1,
        /// 2。下りている。
        Reset = 2,
        /// 3。立ったままで変えられない。
        PermanentlySet = 3,
        /// 4。下りたままで変えられない。
        PermanentlyReset = 4,
    }
}

number_enum! {
    /// DECSCUSR のパラメーターのうち、DEC（VT520）が決めたもの。
    ///
    /// 棒の形（5・6）は [`crate::spec::xterm::CursorStyle`] に置く。
    pub enum CursorStyle {
        /// 0。点滅するブロック（既定）。
        Default = 0,
        /// 1。点滅するブロック。
        BlinkingBlock = 1,
        /// 2。点滅しないブロック。
        SteadyBlock = 2,
        /// 3。点滅する下線。
        BlinkingUnderline = 3,
        /// 4。点滅しない下線。
        SteadyUnderline = 4,
    }
}

number_enum! {
    /// DECSCA のパラメーター。続けて書く字を、DECSED・DECSEL で消せるか。
    pub enum CharacterProtection {
        /// 0。消せる（既定。2 と同じ）。
        Default = 0,
        /// 1。消せない。
        Protected = 1,
        /// 2。消せる。
        Erasable = 2,
    }
}

number_enum! {
    /// DECSACE のパラメーター。DECCARA・DECRARA が属性を変える範囲の形。
    pub enum AttributeChangeExtent {
        /// 0。流れ（既定。1 と同じ）。
        Default = 0,
        /// 1。流れ。始めの位置から終わりの位置まで、行をまたいで続ける。
        Stream = 1,
        /// 2。矩形。
        Rectangle = 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::ecma48::C0;
    use crate::test_support::check_numbers;

    #[test]
    fn esc_final_bytes() {
        let cases = [
            (b'7', EscFinal::Decsc),
            (b'8', EscFinal::Decrc),
            (b'=', EscFinal::Deckpam),
            (b'>', EscFinal::Deckpnm),
        ];
        for (byte, value) in cases {
            assert_eq!(u8::from(value), byte);
            assert!((0x30..=0x3F).contains(&byte));
        }
        for byte in 0..=u8::MAX {
            let expected = cases
                .iter()
                .find(|(b, _)| *b == byte)
                .map(|&(_, value)| value);
            assert_eq!(
                EscFinal::try_from(byte),
                expected.ok_or(byte),
                "{byte:#04x}"
            );
        }
    }

    #[test]
    fn c1_bytes() {
        assert_eq!(b"\x1bD", &[u8::from(C0::Esc), C1::Ind.esc_final()]);
        assert_eq!(u8::from(C1::Ind), 0x84);
        for b in 0u8..=255 {
            assert_eq!(C1::try_from(b).is_ok(), b == 0x84);
            assert_eq!(C1::from_esc_final(b).is_some(), b == b'D');
        }
        {
            let x = C1::Ind;
            assert!((0x40..=0x5F).contains(&x.esc_final()));
            assert_eq!(C1::from_esc_final(x.esc_final()), Some(x));
            assert_eq!(C1::try_from(u8::from(x)), Ok(x));
        }
    }

    #[test]
    fn screen_alignment_test() {
        assert_eq!(
            b"\x1b#8",
            &[
                u8::from(C0::Esc),
                HashFinal::INTERMEDIATE,
                u8::from(HashFinal::Decaln),
            ]
        );
        for b in 0u8..=255 {
            assert_eq!(HashFinal::try_from(b).is_ok(), b == b'8');
        }
        assert_eq!(
            HashFinal::try_from(u8::from(HashFinal::Decaln)),
            Ok(HashFinal::Decaln)
        );
    }

    #[test]
    fn control_sequence_keys() {
        let cases = [
            (ControlSequence::Decstbm, CsiKey::new(None, None, b'r')),
            (ControlSequence::Decset, CsiKey::new(Some(b'?'), None, b'h')),
            (ControlSequence::Decrst, CsiKey::new(Some(b'?'), None, b'l')),
            (
                ControlSequence::DecrqmAnsi,
                CsiKey::new(None, Some(b'$'), b'p'),
            ),
            (
                ControlSequence::DecrqmPrivate,
                CsiKey::new(Some(b'?'), Some(b'$'), b'p'),
            ),
            (
                ControlSequence::DecrpmAnsi,
                CsiKey::new(None, Some(b'$'), b'y'),
            ),
            (
                ControlSequence::DecrpmPrivate,
                CsiKey::new(Some(b'?'), Some(b'$'), b'y'),
            ),
            (
                ControlSequence::Decscusr,
                CsiKey::new(None, Some(b' '), b'q'),
            ),
            (
                ControlSequence::Deccara,
                CsiKey::new(None, Some(b'$'), b'r'),
            ),
            (
                ControlSequence::Decrara,
                CsiKey::new(None, Some(b'$'), b't'),
            ),
            (
                ControlSequence::Decsace,
                CsiKey::new(None, Some(b'*'), b'x'),
            ),
            (
                ControlSequence::SecondaryDa,
                CsiKey::new(Some(b'>'), None, b'c'),
            ),
            (
                ControlSequence::PrimaryDaReport,
                CsiKey::new(Some(b'?'), None, b'c'),
            ),
            (
                ControlSequence::PrivateDsr,
                CsiKey::new(Some(b'?'), None, b'n'),
            ),
            (
                ControlSequence::Decxcpr,
                CsiKey::new(Some(b'?'), None, b'R'),
            ),
            (ControlSequence::Decstr, CsiKey::new(None, Some(b'!'), b'p')),
            (ControlSequence::Decsed, CsiKey::new(Some(b'?'), None, b'J')),
            (ControlSequence::Decsel, CsiKey::new(Some(b'?'), None, b'K')),
            (ControlSequence::Decsca, CsiKey::new(None, Some(b'"'), b'q')),
            (ControlSequence::Decic, CsiKey::new(None, Some(b'\''), b'}')),
            (ControlSequence::Decdc, CsiKey::new(None, Some(b'\''), b'~')),
        ];
        for (sequence, key) in cases {
            assert_eq!(sequence.key(), key);
            assert_eq!(ControlSequence::from_key(key), Some(sequence));
        }
        crate::test_support::check_csi_keys(
            |key| ControlSequence::from_key(key).is_some(),
            &cases.map(|(_, key)| key),
        );
    }

    #[test]
    fn parameter_values() {
        check_numbers::<Mode>(&[20]);
        check_numbers::<PrivateMode>(&[1, 6, 7, 25, 66]);
        check_numbers::<PrivateDeviceStatus>(&[6]);
        check_numbers::<ModeStatus>(&[0, 1, 2, 3, 4]);
        check_numbers::<CursorStyle>(&[0, 1, 2, 3, 4]);
        check_numbers::<CharacterProtection>(&[0, 1, 2]);
        check_numbers::<AttributeChangeExtent>(&[0, 1, 2]);
        assert_eq!(Mode::try_from(20), Ok(Mode::Lnm));
    }

    #[test]
    fn parameter_round_trip() {
        let x = Mode::Lnm;
        assert_eq!(Mode::try_from(u32::from(x)), Ok(x));

        for x in [
            PrivateMode::Decckm,
            PrivateMode::Decom,
            PrivateMode::Decawm,
            PrivateMode::Dectcem,
            PrivateMode::Decnkm,
        ] {
            assert_eq!(PrivateMode::try_from(u32::from(x)), Ok(x));
        }
        let x = PrivateDeviceStatus::ExtendedPositionRequest;
        assert_eq!(PrivateDeviceStatus::try_from(u32::from(x)), Ok(x));

        for x in [
            ModeStatus::NotRecognized,
            ModeStatus::Set,
            ModeStatus::Reset,
            ModeStatus::PermanentlySet,
            ModeStatus::PermanentlyReset,
        ] {
            assert_eq!(ModeStatus::try_from(u32::from(x)), Ok(x));
        }
        for x in [
            CursorStyle::Default,
            CursorStyle::BlinkingBlock,
            CursorStyle::SteadyBlock,
            CursorStyle::BlinkingUnderline,
            CursorStyle::SteadyUnderline,
        ] {
            assert_eq!(CursorStyle::try_from(u32::from(x)), Ok(x));
        }
        for x in [
            CharacterProtection::Default,
            CharacterProtection::Protected,
            CharacterProtection::Erasable,
        ] {
            assert_eq!(CharacterProtection::try_from(u32::from(x)), Ok(x));
        }
        for x in [
            AttributeChangeExtent::Default,
            AttributeChangeExtent::Stream,
            AttributeChangeExtent::Rectangle,
        ] {
            assert_eq!(AttributeChangeExtent::try_from(u32::from(x)), Ok(x));
        }
    }
}
