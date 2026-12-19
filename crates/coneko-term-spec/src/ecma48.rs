//! ECMA-48 第 5 版（1991）で決まる制御機能の識別子と値。

use crate::ecma35::GraphicSet;

/// C0 制御文字（ECMA-48 5.2）。値は 1 バイトの表し方。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum C0 {
    /// SO（SHIFT-OUT、00/14、ECMA-48 8.3.126）。7 ビットの環境での LS1。
    So = 0x0E,
    /// SI（SHIFT-IN、00/15、ECMA-48 8.3.119）。7 ビットの環境での LS0。
    Si = 0x0F,
    /// ESC（ESCAPE、01/11、ECMA-48 8.3.48）。エスケープシーケンスの始まり。
    Esc = 0x1B,
}

impl C0 {
    /// この制御文字のバイト。
    pub const fn byte(self) -> u8 {
        self as u8
    }

    /// バイトに当たる制御文字。ここで定義していない値なら `None`。
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x0E => Some(Self::So),
            0x0F => Some(Self::Si),
            0x1B => Some(Self::Esc),
            _ => None,
        }
    }
}

/// 独立した制御機能（ECMA-48 5.5）。`ESC Fs` の Fs（06/00〜07/14）の値。
///
/// Fe（C1 の 7 ビットでの表し方）と Fp（私用）は置かない（crate の説明の「置き場」を参照）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum IndependentControl {
    /// LS2（LOCKING-SHIFT TWO、`ESC 06/14`、ECMA-48 8.3.78）。
    Ls2 = 0x6E,
    /// LS3（LOCKING-SHIFT THREE、`ESC 06/15`、ECMA-48 8.3.80）。
    Ls3 = 0x6F,
}

impl IndependentControl {
    /// `ESC` のあとに続く終端バイト。
    pub const fn byte(self) -> u8 {
        self as u8
    }

    /// 終端バイトに当たる制御機能。ここで定義していない値なら `None`。
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x6E => Some(Self::Ls2),
            0x6F => Some(Self::Ls3),
            _ => None,
        }
    }
}

/// GL に呼び出す文字集合を選ぶ使用枠の選択（locking shift）。
///
/// 表し方は ECMA-48 8.3.75（LS0）・8.3.76（LS1）・8.3.78（LS2）・8.3.80（LS3）、
/// 働きは ECMA-35 9.3.1。7 ビットの環境では LS0 は SI、LS1 は SO で表す。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LockingShift {
    /// LS0（SI）。G0 を GL に呼び出す。
    Ls0,
    /// LS1（SO）。G1 を GL に呼び出す。
    Ls1,
    /// LS2（`ESC n`）。G2 を GL に呼び出す。
    Ls2,
    /// LS3（`ESC o`）。G3 を GL に呼び出す。
    Ls3,
}

impl LockingShift {
    /// GL に呼び出す枠。
    pub const fn invokes(self) -> GraphicSet {
        match self {
            Self::Ls0 => GraphicSet::G0,
            Self::Ls1 => GraphicSet::G1,
            Self::Ls2 => GraphicSet::G2,
            Self::Ls3 => GraphicSet::G3,
        }
    }

    /// C0 制御文字で表す使用枠の選択（SI → LS0、SO → LS1）。ほかの制御文字なら `None`。
    pub const fn from_c0(c0: C0) -> Option<Self> {
        match c0 {
            C0::Si => Some(Self::Ls0),
            C0::So => Some(Self::Ls1),
            _ => None,
        }
    }

    /// 独立した制御機能で表す使用枠の選択（`ESC n` → LS2、`ESC o` → LS3）。ほかの機能なら `None`。
    pub const fn from_independent_control(control: IndependentControl) -> Option<Self> {
        match control {
            IndependentControl::Ls2 => Some(Self::Ls2),
            IndependentControl::Ls3 => Some(Self::Ls3),
        }
    }
}
