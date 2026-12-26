//! ECMA-35 第 6 版（1994）で決まる、文字集合の枠と指定の識別子と値。

/// 図形文字集合の枠 G0〜G3（ECMA-35 14.3）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GraphicSet {
    /// G0。
    G0,
    /// G1。
    G1,
    /// G2。
    G2,
    /// G3。
    G3,
}

impl GraphicSet {
    /// この枠に 94 文字集合を指定する `ESC I F` の中間バイト I（ECMA-35 14.3.2 の GZD4・G1D4・G2D4・G3D4）。
    pub const fn designator_94(self) -> u8 {
        match self {
            Self::G0 => 0x28,
            Self::G1 => 0x29,
            Self::G2 => 0x2A,
            Self::G3 => 0x2B,
        }
    }

    /// 94 文字集合の指定の中間バイトに当たる枠。ほかの値なら `None`。
    pub const fn from_designator_94(byte: u8) -> Option<Self> {
        match byte {
            0x28 => Some(Self::G0),
            0x29 => Some(Self::G1),
            0x2A => Some(Self::G2),
            0x2B => Some(Self::G3),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphic_set_bytes() {
        let cases = [
            (b'(', GraphicSet::G0),
            (b')', GraphicSet::G1),
            (b'*', GraphicSet::G2),
            (b'+', GraphicSet::G3),
        ];
        for (byte, value) in cases {
            assert_eq!(value.designator_94(), byte);
        }
        for byte in 0..=u8::MAX {
            let expected = cases
                .iter()
                .find(|(b, _)| *b == byte)
                .map(|&(_, value)| value);
            assert_eq!(
                GraphicSet::from_designator_94(byte),
                expected,
                "{byte:#04x}"
            );
        }
    }
}
