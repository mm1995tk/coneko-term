//! 色の OSC を設定・問い合わせ・リセットの要求に分ける。

use super::{parse_spec, ColourTarget, Command, DynamicColour, Function, Rgb, Target};
use terminal_specs::spec::kitty::colour::{
    ColourKey, NamedColourKey, KEY_SEPARATOR, KEY_VALUE_SEPARATOR, QUERY,
    TRANSPARENT_BACKGROUND_COUNT, TRANSPARENT_BACKGROUND_PREFIX,
};
use terminal_specs::spec::xterm;

impl<'a> Command<'a> {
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
    /// 動的な色にする（OSC 21 の空の値）。動的にできない色かどうかは、端末の状態の色（`crate::terminal::colors`）が決める。
    Dynamic {
        /// 動的にする色。
        target: Target,
    },
    /// OSC 21 の知らないキー。返答は [`super::reply::ControlAnswer::Unknown`]。
    Unknown {
        /// 書かれたままのキー。
        key: &'a [u8],
    },
}

/// 色の問い合わせ。返答の形が xterm と kitty で違う。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query<'a> {
    /// xterm（OSC 4・10〜12）。問い合わせ 1 つに返答 1 つ（[`super::Reply::Xterm`]）。
    Xterm(ColourTarget),
    /// kitty（OSC 21）。返答は 1 つの OSC 21 にまとめる（[`super::reply::ControlAnswer::Colour`]）。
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
    Dynamic(Items<'a>, Option<DynamicColour>),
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
                    return Some(Request::Query(Query::Xterm(ColourTarget::Palette(i))));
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
                // 続く指定は次の色に当たる。カーソルの次の色（OSC 13 から）は扱わない
                *next = match d {
                    DynamicColour::Foreground => Some(DynamicColour::Background),
                    DynamicColour::Background => Some(DynamicColour::Cursor),
                    DynamicColour::Cursor => None,
                };
                if spec == [xterm::QUERY] {
                    return Some(Request::Query(Query::Xterm(ColourTarget::Dynamic(d))));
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

/// OSC 21 のキーを読む。規格の定義（[`ColourKey::try_from`]）に無いものでも、
/// `transparent_background_color+N` は今までどおり受ける。
fn control_target(key: &[u8]) -> Option<Target> {
    match ColourKey::try_from(key) {
        Ok(ColourKey::Named(named)) => match named {
            NamedColourKey::Foreground => Some(Target::Foreground),
            NamedColourKey::Background => Some(Target::Background),
            NamedColourKey::SelectionBackground => Some(Target::SelectionBackground),
            NamedColourKey::SelectionForeground => Some(Target::SelectionForeground),
            NamedColourKey::Cursor => Some(Target::Cursor),
            NamedColourKey::CursorText => Some(Target::CursorText),
            NamedColourKey::VisualBell => Some(Target::VisualBell),
        },
        Ok(ColourKey::Palette(i)) => Some(Target::Palette(i)),
        Ok(ColourKey::TransparentBackground(n)) => Some(Target::TransparentBackground(n)),
        Err(key) => {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::external::color::from_osc;
    use crate::vt::osc::Terminator;

    /// OSC の中身（BEL で終わったもの）を読んだ要求の並び。
    fn requests(data: &[u8]) -> Vec<Request<'_>> {
        from_osc(data, Terminator::Bel)
            .expect("色の OSC")
            .requests()
            .collect()
    }

    fn set(target: Target, colour: Rgb) -> Request<'static> {
        Request::Set { target, colour }
    }

    fn xterm_query(target: ColourTarget) -> Request<'static> {
        Request::Query(Query::Xterm(target))
    }

    fn reset(target: Target) -> Request<'static> {
        Request::Reset { target }
    }

    #[test]
    fn requests_for_each_input() {
        let empty: Vec<Request<'_>> = vec![];
        // `;` の無いもの・項目の無いもの
        for data in [
            &b"4"[..],
            b"10",
            b"11",
            b"12",
            b"21",
            b"4;",
            b"10;",
            b"21;",
            b"21;;;",
        ] {
            assert_eq!(requests(data), empty, "{data:?}");
        }
        // 104 は、番号が無ければ 256 色すべて
        assert_eq!(requests(b"104"), vec![Request::ResetPalette]);
        assert_eq!(requests(b"104;"), vec![Request::ResetPalette]);
        assert_eq!(requests(b"104;;"), empty);
        assert_eq!(requests(b"104;x"), empty);
        assert_eq!(requests(b"104;256"), empty);
        assert_eq!(
            requests(b"104;1;+2;x;255"),
            vec![
                reset(Target::Palette(1)),
                reset(Target::Palette(2)),
                reset(Target::Palette(255)),
            ]
        );
        // 110〜112 は、後ろに何があっても戻す
        for data in [&b"110"[..], b"110;", b"110;x"] {
            assert_eq!(requests(data), vec![reset(Target::Foreground)], "{data:?}");
        }
        assert_eq!(requests(b"111"), vec![reset(Target::Background)]);
        assert_eq!(requests(b"112;1;2"), vec![reset(Target::Cursor)]);
    }

    #[test]
    fn osc_4_reads_pairs() {
        assert_eq!(
            requests(b"4;1;?;2;red"),
            vec![
                xterm_query(ColourTarget::Palette(1)),
                set(Target::Palette(2), [255, 0, 0]),
            ]
        );
        // 読めない番号は組ごと飛ばし、読めない色は読み捨て、最後の余りは読み捨てる
        assert_eq!(
            requests(b"4;x;?;256;?;3;nonsense;+4;?;5"),
            vec![xterm_query(ColourTarget::Palette(4))]
        );
        assert_eq!(
            requests(b"4;007;?"),
            vec![xterm_query(ColourTarget::Palette(7))]
        );
        assert_eq!(requests(b"4;++1;?;-1;?;+;?"), vec![]);
    }

    #[test]
    fn osc_10_to_12_continue_to_the_next_colour() {
        assert_eq!(
            requests(b"10;?;red;?;?"),
            vec![
                xterm_query(ColourTarget::Dynamic(DynamicColour::Foreground)),
                set(Target::Background, [255, 0, 0]),
                xterm_query(ColourTarget::Dynamic(DynamicColour::Cursor)),
            ]
        );
        assert_eq!(
            requests(b"11;nonsense;?;?"),
            vec![xterm_query(ColourTarget::Dynamic(DynamicColour::Cursor))]
        );
        assert_eq!(
            requests(b"12;?;?"),
            vec![xterm_query(ColourTarget::Dynamic(DynamicColour::Cursor))]
        );
    }

    #[test]
    fn osc_21_reads_keys_and_values() {
        assert_eq!(
        requests(b"21;foreground=?;cursor;background=;007=#102030;selection_background=nonsense;xyz=1;;visual_bell"),
        vec![
            Request::Query(Query::Control {
                target: Target::Foreground,
                key: b"foreground",
            }),
            reset(Target::Cursor),
            Request::Dynamic {
                target: Target::Background,
            },
            set(Target::Palette(7), [0x10, 0x20, 0x30]),
            Request::Unknown { key: b"xyz" },
            reset(Target::VisualBell),
        ]
    );
        // 値は最初の `=` の後ろ全部
        assert_eq!(requests(b"21;cursor_text=a=b"), vec![]);
    }

    #[test]
    fn osc_21_resets_known_keys() {
        for (key, target) in [
            (&b"foreground"[..], Target::Foreground),
            (b"background", Target::Background),
            (b"selection_background", Target::SelectionBackground),
            (b"selection_foreground", Target::SelectionForeground),
            (b"cursor", Target::Cursor),
            (b"cursor_text", Target::CursorText),
            (b"visual_bell", Target::VisualBell),
            (b"0", Target::Palette(0)),
            (b"255", Target::Palette(255)),
            (
                b"transparent_background_color1",
                Target::TransparentBackground(1),
            ),
            (
                b"transparent_background_color07",
                Target::TransparentBackground(7),
            ),
            (
                b"transparent_background_color+3",
                Target::TransparentBackground(3),
            ),
        ] {
            let input = [b"21;".as_slice(), key].concat();
            assert_eq!(requests(&input), [reset(target)], "{key:?}");
        }
    }

    #[test]
    fn osc_21_preserves_unknown_query_keys() {
        for key in [
            &b"Foreground"[..],
            b"256",
            b"+1",
            b"-1",
            b"",
            b"transparent_background_color0",
            b"transparent_background_color8",
            b"transparent_background_color+0",
            b"transparent_background_color++1",
            b"transparent_background_color",
            b"\xff",
        ] {
            // 空の項目は読み飛ばすので、空のキーも問い合わせとして送る。
            let input = [b"21;".as_slice(), key, b"=?"].concat();
            assert_eq!(requests(&input), [Request::Unknown { key }], "{key:?}");
        }
    }
}
