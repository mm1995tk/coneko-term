//! DEC が決めた私用の制御機能の識別子と値（DEC STD 070、VT100・VT510 の手引き）。

use crate::ecma48::CsiKey;

/// 中間バイトの無い `ESC Fp` の Fp（03/00〜03/15、ECMA-35 13.3.3 の私用）のうち、DEC が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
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

impl EscFinal {
    /// `ESC` のあとに続く終端バイト。
    pub const fn byte(self) -> u8 {
        self as u8
    }

    /// 終端バイトに当たる制御機能。ここで定義していない値なら `None`。
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x37 => Some(Self::Decsc),
            0x38 => Some(Self::Decrc),
            0x3D => Some(Self::Deckpam),
            0x3E => Some(Self::Deckpnm),
            _ => None,
        }
    }
}

/// `ESC # F`（中間バイト `#`、02/03）の終端バイト F のうち、DEC が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum HashFinal {
    /// DECALN（`ESC # 8`）。画面を `E` で埋める（画面の位置合わせの試験）。
    Decaln = 0x38,
}

impl HashFinal {
    /// 中間バイト `#`。
    pub const INTERMEDIATE: u8 = 0x23;

    /// `ESC #` のあとに続く終端バイト。
    pub const fn byte(self) -> u8 {
        self as u8
    }

    /// 終端バイトに当たる制御機能。ここで定義していない値なら `None`。
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x38 => Some(Self::Decaln),
            _ => None,
        }
    }
}

/// C1 制御文字のうち、ECMA-48 第 5 版に無く DEC が使い続けているもの。値は 8 ビットでの 1 バイトの表し方。
///
/// 7 ビットでは `ESC Fe`（Fe = 値 − 0x40）で表す。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum C1 {
    /// IND（INDEX、08/04 または `ESC D`）。ECMA-48 は第 5 版で削除した（付属書 F.8.2）。VT100 の手引きが定義する。
    Ind = 0x84,
}

impl C1 {
    /// 8 ビットでの 1 バイトの表し方。
    pub const fn byte(self) -> u8 {
        self as u8
    }

    /// 8 ビットのバイトに当たる制御文字。ここで定義していない値なら `None`。
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x84 => Some(Self::Ind),
            _ => None,
        }
    }

    /// 7 ビットの表し方 `ESC Fe` の Fe。
    pub const fn esc_final(self) -> u8 {
        self.byte() - 0x40
    }

    /// `ESC Fe` の Fe に当たる制御文字。ここで定義していない値なら `None`。
    pub const fn from_esc_final(byte: u8) -> Option<Self> {
        match byte {
            0x40..=0x5F => Self::from_byte(byte + 0x40),
            _ => None,
        }
    }
}

/// DEC が決めた制御シーケンス（VT510 の手引き）。
///
/// 1 つのキーを 1 つの variant にし、端末が受けるか送るかは型に持たせない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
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
            _ => None,
        }
    }
}

/// SM・RM の ANSI のモードのうち、ECMA-48 第 5 版に無く DEC が定義しているもの。
///
/// ECMA-48 第 5 版にあるものは [`crate::ecma48::Mode`] に置く。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum Mode {
    /// LNM（20）。LF・VT・FF で左端にも戻る。ECMA-48 は第 5 版で削除した（7.2 の 20、付属書 F.5.2）。
    /// VT100 の手引きが ANSI のモード 20 として定義する。
    Lnm = 20,
}

impl Mode {
    /// モードの番号。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 番号に当たるモード。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            20 => Some(Self::Lnm),
            _ => None,
        }
    }
}

/// DEC の私用のモード（`CSI ? Pm h` など）のうち、DEC が決めたもの。
///
/// 同じ名前空間の、ほかの出典の値は [`crate::xterm::PrivateMode`]・[`crate::contour::PrivateMode`]・
/// [`crate::kitty::PrivateMode`] に置く。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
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

impl PrivateMode {
    /// モードの番号。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 番号に当たるモード。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            1 => Some(Self::Decckm),
            6 => Some(Self::Decom),
            7 => Some(Self::Decawm),
            25 => Some(Self::Dectcem),
            66 => Some(Self::Decnkm),
            _ => None,
        }
    }
}

/// DSR の DEC の私用の形（`CSI ? Ps n`）のパラメーター。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum PrivateDeviceStatus {
    /// 6。カーソルの位置を DECXCPR で報告するよう要求する。
    ExtendedPositionRequest = 6,
}

impl PrivateDeviceStatus {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる要求。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            6 => Some(Self::ExtendedPositionRequest),
            _ => None,
        }
    }
}

/// DECRPM で報告するモードの状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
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

impl ModeStatus {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる状態。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            0 => Some(Self::NotRecognized),
            1 => Some(Self::Set),
            2 => Some(Self::Reset),
            3 => Some(Self::PermanentlySet),
            4 => Some(Self::PermanentlyReset),
            _ => None,
        }
    }
}

/// DECSCUSR のパラメーターのうち、DEC（VT520）が決めたもの。
///
/// 棒の形（5・6）は [`crate::xterm::CursorStyle`] に置く。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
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

impl CursorStyle {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる形。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            0 => Some(Self::Default),
            1 => Some(Self::BlinkingBlock),
            2 => Some(Self::SteadyBlock),
            3 => Some(Self::BlinkingUnderline),
            4 => Some(Self::SteadyUnderline),
            _ => None,
        }
    }
}

/// DECSACE のパラメーター。DECCARA・DECRARA が属性を変える範囲の形。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum AttributeChangeExtent {
    /// 0。流れ（既定。1 と同じ）。
    Default = 0,
    /// 1。流れ。始めの位置から終わりの位置まで、行をまたいで続ける。
    Stream = 1,
    /// 2。矩形。
    Rectangle = 2,
}

impl AttributeChangeExtent {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる形。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            0 => Some(Self::Default),
            1 => Some(Self::Stream),
            2 => Some(Self::Rectangle),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecma48::C0;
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
            assert_eq!(value.byte(), byte);
            assert!((0x30..=0x3F).contains(&byte));
        }
        for byte in 0..=u8::MAX {
            let expected = cases
                .iter()
                .find(|(b, _)| *b == byte)
                .map(|&(_, value)| value);
            assert_eq!(EscFinal::from_byte(byte), expected, "{byte:#04x}");
        }
    }

    #[test]
    fn c1_bytes() {
        assert_eq!(b"\x1bD", &[C0::Esc.byte(), C1::Ind.esc_final()]);
        assert_eq!(C1::Ind.byte(), 0x84);
        for b in 0u8..=255 {
            assert_eq!(C1::from_byte(b).is_some(), b == 0x84);
            assert_eq!(C1::from_esc_final(b).is_some(), b == b'D');
        }
        {
            let x = C1::Ind;
            assert!((0x40..=0x5F).contains(&x.esc_final()));
            assert_eq!(C1::from_esc_final(x.esc_final()), Some(x));
            assert_eq!(C1::from_byte(x.byte()), Some(x));
        }
    }

    #[test]
    fn screen_alignment_test() {
        assert_eq!(
            b"\x1b#8",
            &[
                C0::Esc.byte(),
                HashFinal::INTERMEDIATE,
                HashFinal::Decaln.byte(),
            ]
        );
        for b in 0u8..=255 {
            assert_eq!(HashFinal::from_byte(b).is_some(), b == b'8');
        }
        assert_eq!(
            HashFinal::from_byte(HashFinal::Decaln.byte()),
            Some(HashFinal::Decaln)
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
        check_numbers(|n| Mode::from_number(n).is_some(), &[20]);
        check_numbers(
            |n| PrivateMode::from_number(n).is_some(),
            &[1, 6, 7, 25, 66],
        );
        check_numbers(|n| PrivateDeviceStatus::from_number(n).is_some(), &[6]);
        check_numbers(|n| ModeStatus::from_number(n).is_some(), &[0, 1, 2, 3, 4]);
        check_numbers(|n| CursorStyle::from_number(n).is_some(), &[0, 1, 2, 3, 4]);
        check_numbers(
            |n| AttributeChangeExtent::from_number(n).is_some(),
            &[0, 1, 2],
        );
        assert_eq!(Mode::from_number(20), Some(Mode::Lnm));
    }

    #[test]
    fn parameter_round_trip() {
        let x = Mode::Lnm;
        assert_eq!(Mode::from_number(x.number()), Some(x));

        for x in [
            PrivateMode::Decckm,
            PrivateMode::Decom,
            PrivateMode::Decawm,
            PrivateMode::Dectcem,
            PrivateMode::Decnkm,
        ] {
            assert_eq!(PrivateMode::from_number(x.number()), Some(x));
        }
        let x = PrivateDeviceStatus::ExtendedPositionRequest;
        assert_eq!(PrivateDeviceStatus::from_number(x.number()), Some(x));

        for x in [
            ModeStatus::NotRecognized,
            ModeStatus::Set,
            ModeStatus::Reset,
            ModeStatus::PermanentlySet,
            ModeStatus::PermanentlyReset,
        ] {
            assert_eq!(ModeStatus::from_number(x.number()), Some(x));
        }
        for x in [
            CursorStyle::Default,
            CursorStyle::BlinkingBlock,
            CursorStyle::SteadyBlock,
            CursorStyle::BlinkingUnderline,
            CursorStyle::SteadyUnderline,
        ] {
            assert_eq!(CursorStyle::from_number(x.number()), Some(x));
        }
        for x in [
            AttributeChangeExtent::Default,
            AttributeChangeExtent::Stream,
            AttributeChangeExtent::Rectangle,
        ] {
            assert_eq!(AttributeChangeExtent::from_number(x.number()), Some(x));
        }
    }
}
