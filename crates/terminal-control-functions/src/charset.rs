//! 文字集合の指定（`ESC I F`）の終端バイト F。
//!
//! ECMA-35 13.3 で、04/00〜07/14 は登録された文字集合（ISO-IR）、03/00〜03/15 は私用に使う。
//! どちらも同じ「指定の終端バイト」の名前空間に入るので、1 つの型にまとめ、出典は値ごとに書く。

/// 94 文字集合の指定の終端バイト。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum Charset94 {
    /// DEC Special Graphics（`0`、私用の範囲）。罫線などの字形。出典は DEC STD 070 と VT100 の利用者の手引き。
    DecSpecialGraphics = 0x30,
    /// イギリスの文字集合（`A`、ISO-IR 4）。
    Uk = 0x41,
    /// ASCII（`B`、ISO-IR 6）。
    Ascii = 0x42,
}

impl Charset94 {
    /// 指定の終端バイト。
    pub const fn final_byte(self) -> u8 {
        self as u8
    }

    /// 終端バイトに当たる文字集合。ここで定義していない値なら `None`（扱いは使う側が決める）。
    pub const fn from_final(byte: u8) -> Option<Self> {
        match byte {
            0x30 => Some(Self::DecSpecialGraphics),
            0x41 => Some(Self::Uk),
            0x42 => Some(Self::Ascii),
            _ => None,
        }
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
            assert_eq!(value.final_byte(), byte);
        }
        for byte in 0..=u8::MAX {
            let expected = cases
                .iter()
                .find(|(b, _)| *b == byte)
                .map(|&(_, value)| value);
            assert_eq!(Charset94::from_final(byte), expected, "{byte:#04x}");
        }
    }
}
