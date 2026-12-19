//! 色の設定・問い合わせ・既定に戻す命令（xterm の OSC 4・10〜12・104・110〜112、kitty の OSC 21）と、
//! 問い合わせへの返答の書き出し。
//!
//! 番号とキーの値の定義は `terminal-control-functions` の `xterm` と `kitty::colour` のものを使う。
//! 色の値の書き方（`rgb:`・`#`・`rgbi:`・名前と、`@` の不透明度）はここで読む（[`parse_spec`]）。
//!
//! 今の色・既定の色（テーマ）・色の変化の通知、呼ぶ側が OSC を拾うかどうかの登録は端末本体が持つ。
//! ここは、中身を要求（[`Request`]）に分けることと、色の値を渡されたときの返答のバイト列を書くことだけをする。
//! 色の積み重ね（`CSI # P`・`CSI # Q`・`CSI # R`、OSC 30001・30101）はまだ扱わない。

use std::io::Write as _;

use terminal_control_functions::ecma48::{C0, C1};
use terminal_control_functions::kitty::colour::{
    ColourKey, NamedColourKey, KEY_SEPARATOR, KEY_VALUE_SEPARATOR, QUERY,
    TRANSPARENT_BACKGROUND_COUNT, TRANSPARENT_BACKGROUND_PREFIX, UNKNOWN_KEY,
};
use terminal_control_functions::kitty::OperatingSystemCommand as KittyOsc;
use terminal_control_functions::xterm::{self, OperatingSystemCommand as XtermOsc};

/// 色（赤・緑・青、各 8 ビット）。
pub type Rgb = [u8; 3];

/// OSC の終わり。返答も、頼みと同じ終わりで出す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminator {
    /// BEL（xterm の慣習）。
    Bel,
    /// ST（`ESC \`）。
    St,
}

impl Terminator {
    fn write(self, out: &mut Vec<u8>) {
        match self {
            Terminator::Bel => out.push(C0::Bel.byte()),
            Terminator::St => out.extend_from_slice(&[C0::Esc.byte(), C1::St.esc_final()]),
        }
    }
}

/// 色の OSC の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// OSC 4。色の番号の色を決める・問い合わせる。
    Palette,
    /// OSC 10・11・12。前景・背景・カーソルの色を決める・問い合わせる。値は最初の色。
    Dynamic(Dynamic),
    /// OSC 104。色の番号の色を既定に戻す。
    ResetPalette,
    /// OSC 110・111・112。前景・背景・カーソルの色を既定に戻す。
    ResetDynamic(Dynamic),
    /// OSC 21（kitty の color control）。
    Control,
}

/// xterm の OSC 10〜12 で決める色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dynamic {
    /// 前景（OSC 10）。
    Foreground,
    /// 背景（OSC 11）。
    Background,
    /// カーソル（OSC 12）。
    Cursor,
}

impl Dynamic {
    /// 色を決める OSC の番号（10・11・12）。
    fn number(self) -> u32 {
        match self {
            Dynamic::Foreground => XtermOsc::ChangeForegroundColour.number(),
            Dynamic::Background => XtermOsc::ChangeBackgroundColour.number(),
            Dynamic::Cursor => XtermOsc::ChangeCursorColour.number(),
        }
    }

    /// OSC 10〜12 で、続く指定が当たる次の色。カーソルの次は無い（13 以降は扱わない）。
    fn next(self) -> Option<Dynamic> {
        match self {
            Dynamic::Foreground => Some(Dynamic::Background),
            Dynamic::Background => Some(Dynamic::Cursor),
            Dynamic::Cursor => None,
        }
    }
}

/// xterm の問い合わせの返答の形がある色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XtermTarget {
    /// 色の番号。返答は `4;番号;色`。
    Palette(u8),
    /// 前景・背景・カーソル。返答は `10;色`・`11;色`・`12;色`。
    Dynamic(Dynamic),
}

/// 書き換える・読む色。
///
/// 端末本体が網羅して `match` できるよう、`#[non_exhaustive]` を付けない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// 色の番号（0〜255）。
    Palette(u8),
    /// 前景。
    Foreground,
    /// 背景。
    Background,
    /// カーソル。
    Cursor,
    /// カーソルの下の字（kitty の `cursor_text`）。
    CursorText,
    /// 選んだ範囲の背景（kitty の `selection_background`）。
    SelectionBackground,
    /// 選んだ範囲の前景（kitty の `selection_foreground`）。
    SelectionForeground,
    /// 目で見るベル（kitty の `visual_bell`）。
    VisualBell,
    /// 透明にする背景の色（kitty の `transparent_background_color1`〜`7`）。値は規格の番号のまま 1〜7。
    TransparentBackground(u8),
}

impl From<Dynamic> for Target {
    fn from(d: Dynamic) -> Target {
        match d {
            Dynamic::Foreground => Target::Foreground,
            Dynamic::Background => Target::Background,
            Dynamic::Cursor => Target::Cursor,
        }
    }
}

impl From<XtermTarget> for Target {
    fn from(t: XtermTarget) -> Target {
        match t {
            XtermTarget::Palette(i) => Target::Palette(i),
            XtermTarget::Dynamic(d) => d.into(),
        }
    }
}

/// 色の OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    function: Function,
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// OSC の種類。
    pub fn function(self) -> Function {
        self.function
    }

    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        match self.function {
            Function::Palette => XtermOsc::ChangeColourNumber.number(),
            Function::Dynamic(d) => d.number(),
            Function::ResetPalette => XtermOsc::ResetColourNumber.number(),
            Function::ResetDynamic(Dynamic::Foreground) => XtermOsc::ResetForegroundColour.number(),
            Function::ResetDynamic(Dynamic::Background) => XtermOsc::ResetBackgroundColour.number(),
            Function::ResetDynamic(Dynamic::Cursor) => XtermOsc::ResetCursorColour.number(),
            Function::Control => KittyOsc::ColourControl.number(),
        }
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`4;1;?` など）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        crate::osc::split(self.data).1
    }

    /// OSC の終わり。
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// 中身を要求に分けて、前から 1 つずつ出す。ためない。
    pub fn requests(self) -> Requests<'a> {
        // `;` の無い OSC 4・10〜12・21 は、`text` が空なので何も出さない
        let text = self.text();
        let state = match self.function {
            Function::Palette => State::Palette(Items::new(text)),
            Function::Dynamic(d) => State::Dynamic(Items::new(text), Some(d)),
            // 番号が無ければ（`104`・`104;`）、256 色すべて
            Function::ResetPalette if text.is_empty() => State::One(Some(Request::ResetPalette)),
            Function::ResetPalette => State::ResetPalette(Items::new(text)),
            // 後ろに何があっても戻す
            Function::ResetDynamic(d) => State::One(Some(Request::Reset { target: d.into() })),
            Function::Control => State::Control(Items::new(text)),
        };
        Requests { state }
    }
}

/// OSC の中身から読んだ要求 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request<'a> {
    /// 色を決める。読めない色の指定は出さない。
    Set {
        /// 決める色。
        target: Target,
        /// 色の値。
        colour: Rgb,
    },
    /// 色を問い合わせる。
    Query(Query<'a>),
    /// 既定の色に戻す（OSC 104 の番号・110〜112、OSC 21 の `=` の無いキー）。
    Reset {
        /// 戻す色。
        target: Target,
    },
    /// 256 色すべてを既定に戻す（OSC 104 の中身が空のとき）。
    ResetPalette,
    /// 動的な色にする（OSC 21 の空の値）。動的にできない色かどうかは、端末本体が決める。
    Dynamic {
        /// 動的にする色。
        target: Target,
    },
    /// OSC 21 の知らないキー。返答は [`ControlReply::unknown`]。
    Unknown {
        /// 書かれたままのキー。
        key: &'a [u8],
    },
}

/// 色の問い合わせ。返答の形が xterm と kitty で違う。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query<'a> {
    /// xterm（OSC 4・10〜12）。問い合わせ 1 つに返答 1 つ（[`write_query_reply`]）。
    Xterm(XtermTarget),
    /// kitty（OSC 21）。返答は 1 つの OSC 21 にまとめる（[`ControlReply::colour`]）。
    Control {
        /// 問い合わせた色。
        target: Target,
        /// 書かれたままのキー（`007` なら `007=` で返す）。
        key: &'a [u8],
    },
}

/// [`Command::requests`] の出す要求の並び。
#[derive(Debug, Clone)]
pub struct Requests<'a> {
    state: State<'a>,
}

#[derive(Debug, Clone)]
enum State<'a> {
    Palette(Items<'a>),
    /// 次の指定が当たる色。`None` なら終わり。
    Dynamic(Items<'a>, Option<Dynamic>),
    ResetPalette(Items<'a>),
    Control(Items<'a>),
    One(Option<Request<'static>>),
}

impl<'a> Iterator for Requests<'a> {
    type Item = Request<'a>;

    fn next(&mut self) -> Option<Request<'a>> {
        match &mut self.state {
            State::One(r) => r.take(),
            State::Palette(items) => loop {
                // `番号;色` の組。どちらかが無ければ（最後の余り）終わり
                let (index, spec) = (items.next()?, items.next()?);
                let Some(i) = parse_index(index) else {
                    continue;
                };
                if spec == [xterm::QUERY] {
                    return Some(Request::Query(Query::Xterm(XtermTarget::Palette(i))));
                }
                if let Some(colour) = parse_spec(spec) {
                    return Some(Request::Set {
                        target: Target::Palette(i),
                        colour,
                    });
                }
            },
            State::Dynamic(items, next) => loop {
                let d = (*next)?;
                let spec = items.next()?;
                *next = d.next();
                if spec == [xterm::QUERY] {
                    return Some(Request::Query(Query::Xterm(XtermTarget::Dynamic(d))));
                }
                if let Some(colour) = parse_spec(spec) {
                    return Some(Request::Set {
                        target: d.into(),
                        colour,
                    });
                }
            },
            State::ResetPalette(items) => loop {
                if let Some(i) = parse_index(items.next()?) {
                    return Some(Request::Reset {
                        target: Target::Palette(i),
                    });
                }
            },
            State::Control(items) => loop {
                let item = items.next()?;
                if item.is_empty() {
                    continue;
                }
                let (key, value) = match item.iter().position(|&b| b == KEY_VALUE_SEPARATOR) {
                    Some(eq) => (&item[..eq], Some(&item[eq + 1..])),
                    None => (item, None),
                };
                let Some(target) = control_target(key) else {
                    return Some(Request::Unknown { key });
                };
                match value {
                    None => return Some(Request::Reset { target }),
                    Some([QUERY]) => return Some(Request::Query(Query::Control { target, key })),
                    Some([]) => return Some(Request::Dynamic { target }),
                    Some(spec) => {
                        if let Some(colour) = parse_spec(spec) {
                            return Some(Request::Set { target, colour });
                        }
                    }
                }
            },
        }
    }
}

/// `;` で区切った項目を前から 1 つずつ出す（`str::split` と同じく、空の中身からは空の項目を 1 つ出す）。
#[derive(Debug, Clone)]
struct Items<'a> {
    rest: Option<&'a [u8]>,
}

impl<'a> Items<'a> {
    fn new(text: &'a [u8]) -> Self {
        Items { rest: Some(text) }
    }
}

impl<'a> Iterator for Items<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        let rest = self.rest?;
        match rest.iter().position(|&b| b == KEY_SEPARATOR) {
            Some(sep) => {
                self.rest = Some(&rest[sep + 1..]);
                Some(&rest[..sep])
            }
            None => {
                self.rest = None;
                Some(rest)
            }
        }
    }
}

/// OSC の中身を色の命令にする。Ps（最初の `;` の前）がちょうど `4`・`10`・`11`・`12`・`104`・`110`・
/// `111`・`112`・`21` でなければ `None`（`0004` などは扱わない）。
#[inline]
pub fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    let number = crate::osc::number(crate::osc::split(data).0)?;
    let function = match XtermOsc::from_number(number) {
        Some(XtermOsc::ChangeColourNumber) => Function::Palette,
        Some(XtermOsc::ChangeForegroundColour) => Function::Dynamic(Dynamic::Foreground),
        Some(XtermOsc::ChangeBackgroundColour) => Function::Dynamic(Dynamic::Background),
        Some(XtermOsc::ChangeCursorColour) => Function::Dynamic(Dynamic::Cursor),
        Some(XtermOsc::ResetColourNumber) => Function::ResetPalette,
        Some(XtermOsc::ResetForegroundColour) => Function::ResetDynamic(Dynamic::Foreground),
        Some(XtermOsc::ResetBackgroundColour) => Function::ResetDynamic(Dynamic::Background),
        Some(XtermOsc::ResetCursorColour) => Function::ResetDynamic(Dynamic::Cursor),
        _ => match KittyOsc::from_number(number) {
            Some(KittyOsc::ColourControl) => Function::Control,
            _ => return None,
        },
    };
    Some(Command {
        function,
        data,
        terminator: if bell_terminated {
            Terminator::Bel
        } else {
            Terminator::St
        },
    })
}

/// OSC 4・104 の色の番号。10 進の 0〜255 で、先頭の `+` を 1 つまで受ける（Rust の `str::parse::<u8>` と同じ）。
fn parse_index(s: &[u8]) -> Option<u8> {
    let digits = s.strip_prefix(b"+").unwrap_or(s);
    if digits.is_empty() {
        return None;
    }
    let mut n: u32 = 0;
    for &b in digits {
        if !b.is_ascii_digit() {
            return None;
        }
        n = n * 10 + u32::from(b - b'0');
        if n > u32::from(u8::MAX) {
            return None;
        }
    }
    Some(n as u8)
}

/// OSC 21 のキーを読む。規格の定義（[`ColourKey::from_bytes`]）に無いものでも、
/// `transparent_background_color+N` は今までどおり受ける。
fn control_target(key: &[u8]) -> Option<Target> {
    match ColourKey::from_bytes(key) {
        Some(ColourKey::Named(named)) => match named {
            NamedColourKey::Foreground => Some(Target::Foreground),
            NamedColourKey::Background => Some(Target::Background),
            NamedColourKey::SelectionBackground => Some(Target::SelectionBackground),
            NamedColourKey::SelectionForeground => Some(Target::SelectionForeground),
            NamedColourKey::Cursor => Some(Target::Cursor),
            NamedColourKey::CursorText => Some(Target::CursorText),
            NamedColourKey::VisualBell => Some(Target::VisualBell),
            _ => None,
        },
        Some(ColourKey::Palette(i)) => Some(Target::Palette(i)),
        Some(ColourKey::TransparentBackground(n)) => Some(Target::TransparentBackground(n)),
        Some(_) => None,
        None => {
            let n = key.strip_prefix(TRANSPARENT_BACKGROUND_PREFIX.as_bytes())?;
            if !n.starts_with(b"+") {
                return None;
            }
            let n = parse_index(n)?;
            (1..=TRANSPARENT_BACKGROUND_COUNT)
                .contains(&n)
                .then_some(Target::TransparentBackground(n))
        }
    }
}

/// 色の値の書き方（`rgb:`・`#`・`rgbi:`・名前。`@不透明度` は読み捨てる）を RGB にする。読めなければ `None`。
///
/// - `rgb:r/g/b`: 1〜4 桁の 16 進数を、桁の数の最大値に対する割合で 8 ビットにする。
/// - `#rgb`（3・6・9・12 桁）: 書いた桁を 16 ビットの値の上位ビットとして読む（`#3a7` は `#3000a0007000`）。
/// - `rgbi:r/g/b`: 0〜1 の実数（範囲の外は切り詰める。NaN は読めない）。
/// - 名前: X11 の色の一部。
///
/// 大文字小文字は区別しない。`@` の後ろが数として読めなければ、全体を読めないとする。
pub fn parse_spec(spec: &[u8]) -> Option<Rgb> {
    let s = match spec.iter().position(|&b| b == b'@') {
        Some(at) => {
            std::str::from_utf8(&spec[at + 1..])
                .ok()?
                .parse::<f64>()
                .ok()?;
            &spec[..at]
        }
        None => spec,
    };
    if let Some(rest) = strip_prefix_ignore_case(s, b"rgb:") {
        let mut it = rest.split(|&b| b == b'/');
        let (r, g, b) = (it.next()?, it.next()?, it.next()?);
        if it.next().is_some() {
            return None;
        }
        return Some([scale_hex(r)?, scale_hex(g)?, scale_hex(b)?]);
    }
    if let Some(rest) = s.strip_prefix(b"#") {
        let n = rest.len();
        if n == 0 || n % 3 != 0 || n > 12 {
            return None;
        }
        let d = n / 3;
        return Some([
            top_byte(&rest[..d])?,
            top_byte(&rest[d..2 * d])?,
            top_byte(&rest[2 * d..])?,
        ]);
    }
    if let Some(rest) = strip_prefix_ignore_case(s, b"rgbi:") {
        let mut it = rest.split(|&b| b == b'/');
        let mut out = [0u8; 3];
        for o in &mut out {
            let v: f64 = std::str::from_utf8(it.next()?).ok()?.parse().ok()?;
            if v.is_nan() {
                return None;
            }
            *o = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        return it.next().is_none().then_some(out);
    }
    NAMES
        .iter()
        .find(|(n, _)| n.as_bytes().eq_ignore_ascii_case(s))
        .map(|(_, c)| *c)
}

fn strip_prefix_ignore_case<'a>(s: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    let (head, rest) = s.split_at_checked(prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then_some(rest)
}

/// 1 から 4 桁の 16 進数を、16 ビットの値の上位 8 ビットにする（足りない桁は下に 0）。
fn top_byte(s: &[u8]) -> Option<u8> {
    let v = hex(s)? << (16 - 4 * s.len());
    Some((v >> 8) as u8)
}

/// 1 から 4 桁の 16 進数を 8 ビットにする。
fn scale_hex(s: &[u8]) -> Option<u8> {
    let v = hex(s)?;
    let max = (1u32 << (4 * s.len())) - 1;
    Some(((v * 255 + max / 2) / max) as u8)
}

/// 1 から 4 桁の 16 進数。
fn hex(s: &[u8]) -> Option<u32> {
    if s.is_empty() || s.len() > 4 {
        return None;
    }
    s.iter().try_fold(0u32, |v, &b| {
        let d = (b as char).to_digit(16)?;
        Some(v << 4 | d)
    })
}

/// 受け付ける色の名前（X11 の色の一部。大文字小文字は区別しない）。
const NAMES: &[(&str, Rgb)] = &[
    ("black", [0, 0, 0]),
    ("white", [255, 255, 255]),
    ("red", [255, 0, 0]),
    ("green", [0, 255, 0]),
    ("blue", [0, 0, 255]),
    ("yellow", [255, 255, 0]),
    ("cyan", [0, 255, 255]),
    ("magenta", [255, 0, 255]),
    ("gray", [190, 190, 190]),
    ("grey", [190, 190, 190]),
    ("orange", [255, 165, 0]),
    ("purple", [160, 32, 240]),
    ("brown", [165, 42, 42]),
    ("pink", [255, 192, 203]),
    ("navy", [0, 0, 128]),
    ("gold", [255, 215, 0]),
    ("maroon", [176, 48, 96]),
];

/// xterm の問い合わせ（OSC 4・10〜12）への返答 1 つを `out` の後ろに書く。
///
/// 形は `ESC ] 4 ; 番号 ; rgb:rrrr/gggg/bbbb` か `ESC ] 10 ; rgb:…`（11・12 も同じ）で、終わりは `terminator`。
/// 色は 16 ビットずつ書く（xterm.js と同じ書き方）。
pub fn write_query_reply(
    out: &mut Vec<u8>,
    target: XtermTarget,
    colour: Rgb,
    terminator: Terminator,
) {
    write_osc_start(out);
    // Vec への書き込みは失敗しない
    let _ = match target {
        XtermTarget::Palette(i) => write!(out, "{};{i};", XtermOsc::ChangeColourNumber.number()),
        XtermTarget::Dynamic(d) => write!(out, "{};", d.number()),
    };
    let [r, g, b] = colour.map(|c| u16::from(c) * 0x101);
    let _ = write!(out, "rgb:{r:04x}/{g:04x}/{b:04x}");
    terminator.write(out);
}

fn write_osc_start(out: &mut Vec<u8>) {
    out.extend_from_slice(&[C0::Esc.byte(), C1::Osc.esc_final()]);
}

/// OSC 21 の返答を 1 つにまとめて、`out` の後ろに書く。
///
/// 形は `ESC ] 21 ; キー=色 ; unknown=… ST`。項目が 1 つも無ければ何も書かない。
#[derive(Debug)]
pub struct ControlReply<'o> {
    out: &'o mut Vec<u8>,
    items: usize,
}

impl<'o> ControlReply<'o> {
    /// `out` の後ろに書く返答を始める。
    pub fn new(out: &'o mut Vec<u8>) -> Self {
        ControlReply { out, items: 0 }
    }

    fn item(&mut self) {
        if self.items == 0 {
            write_osc_start(self.out);
            let _ = write!(self.out, "{};", KittyOsc::ColourControl.number());
        } else {
            self.out.push(KEY_SEPARATOR);
        }
        self.items += 1;
    }

    /// 問い合わせへの返答。`key=rgb:rr/gg/bb`、動的な色（`None`）なら `key=`。
    pub fn colour(&mut self, key: &[u8], colour: Option<Rgb>) {
        self.item();
        self.out.extend_from_slice(key);
        self.out.push(KEY_VALUE_SEPARATOR);
        if let Some([r, g, b]) = colour {
            let _ = write!(self.out, "rgb:{r:02x}/{g:02x}/{b:02x}");
        }
    }

    /// 知らないキーへの返答。`unknown=` の後ろに、キーを詰め物なしの base64 にしたものを書く。
    ///
    /// キーの壊れた UTF-8 は、置き換えの字（U+FFFD）にしてから base64 にする。
    pub fn unknown(&mut self, key: &[u8]) {
        self.item();
        self.out.extend_from_slice(UNKNOWN_KEY.as_bytes());
        self.out.push(KEY_VALUE_SEPARATOR);
        let mut b64 = Base64::new(self.out);
        for chunk in key.utf8_chunks() {
            b64.extend(chunk.valid().as_bytes());
            if !chunk.invalid().is_empty() {
                b64.extend(
                    char::REPLACEMENT_CHARACTER
                        .encode_utf8(&mut [0; 4])
                        .as_bytes(),
                );
            }
        }
        b64.finish();
    }

    /// 返答を終える。項目が 1 つでもあれば終わりを書いて真を返し、無ければ何も書かずに偽を返す。
    pub fn finish(self, terminator: Terminator) -> bool {
        if self.items == 0 {
            return false;
        }
        terminator.write(self.out);
        true
    }
}

/// 詰め物なしの base64 を、確保せずに書く。
struct Base64<'o> {
    out: &'o mut Vec<u8>,
    buf: [u8; 3],
    len: usize,
}

impl<'o> Base64<'o> {
    const TABLE: &'static [u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    fn new(out: &'o mut Vec<u8>) -> Self {
        Base64 {
            out,
            buf: [0; 3],
            len: 0,
        }
    }

    fn extend(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.buf[self.len] = b;
            self.len += 1;
            if self.len == 3 {
                self.flush();
            }
        }
    }

    fn flush(&mut self) {
        let n = self.buf[..self.len]
            .iter()
            .enumerate()
            .fold(0u32, |a, (i, &b)| a | u32::from(b) << (16 - 8 * i));
        for i in 0..=self.len {
            self.out
                .push(Self::TABLE[(n >> (18 - 6 * i) & 63) as usize]);
        }
        self.len = 0;
    }

    fn finish(mut self) {
        if self.len > 0 {
            self.flush();
        }
    }
}

#[cfg(test)]
mod tests;
