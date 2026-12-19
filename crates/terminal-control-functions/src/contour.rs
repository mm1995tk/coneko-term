//! Contour の文書が決めた拡張の識別子と値（「VT extensions」）。

/// DEC の私用のモード（`CSI ? Pm h` など）のうち、Contour の文書が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum PrivateMode {
    /// 2026。出力を同期する（「Synchronized Output」）。立っている間、描画を止める。
    SynchronizedOutput = 2026,
}

impl PrivateMode {
    /// モードの番号。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 番号に当たるモード。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            2026 => Some(Self::SynchronizedOutput),
            _ => None,
        }
    }
}
