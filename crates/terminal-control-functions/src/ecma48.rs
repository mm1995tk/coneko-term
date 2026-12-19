//! ECMA-48 第 5 版（1991）で決まる制御機能の識別子と値。

use crate::ecma35::GraphicSet;

/// C0 制御文字（ECMA-48 5.2）。値は 1 バイトの表し方。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum C0 {
    /// BEL（BELL、00/07、ECMA-48 8.3.3）。
    Bel = 0x07,
    /// BS（BACKSPACE、00/08、ECMA-48 8.3.5）。
    Bs = 0x08,
    /// HT（CHARACTER TABULATION、00/09、ECMA-48 8.3.60）。
    Ht = 0x09,
    /// LF（LINE FEED、00/10、ECMA-48 8.3.74）。
    Lf = 0x0A,
    /// VT（LINE TABULATION、00/11、ECMA-48 8.3.161）。
    Vt = 0x0B,
    /// FF（FORM FEED、00/12、ECMA-48 8.3.51）。
    Ff = 0x0C,
    /// CR（CARRIAGE RETURN、00/13、ECMA-48 8.3.15）。
    Cr = 0x0D,
    /// SO（SHIFT-OUT、00/14、ECMA-48 8.3.126）。7 ビットの環境での LS1。
    So = 0x0E,
    /// SI（SHIFT-IN、00/15、ECMA-48 8.3.119）。7 ビットの環境での LS0。
    Si = 0x0F,
    /// ESC（ESCAPE、01/11、ECMA-48 8.3.48）。エスケープシーケンスの始まり。
    Esc = 0x1B,
    /// CAN（CANCEL、01/08、ECMA-48 8.3.6）。途中のシーケンスや制御文字列を取り消す。
    Can = 0x18,
    /// SUB（SUBSTITUTE、01/10、ECMA-48 8.3.148）。誤りのある字の代わりに入れる。端末では CAN と同じく取り消す。
    Sub = 0x1A,
}

/// DEL（DELETE、07/15）。ECMA-48 では制御機能として扱わず、本文から削除された（ECMA-48 F.8.1）。
/// ISO/IEC 646 の 6.5 で決まる。端末が読み捨てる字として使い続けるため、ここに置く。
pub const DEL: u8 = 0x7F;

impl C0 {
    /// この制御文字のバイト。
    pub const fn byte(self) -> u8 {
        self as u8
    }

    /// バイトに当たる制御文字。ここで定義していない値なら `None`。
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x07 => Some(Self::Bel),
            0x08 => Some(Self::Bs),
            0x09 => Some(Self::Ht),
            0x0A => Some(Self::Lf),
            0x0B => Some(Self::Vt),
            0x0C => Some(Self::Ff),
            0x0D => Some(Self::Cr),
            0x0E => Some(Self::So),
            0x0F => Some(Self::Si),
            0x18 => Some(Self::Can),
            0x1A => Some(Self::Sub),
            0x1B => Some(Self::Esc),
            _ => None,
        }
    }
}

/// C1 制御文字（ECMA-48 5.3）。値は 8 ビットでの 1 バイトの表し方。
///
/// 7 ビットでは `ESC Fe`（Fe = 値 − 0x40、04/00〜05/15）で表す（ECMA-48 5.3）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum C1 {
    /// NEL（NEXT LINE、08/05 または `ESC E`、ECMA-48 8.3.86）。
    Nel = 0x85,
    /// HTS（CHARACTER TABULATION SET、08/08 または `ESC H`、ECMA-48 8.3.62）。
    Hts = 0x88,
    /// RI（REVERSE LINE FEED、08/13 または `ESC M`、ECMA-48 8.3.104）。
    Ri = 0x8D,
    /// DCS（DEVICE CONTROL STRING、09/00 または `ESC P`、ECMA-48 8.3.27）。ST までが制御文字列。
    Dcs = 0x90,
    /// SOS（START OF STRING、09/08 または `ESC X`、ECMA-48 8.3.128）。ST までが文字列。
    Sos = 0x98,
    /// CSI（CONTROL SEQUENCE INTRODUCER、09/11 または `ESC [`、ECMA-48 8.3.16）。制御シーケンスの始まり。
    Csi = 0x9B,
    /// ST（STRING TERMINATOR、09/12 または `ESC \`、ECMA-48 8.3.143）。OSC などの制御文字列を終える。
    St = 0x9C,
    /// OSC（OPERATING SYSTEM COMMAND、09/13 または `ESC ]`、ECMA-48 8.3.89）。ST までが制御文字列。
    Osc = 0x9D,
    /// PM（PRIVACY MESSAGE、09/14 または `ESC ^`、ECMA-48 8.3.94）。ST までが制御文字列。
    Pm = 0x9E,
    /// APC（APPLICATION PROGRAM COMMAND、09/15 または `ESC _`、ECMA-48 8.3.2）。ST までが制御文字列。
    Apc = 0x9F,
}

impl C1 {
    /// 8 ビットでの 1 バイトの表し方。
    pub const fn byte(self) -> u8 {
        self as u8
    }

    /// 8 ビットのバイトに当たる制御文字。ここで定義していない値なら `None`。
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x85 => Some(Self::Nel),
            0x88 => Some(Self::Hts),
            0x8D => Some(Self::Ri),
            0x90 => Some(Self::Dcs),
            0x98 => Some(Self::Sos),
            0x9B => Some(Self::Csi),
            0x9C => Some(Self::St),
            0x9D => Some(Self::Osc),
            0x9E => Some(Self::Pm),
            0x9F => Some(Self::Apc),
            _ => None,
        }
    }

    /// 7 ビットの表し方 `ESC Fe` の Fe。
    pub const fn esc_final(self) -> u8 {
        self.byte() - 0x40
    }

    /// `ESC Fe` の Fe に当たる制御文字。ここで定義していない値なら `None`。
    pub const fn from_esc_final(byte: u8) -> Option<Self> {
        match byte {
            0x40..=0x5F => Self::from_byte(byte + 0x40),
            _ => None,
        }
    }
}

/// 制御シーケンス `CSI P…P I…I F` の各バイトの範囲（ECMA-48 5.4）。
///
/// 値は下限と上限の組で持つ。`match` の範囲パターン（`FIRST..=LAST`）にそのまま使える。
pub mod sequence_byte {
    /// 中間バイト I の下限（02/00、ECMA-48 5.4 c）。
    pub const INTERMEDIATE_FIRST: u8 = 0x20;
    /// 中間バイト I の上限（02/15、ECMA-48 5.4 c）。
    pub const INTERMEDIATE_LAST: u8 = 0x2F;
    /// パラメーターのバイト P の下限（03/00、ECMA-48 5.4 b）。
    pub const PARAMETER_FIRST: u8 = 0x30;
    /// パラメーターのバイト P の上限（03/15、ECMA-48 5.4 b）。
    pub const PARAMETER_LAST: u8 = 0x3F;
    /// 数字 0（03/00、ECMA-48 5.4.2 b）。
    pub const DIGIT_FIRST: u8 = 0x30;
    /// 数字 9（03/09、ECMA-48 5.4.2 b）。
    pub const DIGIT_LAST: u8 = 0x39;
    /// 小部分の区切り（03/10、ECMA-48 5.4.2 b）。端末では SGR のサブパラメーターの区切りに使う。
    pub const SUB_SEPARATOR: u8 = 0x3A;
    /// パラメーターの区切り（03/11、ECMA-48 5.4.2 c）。
    pub const SEPARATOR: u8 = 0x3B;
    /// 私用の印（`<` `=` `>` `?`）の下限（03/12、ECMA-48 5.4.1 b）。パラメーターの先頭に置く。
    pub const PRIVATE_FIRST: u8 = 0x3C;
    /// 私用の印の上限（03/15、ECMA-48 5.4.1 b）。
    pub const PRIVATE_LAST: u8 = 0x3F;
    /// 終端バイト F の下限（04/00、ECMA-48 5.4 d）。
    pub const FINAL_FIRST: u8 = 0x40;
    /// 終端バイト F の上限（07/14、ECMA-48 5.4 d）。
    pub const FINAL_LAST: u8 = 0x7E;
}

/// 独立した制御機能（ECMA-48 5.5）。`ESC Fs` の Fs（06/00〜07/14）の値。
///
/// Fe（C1 の 7 ビットでの表し方）と Fp（私用）は置かない（crate の説明の「置き場」を参照）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum IndependentControl {
    /// RIS（RESET TO INITIAL STATE、`ESC 06/03`、ECMA-48 8.3.105）。
    Ris = 0x63,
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
            0x63 => Some(Self::Ris),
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
            _ => None,
        }
    }
}

/// 制御シーケンス（`CSI P…P I…I F`、ECMA-48 5.4）のうち、どの制御機能かを決める部分。
///
/// パラメーターの値は含めない。含めるのは、パラメーター列の先頭の私用の印、中間バイト、終端バイト。
/// 値を組み立てるだけの型で、バイト列は読まない（読むのはコーデック）。
///
/// どの出典の制御機能に当たるかは、出典ごとの `ControlSequence`（[`ControlSequence`]、
/// [`crate::dec::ControlSequence`]、[`crate::xterm::ControlSequence`]、[`crate::kitty::ControlSequence`]）の
/// `from_key` で引く。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CsiKey {
    /// パラメーター列の先頭の `<` `=` `>` `?`（03/12〜03/15）。あれば、パラメーター列は私用（ECMA-48 5.4.1 b）。
    pub private_marker: Option<u8>,
    /// 中間バイト（02/00〜02/15、ECMA-48 5.4 c）。ここで定義する機能はどれも 0 個か 1 個なので、1 つだけ持つ。
    pub intermediate: Option<u8>,
    /// 終端バイト（04/00〜07/14、ECMA-48 5.4 d）。07/00〜07/14 は私用。
    pub final_byte: u8,
}

impl CsiKey {
    /// キーを作る。
    pub const fn new(private_marker: Option<u8>, intermediate: Option<u8>, final_byte: u8) -> Self {
        Self {
            private_marker,
            intermediate,
            final_byte,
        }
    }
}

/// ECMA-48 の制御シーケンスで表す制御機能。私用の印も中間バイトも無く、終端は 04/00〜06/15。
///
/// 端末が同じに扱う機能（CUD と VPR など）も、規格の上では別の機能なので別の variant にする。
/// 端末が受けるか送るかは型に持たせない（DSR と CPR は両方向で使う、ECMA-48 8.3.14・8.3.35）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ControlSequence {
    /// ICH（INSERT CHARACTER、`CSI Pn 04/00`、ECMA-48 8.3.64）。
    Ich,
    /// CUU（CURSOR UP、`CSI Pn 04/01`、ECMA-48 8.3.22）。
    Cuu,
    /// CUD（CURSOR DOWN、`CSI Pn 04/02`、ECMA-48 8.3.19）。
    Cud,
    /// CUF（CURSOR RIGHT、`CSI Pn 04/03`、ECMA-48 8.3.20）。
    Cuf,
    /// CUB（CURSOR LEFT、`CSI Pn 04/04`、ECMA-48 8.3.18）。
    Cub,
    /// CNL（CURSOR NEXT LINE、`CSI Pn 04/05`、ECMA-48 8.3.12）。
    Cnl,
    /// CPL（CURSOR PRECEDING LINE、`CSI Pn 04/06`、ECMA-48 8.3.13）。
    Cpl,
    /// CHA（CURSOR CHARACTER ABSOLUTE、`CSI Pn 04/07`、ECMA-48 8.3.9）。
    Cha,
    /// CUP（CURSOR POSITION、`CSI Pn1;Pn2 04/08`、ECMA-48 8.3.21）。
    Cup,
    /// CHT（CURSOR FORWARD TABULATION、`CSI Pn 04/09`、ECMA-48 8.3.10）。
    Cht,
    /// ED（ERASE IN PAGE、`CSI Ps 04/10`、ECMA-48 8.3.39）。パラメーターは [`EraseInPage`] など。
    Ed,
    /// EL（ERASE IN LINE、`CSI Ps 04/11`、ECMA-48 8.3.41）。パラメーターは [`EraseInLine`]。
    El,
    /// IL（INSERT LINE、`CSI Pn 04/12`、ECMA-48 8.3.67）。
    Il,
    /// DL（DELETE LINE、`CSI Pn 04/13`、ECMA-48 8.3.32）。
    Dl,
    /// DCH（DELETE CHARACTER、`CSI Pn 05/00`、ECMA-48 8.3.26）。
    Dch,
    /// CPR（ACTIVE POSITION REPORT、`CSI Pn1;Pn2 05/02`、ECMA-48 8.3.14）。
    Cpr,
    /// SU（SCROLL UP、`CSI Pn 05/03`、ECMA-48 8.3.147）。
    Su,
    /// SD（SCROLL DOWN、`CSI Pn 05/04`、ECMA-48 8.3.113）。
    Sd,
    /// ECH（ERASE CHARACTER、`CSI Pn 05/08`、ECMA-48 8.3.38）。
    Ech,
    /// CBT（CURSOR BACKWARD TABULATION、`CSI Pn 05/10`、ECMA-48 8.3.7）。
    Cbt,
    /// HPA（CHARACTER POSITION ABSOLUTE、`CSI Pn 06/00`、ECMA-48 8.3.57）。
    Hpa,
    /// HPR（CHARACTER POSITION FORWARD、`CSI Pn 06/01`、ECMA-48 8.3.59）。
    Hpr,
    /// REP（REPEAT、`CSI Pn 06/02`、ECMA-48 8.3.103）。
    Rep,
    /// DA（DEVICE ATTRIBUTES、`CSI Ps 06/03`、ECMA-48 8.3.24）。
    Da,
    /// VPA（LINE POSITION ABSOLUTE、`CSI Pn 06/04`、ECMA-48 8.3.158）。
    Vpa,
    /// VPR（LINE POSITION FORWARD、`CSI Pn 06/05`、ECMA-48 8.3.160）。
    Vpr,
    /// HVP（CHARACTER AND LINE POSITION、`CSI Pn1;Pn2 06/06`、ECMA-48 8.3.63）。
    Hvp,
    /// TBC（TABULATION CLEAR、`CSI Ps 06/07`、ECMA-48 8.3.154）。パラメーターは [`TabulationClear`]。
    Tbc,
    /// SM（SET MODE、`CSI Ps… 06/08`、ECMA-48 8.3.125）。パラメーターは [`Mode`] と [`crate::dec::Mode`]。
    Sm,
    /// RM（RESET MODE、`CSI Ps… 06/12`、ECMA-48 8.3.106）。パラメーターは SM と同じ。
    Rm,
    /// SGR（SELECT GRAPHIC RENDITION、`CSI Ps… 06/13`、ECMA-48 8.3.117）。パラメーターは [`Sgr`] など。
    Sgr,
    /// DSR（DEVICE STATUS REPORT、`CSI Ps 06/14`、ECMA-48 8.3.35）。パラメーターは [`DeviceStatus`]。
    Dsr,
}

impl ControlSequence {
    /// この機能のキー。
    pub const fn key(self) -> CsiKey {
        CsiKey::new(None, None, self.final_byte())
    }

    const fn final_byte(self) -> u8 {
        match self {
            Self::Ich => 0x40,
            Self::Cuu => 0x41,
            Self::Cud => 0x42,
            Self::Cuf => 0x43,
            Self::Cub => 0x44,
            Self::Cnl => 0x45,
            Self::Cpl => 0x46,
            Self::Cha => 0x47,
            Self::Cup => 0x48,
            Self::Cht => 0x49,
            Self::Ed => 0x4A,
            Self::El => 0x4B,
            Self::Il => 0x4C,
            Self::Dl => 0x4D,
            Self::Dch => 0x50,
            Self::Cpr => 0x52,
            Self::Su => 0x53,
            Self::Sd => 0x54,
            Self::Ech => 0x58,
            Self::Cbt => 0x5A,
            Self::Hpa => 0x60,
            Self::Hpr => 0x61,
            Self::Rep => 0x62,
            Self::Da => 0x63,
            Self::Vpa => 0x64,
            Self::Vpr => 0x65,
            Self::Hvp => 0x66,
            Self::Tbc => 0x67,
            Self::Sm => 0x68,
            Self::Rm => 0x6C,
            Self::Sgr => 0x6D,
            Self::Dsr => 0x6E,
        }
    }

    /// キーに当たる機能。ここで定義していないキーなら `None`。
    pub const fn from_key(key: CsiKey) -> Option<Self> {
        if key.private_marker.is_some() || key.intermediate.is_some() {
            return None;
        }
        match key.final_byte {
            0x40 => Some(Self::Ich),
            0x41 => Some(Self::Cuu),
            0x42 => Some(Self::Cud),
            0x43 => Some(Self::Cuf),
            0x44 => Some(Self::Cub),
            0x45 => Some(Self::Cnl),
            0x46 => Some(Self::Cpl),
            0x47 => Some(Self::Cha),
            0x48 => Some(Self::Cup),
            0x49 => Some(Self::Cht),
            0x4A => Some(Self::Ed),
            0x4B => Some(Self::El),
            0x4C => Some(Self::Il),
            0x4D => Some(Self::Dl),
            0x50 => Some(Self::Dch),
            0x52 => Some(Self::Cpr),
            0x53 => Some(Self::Su),
            0x54 => Some(Self::Sd),
            0x58 => Some(Self::Ech),
            0x5A => Some(Self::Cbt),
            0x60 => Some(Self::Hpa),
            0x61 => Some(Self::Hpr),
            0x62 => Some(Self::Rep),
            0x63 => Some(Self::Da),
            0x64 => Some(Self::Vpa),
            0x65 => Some(Self::Vpr),
            0x66 => Some(Self::Hvp),
            0x67 => Some(Self::Tbc),
            0x68 => Some(Self::Sm),
            0x6C => Some(Self::Rm),
            0x6D => Some(Self::Sgr),
            0x6E => Some(Self::Dsr),
            _ => None,
        }
    }
}

/// SM・RM のモード（ECMA-48 7.2、8.3.106、8.3.125）のうち、ECMA-48 第 5 版にあるもの。
///
/// 同じ名前空間の、第 5 版で削除された LNM（20）は [`crate::dec::Mode`] に置く。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum Mode {
    /// IRM（INSERTION REPLACEMENT MODE、4、ECMA-48 7.2.10）。
    Irm = 4,
}

impl Mode {
    /// モードの番号。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 番号に当たるモード。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            4 => Some(Self::Irm),
            _ => None,
        }
    }
}

/// SGR の 30〜37・40〜47 で選ぶ 8 つの色（ECMA-48 8.3.117）。値は 30 や 40 からの差。
///
/// 色の名前だけを表す。実際にどの色で描くか（パレットの中身）は端末が決める。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Colour {
    /// 黒（30・40）。
    Black = 0,
    /// 赤（31・41）。
    Red = 1,
    /// 緑（32・42）。
    Green = 2,
    /// 黄（33・43）。
    Yellow = 3,
    /// 青（34・44）。
    Blue = 4,
    /// マゼンタ（35・45）。
    Magenta = 5,
    /// シアン（36・46）。
    Cyan = 6,
    /// 白（37・47）。
    White = 7,
}

impl Colour {
    /// 30 や 40 からの差（0〜7）。
    pub const fn index(self) -> u8 {
        self as u8
    }

    /// 差（0〜7）に当たる色。範囲の外なら `None`。
    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(Self::Black),
            1 => Some(Self::Red),
            2 => Some(Self::Green),
            3 => Some(Self::Yellow),
            4 => Some(Self::Blue),
            5 => Some(Self::Magenta),
            6 => Some(Self::Cyan),
            7 => Some(Self::White),
            _ => None,
        }
    }

    /// `base`〜`base + 7` の値に当たる色。範囲の外なら `None`。
    pub(crate) const fn from_offset(param: u32, base: u32) -> Option<Self> {
        if param >= base && param - base < 8 {
            Self::from_index((param - base) as u8)
        } else {
            None
        }
    }
}

/// SGR のパラメーター（ECMA-48 8.3.117）のうち、ECMA-48 で決まるもの。
///
/// 同じ名前空間の、ほかの出典の値は [`crate::xterm::Sgr`]・[`crate::kitty::Sgr`] に置く。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Sgr {
    /// 0。既定の表示に戻す。
    Default,
    /// 1。太字（明るく）。
    Bold,
    /// 2。薄く。
    Faint,
    /// 3。斜体。
    Italicized,
    /// 4。下線（1 本）。
    SinglyUnderlined,
    /// 5。ゆっくり点滅。
    SlowlyBlinking,
    /// 6。速く点滅。
    RapidlyBlinking,
    /// 7。反転。
    NegativeImage,
    /// 8。隠す。
    Concealed,
    /// 9。取り消し線。
    CrossedOut,
    /// 21。二重下線。
    DoublyUnderlined,
    /// 22。太字でも薄くもない。
    NormalIntensity,
    /// 23。斜体（とフラクトゥール）をやめる。
    NotItalicized,
    /// 24。下線をやめる。
    NotUnderlined,
    /// 25。点滅をやめる。
    Steady,
    /// 27。反転をやめる。
    PositiveImage,
    /// 28。隠すのをやめる。
    Revealed,
    /// 29。取り消し線をやめる。
    NotCrossedOut,
    /// 30〜37。字の色。
    Foreground(Colour),
    /// 38。字の色を ISO 8613-6（ITU-T T.416）の形で指定する（ECMA-48 では予約）。
    /// 続く値は [`crate::t416::ColourSpecification`]。
    ForegroundT416,
    /// 39。字の色を既定に戻す。
    DefaultForeground,
    /// 40〜47。背景の色。
    Background(Colour),
    /// 48。背景の色を ISO 8613-6（ITU-T T.416）の形で指定する（ECMA-48 では予約）。
    BackgroundT416,
    /// 49。背景の色を既定に戻す。
    DefaultBackground,
}

impl Sgr {
    /// パラメーターの値。
    pub const fn param(self) -> u32 {
        match self {
            Self::Default => 0,
            Self::Bold => 1,
            Self::Faint => 2,
            Self::Italicized => 3,
            Self::SinglyUnderlined => 4,
            Self::SlowlyBlinking => 5,
            Self::RapidlyBlinking => 6,
            Self::NegativeImage => 7,
            Self::Concealed => 8,
            Self::CrossedOut => 9,
            Self::DoublyUnderlined => 21,
            Self::NormalIntensity => 22,
            Self::NotItalicized => 23,
            Self::NotUnderlined => 24,
            Self::Steady => 25,
            Self::PositiveImage => 27,
            Self::Revealed => 28,
            Self::NotCrossedOut => 29,
            Self::Foreground(c) => 30 + c.index() as u32,
            Self::ForegroundT416 => 38,
            Self::DefaultForeground => 39,
            Self::Background(c) => 40 + c.index() as u32,
            Self::BackgroundT416 => 48,
            Self::DefaultBackground => 49,
        }
    }

    /// パラメーターの値に当たる属性。ここで定義していない値なら `None`。
    pub const fn from_param(param: u32) -> Option<Self> {
        if let Some(c) = Colour::from_offset(param, 30) {
            return Some(Self::Foreground(c));
        }
        if let Some(c) = Colour::from_offset(param, 40) {
            return Some(Self::Background(c));
        }
        match param {
            0 => Some(Self::Default),
            1 => Some(Self::Bold),
            2 => Some(Self::Faint),
            3 => Some(Self::Italicized),
            4 => Some(Self::SinglyUnderlined),
            5 => Some(Self::SlowlyBlinking),
            6 => Some(Self::RapidlyBlinking),
            7 => Some(Self::NegativeImage),
            8 => Some(Self::Concealed),
            9 => Some(Self::CrossedOut),
            21 => Some(Self::DoublyUnderlined),
            22 => Some(Self::NormalIntensity),
            23 => Some(Self::NotItalicized),
            24 => Some(Self::NotUnderlined),
            25 => Some(Self::Steady),
            27 => Some(Self::PositiveImage),
            28 => Some(Self::Revealed),
            29 => Some(Self::NotCrossedOut),
            38 => Some(Self::ForegroundT416),
            39 => Some(Self::DefaultForeground),
            48 => Some(Self::BackgroundT416),
            49 => Some(Self::DefaultBackground),
            _ => None,
        }
    }
}

/// ED のパラメーター（ECMA-48 8.3.39）のうち、ECMA-48 で決まるもの。
///
/// 同じ名前空間の、ほかの出典の値は [`crate::xterm::EraseInPage`]・[`crate::kitty::EraseInPage`] に置く。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum EraseInPage {
    /// 0。今の位置から画面の終わりまで。
    ToEnd = 0,
    /// 1。画面の始めから今の位置まで（今の位置を含む）。
    FromStart = 1,
    /// 2。画面全体。
    All = 2,
}

impl EraseInPage {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる範囲。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            0 => Some(Self::ToEnd),
            1 => Some(Self::FromStart),
            2 => Some(Self::All),
            _ => None,
        }
    }
}

/// EL のパラメーター（ECMA-48 8.3.41）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum EraseInLine {
    /// 0。今の位置から行の終わりまで。
    ToEnd = 0,
    /// 1。行の始めから今の位置まで（今の位置を含む）。
    FromStart = 1,
    /// 2。行全体。
    All = 2,
}

impl EraseInLine {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる範囲。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            0 => Some(Self::ToEnd),
            1 => Some(Self::FromStart),
            2 => Some(Self::All),
            _ => None,
        }
    }
}

/// TBC のパラメーター（ECMA-48 8.3.154）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum TabulationClear {
    /// 0。今の位置の文字タブを消す。
    CharacterAtActivePosition = 0,
    /// 3。すべての文字タブを消す。
    AllCharacter = 3,
}

impl TabulationClear {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる消し方。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            0 => Some(Self::CharacterAtActivePosition),
            3 => Some(Self::AllCharacter),
            _ => None,
        }
    }
}

/// DSR のパラメーター（ECMA-48 8.3.35）。報告と要求が同じ名前空間に入る。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum DeviceStatus {
    /// 0。準備ができていて、異常は無い（報告）。
    Ready = 0,
    /// 5。DSR を要求する。
    StatusRequest = 5,
    /// 6。今の位置を CPR で報告するよう要求する。
    PositionRequest = 6,
}

impl DeviceStatus {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる状態。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            0 => Some(Self::Ready),
            5 => Some(Self::StatusRequest),
            6 => Some(Self::PositionRequest),
            _ => None,
        }
    }
}
