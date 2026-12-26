//! 色の文字列表現を RGB に変換する。

use super::Rgb;

/// 色の値の書き方（`rgb:`・`#`・`rgbi:`・名前。`@不透明度` は読み捨てる）を RGB にする。読めなければ `None`。
///
/// - `rgb:r/g/b`: 1〜4 桁の 16 進数を、桁の数の最大値に対する割合で 8 ビットにする。
/// - `#rgb`（3・6・9・12 桁）: 書いた桁を 16 ビットの値の上位ビットとして読む（`#3a7` は `#3000a0007000`）。
/// - `rgbi:r/g/b`: 0〜1 の実数（範囲の外は切り詰める）。
/// - 名前: X11 の色の一部。
///
/// 大文字小文字は区別しない。`@` の後ろが数として読めなければ、全体を読めないとする。
pub fn parse_spec(spec: &[u8]) -> Option<Rgb> {
    let s = match spec.iter().position(|&b| b == b'@') {
        Some(at) => {
            real(&spec[at + 1..])?;
            &spec[..at]
        }
        None => spec,
    };
    if let Some(rest) = strip_prefix_ignore_case(s, b"rgb:") {
        let mut it = rest.split(|&b| b == b'/');
        let (r, g, b) = (it.next()?, it.next()?, it.next()?);
        if it.next().is_some() {
            return None;
        }
        return Some([scale_hex(r)?, scale_hex(g)?, scale_hex(b)?]);
    }
    if let Some(rest) = s.strip_prefix(b"#") {
        let n = rest.len();
        if n == 0 || n % 3 != 0 || n > 12 {
            return None;
        }
        let d = n / 3;
        return Some([
            top_byte(&rest[..d])?,
            top_byte(&rest[d..2 * d])?,
            top_byte(&rest[2 * d..])?,
        ]);
    }
    if let Some(rest) = strip_prefix_ignore_case(s, b"rgbi:") {
        let mut it = rest.split(|&b| b == b'/');
        let mut out = [0u8; 3];
        for o in &mut out {
            *o = (real(it.next()?)?.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        return it.next().is_none().then_some(out);
    }
    NAMES
        .iter()
        .find(|(n, _)| n.as_bytes().eq_ignore_ascii_case(s))
        .map(|(_, c)| *c)
}

fn strip_prefix_ignore_case<'a>(s: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    let (head, rest) = s.split_at_checked(prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then_some(rest)
}

/// 符号・小数点・指数を付けられる 10 進の実数。`inf` や `nan` は読めない。
fn real(s: &[u8]) -> Option<f64> {
    let digits = s
        .iter()
        .all(|b| matches!(b, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E'));
    let text = std::str::from_utf8(s).ok()?;
    digits.then(|| text.parse().ok()).flatten()
}

/// 1 から 4 桁の 16 進数を、16 ビットの値の上位 8 ビットにする（足りない桁は下に 0）。
fn top_byte(s: &[u8]) -> Option<u8> {
    let v = hex(s)? << (16 - 4 * s.len());
    Some((v >> 8) as u8)
}

/// 1 から 4 桁の 16 進数を 8 ビットにする。
fn scale_hex(s: &[u8]) -> Option<u8> {
    let v = hex(s)?;
    let max = (1u32 << (4 * s.len())) - 1;
    Some(((v * 255 + max / 2) / max) as u8)
}

/// 1 から 4 桁の 16 進数。
fn hex(s: &[u8]) -> Option<u32> {
    if s.is_empty() || s.len() > 4 {
        return None;
    }
    s.iter().try_fold(0u32, |v, &b| {
        let d = (b as char).to_digit(16)?;
        Some(v << 4 | d)
    })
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
