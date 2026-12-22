//! SGR（`CSI Ps… m`）と、SGR のパラメーターの並びを属性に読む [`Attributes`]、属性を書き出す [`write_rendition`]。
//!
//! 値の定義は `terminal-control-functions` の `ecma48::Sgr`・`xterm::Sgr`・`kitty::Sgr`・
//! `kitty::UnderlineStyle`・`t416::ColourSpecification` を使う。読んだ属性をどのセルにどう当てるかは
//! 端末本体が決める。[`Attributes`] は DECCARA・DECRARA（[`crate::codec::command::text::rect`]）も使う。

mod encode;

pub use encode::write_rendition;

use crate::vt::parser::{Params, ParamsIter};
use crate::vt::sequence::single_intermediate;
use terminal_control_functions::ecma48::{self, ControlSequence, CsiKey};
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
                S::SinglyUnderlined => Attribute::Underline(underline_style(p.get(1).copied())),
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
fn underline_style(sub: Option<u32>) -> UnderlineStyle {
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
pub fn from_csi<'a>(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::decode::testing::{decode_all_splits, ps, raw_csi, Ev};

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
}
