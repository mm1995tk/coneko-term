//! ECMA-35 第 6 版（1994）で決まる、文字集合の枠と指定の識別子と値。
//!
//! 94 文字集合は、符号表の 94 個の位置（[`crate::spec::iso646::Byte94`]）に字を 1 つずつ当てたもの。どの終端バイトがどの
//! 文字集合を指すかと、文字集合の中の字は、ここでは決まらない。終端バイトを割り当てるのは、04/00〜07/14 は
//! 登録簿（[`crate::registry`]）、私用の 03/00〜03/15 は各社（[`crate::spec::dec::SPECIAL_GRAPHICS`] など）。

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

byte_enum! {
    /// 94 文字集合を指定する `ESC I F` の中間バイト I（ECMA-35 14.3.2）。指定する先の枠は [`GraphicSet`] に変換して得る。
    pub enum Designator94 {
        /// GZD4。G0 に指定する。
        Gzd4 = 0x28,

        /// G1D4。G1 に指定する。
        G1d4 = 0x29,

        /// G2D4。G2 に指定する。
        G2d4 = 0x2A,

        /// G3D4。G3 に指定する。
        G3d4 = 0x2B,
    }
}

impl From<Designator94> for GraphicSet {
    #[inline]
    fn from(designator: Designator94) -> Self {
        match designator {
            Designator94::Gzd4 => Self::G0,
            Designator94::G1d4 => Self::G1,
            Designator94::G2d4 => Self::G2,
            Designator94::G3d4 => Self::G3,
        }
    }
}
