//! 色の文字列表現を RGB に変換する。

use super::Rgb;
use terminal_specs::spec::kitty::colour::{ColourValue, EncodedColour, ScaledComponent};

/// 色の指定（`rgb:`・`#`・`rgbi:`・名前）を、1 つの値が 8 ビットの RGB にする。読めなければ `None`。
///
/// 書き方は [`EncodedColour`] で読む。不透明度は使わない。名前は、X11 の色の一部だけを受ける。
pub fn parse_spec(spec: &[u8]) -> Option<Rgb> {
    match EncodedColour::parse(spec)?.value {
        ColourValue::Scaled(components) => {
            Some(components.map(|ScaledComponent { value, max }| {
                let (value, max) = (u32::from(value), u32::from(max));
                ((value * 255 + max / 2) / max) as u8
            }))
        }
        ColourValue::Bits16(components) => Some(components.map(|value| (value >> 8) as u8)),
        ColourValue::Intensity(components) => {
            Some(components.map(|value| (value * 255.0).round() as u8))
        }
        ColourValue::Name(name) => NAMES
            .iter()
            .find(|(n, _)| n.as_bytes().eq_ignore_ascii_case(name))
            .map(|(_, c)| *c),
    }
}

/// 受け付ける色の名前（X11 の色の一部。大文字小文字は区別しない）。
const NAMES: &[(&str, Rgb)] = &[
    ("black", [0, 0, 0]),
    ("white", [255, 255, 255]),
    ("red", [255, 0, 0]),
    ("green", [0, 255, 0]),
    ("blue", [0, 0, 255]),
    ("yellow", [255, 255, 0]),
    ("cyan", [0, 255, 255]),
    ("magenta", [255, 0, 255]),
    ("gray", [190, 190, 190]),
    ("grey", [190, 190, 190]),
    ("orange", [255, 165, 0]),
    ("purple", [160, 32, 240]),
    ("brown", [165, 42, 42]),
    ("pink", [255, 192, 203]),
    ("navy", [0, 0, 128]),
    ("gold", [255, 215, 0]),
    ("maroon", [176, 48, 96]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_specs() {
        for (spec, rgb) in [
            (&b"rgb:ff/80/00"[..], [255, 128, 0]),
            (b"rgb:ffff/0000/8080", [255, 0, 128]),
            (b"RGB:F/8/0", [255, 136, 0]),
            (b"rgb:1/2/3", [0x11, 0x22, 0x33]),
            (b"#abc", [0xa0, 0xb0, 0xc0]),
            (b"#aabbcc", [0xaa, 0xbb, 0xcc]),
            (b"#AAABBBCCC", [0xaa, 0xbb, 0xcc]),
            (b"#aaabbbccc", [0xaa, 0xbb, 0xcc]),
            (b"#3000a0007000", [0x30, 0xa0, 0x70]),
            (b"rgbi:1.0/0.5/0", [255, 128, 0]),
            (b"RGBI:2/-1/0", [255, 0, 0]),
            (b"rgbi:2/-1/0", [255, 0, 0]),
            (b"rgbi:1e999/0/0", [255, 0, 0]),
            (b"RED@0.5", [255, 0, 0]),
            (b"Maroon", [176, 48, 96]),
            (b"grey", [190, 190, 190]),
        ] {
            assert_eq!(parse_spec(spec), Some(rgb), "{spec:?}");
        }
        for spec in [
            &b""[..],
            b"#",
            b"#abcd",
            b"#1234567890123",
            b"#ggg",
            b"rgb:1/2/3/4",
            b"rgb:1/2",
            b"rgb:12345/0/0",
            b"rgb://",
            b"rgbi:nan/0/0",
            b"rgbi:inf/0/0",
            b"red@inf",
            b"rgbi:0/0",
            b"rgbi:0/0/0/0",
            b"red@",
            b"red@x",
            b"red@\xff",
            b"r\xffd",
            b"nonsense",
        ] {
            assert_eq!(parse_spec(spec), None, "{spec:?}");
        }
    }

    #[test]
    fn short_hash_is_the_top_bits_of_the_long_form() {
        assert_eq!(parse_spec(b"#3a7"), parse_spec(b"#3000a0007000"));
    }
}
