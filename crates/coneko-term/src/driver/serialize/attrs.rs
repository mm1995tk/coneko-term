//! 色と字の属性: ペン（SGR）の差分と、テーマから変わった色だけを書く。

use super::Out;
use crate::protocols::display::editing::erase;
use crate::protocols::display::text::sgr::{self, Attribute};
use crate::protocols::external::color::{self, ColourTarget, DynamicColour};
use crate::protocols::external::color::{Colors, Theme};
use crate::terminal::screen::{AttrFlags, Attrs, Color, UnderlineStyle};

impl Out {
    /// 属性を `a` にする。いまと同じなら何も書かない。消去から守る印は DECSCA で、見た目の属性は SGR で、既定に戻して
    /// から、既定でないものを並べる。
    pub(super) fn set_pen(&mut self, a: Attrs) {
        let protect = a.flags.contains(AttrFlags::PROTECTED);
        if protect != self.pen.flags.contains(AttrFlags::PROTECTED) {
            erase::write_protection(&mut self.buf, protect);
            if protect {
                self.pen.flags.insert(AttrFlags::PROTECTED);
            } else {
                self.pen.flags.remove(AttrFlags::PROTECTED);
            }
        }
        if a == self.pen {
            return;
        }
        self.pen = a;
        let f = a.flags;
        let flag = |flag: AttrFlags, attribute: Attribute| f.contains(flag).then_some(attribute);
        let underline = a.underline.style;
        // 既定に戻した後なので、既定の色は書かない
        let color = |c: Color, attribute: fn(Color) -> Attribute| {
            (c != Color::Default).then(|| attribute(c))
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
            (underline != UnderlineStyle::None).then_some(Attribute::Underline(underline)),
            color(a.fg, Attribute::Foreground),
            color(a.bg, Attribute::Background),
            color(a.underline.color, Attribute::UnderlineColour),
        ];
        sgr::write_rendition(&mut self.buf, attributes.into_iter().flatten());
    }

    /// 文字・背景・カーソルの色とパレットのうち、テーマから変わっているもの。
    pub(super) fn colors(&mut self, cur: &Colors, theme: &Theme) {
        let base = Colors::from_theme(theme);
        for (d, a, b) in [
            (DynamicColour::Foreground, cur.foreground, base.foreground),
            (DynamicColour::Background, cur.background, base.background),
            (DynamicColour::Cursor, cur.cursor, base.cursor),
        ] {
            if a != b {
                color::write_colour(&mut self.buf, ColourTarget::Dynamic(d), a);
            }
        }
        for ((i, a), b) in (0..=u8::MAX).zip(&cur.palette).zip(&base.palette) {
            if a != b {
                color::write_colour(&mut self.buf, ColourTarget::Palette(i), *a);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! 字の属性（SGR）の差分と、テーマから変わった色の書き出し。
    //!
    //! 書き戻しの検査の道具（`replay` など）は、親（`serialize.rs`）のテストに置く。

    use super::super::tests::*;

    #[test]
    fn primary_screen_with_attributes_and_scrollback() {
        let mut t = term();
        for i in 0..30 {
            w(&mut t, &format!("\x1b[3{}mline {i}\x1b[0m\r\n", i % 8));
        }
        w(
            &mut t,
            "\x1b[1;4:3;38;2;1;2;3;48;5;100;58;5;9mstyled\x1b[0m \x1b[7;9;2mx\x1b[m plain",
        );
        w(
            &mut t,
            "\r\n\u{3042}\u{3044}e\u{301} \u{1F468}\u{200D}\u{1F469}",
        );
        assert!(t.screen().scrollback_len() > 20);
        replay(&t, 5000);
    }

    /// 消去から守る印は、セルにも、ペンにも、保存したカーソルにも戻る。
    #[test]
    fn protected_cells_and_pen() {
        let mut t = term();
        w(&mut t, "a\x1b[1\"qb\x1b[31mc\x1b[2\"qd\x1b[0m\u{3042}\r\n");
        w(&mut t, "\x1b[1\"q\x1b]66;s=2;X\x07\x1b7\x1b[\"q ");
        let mut b = replay(&t, 5000);
        w(&mut b, "\x1b8\x1b[1mpen\x1b[?2J");
        w(&mut t, "\x1b8\x1b[1mpen\x1b[?2J");
        assert_eq!(b.screen().row(0).cells(), t.screen().row(0).cells());
        assert_eq!(b.screen().row(0).cells()[1].text(), "b");
        replay(&t, 5000);
    }

    #[test]
    fn background_only_cells_and_gaps() {
        let mut t = term();
        w(&mut t, "\x1b[44m\x1b[2K\x1b[0m");
        w(
            &mut t,
            "\r\n\x1b[41mab\x1b[0m\x1b[5Gcd\x1b[10G\x1b[42m\x1b[3X\x1b[0m",
        );
        replay(&t, 5000);
    }

    #[test]
    fn changed_colors() {
        let mut t = term();
        w(
            &mut t,
            "\x1b]4;1;rgb:12/34/56\x07\x1b]10;#102030\x07\x1b]11;#405060\x07\x1b]12;#708090\x07",
        );
        replay(&t, 5000);
    }
}
