//! 分けて届くバイト列が UTF-8 か、届くたびに続きから確かめる（[`Utf8Check`]）。

/// 分けて届くバイト列が UTF-8 かを、届くたびに続きから確かめる。どこで分けて渡しても、全部をつなげて
/// `std::str::from_utf8` にかけたのと同じ判定になる。1 回の手間は、渡したバイト数と持ち越しの 3 バイトまで。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Utf8Check {
    /// 字の途中で切れた、前の塊の終わり（3 バイトまで）。
    carry: [u8; 3],
    carry_len: u8,
    /// UTF-8 でないと決まった。
    broken: bool,
}

impl Utf8Check {
    /// 塊を足す。
    pub fn push(&mut self, mut src: &[u8]) {
        if self.broken {
            return;
        }
        // 前の塊で切れた字を、続きのバイトで終える
        if self.carry_len > 0 {
            let mut buf = [0u8; 4];
            let mut n = usize::from(self.carry_len);
            buf[..n].copy_from_slice(&self.carry[..n]);
            loop {
                let Some((&b, rest)) = src.split_first() else {
                    // まだ字の途中
                    self.carry[..n].copy_from_slice(&buf[..n]);
                    self.carry_len = n as u8;
                    return;
                };
                buf[n] = b;
                n += 1;
                src = rest;
                match std::str::from_utf8(&buf[..n]) {
                    Ok(_) => break,
                    Err(e) if e.error_len().is_some() => {
                        self.broken = true;
                        return;
                    }
                    Err(_) => {}
                }
            }
            self.carry_len = 0;
        }
        match std::str::from_utf8(src) {
            Ok(_) => {}
            Err(e) if e.error_len().is_some() => self.broken = true,
            Err(e) => {
                let tail = &src[e.valid_up_to()..];
                self.carry[..tail.len()].copy_from_slice(tail);
                self.carry_len = tail.len() as u8;
            }
        }
    }

    /// ここまでに渡したものが、全部で UTF-8 か（字の途中で終わっていれば偽。続きが来れば真になりうる）。
    pub fn is_valid(&self) -> bool {
        !self.broken && self.carry_len == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_split_gives_the_same_answer_as_the_whole() {
        let inputs: [&[u8]; 12] = [
            b"",
            b"abc",
            "あいう".as_bytes(),
            "aあ😀b".as_bytes(),
            b"\xe3\x81",
            b"\xe3\x81\x82\xe3",
            b"\xff",
            b"a\x80b",
            b"\xe3\x81a",
            b"\xf0\x9f\x98",
            b"\xed\xa0\x80",
            b"\xc0\xaf",
        ];
        for input in inputs {
            let whole = std::str::from_utf8(input).is_ok();
            for a in 0..=input.len() {
                for b in a..=input.len() {
                    let mut c = Utf8Check::default();
                    c.push(&input[..a]);
                    c.push(&input[a..b]);
                    c.push(&input[b..]);
                    assert_eq!(c.is_valid(), whole, "{input:?} split at {a} and {b}");
                }
            }
        }
    }

    #[test]
    fn a_char_cut_in_the_middle_becomes_valid_when_the_rest_comes() {
        let mut c = Utf8Check::default();
        c.push(b"a\xe3\x81");
        assert!(!c.is_valid());
        c.push(b"\x82");
        assert!(c.is_valid());
        c.push(b"\xff");
        assert!(!c.is_valid());
        c.push(b"a");
        assert!(!c.is_valid());
    }
}
