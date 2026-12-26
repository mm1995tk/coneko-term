//! xterm が決めた制御機能の識別子と値（xterm の「Xterm Control Sequences」、以下 ctlseqs）。
//!
//! ほかの端末が決め、引ける文書が ctlseqs だけのもの（AT&T 610 の 12、urxvt の 1015、
//! SCO の `CSI s`・`CSI u`、aixterm の SGR 90〜97・100〜107）もここに置き、元の出典を doc コメントに書く。
//!
//! OSC の終わりには、ECMA-48 の ST（[`crate::spec::ecma48::C1::St`]）のほか、xterm の慣習で BEL
//! （[`crate::spec::ecma48::C0::Bel`]）も使う。

use crate::spec::ecma48::{write_csi, write_decimal, Colour, CsiKey, C0, C1, SS3};
use crate::spec::rfc4648::write_base64;
use crate::spec::t416::{ColourSpecification, SpecifiedColour};
use crate::support::WriteSequence;

/// xterm の制御シーケンス。
///
/// 1 つのキーを 1 つの variant にし、端末が受けるか送るかは型に持たせない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

number_enum! {
    /// DEC の私用のモード（`CSI ? Pm h` など）のうち、xterm の ctlseqs が決めたもの。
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
}

/// SGR のパラメーターのうち、xterm の ctlseqs が決めたもの。元は aixterm。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
            Self::BrightForeground(c) => 90 + c as u32,
            Self::BrightBackground(c) => 100 + c as u32,
        }
    }

    /// パラメーターの値に当たる属性。ここで定義していない値なら `None`。
    pub fn from_param(param: u32) -> Option<Self> {
        if let Some(c) = Colour::from_offset(param, 90) {
            return Some(Self::BrightForeground(c));
        }
        if let Some(c) = Colour::from_offset(param, 100) {
            return Some(Self::BrightBackground(c));
        }
        None
    }
}

number_enum! {
    /// ED のパラメーターのうち、xterm の ctlseqs が決めたもの。
    pub enum EraseInPage {
        /// 3。保存した行（スクロールバック）を消す。
        SavedLines = 3,
    }
}

number_enum! {
    /// DECSCUSR のパラメーターのうち、xterm の ctlseqs が足したもの。
    pub enum CursorStyle {
        /// 5。点滅する棒。
        BlinkingBar = 5,

        /// 6。点滅しない棒。
        SteadyBar = 6,
    }
}

number_enum! {
    /// OSC（`ESC ] Ps ; Pt ST`）の Ps のうち、xterm の ctlseqs が決めたもの。
    ///
    /// 終わりは ECMA-48 の ST（[`crate::spec::ecma48::C1::St`]）のほか、xterm の慣習で BEL
    /// （[`crate::spec::ecma48::C0::Bel`]）も使う。
    pub enum OperatingSystemCommand {
        /// 0。アイコン名と窓の題名を変える。
        IconNameAndWindowTitle = 0,

        /// 1。アイコン名を変える。
        IconName = 1,

        /// 2。窓の題名を変える。
        WindowTitle = 2,

        /// 4。色の番号の色を変える（`4;c;spec`）。spec が [`QUERY`] なら問い合わせ。
        ChangeColourNumber = 4,

        /// 10。文字の前景の色を変える。続く指定は次の番号（11・12…）の色に当たる。
        ChangeForegroundColour = 10,

        /// 11。文字の背景の色を変える。続く指定は次の番号の色に当たる。
        ChangeBackgroundColour = 11,

        /// 12。カーソルの色を変える。続く指定は次の番号の色に当たる。
        ChangeCursorColour = 12,

        /// 52。選択（クリップボードなど）のデータを書く・問い合わせる（`52;Pc;Pd`）。Pc は [`Selection`]。
        ManipulateSelectionData = 52,

        /// 104。色の番号の色を既定に戻す。番号が無ければすべて。
        ResetColourNumber = 104,

        /// 110。文字の前景の色を既定に戻す。
        ResetForegroundColour = 110,

        /// 111。文字の背景の色を既定に戻す。
        ResetBackgroundColour = 111,

        /// 112。カーソルの色を既定に戻す。
        ResetCursorColour = 112,
    }
}

/// [`sgr_colour`] で色が読めない理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SgrColourError {
    /// 色の指定の種類が [`ColourSpecification`] に無い。種類だけを読んだところで止まっている。
    UnknownSpecification,

    /// 値が足りないか、255 を超える。
    InvalidValue,
}

/// SGR 38・48・58 に続くパラメーター（色の指定の種類から後ろ）から、`38 ; 2 ; Pr ; Pg ; Pb` と `38 ; 5 ; Ps` の形の
/// 色を読む。`parameters` は、色に使った分だけ進む。値が 255 を超えるときも、その色の分は全部進む。
///
/// サブパラメーターの形（`38 : 2 : Pi : Pr : Pg : Pb`）は [`sgr_colour_from_subparameters`] で読む。
pub fn sgr_colour(
    parameters: &mut impl Iterator<Item = u32>,
) -> Result<SpecifiedColour, SgrColourError> {
    let specification = parameters.next().ok_or(SgrColourError::InvalidValue)?;
    let colour = match ColourSpecification::try_from(specification) {
        Ok(ColourSpecification::Direct) => {
            match (parameters.next(), parameters.next(), parameters.next()) {
                (Some(red), Some(green), Some(blue)) => SpecifiedColour::direct(red, green, blue),
                (None, ..) | (_, None, _) | (.., None) => None,
            }
        }
        Ok(ColourSpecification::Indexed) => parameters.next().and_then(SpecifiedColour::indexed),
        Err(_) => return Err(SgrColourError::UnknownSpecification),
    };
    colour.ok_or(SgrColourError::InvalidValue)
}

/// SGR 38・48・58 に続くサブパラメーター（色の指定の種類から後ろ）から、`38 : 2 : Pi : Pr : Pg : Pb` と `38 : 5 : Ps` の
/// 形の色を読む。色空間（Pi）は、xterm の決まりのとおり無視する。
///
/// 種類が [`ColourSpecification`] に無い、値が足りない、値が 255 を超えるときは `None`。
pub fn sgr_colour_from_subparameters(subparameters: &[u32]) -> Option<SpecifiedColour> {
    let (&specification, values) = subparameters.split_first()?;
    match ColourSpecification::try_from(specification).ok()? {
        ColourSpecification::Direct => {
            let &[_colour_space, red, green, blue, ..] = values else {
                return None;
            };
            SpecifiedColour::direct(red, green, blue)
        }
        ColourSpecification::Indexed => SpecifiedColour::indexed(*values.first()?),
    }
}

/// SGR 38・48・58 に続く色を、区切りが `:` でも `;` でも読む。xterm の決まりで、`;` で始めた指定は途中から `:` に
/// 変えられる（`38 ; 5 : Ps`）が、`:` の後は `;` に戻れない。
///
/// `subparameters` は 38・48・58 に `:` で続く値、`parameters` はその後の `;` 区切りのパラメーター（1 つの中の値は `:` 区切り）。
/// `parameters` は、色に使った分だけ進む。色の種類が [`ColourSpecification`] に無いときは、その 1 つだけ進む。
pub fn read_sgr_colour<'a>(
    subparameters: &[u32],
    parameters: &mut (impl Iterator<Item = &'a [u32]> + Clone),
) -> Result<SpecifiedColour, SgrColourError> {
    if !subparameters.is_empty() {
        return sgr_colour_from_subparameters(subparameters).ok_or(SgrColourError::InvalidValue);
    }
    match parameters.clone().next() {
        Some(field @ &[specification, _, ..])
            if ColourSpecification::try_from(specification).is_ok() =>
        {
            parameters.next();
            sgr_colour_from_subparameters(field).ok_or(SgrColourError::InvalidValue)
        }
        Some(_) | None => {
            let mut values = parameters
                .scan(false, |ended, field| {
                    let read = !*ended;
                    *ended = field.len() > 1;
                    read.then_some(field)
                })
                .flatten()
                .copied();
            sgr_colour(&mut values)
        }
    }
}

/// 色を、SGR 38・48・58 に続けて書くパラメーター（`2 ; Pr ; Pg ; Pb` か `5 ; Ps`）にする。[`sgr_colour`] の逆。
pub fn sgr_colour_parameters(colour: SpecifiedColour) -> impl Iterator<Item = u32> {
    let (specification, values) = match colour {
        SpecifiedColour::Direct { red, green, blue } => (
            ColourSpecification::Direct,
            [Some(red), Some(green), Some(blue)],
        ),
        SpecifiedColour::Indexed(index) => {
            (ColourSpecification::Indexed, [Some(index), None, None])
        }
    };
    let values = values.into_iter().flatten().map(u32::from);
    core::iter::once(specification.into()).chain(values)
}

/// OSC のデータ（始まりと終わりを除いたもの）を受け取り、Ps と Pt を返す。区切りが無ければ、全体を Ps として扱い、
/// Pt は `None` になる。
#[inline]
pub fn split_osc(data: &[u8]) -> (&[u8], Option<&[u8]>) {
    match data.iter().position(|&b| b == b';') {
        Some(separator) => (&data[..separator], Some(&data[separator + 1..])),
        None => (data, None),
    }
}

/// OSC の終わり。xterm はどちらも受け付け、問い合わせには頼みと同じ終わりで答える。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OscTerminator {
    /// BEL。xterm の慣習。
    Bel,

    /// ST（7 ビットの形、`ESC \`）。ECMA-48 の終わり。
    St,
}

impl OscTerminator {
    /// 書き出すときのバイト列。
    pub const fn bytes(self) -> &'static [u8] {
        const BEL: &[u8] = &[C0::Bel as u8];
        const ST: &[u8] = &[C0::Esc as u8, C1::St.esc_final()];
        match self {
            Self::Bel => BEL,
            Self::St => ST,
        }
    }
}

/// OSC を `Ps ; Pt` の形で書く。Pt は `text` が書く。
///
/// `number` には、xterm のほかの仕様が決めた OSC の番号も渡せる。
pub fn write_osc<O: Extend<u8>>(
    out: &mut O,
    number: impl Into<u32>,
    terminator: OscTerminator,
    text: impl FnOnce(&mut O),
) {
    out.extend([u8::from(C0::Esc), C1::Osc.esc_final()]);
    write_decimal(out, number.into().into());
    out.extend(*b";");
    text(out);
    out.extend(terminator.bytes().iter().copied());
}

/// OSC 10〜12 で決める色（dynamic colors）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynamicColour {
    /// OSC 10。文字の色。
    Foreground,

    /// OSC 11。背景の色。
    Background,

    /// OSC 12。カーソルの色。
    Cursor,
}

impl DynamicColour {
    /// 1 つの OSC に色の指定を続けて書いたとき、次の指定が当たる色。次の番号の色がここに無ければ `None`。
    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Foreground => Some(Self::Background),
            Self::Background => Some(Self::Cursor),
            Self::Cursor => None,
        }
    }

    /// 色を決める OSC。
    pub const fn change_command(self) -> OperatingSystemCommand {
        match self {
            Self::Foreground => OperatingSystemCommand::ChangeForegroundColour,
            Self::Background => OperatingSystemCommand::ChangeBackgroundColour,
            Self::Cursor => OperatingSystemCommand::ChangeCursorColour,
        }
    }
}

/// OSC 4・10〜12 で決める色。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColourTarget {
    /// OSC 4。色の番号の色。
    Palette(u8),

    /// OSC 10〜12。
    Dynamic(DynamicColour),
}

/// 赤・緑・青の値による色の指定 `rgb:r/g/b`（XParseColor の書き方）。
///
/// XParseColor は 1 つの値を 1〜4 桁の 16 進で書けるので、書く桁数は使う側が選ぶ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RgbSpecification {
    /// 値を 2 桁で書く。
    Bits8([u8; 3]),

    /// 値を 4 桁で書く。
    Bits16([u16; 3]),
}

impl WriteSequence for RgbSpecification {
    fn write(&self, out: &mut impl Extend<u8>) {
        let (values, digits) = match *self {
            Self::Bits8(values) => (values.map(u32::from), 2),
            Self::Bits16(values) => (values.map(u32::from), 4),
        };
        out.extend(*b"rgb:");

        for (i, value) in values.into_iter().enumerate() {
            if i > 0 {
                out.extend(*b"/");
            }

            let digits = (0..digits).rev().map(|place| value >> (4 * place) & 0xF);
            out.extend(
                digits
                    .filter_map(|digit| char::from_digit(digit, 16))
                    .map(|c| c as u8),
            );
        }
    }
}

/// 色を決める OSC（`OSC 4 ; 番号 ; 色`・`OSC 10〜12 ; 色`）。xterm は、色の問い合わせにもこの形で答える。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeColour {
    /// 決める色。
    pub target: ColourTarget,

    /// 色の値。
    pub colour: RgbSpecification,

    /// OSC の終わり。
    pub terminator: OscTerminator,
}

impl WriteSequence for ChangeColour {
    fn write(&self, out: &mut impl Extend<u8>) {
        match self.target {
            ColourTarget::Palette(number) => {
                let command = OperatingSystemCommand::ChangeColourNumber;
                write_osc(out, command, self.terminator, |out| {
                    write_decimal(out, number.into());
                    out.extend(*b";");
                    self.colour.write(out);
                });
            }
            ColourTarget::Dynamic(colour) => {
                write_osc(out, colour.change_command(), self.terminator, |out| {
                    self.colour.write(out);
                });
            }
        }
    }
}

/// XTREPORTCOLORS への返答（`CSI Pt ; Pc # Q`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaletteStackReport {
    /// Pt。積み重ねの、いまの位置。
    pub current: u64,

    /// Pc。積んである色の組の数。
    pub stored: u64,
}

impl WriteSequence for PaletteStackReport {
    fn write(&self, out: &mut impl Extend<u8>) {
        let key = ControlSequence::Xtpopcolors.key();
        write_csi(out, key, [self.current, self.stored]);
    }
}

/// OSC 4・10〜12・52 で、値の代わりに書くと問い合わせになる字。
pub const QUERY: u8 = b'?';

byte_enum! {
    /// OSC 52 の Pc（選択の指定）の字。
    ///
    /// 指定が空のときに何を選ぶか（ctlseqs では `s 0`）と、どれをどの置き場に当てるかは、端末が決める。
    pub enum Selection {
        /// `c`。clipboard。
        Clipboard = b'c',

        /// `p`。primary。
        Primary = b'p',

        /// `q`。secondary。
        Secondary = b'q',

        /// `s`。select。
        Select = b's',

        /// `0`。cut buffer 0。
        CutBuffer0 = b'0',

        /// `1`。cut buffer 1。
        CutBuffer1 = b'1',

        /// `2`。cut buffer 2。
        CutBuffer2 = b'2',

        /// `3`。cut buffer 3。
        CutBuffer3 = b'3',

        /// `4`。cut buffer 4。
        CutBuffer4 = b'4',

        /// `5`。cut buffer 5。
        CutBuffer5 = b'5',

        /// `6`。cut buffer 6。
        CutBuffer6 = b'6',

        /// `7`。cut buffer 7。
        CutBuffer7 = b'7',
    }
}

/// OSC 52 の Pt（`Pc ; Pd`）。
///
/// 決められていない Pc の字、空の Pc、base64 として読めない Pd をどう扱うかは、使う側が決める。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManipulateSelectionData<'a> {
    /// Pc。書かれたままの字の並び。空なら、xterm は `s 0` とする。
    pub pc: &'a [u8],

    /// Pd。
    pub pd: SelectionData<'a>,
}

/// OSC 52 の Pd。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionData<'a> {
    /// [`QUERY`]。選択の中身の問い合わせ。
    Query,

    /// 選択に入れるデータ。base64 のまま持つ。base64 として読めないものは、選択を消す指定。
    Data(&'a [u8]),
}

impl<'a> ManipulateSelectionData<'a> {
    /// Pt を読む。`;` が無ければ `None`。
    pub fn parse(pt: &'a [u8]) -> Option<Self> {
        let separator = pt.iter().position(|&b| b == b';')?;
        let (pc, pd) = (&pt[..separator], &pt[separator + 1..]);
        let pd = if pd == [QUERY] {
            SelectionData::Query
        } else {
            SelectionData::Data(pd)
        };
        Some(Self { pc, pd })
    }

    /// Pc の選択の指定を、書かれた順に返す。決められていない字は `Err` で返す。
    pub fn selections(self) -> impl Iterator<Item = Result<Selection, u8>> + 'a {
        self.pc.iter().map(|&b| Selection::try_from(b))
    }
}

/// 選択のデータの問い合わせへの返答（`OSC 52 ; Pc ; Pd ST`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionReply<'a> {
    /// Pc。選択（[`Selection`]）の並び。
    pub pc: &'a [u8],

    /// 選択のデータ。base64 にして Pd に書く。
    pub data: &'a [u8],

    /// OSC の終わり。
    pub terminator: OscTerminator,
}

impl WriteSequence for SelectionReply<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        write_osc(
            out,
            OperatingSystemCommand::ManipulateSelectionData,
            self.terminator,
            |out| {
                out.extend(self.pc.iter().copied());
                out.extend(*b";");
                write_base64(out, self.data);
            },
        );
    }
}

number_enum! {
    /// マウスの報告（[`Report`]）のボタン番号（xterm ctlseqs の「Mouse Tracking」）。
    ///
    /// 報告の最初の値 Cb（SGR では Pb）は、ボタンの番号に、
    /// 修飾キーのビット（[`MOUSE_SHIFT`]・[`MOUSE_META`]・[`MOUSE_CONTROL`]）と動きのビット（[`MOUSE_MOTION`]）を足したもの。
    /// 位置は 1 から数える（左上が 1,1）。ピクセル単位の SGR（`CSI ? 1016 h`）では、位置をピクセルで書く。
    ///
    /// どのイベントを報告するか（報告の種類のモード）と、ボタン 8 以降に何を当てるかは端末が決める。
    pub enum MouseButton {
        /// 0。ボタン 1。
        Button1 = 0,

        /// 1。ボタン 2。
        Button2 = 1,

        /// 2。ボタン 3。
        Button3 = 2,

        /// 3。既定の書き方（`CSI M`）で離したとき（どのボタンかを伝えない）と、ボタンを押していない動き。
        /// 既定の書き方で離したときは、ボタンの番号の下位 2 ビットをこの値にする（ボタン 8〜11 の 128 は残る）。
        Release = 3,

        /// 64。ボタン 4（ホイールを上へ）。ホイールは離したことを報告しない。
        Button4 = 64,

        /// 65。ボタン 5（ホイールを下へ）。
        Button5 = 65,

        /// 66。ボタン 6（ホイールを左へ）。
        Button6 = 66,

        /// 67。ボタン 7（ホイールを右へ）。
        Button7 = 67,

        /// 128。ボタン 8。
        Button8 = 128,

        /// 129。ボタン 9。
        Button9 = 129,

        /// 130。ボタン 10。
        Button10 = 130,

        /// 131。ボタン 11。
        Button11 = 131,
    }
}

impl MouseButton {
    /// ホイール（ボタン 4〜7）か。
    pub const fn is_wheel(self) -> bool {
        match self {
            Self::Button4 | Self::Button5 | Self::Button6 | Self::Button7 => true,
            Self::Button1
            | Self::Button2
            | Self::Button3
            | Self::Release
            | Self::Button8
            | Self::Button9
            | Self::Button10
            | Self::Button11 => false,
        }
    }
}

/// Cb の修飾キーのビット shift。
pub const MOUSE_SHIFT: u32 = 4;
/// Cb の修飾キーのビット meta。
pub const MOUSE_META: u32 = 8;
/// Cb の修飾キーのビット control。
pub const MOUSE_CONTROL: u32 = 16;
/// Cb の動きのビット。ボタンを押したままの動きと、ボタンを押していない動き（[`MouseButton::Release`]）に足す。
pub const MOUSE_MOTION: u32 = 32;

/// 既定の書き方（`CSI M Cb Cx Cy`）で、Cb・Cx・Cy のそれぞれに足す数。足した値を 1 バイトで書く。
pub const MOUSE_OFFSET: u32 = 32;

/// マウスの報告の種類（[`PrivateMode::X10Mouse`]・[`PrivateMode::NormalMouse`]・[`PrivateMode::ButtonEventMouse`]・
/// [`PrivateMode::AnyEventMouse`]）。どのイベントを報告するかを決める。4 つのモードはどれか 1 つだけが有効になる。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseProtocol {
    #[default]
    /// 報告しない。
    None,

    /// 9。押したときだけ。
    X10,

    /// 1000。押したときと離したとき。
    Vt200,

    /// 1002。押したままの動きも。
    Drag,

    /// 1003。すべての動き。
    Any,
}

/// マウスの報告の書き方（[`PrivateMode::Utf8Mouse`]・[`PrivateMode::SgrMouse`]・[`PrivateMode::UrxvtMouse`]・
/// [`PrivateMode::SgrPixelsMouse`]）。4 つのモードはどれか 1 つだけが有効になる。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseEncoding {
    #[default]
    /// 既定（`CSI M` に 3 バイト）。
    Default,

    /// 1005。UTF-8。
    Utf8,

    /// 1006。SGR。
    Sgr,

    /// 1015。urxvt。
    Urxvt,

    /// 1016。ピクセル単位の SGR。
    SgrPixels,
}

/// マウスの報告が表す出来事。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    /// 押した（ホイールを回した）。
    Press,

    /// 離した。
    Release,

    /// 動かした。ボタンを押していない動きは、ボタンを [`MouseButton::Release`] にする。
    Motion,
}

/// マウスの報告に書く修飾キー。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseModifiers {
    /// shift。
    pub shift: bool,

    /// meta。
    pub meta: bool,

    /// control。
    pub control: bool,
}

impl MouseModifiers {
    /// Cb の修飾キーのビット。
    pub fn bits(self) -> u32 {
        (u32::from(self.shift) * MOUSE_SHIFT)
            | (u32::from(self.meta) * MOUSE_META)
            | (u32::from(self.control) * MOUSE_CONTROL)
    }
}

/// マウスの報告のうち、Cb の 1 つの数にまとめて書くもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseReport {
    /// ボタン。
    pub button: MouseButton,

    /// 出来事。
    pub action: MouseAction,

    /// 修飾キー。
    pub modifiers: MouseModifiers,
}

impl MouseReport {
    /// Cb の値。既定の書き方で足す [`MOUSE_OFFSET`] は含まない。
    ///
    /// ホイール（ボタン 4〜7）を離したことは報告しないので、`None`。
    pub fn code(self, encoding: MouseEncoding) -> Option<u32> {
        let action = match self.action {
            MouseAction::Press => 0,
            MouseAction::Motion => MOUSE_MOTION,
            MouseAction::Release if self.button.is_wheel() => return None,
            MouseAction::Release => match encoding {
                // どのボタンを離したかを伝えない。下位 2 ビットだけを替え、ボタン 8〜11 の 128 は残す
                MouseEncoding::Default | MouseEncoding::Utf8 | MouseEncoding::Urxvt => {
                    u32::from(MouseButton::Release)
                }
                // 離したことは終端の字で伝えるので、ボタンを残す
                MouseEncoding::Sgr | MouseEncoding::SgrPixels => 0,
            },
        };
        Some(u32::from(self.button) | action | self.modifiers.bits())
    }
}

/// マウスの報告を、既定の書き方（`CSI M Cb Cx Cy`）で書くもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefaultMouseReport {
    code: u8,
    x: u8,
    y: u8,
}

impl DefaultMouseReport {
    /// 位置（1 から数えたセル）`x`・`y` で起きた報告。
    ///
    /// 報告しない出来事（[`MouseReport::code`]）と、[`MOUSE_OFFSET`] を足すと 1 バイトに収まらない値があるときは `None`。
    pub fn new(report: MouseReport, x: u64, y: u64) -> Option<Self> {
        let code = report.code(MouseEncoding::Default)?;
        let byte = |value: u64| {
            value
                .checked_add(MOUSE_OFFSET.into())
                .and_then(|value| u8::try_from(value).ok())
        };
        Some(Self {
            code: byte(code.into())?,
            x: byte(x)?,
            y: byte(y)?,
        })
    }
}

impl WriteSequence for DefaultMouseReport {
    fn write(&self, out: &mut impl Extend<u8>) {
        write_csi(out, Report::Mouse.key(), []);
        out.extend([self.code, self.x, self.y]);
    }
}

/// マウスの報告を、SGR の書き方（`CSI < Pb ; Px ; Py M`、離したときは終わりが `m`）で書くもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SgrMouseReport {
    report: Report,
    code: u32,
    x: u64,
    y: u64,
}

impl SgrMouseReport {
    /// 位置 `x`・`y`（[`MouseEncoding::Sgr`] では 1 から数えたセル、[`MouseEncoding::SgrPixels`] ではピクセル）で
    /// 起きた報告。報告しない出来事（[`MouseReport::code`]）は `None`。
    pub fn new(report: MouseReport, x: u64, y: u64) -> Option<Self> {
        Some(Self {
            code: report.code(MouseEncoding::Sgr)?,
            report: match report.action {
                MouseAction::Release => Report::SgrMouseRelease,
                MouseAction::Press | MouseAction::Motion => Report::SgrMousePress,
            },
            x,
            y,
        })
    }
}

impl WriteSequence for SgrMouseReport {
    fn write(&self, out: &mut impl Extend<u8>) {
        write_csi(out, self.report.key(), [self.code.into(), self.x, self.y]);
    }
}

byte_enum! {
    /// キーの送り方（ctlseqs の「PC-Style Function Keys」）のうち、`SS3 final` か `CSI 1 ; m final` で送るキーの終端。
    ///
    /// 矢印・Home・End・テンキーの真ん中のキーは、修飾キーが無ければアプリケーションカーソルキー（DECCKM）で `SS3 final`、
    /// そうでなければ `CSI final`。F1〜F4 は、修飾キーが無ければ `SS3 final`。修飾キーがあれば、どれも
    /// `CSI 1 ; m final`（m は [`KEY_MODIFIER_OFFSET`] と修飾キーの値の和）。SS3 は [`crate::spec::ecma48::SS3`]。
    pub enum CursorKey {
        /// `A`。上矢印。
        Up = b'A',

        /// `B`。下矢印。
        Down = b'B',

        /// `C`。右矢印。
        Right = b'C',

        /// `D`。左矢印。
        Left = b'D',

        /// `H`。Home。
        Home = b'H',

        /// `F`。End。
        End = b'F',

        /// `E`。テンキーの真ん中のキー（Num Lock が切れているときの 5）。
        KeypadBegin = b'E',

        /// `P`。F1。
        F1 = b'P',

        /// `Q`。F2。
        F2 = b'Q',

        /// `R`。F3。
        F3 = b'R',

        /// `S`。F4。
        F4 = b'S',
    }
}

number_enum! {
    /// キーの送り方（ctlseqs の「PC-Style Function Keys」）のうち、`CSI n ~` で送るキーの n。
    ///
    /// 修飾キーがあれば `CSI n ; m ~`（m は [`KEY_MODIFIER_OFFSET`] と修飾キーの値の和）。終端は [`TILDE_KEY_FINAL`]。
    pub enum TildeKey {
        /// 2。Insert。
        Insert = 2,

        /// 3。Delete。
        Delete = 3,

        /// 5。Page Up。
        PageUp = 5,

        /// 6。Page Down。
        PageDown = 6,

        /// 13。F3。修飾キーの無い F3 は [`CursorKey::F3`] でも送れる。
        F3 = 13,

        /// 15。F5。
        F5 = 15,

        /// 17。F6。
        F6 = 17,

        /// 18。F7。
        F7 = 18,

        /// 19。F8。
        F8 = 19,

        /// 20。F9。
        F9 = 20,

        /// 21。F10。
        F10 = 21,

        /// 23。F11。
        F11 = 23,

        /// 24。F12。
        F12 = 24,

        /// 29。Menu。
        Menu = 29,
    }
}

/// [`TildeKey`] の終端。
pub const TILDE_KEY_FINAL: u8 = b'~';

number_enum! {
    /// bracketed paste（[`PrivateMode::BracketedPaste`]）で貼り付けを囲む印 `CSI n ~` の n
    /// （ctlseqs の「Bracketed Paste Mode」）。終端は [`TILDE_KEY_FINAL`]。
    pub enum PasteMarker {
        /// 200。貼り付けの始まり。
        Start = 200,

        /// 201。貼り付けの終わり。
        End = 201,
    }
}

/// bracketed paste の貼り付けを書く。`content` が書いた中身を、`CSI 200 ~` と `CSI 201 ~` で囲む。
///
/// 中身に含まれる印の扱いは仕様に無いので、`content` が決める。
pub fn write_bracketed_paste<O: Extend<u8>>(out: &mut O, content: impl FnOnce(&mut O)) {
    let write_marker = |out: &mut O, marker: PasteMarker| {
        let key = CsiKey::new(None, None, TILDE_KEY_FINAL);
        write_csi(out, key, [u32::from(marker).into()]);
    };

    write_marker(out, PasteMarker::Start);
    content(out);
    write_marker(out, PasteMarker::End);
}

/// Shift+Tab の終端（`CSI Z`）。
pub const BACK_TAB_FINAL: u8 = b'Z';

/// キーの修飾キーの値 shift。送る値は、修飾キーの値の和に [`KEY_MODIFIER_OFFSET`] を足したもの。
pub const KEY_MODIFIER_SHIFT: u32 = 1;
/// キーの修飾キーの値 alt。
pub const KEY_MODIFIER_ALT: u32 = 2;
/// キーの修飾キーの値 control。
pub const KEY_MODIFIER_CONTROL: u32 = 4;
/// キーの修飾キーの値 meta。
pub const KEY_MODIFIER_META: u32 = 8;
/// キーの修飾キーの値の和に足す数。
pub const KEY_MODIFIER_OFFSET: u32 = 1;

/// [`CursorKey`] を書く。
///
/// `modifiers` は、修飾キーの値（[`KEY_MODIFIER_SHIFT`] など）の和。0 でなければ `CSI 1 ; m 終端` にする。0 なら、F1〜F4 は
/// `SS3 終端`、ほかは、`application`（DECCKM が立っているか）なら `SS3 終端`、そうでなければ `CSI 終端` にする。
pub fn write_cursor_key(
    out: &mut impl Extend<u8>,
    key: CursorKey,
    modifiers: u32,
    application: bool,
) {
    let csi = CsiKey::new(None, None, key.into());
    if modifiers != 0 {
        let modifiers = modifiers + KEY_MODIFIER_OFFSET;
        write_csi(out, csi, [1, modifiers.into()]);
        return;
    }

    let ss3 = match key {
        CursorKey::F1 | CursorKey::F2 | CursorKey::F3 | CursorKey::F4 => true,
        CursorKey::Up
        | CursorKey::Down
        | CursorKey::Right
        | CursorKey::Left
        | CursorKey::Home
        | CursorKey::End
        | CursorKey::KeypadBegin => application,
    };
    if ss3 {
        out.extend([C0::Esc.into(), SS3 - 0x40, key.into()]);
    } else {
        write_csi(out, csi, []);
    }
}

/// [`TildeKey`] を書く。`modifiers` は、修飾キーの値（[`KEY_MODIFIER_SHIFT`] など）の和で、0 なら書かない。
pub fn write_tilde_key(out: &mut impl Extend<u8>, key: TildeKey, modifiers: u32) {
    let csi = CsiKey::new(None, None, TILDE_KEY_FINAL);
    let number = u32::from(key).into();
    if modifiers == 0 {
        write_csi(out, csi, [number]);
    } else {
        let modifiers = modifiers + KEY_MODIFIER_OFFSET;
        write_csi(out, csi, [number, modifiers.into()]);
    }
}

/// 端末が送る、端末の外の入力の報告のうち、xterm の ctlseqs が決めたもの（ボタン番号は [`MouseButton`]）。
///
/// 受け取る制御機能とキーが重なる（マウスの既定の報告の `CSI M` は DL）ので、`from_key` は持たない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Report {
    /// `CSI M Cb Cx Cy`。マウスの既定の書き方。後ろの 3 つはパラメーターではなく、値に
    /// [`MOUSE_OFFSET`] を足した 1 バイトずつ。
    Mouse,

    /// `CSI < Pb ; Px ; Py M`。SGR の書き方（`CSI ? 1006 h`・`CSI ? 1016 h`）で、押した・動かした。
    SgrMousePress,

    /// `CSI < Pb ; Px ; Py m`。SGR の書き方で、離した。
    SgrMouseRelease,

    /// `CSI I`。端末がフォーカスを得た（`CSI ? 1004 h`）。
    FocusIn,

    /// `CSI O`。端末がフォーカスを失った（`CSI ? 1004 h`）。
    FocusOut,
}

impl Report {
    /// この報告のキー。
    pub const fn key(self) -> CsiKey {
        let (marker, final_byte) = match self {
            Self::Mouse => (None, b'M'),
            Self::SgrMousePress => (Some(b'<'), b'M'),
            Self::SgrMouseRelease => (Some(b'<'), b'm'),
            Self::FocusIn => (None, b'I'),
            Self::FocusOut => (None, b'O'),
        };
        CsiKey::new(marker, None, final_byte)
    }
}

/// フォーカスの報告。値は、端末がフォーカスを得たか。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusReport(pub bool);

impl WriteSequence for FocusReport {
    fn write(&self, out: &mut impl Extend<u8>) {
        let report = if self.0 {
            Report::FocusIn
        } else {
            Report::FocusOut
        };
        write_csi(out, report.key(), []);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_numbers;

    #[test]
    fn keys_are_written() {
        use crate::test_support::written;
        let cases = [
            (CursorKey::Up, 0, false, &b"\x1b[A"[..]),
            (CursorKey::Up, 0, true, b"\x1bOA"),
            (CursorKey::Up, KEY_MODIFIER_CONTROL, true, b"\x1b[1;5A"),
            (CursorKey::F1, 0, false, b"\x1bOP"),
            (CursorKey::F1, KEY_MODIFIER_SHIFT, false, b"\x1b[1;2P"),
        ];
        for (key, modifiers, application, expected) in cases {
            assert_eq!(
                written(|out| write_cursor_key(out, key, modifiers, application)),
                expected
            );
        }
        for (modifiers, expected) in [(0, &b"\x1b[15~"[..]), (KEY_MODIFIER_SHIFT, b"\x1b[15;2~")] {
            assert_eq!(
                written(|out| write_tilde_key(out, TildeKey::F5, modifiers)),
                expected
            );
        }
    }

    #[test]
    fn focus_reports_are_written() {
        for (focused, expected) in [(true, b"\x1b[I"), (false, b"\x1b[O")] {
            let report = FocusReport(focused);
            assert_eq!(
                crate::test_support::written(|out| report.write(out)),
                expected
            );
        }
    }

    #[test]
    fn sgr_colour_parameters_read_back() {
        let direct = SpecifiedColour::Direct {
            red: 1,
            green: 2,
            blue: 255,
        };
        for (colour, expected) in [
            (direct, &[2, 1, 2, 255][..]),
            (SpecifiedColour::Indexed(7), &[5, 7]),
        ] {
            assert!(sgr_colour_parameters(colour).eq(expected.iter().copied()));
            let read = sgr_colour(&mut sgr_colour_parameters(colour));
            assert_eq!(read, Ok(colour));
        }
    }

    #[test]
    fn control_sequence_keys() {
        let cases = [
            (ControlSequence::Scosc, CsiKey::new(None, None, b's')),
            (ControlSequence::Scorc, CsiKey::new(None, None, b'u')),
            (ControlSequence::Xtsave, CsiKey::new(Some(b'?'), None, b's')),
            (
                ControlSequence::Xtrestore,
                CsiKey::new(Some(b'?'), None, b'r'),
            ),
            (
                ControlSequence::Xtpushcolors,
                CsiKey::new(None, Some(b'#'), b'P'),
            ),
            (
                ControlSequence::Xtpopcolors,
                CsiKey::new(None, Some(b'#'), b'Q'),
            ),
            (
                ControlSequence::Xtreportcolors,
                CsiKey::new(None, Some(b'#'), b'R'),
            ),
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
    fn parameter_values() {
        check_numbers::<PrivateMode>(&[
            9, 12, 45, 47, 1000, 1002, 1003, 1004, 1005, 1006, 1015, 1016, 1047, 1048, 1049, 2004,
        ]);
        crate::test_support::check_number_set(
            |n| Sgr::from_param(n).is_some(),
            &[
                90, 91, 92, 93, 94, 95, 96, 97, 100, 101, 102, 103, 104, 105, 106, 107,
            ],
        );
        check_numbers::<PasteMarker>(&[200, 201]);
        check_numbers::<EraseInPage>(&[3]);
        check_numbers::<CursorStyle>(&[5, 6]);
        assert_eq!(
            PrivateMode::try_from(1049),
            Ok(PrivateMode::AlternateScreenSaveCursor)
        );
        assert_eq!(EraseInPage::try_from(3), Ok(EraseInPage::SavedLines));
        assert_eq!(CursorStyle::try_from(5), Ok(CursorStyle::BlinkingBar));
    }

    #[test]
    fn parameter_round_trip() {
        for x in [
            PrivateMode::X10Mouse,
            PrivateMode::BlinkingCursor,
            PrivateMode::ReverseWraparound,
            PrivateMode::AlternateScreen,
            PrivateMode::NormalMouse,
            PrivateMode::ButtonEventMouse,
            PrivateMode::AnyEventMouse,
            PrivateMode::FocusEvent,
            PrivateMode::Utf8Mouse,
            PrivateMode::SgrMouse,
            PrivateMode::UrxvtMouse,
            PrivateMode::SgrPixelsMouse,
            PrivateMode::AlternateScreenClear,
            PrivateMode::SaveCursor,
            PrivateMode::AlternateScreenSaveCursor,
            PrivateMode::BracketedPaste,
        ] {
            assert_eq!(PrivateMode::try_from(u32::from(x)), Ok(x));
        }
        let x = EraseInPage::SavedLines;
        assert_eq!(EraseInPage::try_from(u32::from(x)), Ok(x));

        for x in [CursorStyle::BlinkingBar, CursorStyle::SteadyBar] {
            assert_eq!(CursorStyle::try_from(u32::from(x)), Ok(x));
        }
    }

    #[test]
    fn bright_sgr_colours() {
        assert_eq!(
            Sgr::from_param(90),
            Some(Sgr::BrightForeground(Colour::Black))
        );
        assert_eq!(
            Sgr::from_param(107),
            Some(Sgr::BrightBackground(Colour::White))
        );
        for colour in (0..8).map(|i| Colour::try_from(i).unwrap()) {
            for x in [Sgr::BrightForeground(colour), Sgr::BrightBackground(colour)] {
                assert_eq!(Sgr::from_param(x.param()), Some(x));
            }
        }
    }

    #[test]
    fn mouse_buttons() {
        let all = [
            (MouseButton::Button1, 0),
            (MouseButton::Button2, 1),
            (MouseButton::Button3, 2),
            (MouseButton::Release, 3),
            (MouseButton::Button4, 64),
            (MouseButton::Button5, 65),
            (MouseButton::Button6, 66),
            (MouseButton::Button7, 67),
            (MouseButton::Button8, 128),
            (MouseButton::Button9, 129),
            (MouseButton::Button10, 130),
            (MouseButton::Button11, 131),
        ];
        for (button, n) in all {
            assert_eq!(u32::from(button), n);
            assert_eq!(MouseButton::try_from(n), Ok(button));
        }
        check_numbers::<MouseButton>(&[0, 1, 2, 3, 64, 65, 66, 67, 128, 129, 130, 131]);
    }

    #[test]
    fn mouse_bits() {
        assert_eq!(MOUSE_SHIFT, 4);
        assert_eq!(MOUSE_META, 8);
        assert_eq!(MOUSE_CONTROL, 16);
        assert_eq!(MOUSE_MOTION, 32);
        assert_eq!(MOUSE_OFFSET, 32);
        // ボタンの番号と重ならない
        for bit in [MOUSE_SHIFT, MOUSE_META, MOUSE_CONTROL, MOUSE_MOTION] {
            assert_eq!(bit & (3 | 64 | 128), 0);
        }
        // 既定の書き方で、ボタン 8 を離したときの Cb（131）にオフセットを足すと 163
        assert_eq!(
            (u32::from(MouseButton::Button8) | u32::from(MouseButton::Release)) + MOUSE_OFFSET,
            163
        );
    }
    /// ctlseqs の「PC-Style Function Keys」の表と照らす。
    #[test]
    fn pc_style_function_keys() {
        let cursor = [
            (CursorKey::Up, b'A'),
            (CursorKey::Down, b'B'),
            (CursorKey::Right, b'C'),
            (CursorKey::Left, b'D'),
            (CursorKey::Home, b'H'),
            (CursorKey::End, b'F'),
            (CursorKey::KeypadBegin, b'E'),
            (CursorKey::F1, b'P'),
            (CursorKey::F2, b'Q'),
            (CursorKey::F3, b'R'),
            (CursorKey::F4, b'S'),
        ];
        for (key, byte) in cursor {
            assert_eq!(u8::from(key), byte);
            assert_eq!(CursorKey::try_from(byte), Ok(key));
        }
        for b in 0u8..=255 {
            assert_eq!(CursorKey::try_from(b).is_ok(), b"ABCDHFEPQRS".contains(&b));
        }
        check_numbers::<TildeKey>(&[2, 3, 5, 6, 13, 15, 17, 18, 19, 20, 21, 23, 24, 29]);
        assert_eq!(u32::from(TildeKey::F5), 15);
        assert_eq!(u32::from(TildeKey::F11), 23);
        assert_eq!(TILDE_KEY_FINAL, b'~');
        assert_eq!(BACK_TAB_FINAL, b'Z');
        assert_eq!(
            [
                KEY_MODIFIER_SHIFT,
                KEY_MODIFIER_ALT,
                KEY_MODIFIER_CONTROL,
                KEY_MODIFIER_META,
                KEY_MODIFIER_OFFSET
            ],
            [1, 2, 4, 8, 1]
        );
    }

    #[test]
    fn mouse_report_keys() {
        assert_eq!(Report::Mouse.key(), CsiKey::new(None, None, b'M'));
        assert_eq!(
            Report::SgrMousePress.key(),
            CsiKey::new(Some(b'<'), None, b'M')
        );
        assert_eq!(
            Report::SgrMouseRelease.key(),
            CsiKey::new(Some(b'<'), None, b'm')
        );
    }

    #[test]
    fn osc_numbers() {
        let numbers = [0, 1, 2, 4, 10, 11, 12, 52, 104, 110, 111, 112];
        check_numbers::<OperatingSystemCommand>(&numbers);
    }

    #[test]
    fn selection_bytes() {
        // 問い合わせの字と、OSC 52 の選択の字。
        assert_eq!(QUERY, 0x3F);
        assert_eq!([u8::from(Selection::Clipboard), b';', QUERY], *b"c;?");
        for b in 0u8..=255 {
            assert_eq!(
                Selection::try_from(b).is_ok(),
                b"cpqs01234567".contains(&b),
                "{b:#04x}"
            );
        }
        for &b in b"cpqs01234567" {
            assert_eq!(u8::from(Selection::try_from(b).unwrap()), b);
        }
        assert_eq!(u8::from(Selection::CutBuffer0), b'0');
    }

    #[test]
    fn reset_colour_numbers() {
        assert_eq!(
            u32::from(OperatingSystemCommand::ResetForegroundColour),
            110
        );
        assert_eq!(
            u32::from(OperatingSystemCommand::ResetBackgroundColour),
            111
        );
        assert_eq!(u32::from(OperatingSystemCommand::ResetCursorColour), 112);
    }

    #[test]
    fn manipulate_selection_data() {
        let parse = ManipulateSelectionData::parse;
        let query = parse(b"pxc;?").unwrap();
        assert_eq!(query.pd, SelectionData::Query);
        assert!(query.selections().eq([
            Ok(Selection::Primary),
            Err(b'x'),
            Ok(Selection::Clipboard)
        ]));

        // 区切りは最初の `;` だけ。空の Pc と空の Pd も読める
        let data = parse(b";a;?").unwrap();
        assert_eq!((data.pc, data.pd), (&b""[..], SelectionData::Data(b"a;?")));
        assert_eq!(parse(b"c;").unwrap().pd, SelectionData::Data(b""));
        assert_eq!(parse(b"c"), None);
    }

    #[test]
    fn selection_replies_are_written() {
        let reply = |pc, data, terminator| {
            crate::test_support::written(|out| {
                SelectionReply {
                    pc,
                    data,
                    terminator,
                }
                .write(out)
            })
        };
        assert_eq!(
            reply(b"c", b"hi", OscTerminator::Bel),
            b"\x1b]52;c;aGk=\x07"
        );
        assert_eq!(reply(b"p", b"", OscTerminator::St), b"\x1b]52;p;\x1b\\");
    }

    #[test]
    fn mouse_report_code() {
        use MouseAction::{Motion, Press, Release};
        use MouseEncoding::{Default, Sgr, SgrPixels, Urxvt, Utf8};
        let code = |button, action, encoding| {
            MouseReport {
                button,
                action,
                modifiers: MouseModifiers::default(),
            }
            .code(encoding)
        };
        for encoding in [Default, Utf8, Urxvt] {
            assert_eq!(code(MouseButton::Button2, Release, encoding), Some(3));
            assert_eq!(code(MouseButton::Button9, Release, encoding), Some(128 + 3));
        }
        for encoding in [Sgr, SgrPixels] {
            assert_eq!(code(MouseButton::Button2, Release, encoding), Some(1));
            assert_eq!(code(MouseButton::Button9, Release, encoding), Some(129));
        }
        for encoding in [Default, Utf8, Sgr, Urxvt, SgrPixels] {
            // ctlseqs の例。ボタン 3 を押したままの動き
            assert_eq!(code(MouseButton::Button3, Motion, encoding), Some(2 + 32));
            assert_eq!(code(MouseButton::Release, Motion, encoding), Some(3 + 32));
            assert_eq!(code(MouseButton::Button7, Press, encoding), Some(67));
            assert_eq!(code(MouseButton::Button7, Release, encoding), None);
        }

        let report = MouseReport {
            button: MouseButton::Button8,
            action: Motion,
            modifiers: MouseModifiers {
                shift: true,
                meta: true,
                control: true,
            },
        };
        assert_eq!(report.code(Sgr), Some(128 + 32 + 16 + 8 + 4));
    }

    #[test]
    fn mouse_reports_are_written() {
        #[derive(Clone, Copy)]
        enum Format {
            Normal,
            Sgr,
        }
        let r = |button, action, x, y| {
            let report = MouseReport {
                button,
                action,
                modifiers: MouseModifiers::default(),
            };
            (report, x, y)
        };
        let write = |format, (report, x, y)| {
            crate::test_support::written(|out| match format {
                Format::Normal => {
                    if let Some(report) = DefaultMouseReport::new(report, x, y) {
                        report.write(out);
                    }
                }
                Format::Sgr => {
                    if let Some(report) = SgrMouseReport::new(report, x, y) {
                        report.write(out);
                    }
                }
            })
        };
        use Format::{Normal, Sgr};
        use MouseAction::{Motion, Press, Release};
        use MouseButton::{Button1, Button2, Button3, Button8, Button9};
        // 既定の書き方
        assert_eq!(write(Normal, r(Button1, Press, 1, 1)), b"\x1b[M !!");
        assert_eq!(write(Normal, r(Button3, Press, 10, 5)), b"\x1b[M\"*%");
        assert_eq!(write(Normal, r(Button2, Release, 1, 1)), b"\x1b[M#!!");
        // 離したときは下位の 2 ビットを 3 にし、128 は残す
        assert_eq!(write(Normal, r(Button8, Release, 1, 1)), b"\x1b[M\xa3!!");
        assert_eq!(write(Normal, r(Button9, Release, 1, 1)), b"\x1b[M\xa3!!");
        assert_eq!(write(Normal, r(Button9, Press, 1, 1)), b"\x1b[M\xa1!!");
        assert_eq!(
            write(Normal, r(MouseButton::Release, Motion, 4, 2)),
            b"\x1b[MC$\""
        );
        // 1 バイトに収まる最後の位置は 223。あふれる値も書かない
        assert_eq!(
            write(Normal, r(Button1, Press, 223, 223)),
            b"\x1b[M \xff\xff"
        );
        assert_eq!(write(Normal, r(Button1, Press, 224, 1)), b"");
        assert_eq!(write(Normal, r(Button1, Press, 1, 224)), b"");
        assert_eq!(write(Normal, r(Button1, Press, u64::MAX - 31, 1)), b"");
        assert_eq!(write(Normal, r(Button1, Press, u64::MAX, 1)), b"");
        // SGR
        assert_eq!(write(Sgr, r(Button1, Press, 5, 3)), b"\x1b[<0;5;3M");
        assert_eq!(write(Sgr, r(Button3, Release, 5, 3)), b"\x1b[<2;5;3m");
        assert_eq!(write(Sgr, r(Button9, Release, 1, 1)), b"\x1b[<129;1;1m");
        assert_eq!(write(Sgr, r(Button1, Motion, 4, 2)), b"\x1b[<32;4;2M");
        assert_eq!(
            write(Sgr, r(MouseButton::Release, Motion, 4, 2)),
            b"\x1b[<35;4;2M"
        );
        assert_eq!(
            write(Sgr, r(Button1, Press, 0, u64::MAX)),
            b"\x1b[<0;0;18446744073709551615M"
        );
        // 修飾キー
        let mut m = r(Button8, Motion, 3, 2);
        m.0.modifiers = MouseModifiers {
            shift: true,
            meta: true,
            control: true,
        };
        assert_eq!(write(Sgr, m), b"\x1b[<188;3;2M");
        assert_eq!(write(Normal, m), b"\x1b[M\xdc#\"");
        m.0.modifiers = MouseModifiers {
            shift: false,
            meta: true,
            control: false,
        };
        assert_eq!(write(Sgr, m), b"\x1b[<168;3;2M");
    }

    #[test]
    fn osc_is_split_at_the_first_separator() {
        assert_eq!(split_osc(b"4;1;?"), (&b"4"[..], Some(&b"1;?"[..])));
        assert_eq!(split_osc(b"2;"), (&b"2"[..], Some(&b""[..])));
        assert_eq!(split_osc(b"104"), (&b"104"[..], None));
    }

    #[test]
    fn colours_are_written() {
        use crate::test_support::written;

        let change = |target, colour, terminator| {
            written(|out| {
                ChangeColour {
                    target,
                    colour,
                    terminator,
                }
                .write(out)
            })
        };
        assert_eq!(
            change(
                ColourTarget::Palette(200),
                RgbSpecification::Bits8([0x12, 0, 0xab]),
                OscTerminator::St
            ),
            b"\x1b]4;200;rgb:12/00/ab\x1b\\"
        );
        assert_eq!(
            change(
                ColourTarget::Dynamic(DynamicColour::Background),
                RgbSpecification::Bits16([0xffff, 0x0101, 0x80]),
                OscTerminator::Bel
            ),
            b"\x1b]11;rgb:ffff/0101/0080\x07"
        );
    }

    #[test]
    fn colour_is_read_from_subparameters() {
        let direct = |red, green, blue| Some(SpecifiedColour::Direct { red, green, blue });
        for (subparameters, expected) in [
            (&[2, 0, 1, 2, 255][..], direct(1, 2, 255)),
            // 青の後ろ（許容差など）と、番号の後ろは使わない
            (&[2, 9, 1, 2, 3, 0, 4], direct(1, 2, 3)),
            (&[5, 255], Some(SpecifiedColour::Indexed(255))),
            (&[5, 7, 1], Some(SpecifiedColour::Indexed(7))),
            (&[2, 0, 1, 2], None),
            (&[2, 0, 1, 2, 256], None),
            (&[5], None),
            (&[5, 256], None),
            (&[3, 0, 1, 2, 3], None),
            (&[], None),
        ] {
            assert_eq!(
                sgr_colour_from_subparameters(subparameters),
                expected,
                "{subparameters:?}"
            );
        }
    }

    #[test]
    fn sgr_colour_uses_only_its_own_parameters() {
        let direct = SpecifiedColour::Direct {
            red: 1,
            green: 2,
            blue: 3,
        };
        let invalid = Err(SgrColourError::InvalidValue);
        for (parameters, expected, rest) in [
            (&[2, 1, 2, 3, 4][..], Ok(direct), &[4][..]),
            (&[5, 9, 3], Ok(SpecifiedColour::Indexed(9)), &[3]),
            // 読めない値も色の分だけ進む
            (&[2, 256, 2, 3, 4], invalid, &[4]),
            (&[5, 256, 3], invalid, &[3]),
            (&[2, 1, 2], invalid, &[]),
            (&[5], invalid, &[]),
            (&[], invalid, &[]),
            (&[9, 1], Err(SgrColourError::UnknownSpecification), &[1]),
        ] {
            let mut left = parameters.iter().copied();
            assert_eq!(sgr_colour(&mut left), expected, "{parameters:?}");
            assert!(left.eq(rest.iter().copied()), "{parameters:?}");
        }
    }

    #[test]
    fn sgr_colour_separators() {
        let direct = Ok(SpecifiedColour::Direct {
            red: 1,
            green: 2,
            blue: 3,
        });
        let indexed = Ok(SpecifiedColour::Indexed(9));
        let invalid = Err(SgrColourError::InvalidValue);
        type Case<'a> = (
            &'a [u32],
            &'a [&'a [u32]],
            Result<SpecifiedColour, SgrColourError>,
            usize,
        );
        // 最後の数は、読んだ後に残るパラメーターの数
        let cases: &[Case<'_>] = &[
            (&[5, 9], &[&[1]], indexed, 1),
            (&[2, 0, 1, 2, 3], &[&[1]], direct, 1),
            (&[5, 256], &[&[1]], invalid, 1),
            (&[], &[&[5], &[9], &[1]], indexed, 1),
            (&[], &[&[2], &[1], &[2], &[3], &[4]], direct, 1),
            (&[], &[&[5, 9], &[1]], indexed, 1),
            (&[], &[&[2, 0, 1, 2, 3], &[1]], direct, 1),
            (&[], &[&[2], &[1, 2, 3], &[1]], direct, 1),
            // `:` の後に `;` へは戻れない
            (&[], &[&[2], &[1, 2], &[3], &[1]], invalid, 1),
            (&[], &[], invalid, 0),
            (
                &[],
                &[&[4, 3], &[1]],
                Err(SgrColourError::UnknownSpecification),
                1,
            ),
        ];
        for &(subparameters, parameters, expected, left) in cases {
            let mut rest = parameters.iter().copied();
            let read = read_sgr_colour(subparameters, &mut rest);
            assert_eq!(read, expected, "{subparameters:?} {parameters:?}");
            assert_eq!(rest.count(), left, "{subparameters:?} {parameters:?}");
        }
    }
}
