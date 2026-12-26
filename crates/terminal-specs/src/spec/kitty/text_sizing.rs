//! kitty の字の大きさ（kitty の文書「The text sizing protocol」、
//! <https://sw.kovidgoyal.net/kitty/text-sizing-protocol/>）の値。
//!
//! 列は `OSC 66 ; メタデータ ; 字 ST`（[`super::OperatingSystemCommand::TextSizing`]）。メタデータは `キー=値` を
//! `:` で区切った並び。省略時の値（`s` は 1、ほかは 0）は doc コメントに書くだけで、値としては持たない。

use super::OperatingSystemCommand;
use crate::spec::ecma48::write_decimal;
use crate::spec::xterm::{write_osc, OscTerminator};

/// メタデータと字の区切り。
pub const METADATA_END: u8 = b';';

/// メタデータの `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b':';

/// メタデータのキーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

byte_enum! {
    /// メタデータのキー。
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

/// メタデータの 1 項目。値は範囲の中にある。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metadata {
    /// `s`。全体の倍率。
    Scale(u8),

    /// `w`。幅のセルの数。
    Width(u8),

    /// `n`。分数の倍率の分子。
    Numerator(u8),

    /// `d`。分数の倍率の分母。
    Denominator(u8),

    /// `v`。縦の寄せ方。
    VerticalAlignment(VerticalAlignment),

    /// `h`。横の寄せ方。
    HorizontalAlignment(HorizontalAlignment),
}

impl Metadata {
    /// キーと値を項目にする。値が範囲の外なら `None`。
    ///
    /// 範囲の外の値をどう扱うかと、数の書き方（先頭の `+` や `0`）をどこまで受けるかは仕様に無いので、呼ぶ側が決める。
    pub fn new(key: MetadataKey, value: u32) -> Option<Self> {
        let within = |min: u32, max: u32| {
            let value = (min..=max).contains(&value).then_some(value)?;
            u8::try_from(value).ok()
        };
        match key {
            MetadataKey::Scale => within(MIN_SCALE, MAX_SCALE).map(Self::Scale),
            MetadataKey::Width => within(0, MAX_WIDTH).map(Self::Width),
            MetadataKey::Numerator => within(0, MAX_FRACTION).map(Self::Numerator),
            MetadataKey::Denominator => within(0, MAX_FRACTION).map(Self::Denominator),
            MetadataKey::VerticalAlignment => VerticalAlignment::try_from(value)
                .ok()
                .map(Self::VerticalAlignment),
            MetadataKey::HorizontalAlignment => HorizontalAlignment::try_from(value)
                .ok()
                .map(Self::HorizontalAlignment),
        }
    }
}

/// 分数の倍率の分子と分母の組が正しいか。分母は、0 でなければ分子より大きくなければならない。
pub const fn is_valid_fraction(numerator: u8, denominator: u8) -> bool {
    denominator == 0 || denominator > numerator
}

/// OSC 66 の Pt を、メタデータと字に分ける。区切りが無ければ `None`。
pub fn split_text(pt: &[u8]) -> Option<(&[u8], &[u8])> {
    let separator = pt.iter().position(|&b| b == METADATA_END)?;
    Some((&pt[..separator], &pt[separator + 1..]))
}

/// 大きさを決めた字（`OSC 66 ; キー=値 … ; 字 終わり`）を書く。
///
/// `metadata` は渡した順に書く。省略時の値と同じキーを書くかは、呼ぶ側が決める。`text` は [`MAX_TEXT_BYTES`] 以下で、
/// 制御文字を含まないものにする。
pub fn write_sized_text(
    out: &mut impl Extend<u8>,
    metadata: impl IntoIterator<Item = (MetadataKey, u32)>,
    text: &str,
    terminator: OscTerminator,
) {
    let number = OperatingSystemCommand::TextSizing;
    write_osc(out, number, terminator, |out| {
        for (i, (key, value)) in metadata.into_iter().enumerate() {
            if i > 0 {
                out.extend([KEY_SEPARATOR]);
            }
            out.extend([key.into(), KEY_VALUE_SEPARATOR]);
            write_decimal(out, value.into());
        }
        out.extend([METADATA_END]);
        out.extend(text.bytes());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{check_bytes, check_numbers, written};

    #[test]
    fn metadata_values_stay_in_range() {
        for (key, min, max) in [
            (MetadataKey::Scale, 1, 7),
            (MetadataKey::Width, 0, 7),
            (MetadataKey::Numerator, 0, 15),
            (MetadataKey::Denominator, 0, 15),
            (MetadataKey::VerticalAlignment, 0, 2),
            (MetadataKey::HorizontalAlignment, 0, 2),
        ] {
            for value in 0..=300 {
                let within = (min..=max).contains(&value);
                assert_eq!(
                    Metadata::new(key, value).is_some(),
                    within,
                    "{key:?} {value}"
                );
            }
        }
        assert_eq!(
            Metadata::new(MetadataKey::Scale, 2),
            Some(Metadata::Scale(2))
        );
    }

    #[test]
    fn denominator_is_zero_or_above_the_numerator() {
        for (numerator, denominator, valid) in [
            (0, 0, true),
            (3, 0, true),
            (1, 2, true),
            (2, 2, false),
            (3, 2, false),
        ] {
            assert_eq!(is_valid_fraction(numerator, denominator), valid);
        }
    }

    #[test]
    fn text_follows_the_first_separator() {
        assert_eq!(split_text(b"s=2;a;b"), Some((&b"s=2"[..], &b"a;b"[..])));
        assert_eq!(split_text(b"s=2"), None);
    }

    #[test]
    fn sized_text_is_written() {
        let write = |metadata: &[(MetadataKey, u32)]| {
            written(|out| write_sized_text(out, metadata.iter().copied(), "あ", OscTerminator::St))
        };
        assert_eq!(write(&[]), "\x1b]66;;あ\x1b\\".as_bytes());
        assert_eq!(
            write(&[(MetadataKey::Scale, 2), (MetadataKey::Width, 1)]),
            "\x1b]66;s=2:w=1;あ\x1b\\".as_bytes()
        );
    }

    #[test]
    fn bytes_match_the_fixed_lists() {
        check_bytes::<MetadataKey>(b"swndvh");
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
