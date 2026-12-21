//! 色と字の属性: ペン（SGR）の差分と、テーマから変わった色だけを書く。

use super::Out;
use crate::screen::cell::{AttrFlags, Attrs, Color, UnderlineStyle};
use crate::terminal::{Colors, Theme};
use coneko_term_codec::command::colour::{self, Dynamic, XtermTarget};
use coneko_term_codec::command::text::rendition::{self, Attribute};

impl Out {
    /// 属性を `a` にする。いまと同じなら何も書かない。既定に戻してから、既定でない属性を並べる。
    pub(super) fn set_pen(&mut self, a: Attrs) {
        if a == self.pen {
            return;
        }
        self.pen = a;
        let f = a.flags;
        let flag = |flag: AttrFlags, attribute: Attribute| f.contains(flag).then_some(attribute);
        let underline = match a.underline.style {
            UnderlineStyle::None => None,
            UnderlineStyle::Single => Some(rendition::UnderlineStyle::Single),
            UnderlineStyle::Double => Some(rendition::UnderlineStyle::Double),
            UnderlineStyle::Curly => Some(rendition::UnderlineStyle::Curly),
            UnderlineStyle::Dotted => Some(rendition::UnderlineStyle::Dotted),
            UnderlineStyle::Dashed => Some(rendition::UnderlineStyle::Dashed),
        };
        let attributes = [
            Some(Attribute::Reset),
            flag(AttrFlags::BOLD, Attribute::Bold),
            flag(AttrFlags::DIM, Attribute::Faint),
            flag(AttrFlags::ITALIC, Attribute::Italic),
            flag(AttrFlags::BLINK, Attribute::SlowBlink),
            flag(AttrFlags::INVERSE, Attribute::Inverse),
            flag(AttrFlags::INVISIBLE, Attribute::Conceal),
            flag(AttrFlags::STRIKETHROUGH, Attribute::CrossedOut),
            underline.map(Attribute::Underline),
            colour(a.fg).map(Attribute::Foreground),
            colour(a.bg).map(Attribute::Background),
            colour(a.underline.color).map(Attribute::UnderlineColour),
        ];
        rendition::write_rendition(&mut self.buf, attributes.into_iter().flatten());
    }

    /// 文字・背景・カーソルの色とパレットのうち、テーマから変わっているもの。
    pub(super) fn colors(&mut self, cur: &Colors, theme: &Theme) {
        let base = Colors::from_theme(theme);
        for (d, a, b) in [
            (Dynamic::Foreground, cur.foreground, base.foreground),
            (Dynamic::Background, cur.background, base.background),
            (Dynamic::Cursor, cur.cursor, base.cursor),
        ] {
            if a != b {
                colour::write_colour(&mut self.buf, XtermTarget::Dynamic(d), a);
            }
        }
        for ((i, a), b) in (0..=u8::MAX).zip(&cur.palette).zip(&base.palette) {
            if a != b {
                colour::write_colour(&mut self.buf, XtermTarget::Palette(i), *a);
            }
        }
    }
}

/// セルの色を、SGR の色にする。既定の色は `None`（既定に戻した後なので書かない）。
fn colour(c: Color) -> Option<rendition::Colour> {
    match c {
        Color::Default => None,
        Color::Palette(n) => Some(rendition::Colour::Indexed(n)),
        Color::Rgb(r, g, b) => Some(rendition::Colour::Rgb(r, g, b)),
    }
}
