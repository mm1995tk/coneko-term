//! kitty のデスクトップの通知（kitty の文書「Desktop notifications」、
//! <https://sw.kovidgoyal.net/kitty/desktop-notifications/>）の値。
//!
//! 列は `OSC 99 ; メタデータ ; ペイロード ST`（[`super::OperatingSystemCommand::Notification`]）。メタデータは
//! `キー=値` を `:` で区切った並びで、2 つの `;` はメタデータが空でも省けない。返答も同じ形で、ボタンを
//! 押したとき・閉じたとき・問い合わせ（`p=?`・`p=alive`）に端末が送る。
//!
//! 省略時の値は doc コメントに書くだけで、値としては持たない。音の名前とアイコンの名前は、仕様が標準の名前を
//! 挙げるだけで、ほかの名前の扱いを端末に任せているので持たない。

/// メタデータとペイロードの区切り。
pub const METADATA_END: u8 = b';';

/// メタデータの `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b':';

/// メタデータのキーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

/// 1 つの値に並べる語どうしの区切り（`a=report,focus`、問い合わせへの返答、`p=alive` への返答の ID の並び）。
pub const LIST_SEPARATOR: u8 = b',';

/// `p=buttons` のペイロードで、ボタンの名前どうしの区切り（U+2028 LINE SEPARATOR）。
pub const BUTTON_SEPARATOR: char = '\u{2028}';

byte_enum! {
    /// メタデータのキー。
    #[non_exhaustive]
    pub enum MetadataKey {
        /// `a`。押されたときの動き（[`Action`] を `,` で並べる）。省略は `focus`。
        Actions = b'a',
        /// `c`。閉じたことを知らせるか（[`CloseReport`]）。省略は 0。
        CloseReport = b'c',
        /// `d`。分けて送った通知の最後の塊か（[`Done`]）。省略は 1。
        Done = b'd',
        /// `e`。ペイロードの書き方（[`Encoding`]）。省略は 0。
        Encoding = b'e',
        /// `f`。送ったアプリの名前（base64 の UTF-8）。
        ApplicationName = b'f',
        /// `g`。アイコンのデータを使い回すための識別子。
        IconCacheId = b'g',
        /// `i`。通知の識別子（字は [`is_identifier_byte`]）。
        Identifier = b'i',
        /// `n`。アイコンの名前（base64 の UTF-8）。何度でも書ける。
        IconName = b'n',
        /// `o`。いつ見せるか（[`Occasion`]）。省略は `always`。
        Occasion = b'o',
        /// `p`。ペイロードの種類（[`PayloadType`]）。省略は `title`。
        PayloadType = b'p',
        /// `s`。音の名前（base64）。省略は `system`。
        Sound = b's',
        /// `t`。通知の種類（base64 の UTF-8）。何度でも書ける。
        Type = b't',
        /// `u`。急ぎ具合（[`Urgency`]）。省略は 1。
        Urgency = b'u',
        /// `w`。自動で閉じるまでのミリ秒（[`MIN_TIMEOUT`] 以上）。省略は [`TIMEOUT_SYSTEM`]。
        Timeout = b'w',
    }
    "キー"
}

name_enum! {
    /// `p` の値。ペイロードの種類。仕様で、知らない種類は無視する。
    #[non_exhaustive]
    pub enum PayloadType {
        /// `title`。題名。
        Title = "title",
        /// `body`。本文。
        Body = "body",
        /// `close`。通知を閉じる。閉じたことの返答にも使う。
        Close = "close",
        /// `icon`。アイコンの画像。
        Icon = "icon",
        /// `?`。対応を問い合わせる。
        Query = "?",
        /// `alive`。まだ開いている通知を問い合わせる。
        Alive = "alive",
        /// `buttons`。ボタンの名前（[`BUTTON_SEPARATOR`] で区切る）。
        Buttons = "buttons",
    }
    "ペイロードの種類"
}

name_enum! {
    /// `a` に並べる動き。前に [`ACTION_DISABLE`] を付けると、その動きをしない。
    pub enum Action {
        /// `report`。押されたことをアプリへ返す。
        Report = "report",
        /// `focus`。通知を出した窓にフォーカスを移す。
        Focus = "focus",
    }
    "動き"
}

/// `a` の動きの前に付けて、その動きをしないことを表す字。
pub const ACTION_DISABLE: u8 = b'-';

name_enum! {
    /// `o` の値。いつ見せるか。
    pub enum Occasion {
        /// `always`。いつでも。
        Always = "always",
        /// `unfocused`。窓がキーボードのフォーカスを持たないときだけ。
        Unfocused = "unfocused",
        /// `invisible`。窓がフォーカスを持たず、見えてもいないときだけ。
        Invisible = "invisible",
    }
    "見せる時"
}

number_enum! {
    /// `u` の値。急ぎ具合。
    pub enum Urgency {
        /// 0。低い。
        Low = 0,
        /// 1。ふつう。
        Normal = 1,
        /// 2。重大。
        Critical = 2,
    }
}

number_enum! {
    /// `e` の値。ペイロードの書き方。
    pub enum Encoding {
        /// 0。そのまま（制御文字を含まない UTF-8）。
        Plain = 0,
        /// 1。base64 の UTF-8。
        Base64 = 1,
    }
}

number_enum! {
    /// `d` の値。分けて送った通知の最後の塊か。
    pub enum Done {
        /// 0。続きの塊がある。
        Incomplete = 0,
        /// 1。これで終わり。
        Complete = 1,
    }
}

number_enum! {
    /// `c` の値。閉じたことをアプリへ知らせるか。
    pub enum CloseReport {
        /// 0。知らせない。
        Off = 0,
        /// 1。知らせる。
        On = 1,
    }
}

/// `w` の最小。
pub const MIN_TIMEOUT: i32 = -1;

/// `w` の値で、閉じるまでの時間を OS に任せることを表すもの。
pub const TIMEOUT_SYSTEM: i32 = -1;

/// `w` の値で、自動で閉じないことを表すもの（できる範囲で）。
pub const TIMEOUT_NEVER: i32 = 0;

/// 使ってはいけない識別子。`i` の無い通知が押されたときの返答に、端末が使う。
pub const RESERVED_IDENTIFIER: &str = "0";

/// 閉じたことを OS が知らせない環境で、`p=close` の返答のペイロードに書く語。
pub const UNTRACKED: &str = "untracked";

/// 1 つの列のペイロードのバイト数の上限（base64 にする前）。
pub const MAX_PAYLOAD_DECODED_BYTES: usize = 2048;

/// 1 つの列のペイロードのバイト数の上限（base64 にした後）。
pub const MAX_PAYLOAD_ENCODED_BYTES: usize = 4096;

/// 識別子（`i`・`g`）に使える字か。英字・数字と `_`・`-`・`+`・`.`。端末は返答に書く前に、
/// これ以外の字を含む識別子を捨てるか、その字を取り除く。
pub const fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'+' | b'.')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_names;
    use crate::test_support::check_numbers;
    use crate::test_support::scan_bytes;

    #[test]
    fn bytes_match_the_fixed_lists() {
        scan_bytes(b"acdefginopstuw", |b| {
            MetadataKey::from_byte(b).map(MetadataKey::byte)
        });
    }

    #[test]
    fn numbers_match_the_fixed_lists() {
        check_numbers::<Urgency>(&[0, 1, 2]);
        check_numbers::<Encoding>(&[0, 1]);
        check_numbers::<Done>(&[0, 1]);
        check_numbers::<CloseReport>(&[0, 1]);
    }

    #[test]
    fn names_match_the_fixed_lists() {
        check_names(
            &["title", "body", "close", "icon", "?", "alive", "buttons"],
            &["query", "button", "message"],
            |b| PayloadType::try_from(b).map(PayloadType::name),
        );
        check_names(
            &["report", "focus"],
            &["activate", "none", "dismiss"],
            |b| Action::try_from(b).map(Action::name),
        );
        check_names(
            &["always", "unfocused", "invisible"],
            &["never", "focused", "visible"],
            |b| Occasion::try_from(b).map(Occasion::name),
        );
    }

    #[test]
    fn spec_constants() {
        assert_eq!(METADATA_END, b';');
        assert_eq!(KEY_SEPARATOR, b':');
        assert_eq!(KEY_VALUE_SEPARATOR, b'=');
        assert_eq!(LIST_SEPARATOR, b',');
        assert_eq!(BUTTON_SEPARATOR, '\u{2028}');
        assert_eq!(ACTION_DISABLE, b'-');
        assert_eq!(MIN_TIMEOUT, -1);
        assert_eq!(TIMEOUT_SYSTEM, -1);
        assert_eq!(TIMEOUT_NEVER, 0);
        assert_eq!(RESERVED_IDENTIFIER, "0");
        assert_eq!(UNTRACKED, "untracked");
        assert_eq!(MAX_PAYLOAD_DECODED_BYTES, 2048);
        assert_eq!(MAX_PAYLOAD_ENCODED_BYTES, 4096);
    }

    #[test]
    fn byte_predicates_match_literal_sets() {
        for b in 0..=u8::MAX {
            assert_eq!(
                is_identifier_byte(b),
                b.is_ascii_alphanumeric() || b"_-+.".contains(&b),
                "{b}"
            );
        }
    }
}
