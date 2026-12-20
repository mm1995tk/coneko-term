//! xterm が決めた制御機能の識別子と値（xterm の「Xterm Control Sequences」、以下 ctlseqs）。
//!
//! ほかの端末が決め、引ける文書が ctlseqs だけのもの（AT&T 610 の 12、urxvt の 1015、
//! SCO の `CSI s`・`CSI u`、aixterm の SGR 90〜97・100〜107）もここに置き、元の出典を doc コメントに書く。
//!
//! OSC の終わりには、ECMA-48 の ST（[`crate::ecma48::C1::St`]）のほか、xterm の慣習で BEL
//! （[`crate::ecma48::C0::Bel`]）も使う。

use crate::ecma48::{Colour, CsiKey};

/// xterm の制御シーケンス。
///
/// 1 つのキーを 1 つの variant にし、端末が受けるか送るかは型に持たせない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ControlSequence {
    /// SCOSC（`CSI s`）。カーソルを保存する。元は SCO のコンソール（ANSI.SYS）。
    Scosc,
    /// SCORC（`CSI u`）。SCOSC で保存したカーソルを戻す。元は SCO のコンソール（ANSI.SYS）。
    Scorc,
    /// XTSAVE（`CSI ? Pm s`）。DEC の私用のモードの値を保存する。
    Xtsave,
    /// XTRESTORE（`CSI ? Pm r`）。XTSAVE で保存した値を戻す。
    Xtrestore,
    /// XTPUSHCOLORS（`CSI Pm # P`）。色を積む。
    Xtpushcolors,
    /// XTPOPCOLORS（`CSI Pm # Q`）。積んだ色を戻す。XTREPORTCOLORS の返答（`CSI Pt;Pc # Q`）にも使う。
    Xtpopcolors,
    /// XTREPORTCOLORS（`CSI # R`）。色の積み具合を問い合わせる。
    Xtreportcolors,
}

impl ControlSequence {
    /// この機能のキー。
    pub const fn key(self) -> CsiKey {
        let (marker, intermediate, final_byte) = match self {
            Self::Scosc => (None, None, b's'),
            Self::Scorc => (None, None, b'u'),
            Self::Xtsave => (Some(b'?'), None, b's'),
            Self::Xtrestore => (Some(b'?'), None, b'r'),
            Self::Xtpushcolors => (None, Some(b'#'), b'P'),
            Self::Xtpopcolors => (None, Some(b'#'), b'Q'),
            Self::Xtreportcolors => (None, Some(b'#'), b'R'),
        };
        CsiKey::new(marker, intermediate, final_byte)
    }

    /// キーに当たる機能。ここで定義していないキーなら `None`。
    pub const fn from_key(key: CsiKey) -> Option<Self> {
        match (key.private_marker, key.intermediate, key.final_byte) {
            (None, None, b's') => Some(Self::Scosc),
            (None, None, b'u') => Some(Self::Scorc),
            (Some(b'?'), None, b's') => Some(Self::Xtsave),
            (Some(b'?'), None, b'r') => Some(Self::Xtrestore),
            (None, Some(b'#'), b'P') => Some(Self::Xtpushcolors),
            (None, Some(b'#'), b'Q') => Some(Self::Xtpopcolors),
            (None, Some(b'#'), b'R') => Some(Self::Xtreportcolors),
            _ => None,
        }
    }
}

/// DEC の私用のモード（`CSI ? Pm h` など）のうち、xterm の ctlseqs が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum PrivateMode {
    /// 9。押したときだけマウスを報告する（X10）。
    X10Mouse = 9,
    /// 12。カーソルを点滅させる。元は AT&T 610。
    BlinkingCursor = 12,
    /// 45。逆向きの折り返し（XTREVWRAP）。DEC では同じ番号が DECGPCS。
    ReverseWraparound = 45,
    /// 47。代替画面を使う。DEC では同じ番号が DECGRPM。
    AlternateScreen = 47,
    /// 1000。押したときと離したときにマウスを報告する。
    NormalMouse = 1000,
    /// 1002。押したままの動きもマウスを報告する。
    ButtonEventMouse = 1002,
    /// 1003。すべての動きでマウスを報告する。
    AnyEventMouse = 1003,
    /// 1004。フォーカスの出入りを報告する。
    FocusEvent = 1004,
    /// 1005。マウスの報告を UTF-8 で書く。
    Utf8Mouse = 1005,
    /// 1006。マウスの報告を SGR の形で書く。
    SgrMouse = 1006,
    /// 1015。マウスの報告を urxvt の形で書く。元は urxvt。
    UrxvtMouse = 1015,
    /// 1016。マウスの報告をピクセル単位の SGR の形で書く。
    SgrPixelsMouse = 1016,
    /// 1047。代替画面を使う（戻るときに消す）。
    AlternateScreenClear = 1047,
    /// 1048。DECSC と同じくカーソルを保存する（下ろすと戻す）。
    SaveCursor = 1048,
    /// 1049。カーソルを保存して、消した代替画面に移る。
    AlternateScreenSaveCursor = 1049,
    /// 2004。貼り付けを括る（bracketed paste）。
    BracketedPaste = 2004,
}

impl PrivateMode {
    /// モードの番号。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 番号に当たるモード。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            9 => Some(Self::X10Mouse),
            12 => Some(Self::BlinkingCursor),
            45 => Some(Self::ReverseWraparound),
            47 => Some(Self::AlternateScreen),
            1000 => Some(Self::NormalMouse),
            1002 => Some(Self::ButtonEventMouse),
            1003 => Some(Self::AnyEventMouse),
            1004 => Some(Self::FocusEvent),
            1005 => Some(Self::Utf8Mouse),
            1006 => Some(Self::SgrMouse),
            1015 => Some(Self::UrxvtMouse),
            1016 => Some(Self::SgrPixelsMouse),
            1047 => Some(Self::AlternateScreenClear),
            1048 => Some(Self::SaveCursor),
            1049 => Some(Self::AlternateScreenSaveCursor),
            2004 => Some(Self::BracketedPaste),
            _ => None,
        }
    }
}

/// SGR のパラメーターのうち、xterm の ctlseqs が決めたもの。元は aixterm。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Sgr {
    /// 90〜97。明るい字の色。
    BrightForeground(Colour),
    /// 100〜107。明るい背景の色。
    BrightBackground(Colour),
}

impl Sgr {
    /// パラメーターの値。
    pub const fn param(self) -> u32 {
        match self {
            Self::BrightForeground(c) => 90 + c.index() as u32,
            Self::BrightBackground(c) => 100 + c.index() as u32,
        }
    }

    /// パラメーターの値に当たる属性。ここで定義していない値なら `None`。
    pub const fn from_param(param: u32) -> Option<Self> {
        if let Some(c) = Colour::from_offset(param, 90) {
            return Some(Self::BrightForeground(c));
        }
        if let Some(c) = Colour::from_offset(param, 100) {
            return Some(Self::BrightBackground(c));
        }
        None
    }
}

/// ED のパラメーターのうち、xterm の ctlseqs が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum EraseInPage {
    /// 3。保存した行（スクロールバック）を消す。
    SavedLines = 3,
}

impl EraseInPage {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる範囲。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            3 => Some(Self::SavedLines),
            _ => None,
        }
    }
}

/// DECSCUSR のパラメーターのうち、xterm の ctlseqs が足したもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum CursorStyle {
    /// 5。点滅する棒。
    BlinkingBar = 5,
    /// 6。点滅しない棒。
    SteadyBar = 6,
}

impl CursorStyle {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる形。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            5 => Some(Self::BlinkingBar),
            6 => Some(Self::SteadyBar),
            _ => None,
        }
    }
}

/// OSC（`ESC ] Ps ; Pt ST`）の Ps のうち、xterm の ctlseqs が決めたもの。
///
/// 終わりは ECMA-48 の ST（[`crate::ecma48::C1::St`]）のほか、xterm の慣習で BEL
/// （[`crate::ecma48::C0::Bel`]）も使う。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum OperatingSystemCommand {
    /// 0。アイコン名と窓の題名を変える。
    IconNameAndWindowTitle = 0,
    /// 1。アイコン名を変える。
    IconName = 1,
    /// 2。窓の題名を変える。
    WindowTitle = 2,
    /// 4。色の番号の色を変える（`4;c;spec`）。spec が [`QUERY`] なら問い合わせ。
    ChangeColourNumber = 4,
    /// 10。文字の前景の色を変える。続く指定は次の番号（11・12…）の色に当たる。
    ChangeForegroundColour = 10,
    /// 11。文字の背景の色を変える。続く指定は次の番号の色に当たる。
    ChangeBackgroundColour = 11,
    /// 12。カーソルの色を変える。続く指定は次の番号の色に当たる。
    ChangeCursorColour = 12,
    /// 52。選択（クリップボードなど）のデータを書く・問い合わせる（`52;Pc;Pd`）。Pc は [`Selection`]。
    ManipulateSelectionData = 52,
    /// 104。色の番号の色を既定に戻す。番号が無ければすべて。
    ResetColourNumber = 104,
    /// 110。文字の前景の色を既定に戻す。
    ResetForegroundColour = 110,
    /// 111。文字の背景の色を既定に戻す。
    ResetBackgroundColour = 111,
    /// 112。カーソルの色を既定に戻す。
    ResetCursorColour = 112,
}

impl OperatingSystemCommand {
    /// Ps の番号。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 番号に当たるコマンド。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            0 => Some(Self::IconNameAndWindowTitle),
            1 => Some(Self::IconName),
            2 => Some(Self::WindowTitle),
            4 => Some(Self::ChangeColourNumber),
            10 => Some(Self::ChangeForegroundColour),
            11 => Some(Self::ChangeBackgroundColour),
            12 => Some(Self::ChangeCursorColour),
            52 => Some(Self::ManipulateSelectionData),
            104 => Some(Self::ResetColourNumber),
            110 => Some(Self::ResetForegroundColour),
            111 => Some(Self::ResetBackgroundColour),
            112 => Some(Self::ResetCursorColour),
            _ => None,
        }
    }
}

/// OSC 4・10〜12・52 で、値の代わりに書くと問い合わせになる字。
pub const QUERY: u8 = b'?';

/// OSC 52 の Pc（選択の指定）の字。
///
/// 指定が空のときに何を選ぶか（ctlseqs では `s 0`）と、どれをどの置き場に当てるかは、端末が決める。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Selection {
    /// `c`。clipboard。
    Clipboard = b'c',
    /// `p`。primary。
    Primary = b'p',
    /// `q`。secondary。
    Secondary = b'q',
    /// `s`。select。
    Select = b's',
    /// `0`。cut buffer 0。
    CutBuffer0 = b'0',
    /// `1`。cut buffer 1。
    CutBuffer1 = b'1',
    /// `2`。cut buffer 2。
    CutBuffer2 = b'2',
    /// `3`。cut buffer 3。
    CutBuffer3 = b'3',
    /// `4`。cut buffer 4。
    CutBuffer4 = b'4',
    /// `5`。cut buffer 5。
    CutBuffer5 = b'5',
    /// `6`。cut buffer 6。
    CutBuffer6 = b'6',
    /// `7`。cut buffer 7。
    CutBuffer7 = b'7',
}

impl Selection {
    /// 指定の字。
    pub const fn byte(self) -> u8 {
        self as u8
    }

    /// 字に当たる選択。ここで定義していない値なら `None`。
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            b'c' => Some(Self::Clipboard),
            b'p' => Some(Self::Primary),
            b'q' => Some(Self::Secondary),
            b's' => Some(Self::Select),
            b'0' => Some(Self::CutBuffer0),
            b'1' => Some(Self::CutBuffer1),
            b'2' => Some(Self::CutBuffer2),
            b'3' => Some(Self::CutBuffer3),
            b'4' => Some(Self::CutBuffer4),
            b'5' => Some(Self::CutBuffer5),
            b'6' => Some(Self::CutBuffer6),
            b'7' => Some(Self::CutBuffer7),
            _ => None,
        }
    }
}

number_enum! {
    /// マウスの報告（[`Report`]）のボタン番号（xterm ctlseqs の「Mouse Tracking」）。
    ///
    /// 報告の最初の値 Cb（SGR では Pb）は、ボタンの番号に、
    /// 修飾キーのビット（[`MOUSE_SHIFT`]・[`MOUSE_META`]・[`MOUSE_CONTROL`]）と動きのビット（[`MOUSE_MOTION`]）を足したもの。
    /// 位置は 1 から数える（左上が 1,1）。ピクセル単位の SGR（`CSI ? 1016 h`）では、位置をピクセルで書く。
    ///
    /// どのイベントを報告するか（報告の種類のモード）と、ボタン 8 以降に何を当てるかは端末が決める。
    pub enum MouseButton {
        /// 0。ボタン 1。
        Button1 = 0,
        /// 1。ボタン 2。
        Button2 = 1,
        /// 2。ボタン 3。
        Button3 = 2,
        /// 3。既定の書き方（`CSI M`）で離したとき（どのボタンかを伝えない）と、ボタンを押していない動き。
        /// 既定の書き方で離したときは、ボタンの番号の下位 2 ビットをこの値にする（ボタン 8〜11 の 128 は残る）。
        Release = 3,
        /// 64。ボタン 4（ホイールを上へ）。ホイールは離したことを報告しない。
        Button4 = 64,
        /// 65。ボタン 5（ホイールを下へ）。
        Button5 = 65,
        /// 66。ボタン 6（ホイールを左へ）。
        Button6 = 66,
        /// 67。ボタン 7（ホイールを右へ）。
        Button7 = 67,
        /// 128。ボタン 8。
        Button8 = 128,
        /// 129。ボタン 9。
        Button9 = 129,
        /// 130。ボタン 10。
        Button10 = 130,
        /// 131。ボタン 11。
        Button11 = 131,
    }
    "ボタン"
}

/// Cb の修飾キーのビット shift。
pub const MOUSE_SHIFT: u32 = 4;
/// Cb の修飾キーのビット meta。
pub const MOUSE_META: u32 = 8;
/// Cb の修飾キーのビット control。
pub const MOUSE_CONTROL: u32 = 16;
/// Cb の動きのビット。ボタンを押したままの動きと、ボタンを押していない動き（[`MouseButton::Release`]）に足す。
pub const MOUSE_MOTION: u32 = 32;

/// 既定の書き方（`CSI M Cb Cx Cy`）で、Cb・Cx・Cy のそれぞれに足す数。足した値を 1 バイトで書く。
pub const MOUSE_OFFSET: u32 = 32;

/// 端末が送る、端末の外の入力の報告のうち、xterm の ctlseqs が決めたもの（ボタン番号は [`MouseButton`]）。
///
/// 受け取る制御機能とキーが重なる（マウスの既定の報告の `CSI M` は DL）ので、`from_key` は持たない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Report {
    /// `CSI M Cb Cx Cy`。マウスの既定の書き方。後ろの 3 つはパラメーターではなく、値に
    /// [`MOUSE_OFFSET`] を足した 1 バイトずつ。
    Mouse,
    /// `CSI < Pb ; Px ; Py M`。SGR の書き方（`CSI ? 1006 h`・`CSI ? 1016 h`）で、押した・動かした。
    SgrMousePress,
    /// `CSI < Pb ; Px ; Py m`。SGR の書き方で、離した。
    SgrMouseRelease,
}

impl Report {
    /// この報告のキー。
    pub const fn key(self) -> CsiKey {
        let (marker, final_byte) = match self {
            Self::Mouse => (None, b'M'),
            Self::SgrMousePress => (Some(b'<'), b'M'),
            Self::SgrMouseRelease => (Some(b'<'), b'm'),
        };
        CsiKey::new(marker, None, final_byte)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_numbers;

    #[test]
    fn control_sequence_keys() {
        let cases = [
            (ControlSequence::Scosc, CsiKey::new(None, None, b's')),
            (ControlSequence::Scorc, CsiKey::new(None, None, b'u')),
            (ControlSequence::Xtsave, CsiKey::new(Some(b'?'), None, b's')),
            (
                ControlSequence::Xtrestore,
                CsiKey::new(Some(b'?'), None, b'r'),
            ),
            (
                ControlSequence::Xtpushcolors,
                CsiKey::new(None, Some(b'#'), b'P'),
            ),
            (
                ControlSequence::Xtpopcolors,
                CsiKey::new(None, Some(b'#'), b'Q'),
            ),
            (
                ControlSequence::Xtreportcolors,
                CsiKey::new(None, Some(b'#'), b'R'),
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
        check_numbers(
            |n| PrivateMode::from_number(n).is_some(),
            &[
                9, 12, 45, 47, 1000, 1002, 1003, 1004, 1005, 1006, 1015, 1016, 1047, 1048, 1049,
                2004,
            ],
        );
        check_numbers(
            |n| Sgr::from_param(n).is_some(),
            &[
                90, 91, 92, 93, 94, 95, 96, 97, 100, 101, 102, 103, 104, 105, 106, 107,
            ],
        );
        check_numbers(|n| EraseInPage::from_number(n).is_some(), &[3]);
        check_numbers(|n| CursorStyle::from_number(n).is_some(), &[5, 6]);
        assert_eq!(
            PrivateMode::from_number(1049),
            Some(PrivateMode::AlternateScreenSaveCursor)
        );
        assert_eq!(EraseInPage::from_number(3), Some(EraseInPage::SavedLines));
        assert_eq!(CursorStyle::from_number(5), Some(CursorStyle::BlinkingBar));
    }

    #[test]
    fn parameter_round_trip() {
        for x in [
            PrivateMode::X10Mouse,
            PrivateMode::BlinkingCursor,
            PrivateMode::ReverseWraparound,
            PrivateMode::AlternateScreen,
            PrivateMode::NormalMouse,
            PrivateMode::ButtonEventMouse,
            PrivateMode::AnyEventMouse,
            PrivateMode::FocusEvent,
            PrivateMode::Utf8Mouse,
            PrivateMode::SgrMouse,
            PrivateMode::UrxvtMouse,
            PrivateMode::SgrPixelsMouse,
            PrivateMode::AlternateScreenClear,
            PrivateMode::SaveCursor,
            PrivateMode::AlternateScreenSaveCursor,
            PrivateMode::BracketedPaste,
        ] {
            assert_eq!(PrivateMode::from_number(x.number()), Some(x));
        }
        let x = EraseInPage::SavedLines;
        assert_eq!(EraseInPage::from_number(x.number()), Some(x));

        for x in [CursorStyle::BlinkingBar, CursorStyle::SteadyBar] {
            assert_eq!(CursorStyle::from_number(x.number()), Some(x));
        }
    }

    #[test]
    fn bright_sgr_colours() {
        assert_eq!(
            Sgr::from_param(90),
            Some(Sgr::BrightForeground(Colour::Black))
        );
        assert_eq!(
            Sgr::from_param(107),
            Some(Sgr::BrightBackground(Colour::White))
        );
        for colour in (0..8).map(|i| Colour::from_index(i).unwrap()) {
            for x in [Sgr::BrightForeground(colour), Sgr::BrightBackground(colour)] {
                assert_eq!(Sgr::from_param(x.param()), Some(x));
            }
        }
    }

    #[test]
    fn mouse_buttons() {
        let all = [
            (MouseButton::Button1, 0),
            (MouseButton::Button2, 1),
            (MouseButton::Button3, 2),
            (MouseButton::Release, 3),
            (MouseButton::Button4, 64),
            (MouseButton::Button5, 65),
            (MouseButton::Button6, 66),
            (MouseButton::Button7, 67),
            (MouseButton::Button8, 128),
            (MouseButton::Button9, 129),
            (MouseButton::Button10, 130),
            (MouseButton::Button11, 131),
        ];
        for (button, n) in all {
            assert_eq!(button.number(), n);
            assert_eq!(MouseButton::from_number(n), Some(button));
        }
        check_numbers(
            |n| MouseButton::from_number(n).is_some(),
            &[0, 1, 2, 3, 64, 65, 66, 67, 128, 129, 130, 131],
        );
    }

    #[test]
    fn mouse_bits() {
        assert_eq!(MOUSE_SHIFT, 4);
        assert_eq!(MOUSE_META, 8);
        assert_eq!(MOUSE_CONTROL, 16);
        assert_eq!(MOUSE_MOTION, 32);
        assert_eq!(MOUSE_OFFSET, 32);
        // ボタンの番号と重ならない
        for bit in [MOUSE_SHIFT, MOUSE_META, MOUSE_CONTROL, MOUSE_MOTION] {
            assert_eq!(bit & (3 | 64 | 128), 0);
        }
        // 既定の書き方で、ボタン 8 を離したときの Cb（131）にオフセットを足すと 163
        assert_eq!(
            (MouseButton::Button8.number() | MouseButton::Release.number()) + MOUSE_OFFSET,
            163
        );
    }
    #[test]
    fn mouse_report_keys() {
        assert_eq!(Report::Mouse.key(), CsiKey::new(None, None, b'M'));
        assert_eq!(
            Report::SgrMousePress.key(),
            CsiKey::new(Some(b'<'), None, b'M')
        );
        assert_eq!(
            Report::SgrMouseRelease.key(),
            CsiKey::new(Some(b'<'), None, b'm')
        );
    }

    #[test]
    fn osc_numbers() {
        let numbers = [0, 1, 2, 4, 10, 11, 12, 52, 104, 110, 111, 112];
        check_numbers(
            |n| OperatingSystemCommand::from_number(n).is_some(),
            &numbers,
        );
        for n in numbers {
            assert_eq!(OperatingSystemCommand::from_number(n).unwrap().number(), n);
        }
    }

    #[test]
    fn selection_bytes() {
        // 問い合わせの字と、OSC 52 の選択の字。
        assert_eq!(QUERY, 0x3F);
        assert_eq!([Selection::Clipboard.byte(), b';', QUERY], *b"c;?");
        for b in 0u8..=255 {
            assert_eq!(
                Selection::from_byte(b).is_some(),
                b"cpqs01234567".contains(&b),
                "{b:#04x}"
            );
        }
        for &b in b"cpqs01234567" {
            assert_eq!(Selection::from_byte(b).unwrap().byte(), b);
        }
        assert_eq!(Selection::CutBuffer0.byte(), b'0');
    }

    #[test]
    fn reset_colour_numbers() {
        assert_eq!(OperatingSystemCommand::ResetForegroundColour.number(), 110);
        assert_eq!(OperatingSystemCommand::ResetBackgroundColour.number(), 111);
        assert_eq!(OperatingSystemCommand::ResetCursorColour.number(), 112);
    }
}
