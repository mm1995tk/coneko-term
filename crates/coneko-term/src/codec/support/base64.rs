//! base64（標準の字。RFC 4648 の 4 章）の読み書き。
//!
//! 一括復号は、各機能が許す詰め物の位置と数に合わせて 4 種類を使い分ける。
//!
//! - [`decode`]: 厳密な読み方（kitty の OSC 5522 など）。詰め物（`=`）は必須、字の間の空白や途中の `=` は読まない。
//! - [`decode_unpadded`]: 詰め物を省いたものも受ける読み方（xterm の OSC 52）。
//! - [`decode_chunked`]: 塊ごとの詰め物（途中の `=`）を受け、最後の詰め物を省いてもよい読み方（kitty の OSC 99）。
//! - `decode_trailing_padding`: 詰め物を省いてよく、末尾の `=` が多くても受ける読み方（kitty の OSC 72）。
//!
//! 画像の分割送信には [`Base64Decoder`] を使い、届いた塊ごとに復号する。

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
pub(crate) fn decode_trailing_padding(src: &[u8]) -> Option<Vec<u8>> {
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

/// base64 を、届いた順に少しずつ戻す。塊を分けて渡しても、全部をつなげて 1 度に戻したのと同じ結果に
/// なる（4 文字に満たない端数は、次の塊に持ち越す）。終わりの `=` は無視する。途中の `=` と、base64 に
/// 無い字と、`=` を除いた長さを 4 で割って 1 余るものは誤り。
#[derive(Debug, Default)]
pub struct Base64Decoder {
    out: Vec<u8>,
    acc: u32,
    bits: u32,
    /// 渡された base64 の長さ（`=` を含む）。
    len: usize,
    /// `=` を除いた字の数。
    symbols: usize,
    /// `=` が来た（このあと別の字が来たら誤り）。
    padded: bool,
    invalid: bool,
}

/// 4 文字をまとめて検査する。1 文字でも表に無いときは上位ビットが立つ。
const BASE64_VALUES: [u8; 256] = {
    let mut values = [u8::MAX; 256];
    let mut i = 0;
    while i < ALPHABET.len() {
        values[ALPHABET[i] as usize] = i as u8;
        i += 1;
    }
    values
};

impl Base64Decoder {
    /// 塊を足す。
    pub fn push(&mut self, src: &[u8]) {
        self.len += src.len();
        if self.invalid {
            return;
        }
        self.out.reserve(src.len() / 4 * 3 + 3);

        // 前の塊の端数を先に処理し、4 文字の境界まで進める。
        let prefix = ((4 - self.symbols % 4) % 4).min(src.len());
        let (head, mut rest) = src.split_at(prefix);
        self.push_partial(head);
        if self.invalid {
            return;
        }

        if !self.padded {
            while let [a, b, c, d, tail @ ..] = rest {
                let a = BASE64_VALUES[*a as usize];
                let b = BASE64_VALUES[*b as usize];
                let c = BASE64_VALUES[*c as usize];
                let d = BASE64_VALUES[*d as usize];
                if (a | b | c | d) >= 64 {
                    break;
                }
                self.out.extend_from_slice(&[
                    (a << 2) | (b >> 4),
                    (b << 4) | (c >> 2),
                    (c << 6) | d,
                ]);
                rest = tail;
            }
        }
        self.symbols += src.len() - prefix - rest.len();
        self.push_partial(rest);
    }

    /// 端数と、詰め物か不正な字を含む残りの部分を 1 文字ずつ処理する。
    fn push_partial(&mut self, src: &[u8]) {
        for &c in src {
            if c == b'=' {
                self.padded = true;
                continue;
            }
            let v = BASE64_VALUES[c as usize];
            if self.padded || v >= 64 {
                return self.fail();
            }
            self.symbols += 1;
            self.acc = (self.acc << 6) | u32::from(v);
            self.bits += 6;
            if self.bits >= 8 {
                self.bits -= 8;
                self.out.push((self.acc >> self.bits) as u8);
                self.acc &= (1 << self.bits) - 1;
            }
        }
    }

    /// これまでに渡された base64 の長さ（`=` を含む）。
    pub fn len(&self) -> usize {
        self.len
    }

    /// まだ何も渡されていないか（長さ 0 の塊だけのときも真）。
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// 誤りと決まったら、戻した分はもう要らない。
    fn fail(&mut self) {
        self.invalid = true;
        self.out = Vec::new();
    }

    /// 戻したバイト列。誤りがあれば `None`。
    pub fn finish(self) -> Option<Vec<u8>> {
        (!self.invalid && self.symbols % 4 != 1).then_some(self.out)
    }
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

    /// 全部をつなげて 1 度に戻す（比べる相手）。
    fn decode_whole(src: &[u8]) -> Option<Vec<u8>> {
        let mut src = src;
        while let Some(rest) = src.strip_suffix(b"=") {
            src = rest;
        }
        if src.len() % 4 == 1 {
            return None;
        }
        let mut out = Vec::new();
        let (mut acc, mut bits) = (0u32, 0u32);
        for &c in src {
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            } as u32;
            acc = (acc << 6) | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
                acc &= (1 << bits) - 1;
            }
        }
        Some(out)
    }

    #[test]
    fn base64_fixed_values() {
        let mut d = Base64Decoder::default();
        assert!(d.is_empty());
        d.push(b"QUJD");
        d.push(b"RA==");
        assert_eq!(d.len(), 8);
        assert_eq!(d.finish(), Some(b"ABCD".to_vec()));
    }

    #[test]
    fn every_byte_in_each_position_of_a_group() {
        // 先頭の塊の端数を処理してから、中央の 4 文字に入る。
        for pos in 4..8 {
            for byte in 0..=255 {
                let mut input = *b"QUJDabcd+/09";
                input[pos] = byte;
                let mut decoder = Base64Decoder::default();
                decoder.push(&input[..1]);
                decoder.push(&input[1..]);
                assert_eq!(decoder.finish(), decode_whole(&input), "{pos} {byte}");
            }
        }
    }

    #[test]
    fn multiple_groups_between_partial_groups() {
        let input = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/QQ==";
        for size in 1..=input.len() {
            let mut decoder = Base64Decoder::default();
            for chunk in input.chunks(size) {
                decoder.push(chunk);
            }
            assert_eq!(decoder.len(), input.len());
            assert_eq!(decoder.finish(), decode_whole(input), "chunk size {size}");
        }
    }

    #[test]
    fn any_split_decodes_to_the_same_bytes_as_the_whole() {
        let inputs: [&[u8]; 14] = [
            b"",
            b"=",
            b"QQ==",
            b"QUI=",
            b"QUJD",
            b"QUJDRA",
            b"QUJDREVGRw==",
            b"+/+/AAECAwQFBgc=",
            // 長さを 4 で割って 1 余る
            b"QUJDR",
            b"Q",
            // 途中の `=`
            b"QQ==QUJD",
            b"QUI=Q",
            // base64 に無い字
            b"QUJD!A==",
            b"QU JD",
        ];
        for input in inputs {
            let expected = decode_whole(input);
            for a in 0..=input.len() {
                for b in a..=input.len() {
                    let mut d = Base64Decoder::default();
                    d.push(&input[..a]);
                    d.push(&input[a..b]);
                    d.push(&input[b..]);
                    assert_eq!(d.len(), input.len());
                    assert_eq!(
                        d.finish(),
                        expected,
                        "{:?} split at {a} and {b}",
                        String::from_utf8_lossy(input)
                    );
                }
            }
        }
    }
}
