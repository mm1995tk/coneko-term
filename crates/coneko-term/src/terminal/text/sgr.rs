//! SGR（`CSI Ps… m`、字の属性）: 読み取り、書き出し、字の属性（ペン）への当て方。
//!
//! 値の定義は `terminal-control-functions` の `ecma48::Sgr`・`xterm::Sgr`・`kitty::Sgr`・
//! `kitty::UnderlineStyle`・`t416::ColourSpecification` を使う。
//!
//! - [`from_csi`] は CSI を SGR の命令にし、[`Attributes`] がパラメーターの並びを属性に読む。[`Attributes`] は
//!   矩形の範囲の属性（DECCARA・DECRARA、[`super::super::screen_ops::rect`]）も使う。
//! - [`write_rendition`] は、画面の復元に使う属性を書き出す。
//! - [`rendition`]・[`apply`] は、読んだ属性 1 つを、セルの属性（[`Attrs`]）に当てる。

use crate::screen::cell::{self, AttrFlags, Attrs, Color};
use crate::screen::Screen;
use crate::vt::parser::{Params, ParamsIter};
use crate::vt::sequence::{single_intermediate, write_decimal};
use terminal_control_functions::ecma48::sequence_byte::{SEPARATOR, SUB_SEPARATOR};
use terminal_control_functions::ecma48::{self, ControlSequence, CsiKey, C0, C1};
use terminal_control_functions::kitty;
use terminal_control_functions::t416::ColourSpecification;
use terminal_control_functions::xterm;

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
    Foreground(Colour),
    /// 背景の色（40〜47・100〜107・48・49）。
    Background(Colour),
    /// 下線の色（58・59、kitty）。
    UnderlineColour(Colour),
}

/// 色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colour {
    /// 既定の色（39・49・59）。
    Default,
    /// 色の表の番号。30〜37・40〜47 は 0〜7、90〜97・100〜107 は 8〜15。
    Indexed(u8),
    /// RGB。
    Rgb(u8, u8, u8),
}

/// 下線の形（`4:n` の n）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnderlineStyle {
    /// 0。下線なし。
    None,
    /// 1（と `4` だけのとき）。
    Single,
    /// 2（と SGR 21）。
    Double,
    /// 3。波線。
    Curly,
    /// 4。点線。
    Dotted,
    /// 5。破線。
    Dashed,
    /// 定義に無い値。そのままの数を持つ（何で描くかは端末本体が決める）。
    Other(u32),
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
/// 並びが空なら [`Attribute::Reset`] を 1 つ返す。定義に無い番号と、読めない色（範囲の外・数が足りない・
/// 色の種類が定義に無い）は返さない。38・48・58 は `:` 形式（`38:5:n`・`38:2:r:g:b`・`38:2:色空間:r:g:b`）と
/// `;` 形式（`38;5;n`・`38;2;r;g;b`）を読む。番号は各パラメーターの最初の値で、サブパラメーターは
/// 4・38・48・58 だけが使う。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attributes<'a> {
    pub(crate) params: &'a Params,
    /// 先頭から読み飛ばすパラメーターの数（DECCARA・DECRARA の範囲の 4 つ）。
    pub(crate) skip: usize,
    pub(crate) rule: ColourRule,
}

impl Attributes<'_> {
    /// 読むパラメーターの数（サブパラメーターは数えない）。
    pub fn param_count(self) -> usize {
        self.params.len().saturating_sub(self.skip)
    }
}

impl<'a> IntoIterator for Attributes<'a> {
    type Item = Attribute;
    type IntoIter = AttributeIter<'a>;

    fn into_iter(self) -> AttributeIter<'a> {
        let mut rest = self.params.iter();
        for _ in 0..self.skip {
            rest.next();
        }
        AttributeIter {
            rest,
            rule: self.rule,
            reset: self.param_count() == 0,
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
        let n = p[0];
        if let Some(sgr) = ecma48::Sgr::from_param(n) {
            use ecma48::Sgr as S;
            return Some(match sgr {
                S::Default => Attribute::Reset,
                S::Bold => Attribute::Bold,
                S::Faint => Attribute::Faint,
                S::Italicized => Attribute::Italic,
                S::SinglyUnderlined => {
                    Attribute::Underline(read_underline_style(p.get(1).copied()))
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
                S::Foreground(c) => Attribute::Foreground(Colour::Indexed(u8::from(c))),
                S::ForegroundT416 => Attribute::Foreground(self.colour(p)?),
                S::DefaultForeground => Attribute::Foreground(Colour::Default),
                S::Background(c) => Attribute::Background(Colour::Indexed(u8::from(c))),
                S::BackgroundT416 => Attribute::Background(self.colour(p)?),
                S::DefaultBackground => Attribute::Background(Colour::Default),
            });
        }
        if let Some(sgr) = xterm::Sgr::from_param(n) {
            return match sgr {
                xterm::Sgr::BrightForeground(c) => {
                    Some(Attribute::Foreground(Colour::Indexed(BRIGHT + u8::from(c))))
                }
                xterm::Sgr::BrightBackground(c) => {
                    Some(Attribute::Background(Colour::Indexed(BRIGHT + u8::from(c))))
                }
            };
        }
        match kitty::Sgr::try_from(n).ok()? {
            kitty::Sgr::UnderlineColour => Some(Attribute::UnderlineColour(self.colour(p)?)),
            kitty::Sgr::DefaultUnderlineColour => Some(Attribute::UnderlineColour(Colour::Default)),
            kitty::Sgr::NotBold => Some(Attribute::NotBold),
            kitty::Sgr::NotFaint => Some(Attribute::NotFaint),
        }
    }

    /// 38・48・58 に続く色の指定を読む。読めなければ `None`（`;` 形式で読んだパラメーターは進める）。
    fn colour(&mut self, p: &[u32]) -> Option<Colour> {
        if p.len() > 1 {
            // `:` 形式。続くパラメーターは読まない
            let sub = &p[1..];
            return match ColourSpecification::try_from(sub[0]) {
                Ok(ColourSpecification::Indexed) => sub.get(1).copied().and_then(indexed),
                Ok(ColourSpecification::Direct) if sub.len() == 4 => rgb(sub[1], sub[2], sub[3]),
                Ok(ColourSpecification::Direct) if sub.len() >= 5 => rgb(sub[2], sub[3], sub[4]),
                Ok(ColourSpecification::Direct) | Err(_) => None,
            };
        }
        // `;` 形式。続くパラメーターの最初の値を読む
        let mut look = self.rest.clone();
        let mut next = || look.next().map(|q| q[0]);
        let space = next()?;
        let (colour, used) = match ColourSpecification::try_from(space) {
            Ok(ColourSpecification::Indexed) => (next().and_then(indexed), 2),
            Ok(ColourSpecification::Direct) => {
                let colour = match (next(), next(), next()) {
                    (Some(r), Some(g), Some(b)) => rgb(r, g, b),
                    _ => None,
                };
                (colour, 4)
            }
            Err(_) => match self.rule {
                ColourRule::Sgr => (None, 1),
                ColourRule::Decrara => (None, 0),
            },
        };
        for _ in 0..used {
            self.rest.next();
        }
        colour
    }
}

/// 明るい色（90〜97・100〜107）の、色の表での始まり。
const BRIGHT: u8 = 8;

fn indexed(v: u32) -> Option<Colour> {
    u8::try_from(v).ok().map(Colour::Indexed)
}

fn rgb(r: u32, g: u32, b: u32) -> Option<Colour> {
    Some(Colour::Rgb(
        u8::try_from(r).ok()?,
        u8::try_from(g).ok()?,
        u8::try_from(b).ok()?,
    ))
}

/// `4` に続くサブパラメーターの値を、下線の形にする。無ければ 1 本線。
fn read_underline_style(sub: Option<u32>) -> UnderlineStyle {
    let Some(v) = sub else {
        return UnderlineStyle::Single;
    };
    match kitty::UnderlineStyle::try_from(v) {
        Ok(kitty::UnderlineStyle::None) => UnderlineStyle::None,
        Ok(kitty::UnderlineStyle::Straight) => UnderlineStyle::Single,
        Ok(kitty::UnderlineStyle::Double) => UnderlineStyle::Double,
        Ok(kitty::UnderlineStyle::Curly) => UnderlineStyle::Curly,
        Ok(kitty::UnderlineStyle::Dotted) => UnderlineStyle::Dotted,
        Ok(kitty::UnderlineStyle::Dashed) => UnderlineStyle::Dashed,
        Err(v) => UnderlineStyle::Other(v),
    }
}

/// CSI を SGR にする。SGR でなければ `None`。
///
/// 私用の印も中間バイトも無いものだけを受ける（`CSI > 4 m` の XTMODKEYS などは `None`）。
#[inline]
pub(in crate::terminal) fn from_csi<'a>(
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

impl Command<'_> {
    /// SGR のキー（印・中間バイト・終端バイト）。
    pub const fn key(self) -> CsiKey {
        ControlSequence::Sgr.key()
    }
}

// ---- 書き出し（画面の復元） ----

/// SGR。`attributes` を並べた順に書く。
/// 色は `38;5;n`・`48;2;r;g;b` のように `;` で区切り、下線の形は `4:n`（1 本線は `4`）で書く。
pub(in crate::terminal) fn write_rendition(
    out: &mut Vec<u8>,
    attributes: impl IntoIterator<Item = Attribute>,
) {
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

// ---- 字の属性（ペン）に当てる ----

/// SGR。画面のペンだけを書く。
pub(in crate::terminal) fn rendition(screen: &mut Screen, command: Command<'_>) {
    let mut pen = screen.pen;
    for a in command.attributes() {
        apply(&mut pen, a);
    }
    screen.pen = pen;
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
pub(in crate::terminal) fn underline_style(s: UnderlineStyle) -> cell::UnderlineStyle {
    use UnderlineStyle as U;
    match s {
        U::None => cell::UnderlineStyle::None,
        U::Single | U::Other(_) => cell::UnderlineStyle::Single,
        U::Double => cell::UnderlineStyle::Double,
        U::Curly => cell::UnderlineStyle::Curly,
        U::Dotted => cell::UnderlineStyle::Dotted,
        U::Dashed => cell::UnderlineStyle::Dashed,
    }
}

/// 属性 1 つを `pen` に当てる。DECCARA はセルごとに呼ぶので、呼ぶ所に展開させる。
#[inline]
pub(in crate::terminal) fn apply(pen: &mut Attrs, a: Attribute) {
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
        Attribute::NotUnderlined => pen.underline.style = cell::UnderlineStyle::None,
        Attribute::NotBlinking => pen.flags.remove(AttrFlags::BLINK),
        Attribute::NotInverse => pen.flags.remove(AttrFlags::INVERSE),
        Attribute::Reveal => pen.flags.remove(AttrFlags::INVISIBLE),
        Attribute::NotCrossedOut => pen.flags.remove(AttrFlags::STRIKETHROUGH),
        Attribute::Foreground(c) => pen.fg = color(c),
        Attribute::Background(c) => pen.bg = color(c),
        Attribute::UnderlineColour(c) => pen.underline.color = color(c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::decode;
    use crate::terminal::decode::testing::{bytes, check_one, decode_all_splits, ps, raw_csi, Ev};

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
                A::Underline(UnderlineStyle::Other(7)),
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
                A::Foreground(Colour::Rgb(1, 2, 3)),
                A::UnderlineColour(Colour::Indexed(9)),
                A::Italic,
            ],
        );
        check(
            &[&[91], &[107], &[59], &[39], &[49], &[221], &[222], &[99]],
            &[
                A::Foreground(Colour::Indexed(9)),
                A::Background(Colour::Indexed(15)),
                A::UnderlineColour(Colour::Default),
                A::Foreground(Colour::Default),
                A::Background(Colour::Default),
                A::NotBold,
                A::NotFaint,
            ],
        );
        check(
            &[&[38, 2, 4, 5, 6], &[48, 5, 7], &[38], &[2], &[1], &[2]],
            &[
                A::Foreground(Colour::Rgb(4, 5, 6)),
                A::Background(Colour::Indexed(7)),
            ],
        );
    }

    /// RGB の途中の空欄を含むコロン区切りを一つの色として読み、セミコロンの後の斜体は別の属性として渡す。
    #[test]
    fn colour_subparameters_and_following_attributes() {
        assert_eq!(
            decode_all_splits(b"\x1b[38:2::1:2:3;3m"),
            vec![Ev::Rendition {
                attributes: vec![
                    Attribute::Foreground(Colour::Rgb(1, 2, 3)),
                    Attribute::Italic
                ],
                params: ps(&[&[38, 2, 0, 1, 2, 3], &[3]])
            }]
        );
    }

    /// m で終わっても、印や中間バイトの付いた拡張命令を通常の文字装飾として扱わない。
    #[test]
    fn rendition_with_marker_or_intermediate_stays_raw() {
        assert_eq!(
            decode_all_splits(b"\x1b[>4m\x1b[1$m\x1b[1!$m"),
            vec![
                raw_csi(&[&[4]], b"", Some(b'>'), b'm'),
                raw_csi(&[&[1]], b"$", None, b'm'),
                raw_csi(&[&[1]], b"!$", None, b'm'),
            ]
        );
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
            Attribute::Foreground(Colour::Indexed(1)),
            Attribute::Background(Colour::Rgb(1, 2, 3)),
            Attribute::UnderlineColour(Colour::Indexed(200)),
        ];
        // パーサーが読むパラメーターの数には上限があるので、2 つに分けて確かめる。
        let b = bytes(|o| write_rendition(o, attrs));
        assert_eq!(
            b,
            b"\x1b[0;1;2;3;5;7;8;9;4;4:2;4:3;4:4;4:5;38;5;1;48;2;1;2;3;58;5;200m"
        );
        check_one(&b, |cmd| {
            let decode::Command::Rendition(r) = cmd else {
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
        let b = bytes(|o| write_rendition(o, rest));
        assert_eq!(
            b,
            b"\x1b[6;22;221;222;23;24;25;27;28;29;4:0;4:9;58;2;9;8;7;39;49;59m"
        );
        check_one(&b, |cmd| {
            let decode::Command::Rendition(r) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
            assert_eq!(r.attributes().into_iter().collect::<Vec<_>>(), rest);
        });
    }
}
