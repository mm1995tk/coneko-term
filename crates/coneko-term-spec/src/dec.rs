//! DEC が決めた私用の制御機能の識別子と値（DEC STD 070、VT100 の利用者の手引き）。

/// 中間バイトの無い `ESC Fp` の Fp（03/00〜03/15、ECMA-35 13.3.3 の私用）のうち、DEC が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum EscFinal {
    /// DECSC（`ESC 7`）。カーソルと、それに付く状態（文字集合の指定と選択を含む）を保存する。
    Decsc = 0x37,
    /// DECRC（`ESC 8`）。DECSC で保存したものを戻す。
    Decrc = 0x38,
}

impl EscFinal {
    /// `ESC` のあとに続く終端バイト。
    pub const fn byte(self) -> u8 {
        self as u8
    }

    /// 終端バイトに当たる制御機能。ここで定義していない値なら `None`。
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x37 => Some(Self::Decsc),
            0x38 => Some(Self::Decrc),
            _ => None,
        }
    }
}
