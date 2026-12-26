//! kitty の色の設定と問い合わせ（kitty の文書「Setting and querying colors」の節、
//! <https://sw.kovidgoyal.net/kitty/color-stack/>）の値。
//!
//! 列は `OSC 21 ; キー=値 ; キー=値 … ST`（[`super::OperatingSystemCommand::ColourControl`]）。値が [`QUERY`] なら
//! 問い合わせ、空なら動的な色にする、`=` の無いキーだけなら既定に戻す。問い合わせの返答は同じキーに色を
//! 書いたもの。知らないキーには、キーを詰め物なしの base64 にした値で `unknown=…` と答える。
//!
//! 色の値の書き方（`rgb:`・`#`・`rgbi:`・名前と、`@` の不透明度）は [`EncodedColour`] で読む。名前の色の値は
//! [`super::colour_name`] にある。色を積む・戻す OSC 30001・30101 は [`super::OperatingSystemCommand`] にある。

use super::colour_name::named_colour;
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

/// OSC 21 の項目 1 つが求めること。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation<'a> {
    /// `=` が無い。既定に戻す。
    Reset,

    /// 値が空。動的な色にする。
    SetDynamic,

    /// 値が [`QUERY`]。問い合わせる。
    Query,

    /// 色を決める。値は書かれたままの色の指定で、[`EncodedColour::parse`] で読む。
    Set(&'a [u8]),
}

/// OSC 21 の項目 1 つを、キーと、求めることに分ける。
pub fn split_item(item: &[u8]) -> (&[u8], Operation<'_>) {
    let Some(separator) = item.iter().position(|&b| b == KEY_VALUE_SEPARATOR) else {
        return (item, Operation::Reset);
    };
    let operation = match &item[separator + 1..] {
        [] => Operation::SetDynamic,
        [QUERY] => Operation::Query,
        value => Operation::Set(value),
    };
    (&item[..separator], operation)
}

/// 色の指定（仕様の「Color value encoding」）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EncodedColour {
    /// 色の値。
    pub value: ColourValue,

    /// `@` に続く不透明度。書かれたままの値で、0〜1 に切り詰めていない（仕様は、負の値に別の意味を持たせてもよいと
    /// する）。書いていなければ `None`。
    pub alpha: Option<f64>,
}

/// 色の値。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColourValue {
    /// `rgb:r/g/b`。赤・緑・青。
    Scaled([ScaledComponent; 3]),

    /// `#rgb`。赤・緑・青の 16 ビットの値。書いた桁が 4 桁より少なければ、値の上位の桁になる。
    Bits16([u16; 3]),

    /// `rgbi:r/g/b`。赤・緑・青の、0〜1 の強さ。範囲の外の値は切り詰めてある。
    Intensity([f64; 3]),

    /// 名前。値は、その色の赤・緑・青。
    Named([u8; 3]),
}

/// `rgb:` の値 1 つ。強さは [`max`](Self::max) に対する `value` の割合。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScaledComponent {
    /// 値。
    pub value: u16,

    /// 書いた桁の数で書ける最大の値（1 桁なら 0xF、4 桁なら 0xFFFF）。
    pub max: u16,
}

impl EncodedColour {
    /// 色の指定を読む。`rgb:`・`#`・`rgbi:` の後ろや `@` の後ろが仕様の形でなければ `None`。
    /// 仕様に無い名前も `None`。
    pub fn parse(specification: &[u8]) -> Option<Self> {
        let (value, alpha) = match specification.iter().position(|&b| b == b'@') {
            Some(at) => (&specification[..at], Some(real(&specification[at + 1..])?)),
            None => (specification, None),
        };

        let value = if let Some(components) = strip_prefix_ignore_case(value, b"rgb:") {
            ColourValue::Scaled(three(components.split(|&b| b == b'/'), |digits| {
                Some(ScaledComponent {
                    value: hexadecimal(digits)?,
                    max: u16::MAX >> (16 - 4 * digits.len()),
                })
            })?)
        } else if let Some(components) = strip_prefix_ignore_case(value, b"rgbi:") {
            ColourValue::Intensity(three(components.split(|&b| b == b'/'), |component| {
                Some(real(component)?.clamp(0.0, 1.0))
            })?)
        } else if let Some(digits) = value.strip_prefix(b"#") {
            if digits.is_empty() || !digits.len().is_multiple_of(3) {
                return None;
            }
            ColourValue::Bits16(three(digits.chunks(digits.len() / 3), |digits| {
                Some(hexadecimal(digits)? << (16 - 4 * digits.len()))
            })?)
        } else {
            ColourValue::Named(named_colour(value)?)
        };
        Some(Self { value, alpha })
    }
}

/// ちょうど 3 つの値を読む。
fn three<'a, T>(
    mut parts: impl Iterator<Item = &'a [u8]>,
    read: impl Fn(&'a [u8]) -> Option<T>,
) -> Option<[T; 3]> {
    let values = [
        read(parts.next()?)?,
        read(parts.next()?)?,
        read(parts.next()?)?,
    ];
    parts.next().is_none().then_some(values)
}

fn strip_prefix_ignore_case<'a>(text: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    let (head, rest) = text.split_at_checked(prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then_some(rest)
}

/// 1〜4 桁の 16 進数。
fn hexadecimal(digits: &[u8]) -> Option<u16> {
    if !(1..=4).contains(&digits.len()) {
        return None;
    }
    digits.iter().try_fold(0, |value, &digit| {
        let digit = char::from(digit).to_digit(16)?;
        Some(value << 4 | u16::try_from(digit).ok()?)
    })
}

/// 符号・小数点・指数を付けられる 10 進の実数。`inf` や `nan` は読めない。
fn real(text: &[u8]) -> Option<f64> {
    let digits = text
        .iter()
        .all(|b| matches!(b, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E'));
    let text = core::str::from_utf8(text).ok()?;
    digits.then(|| text.parse().ok()).flatten()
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
    fn items_are_split() {
        for (item, key, operation) in [
            (&b"cursor"[..], &b"cursor"[..], Operation::Reset),
            (b"cursor=", b"cursor", Operation::SetDynamic),
            (b"7=?", b"7", Operation::Query),
            (b"7=??", b"7", Operation::Set(b"??")),
            (b"7=red", b"7", Operation::Set(b"red")),
        ] {
            assert_eq!(split_item(item), (key, operation));
        }
    }

    #[test]
    fn colours_are_parsed() {
        let scaled = |max, values: [u16; 3]| {
            ColourValue::Scaled(values.map(|value| ScaledComponent { value, max }))
        };
        for (text, value, alpha) in [
            (&b"rgb:F/8/0"[..], scaled(0xF, [0xF, 8, 0]), None),
            (
                b"RGB:ffff/0/1",
                ColourValue::Scaled([
                    ScaledComponent {
                        value: 0xFFFF,
                        max: 0xFFFF,
                    },
                    ScaledComponent { value: 0, max: 0xF },
                    ScaledComponent { value: 1, max: 0xF },
                ]),
                None,
            ),
            (b"#3a7", ColourValue::Bits16([0x3000, 0xA000, 0x7000]), None),
            (
                b"#aabbcc@.5",
                ColourValue::Bits16([0xAA00, 0xBB00, 0xCC00]),
                Some(0.5),
            ),
            (
                b"rgbi:2/-1/5e-1",
                ColourValue::Intensity([1.0, 0.0, 0.5]),
                None,
            ),
            (b"Red@-1", ColourValue::Named([0xFF, 0, 0]), Some(-1.0)),
        ] {
            assert_eq!(
                EncodedColour::parse(text),
                Some(EncodedColour { value, alpha })
            );
        }
        for text in [
            &b"#"[..],
            b"#abcd",
            b"#1234567890123",
            b"#123456789012345",
            b"#ggg",
            b"rgb:1/2",
            b"rgb:1/2/3/4",
            b"rgb:12345/0/0",
            b"rgb://",
            b"rgbi:nan/0/0",
            b"rgbi:inf/0/0",
            b"rgbi:0/0",
            b"red@",
            b"red@x",
            b"nonsense",
        ] {
            assert_eq!(EncodedColour::parse(text), None, "{text:?}");
        }
    }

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
