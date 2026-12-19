//! kitty が決めた拡張の識別子と値（kitty の文書「Terminal protocol extensions」）。

pub mod graphics;

/// DEC の私用のモード（`CSI ? Pm h` など）のうち、kitty が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum PrivateMode {
    /// 5522。クリップボードの貼り付けをイベントとして受ける（kitty の文書「Copying all data types to the clipboard」）。
    ClipboardPasteEvents = 5522,
}

impl PrivateMode {
    /// モードの番号。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 番号に当たるモード。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            5522 => Some(Self::ClipboardPasteEvents),
            _ => None,
        }
    }
}

/// SGR のパラメーターのうち、kitty が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum Sgr {
    /// 58。下線の色を決める（kitty の文書「Colored and styled underlines」）。続く値は
    /// [`crate::t416::ColourSpecification`]。
    UnderlineColour = 58,
    /// 59。下線の色を既定に戻す（同上）。
    DefaultUnderlineColour = 59,
    /// 221。太字だけをやめる（kitty の文書「Miscellaneous protocol extensions」）。
    NotBold = 221,
    /// 222。薄くするのだけをやめる（同上）。
    NotFaint = 222,
}

impl Sgr {
    /// パラメーターの値。
    pub const fn param(self) -> u32 {
        self as u32
    }

    /// パラメーターの値に当たる属性。ここで定義していない値なら `None`。
    pub const fn from_param(param: u32) -> Option<Self> {
        match param {
            58 => Some(Self::UnderlineColour),
            59 => Some(Self::DefaultUnderlineColour),
            221 => Some(Self::NotBold),
            222 => Some(Self::NotFaint),
            _ => None,
        }
    }
}

/// SGR 4 のサブパラメーター（`CSI 4:Ps m`）。下線の形（kitty の文書「Colored and styled underlines」）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum UnderlineStyle {
    /// 0。下線なし。
    None = 0,
    /// 1。1 本線。
    Straight = 1,
    /// 2。二重線。
    Double = 2,
    /// 3。波線。
    Curly = 3,
    /// 4。点線。
    Dotted = 4,
    /// 5。破線。
    Dashed = 5,
}

impl UnderlineStyle {
    /// サブパラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる形。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            0 => Some(Self::None),
            1 => Some(Self::Straight),
            2 => Some(Self::Double),
            3 => Some(Self::Curly),
            4 => Some(Self::Dotted),
            5 => Some(Self::Dashed),
            _ => None,
        }
    }
}

/// ED のパラメーターのうち、kitty が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum EraseInPage {
    /// 22。画面の内容をスクロールバックへ移してから、画面全体を消す（kitty の文書「Miscellaneous protocol extensions」）。
    ScrollbackThenAll = 22,
}

impl EraseInPage {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる範囲。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            22 => Some(Self::ScrollbackThenAll),
            _ => None,
        }
    }
}
