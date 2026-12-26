//! kitty の色の設定と問い合わせ（kitty の文書「Setting and querying colors」の節、
//! <https://sw.kovidgoyal.net/kitty/color-stack/>）の値。
//!
//! 列は `OSC 21 ; キー=値 ; キー=値 … ST`（[`super::OperatingSystemCommand::ColourControl`]）。値が [`QUERY`] なら
//! 問い合わせ、空なら動的な色にする、`=` の無いキーだけなら既定に戻す。問い合わせの返答は同じキーに色を
//! 書いたもの。知らないキーには、キーを詰め物なしの base64 にした値で `unknown=…` と答える。
//!
//! 色の値の書き方（`rgb:`・`#`・`rgbi:`・名前と、`@` の不透明度）は xterm の色の書き方と一緒に端末の側が
//! 扱うので、ここでは持たない。色を積む・戻す OSC 30001・30101 は [`super::OperatingSystemCommand`] にある。

use super::OperatingSystemCommand;
use crate::spec::rfc4648::write_base64_unpadded;
use crate::spec::xterm::{write_osc, OscTerminator};
use crate::support::WriteSequence;

/// `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b';';

/// キーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

/// 値の代わりに書くと問い合わせになる字。
pub const QUERY: u8 = b'?';

/// 知らないキーへの返答のキー。
pub const UNKNOWN_KEY: &str = "unknown";

name_enum! {
    /// 名前で書く色のキー。
    pub enum NamedColourKey {
        /// `foreground`。文字の前景の色。
        Foreground = "foreground",
        /// `background`。文字の背景の色。
        Background = "background",
        /// `selection_background`。選んだ範囲の背景の色。
        SelectionBackground = "selection_background",
        /// `selection_foreground`。選んだ範囲の前景の色。
        SelectionForeground = "selection_foreground",
        /// `cursor`。カーソルの色。
        Cursor = "cursor",
        /// `cursor_text`。カーソルの下の字の色。
        CursorText = "cursor_text",
        /// `visual_bell`。目で見るベルの色。
        VisualBell = "visual_bell",
    }
    "キー"
}

/// 色の表の番号の最大。キーは 10 進の番号（0〜255）でも書ける。
pub const MAX_PALETTE_INDEX: u8 = 255;

/// 透明にする背景の色のキーの接頭辞。後ろに 1〜[`TRANSPARENT_BACKGROUND_COUNT`] の番号を付ける。
pub const TRANSPARENT_BACKGROUND_PREFIX: &str = "transparent_background_color";

/// 透明にする背景の色の数。
pub const TRANSPARENT_BACKGROUND_COUNT: u8 = 7;

/// OSC 21 のキー。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColourKey {
    /// 名前で書くキー。
    Named(NamedColourKey),
    /// 色の表の番号（0〜[`MAX_PALETTE_INDEX`]）。仕様で、動的な色（空の値）にはできない。
    Palette(u8),
    /// 透明にする背景の色（`transparent_background_color1`〜`7`）。値は 1〜[`TRANSPARENT_BACKGROUND_COUNT`]。
    TransparentBackground(u8),
}

impl<'a> TryFrom<&'a [u8]> for ColourKey {
    type Error = &'a [u8];

    /// OSC 21 のキーを読む。定義にないキーなら元のバイト列を返す。
    ///
    /// 番号は 10 進の数字だけの並びで、0 を前に付けたもの（`007`・`transparent_background_color01` など）も、
    /// 値が範囲の中なら受ける。符号（`+`）は受けない。
    fn try_from(key: &'a [u8]) -> Result<Self, Self::Error> {
        if let Ok(named) = NamedColourKey::try_from(key) {
            return Ok(Self::Named(named));
        }
        if let Some(index) = decimal_u8(key) {
            return Ok(Self::Palette(index));
        }
        key.strip_prefix(TRANSPARENT_BACKGROUND_PREFIX.as_bytes())
            .and_then(decimal_u8)
            .filter(|n| (1..=TRANSPARENT_BACKGROUND_COUNT).contains(n))
            .map(Self::TransparentBackground)
            .ok_or(key)
    }
}

/// 10 進の数字だけの並びを読む。空、数字以外を含む、255 を超えるなら `None`。
fn decimal_u8(digits: &[u8]) -> Option<u8> {
    if digits.is_empty() {
        return None;
    }
    let mut value = 0u8;
    for &digit in digits {
        if !digit.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(digit - b'0')?;
    }
    Some(value)
}

/// 問い合わせのキー 1 つへの答え。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer<'a, C> {
    /// 知っているキー。
    Colour {
        /// 問い合わせに書かれたキー。
        key: &'a [u8],

        /// 色の値。決まった値が無ければ `None`。書き方は、仕様が決めたもの（`rgb:`・`#` など）から使う側が選ぶ。
        colour: Option<C>,
    },

    /// 知らないキー。書かれたキーを base64 にして返す。
    Unknown(&'a [u8]),
}

/// 問い合わせへの返答（`OSC 21 ; キー=色 ; unknown=… ST`）を書く。`answers` は、問い合わせのキーと同じ順に並べる。
pub fn write_query_reply<'a, C: WriteSequence>(
    out: &mut impl Extend<u8>,
    answers: impl IntoIterator<Item = Answer<'a, C>>,
    terminator: OscTerminator,
) {
    write_osc(
        out,
        OperatingSystemCommand::ColourControl,
        terminator,
        |out| {
            for (i, answer) in answers.into_iter().enumerate() {
                if i > 0 {
                    out.extend([KEY_SEPARATOR]);
                }
                match answer {
                    Answer::Colour { key, colour } => {
                        out.extend(key.iter().copied());
                        out.extend([KEY_VALUE_SEPARATOR]);
                        if let Some(colour) = colour {
                            colour.write(out);
                        }
                    }
                    Answer::Unknown(key) => {
                        out.extend(UNKNOWN_KEY.bytes());
                        out.extend([KEY_VALUE_SEPARATOR]);
                        write_base64_unpadded(out, key);
                    }
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_names;

    #[test]
    fn names_match_the_fixed_lists() {
        check_names(
            &[
                "foreground",
                "background",
                "selection_background",
                "selection_foreground",
                "cursor",
                "cursor_text",
                "visual_bell",
            ],
            &["Foreground", "fg", "transparent_background_color"],
            |b| NamedColourKey::try_from(b).map(NamedColourKey::name),
        );
    }

    #[test]
    fn query_replies_are_written() {
        use crate::spec::xterm::RgbSpecification;

        let answers = [
            Answer::Colour {
                key: b"foreground",
                colour: Some(RgbSpecification::Bits8([0xff, 0, 0x0a])),
            },
            Answer::Colour {
                key: b"cursor_text",
                colour: None,
            },
            Answer::Unknown(b"nonsense"),
            Answer::Colour {
                key: b"007",
                colour: Some(RgbSpecification::Bits16([1, 2, 3])),
            },
        ];
        assert_eq!(
            crate::test_support::written(|out| write_query_reply(out, answers, OscTerminator::St)),
            b"\x1b]21;foreground=rgb:ff/00/0a;cursor_text=;unknown=bm9uc2Vuc2U;007=rgb:0001/0002/0003\x1b\\"
        );
    }

    #[test]
    fn spec_constants() {
        assert_eq!(KEY_SEPARATOR, b';');
        assert_eq!(KEY_VALUE_SEPARATOR, b'=');
        assert_eq!(QUERY, b'?');
        assert_eq!(UNKNOWN_KEY, "unknown");
        assert_eq!(MAX_PALETTE_INDEX, 255);
        assert_eq!(
            TRANSPARENT_BACKGROUND_PREFIX,
            "transparent_background_color"
        );
        assert_eq!(TRANSPARENT_BACKGROUND_COUNT, 7);
    }

    #[test]
    fn colour_keys_match_literal_values() {
        let cases: &[(&[u8], ColourKey)] = &[
            (b"foreground", ColourKey::Named(NamedColourKey::Foreground)),
            (b"0", ColourKey::Palette(0)),
            (b"255", ColourKey::Palette(255)),
            (b"007", ColourKey::Palette(7)),
            (b"0000000000255", ColourKey::Palette(255)),
            (
                b"transparent_background_color1",
                ColourKey::TransparentBackground(1),
            ),
            (
                b"transparent_background_color2",
                ColourKey::TransparentBackground(2),
            ),
            (
                b"transparent_background_color3",
                ColourKey::TransparentBackground(3),
            ),
            (
                b"transparent_background_color4",
                ColourKey::TransparentBackground(4),
            ),
            (
                b"transparent_background_color5",
                ColourKey::TransparentBackground(5),
            ),
            (
                b"transparent_background_color6",
                ColourKey::TransparentBackground(6),
            ),
            (
                b"transparent_background_color7",
                ColourKey::TransparentBackground(7),
            ),
            (
                b"transparent_background_color01",
                ColourKey::TransparentBackground(1),
            ),
        ];
        for &(bytes, expected) in cases {
            assert_eq!(ColourKey::try_from(bytes), Ok(expected), "{bytes:?}");
        }

        let invalid: &[&[u8]] = &[
            b"256",
            b"1000",
            b"",
            b"-1",
            b"+1",
            b" 1",
            b"1 ",
            b"0x1",
            b"99999999999999999999",
            b"transparent_background_color0",
            b"transparent_background_color8",
            b"transparent_background_color",
            b"transparent_background_color+1",
            b"Transparent_background_color1",
            b"transparent_background_color\xff",
            b"foreground\xff",
        ];
        for &bytes in invalid {
            assert_eq!(ColourKey::try_from(bytes), Err(bytes), "{bytes:?}");
        }

        for n in 0u32..=999 {
            // 末尾から書き、先頭のゼロを付けない。
            let mut digits = [0; 3];
            let mut start = digits.len();
            let mut remaining = n;
            loop {
                start -= 1;
                digits[start] = b'0' + (remaining % 10) as u8;
                remaining /= 10;
                if remaining == 0 {
                    break;
                }
            }
            let expected = if n <= 255 {
                Some(ColourKey::Palette(n as u8))
            } else {
                None
            };
            assert_eq!(ColourKey::try_from(&digits[start..]).ok(), expected, "{n}");
        }
    }
}
