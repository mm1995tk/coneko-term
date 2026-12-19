//! xterm が決めた制御機能の識別子と値（xterm の「Xterm Control Sequences」、以下 ctlseqs）。
//!
//! ほかの端末が決め、引ける文書が ctlseqs だけのもの（AT&T 610 の 12、urxvt の 1015、
//! SCO の `CSI s`・`CSI u`、aixterm の SGR 90〜97・100〜107）もここに置き、元の出典を doc コメントに書く。

use crate::ecma48::{Colour, CsiKey};

/// xterm の制御シーケンス。
///
/// 1 つのキーを 1 つの variant にし、端末が受けるか送るかは型に持たせない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ControlSequence {
    /// SCOSC（`CSI s`）。カーソルを保存する。元は SCO のコンソール（ANSI.SYS）。
    Scosc,
    /// SCORC（`CSI u`）。SCOSC で保存したカーソルを戻す。元は SCO のコンソール（ANSI.SYS）。
    Scorc,
    /// XTSAVE（`CSI ? Pm s`）。DEC の私用のモードの値を保存する。
    Xtsave,
    /// XTRESTORE（`CSI ? Pm r`）。XTSAVE で保存した値を戻す。
    Xtrestore,
    /// XTPUSHCOLORS（`CSI Pm # P`）。色を積む。
    Xtpushcolors,
    /// XTPOPCOLORS（`CSI Pm # Q`）。積んだ色を戻す。XTREPORTCOLORS の返答（`CSI Pt;Pc # Q`）にも使う。
    Xtpopcolors,
    /// XTREPORTCOLORS（`CSI # R`）。色の積み具合を問い合わせる。
    Xtreportcolors,
}

impl ControlSequence {
    /// この機能のキー。
    pub const fn key(self) -> CsiKey {
        let (marker, intermediate, final_byte) = match self {
            Self::Scosc => (None, None, b's'),
            Self::Scorc => (None, None, b'u'),
            Self::Xtsave => (Some(b'?'), None, b's'),
            Self::Xtrestore => (Some(b'?'), None, b'r'),
            Self::Xtpushcolors => (None, Some(b'#'), b'P'),
            Self::Xtpopcolors => (None, Some(b'#'), b'Q'),
            Self::Xtreportcolors => (None, Some(b'#'), b'R'),
        };
        CsiKey::new(marker, intermediate, final_byte)
    }

    /// キーに当たる機能。ここで定義していないキーなら `None`。
    pub const fn from_key(key: CsiKey) -> Option<Self> {
        match (key.private_marker, key.intermediate, key.final_byte) {
            (None, None, b's') => Some(Self::Scosc),
            (None, None, b'u') => Some(Self::Scorc),
            (Some(b'?'), None, b's') => Some(Self::Xtsave),
            (Some(b'?'), None, b'r') => Some(Self::Xtrestore),
            (None, Some(b'#'), b'P') => Some(Self::Xtpushcolors),
            (None, Some(b'#'), b'Q') => Some(Self::Xtpopcolors),
            (None, Some(b'#'), b'R') => Some(Self::Xtreportcolors),
            _ => None,
        }
    }
}

/// DEC の私用のモード（`CSI ? Pm h` など）のうち、xterm の ctlseqs が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum PrivateMode {
    /// 9。押したときだけマウスを報告する（X10）。
    X10Mouse = 9,
    /// 12。カーソルを点滅させる。元は AT&T 610。
    BlinkingCursor = 12,
    /// 45。逆向きの折り返し（XTREVWRAP）。DEC では同じ番号が DECGPCS。
    ReverseWraparound = 45,
    /// 47。代替画面を使う。DEC では同じ番号が DECGRPM。
    AlternateScreen = 47,
    /// 1000。押したときと離したときにマウスを報告する。
    NormalMouse = 1000,
    /// 1002。押したままの動きもマウスを報告する。
    ButtonEventMouse = 1002,
    /// 1003。すべての動きでマウスを報告する。
    AnyEventMouse = 1003,
    /// 1004。フォーカスの出入りを報告する。
    FocusEvent = 1004,
    /// 1005。マウスの報告を UTF-8 で書く。
    Utf8Mouse = 1005,
    /// 1006。マウスの報告を SGR の形で書く。
    SgrMouse = 1006,
    /// 1015。マウスの報告を urxvt の形で書く。元は urxvt。
    UrxvtMouse = 1015,
    /// 1016。マウスの報告をピクセル単位の SGR の形で書く。
    SgrPixelsMouse = 1016,
    /// 1047。代替画面を使う（戻るときに消す）。
    AlternateScreenClear = 1047,
    /// 1048。DECSC と同じくカーソルを保存する（下ろすと戻す）。
    SaveCursor = 1048,
    /// 1049。カーソルを保存して、消した代替画面に移る。
    AlternateScreenSaveCursor = 1049,
    /// 2004。貼り付けを括る（bracketed paste）。
    BracketedPaste = 2004,
}

impl PrivateMode {
    /// モードの番号。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 番号に当たるモード。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            9 => Some(Self::X10Mouse),
            12 => Some(Self::BlinkingCursor),
            45 => Some(Self::ReverseWraparound),
            47 => Some(Self::AlternateScreen),
            1000 => Some(Self::NormalMouse),
            1002 => Some(Self::ButtonEventMouse),
            1003 => Some(Self::AnyEventMouse),
            1004 => Some(Self::FocusEvent),
            1005 => Some(Self::Utf8Mouse),
            1006 => Some(Self::SgrMouse),
            1015 => Some(Self::UrxvtMouse),
            1016 => Some(Self::SgrPixelsMouse),
            1047 => Some(Self::AlternateScreenClear),
            1048 => Some(Self::SaveCursor),
            1049 => Some(Self::AlternateScreenSaveCursor),
            2004 => Some(Self::BracketedPaste),
            _ => None,
        }
    }
}

/// SGR のパラメーターのうち、xterm の ctlseqs が決めたもの。元は aixterm。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Sgr {
    /// 90〜97。明るい字の色。
    BrightForeground(Colour),
    /// 100〜107。明るい背景の色。
    BrightBackground(Colour),
}

impl Sgr {
    /// パラメーターの値。
    pub const fn param(self) -> u32 {
        match self {
            Self::BrightForeground(c) => 90 + c.index() as u32,
            Self::BrightBackground(c) => 100 + c.index() as u32,
        }
    }

    /// パラメーターの値に当たる属性。ここで定義していない値なら `None`。
    pub const fn from_param(param: u32) -> Option<Self> {
        if let Some(c) = Colour::from_offset(param, 90) {
            return Some(Self::BrightForeground(c));
        }
        if let Some(c) = Colour::from_offset(param, 100) {
            return Some(Self::BrightBackground(c));
        }
        None
    }
}

/// ED のパラメーターのうち、xterm の ctlseqs が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum EraseInPage {
    /// 3。保存した行（スクロールバック）を消す。
    SavedLines = 3,
}

impl EraseInPage {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる範囲。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            3 => Some(Self::SavedLines),
            _ => None,
        }
    }
}

/// DECSCUSR のパラメーターのうち、xterm の ctlseqs が足したもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum CursorStyle {
    /// 5。点滅する棒。
    BlinkingBar = 5,
    /// 6。点滅しない棒。
    SteadyBar = 6,
}

impl CursorStyle {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる形。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            5 => Some(Self::BlinkingBar),
            6 => Some(Self::SteadyBar),
            _ => None,
        }
    }
}
