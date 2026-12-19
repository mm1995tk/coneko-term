//! SGR（`CSI ... m`）の属性を、字の属性（[`Attrs`]）に当てる。
//!
//! パラメーターの読み分け（番号・色の指定・下線の形）はコーデック（`coneko_term_codec::rendition`）が
//! 受け持つ。ここは読んだ属性 1 つを、セルの属性に当てる。

use super::State;
use crate::screen::cell::{AttrFlags, Attrs, Color, UnderlineStyle};
use crate::work;
use coneko_term_codec::rendition::{self, Attribute, Colour};

impl State {
    /// SGR。
    pub(super) fn rendition(&mut self, command: rendition::Command<'_>) {
        // `csi_dispatch` で数えていたのと同じ量
        self.charge(work::DISPATCH);
        let mut pen = self.screen.pen;
        for a in command.attributes() {
            apply(&mut pen, a);
        }
        self.screen.pen = pen;
    }
}

/// 色をセルの色にする。
fn color(c: Colour) -> Color {
    match c {
        Colour::Default => Color::Default,
        Colour::Indexed(n) => Color::Palette(n),
        Colour::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// 下線の形をセルの下線の形にする。知らない形は 1 本線にする。
pub(super) fn underline_style(s: rendition::UnderlineStyle) -> UnderlineStyle {
    use rendition::UnderlineStyle as U;
    match s {
        U::None => UnderlineStyle::None,
        U::Single | U::Other(_) => UnderlineStyle::Single,
        U::Double => UnderlineStyle::Double,
        U::Curly => UnderlineStyle::Curly,
        U::Dotted => UnderlineStyle::Dotted,
        U::Dashed => UnderlineStyle::Dashed,
    }
}

/// 属性 1 つを `pen` に当てる。DECCARA はセルごとに呼ぶので、呼ぶ所に展開させる。
#[inline]
pub(super) fn apply(pen: &mut Attrs, a: Attribute) {
    match a {
        Attribute::Reset => *pen = Attrs::default(),
        Attribute::Bold => pen.flags.insert(AttrFlags::BOLD),
        Attribute::Faint => pen.flags.insert(AttrFlags::DIM),
        Attribute::Italic => pen.flags.insert(AttrFlags::ITALIC),
        Attribute::Underline(s) => pen.underline.style = underline_style(s),
        Attribute::SlowBlink | Attribute::RapidBlink => pen.flags.insert(AttrFlags::BLINK),
        Attribute::Inverse => pen.flags.insert(AttrFlags::INVERSE),
        Attribute::Conceal => pen.flags.insert(AttrFlags::INVISIBLE),
        Attribute::CrossedOut => pen.flags.insert(AttrFlags::STRIKETHROUGH),
        Attribute::NormalIntensity => {
            pen.flags.remove(AttrFlags::BOLD);
            pen.flags.remove(AttrFlags::DIM);
        }
        Attribute::NotBold => pen.flags.remove(AttrFlags::BOLD),
        Attribute::NotFaint => pen.flags.remove(AttrFlags::DIM),
        Attribute::NotItalic => pen.flags.remove(AttrFlags::ITALIC),
        Attribute::NotUnderlined => pen.underline.style = UnderlineStyle::None,
        Attribute::NotBlinking => pen.flags.remove(AttrFlags::BLINK),
        Attribute::NotInverse => pen.flags.remove(AttrFlags::INVERSE),
        Attribute::Reveal => pen.flags.remove(AttrFlags::INVISIBLE),
        Attribute::NotCrossedOut => pen.flags.remove(AttrFlags::STRIKETHROUGH),
        Attribute::Foreground(c) => pen.fg = color(c),
        Attribute::Background(c) => pen.bg = color(c),
        Attribute::UnderlineColour(c) => pen.underline.color = color(c),
    }
}
