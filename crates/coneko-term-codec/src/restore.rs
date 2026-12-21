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

mod graphics;

pub use graphics::{write_image, write_placement, Image, Placement, IMAGE_CHUNK};

use crate::command::colour::{Rgb, XtermTarget};
use crate::command::mode::{Kind, Mode};
use crate::command::screen::cursor::{Appearance, Shape};
use crate::command::shell::prompt::PromptMark;
use crate::command::text::rendition::{Attribute, Colour, UnderlineStyle};
use crate::command::text::text_sizing::SizedText;
use crate::support::sequence::{write_csi, write_decimal};
use terminal_control_functions::dec::{self, EscFinal};
use terminal_control_functions::ecma48::sequence_byte::{SEPARATOR, SUB_SEPARATOR};
use terminal_control_functions::ecma48::{
    self, ControlSequence, IndependentControl, TabulationClear, C0, C1,
};
use terminal_control_functions::finalterm::OperatingSystemCommand as FinaltermOsc;
use terminal_control_functions::kitty::text_sizing::{self as ts, MetadataKey};
use terminal_control_functions::kitty::{self, OperatingSystemCommand as KittyOsc};
use terminal_control_functions::t416::ColourSpecification;
use terminal_control_functions::xterm::{self, OperatingSystemCommand as XtermOsc};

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

/// RIS（`ESC c`）。
pub fn write_reset(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), u8::from(IndependentControl::Ris)]);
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
    out.extend_from_slice(&[u8::from(C0::Esc), u8::from(EscFinal::Decsc)]);
}

/// CR LF。
pub fn write_line_break(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Cr), u8::from(C0::Lf)]);
}

/// LF。
pub fn write_line_feed(out: &mut Vec<u8>) {
    out.push(u8::from(C0::Lf));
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
    out.extend_from_slice(&[u8::from(C0::Esc), C1::Csi.esc_final()]);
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
            Attribute::NotBold => u64::from(u32::from(kitty::Sgr::NotBold)),
            Attribute::NotFaint => u64::from(u32::from(kitty::Sgr::NotFaint)),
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
                    u64::from(u32::from(kitty::Sgr::UnderlineColour)),
                    u64::from(u32::from(kitty::Sgr::DefaultUnderlineColour)),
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
        UnderlineStyle::None => u32::from(K::None),
        UnderlineStyle::Double => u32::from(K::Double),
        UnderlineStyle::Curly => u32::from(K::Curly),
        UnderlineStyle::Dotted => u32::from(K::Dotted),
        UnderlineStyle::Dashed => u32::from(K::Dashed),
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
                u64::from(u32::from(ColourSpecification::Indexed)),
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
                u64::from(u32::from(ColourSpecification::Direct)),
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
        [u64::from(u32::from(TabulationClear::AllCharacter))],
    );
}

/// HTS（`ESC H`）。いまの列をタブ位置にする。
pub fn write_tab_set(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), C1::Hts.esc_final()]);
}

/// ECH（`CSI n X`）。
pub fn write_erase_characters(out: &mut Vec<u8>, n: u32) {
    write_csi(out, ControlSequence::Ech.key(), [u64::from(n)]);
}

/// DECSCUSR（`CSI n SP q`、1〜6）。
pub fn write_cursor_style(out: &mut Vec<u8>, appearance: Appearance) {
    let n = match (appearance.shape, appearance.blinking) {
        (Shape::Block, true) => u32::from(dec::CursorStyle::BlinkingBlock),
        (Shape::Block, false) => u32::from(dec::CursorStyle::SteadyBlock),
        (Shape::Underline, true) => u32::from(dec::CursorStyle::BlinkingUnderline),
        (Shape::Underline, false) => u32::from(dec::CursorStyle::SteadyUnderline),
        (Shape::Bar, true) => u32::from(xterm::CursorStyle::BlinkingBar),
        (Shape::Bar, false) => u32::from(xterm::CursorStyle::SteadyBar),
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
    crate::support::osc::write_start(out);
    match target {
        XtermTarget::Palette(i) => {
            write_decimal(out, u64::from(u32::from(XtermOsc::ChangeColourNumber)));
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
    crate::support::osc::Terminator::St.write(out);
}

/// 2 桁の小文字の 16 進。
fn hex2(v: u8) -> [u8; 2] {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    [DIGITS[usize::from(v >> 4)], DIGITS[usize::from(v & 15)]]
}

/// シェル連携の印（`OSC 133 ; 印 BEL`）。
pub fn write_prompt_mark(out: &mut Vec<u8>, mark: PromptMark) {
    crate::support::osc::write_start(out);
    write_decimal(out, u64::from(u32::from(FinaltermOsc::SemanticPrompt)));
    out.extend_from_slice(&[SEPARATOR, u8::from(mark)]);
    crate::support::osc::Terminator::Bel.write(out);
}

/// kitty の字の大きさ（`OSC 66 ; s=…:w=…[:n=…:d=…:v=…:h=…] ; 字 ST`）。分母が 0 なら、分数の倍率の
/// キーは書かない。
pub fn write_sized_text(out: &mut Vec<u8>, text: &SizedText<'_>) {
    crate::support::osc::write_start(out);
    write_decimal(out, u64::from(u32::from(KittyOsc::TextSizing)));
    out.push(SEPARATOR);
    let fraction = [
        (MetadataKey::Numerator, u32::from(text.numerator)),
        (MetadataKey::Denominator, u32::from(text.denominator)),
        (MetadataKey::VerticalAlignment, u32::from(text.vertical)),
        (MetadataKey::HorizontalAlignment, u32::from(text.horizontal)),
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
        out.extend_from_slice(&[u8::from(key), ts::KEY_VALUE_SEPARATOR]);
        write_decimal(out, u64::from(v));
    }
    out.push(ts::METADATA_END);
    out.extend_from_slice(text.text.as_bytes());
    crate::support::osc::Terminator::St.write(out);
}
