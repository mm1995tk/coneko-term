//! 画面の復元に使う文字装飾の書き出し。

use super::{Attribute, Colour, UnderlineStyle};
use crate::vt::sequence::write_decimal;
use terminal_control_functions::ecma48::sequence_byte::{SEPARATOR, SUB_SEPARATOR};
use terminal_control_functions::ecma48::{self, ControlSequence, C0, C1};
use terminal_control_functions::kitty;
use terminal_control_functions::t416::ColourSpecification;

/// SGR。`attributes` を並べた順に書く。
/// 色は `38;5;n`・`48;2;r;g;b` のように `;` で区切り、下線の形は `4:n`（1 本線は `4`）で書く。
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

#[cfg(test)]
mod tests {
    use super::super::{self as rendition, Attribute, Colour, UnderlineStyle};
    use crate::terminal::decode::testing::{bytes, check_one};
    use crate::terminal::decode::Command;

    /// 複数の文字属性を一度に書き、下線の種類や色の引数が次の属性に混ざらないことを確かめる。
    #[test]
    fn rendition() {
        let attrs = [
            Attribute::Reset,
            Attribute::Bold,
            Attribute::Faint,
            Attribute::Italic,
            Attribute::SlowBlink,
            Attribute::Inverse,
            Attribute::Conceal,
            Attribute::CrossedOut,
            Attribute::Underline(UnderlineStyle::Single),
            Attribute::Underline(UnderlineStyle::Double),
            Attribute::Underline(UnderlineStyle::Curly),
            Attribute::Underline(UnderlineStyle::Dotted),
            Attribute::Underline(UnderlineStyle::Dashed),
            Attribute::Foreground(Colour::Indexed(1)),
            Attribute::Background(Colour::Rgb(1, 2, 3)),
            Attribute::UnderlineColour(Colour::Indexed(200)),
        ];
        // パーサーが読むパラメーターの数には上限があるので、2 つに分けて確かめる。
        let b = bytes(|o| rendition::write_rendition(o, attrs));
        assert_eq!(
            b,
            b"\x1b[0;1;2;3;5;7;8;9;4;4:2;4:3;4:4;4:5;38;5;1;48;2;1;2;3;58;5;200m"
        );
        check_one(&b, |cmd| {
            let Command::Rendition(r) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
            assert_eq!(r.attributes().into_iter().collect::<Vec<_>>(), attrs);
        });

        let rest = [
            Attribute::RapidBlink,
            Attribute::NormalIntensity,
            Attribute::NotBold,
            Attribute::NotFaint,
            Attribute::NotItalic,
            Attribute::NotUnderlined,
            Attribute::NotBlinking,
            Attribute::NotInverse,
            Attribute::Reveal,
            Attribute::NotCrossedOut,
            Attribute::Underline(UnderlineStyle::None),
            Attribute::Underline(UnderlineStyle::Other(9)),
            Attribute::UnderlineColour(Colour::Rgb(9, 8, 7)),
            Attribute::Foreground(Colour::Default),
            Attribute::Background(Colour::Default),
            Attribute::UnderlineColour(Colour::Default),
        ];
        let b = bytes(|o| rendition::write_rendition(o, rest));
        assert_eq!(
            b,
            b"\x1b[6;22;221;222;23;24;25;27;28;29;4:0;4:9;58;2;9;8;7;39;49;59m"
        );
        check_one(&b, |cmd| {
            let Command::Rendition(r) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
            assert_eq!(r.attributes().into_iter().collect::<Vec<_>>(), rest);
        });
    }
}
