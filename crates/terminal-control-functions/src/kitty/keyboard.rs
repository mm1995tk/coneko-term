//! kitty のキーボードの扱い（kitty の文書「Comprehensive keyboard handling in terminals」、
//! <https://sw.kovidgoyal.net/kitty/keyboard-protocol/>）の値。
//!
//! フラグの操作は [`super::ControlSequence`] の `PushKeyboardFlags`・`PopKeyboardFlags`・`SetKeyboardFlags`・
//! `QueryKeyboardFlags`、キーの報告は [`super::Report::Key`]。フラグは主画面と代替画面で別々の積み重ねに持つ
//! （仕様）。積み重ねの深さの上限は、仕様が「適切な上限を置け」とだけ言い、数を決めていないので持たない。
//!
//! 機能キーの番号の表（私用領域の 57344 から始まるもの）は、Rust に使う所がまだ無いので持たない。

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
    /// `CSI = flags ; mode u` の mode。省略は 1。
    pub enum SetMode {
        /// 1。flags で立っているビットを立て、立っていないビットを下ろす（置き換える）。
        Replace = 1,
        /// 2。flags で立っているビットを立て、ほかはそのまま。
        Set = 2,
        /// 3。flags で立っているビットを下ろし、ほかはそのまま。
        Reset = 3,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_numbers;

    #[test]
    fn numbers_match_the_fixed_lists() {
        check_numbers::<SetMode>(&[1, 2, 3]);
        check_numbers::<EventType>(&[1, 2, 3]);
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
}
