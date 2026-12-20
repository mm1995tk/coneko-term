//! kitty の字の大きさ（kitty の文書「The text sizing protocol」、
//! <https://sw.kovidgoyal.net/kitty/text-sizing-protocol/>）の値。
//!
//! 列は `OSC 66 ; メタデータ ; 字 ST`（[`super::OperatingSystemCommand::TextSizing`]）。メタデータは `キー=値` を
//! `:` で区切った並び。省略時の値（`s` は 1、ほかは 0）は doc コメントに書くだけで、値としては持たない。

/// メタデータと字の区切り。
pub const METADATA_END: u8 = b';';

/// メタデータの `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b':';

/// メタデータのキーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

byte_enum! {
    /// メタデータのキー。
    #[non_exhaustive]
    pub enum MetadataKey {
        /// `s`。全体の倍率（[`MIN_SCALE`]〜[`MAX_SCALE`]）。省略は 1。
        Scale = b's',
        /// `w`。幅のセルの数（0〜[`MAX_WIDTH`]）。0 は端末が字から決める。省略は 0。
        Width = b'w',
        /// `n`。分数の倍率の分子（0〜[`MAX_FRACTION`]）。省略は 0。
        Numerator = b'n',
        /// `d`。分数の倍率の分母（0〜[`MAX_FRACTION`]）。0 でなければ `n` より大きい。省略は 0。
        Denominator = b'd',
        /// `v`。分数の倍率のときの縦の寄せ方（[`VerticalAlignment`]）。省略は 0。
        VerticalAlignment = b'v',
        /// `h`。分数の倍率のときの横の寄せ方（[`HorizontalAlignment`]）。省略は 0。
        HorizontalAlignment = b'h',
    }
    "キー"
}

/// `s` の最小。
pub const MIN_SCALE: u32 = 1;
/// `s` の最大。
pub const MAX_SCALE: u32 = 7;
/// `w` の最大。
pub const MAX_WIDTH: u32 = 7;
/// `n`・`d` の最大。
pub const MAX_FRACTION: u32 = 15;

number_enum! {
    /// `v` の値。
    pub enum VerticalAlignment {
        /// 0。上に寄せる。
        Top = 0,
        /// 1。下に寄せる。
        Bottom = 1,
        /// 2。中央に寄せる。
        Centre = 2,
    }
}

number_enum! {
    /// `h` の値。
    pub enum HorizontalAlignment {
        /// 0。左に寄せる。
        Left = 0,
        /// 1。右に寄せる。
        Right = 1,
        /// 2。中央に寄せる。
        Centre = 2,
    }
}

/// 1 つの列で書ける字のバイト数（UTF-8）の上限。長い字は列を分けて送る。
pub const MAX_TEXT_BYTES: usize = 4096;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_numbers;
    use crate::test_support::scan_bytes;

    #[test]
    fn bytes_match_the_fixed_lists() {
        scan_bytes(b"swndvh", |b| {
            MetadataKey::from_byte(b).map(MetadataKey::byte)
        });
    }

    #[test]
    fn numbers_match_the_fixed_lists() {
        check_numbers::<VerticalAlignment>(&[0, 1, 2]);
        check_numbers::<HorizontalAlignment>(&[0, 1, 2]);
    }

    #[test]
    fn spec_constants() {
        assert_eq!(METADATA_END, b';');
        assert_eq!(KEY_SEPARATOR, b':');
        assert_eq!(KEY_VALUE_SEPARATOR, b'=');
        assert_eq!(MIN_SCALE, 1);
        assert_eq!(MAX_SCALE, 7);
        assert_eq!(MAX_WIDTH, 7);
        assert_eq!(MAX_FRACTION, 15);
        assert_eq!(MAX_TEXT_BYTES, 4096);
    }
}
