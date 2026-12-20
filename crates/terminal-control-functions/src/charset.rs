//! 文字集合の指定（`ESC I F`）の終端バイト F。
//!
//! ECMA-35 13.3 で、04/00〜07/14 は登録された文字集合（ISO-IR）、03/00〜03/15 は私用に使う。
//! どちらも同じ「指定の終端バイト」の名前空間に入るので、1 つの型にまとめ、出典は値ごとに書く。

byte_enum! {
    /// 94 文字集合の指定の終端バイト。
    #[non_exhaustive]
    pub enum Charset94 {
        /// DEC Special Graphics（`0`、私用の範囲）。罫線などの字形。出典は DEC STD 070 と VT100 の利用者の手引き。
        DecSpecialGraphics = 0x30,
        /// イギリスの文字集合（`A`、ISO-IR 4）。
        Uk = 0x41,
        /// ASCII（`B`、ISO-IR 6）。
        Ascii = 0x42,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charset94_bytes() {
        let cases = [
            (b'0', Charset94::DecSpecialGraphics),
            (b'A', Charset94::Uk),
            (b'B', Charset94::Ascii),
        ];
        for (byte, value) in cases {
            assert_eq!(u8::from(value), byte);
        }
        for byte in 0..=u8::MAX {
            let expected = cases
                .iter()
                .find(|(b, _)| *b == byte)
                .map(|&(_, value)| value);
            assert_eq!(
                Charset94::try_from(byte),
                expected.ok_or(byte),
                "{byte:#04x}"
            );
        }
    }
}
