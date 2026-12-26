//! 色の値の書き方（`rgb:`・`#`・`rgbi:`・名前・`oklch(…)`・`lab(…)`）を読んで RGB にする。仕様より緩い書き方も、kitty に合わせて受ける。

use super::Rgb;
use crate::support::color_space;
use terminal_specs::spec::kitty::colour::{ColourValue, EncodedColour, ScaledComponent};

/// 色の指定（`rgb:`・`#`・`rgbi:`・名前）を、1 つの値が 8 ビットの RGB にする。読めなければ `None`。
///
/// 書き方は [`EncodedColour`] で読む。不透明度は使わない。仕様に無い次の書き方も、kitty に合わせて受ける。
///
/// - 前後の空白と、空白に続く注釈（`#` の書き方なら最初の空白から後ろ、ほかは最初の `#` から後ろ）を無視する。
/// - `rgb:`・`rgbi:` の空の値と、4 つ目からの値を無視する。
/// - `rgb:` の 5 桁以上の値は、上の 2 桁だけを使う。
/// - `rgbi:` の `inf` を 1、`-inf` を 0 として読む。
/// - `oklch(明度 彩度 色相)` と `lab(明度 a b)`（CSS の書き方。値は空白か `,` で区切る）。
pub fn parse_spec(spec: &[u8]) -> Option<Rgb> {
    let spec = without_comment(spec);
    let Some(colour) = EncodedColour::parse(spec) else {
        return lenient(spec);
    };
    match colour.value {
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
        ColourValue::Named(colour) => Some(colour),
    }
}

/// 前後の空白と注釈を取り除く。
fn without_comment(spec: &[u8]) -> &[u8] {
    let spec = spec.trim_ascii();
    let comment = if spec.starts_with(b"#") { b' ' } else { b'#' };
    spec.split(|&b| b == comment)
        .next()
        .unwrap_or_default()
        .trim_ascii()
}

/// 仕様の形でない `rgb:`・`rgbi:` の値と、`oklch(…)`・`lab(…)` を読む。
fn lenient(spec: &[u8]) -> Option<Rgb> {
    let spec = std::str::from_utf8(spec).ok()?.to_ascii_lowercase();
    if let Some(values) = arguments(&spec, "oklch") {
        let [lightness, chroma, hue] = numbers(values, 100.0)?;
        return Some(color_space::oklch_to_rgb(lightness, chroma, hue));
    }
    if let Some(values) = arguments(&spec, "lab") {
        let [lightness, a, b] = numbers(values, 1.0)?;
        return Some(color_space::lab_to_rgb(lightness, a, b));
    }
    let (kind, components) = spec.split_once(':')?;
    let read = match kind {
        "rgb" => leading_digits,
        "rgbi" => intensity,
        _ => return None,
    };
    let mut components = components.split('/').filter(|c| !c.is_empty()).map(read);
    Some([
        components.next()??,
        components.next()??,
        components.next()??,
    ])
}

/// `name(…)` の括弧の中。
fn arguments<'a>(spec: &'a str, name: &str) -> Option<&'a str> {
    spec.strip_prefix(name)?
        .strip_prefix('(')?
        .strip_suffix(')')
}

/// 空白か `,` で区切った 3 つの数。4 つ目からは無視する。`%` の付いた数は `percent` で割る。
fn numbers(text: &str, percent: f64) -> Option<[f64; 3]> {
    let mut numbers =
        text.split([' ', ','])
            .filter(|n| !n.is_empty())
            .map(|n| match n.strip_suffix('%') {
                Some(n) => n.parse::<f64>().map(|n| n / percent),
                None => n.parse(),
            });
    Some([
        numbers.next()?.ok()?,
        numbers.next()?.ok()?,
        numbers.next()?.ok()?,
    ])
}

/// 16 進数の上の 2 桁。1 桁なら、同じ桁を 2 つ並べた値にする。
fn leading_digits(text: &str) -> Option<u8> {
    let mut digits = text.chars().map(|c| c.to_digit(16));
    let high = digits.next()??;
    let low = digits.next().unwrap_or(Some(high))?;
    u8::try_from(high << 4 | low).ok()
}

fn intensity(text: &str) -> Option<u8> {
    let value: f64 = text.trim_start().parse().ok()?;
    (!value.is_nan()).then(|| (value.clamp(0.0, 1.0) * 255.0).round() as u8)
}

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
            (b"Dark Green", [0, 100, 0]),
            // 前後の空白と注釈
            (b" red\t", [255, 0, 0]),
            (b"red # comment", [255, 0, 0]),
            (b"rgb:1/2/3#comment", [0x11, 0x22, 0x33]),
            (b"#aabbcc comment", [0xaa, 0xbb, 0xcc]),
            // 空の値・余分な値・長い値
            (b"rgb:/1//2/3/", [0x11, 0x22, 0x33]),
            (b"rgb:1/2/3/4", [0x11, 0x22, 0x33]),
            (b"RGB:12345/0/0", [0x12, 0, 0]),
            (b"rgbi:1/0/0/0", [255, 0, 0]),
            (b"rgbi:inf/-inf/0", [255, 0, 0]),
            (b"oklch(0.5 0.1 200)", [0, 116, 122]),
            (b"OKLCH(50%, 10%, -160, 1)", [0, 116, 122]),
            (b"lab(50 40 -20)", [169, 92, 154]),
            (b"lab(50%,40,-20)", [169, 92, 154]),
        ] {
            assert_eq!(parse_spec(spec), Some(rgb), "{spec:?}");
        }
        for spec in [
            &b""[..],
            b"#",
            b"#abcd",
            b"#1234567890123",
            b"#ggg",
            b"rgb:1/2",
            b"rgb://",
            b"rgb:gg/0/0/0",
            b"red green",
            b"oklch(0.5 0.1)",
            b"oklch(0.5 0.1 200",
            b"oklch 0.5 0.1 200",
            b"lab(50 x 0)",
            b" # red",
            b"rgbi:nan/0/0",
            b"red@inf",
            b"rgbi:0/0",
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
