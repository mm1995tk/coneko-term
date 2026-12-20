//! 末尾の詰め物を許す逐次 Base64 デコーダー。kitty graphics の分割送信に使う。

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
    while i < super::ALPHABET.len() {
        values[super::ALPHABET[i] as usize] = i as u8;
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
    use super::Base64Decoder;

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
