//! DEC が決めた私用の制御機能の識別子と値（DEC STD 070、VT100・VT510 の手引き）。

use crate::spec::ecma48::{numeric_parameter, write_csi, CsiKey, C0};
use crate::spec::iso646::{ascii, Byte94};
use crate::WriteSequence;

/// 94 文字集合 DEC Special Graphics（[`special_graphics`]）の終端バイト。私用の範囲（03/00〜03/15）の値。
pub const SPECIAL_GRAPHICS: u8 = b'0';

/// DEC Special Graphics（罫線などの字の 94 文字集合）で `byte` に当たる字を、Unicode の字で返す。
///
/// DEC が決めたのは字の形（横線、ひし形など）なので、それに当たる Unicode の字を返す。
/// 置き換わるのは 05/15〜07/14 の 32 個で、02/01〜05/14 の 62 個は ASCII のまま（VT100 の利用者の手引き、表 3-9
/// <https://vt100.net/docs/vt100-ug/chapter3.html>）。
#[inline]
pub const fn special_graphics(byte: Byte94) -> char {
    match byte {
        Byte94::Byte0x21
        | Byte94::Byte0x22
        | Byte94::Byte0x23
        | Byte94::Byte0x24
        | Byte94::Byte0x25
        | Byte94::Byte0x26
        | Byte94::Byte0x27
        | Byte94::Byte0x28
        | Byte94::Byte0x29
        | Byte94::Byte0x2A
        | Byte94::Byte0x2B
        | Byte94::Byte0x2C
        | Byte94::Byte0x2D
        | Byte94::Byte0x2E
        | Byte94::Byte0x2F
        | Byte94::Byte0x30
        | Byte94::Byte0x31
        | Byte94::Byte0x32
        | Byte94::Byte0x33
        | Byte94::Byte0x34
        | Byte94::Byte0x35
        | Byte94::Byte0x36
        | Byte94::Byte0x37
        | Byte94::Byte0x38
        | Byte94::Byte0x39
        | Byte94::Byte0x3A
        | Byte94::Byte0x3B
        | Byte94::Byte0x3C
        | Byte94::Byte0x3D
        | Byte94::Byte0x3E
        | Byte94::Byte0x3F
        | Byte94::Byte0x40
        | Byte94::Byte0x41
        | Byte94::Byte0x42
        | Byte94::Byte0x43
        | Byte94::Byte0x44
        | Byte94::Byte0x45
        | Byte94::Byte0x46
        | Byte94::Byte0x47
        | Byte94::Byte0x48
        | Byte94::Byte0x49
        | Byte94::Byte0x4A
        | Byte94::Byte0x4B
        | Byte94::Byte0x4C
        | Byte94::Byte0x4D
        | Byte94::Byte0x4E
        | Byte94::Byte0x4F
        | Byte94::Byte0x50
        | Byte94::Byte0x51
        | Byte94::Byte0x52
        | Byte94::Byte0x53
        | Byte94::Byte0x54
        | Byte94::Byte0x55
        | Byte94::Byte0x56
        | Byte94::Byte0x57
        | Byte94::Byte0x58
        | Byte94::Byte0x59
        | Byte94::Byte0x5A
        | Byte94::Byte0x5B
        | Byte94::Byte0x5C
        | Byte94::Byte0x5D
        | Byte94::Byte0x5E => ascii(byte),
        Byte94::Byte0x5F => ' ',
        Byte94::Byte0x60 => '◆',
        Byte94::Byte0x61 => '▒',
        Byte94::Byte0x62 => '␉',
        Byte94::Byte0x63 => '␌',
        Byte94::Byte0x64 => '␍',
        Byte94::Byte0x65 => '␊',
        Byte94::Byte0x66 => '°',
        Byte94::Byte0x67 => '±',
        Byte94::Byte0x68 => '␤',
        Byte94::Byte0x69 => '␋',
        Byte94::Byte0x6A => '┘',
        Byte94::Byte0x6B => '┐',
        Byte94::Byte0x6C => '┌',
        Byte94::Byte0x6D => '└',
        Byte94::Byte0x6E => '┼',
        Byte94::Byte0x6F => '⎺',
        Byte94::Byte0x70 => '⎻',
        Byte94::Byte0x71 => '─',
        Byte94::Byte0x72 => '⎼',
        Byte94::Byte0x73 => '⎽',
        Byte94::Byte0x74 => '├',
        Byte94::Byte0x75 => '┤',
        Byte94::Byte0x76 => '┴',
        Byte94::Byte0x77 => '┬',
        Byte94::Byte0x78 => '│',
        Byte94::Byte0x79 => '≤',
        Byte94::Byte0x7A => '≥',
        Byte94::Byte0x7B => 'π',
        Byte94::Byte0x7C => '≠',
        Byte94::Byte0x7D => '£',
        Byte94::Byte0x7E => '·',
    }
}

byte_enum! {
    /// 中間バイトの無い `ESC Fp` の Fp（03/00〜03/15、ECMA-35 13.3.3 の私用）のうち、DEC が決めたもの。
    pub enum EscFinal {
        /// DECSC（`ESC 7`）。カーソルと、それに付く状態（文字集合の指定と選択を含む）を保存する。
        Decsc = 0x37,
        /// DECRC（`ESC 8`）。DECSC で保存したものを戻す。
        Decrc = 0x38,
        /// DECKPAM（`ESC =`）。キーパッドをアプリケーションの形にする。
        Deckpam = 0x3D,
        /// DECKPNM（`ESC >`）。キーパッドを数字の形にする。
        Deckpnm = 0x3E,
    }
}

/// `ESC Fp` の形で書く。
impl WriteSequence for EscFinal {
    fn write(&self, out: &mut impl Extend<u8>) {
        out.extend([C0::Esc.into(), (*self).into()]);
    }
}

byte_enum! {
    /// `ESC # F`（中間バイト `#`、02/03）の終端バイト F のうち、DEC が決めたもの。
    pub enum HashFinal {
        /// DECALN（`ESC # 8`）。画面を `E` で埋める（画面の位置合わせの試験）。
        Decaln = 0x38,
    }
}

impl HashFinal {
    /// 中間バイト `#`。
    pub const INTERMEDIATE: u8 = 0x23;
}

byte_enum! {
    /// C1 制御文字のうち、ECMA-48 第 5 版に無く DEC が使い続けているもの。値は 8 ビットでの 1 バイトの表し方。
    ///
    /// 7 ビットでは `ESC Fe`（Fe = 値 − 0x40）で表す。
    pub enum C1 {
        /// IND（INDEX、08/04 または `ESC D`）。ECMA-48 は第 5 版で削除した（付属書 F.8.2）。VT100 の手引きが定義する。
        Ind = 0x84,
    }
}

impl C1 {
    /// 7 ビットの表し方 `ESC Fe` の Fe。
    pub const fn esc_final(self) -> u8 {
        self as u8 - 0x40
    }

    /// `ESC Fe` の Fe に当たる制御文字。ここで定義していない値なら `None`。
    pub fn from_esc_final(byte: u8) -> Option<Self> {
        match byte {
            0x40..=0x5F => Self::try_from(byte + 0x40).ok(),
            _ => None,
        }
    }
}

/// DEC が決めた制御シーケンス（VT510 の手引き）。
///
/// 1 つのキーを 1 つの variant にし、端末が受けるか送るかは型に持たせない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlSequence {
    /// DECSTBM（`CSI Pt;Pb r`）。上下のスクロール範囲を決める。
    Decstbm,
    /// DECSET（`CSI ? Pm h`）。DEC の私用のモードを立てる。パラメーターは [`PrivateMode`] など。
    Decset,
    /// DECRST（`CSI ? Pm l`）。DEC の私用のモードを下ろす。
    Decrst,
    /// DECRQM（`CSI Pa $ p`）。ANSI のモードの状態を問い合わせる。
    DecrqmAnsi,
    /// DECRQM（`CSI ? Pd $ p`）。DEC の私用のモードの状態を問い合わせる。
    DecrqmPrivate,
    /// DECRPM（`CSI Pa;Ps $ y`）。ANSI のモードの状態の報告。状態は [`ModeStatus`]。
    DecrpmAnsi,
    /// DECRPM（`CSI ? Pd;Ps $ y`）。DEC の私用のモードの状態の報告。
    DecrpmPrivate,
    /// DECSCUSR（`CSI Ps SP q`）。カーソルの形を決める。パラメーターは [`CursorStyle`] など。
    Decscusr,
    /// DECCARA（`CSI Pt;Pl;Pb;Pr;Ps… $ r`）。矩形の範囲の属性を変える。
    Deccara,
    /// DECRARA（`CSI Pt;Pl;Pb;Pr;Ps… $ t`）。矩形の範囲の属性を反転する。
    Decrara,
    /// DECSACE（`CSI Ps * x`）。DECCARA・DECRARA の範囲の形を決める。パラメーターは [`AttributeChangeExtent`]。
    Decsace,
    /// Secondary DA（`CSI > Ps c`）。問い合わせと、その返答（`CSI > Pp;Pv;Pc c`）の両方に使う。
    SecondaryDa,
    /// Primary DA の返答（`CSI ? Ps… c`）。問い合わせは ECMA-48 の DA（`CSI c`）。
    PrimaryDaReport,
    /// DSR の DEC の私用の形（`CSI ? Ps n`）。パラメーターは [`PrivateDeviceStatus`]。
    PrivateDsr,
    /// DECXCPR（`CSI ? Pl;Pc R`）。`CSI ? 6 n` への返答で、カーソルの位置を報告する。
    Decxcpr,
    /// DECSTR（`CSI ! p`）。画面の内容とカーソルの位置を残して、端末の設定を初期に戻す。
    Decstr,
    /// DECSED（`CSI ? Ps J`）。ED と同じ範囲のうち、DECSCA で守られていない字を消す。パラメーターは
    /// [`crate::spec::ecma48::EraseInPage`]。
    Decsed,
    /// DECSEL（`CSI ? Ps K`）。EL と同じ範囲のうち、DECSCA で守られていない字を消す。パラメーターは
    /// [`crate::spec::ecma48::EraseInLine`]。
    Decsel,
    /// DECSCA（`CSI Ps " q`）。続けて書く字を、DECSED・DECSEL から守るか。パラメーターは [`CharacterProtection`]。
    Decsca,
    /// DECIC（`CSI Pn ' }`）。スクロール範囲のすべての行で、カーソルの列に空の列を挿入する。
    Decic,
    /// DECDC（`CSI Pn ' ~`）。スクロール範囲のすべての行で、カーソルの列から列を削除する。
    Decdc,
}

impl ControlSequence {
    /// この機能のキー。
    pub const fn key(self) -> CsiKey {
        let (marker, intermediate, final_byte) = match self {
            Self::Decstbm => (None, None, b'r'),
            Self::Decset => (Some(b'?'), None, b'h'),
            Self::Decrst => (Some(b'?'), None, b'l'),
            Self::DecrqmAnsi => (None, Some(b'$'), b'p'),
            Self::DecrqmPrivate => (Some(b'?'), Some(b'$'), b'p'),
            Self::DecrpmAnsi => (None, Some(b'$'), b'y'),
            Self::DecrpmPrivate => (Some(b'?'), Some(b'$'), b'y'),
            Self::Decscusr => (None, Some(b' '), b'q'),
            Self::Deccara => (None, Some(b'$'), b'r'),
            Self::Decrara => (None, Some(b'$'), b't'),
            Self::Decsace => (None, Some(b'*'), b'x'),
            Self::SecondaryDa => (Some(b'>'), None, b'c'),
            Self::PrimaryDaReport => (Some(b'?'), None, b'c'),
            Self::PrivateDsr => (Some(b'?'), None, b'n'),
            Self::Decxcpr => (Some(b'?'), None, b'R'),
            Self::Decstr => (None, Some(b'!'), b'p'),
            Self::Decsed => (Some(b'?'), None, b'J'),
            Self::Decsel => (Some(b'?'), None, b'K'),
            Self::Decsca => (None, Some(b'"'), b'q'),
            Self::Decic => (None, Some(b'\''), b'}'),
            Self::Decdc => (None, Some(b'\''), b'~'),
        };
        CsiKey::new(marker, intermediate, final_byte)
    }

    /// キーに当たる機能。ここで定義していないキーなら `None`。
    pub const fn from_key(key: CsiKey) -> Option<Self> {
        match (key.private_marker, key.intermediate, key.final_byte) {
            (None, None, b'r') => Some(Self::Decstbm),
            (Some(b'?'), None, b'h') => Some(Self::Decset),
            (Some(b'?'), None, b'l') => Some(Self::Decrst),
            (None, Some(b'$'), b'p') => Some(Self::DecrqmAnsi),
            (Some(b'?'), Some(b'$'), b'p') => Some(Self::DecrqmPrivate),
            (None, Some(b'$'), b'y') => Some(Self::DecrpmAnsi),
            (Some(b'?'), Some(b'$'), b'y') => Some(Self::DecrpmPrivate),
            (None, Some(b' '), b'q') => Some(Self::Decscusr),
            (None, Some(b'$'), b'r') => Some(Self::Deccara),
            (None, Some(b'$'), b't') => Some(Self::Decrara),
            (None, Some(b'*'), b'x') => Some(Self::Decsace),
            (Some(b'>'), None, b'c') => Some(Self::SecondaryDa),
            (Some(b'?'), None, b'c') => Some(Self::PrimaryDaReport),
            (Some(b'?'), None, b'n') => Some(Self::PrivateDsr),
            (Some(b'?'), None, b'R') => Some(Self::Decxcpr),
            (None, Some(b'!'), b'p') => Some(Self::Decstr),
            (Some(b'?'), None, b'J') => Some(Self::Decsed),
            (Some(b'?'), None, b'K') => Some(Self::Decsel),
            (None, Some(b'"'), b'q') => Some(Self::Decsca),
            (None, Some(b'\''), b'}') => Some(Self::Decic),
            (None, Some(b'\''), b'~') => Some(Self::Decdc),
            _ => None,
        }
    }
}

number_enum! {
    /// SM・RM の ANSI のモードのうち、ECMA-48 第 5 版に無く DEC が定義しているもの。
    ///
    /// ECMA-48 第 5 版にあるものは [`crate::spec::ecma48::Mode`] に置く。
    pub enum Mode {
        /// LNM（20）。LF・VT・FF で左端にも戻る。ECMA-48 は第 5 版で削除した（7.2 の 20、付属書 F.5.2）。
        /// VT100 の手引きが ANSI のモード 20 として定義する。
        Lnm = 20,
    }
}

number_enum! {
    /// DEC の私用のモード（`CSI ? Pm h` など）のうち、DEC が決めたもの。
    ///
    /// 同じ名前空間の、ほかの出典の値は [`crate::spec::xterm::PrivateMode`]・[`crate::spec::contour::PrivateMode`]・
    /// [`crate::spec::kitty::PrivateMode`] に置く。
    pub enum PrivateMode {
        /// DECCKM（1）。カーソルキーをアプリケーションの形にする。
        Decckm = 1,
        /// DECOM（6）。カーソルの位置をスクロール範囲の左上から数える。
        Decom = 6,
        /// DECAWM（7）。右端で自動で折り返す。
        Decawm = 7,
        /// DECTCEM（25）。カーソルを表示する。
        Dectcem = 25,
        /// DECNKM（66）。キーパッドをアプリケーションの形にする（`ESC =`・`ESC >` と同じ状態）。
        Decnkm = 66,
    }
}

number_enum! {
    /// DSR の DEC の私用の形（`CSI ? Ps n`）のパラメーター。
    pub enum PrivateDeviceStatus {
        /// 6。カーソルの位置を DECXCPR で報告するよう要求する。
        ExtendedPositionRequest = 6,
    }
}

number_enum! {
    /// DECRPM で報告するモードの状態。
    pub enum ModeStatus {
        /// 0。そのモードを知らない。
        NotRecognized = 0,
        /// 1。立っている。
        Set = 1,
        /// 2。下りている。
        Reset = 2,
        /// 3。立ったままで変えられない。
        PermanentlySet = 3,
        /// 4。下りたままで変えられない。
        PermanentlyReset = 4,
    }
}

/// Primary DA の返答（`CSI ? Ps ; … c`）で名乗る属性の番号。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrimaryDeviceAttributes<'a>(pub &'a [u32]);

impl WriteSequence for PrimaryDeviceAttributes<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        let attributes = self.0.iter().map(|&a| a.into());
        write_csi(out, ControlSequence::PrimaryDaReport.key(), attributes);
    }
}

/// Secondary DA の返答（`CSI > Pp ; Pv ; Pc c`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecondaryDeviceAttributes {
    /// 端末の種類（Pp）。
    pub terminal_type: u32,

    /// 版（Pv）。
    pub version: u32,

    /// ROM の番号（Pc）。
    pub rom: u32,
}

impl WriteSequence for SecondaryDeviceAttributes {
    fn write(&self, out: &mut impl Extend<u8>) {
        let parameters = [self.terminal_type, self.version, self.rom].map(u64::from);
        write_csi(out, ControlSequence::SecondaryDa.key(), parameters);
    }
}

/// DECXCPR（`CSI ? 行 ; 列 R`）で報告する、カーソルの位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtendedCursorPositionReport {
    /// 行（1 始まり）。
    pub row: u64,

    /// 列（1 始まり）。
    pub column: u64,
}

impl WriteSequence for ExtendedCursorPositionReport {
    fn write(&self, out: &mut impl Extend<u8>) {
        write_csi(out, ControlSequence::Decxcpr.key(), [self.row, self.column]);
    }
}

/// DECRQM で問い合わせるモードの名前空間。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeKind {
    /// ANSI のモード（`CSI Pa $ p`）。
    Ansi,

    /// DEC の私用のモード（`CSI ? Pd $ p`）。
    Private,
}

/// DECRQM で問い合わせるモード。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeQuery {
    /// 名前空間。
    pub kind: ModeKind,

    /// 書かれたままの番号（知らない番号も返答でそのまま返す）。
    pub number: u32,
}

/// DECRPM（`CSI Pa ; Ps $ y`・`CSI ? Pd ; Ps $ y`）で報告する、モードの状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeReport {
    /// 問い合わせたモード。
    pub query: ModeQuery,

    /// モードの状態。
    pub status: ModeStatus,
}

impl WriteSequence for ModeReport {
    fn write(&self, out: &mut impl Extend<u8>) {
        let sequence = match self.query.kind {
            ModeKind::Ansi => ControlSequence::DecrpmAnsi,
            ModeKind::Private => ControlSequence::DecrpmPrivate,
        };
        let parameters = [self.query.number, self.status.into()].map(u64::from);
        write_csi(out, sequence.key(), parameters);
    }
}

number_enum! {
    /// DECSCUSR のパラメーターのうち、DEC（VT520）が決めたもの。
    ///
    /// 棒の形（5・6）は [`crate::spec::xterm::CursorStyle`] に置く。
    pub enum CursorStyle {
        /// 0。点滅するブロック（既定）。
        Default = 0,
        /// 1。点滅するブロック。
        BlinkingBlock = 1,
        /// 2。点滅しないブロック。
        SteadyBlock = 2,
        /// 3。点滅する下線。
        BlinkingUnderline = 3,
        /// 4。点滅しない下線。
        SteadyUnderline = 4,
    }
}

number_enum! {
    /// DECSCA のパラメーター。続けて書く字を、DECSED・DECSEL で消せるか。
    pub enum CharacterProtection {
        /// 0。消せる（既定。2 と同じ）。
        Default = 0,
        /// 1。消せない。
        Protected = 1,
        /// 2。消せる。
        Erasable = 2,
    }
}

number_enum! {
    /// DECSACE のパラメーター。DECCARA・DECRARA が属性を変える範囲の形。
    pub enum AttributeChangeExtent {
        /// 0。流れ（既定。1 と同じ）。
        Default = 0,
        /// 1。流れ。始めの位置から終わりの位置まで、行をまたいで続ける。
        Stream = 1,
        /// 2。矩形。
        Rectangle = 2,
    }
}

/// DECSTBM（`CSI Pt;Pb r`）が決めるスクロール範囲。行は 1 から数える（原点モードでの読み替えの前）。
///
/// 範囲として成り立つか（上が下より前か）と、画面の大きさに合わせた丸めは、端末が決める。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollingRegion {
    /// 上の行（Pt）。
    pub top: u32,

    /// 下の行（Pb）。`None` は画面の最後の行。
    pub bottom: Option<u32>,
}

impl ScrollingRegion {
    /// パラメーターを、省略の値を当てて読む。省略と 0 は、上の行なら 1、下の行なら画面の最後の行。
    pub fn new(top: Option<u32>, bottom: Option<u32>) -> Self {
        Self {
            top: numeric_parameter(top),
            bottom: bottom.filter(|&row| row != 0),
        }
    }
}

/// 上下のマージン（スクロール範囲の上端と下端の行）と、それで決まるカーソルの行き先（VT510 の手引きの CUU・CUD・DECOM）。
///
/// 行の番号は、画面の最初の行を 0 とも 1 とも決めない。引数と返り値は、`top`・`bottom` と同じ数え方の番号。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerticalMargins {
    /// 上のマージンの行。
    pub top: usize,

    /// 下のマージンの行。
    pub bottom: usize,
}

impl VerticalMargins {
    /// `row` から `count` 行上へ動かした行。上のマージンで止まる。すでに上のマージンより上にいれば、画面の最初の行
    /// `first_row` で止まる。
    #[inline]
    pub const fn up(self, row: usize, count: usize, first_row: usize) -> usize {
        let limit = if row >= self.top { self.top } else { first_row };
        let moved = row.saturating_sub(count);
        if moved > limit {
            moved
        } else {
            limit
        }
    }

    /// `row` から `count` 行下へ動かした行。下のマージンで止まる。すでに下のマージンより下にいれば、画面の最後の行
    /// `last_row` で止まる。
    #[inline]
    pub const fn down(self, row: usize, count: usize, last_row: usize) -> usize {
        let limit = if row <= self.bottom {
            self.bottom
        } else {
            last_row
        };
        let moved = row.saturating_add(count);
        if moved < limit {
            moved
        } else {
            limit
        }
    }

    /// 原点モード（DECOM）で、上のマージンから `offset` 行下の行。マージンの外には出ないので、下のマージンで止まる。
    #[inline]
    pub const fn origin_row(self, offset: usize) -> usize {
        let row = self.top.saturating_add(offset);
        if row < self.bottom {
            row
        } else {
            self.bottom
        }
    }
}

/// DECCARA・DECRARA（`CSI Pt;Pl;Pb;Pr;Ps… $ r`・`$ t`）の範囲。位置は 1 から数える（原点モードでの読み替えの前）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RectangularArea {
    /// 上の行（Pt）。
    pub top: u32,

    /// 左の列（Pl）。
    pub left: u32,

    /// 下の行（Pb）。`None` は最後の行。
    pub bottom: Option<u32>,

    /// 右の列（Pr）。`None` は最後の列。
    pub right: Option<u32>,
}

impl RectangularArea {
    /// 範囲を表すパラメーターの数。
    pub const PARAMETERS: usize = 4;

    /// パラメーターを、省略の値を当てて読む。省略と 0 は、上と左なら 1、下と右なら最後の行と列。
    pub fn new(
        top: Option<u32>,
        left: Option<u32>,
        bottom: Option<u32>,
        right: Option<u32>,
    ) -> Self {
        Self {
            top: numeric_parameter(top),
            left: numeric_parameter(left),
            bottom: bottom.filter(|&row| row != 0),
            right: right.filter(|&column| column != 0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c1_as_escape_sequence() {
        assert_eq!(C1::Ind.esc_final(), b'D');
        for byte in 0..=u8::MAX {
            let expected = (byte == b'D').then_some(C1::Ind);
            assert_eq!(C1::from_esc_final(byte), expected, "{byte:#04x}");
        }
    }

    // `key` と `from_key` は別々に書いた表なので、互いに逆になっていることを確かめる。
    #[test]
    fn control_sequence_keys() {
        let cases = [
            (ControlSequence::Decstbm, CsiKey::new(None, None, b'r')),
            (ControlSequence::Decset, CsiKey::new(Some(b'?'), None, b'h')),
            (ControlSequence::Decrst, CsiKey::new(Some(b'?'), None, b'l')),
            (
                ControlSequence::DecrqmAnsi,
                CsiKey::new(None, Some(b'$'), b'p'),
            ),
            (
                ControlSequence::DecrqmPrivate,
                CsiKey::new(Some(b'?'), Some(b'$'), b'p'),
            ),
            (
                ControlSequence::DecrpmAnsi,
                CsiKey::new(None, Some(b'$'), b'y'),
            ),
            (
                ControlSequence::DecrpmPrivate,
                CsiKey::new(Some(b'?'), Some(b'$'), b'y'),
            ),
            (
                ControlSequence::Decscusr,
                CsiKey::new(None, Some(b' '), b'q'),
            ),
            (
                ControlSequence::Deccara,
                CsiKey::new(None, Some(b'$'), b'r'),
            ),
            (
                ControlSequence::Decrara,
                CsiKey::new(None, Some(b'$'), b't'),
            ),
            (
                ControlSequence::Decsace,
                CsiKey::new(None, Some(b'*'), b'x'),
            ),
            (
                ControlSequence::SecondaryDa,
                CsiKey::new(Some(b'>'), None, b'c'),
            ),
            (
                ControlSequence::PrimaryDaReport,
                CsiKey::new(Some(b'?'), None, b'c'),
            ),
            (
                ControlSequence::PrivateDsr,
                CsiKey::new(Some(b'?'), None, b'n'),
            ),
            (
                ControlSequence::Decxcpr,
                CsiKey::new(Some(b'?'), None, b'R'),
            ),
            (ControlSequence::Decstr, CsiKey::new(None, Some(b'!'), b'p')),
            (ControlSequence::Decsed, CsiKey::new(Some(b'?'), None, b'J')),
            (ControlSequence::Decsel, CsiKey::new(Some(b'?'), None, b'K')),
            (ControlSequence::Decsca, CsiKey::new(None, Some(b'"'), b'q')),
            (ControlSequence::Decic, CsiKey::new(None, Some(b'\''), b'}')),
            (ControlSequence::Decdc, CsiKey::new(None, Some(b'\''), b'~')),
        ];
        for (sequence, key) in cases {
            assert_eq!(sequence.key(), key);
            assert_eq!(ControlSequence::from_key(key), Some(sequence));
        }
        crate::test_support::check_csi_keys(
            |key| ControlSequence::from_key(key).is_some(),
            &cases.map(|(_, key)| key),
        );
    }

    #[test]
    fn reports_are_written() {
        use crate::test_support::written;
        assert_eq!(
            written(|out| PrimaryDeviceAttributes(&[1, 2]).write(out)),
            b"\x1b[?1;2c"
        );
        assert_eq!(
            written(|out| PrimaryDeviceAttributes(&[]).write(out)),
            b"\x1b[?c"
        );
        let attributes = SecondaryDeviceAttributes {
            terminal_type: 0,
            version: 276,
            rom: 1,
        };
        assert_eq!(written(|out| attributes.write(out)), b"\x1b[>0;276;1c");
        let position = ExtendedCursorPositionReport { row: 3, column: 40 };
        assert_eq!(written(|out| position.write(out)), b"\x1b[?3;40R");
        for (kind, number, status, expected) in [
            (
                ModeKind::Ansi,
                0,
                ModeStatus::NotRecognized,
                &b"\x1b[0;0$y"[..],
            ),
            (ModeKind::Private, 2004, ModeStatus::Set, b"\x1b[?2004;1$y"),
            (
                ModeKind::Private,
                u32::MAX,
                ModeStatus::Reset,
                b"\x1b[?4294967295;2$y",
            ),
        ] {
            let query = ModeQuery { kind, number };
            let report = ModeReport { query, status };
            assert_eq!(written(|out| report.write(out)), expected);
        }
    }

    const MARGINS: VerticalMargins = VerticalMargins { top: 2, bottom: 6 };

    #[test]
    fn up_stops_at_the_top_margin_or_the_first_row() {
        assert_eq!(MARGINS.up(4, 1, 0), 3);
        assert_eq!(MARGINS.up(4, 9, 0), 2);
        assert_eq!(MARGINS.up(8, 9, 0), 2);
        assert_eq!(MARGINS.up(1, 9, 0), 0);
    }

    #[test]
    fn down_stops_at_the_bottom_margin_or_the_last_row() {
        assert_eq!(MARGINS.down(4, 1, 9), 5);
        assert_eq!(MARGINS.down(4, 9, 9), 6);
        assert_eq!(MARGINS.down(0, 9, 9), 6);
        assert_eq!(MARGINS.down(8, 9, 9), 9);
    }

    /// どれだけ大きな行の位置も、下のマージンに収まる（足し算があふれない）。
    #[test]
    fn origin_rows_stay_between_the_margins() {
        assert_eq!(MARGINS.origin_row(0), 2);
        assert_eq!(MARGINS.origin_row(1), 3);
        assert_eq!(MARGINS.origin_row(usize::MAX), 6);
    }
}
