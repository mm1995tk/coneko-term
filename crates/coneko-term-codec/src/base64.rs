//! base64（標準の字。RFC 4648 の 4 章）の読み書き。
//!
//! 読み方は、受けるものの違う 4 つを持つ。どれも、外から見える挙動を変えないよう、使う所ごとの今の読み方のまま。
//!
//! - [`decode`]: 厳密な読み方（kitty の OSC 5522 など）。詰め物（`=`）は必須、字の間の空白や途中の `=` は読まない。
//! - [`decode_unpadded`]: 詰め物を省いたものも受ける読み方（xterm の OSC 52）。
//! - [`decode_chunked`]: 塊ごとの詰め物（途中の `=`）を受け、最後の詰め物を省いてもよい読み方（kitty の OSC 99）。
//! - [`decode_trailing_padding`]: 詰め物を省いてよく、末尾の `=` が多くても受ける読み方（kitty の OSC 72）。

pub(crate) mod decoder;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// 詰め物の字。
const PAD: u8 = b'=';

/// 字 1 つの値（0〜63）。base64 の字でなければ `None`。
#[inline]
fn value(c: u8) -> Option<u32> {
    Some(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    } as u32)
}

/// base64 にする。詰め物を付ける。
pub fn encode(src: &[u8]) -> String {
    let mut out = String::with_capacity(src.len().div_ceil(3) * 4);
    for c in src.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push(PAD as char);
            }
        }
    }
    out
}

/// 厳密な base64（標準の字、詰め物は必須、字の間の空白や途中の `=` は不可）を戻す。読めなければ `None`。
///
/// kitty の OSC 5522 の仕様: 不正な字を黙って捨ててはいけない。
pub fn decode(src: &[u8]) -> Option<Vec<u8>> {
    if !src.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(src.len() / 4 * 3);
    let last = src.len().saturating_sub(4);
    for (n, quad) in src.chunks(4).enumerate() {
        let pad = if n * 4 == last {
            quad.iter().rev().take_while(|&&b| b == PAD).count()
        } else {
            0
        };
        if pad > 2 {
            return None;
        }
        let mut acc = 0u32;
        for &c in &quad[..4 - pad] {
            acc = acc << 6 | value(c)?;
        }
        acc <<= 6 * pad as u32;
        // 詰め物に隠れたビットは 0 でなければならない。
        if pad > 0 && acc & ((1 << (8 * pad)) - 1) != 0 {
            return None;
        }
        out.extend_from_slice(&acc.to_be_bytes()[1..4 - pad]);
    }
    Some(out)
}

/// [`decode`] と同じだが、詰め物を省いたもの（長さが 4 の倍数でないもの）も受ける。xterm の OSC 52 で、
/// 詰め物を省いて送るプログラムがあるため。
pub fn decode_unpadded(src: &[u8]) -> Option<Vec<u8>> {
    match src.len() % 4 {
        0 => decode(src),
        1 => None,
        n => {
            let mut padded = src.to_vec();
            padded.extend(std::iter::repeat_n(PAD, 4 - n));
            decode(&padded)
        }
    }
}

/// [`decode_unpadded`] と同じだが、末尾の `=` をいくつ付けても受ける（末尾の `=` を全部取ってから読む）。
/// kitty の OSC 72 で、変更の前の読み方（詰め物は省いてよく、多く付いていても読む）を保つため。
pub fn decode_trailing_padding(src: &[u8]) -> Option<Vec<u8>> {
    let end = src.iter().rposition(|&c| c != PAD).map_or(0, |i| i + 1);
    decode_unpadded(&src[..end])
}

/// base64（標準の字、`=` は有っても無くてもよい）を戻す。途中の `=`（塊ごとの詰め物）は、そこで並びが
/// 終わったものとして読む。読めなければ `None`。kitty の OSC 99 で、分けて送られた塊をつなげたものを読むため。
pub fn decode_chunked(src: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(src.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in src {
        if c == PAD {
            // 塊ごとの詰め物。ここで並びが終わるので、溜まりを捨てて続きを新しい並びとして読む。
            if bits >= 6 {
                return None;
            }
            (acc, bits) = (0, 0);
            continue;
        }
        acc = (acc << 6) | value(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    if bits >= 6 {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_writes_padding() {
        assert_eq!(encode(b""), "");
        assert_eq!(encode(b"a"), "YQ==");
        assert_eq!(encode(b"ab"), "YWI=");
        assert_eq!(encode(b"abc"), "YWJj");
        assert_eq!(encode(&[0xfb, 0xff]), "+/8=");
    }

    #[test]
    fn strict_round_trip_and_rejections() {
        for s in ["", "a", "ab", "abc", "abcd", "日本語"] {
            assert_eq!(
                decode(encode(s.as_bytes()).as_bytes()).unwrap(),
                s.as_bytes()
            );
        }
        for bad in [
            "YQ", "YQ=", "Y===", "YQ==YQ==", "YW I=", "YR==", "Y-8=", "====", "YQ=a",
        ] {
            assert_eq!(decode(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn unpadded_accepts_missing_padding() {
        assert_eq!(decode_unpadded(b"YQ").unwrap(), b"a");
        assert_eq!(decode_unpadded(b"YWI").unwrap(), b"ab");
        assert_eq!(decode_unpadded(b"YWJj").unwrap(), b"abc");
        assert_eq!(decode_unpadded(b"YQ==").unwrap(), b"a");
        assert_eq!(decode_unpadded(b"Y"), None);
        assert_eq!(decode_unpadded(b"YR"), None);
        assert_eq!(decode_unpadded(b"Y?"), None);
    }

    #[test]
    fn trailing_padding_accepts_any_number_of_trailing_pads() {
        assert_eq!(decode_trailing_padding(b"YWJj=").unwrap(), b"abc");
        assert_eq!(decode_trailing_padding(b"YQ").unwrap(), b"a");
        assert_eq!(decode_trailing_padding(b"YQ=").unwrap(), b"a");
        assert_eq!(decode_trailing_padding(b"YQ====").unwrap(), b"a");
        assert_eq!(decode_trailing_padding(b"").unwrap(), b"");
        assert_eq!(decode_trailing_padding(b"====").unwrap(), b"");
        assert_eq!(decode_trailing_padding(b"Y"), None);
        assert_eq!(decode_trailing_padding(b"YQ=a"), None);
        assert_eq!(decode_trailing_padding(b"Y?"), None);
        // ほかの読み方との違い
        assert_eq!(decode_unpadded(b"YWJj="), None);
    }

    #[test]
    fn chunked_accepts_padding_between_chunks() {
        assert_eq!(decode_chunked(b"YQ==YWI=").unwrap(), b"aab");
        assert_eq!(decode_chunked(b"YQ").unwrap(), b"a");
        assert_eq!(decode_chunked(b"YWJj").unwrap(), b"abc");
        assert_eq!(decode_chunked(b"").unwrap(), b"");
        // 6 ビット以上が余る（字が 1 つだけ）
        assert_eq!(decode_chunked(b"Y"), None);
        assert_eq!(decode_chunked(b"Y=YQ"), None);
        assert_eq!(decode_chunked(b"YQ ="), None);
    }
}
