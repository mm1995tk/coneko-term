//! base64（RFC 4648 の 4 章）。OSC・APC の中身に、任意のバイト列を書くために使われる。

/// 6 ビットの値 0〜63 に当たる字。
pub const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// 詰め物の字。
pub const PAD: u8 = b'=';

/// `data` を base64 にして書く。4 字に満たない終わりには詰め物を付ける。
pub fn write_base64(out: &mut impl Extend<u8>, data: &[u8]) {
    write_base64_unpadded(out, data);
    let padding = data.len().next_multiple_of(3) - data.len();
    out.extend(core::iter::repeat_n(PAD, padding));
}

/// `data` を、詰め物の無い base64 にして書く（RFC 4648 の 3.2 節。使う仕様が詰め物を省くと決めているとき）。
pub fn write_base64_unpadded(out: &mut impl Extend<u8>, data: &[u8]) {
    let (groups, rest) = data.as_chunks();
    for &[a, b, c] in groups {
        out.extend([
            digit(a >> 2),
            digit(a << 4 | b >> 4),
            digit(b << 2 | c >> 6),
            digit(c),
        ]);
    }
    let mut rest = rest.iter().copied();
    if let Some(a) = rest.next() {
        match rest.next() {
            Some(b) => out.extend([digit(a >> 2), digit(a << 4 | b >> 4), digit(b << 2)]),
            None => out.extend([digit(a >> 2), digit(a << 4)]),
        }
    }
}

/// `bits` の下の 6 ビットに当たる字。
fn digit(bits: u8) -> u8 {
    ALPHABET[usize::from(bits & 0b11_1111)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::written;

    #[test]
    fn base64_is_written() {
        // RFC 4648 の 10 章の例
        for (data, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(
                written(|out| write_base64(out, data.as_bytes())),
                expected.as_bytes()
            );
            assert_eq!(
                written(|out| write_base64_unpadded(out, data.as_bytes())),
                expected.trim_end_matches('=').as_bytes()
            );
        }
        assert_eq!(written(|out| write_base64(out, &[0xfb, 0xff])), b"+/8=");
    }
}
