//! kitty のキーボードの扱い（kitty の文書「Comprehensive keyboard handling in terminals」、
//! <https://sw.kovidgoyal.net/kitty/keyboard-protocol/>）の値。
//!
//! フラグの操作は [`super::ControlSequence`] の `PushKeyboardFlags`・`PopKeyboardFlags`・`SetKeyboardFlags`・
//! `QueryKeyboardFlags`、キーの報告は [`super::Report::Key`]。フラグは主画面と代替画面で別々の積み重ねに持つ
//! （仕様）。積み重ねの深さの上限は、仕様が「適切な上限を置け」とだけ言い、数を決めていないので持たない。
//!
//! キーの番号は、文書の「Functional key definitions」の表のうち、終端 `u` で報告するものを [`FunctionalKey`]、
//! ほかの終端（`~`・`A`〜`F`・`H`・`P`・`Q`・`S`）で報告するものを [`LegacyFinalKey`] に置く。
//! 字を打つキーの番号は、修飾キーなしで出る字のコードポイント。どのキーか分からない字は [`UNIDENTIFIED_KEY`]。

use super::{ControlSequence, Report};
use crate::spec::ecma48::{write_csi, write_decimal, C0, C1};
use crate::support::WriteSequence;

/// フラグを積む命令（`CSI > flags u`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PushFlags(pub u32);

impl WriteSequence for PushFlags {
    fn write(&self, out: &mut impl Extend<u8>) {
        let key = ControlSequence::PushKeyboardFlags.key();
        write_csi(out, key, [self.0.into()]);
    }
}

/// フラグの問い合わせ（`CSI ? u`）への返答（`CSI ? flags u`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlagsReport(pub u32);

impl WriteSequence for FlagsReport {
    fn write(&self, out: &mut impl Extend<u8>) {
        let key = ControlSequence::QueryKeyboardFlags.key();
        write_csi(out, key, [self.0.into()]);
    }
}

/// キーの報告の欄（キー・修飾キーと出来事・字）どうしの区切り。
pub const FIELD_SEPARATOR: u8 = b';';

/// 欄の中の値（キーと別のキー、修飾キーと出来事など）どうしの区切り。
pub const SUBFIELD_SEPARATOR: u8 = b':';

/// 段階的な拡張のフラグ 1。紛らわしいキーを報告の形で送る（disambiguate escape codes）。
pub const DISAMBIGUATE_ESCAPE_CODES: u32 = 1;
/// フラグ 2。押す・繰り返す・離すを報告する（report event types）。
pub const REPORT_EVENT_TYPES: u32 = 2;
/// フラグ 4。シフトしたキーと配列に依らないキーも報告する（report alternate keys）。
pub const REPORT_ALTERNATE_KEYS: u32 = 4;
/// フラグ 8。字を入れるキーも報告の形で送る（report all keys as escape codes）。
pub const REPORT_ALL_KEYS_AS_ESCAPE_CODES: u32 = 8;
/// フラグ 16。キーで入る字も報告に付ける（report associated text）。
pub const REPORT_ASSOCIATED_TEXT: u32 = 16;

number_enum! {
    /// `CSI = flags ; mode u` の mode。
    #[derive(Default)]
    pub enum SetMode {
        /// 1。flags で立っているビットを立て、立っていないビットを下ろす（置き換える）。省略したときの値。
        #[default]
        Replace = 1,
        /// 2。flags で立っているビットを立て、ほかはそのまま。
        Set = 2,
        /// 3。flags で立っているビットを下ろし、ほかはそのまま。
        Reset = 3,
    }
}

impl SetMode {
    /// いまのフラグ `current` に `flags` を当てた後のフラグ。
    pub const fn apply(self, current: u32, flags: u32) -> u32 {
        match self {
            Self::Replace => flags,
            Self::Set => current | flags,
            Self::Reset => current & !flags,
        }
    }
}

/// 修飾キーのビット shift。報告には、ビットの和に [`MODIFIER_OFFSET`] を足した値を書く。
pub const MODIFIER_SHIFT: u32 = 1;
/// 修飾キーのビット alt。
pub const MODIFIER_ALT: u32 = 2;
/// 修飾キーのビット ctrl。
pub const MODIFIER_CTRL: u32 = 4;
/// 修飾キーのビット super。
pub const MODIFIER_SUPER: u32 = 8;
/// 修飾キーのビット hyper。
pub const MODIFIER_HYPER: u32 = 16;
/// 修飾キーのビット meta。
pub const MODIFIER_META: u32 = 32;
/// 修飾キーのビット caps lock。
pub const MODIFIER_CAPS_LOCK: u32 = 64;
/// 修飾キーのビット num lock。
pub const MODIFIER_NUM_LOCK: u32 = 128;

/// 報告の修飾キーの値で、ビットの和に足す数。修飾キーが無ければ 1 になる。
pub const MODIFIER_OFFSET: u32 = 1;

number_enum! {
    /// 報告の出来事（修飾キーの欄の `:` の後）。省略は 1。
    pub enum EventType {
        /// 1。押した。
        Press = 1,
        /// 2。押したまま繰り返した。
        Repeat = 2,
        /// 3。離した。
        Release = 3,
    }
}

/// 従来の形式で、Control を押しながら ASCII の字のキーを押したときに送るバイト（文書の「Legacy ctrl mapping of ASCII
/// keys」）。表に無い字は、そのまま返す。
pub const fn control_byte(key: u8) -> u8 {
    match key {
        b' ' | b'2' | b'@' => 0x00,
        b'a'..=b'z' => key - b'a' + 0x01,
        b'3' | b'[' => 0x1B,
        b'4' | b'\\' => 0x1C,
        b'5' | b']' => 0x1D,
        b'6' | b'^' | b'~' => 0x1E,
        b'7' | b'/' | b'_' => 0x1F,
        b'8' | b'?' => 0x7F,
        _ => key,
    }
}

/// どのキーか分からない字だけの入力のキーの番号（文書の「Text as code points」。字を関連する字の欄に書く）。
pub const UNIDENTIFIED_KEY: u32 = 0;

number_enum! {
    /// 終端 `u` で報告する機能キーの番号（文書の「Functional key definitions」）。
    ///
    /// Tab・Enter・Esc・Backspace は従来の制御文字の値、ほかは私用領域（57344〜63743）の値。
    pub enum FunctionalKey {
        /// 9。Tab。
        Tab = 9,
        /// 13。Enter。
        Enter = 13,
        /// 27。Esc。
        Escape = 27,
        /// 127。Backspace。
        Backspace = 127,
        /// 57358。Caps Lock。
        CapsLock = 57358,
        /// 57359。Scroll Lock。
        ScrollLock = 57359,
        /// 57360。Num Lock。
        NumLock = 57360,
        /// 57361。Print Screen。
        PrintScreen = 57361,
        /// 57362。Pause。
        Pause = 57362,
        /// 57363。メニューキー。
        Menu = 57363,
        /// 57376。F13。
        F13 = 57376,
        /// 57377。F14。
        F14 = 57377,
        /// 57378。F15。
        F15 = 57378,
        /// 57379。F16。
        F16 = 57379,
        /// 57380。F17。
        F17 = 57380,
        /// 57381。F18。
        F18 = 57381,
        /// 57382。F19。
        F19 = 57382,
        /// 57383。F20。
        F20 = 57383,
        /// 57384。F21。
        F21 = 57384,
        /// 57385。F22。
        F22 = 57385,
        /// 57386。F23。
        F23 = 57386,
        /// 57387。F24。
        F24 = 57387,
        /// 57388。F25。
        F25 = 57388,
        /// 57389。F26。
        F26 = 57389,
        /// 57390。F27。
        F27 = 57390,
        /// 57391。F28。
        F28 = 57391,
        /// 57392。F29。
        F29 = 57392,
        /// 57393。F30。
        F30 = 57393,
        /// 57394。F31。
        F31 = 57394,
        /// 57395。F32。
        F32 = 57395,
        /// 57396。F33。
        F33 = 57396,
        /// 57397。F34。
        F34 = 57397,
        /// 57398。F35。
        F35 = 57398,
        /// 57399。テンキーの 0。
        Keypad0 = 57399,
        /// 57400。テンキーの 1。
        Keypad1 = 57400,
        /// 57401。テンキーの 2。
        Keypad2 = 57401,
        /// 57402。テンキーの 3。
        Keypad3 = 57402,
        /// 57403。テンキーの 4。
        Keypad4 = 57403,
        /// 57404。テンキーの 5。
        Keypad5 = 57404,
        /// 57405。テンキーの 6。
        Keypad6 = 57405,
        /// 57406。テンキーの 7。
        Keypad7 = 57406,
        /// 57407。テンキーの 8。
        Keypad8 = 57407,
        /// 57408。テンキーの 9。
        Keypad9 = 57408,
        /// 57409。テンキーの小数点。
        KeypadDecimal = 57409,
        /// 57410。テンキーの `/`。
        KeypadDivide = 57410,
        /// 57411。テンキーの `*`。
        KeypadMultiply = 57411,
        /// 57412。テンキーの `-`。
        KeypadSubtract = 57412,
        /// 57413。テンキーの `+`。
        KeypadAdd = 57413,
        /// 57414。テンキーの Enter。
        KeypadEnter = 57414,
        /// 57415。テンキーの `=`。
        KeypadEqual = 57415,
        /// 57416。テンキーの区切り。
        KeypadSeparator = 57416,
        /// 57417。テンキーの左矢印。
        KeypadLeft = 57417,
        /// 57418。テンキーの右矢印。
        KeypadRight = 57418,
        /// 57419。テンキーの上矢印。
        KeypadUp = 57419,
        /// 57420。テンキーの下矢印。
        KeypadDown = 57420,
        /// 57421。テンキーの Page Up。
        KeypadPageUp = 57421,
        /// 57422。テンキーの Page Down。
        KeypadPageDown = 57422,
        /// 57423。テンキーの Home。
        KeypadHome = 57423,
        /// 57424。テンキーの End。
        KeypadEnd = 57424,
        /// 57425。テンキーの Insert。
        KeypadInsert = 57425,
        /// 57426。テンキーの Delete。
        KeypadDelete = 57426,
        /// 57428。再生。
        MediaPlay = 57428,
        /// 57429。一時停止。
        MediaPause = 57429,
        /// 57430。再生と一時停止の切り替え。
        MediaPlayPause = 57430,
        /// 57431。逆再生。
        MediaReverse = 57431,
        /// 57432。停止。
        MediaStop = 57432,
        /// 57433。早送り。
        MediaFastForward = 57433,
        /// 57434。巻き戻し。
        MediaRewind = 57434,
        /// 57435。次の曲。
        MediaTrackNext = 57435,
        /// 57436。前の曲。
        MediaTrackPrevious = 57436,
        /// 57437。録音。
        MediaRecord = 57437,
        /// 57438。音量を下げる。
        LowerVolume = 57438,
        /// 57439。音量を上げる。
        RaiseVolume = 57439,
        /// 57440。消音。
        MuteVolume = 57440,
        /// 57441。左の Shift。
        LeftShift = 57441,
        /// 57442。左の Control。
        LeftControl = 57442,
        /// 57443。左の Alt。
        LeftAlt = 57443,
        /// 57444。左の Super。
        LeftSuper = 57444,
        /// 57445。左の Hyper。
        LeftHyper = 57445,
        /// 57446。左の Meta。
        LeftMeta = 57446,
        /// 57447。右の Shift。
        RightShift = 57447,
        /// 57448。右の Control。
        RightControl = 57448,
        /// 57449。右の Alt。
        RightAlt = 57449,
        /// 57450。右の Super。
        RightSuper = 57450,
        /// 57451。右の Hyper。
        RightHyper = 57451,
        /// 57452。右の Meta。
        RightMeta = 57452,
        /// 57453。ISO Level 3 Shift（AltGr）。
        IsoLevel3Shift = 57453,
        /// 57454。ISO Level 5 Shift。
        IsoLevel5Shift = 57454,
    }
}

/// 終端 `u` のほかの終端で報告する機能キー（文書の「Functional key definitions」）。
///
/// 報告は `CSI number ; modifiers final`。終端が `~` でないキーは番号が 1 で、修飾キーの欄が要らないときは
/// 番号も省く（`CSI A`）。Home・End・F1・F2・F4・テンキーの真ん中のキーは文書の表に `~` の形（7・8・11・12・14・57427）も
/// あるが、ここは表の最初の形を持つ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)] // 名前がそのままキーを表す。
pub enum LegacyFinalKey {
    Insert,
    Delete,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    KeypadBegin,
}

impl LegacyFinalKey {
    /// すべてのキー。
    pub const ALL: [Self; 23] = [
        Self::Insert,
        Self::Delete,
        Self::Left,
        Self::Right,
        Self::Up,
        Self::Down,
        Self::PageUp,
        Self::PageDown,
        Self::Home,
        Self::End,
        Self::F1,
        Self::F2,
        Self::F3,
        Self::F4,
        Self::F5,
        Self::F6,
        Self::F7,
        Self::F8,
        Self::F9,
        Self::F10,
        Self::F11,
        Self::F12,
        Self::KeypadBegin,
    ];

    /// 報告の番号。
    pub const fn number(self) -> u32 {
        match self {
            Self::Insert => 2,
            Self::Delete => 3,
            Self::PageUp => 5,
            Self::PageDown => 6,
            // F3 は、`CSI R` がカーソル位置の報告とぶつかるので `CSI 13 ~` だけを使う。
            Self::F3 => 13,
            Self::F5 => 15,
            Self::F6 => 17,
            Self::F7 => 18,
            Self::F8 => 19,
            Self::F9 => 20,
            Self::F10 => 21,
            Self::F11 => 23,
            Self::F12 => 24,
            Self::Left
            | Self::Right
            | Self::Up
            | Self::Down
            | Self::Home
            | Self::End
            | Self::F1
            | Self::F2
            | Self::F4
            | Self::KeypadBegin => 1,
        }
    }

    /// 報告の終端。
    pub const fn final_byte(self) -> u8 {
        match self {
            Self::Left => b'D',
            Self::Right => b'C',
            Self::Up => b'A',
            Self::Down => b'B',
            Self::Home => b'H',
            Self::End => b'F',
            Self::F1 => b'P',
            Self::F2 => b'Q',
            Self::F4 => b'S',
            Self::KeypadBegin => b'E',
            Self::Insert
            | Self::Delete
            | Self::PageUp
            | Self::PageDown
            | Self::F3
            | Self::F5
            | Self::F6
            | Self::F7
            | Self::F8
            | Self::F9
            | Self::F10
            | Self::F11
            | Self::F12 => b'~',
        }
    }
}

/// 報告するキー。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportedKey {
    /// 字を打つキー。
    Text {
        /// いまの配列で、修飾キーなしで出る字。
        key: char,

        /// いまの配列で、Shift をかけた字。修飾キーに Shift があるときだけ書く。`None` なら書かない。
        shifted: Option<char>,

        /// 標準の配列（PC-101）で、同じ位置にあるキーの字。`None` なら書かない。
        base_layout: Option<char>,
    },

    /// どのキーか分からない（[`UNIDENTIFIED_KEY`]）。
    Unidentified,

    /// 終端 `u` で報告する機能キー。
    Functional(FunctionalKey),

    /// ほかの終端で報告する機能キー。
    LegacyFinal(LegacyFinalKey),
}

/// キーの報告（`CSI キー:Shift をかけた字:標準の配列の字 ; 修飾キー:出来事 ; 字 終端`）。
///
/// 省略したときの値と同じ欄は書かない。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyReport<'a> {
    /// 報告するキー。
    pub key: ReportedKey,

    /// 修飾キーのビット（[`MODIFIER_SHIFT`] など）の和。
    pub modifiers: u32,

    /// 出来事。
    pub event: EventType,

    /// キーで入る字。空なら欄を書かない。仕様は、制御文字を入れることを禁じている。
    pub text: &'a str,
}

impl WriteSequence for KeyReport<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        let has_modifiers = self.modifiers != 0 || self.event != EventType::Press;
        let has_text = !self.text.is_empty();

        let functional_final = Report::Key.key().final_byte;
        let (number, final_byte) = match self.key {
            ReportedKey::Text { key, .. } => (key.into(), functional_final),
            ReportedKey::Unidentified => (UNIDENTIFIED_KEY, functional_final),
            ReportedKey::Functional(key) => (key.into(), functional_final),
            ReportedKey::LegacyFinal(key) => (key.number(), key.final_byte()),
        };
        // 番号の 1 は、後ろの欄が無ければ書かない。
        let omits_number = matches!(self.key, ReportedKey::LegacyFinal(_))
            && number == 1
            && !has_modifiers
            && !has_text;

        out.extend([C0::Esc.into(), C1::Csi.esc_final()]);
        if !omits_number {
            write_decimal(out, number.into());
        }
        if let ReportedKey::Text {
            shifted,
            base_layout,
            ..
        } = self.key
        {
            let shifted = shifted.filter(|_| self.modifiers & MODIFIER_SHIFT != 0);
            if shifted.is_some() || base_layout.is_some() {
                out.extend([SUBFIELD_SEPARATOR]);
            }
            if let Some(shifted) = shifted {
                write_decimal(out, u32::from(shifted).into());
            }
            if let Some(base_layout) = base_layout {
                out.extend([SUBFIELD_SEPARATOR]);
                write_decimal(out, u32::from(base_layout).into());
            }
        }
        if has_modifiers || has_text {
            out.extend([FIELD_SEPARATOR]);
        }
        if has_modifiers {
            write_decimal(out, (self.modifiers + MODIFIER_OFFSET).into());
            if self.event != EventType::Press {
                out.extend([SUBFIELD_SEPARATOR]);
                write_decimal(out, u32::from(self.event).into());
            }
        }
        for (i, c) in self.text.chars().enumerate() {
            out.extend([if i == 0 {
                FIELD_SEPARATOR
            } else {
                SUBFIELD_SEPARATOR
            }]);
            write_decimal(out, u32::from(c).into());
        }
        out.extend([final_byte]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{check_numbers, written};

    #[test]
    fn numbers_match_the_fixed_lists() {
        check_numbers::<SetMode>(&[1, 2, 3]);
        check_numbers::<EventType>(&[1, 2, 3]);
    }

    /// 文書の「Legacy ctrl mapping of ASCII keys」の表と照らす。
    #[test]
    fn control_bytes() {
        for (key, byte) in [
            (b' ', 0),
            (b'/', 31),
            (b'0', 48),
            (b'1', 49),
            (b'2', 0),
            (b'3', 27),
            (b'4', 28),
            (b'5', 29),
            (b'6', 30),
            (b'7', 31),
            (b'8', 127),
            (b'9', 57),
            (b'?', 127),
            (b'@', 0),
            (b'[', 27),
            (b'\\', 28),
            (b']', 29),
            (b'^', 30),
            (b'_', 31),
            (b'a', 1),
            (b'z', 26),
            (b'~', 30),
            // 表に無い字。
            (b';', b';'),
        ] {
            assert_eq!(control_byte(key), byte, "{}", char::from(key));
        }
    }

    /// 文書の「Functional key definitions」の表と照らす。
    #[test]
    fn functional_key_numbers() {
        let mut expected = [0u32; 4 + 6 + 51 + 27];
        for (slot, n) in expected.iter_mut().zip(
            [9, 13, 27, 127]
                .into_iter()
                .chain(57358..=57363)
                .chain(57376..=57426)
                .chain(57428..=57454),
        ) {
            *slot = n;
        }
        assert_eq!(expected[expected.len() - 1], 57454);
        check_numbers::<FunctionalKey>(&expected);
        assert_eq!(u32::from(FunctionalKey::CapsLock), 57358);
        assert_eq!(u32::from(FunctionalKey::Menu), 57363);
        assert_eq!(u32::from(FunctionalKey::F13), 57376);
        assert_eq!(u32::from(FunctionalKey::F35), 57398);
        assert_eq!(u32::from(FunctionalKey::Keypad0), 57399);
        assert_eq!(u32::from(FunctionalKey::Keypad9), 57408);
        assert_eq!(u32::from(FunctionalKey::KeypadSeparator), 57416);
        assert_eq!(u32::from(FunctionalKey::KeypadLeft), 57417);
        assert_eq!(u32::from(FunctionalKey::MediaPlay), 57428);
        assert_eq!(u32::from(FunctionalKey::MuteVolume), 57440);
        assert_eq!(u32::from(FunctionalKey::LeftShift), 57441);
        assert_eq!(u32::from(FunctionalKey::RightMeta), 57452);
        assert_eq!(u32::from(FunctionalKey::IsoLevel5Shift), 57454);
        assert_eq!(UNIDENTIFIED_KEY, 0);
    }

    #[test]
    fn legacy_final_keys() {
        let table = [
            (LegacyFinalKey::Insert, 2, b'~'),
            (LegacyFinalKey::Delete, 3, b'~'),
            (LegacyFinalKey::Left, 1, b'D'),
            (LegacyFinalKey::Right, 1, b'C'),
            (LegacyFinalKey::Up, 1, b'A'),
            (LegacyFinalKey::Down, 1, b'B'),
            (LegacyFinalKey::PageUp, 5, b'~'),
            (LegacyFinalKey::PageDown, 6, b'~'),
            (LegacyFinalKey::Home, 1, b'H'),
            (LegacyFinalKey::End, 1, b'F'),
            (LegacyFinalKey::F1, 1, b'P'),
            (LegacyFinalKey::F2, 1, b'Q'),
            (LegacyFinalKey::F3, 13, b'~'),
            (LegacyFinalKey::F4, 1, b'S'),
            (LegacyFinalKey::F5, 15, b'~'),
            (LegacyFinalKey::F6, 17, b'~'),
            (LegacyFinalKey::F7, 18, b'~'),
            (LegacyFinalKey::F8, 19, b'~'),
            (LegacyFinalKey::F9, 20, b'~'),
            (LegacyFinalKey::F10, 21, b'~'),
            (LegacyFinalKey::F11, 23, b'~'),
            (LegacyFinalKey::F12, 24, b'~'),
            (LegacyFinalKey::KeypadBegin, 1, b'E'),
        ];
        assert_eq!(table.map(|(key, _, _)| key), LegacyFinalKey::ALL);
        for (key, number, final_byte) in table {
            assert_eq!(
                (key.number(), key.final_byte()),
                (number, final_byte),
                "{key:?}"
            );
        }
    }

    #[test]
    fn key_reports_are_written() {
        let text = |key, shifted, base_layout| ReportedKey::Text {
            key,
            shifted,
            base_layout,
        };
        let a = text('a', Some('A'), None);
        let up = ReportedKey::LegacyFinal(LegacyFinalKey::Up);
        let delete = ReportedKey::LegacyFinal(LegacyFinalKey::Delete);
        let escape = ReportedKey::Functional(FunctionalKey::Escape);
        let cyrillic = text('с', Some('С'), Some('c'));
        for (key, modifiers, event, text, expected) in [
            // 修飾キー・出来事・字の欄は、要るときだけ書く。
            (escape, 0, EventType::Press, "", &b"\x1b[27u"[..]),
            (escape, MODIFIER_ALT, EventType::Press, "", b"\x1b[27;3u"),
            (escape, 0, EventType::Release, "", b"\x1b[27;1:3u"),
            (a, 0, EventType::Press, "a", b"\x1b[97;;97u"),
            (a, 0, EventType::Repeat, "ab", b"\x1b[97;1:2;97:98u"),
            // Shift をかけた字は、Shift があるときだけ書く。
            (
                a,
                MODIFIER_SHIFT,
                EventType::Press,
                "A",
                b"\x1b[97:65;2;65u",
            ),
            (
                cyrillic,
                MODIFIER_CTRL,
                EventType::Press,
                "",
                b"\x1b[1089::99;5u",
            ),
            (
                cyrillic,
                MODIFIER_CTRL | MODIFIER_SHIFT,
                EventType::Press,
                "",
                b"\x1b[1089:1057:99;6u",
            ),
            (
                ReportedKey::Unidentified,
                0,
                EventType::Press,
                "å",
                b"\x1b[0;;229u",
            ),
            // 番号の 1 は、後ろの欄があるときだけ書く。
            (up, 0, EventType::Press, "", b"\x1b[A"),
            (up, MODIFIER_SHIFT, EventType::Press, "", b"\x1b[1;2A"),
            (delete, 0, EventType::Press, "", b"\x1b[3~"),
            (delete, 0, EventType::Repeat, "", b"\x1b[3;1:2~"),
        ] {
            let report = KeyReport {
                key,
                modifiers,
                event,
                text,
            };
            assert_eq!(written(|out| report.write(out)), expected, "{report:?}");
        }
    }

    #[test]
    fn spec_constants() {
        assert_eq!(FIELD_SEPARATOR, b';');
        assert_eq!(SUBFIELD_SEPARATOR, b':');
        assert_eq!(DISAMBIGUATE_ESCAPE_CODES, 1);
        assert_eq!(REPORT_EVENT_TYPES, 2);
        assert_eq!(REPORT_ALTERNATE_KEYS, 4);
        assert_eq!(REPORT_ALL_KEYS_AS_ESCAPE_CODES, 8);
        assert_eq!(REPORT_ASSOCIATED_TEXT, 16);
        assert_eq!(MODIFIER_SHIFT, 1);
        assert_eq!(MODIFIER_ALT, 2);
        assert_eq!(MODIFIER_CTRL, 4);
        assert_eq!(MODIFIER_SUPER, 8);
        assert_eq!(MODIFIER_HYPER, 16);
        assert_eq!(MODIFIER_META, 32);
        assert_eq!(MODIFIER_CAPS_LOCK, 64);
        assert_eq!(MODIFIER_NUM_LOCK, 128);
        assert_eq!(MODIFIER_OFFSET, 1);

        // 和と OR が等しく、ビットが重ならない。
        let flags = [
            DISAMBIGUATE_ESCAPE_CODES,
            REPORT_EVENT_TYPES,
            REPORT_ALTERNATE_KEYS,
            REPORT_ALL_KEYS_AS_ESCAPE_CODES,
            REPORT_ASSOCIATED_TEXT,
        ];
        let flags_or = flags.iter().fold(0, |bits, &flag| bits | flag);
        assert_eq!(flags_or, 31);
        assert_eq!(flags.iter().sum::<u32>(), flags_or);
        let modifiers = [
            MODIFIER_SHIFT,
            MODIFIER_ALT,
            MODIFIER_CTRL,
            MODIFIER_SUPER,
            MODIFIER_HYPER,
            MODIFIER_META,
            MODIFIER_CAPS_LOCK,
            MODIFIER_NUM_LOCK,
        ];
        let modifiers_or = modifiers.iter().fold(0, |bits, &bit| bits | bit);
        assert_eq!(modifiers_or, 255);
        assert_eq!(modifiers.iter().sum::<u32>(), modifiers_or);
    }

    #[test]
    fn set_mode_changes_the_current_flags() {
        assert_eq!(SetMode::Replace.apply(0b0110, 0b0011), 0b0011);
        assert_eq!(SetMode::Set.apply(0b0110, 0b0011), 0b0111);
        assert_eq!(SetMode::Reset.apply(0b0110, 0b0011), 0b0100);
    }
}
