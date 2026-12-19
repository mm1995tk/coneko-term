//! 画面の復元に使う命令の書き出し。
//!
//! 端末本体の `Terminal::serialize` が、画面から何をどの順で書くかを決め、ここの関数で命令を 1 つずつ
//! バイト列にする。ここは画面を見ない。渡された値を、決まった形で `out` の後ろに書くだけ。
//!
//! 書き方は、復元のために決めたもの:
//!
//! - 位置は CUP、列は CHA、上下は CUU・CUD で書く（HVP・HPA などは使わない）。
//! - SGR の色は `38;5;n`・`48;2;r;g;b` の `;` の形で書く（`30`〜`37` などの短い形は使わない）。下線の形は
//!   `4:n`（1 本線は `4`）。
//! - OSC 4・10〜12・66 の終わりは ST、OSC 133 の終わりは BEL。
//! - kitty graphics は、返事をさせない（`q=2`）。配置はカーソルを動かさない（`C=1`）。
//!
//! 書けない値は、引数の型で受けない（[`Motion`] は CUP・CHA・CUU・CUD の 4 つだけ、色は
//! [`XtermTarget`] だけ）。
//!
//! 値の定義は `terminal-control-functions` のものを使う。

use crate::colour::{Rgb, XtermTarget};
use crate::graphics::Format;
use crate::mode::{Kind, Mode};
use crate::prompt::PromptMark;
use crate::rendition::{Attribute, Colour, UnderlineStyle};
use crate::sequence::{write_csi, write_decimal};
use crate::text_sizing::SizedText;
use terminal_control_functions::dec::{self, EscFinal};
use terminal_control_functions::ecma48::sequence_byte::{SEPARATOR, SUB_SEPARATOR};
use terminal_control_functions::ecma48::{
    self, ControlSequence, IndependentControl, TabulationClear, C0, C1,
};
use terminal_control_functions::finalterm::OperatingSystemCommand as FinaltermOsc;
use terminal_control_functions::kitty::graphics::{
    Action, Compression, CursorMovement, DisplayKey, GeneralKey, ImageKey, More, PlacementKind,
    Quiet, TransmissionKey, APC_IDENTIFIER, CONTROL_DATA_END, KEY_SEPARATOR, KEY_VALUE_SEPARATOR,
};
use terminal_control_functions::kitty::text_sizing::{self as ts, MetadataKey};
use terminal_control_functions::kitty::{self, OperatingSystemCommand as KittyOsc};
use terminal_control_functions::t416::ColourSpecification;
use terminal_control_functions::xterm::{self, OperatingSystemCommand as XtermOsc};

/// 画像のデータを送るときの、1 つの APC に入れる base64 の字数（kitty の推奨と同じ）。
pub const IMAGE_CHUNK: usize = 4096;

/// 復元が使うカーソルの移動。行と列は 1 から数える。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// CUP（`CSI 行 ; 列 H`）。
    Position {
        /// 行。
        row: u32,
        /// 列。
        column: u32,
    },
    /// CHA（`CSI 列 G`）。
    Column(u32),
    /// CUU（`CSI n A`）。
    Up(u32),
    /// CUD（`CSI n B`）。
    Down(u32),
}

/// カーソルの形（DECSCUSR）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    /// ブロック。
    Block,
    /// 下線。
    Underline,
    /// 棒。
    Bar,
}

/// 送り直す画像（`a=t`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Image<'a> {
    /// `i`。0 でないこと（0 は名指しできない）。
    pub id: u32,
    /// `I`。番号があれば。
    pub number: Option<u32>,
    /// `f`。
    pub format: Format,
    /// `o=z` を付けるか（データが zlib で圧縮したままか）。
    pub compressed: bool,
    /// `s`。0 なら書かない。
    pub width: u32,
    /// `v`。0 なら書かない。
    pub height: u32,
    /// データ（base64 にする前）。
    pub data: &'a [u8],
}

/// 置き直す配置（`a=p`）。いまのカーソルの位置に置く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// `i`。
    pub image_id: u32,
    /// `p`。0 なら書かない。
    pub placement_id: u32,
    /// `x`・`y`・`w`・`h`（画像のうち表示する部分）。0 のものは書かない。
    pub source: [u32; 4],
    /// `X`・`Y`（最初のセルの中のずれ）。0 のものは書かない。
    pub offset: [u32; 2],
    /// `c`・`r`。`None` なら書かない（書かれる側のセルの大きさで決め直す）。
    pub cells: Option<(u32, u32)>,
    /// `z`。0 なら書かない。
    pub z: i32,
    /// `U=1`（仮の配置）にするか。
    pub virtual_placement: bool,
}

/// RIS（`ESC c`）。
pub fn write_reset(out: &mut Vec<u8>) {
    out.extend_from_slice(&[C0::Esc.byte(), IndependentControl::Ris.byte()]);
}

/// カーソルを動かす。
pub fn write_motion(out: &mut Vec<u8>, motion: Motion) {
    match motion {
        Motion::Position { row, column } => write_csi(
            out,
            ControlSequence::Cup.key(),
            [u64::from(row), u64::from(column)],
        ),
        Motion::Column(n) => write_csi(out, ControlSequence::Cha.key(), [u64::from(n)]),
        Motion::Up(n) => write_csi(out, ControlSequence::Cuu.key(), [u64::from(n)]),
        Motion::Down(n) => write_csi(out, ControlSequence::Cud.key(), [u64::from(n)]),
    }
}

/// DECSC（`ESC 7`）。
pub fn write_save_cursor(out: &mut Vec<u8>) {
    out.extend_from_slice(&[C0::Esc.byte(), EscFinal::Decsc.byte()]);
}

/// CR LF。
pub fn write_line_break(out: &mut Vec<u8>) {
    out.extend_from_slice(&[C0::Cr.byte(), C0::Lf.byte()]);
}

/// LF。
pub fn write_line_feed(out: &mut Vec<u8>) {
    out.push(C0::Lf.byte());
}

/// モードを立てる（`on`）か下ろす。DEC の私用のモードは `CSI ? n h`・`CSI ? n l`、ANSI のモードは
/// `CSI n h`・`CSI n l`。
pub fn write_mode(out: &mut Vec<u8>, mode: Mode, on: bool) {
    let key = match (mode.kind(), on) {
        (Kind::Ansi, true) => ControlSequence::Sm.key(),
        (Kind::Ansi, false) => ControlSequence::Rm.key(),
        (Kind::Private, true) => dec::ControlSequence::Decset.key(),
        (Kind::Private, false) => dec::ControlSequence::Decrst.key(),
    };
    write_csi(out, key, [u64::from(mode.number())]);
}

/// SGR。`attributes` を並べた順に書く。
pub fn write_rendition(out: &mut Vec<u8>, attributes: impl IntoIterator<Item = Attribute>) {
    use ecma48::Sgr as S;
    let key = ControlSequence::Sgr.key();
    out.extend_from_slice(&[C0::Esc.byte(), C1::Csi.esc_final()]);
    for (i, a) in attributes.into_iter().enumerate() {
        if i > 0 {
            out.push(SEPARATOR);
        }
        let n = |sgr: S| u64::from(sgr.param());
        let simple = match a {
            Attribute::Reset => n(S::Default),
            Attribute::Bold => n(S::Bold),
            Attribute::Faint => n(S::Faint),
            Attribute::Italic => n(S::Italicized),
            Attribute::SlowBlink => n(S::SlowlyBlinking),
            Attribute::RapidBlink => n(S::RapidlyBlinking),
            Attribute::Inverse => n(S::NegativeImage),
            Attribute::Conceal => n(S::Concealed),
            Attribute::CrossedOut => n(S::CrossedOut),
            Attribute::NormalIntensity => n(S::NormalIntensity),
            Attribute::NotBold => u64::from(kitty::Sgr::NotBold.param()),
            Attribute::NotFaint => u64::from(kitty::Sgr::NotFaint.param()),
            Attribute::NotItalic => n(S::NotItalicized),
            Attribute::NotUnderlined => n(S::NotUnderlined),
            Attribute::NotBlinking => n(S::Steady),
            Attribute::NotInverse => n(S::PositiveImage),
            Attribute::Reveal => n(S::Revealed),
            Attribute::NotCrossedOut => n(S::NotCrossedOut),
            Attribute::Underline(style) => {
                write_decimal(out, n(S::SinglyUnderlined));
                if let Some(v) = underline_number(style) {
                    out.push(SUB_SEPARATOR);
                    write_decimal(out, u64::from(v));
                }
                continue;
            }
            Attribute::Foreground(c) => {
                write_colour_attribute(out, n(S::ForegroundT416), n(S::DefaultForeground), c);
                continue;
            }
            Attribute::Background(c) => {
                write_colour_attribute(out, n(S::BackgroundT416), n(S::DefaultBackground), c);
                continue;
            }
            Attribute::UnderlineColour(c) => {
                write_colour_attribute(
                    out,
                    u64::from(kitty::Sgr::UnderlineColour.param()),
                    u64::from(kitty::Sgr::DefaultUnderlineColour.param()),
                    c,
                );
                continue;
            }
        };
        write_decimal(out, simple);
    }
    out.push(key.final_byte);
}

/// `4` に続けるサブパラメーター。1 本線は付けない（`4` だけ）。
fn underline_number(style: UnderlineStyle) -> Option<u32> {
    use kitty::UnderlineStyle as K;
    Some(match style {
        UnderlineStyle::Single => return None,
        UnderlineStyle::None => K::None.number(),
        UnderlineStyle::Double => K::Double.number(),
        UnderlineStyle::Curly => K::Curly.number(),
        UnderlineStyle::Dotted => K::Dotted.number(),
        UnderlineStyle::Dashed => K::Dashed.number(),
        UnderlineStyle::Other(v) => v,
    })
}

/// 色の属性（38・48・58 の `;` の形か、39・49・59）。
fn write_colour_attribute(out: &mut Vec<u8>, set: u64, default: u64, colour: Colour) {
    match colour {
        Colour::Default => write_decimal(out, default),
        Colour::Indexed(i) => {
            for v in [
                set,
                u64::from(ColourSpecification::Indexed.number()),
                u64::from(i),
            ] {
                write_decimal(out, v);
                out.push(SEPARATOR);
            }
            out.pop();
        }
        Colour::Rgb(r, g, b) => {
            for v in [
                set,
                u64::from(ColourSpecification::Direct.number()),
                u64::from(r),
                u64::from(g),
                u64::from(b),
            ] {
                write_decimal(out, v);
                out.push(SEPARATOR);
            }
            out.pop();
        }
    }
}

/// DECSTBM（`CSI 上 ; 下 r`）。行は 1 から数える。
pub fn write_scroll_region(out: &mut Vec<u8>, top: u32, bottom: u32) {
    write_csi(
        out,
        dec::ControlSequence::Decstbm.key(),
        [u64::from(top), u64::from(bottom)],
    );
}

/// TBC で、タブ位置を全部消す（`CSI 3 g`）。
pub fn write_clear_all_tabs(out: &mut Vec<u8>) {
    write_csi(
        out,
        ControlSequence::Tbc.key(),
        [u64::from(TabulationClear::AllCharacter.number())],
    );
}

/// HTS（`ESC H`）。いまの列をタブ位置にする。
pub fn write_tab_set(out: &mut Vec<u8>) {
    out.extend_from_slice(&[C0::Esc.byte(), C1::Hts.esc_final()]);
}

/// ECH（`CSI n X`）。
pub fn write_erase_characters(out: &mut Vec<u8>, n: u32) {
    write_csi(out, ControlSequence::Ech.key(), [u64::from(n)]);
}

/// DECSCUSR（`CSI n SP q`、1〜6）。
pub fn write_cursor_style(out: &mut Vec<u8>, shape: CursorShape, blinking: bool) {
    let n = match (shape, blinking) {
        (CursorShape::Block, true) => dec::CursorStyle::BlinkingBlock.number(),
        (CursorShape::Block, false) => dec::CursorStyle::SteadyBlock.number(),
        (CursorShape::Underline, true) => dec::CursorStyle::BlinkingUnderline.number(),
        (CursorShape::Underline, false) => dec::CursorStyle::SteadyUnderline.number(),
        (CursorShape::Bar, true) => xterm::CursorStyle::BlinkingBar.number(),
        (CursorShape::Bar, false) => xterm::CursorStyle::SteadyBar.number(),
    };
    write_csi(out, dec::ControlSequence::Decscusr.key(), [u64::from(n)]);
}

/// kitty のキーボードのフラグを積む（`CSI > flags u`）。
pub fn write_keyboard_push(out: &mut Vec<u8>, flags: u32) {
    write_csi(
        out,
        kitty::ControlSequence::PushKeyboardFlags.key(),
        [u64::from(flags)],
    );
}

/// 色を決める（`OSC 4 ; 番号 ; rgb:rr/gg/bb ST`・`OSC 10 ; rgb:rr/gg/bb ST` など）。色は 8 ビットずつ書く。
pub fn write_colour(out: &mut Vec<u8>, target: XtermTarget, colour: Rgb) {
    crate::osc::write_start(out);
    match target {
        XtermTarget::Palette(i) => {
            write_decimal(out, u64::from(XtermOsc::ChangeColourNumber.number()));
            out.push(SEPARATOR);
            write_decimal(out, u64::from(i));
        }
        XtermTarget::Dynamic(d) => write_decimal(out, u64::from(d.number())),
    }
    out.push(SEPARATOR);
    out.extend_from_slice(b"rgb:");
    for (i, c) in colour.into_iter().enumerate() {
        if i > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(&hex2(c));
    }
    crate::osc::Terminator::St.write(out);
}

/// 2 桁の小文字の 16 進。
fn hex2(v: u8) -> [u8; 2] {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    [DIGITS[usize::from(v >> 4)], DIGITS[usize::from(v & 15)]]
}

/// シェル連携の印（`OSC 133 ; 印 BEL`）。
pub fn write_prompt_mark(out: &mut Vec<u8>, mark: PromptMark) {
    crate::osc::write_start(out);
    write_decimal(out, u64::from(FinaltermOsc::SemanticPrompt.number()));
    out.extend_from_slice(&[SEPARATOR, mark.byte()]);
    crate::osc::Terminator::Bel.write(out);
}

/// kitty の字の大きさ（`OSC 66 ; s=…:w=…[:n=…:d=…:v=…:h=…] ; 字 ST`）。分母が 0 なら、分数の倍率の
/// キーは書かない。
pub fn write_sized_text(out: &mut Vec<u8>, text: &SizedText<'_>) {
    crate::osc::write_start(out);
    write_decimal(out, u64::from(KittyOsc::TextSizing.number()));
    out.push(SEPARATOR);
    let fraction = [
        (MetadataKey::Numerator, u32::from(text.numerator)),
        (MetadataKey::Denominator, u32::from(text.denominator)),
        (MetadataKey::VerticalAlignment, text.vertical.number()),
        (MetadataKey::HorizontalAlignment, text.horizontal.number()),
    ];
    let size = [
        (MetadataKey::Scale, u32::from(text.scale)),
        (MetadataKey::Width, u32::from(text.width)),
    ];
    let fraction = if text.denominator != 0 {
        &fraction[..]
    } else {
        &[]
    };
    for (i, &(key, v)) in size.iter().chain(fraction).enumerate() {
        if i > 0 {
            out.push(ts::KEY_SEPARATOR);
        }
        out.extend_from_slice(&[key.byte(), ts::KEY_VALUE_SEPARATOR]);
        write_decimal(out, u64::from(v));
    }
    out.push(ts::METADATA_END);
    out.extend_from_slice(text.text.as_bytes());
    crate::osc::Terminator::St.write(out);
}

/// 画像のデータを送る（`a=t`、返事はさせない）。base64 を [`IMAGE_CHUNK`] 字ずつに分け、続きがあれば
/// `m=1` でつなぐ。データが空なら何も書かない。
pub fn write_image(out: &mut Vec<u8>, image: &Image<'_>) {
    let data = crate::base64::encode(image.data);
    let chunks: Vec<&[u8]> = data.as_bytes().chunks(IMAGE_CHUNK).collect();
    for (k, chunk) in chunks.iter().enumerate() {
        let more = k + 1 < chunks.len();
        write_apc_start(out);
        let mut keys = Keys::new(out);
        if k == 0 {
            keys.byte(GeneralKey::Action.byte(), Action::Transmit.byte());
            keys.number(ImageKey::ImageId.byte(), image.id);
            keys.number(TransmissionKey::Format.byte(), image.format.number());
            if let Some(n) = image.number {
                keys.number(ImageKey::ImageNumber.byte(), n);
            }
            if image.compressed {
                keys.byte(
                    TransmissionKey::Compression.byte(),
                    Compression::Zlib.byte(),
                );
            }
            keys.nonzero(TransmissionKey::Width.byte(), image.width);
            keys.nonzero(TransmissionKey::Height.byte(), image.height);
            keys.number(GeneralKey::Quiet.byte(), Quiet::ReportNothing.number());
            if more {
                keys.number(TransmissionKey::More.byte(), More::Remaining.number());
            }
        } else {
            let m = if more { More::Remaining } else { More::Last };
            keys.number(TransmissionKey::More.byte(), m.number());
        }
        out.push(CONTROL_DATA_END);
        out.extend_from_slice(chunk);
        write_st(out);
    }
}

/// 配置を、いまのカーソルの位置に置く（`a=p`。カーソルは動かさず、返事はさせない）。
pub fn write_placement(out: &mut Vec<u8>, p: &Placement) {
    write_apc_start(out);
    let mut keys = Keys::new(out);
    keys.byte(GeneralKey::Action.byte(), Action::Put.byte());
    keys.number(ImageKey::ImageId.byte(), p.image_id);
    keys.nonzero(ImageKey::PlacementId.byte(), p.placement_id);
    for (key, v) in [
        (DisplayKey::SourceLeft, p.source[0]),
        (DisplayKey::SourceTop, p.source[1]),
        (DisplayKey::SourceWidth, p.source[2]),
        (DisplayKey::SourceHeight, p.source[3]),
        (DisplayKey::CellOffsetX, p.offset[0]),
        (DisplayKey::CellOffsetY, p.offset[1]),
    ] {
        keys.nonzero(key.byte(), v);
    }
    if let Some((cols, rows)) = p.cells {
        keys.number(DisplayKey::Columns.byte(), cols);
        keys.number(DisplayKey::Rows.byte(), rows);
    }
    if p.z != 0 {
        keys.key(DisplayKey::ZIndex.byte());
        if p.z < 0 {
            keys.out.push(b'-');
        }
        write_decimal(keys.out, u64::from(p.z.unsigned_abs()));
    }
    if p.virtual_placement {
        keys.number(
            DisplayKey::PlacementKind.byte(),
            PlacementKind::Virtual.number(),
        );
    }
    keys.number(
        DisplayKey::CursorMovement.byte(),
        CursorMovement::Stay.number(),
    );
    keys.number(GeneralKey::Quiet.byte(), Quiet::ReportNothing.number());
    write_st(out);
}

fn write_apc_start(out: &mut Vec<u8>) {
    out.extend_from_slice(&[C0::Esc.byte(), C1::Apc.esc_final(), APC_IDENTIFIER]);
}

fn write_st(out: &mut Vec<u8>) {
    out.extend_from_slice(&[C0::Esc.byte(), C1::St.esc_final()]);
}

/// kitty graphics の制御データの `キー=値` を `,` で区切って書く。
struct Keys<'o> {
    out: &'o mut Vec<u8>,
    first: bool,
}

impl<'o> Keys<'o> {
    fn new(out: &'o mut Vec<u8>) -> Self {
        Keys { out, first: true }
    }

    fn key(&mut self, key: u8) {
        if !self.first {
            self.out.push(KEY_SEPARATOR);
        }
        self.first = false;
        self.out.extend_from_slice(&[key, KEY_VALUE_SEPARATOR]);
    }

    fn number(&mut self, key: u8, v: u32) {
        self.key(key);
        write_decimal(self.out, u64::from(v));
    }

    fn nonzero(&mut self, key: u8, v: u32) {
        if v != 0 {
            self.number(key, v);
        }
    }

    fn byte(&mut self, key: u8, v: u8) {
        self.key(key);
        self.out.push(v);
    }
}

#[cfg(test)]
mod tests;
