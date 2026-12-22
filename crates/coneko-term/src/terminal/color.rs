//! 色の命令の読み書きと色の状態: 色の設定・問い合わせ・既定に戻す命令（xterm の OSC 4・10〜12・104・110〜112、
//! kitty の OSC 21）の型と読み取り（[`from_osc`]）、色を決める命令の書き出し（[`write_colour`]、画面の復元に使う）。
//!
//! 番号とキーの値の定義は `terminal-control-functions` の `xterm` と `kitty::colour` のものを使う。
//! セルに付く色（パレットの番号や RGB）は [`crate::screen`] の字の属性が持つ。ここは、その番号や
//! 既定の色が実際にどの色になるかの表と、その変更・リセット・積み重ねを持つ。
//!
//! - [`color_control`] は、色の表（[`Colors`](color_control::Colors)）と色の状態（テーマ・積み重ね・変わった印）、OSC の命令の実行。
//! - [`request`] は、OSC の中身を設定・問い合わせ・リセットの要求（[`Request`]）に分ける。
//! - [`reply`] は、問い合わせへの返答（[`write_query_reply`]・[`ControlReply`]）を書き出す。
//! - [`spec`] は、色の値の書き方（`rgb:`・`#`・`rgbi:`・名前と、`@` の不透明度）を読む（[`parse_spec`]）。
//! - [`stack`] は、色の積み重ね（`CSI # P`・`CSI # Q`・`CSI # R`、OSC 30001・30101）の読み書きと実行。
//! - [`theme`] は、呼ぶ側が与える既定の色（[`Theme`](theme::Theme)）。

pub(super) mod color_control;
mod reply;
mod request;
mod spec;
pub(super) mod stack;
pub(super) mod theme;

pub use reply::{write_query_reply, ControlReply};
pub use request::{Query, Request};
pub use spec::parse_spec;

use crate::support::vt::osc::Terminator;
use crate::support::vt::sequence::write_decimal;
use terminal_control_functions::ecma48::sequence_byte::SEPARATOR;
use terminal_control_functions::kitty::OperatingSystemCommand as KittyOsc;
use terminal_control_functions::xterm::OperatingSystemCommand as XtermOsc;
use theme::Rgb;

/// 色の OSC の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// OSC 4。色の番号の色を決める・問い合わせる。
    Palette,
    /// OSC 10・11・12。前景・背景・カーソルの色を決める・問い合わせる。値は最初の色。
    Dynamic(Dynamic),
    /// OSC 104。色の番号の色を既定に戻す。
    ResetPalette,
    /// OSC 110・111・112。前景・背景・カーソルの色を既定に戻す。
    ResetDynamic(Dynamic),
    /// OSC 21（kitty の color control）。
    Control,
}

/// xterm の OSC 10〜12 で決める色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dynamic {
    /// 前景（OSC 10）。
    Foreground,
    /// 背景（OSC 11）。
    Background,
    /// カーソル（OSC 12）。
    Cursor,
}

impl Dynamic {
    /// 色を決める OSC の番号（10・11・12）。
    pub(crate) fn number(self) -> u32 {
        match self {
            Dynamic::Foreground => u32::from(XtermOsc::ChangeForegroundColour),
            Dynamic::Background => u32::from(XtermOsc::ChangeBackgroundColour),
            Dynamic::Cursor => u32::from(XtermOsc::ChangeCursorColour),
        }
    }

    /// OSC 10〜12 で、続く指定が当たる次の色。カーソルの次は無い（13 以降は扱わない）。
    fn next(self) -> Option<Dynamic> {
        match self {
            Dynamic::Foreground => Some(Dynamic::Background),
            Dynamic::Background => Some(Dynamic::Cursor),
            Dynamic::Cursor => None,
        }
    }
}

/// xterm の問い合わせの返答の形がある色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XtermTarget {
    /// 色の番号。返答は `4;番号;色`。
    Palette(u8),
    /// 前景・背景・カーソル。返答は `10;色`・`11;色`・`12;色`。
    Dynamic(Dynamic),
}

/// 書き換える・読む色。
///
/// 端末本体が網羅して `match` できるよう、`#[non_exhaustive]` を付けない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// 色の番号（0〜255）。
    Palette(u8),
    /// 前景。
    Foreground,
    /// 背景。
    Background,
    /// カーソル。
    Cursor,
    /// カーソルの下の字（kitty の `cursor_text`）。
    CursorText,
    /// 選んだ範囲の背景（kitty の `selection_background`）。
    SelectionBackground,
    /// 選んだ範囲の前景（kitty の `selection_foreground`）。
    SelectionForeground,
    /// 目で見るベル（kitty の `visual_bell`）。
    VisualBell,
    /// 透明にする背景の色（kitty の `transparent_background_color1`〜`7`）。値は規格の番号のまま 1〜7。
    TransparentBackground(u8),
}

impl From<Dynamic> for Target {
    fn from(d: Dynamic) -> Target {
        match d {
            Dynamic::Foreground => Target::Foreground,
            Dynamic::Background => Target::Background,
            Dynamic::Cursor => Target::Cursor,
        }
    }
}

impl From<XtermTarget> for Target {
    fn from(t: XtermTarget) -> Target {
        match t {
            XtermTarget::Palette(i) => Target::Palette(i),
            XtermTarget::Dynamic(d) => d.into(),
        }
    }
}

/// 色の OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    function: Function,
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// OSC の種類。
    #[cfg(test)]
    pub fn function(self) -> Function {
        self.function
    }

    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        match self.function {
            Function::Palette => u32::from(XtermOsc::ChangeColourNumber),
            Function::Dynamic(d) => d.number(),
            Function::ResetPalette => u32::from(XtermOsc::ResetColourNumber),
            Function::ResetDynamic(Dynamic::Foreground) => {
                u32::from(XtermOsc::ResetForegroundColour)
            }
            Function::ResetDynamic(Dynamic::Background) => {
                u32::from(XtermOsc::ResetBackgroundColour)
            }
            Function::ResetDynamic(Dynamic::Cursor) => u32::from(XtermOsc::ResetCursorColour),
            Function::Control => u32::from(KittyOsc::ColourControl),
        }
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`4;1;?` など）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        crate::support::vt::osc::split(self.data).1
    }

    /// OSC の終わり。
    pub fn terminator(self) -> Terminator {
        self.terminator
    }
}

/// OSC の中身を色の命令にする。Ps（最初の `;` の前）がちょうど `4`・`10`・`11`・`12`・`104`・`110`・
/// `111`・`112`・`21` でなければ `None`（`0004` などは扱わない）。
#[inline]
pub fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    let number = crate::support::vt::osc::number(crate::support::vt::osc::split(data).0)?;
    let function = match XtermOsc::try_from(number) {
        Ok(XtermOsc::ChangeColourNumber) => Function::Palette,
        Ok(XtermOsc::ChangeForegroundColour) => Function::Dynamic(Dynamic::Foreground),
        Ok(XtermOsc::ChangeBackgroundColour) => Function::Dynamic(Dynamic::Background),
        Ok(XtermOsc::ChangeCursorColour) => Function::Dynamic(Dynamic::Cursor),
        Ok(XtermOsc::ResetColourNumber) => Function::ResetPalette,
        Ok(XtermOsc::ResetForegroundColour) => Function::ResetDynamic(Dynamic::Foreground),
        Ok(XtermOsc::ResetBackgroundColour) => Function::ResetDynamic(Dynamic::Background),
        Ok(XtermOsc::ResetCursorColour) => Function::ResetDynamic(Dynamic::Cursor),
        _ => match KittyOsc::try_from(number) {
            Ok(KittyOsc::ColourControl) => Function::Control,
            _ => return None,
        },
    };
    Some(Command {
        function,
        data,
        terminator: Terminator::from_bell(bell_terminated),
    })
}

/// 色を決める（`OSC 4 ; 番号 ; rgb:rr/gg/bb ST`・`OSC 10 ; rgb:rr/gg/bb ST` など）。色は 8 ビットずつ書く。
pub fn write_colour(out: &mut Vec<u8>, target: XtermTarget, colour: Rgb) {
    crate::support::vt::osc::write_start(out);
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
    Terminator::St.write(out);
}

/// 2 桁の小文字の 16 進。
fn hex2(v: u8) -> [u8; 2] {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    [DIGITS[usize::from(v >> 4)], DIGITS[usize::from(v & 15)]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::decode::testing::{bytes, check_one, decode_all_splits, Ev};
    use crate::terminal::decode::Command;

    #[test]
    fn numbers_and_functions() {
        for (data, function, number) in [
            (&b"4;1;?"[..], Function::Palette, 4),
            (b"10;?", Function::Dynamic(Dynamic::Foreground), 10),
            (b"11;?", Function::Dynamic(Dynamic::Background), 11),
            (b"12;?", Function::Dynamic(Dynamic::Cursor), 12),
            (b"104", Function::ResetPalette, 104),
            (b"110", Function::ResetDynamic(Dynamic::Foreground), 110),
            (b"111;", Function::ResetDynamic(Dynamic::Background), 111),
            (b"112;x", Function::ResetDynamic(Dynamic::Cursor), 112),
            (b"21;foreground=?", Function::Control, 21),
        ] {
            let c = from_osc(data, false).expect("色の OSC");
            assert_eq!(c.function(), function, "{data:?}");
            assert_eq!(c.number(), number, "{data:?}");
            assert_eq!(c.data(), data);
            assert_eq!(c.terminator(), Terminator::St);
        }
        assert_eq!(from_osc(b"4", true).unwrap().terminator(), Terminator::Bel);
    }

    #[test]
    fn other_numbers_are_not_colours() {
        for data in [
            &b"0004;?"[..],
            b"04;1;?",
            b"4?",
            b"40;?",
            b"013;?",
            b"13;?",
            b"113",
            b"021;x",
            b"22;x",
            b"30001",
            b"133;A",
            b";4",
            b"",
        ] {
            assert!(from_osc(data, true).is_none(), "{data:?}");
        }
    }

    #[test]
    fn text_is_after_the_first_separator() {
        let text = |data: &'static [u8]| from_osc(data, true).unwrap().text();
        assert_eq!(text(b"4;1;?"), b"1;?");
        assert_eq!(text(b"104;"), b"");
        assert_eq!(text(b"104"), b"");
    }

    /// パレット、既定色、個別の色の OSC を続けて読み、色の要求の種類と終端が各命令に対応するかを見る。
    #[test]
    fn colour_osc_is_typed() {
        use super::{Dynamic, Function, Query, Request, Target, XtermTarget};
        let ev = |function, data: &[u8], bell, requests: Vec<Request<'_>>| Ev::Colour {
            function,
            data: data.to_vec(),
            bell,
            requests: format!("{requests:?}"),
        };
        assert_eq!(
            decode_all_splits(b"\x1b]4;1;?\x07\x1b]10;?;red\x1b\\\x1b]104\x07"),
            vec![
                ev(
                    Function::Palette,
                    b"4;1;?",
                    true,
                    vec![Request::Query(Query::Xterm(XtermTarget::Palette(1)))]
                ),
                ev(
                    Function::Dynamic(Dynamic::Foreground),
                    b"10;?;red",
                    false,
                    vec![
                        Request::Query(Query::Xterm(XtermTarget::Dynamic(Dynamic::Foreground))),
                        Request::Set {
                            target: Target::Background,
                            colour: [255, 0, 0]
                        },
                    ]
                ),
                ev(
                    Function::ResetPalette,
                    b"104",
                    true,
                    vec![Request::ResetPalette]
                ),
            ]
        );
        assert_eq!(
            decode_all_splits(b"\x1b]21;cursor=?;x\x1b\\"),
            vec![ev(
                Function::Control,
                b"21;cursor=?;x",
                false,
                vec![
                    Request::Query(Query::Control {
                        target: Target::Cursor,
                        key: b"cursor"
                    }),
                    Request::Unknown { key: b"x" },
                ]
            )]
        );
    }

    /// 色の番号に似ていても、先頭のゼロや不正な区切りがある OSC は生のまま渡す。
    #[test]
    fn other_colour_like_osc_stay_raw() {
        for data in [&b"0004;1;?"[..], b"04;?", b"4?", b"0104", b"13;?"] {
            let mut input = b"\x1b]".to_vec();
            input.extend_from_slice(data);
            input.push(0x07);
            assert_eq!(
                decode_all_splits(&input),
                vec![Ev::Osc(data.to_vec(), true)],
                "{data:?}"
            );
        }
    }

    /// パレットと前景・背景・カーソルの色を読み戻し、変更先と RGB 値を確認する。
    #[test]
    fn colours() {
        let cases: [(XtermTarget, Target, &[u8]); 4] = [
            (
                XtermTarget::Palette(200),
                Target::Palette(200),
                b"\x1b]4;200;rgb:12/34/ab\x1b\\",
            ),
            (
                XtermTarget::Dynamic(Dynamic::Foreground),
                Target::Foreground,
                b"\x1b]10;rgb:12/34/ab\x1b\\",
            ),
            (
                XtermTarget::Dynamic(Dynamic::Background),
                Target::Background,
                b"\x1b]11;rgb:12/34/ab\x1b\\",
            ),
            (
                XtermTarget::Dynamic(Dynamic::Cursor),
                Target::Cursor,
                b"\x1b]12;rgb:12/34/ab\x1b\\",
            ),
        ];
        for (target, read, want) in cases {
            let b = bytes(|o| super::write_colour(o, target, [0x12, 0x34, 0xab]));
            assert_eq!(b, want, "{target:?}");
            let request = Request::Set {
                target: read,
                colour: [0x12, 0x34, 0xab],
            };
            check_one(&b, |cmd| {
                let Command::Colour(c) = cmd else {
                    panic!("想定外の命令: {cmd:?}")
                };
                assert_eq!(c.requests().collect::<Vec<_>>(), [request]);
            });
        }
    }
}
