//! SGR（`CSI Ps… m`、字の属性）: 読み取り、書き出し、字の属性（ペン）への当て方。
//!
//! 値の定義は `terminal-specs` の `ecma48::Sgr`・`xterm::Sgr`・`kitty::Sgr`・
//! `kitty::UnderlineStyle`・`t416::ColourSpecification` を使う。
//!
//! - [`from_csi`] は CSI を SGR の命令にし、[`Attributes`] がパラメーターの並びを属性に読む。[`Attributes`] は
//!   矩形の範囲の属性（[`super::rect`]、DECCARA・DECRARA）も使う。
//! - [`write_rendition`] は、画面の復元に使う属性を書き出す。
//! - [`rendition`]・[`apply`] は、読んだ属性 1 つを、セルの属性（[`Attrs`]）に当てる。

use crate::terminal::screen::{AttrFlags, Attrs, Color, Screen, UnderlineStyle};
use crate::vt::parser::{Params, ParamsIter};
use crate::vt::sequence::single_intermediate;
use terminal_specs::spec::ecma48::{self, write_csi_groups, ControlSequence, CsiKey};
use terminal_specs::spec::kitty;
use terminal_specs::spec::t416::{ColourSpecification, SpecifiedColour};
use terminal_specs::spec::xterm::{self, read_sgr_colour, sgr_colour_parameters, SgrColourError};

/// SGR 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 書かれたままのパラメーター（元の構文に戻すため）。属性は [`Command::attributes`] で読む。
    pub params: &'a Params,
}

impl<'a> Command<'a> {
    /// 属性の並び。
    pub fn attributes(self) -> Attributes<'a> {
        Attributes {
            params: self.params,
            skip: 0,
            rule: ColourRule::Sgr,
        }
    }
}

/// SGR の属性 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attribute {
    /// 0（とパラメーターの無い並び）。既定に戻す。
    Reset,
    /// 1。
    Bold,
    /// 2。
    Faint,
    /// 3。
    Italic,
    /// 4（`4:n` は形つき）と 21（二重）。
    Underline(UnderlineStyle),
    /// 5。
    SlowBlink,
    /// 6。
    RapidBlink,
    /// 7。
    Inverse,
    /// 8。
    Conceal,
    /// 9。
    CrossedOut,
    /// 22。太字でも薄くもない。
    NormalIntensity,
    /// 221（kitty）。太字だけをやめる。
    NotBold,
    /// 222（kitty）。薄くするのだけをやめる。
    NotFaint,
    /// 23。
    NotItalic,
    /// 24。
    NotUnderlined,
    /// 25。
    NotBlinking,
    /// 27。
    NotInverse,
    /// 28。
    Reveal,
    /// 29。
    NotCrossedOut,
    /// 字の色（30〜37・90〜97・38・39）。
    Foreground(Color),
    /// 背景の色（40〜47・100〜107・48・49）。
    Background(Color),
    /// 下線の色（58・59、kitty）。
    UnderlineColour(Color),
}

/// 色の指定（38・48・58）の `;` 形式で、2 つ目のパラメーターが 5・2 以外のときの読み方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ColourRule {
    /// SGR。その 1 つを読み捨てる。
    Sgr,
    /// DECRARA。読み捨てない（次の属性として読む）。
    Decrara,
}

/// SGR のパラメーターの並び。`for` で属性を 1 つずつ読む（確保しない）。
///
/// 並びが空なら [`Attribute::Reset`] を 1 つ返す。定義に無い番号・下線の形と、読めない色（数が足りない・色の種類が定義に
/// 無い）は返さない。38・48・58 は `:` 形式（`38:5:n`・`38:2:色空間:r:g:b`）と `;` 形式（`38;5;n`・`38;2;r;g;b`）と、
/// 途中から `:` で区切ったもの（`38;5:n`）を読む。
///
/// 仕様に無い書き方のうち、kitty が受けるものは、kitty と同じに読む。
///
/// - 色空間の欄が無い `38:2:r:g:b` と、`:` の後で `;` に戻る `38;2;r:g;b` も色として読む。
/// - 255 を超える色の値は、下位 8 ビットを使う。
/// - `4:n` の n が 5 を超えれば、5（破線）として読む。n の後ろの値は読み捨てる。
/// - ほかの番号に付いたサブパラメーターは読み捨てる。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attributes<'a> {
    pub(crate) params: &'a Params,
    /// 先頭から読み飛ばす値の数（DECCARA・DECRARA の範囲の 4 つ）。
    pub(crate) skip: usize,
    pub(crate) rule: ColourRule,
}

impl Attributes<'_> {
    /// 読むパラメーターの数（サブパラメーターは数えない）。
    pub fn param_count(self) -> usize {
        self.params.iter_from(self.skip).count()
    }
}

impl<'a> IntoIterator for Attributes<'a> {
    type Item = Attribute;
    type IntoIter = AttributeIter<'a>;

    fn into_iter(self) -> AttributeIter<'a> {
        let rest = self.params.iter_from(self.skip);
        AttributeIter {
            reset: rest.clone().next().is_none(),
            rest,
            rule: self.rule,
        }
    }
}

/// [`Attributes`] のイテレーター。
#[derive(Clone)]
pub struct AttributeIter<'a> {
    rest: ParamsIter<'a>,
    rule: ColourRule,
    /// 並びが空で、まだ [`Attribute::Reset`] を返していない。
    reset: bool,
}

impl Iterator for AttributeIter<'_> {
    type Item = Attribute;

    fn next(&mut self) -> Option<Attribute> {
        if self.reset {
            self.reset = false;
            return Some(Attribute::Reset);
        }
        loop {
            let p = self.rest.next()?;
            if let Some(a) = self.attribute(p) {
                return Some(a);
            }
        }
    }
}

impl AttributeIter<'_> {
    /// パラメーター `p`（サブパラメーター込み）を属性にする。色の `;` 形式は、続くパラメーターも読む。
    fn attribute(&mut self, p: &[u32]) -> Option<Attribute> {
        let (&n, sub) = p.split_first()?;
        if let Some(sgr) = ecma48::Sgr::from_param(n) {
            use ecma48::Sgr as S;
            return Some(match sgr {
                S::Default => Attribute::Reset,
                S::Bold => Attribute::Bold,
                S::Faint => Attribute::Faint,
                S::Italicized => Attribute::Italic,
                S::SinglyUnderlined => {
                    let style = sub.first().map(|&style| style.min(MAX_UNDERLINE_STYLE));
                    Attribute::Underline(underline_style(
                        kitty::UnderlineStyle::from_subparameters(style.as_slice())?,
                    ))
                }
                S::SlowlyBlinking => Attribute::SlowBlink,
                S::RapidlyBlinking => Attribute::RapidBlink,
                S::NegativeImage => Attribute::Inverse,
                S::Concealed => Attribute::Conceal,
                S::CrossedOut => Attribute::CrossedOut,
                S::DoublyUnderlined => Attribute::Underline(UnderlineStyle::Double),
                S::NormalIntensity => Attribute::NormalIntensity,
                S::NotItalicized => Attribute::NotItalic,
                S::NotUnderlined => Attribute::NotUnderlined,
                S::Steady => Attribute::NotBlinking,
                S::PositiveImage => Attribute::NotInverse,
                S::Revealed => Attribute::Reveal,
                S::NotCrossedOut => Attribute::NotCrossedOut,
                S::Foreground(c) => Attribute::Foreground(Color::Palette(u8::from(c))),
                S::ForegroundT416 => Attribute::Foreground(self.colour(sub)?),
                S::DefaultForeground => Attribute::Foreground(Color::Default),
                S::Background(c) => Attribute::Background(Color::Palette(u8::from(c))),
                S::BackgroundT416 => Attribute::Background(self.colour(sub)?),
                S::DefaultBackground => Attribute::Background(Color::Default),
            });
        }
        if let Some(sgr) = xterm::Sgr::from_param(n) {
            return match sgr {
                xterm::Sgr::BrightForeground(c) => {
                    Some(Attribute::Foreground(Color::Palette(BRIGHT + u8::from(c))))
                }
                xterm::Sgr::BrightBackground(c) => {
                    Some(Attribute::Background(Color::Palette(BRIGHT + u8::from(c))))
                }
            };
        }
        match kitty::Sgr::try_from(n).ok()? {
            kitty::Sgr::UnderlineColour => Some(Attribute::UnderlineColour(self.colour(sub)?)),
            kitty::Sgr::DefaultUnderlineColour => Some(Attribute::UnderlineColour(Color::Default)),
            kitty::Sgr::NotBold => Some(Attribute::NotBold),
            kitty::Sgr::NotFaint => Some(Attribute::NotFaint),
        }
    }

    /// 38・48・58 に続く色の指定を読む。`sub` は、38・48・58 に `:` で続く値。読めなければ `None`（`;` で区切って
    /// 読んだパラメーターは進める）。
    fn colour(&mut self, sub: &[u32]) -> Option<Color> {
        let before = self.rest.clone();
        let colour = match read_sgr_colour(sub, &mut self.rest) {
            Ok(colour) => colour,
            Err(SgrColourError::UnknownSpecification) => {
                if self.rule == ColourRule::Decrara {
                    self.rest = before;
                }
                return None;
            }
            Err(SgrColourError::InvalidValue) => {
                self.rest = before;
                lenient_colour(sub, &mut self.rest)?
            }
        };
        Some(match colour {
            SpecifiedColour::Direct { red, green, blue } => Color::Rgb(red, green, blue),
            SpecifiedColour::Indexed(index) => Color::Palette(index),
        })
    }
}

/// 仕様の書き方では読めない色を、kitty と同じに読む（[`Attributes`]）。`sub` は、38・48・58 に `:` で続く値。`rest` は、
/// 続くパラメーターで、色に使った分だけ進む。
fn lenient_colour(sub: &[u32], rest: &mut ParamsIter<'_>) -> Option<SpecifiedColour> {
    let group = if sub.is_empty() { rest.next()? } else { sub };
    let (&specification, values) = group.split_first()?;
    let specification = ColourSpecification::try_from(specification).ok()?;
    let byte = |value: u32| value as u8;
    let direct = |red, green, blue| SpecifiedColour::Direct {
        red: byte(red),
        green: byte(green),
        blue: byte(blue),
    };
    match (specification, values) {
        // 色の種類の後が `;`
        (ColourSpecification::Direct, []) if sub.is_empty() => {
            let mut values = rest.flatten().copied();
            Some(direct(values.next()?, values.next()?, values.next()?))
        }
        (ColourSpecification::Indexed, []) if sub.is_empty() => {
            let &index = rest.flatten().next()?;
            Some(SpecifiedColour::Indexed(byte(index)))
        }
        (ColourSpecification::Direct, &[red, green, blue] | &[_, red, green, blue, ..]) => {
            Some(direct(red, green, blue))
        }
        (ColourSpecification::Indexed, &[index, ..]) => Some(SpecifiedColour::Indexed(byte(index))),
        (ColourSpecification::Direct, [] | [_] | [_, _]) | (ColourSpecification::Indexed, []) => {
            None
        }
    }
}

/// 下線の形の値のうち、いちばん大きいもの。
const MAX_UNDERLINE_STYLE: u32 = kitty::UnderlineStyle::Dashed as u32;

/// 明るい色（90〜97・100〜107）の、色の表での始まり。
const BRIGHT: u8 = 8;

/// kitty の下線の形を、画面の型にする。
fn underline_style(style: kitty::UnderlineStyle) -> UnderlineStyle {
    match style {
        kitty::UnderlineStyle::None => UnderlineStyle::None,
        kitty::UnderlineStyle::Straight => UnderlineStyle::Single,
        kitty::UnderlineStyle::Double => UnderlineStyle::Double,
        kitty::UnderlineStyle::Curly => UnderlineStyle::Curly,
        kitty::UnderlineStyle::Dotted => UnderlineStyle::Dotted,
        kitty::UnderlineStyle::Dashed => UnderlineStyle::Dashed,
    }
}

/// CSI を SGR にする。SGR でなければ `None`。
///
/// 私用の印も中間バイトも無いものだけを受ける（`CSI > 4 m` の XTMODKEYS などは `None`）。
#[inline]
pub(crate) fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    match ControlSequence::from_key(key)? {
        ControlSequence::Sgr => Some(Command { params }),
        _ => None,
    }
}

// ---- 書き出し（画面の復元） ----

/// SGR。`attributes` を並べた順に書く。
/// 色は `38;5;n`・`48;2;r;g;b` のように `;` で区切り、下線の形は `4:n`（1 本線は `4`）で書く。
pub(crate) fn write_rendition(out: &mut Vec<u8>, attributes: impl IntoIterator<Item = Attribute>) {
    use ecma48::Sgr as S;
    let n = |sgr: S| sgr.param();
    let parameters = attributes.into_iter().flat_map(|a| {
        let (parameter, colour) = match a {
            Attribute::Reset => (n(S::Default), None),
            Attribute::Bold => (n(S::Bold), None),
            Attribute::Faint => (n(S::Faint), None),
            Attribute::Italic => (n(S::Italicized), None),
            Attribute::SlowBlink => (n(S::SlowlyBlinking), None),
            Attribute::RapidBlink => (n(S::RapidlyBlinking), None),
            Attribute::Inverse => (n(S::NegativeImage), None),
            Attribute::Conceal => (n(S::Concealed), None),
            Attribute::CrossedOut => (n(S::CrossedOut), None),
            Attribute::NormalIntensity => (n(S::NormalIntensity), None),
            Attribute::NotBold => (kitty::Sgr::NotBold.into(), None),
            Attribute::NotFaint => (kitty::Sgr::NotFaint.into(), None),
            Attribute::NotItalic => (n(S::NotItalicized), None),
            Attribute::NotUnderlined => (n(S::NotUnderlined), None),
            Attribute::NotBlinking => (n(S::Steady), None),
            Attribute::NotInverse => (n(S::PositiveImage), None),
            Attribute::Reveal => (n(S::Revealed), None),
            Attribute::NotCrossedOut => (n(S::NotCrossedOut), None),
            Attribute::Underline(_) => (n(S::SinglyUnderlined), None),
            Attribute::Foreground(c) => {
                colour_parameter(c, n(S::ForegroundT416), n(S::DefaultForeground))
            }
            Attribute::Background(c) => {
                colour_parameter(c, n(S::BackgroundT416), n(S::DefaultBackground))
            }
            Attribute::UnderlineColour(c) => colour_parameter(
                c,
                kitty::Sgr::UnderlineColour.into(),
                kitty::Sgr::DefaultUnderlineColour.into(),
            ),
        };
        let subparameter = if let Attribute::Underline(style) = a {
            underline_number(style)
        } else {
            None
        };
        let parameter = match subparameter {
            Some(sub) => Parameter::WithSub([parameter.into(), sub.into()]),
            None => Parameter::Single([parameter.into()]),
        };
        let colour = colour.into_iter().flat_map(sgr_colour_parameters);
        std::iter::once(parameter).chain(colour.map(|v| Parameter::Single([v.into()])))
    });
    write_csi_groups(out, ControlSequence::Sgr.key(), parameters);
}

/// 書くパラメーター 1 つ。
enum Parameter {
    /// 値 1 つ。
    Single([u64; 1]),

    /// 値と、`:` に続くサブパラメーター 1 つ。
    WithSub([u64; 2]),
}

impl AsRef<[u64]> for Parameter {
    fn as_ref(&self) -> &[u64] {
        match self {
            Parameter::Single(values) => values,
            Parameter::WithSub(values) => values,
        }
    }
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
    })
}

/// 色の属性の番号（`set` か、既定の色なら `default`）と、続けて書く色。
fn colour_parameter(colour: Color, set: u32, default: u32) -> (u32, Option<SpecifiedColour>) {
    match colour {
        Color::Default => (default, None),
        Color::Palette(index) => (set, Some(SpecifiedColour::Indexed(index))),
        Color::Rgb(red, green, blue) => (set, Some(SpecifiedColour::Direct { red, green, blue })),
    }
}

// ---- 字の属性（ペン）に当てる ----

/// SGR。画面のペンだけを書く。
pub(crate) fn rendition(screen: &mut Screen, command: Command<'_>) {
    let mut pen = screen.pen;
    for a in command.attributes() {
        apply(&mut pen, a);
    }
    screen.pen = pen;
}

/// 属性 1 つを `pen` に当てる。DECCARA はセルごとに呼ぶので、呼ぶ所に展開させる。
#[inline]
pub(crate) fn apply(pen: &mut Attrs, a: Attribute) {
    match a {
        Attribute::Reset => pen.reset_rendition(),
        Attribute::Bold => pen.flags.insert(AttrFlags::BOLD),
        Attribute::Faint => pen.flags.insert(AttrFlags::DIM),
        Attribute::Italic => pen.flags.insert(AttrFlags::ITALIC),
        Attribute::Underline(s) => pen.underline.style = s,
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
        Attribute::Foreground(c) => pen.fg = c,
        Attribute::Background(c) => pen.bg = c,
        Attribute::UnderlineColour(c) => pen.underline.color = c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::read_csi;
    use crate::vt::sequence::bytes;

    /// 読んだ属性の並びと引数。SGR でなければ `None`。
    type Read = Option<(Vec<Attribute>, Vec<Vec<u32>>)>;

    fn read(bytes: &[u8]) -> Vec<Read> {
        read_csi(bytes, |p, i, m, a| {
            from_csi(p, i, m, a)
                .map(|c| (c.attributes().into_iter().collect(), c.params.to_groups()))
        })
    }

    #[test]
    fn rendition_attributes() {
        use Attribute as A;
        let check = |groups: &[&[u32]], expected: &[Attribute]| {
            let params = Params::from_groups(groups);
            let cmd = from_csi(&params, b"", None, b'm').unwrap();
            assert_eq!(cmd.attributes().into_iter().collect::<Vec<_>>(), expected);
            assert_eq!(cmd.params, &params);
        };
        check(&[], &[A::Reset]);
        check(&[&[0], &[1]], &[A::Reset, A::Bold]);
        // 38 の直後の未知の色形式を飛ばして、後続の属性を読み続ける。
        check(
            &[&[38], &[9], &[1], &[4, 7], &[21], &[4, 0], &[4]],
            &[
                A::Bold,
                // 5 を超える下線の種類は 5
                A::Underline(UnderlineStyle::Dashed),
                A::Underline(UnderlineStyle::Double),
                A::Underline(UnderlineStyle::None),
                A::Underline(UnderlineStyle::Single),
            ],
        );
        check(
            &[
                &[38, 2, 0, 1, 2, 3],
                &[48],
                &[5],
                &[300],
                &[58],
                &[5],
                &[9],
                &[3],
            ],
            &[
                A::Foreground(Color::Rgb(1, 2, 3)),
                // 300 の下位 8 ビット
                A::Background(Color::Palette(44)),
                A::UnderlineColour(Color::Palette(9)),
                A::Italic,
            ],
        );
        check(
            &[&[91], &[107], &[59], &[39], &[49], &[221], &[222], &[99]],
            &[
                A::Foreground(Color::Palette(9)),
                A::Background(Color::Palette(15)),
                A::UnderlineColour(Color::Default),
                A::Foreground(Color::Default),
                A::Background(Color::Default),
                A::NotBold,
                A::NotFaint,
            ],
        );
        check(
            &[&[38, 2, 0, 4, 5, 6], &[48, 5, 7], &[38], &[2], &[1], &[2]],
            &[
                A::Foreground(Color::Rgb(4, 5, 6)),
                A::Background(Color::Palette(7)),
            ],
        );
    }

    /// `;` で始めた色の指定は、途中から `:` で区切れる。仕様に無い混ぜ方と、範囲の外の値は、kitty と同じに読む。
    #[test]
    fn colour_separators_and_values() {
        use Attribute as A;
        let attributes = |bytes: &[u8]| read(bytes).remove(0).expect("SGR").0;
        let rgb = A::Foreground(Color::Rgb(1, 2, 3));
        for (input, expected) in [
            (
                &b"\x1b[38;5:200;1m"[..],
                &[A::Foreground(Color::Palette(200)), A::Bold][..],
            ),
            (b"\x1b[38;2:0:1:2:3;1m", &[rgb, A::Bold]),
            (b"\x1b[38;2;1:2:3;1m", &[rgb, A::Bold]),
            // 仕様に無い書き方
            (b"\x1b[38;2;1:2;3;1m", &[rgb, A::Bold]),
            (b"\x1b[38:2:1:2:3;1m", &[rgb, A::Bold]),
            (b"\x1b[38;2:1:2:3;1m", &[rgb, A::Bold]),
            (b"\x1b[38:2:0:257:2:259;1m", &[rgb, A::Bold]),
            (b"\x1b[38;2;257;2;259;1m", &[rgb, A::Bold]),
            (
                b"\x1b[38:5:300;1m",
                &[A::Foreground(Color::Palette(44)), A::Bold],
            ),
            // 値が足りない
            (b"\x1b[38:2:1:2;1m", &[A::Bold]),
            (b"\x1b[38;2:1:2;1m", &[A::Bold]),
            (b"\x1b[38:2;3;1m", &[A::Italic, A::Bold]),
            (b"\x1b[38:5;1m", &[A::Bold]),
            (b"\x1b[38;2;1:2m", &[]),
        ] {
            assert_eq!(attributes(input), expected, "{input:?}");
        }
    }

    /// 使わないサブパラメーターは読み捨てる。決まっていない下線の形は、5（破線）として読む。
    #[test]
    fn undefined_subparameters() {
        use Attribute as A;
        assert_eq!(
            read(b"\x1b[1:2;91:1;4:6;4:3:1;3m")[0]
                .as_ref()
                .expect("SGR")
                .0,
            [
                A::Bold,
                A::Foreground(Color::Palette(9)),
                A::Underline(UnderlineStyle::Dashed),
                A::Underline(UnderlineStyle::Curly),
                A::Italic
            ]
        );
    }

    /// RGB の途中の空欄を含むコロン区切りを一つの色として読み、セミコロンの後の斜体は別の属性として渡す。
    #[test]
    fn colour_subparameters_and_following_attributes() {
        assert_eq!(
            read(b"\x1b[38:2::1:2:3;3m"),
            [Some((
                vec![
                    Attribute::Foreground(Color::Rgb(1, 2, 3)),
                    Attribute::Italic
                ],
                vec![vec![38, 2, 0, 1, 2, 3], vec![3]]
            ))]
        );
    }

    /// m で終わっても、印や中間バイトの付いた拡張命令を通常の文字装飾として扱わない。
    #[test]
    fn rendition_with_marker_or_intermediate_stays_raw() {
        assert_eq!(read(b"\x1b[>4m\x1b[1$m\x1b[1!$m"), [None, None, None]);
    }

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
            Attribute::Foreground(Color::Palette(1)),
            Attribute::Background(Color::Rgb(1, 2, 3)),
            Attribute::UnderlineColour(Color::Palette(200)),
        ];
        // パーサーが読むパラメーターの数には上限があるので、2 つに分けて確かめる。
        let b = bytes(|o| write_rendition(o, attrs));
        assert_eq!(
            b,
            b"\x1b[0;1;2;3;5;7;8;9;4;4:2;4:3;4:4;4:5;38;5;1;48;2;1;2;3;58;5;200m"
        );
        let [Some((got, _))] = <[_; 1]>::try_from(read(&b)).unwrap() else {
            panic!("想定外の命令: {b:?}")
        };
        assert_eq!(got, attrs);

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
            Attribute::UnderlineColour(Color::Rgb(9, 8, 7)),
            Attribute::Foreground(Color::Default),
            Attribute::Background(Color::Default),
            Attribute::UnderlineColour(Color::Default),
        ];
        let b = bytes(|o| write_rendition(o, rest));
        assert_eq!(
            b,
            b"\x1b[6;22;221;222;23;24;25;27;28;29;4:0;58;2;9;8;7;39;49;59m"
        );
        let [Some((got, _))] = <[_; 1]>::try_from(read(&b)).unwrap() else {
            panic!("想定外の命令: {b:?}")
        };
        assert_eq!(got, rest);
    }
}
