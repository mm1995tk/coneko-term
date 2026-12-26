//! 色: 色の設定・問い合わせ・既定に戻す命令（xterm の OSC 4・10〜12・104・110〜112、kitty の OSC 21）の
//! 型と読み取り（`from_osc`）と書き出し（`write_colour`、画面の復元に使う）、色の表（[`Colors`]）と色の状態
//! （テーマ・色の積み重ね・変わった印）、色の OSC の実行（`apply`）。
//!
//! 番号とキーの値の定義は `terminal-specs` の `xterm` と `kitty::colour` のものを使う。
//! セルに付く色（パレットの番号や RGB）は [`crate::screen`] の字の属性が持つ。ここは、その番号や
//! 既定の色が実際にどの色になるかの表と、その変更・リセット・積み重ねを持つ。
//!
//! 色の表（[`Colors`]）は 1 つで、OSC 4・10・11・12 と OSC 21 のどちらで書いても、もう一方から読める。
//! 既定の色は [`Theme`] が持つ。
//!
//! 実行は、色の状態（`ColorState`）と命令を受け取り、PTY へ返す返事（`Reply`）を出す順に返す。返事を出口に入れること、
//! 呼ぶ側への公開のメソッド（[`crate::Terminal::colors`] など）は入出力の係（`crate::driver`）がする。
//!
//! - `request` は、OSC の中身を設定・問い合わせ・リセットの要求（`Request`）に分ける。
//! - `reply` は、問い合わせへの返答（`Reply`・`ControlAnswer`）の型と、仕様の書き方へ渡す値。
//! - `spec` は、色の値の書き方（`rgb:`・`#`・`rgbi:`・名前と、`@` の不透明度）を読む（`parse_spec`）。
//! - `stack` は、色の積み重ね（`CSI # P`・`CSI # Q`・`CSI # R`、OSC 30001・30101）の読み書きと実行。
//! - `theme` は、呼ぶ側が与える既定の色（[`Theme`]）。

mod reply;
mod request;
mod spec;
pub(crate) mod stack;

use crate::terminal::colors::ColorEdit;
pub use crate::terminal::colors::{ColorChanges, Colors, Rgb, Theme};
pub(crate) use crate::terminal::colors::{ColorState, Target};
use reply::ControlAnswer;
pub(crate) use reply::Reply;
use request::{Query, Request};
use spec::parse_spec;

use crate::vt::osc::Terminator;
use terminal_specs::spec::kitty::OperatingSystemCommand as KittyOsc;
use terminal_specs::spec::xterm::{
    ChangeColour, OperatingSystemCommand as XtermOsc, RgbSpecification,
};
pub(crate) use terminal_specs::spec::xterm::{ColourTarget, DynamicColour};
use terminal_specs::WriteSequence;

/// 色の OSC の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Function {
    /// OSC 4。色の番号の色を決める・問い合わせる。
    Palette,
    /// OSC 10・11・12。前景・背景・カーソルの色を決める・問い合わせる。値は最初の色。
    Dynamic(DynamicColour),
    /// OSC 104。色の番号の色を既定に戻す。
    ResetPalette,
    /// OSC 110・111・112。前景・背景・カーソルの色を既定に戻す。
    ResetDynamic(DynamicColour),
    /// OSC 21（kitty の color control）。
    Control,
}

impl From<DynamicColour> for Target {
    fn from(d: DynamicColour) -> Target {
        match d {
            DynamicColour::Foreground => Target::Foreground,
            DynamicColour::Background => Target::Background,
            DynamicColour::Cursor => Target::Cursor,
        }
    }
}

impl From<ColourTarget> for Target {
    fn from(t: ColourTarget) -> Target {
        match t {
            ColourTarget::Palette(i) => Target::Palette(i),
            ColourTarget::Dynamic(d) => d.into(),
        }
    }
}

/// 色の OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Command<'a> {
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
            Function::Dynamic(d) => u32::from(d.change_command()),
            Function::ResetPalette => u32::from(XtermOsc::ResetColourNumber),
            Function::ResetDynamic(DynamicColour::Foreground) => {
                u32::from(XtermOsc::ResetForegroundColour)
            }
            Function::ResetDynamic(DynamicColour::Background) => {
                u32::from(XtermOsc::ResetBackgroundColour)
            }
            Function::ResetDynamic(DynamicColour::Cursor) => u32::from(XtermOsc::ResetCursorColour),
            Function::Control => u32::from(KittyOsc::ColourControl),
        }
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`4;1;?` など）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        crate::vt::osc::split(self.data).1.unwrap_or_default()
    }

    /// OSC の終わり。
    pub fn terminator(self) -> Terminator {
        self.terminator
    }
}

/// OSC の中身を色の命令にする。Ps（最初の `;` の前）がちょうど `4`・`10`・`11`・`12`・`104`・`110`・
/// `111`・`112`・`21` でなければ `None`（`0004` などは扱わない）。
#[inline]
pub(crate) fn from_osc(data: &[u8], terminator: Terminator) -> Option<Command<'_>> {
    let number = crate::vt::osc::number(crate::vt::osc::split(data).0)?;
    let function = match XtermOsc::try_from(number) {
        Ok(XtermOsc::ChangeColourNumber) => Function::Palette,
        Ok(XtermOsc::ChangeForegroundColour) => Function::Dynamic(DynamicColour::Foreground),
        Ok(XtermOsc::ChangeBackgroundColour) => Function::Dynamic(DynamicColour::Background),
        Ok(XtermOsc::ChangeCursorColour) => Function::Dynamic(DynamicColour::Cursor),
        Ok(XtermOsc::ResetColourNumber) => Function::ResetPalette,
        Ok(XtermOsc::ResetForegroundColour) => Function::ResetDynamic(DynamicColour::Foreground),
        Ok(XtermOsc::ResetBackgroundColour) => Function::ResetDynamic(DynamicColour::Background),
        Ok(XtermOsc::ResetCursorColour) => Function::ResetDynamic(DynamicColour::Cursor),
        _ => match KittyOsc::try_from(number) {
            Ok(KittyOsc::ColourControl) => Function::Control,
            _ => return None,
        },
    };
    Some(Command {
        function,
        data,
        terminator,
    })
}

/// 色を決める（`OSC 4 ; 番号 ; rgb:rr/gg/bb ST`・`OSC 10 ; rgb:rr/gg/bb ST` など）。色は 8 ビットずつ書く。
pub(crate) fn write_colour(out: &mut Vec<u8>, target: ColourTarget, colour: Rgb) {
    ChangeColour {
        target,
        colour: RgbSpecification::Bits8(colour),
        terminator: Terminator::St,
    }
    .write(out);
}

/// 色の OSC（4・10〜12・104・110〜112・21）を実行する。PTY へ返す返答（[`Reply`]）を、出す順に 1 つずつ出す
/// 反復子を返す。返答はためず、反復子を進めると、次の返答の前までの要求を当てる。色の変化は、全部を当てた後に
/// 1 回だけ反映する（反復子を最後まで進めたとき。途中で捨てても、残りの要求を当ててから反映する）。
///
/// xterm の問い合わせ（OSC 4・10〜12 の `?`）は、問い合わせ 1 つごとに返答 1 つ。返答を入れる側は、返答の
/// 残り枠を返答 1 つずつ判定する。OSC 21 の問い合わせへの返答は、全部をまとめて最後に 1 つ。
pub(crate) fn apply<'s, 'a>(colours: &'s mut ColorState, command: Command<'a>) -> Replies<'s, 'a> {
    Replies {
        edit: Some(colours.edit()),
        colours,
        requests: command.requests(),
        terminator: command.terminator(),
        control: Vec::new(),
    }
}

/// [`apply`] の返す、色の OSC 1 つ分の返答の並び。
pub(crate) struct Replies<'s, 'a> {
    colours: &'s mut ColorState,
    /// 書きかけ。全部の要求を当てて確定したら `None`。
    edit: Option<ColorEdit>,
    requests: request::Requests<'a>,
    terminator: Terminator,
    /// OSC 21 の問い合わせへの返答（最後にまとめて出す）。
    control: Vec<ControlAnswer<'a>>,
}

impl<'a> Iterator for Replies<'_, 'a> {
    type Item = Reply<'a>;

    fn next(&mut self) -> Option<Reply<'a>> {
        let colors = self.edit.as_mut()?;
        for request in self.requests.by_ref() {
            match request {
                Request::Set { target, colour } => colors.set(target, Some(colour)),
                Request::Dynamic { target } => colors.set(target, None),
                Request::Reset { target } => colors.reset(target),
                Request::ResetPalette => colors.reset_palette(),
                Request::Query(Query::Xterm(target)) => {
                    if let Some(colour) = colors.get(target.into()) {
                        // 16 ビットで答える（xterm.js と同じ）。8 ビットの値を 2 つ並べると、同じ色になる
                        let colour = colour.map(|c| u16::from_be_bytes([c, c]));
                        return Some(Reply::Xterm(ChangeColour {
                            target,
                            colour: RgbSpecification::Bits16(colour),
                            terminator: self.terminator,
                        }));
                    }
                }
                Request::Query(Query::Control { target, key }) => {
                    let colour = colors.get(target);
                    self.control.push(ControlAnswer::Colour { key, colour });
                }
                Request::Unknown { key } => self.control.push(ControlAnswer::unknown(key)),
            }
        }
        let colors = self.edit.take()?;
        self.colours.commit(colors);
        let answers = std::mem::take(&mut self.control);
        (!answers.is_empty()).then_some(Reply::Control {
            answers,
            terminator: self.terminator,
        })
    }
}

impl Drop for Replies<'_, '_> {
    /// 最後まで進めずに捨てたときも、残りの要求を当てて色を確定する（返答は捨てる）。
    fn drop(&mut self) {
        while self.next().is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::read_osc;
    use crate::vt::sequence::bytes;

    #[test]
    fn numbers_and_functions() {
        for (data, function, number) in [
            (&b"4;1;?"[..], Function::Palette, 4),
            (b"10;?", Function::Dynamic(DynamicColour::Foreground), 10),
            (b"11;?", Function::Dynamic(DynamicColour::Background), 11),
            (b"12;?", Function::Dynamic(DynamicColour::Cursor), 12),
            (b"104", Function::ResetPalette, 104),
            (
                b"110",
                Function::ResetDynamic(DynamicColour::Foreground),
                110,
            ),
            (
                b"111;",
                Function::ResetDynamic(DynamicColour::Background),
                111,
            ),
            (b"112;x", Function::ResetDynamic(DynamicColour::Cursor), 112),
            (b"21;foreground=?", Function::Control, 21),
        ] {
            let c = from_osc(data, Terminator::St).expect("色の OSC");
            assert_eq!(c.function(), function, "{data:?}");
            assert_eq!(c.number(), number, "{data:?}");
            assert_eq!(c.data(), data);
            assert_eq!(c.terminator(), Terminator::St);
        }
        assert_eq!(
            from_osc(b"4", Terminator::Bel).unwrap().terminator(),
            Terminator::Bel
        );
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
            assert!(from_osc(data, Terminator::Bel).is_none(), "{data:?}");
        }
    }

    #[test]
    fn text_is_after_the_first_separator() {
        let text = |data: &'static [u8]| from_osc(data, Terminator::Bel).unwrap().text();
        assert_eq!(text(b"4;1;?"), b"1;?");
        assert_eq!(text(b"104;"), b"");
        assert_eq!(text(b"104"), b"");
    }

    /// パレット、既定色、個別の色の OSC を続けて読み、色の要求の種類と終端が各命令に対応するかを見る。
    #[test]
    fn colour_osc_is_typed() {
        use super::{ColourTarget, DynamicColour, Function, Query, Request, Target};
        let ev = |function, data: &[u8], bell, requests: Vec<Request<'_>>| {
            Some((function, data.to_vec(), bell, format!("{requests:?}")))
        };
        let read = |bytes: &[u8]| {
            read_osc(bytes, |d, terminator| {
                from_osc(d, terminator).map(|c| {
                    let requests = format!("{:?}", c.requests().collect::<Vec<_>>());
                    (
                        c.function(),
                        c.data().to_vec(),
                        c.terminator() == Terminator::Bel,
                        requests,
                    )
                })
            })
        };
        assert_eq!(
            read(b"\x1b]4;1;?\x07\x1b]10;?;red\x1b\\\x1b]104\x07"),
            [
                ev(
                    Function::Palette,
                    b"4;1;?",
                    true,
                    vec![Request::Query(Query::Xterm(ColourTarget::Palette(1)))]
                ),
                ev(
                    Function::Dynamic(DynamicColour::Foreground),
                    b"10;?;red",
                    false,
                    vec![
                        Request::Query(Query::Xterm(ColourTarget::Dynamic(
                            DynamicColour::Foreground
                        ))),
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
            read(b"\x1b]21;cursor=?;x\x1b\\"),
            [ev(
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

    /// 色の番号に似ていても、先頭のゼロや不正な区切りがある OSC は色の命令にしない。
    #[test]
    fn other_colour_like_osc_stay_raw() {
        for data in [&b"0004;1;?"[..], b"04;?", b"4?", b"0104", b"13;?"] {
            assert!(from_osc(data, Terminator::Bel).is_none(), "{data:?}");
        }
    }

    /// パレットと前景・背景・カーソルの色を読み戻し、変更先と RGB 値を確認する。
    #[test]
    fn colours() {
        let cases: [(ColourTarget, Target, &[u8]); 4] = [
            (
                ColourTarget::Palette(200),
                Target::Palette(200),
                b"\x1b]4;200;rgb:12/34/ab\x1b\\",
            ),
            (
                ColourTarget::Dynamic(DynamicColour::Foreground),
                Target::Foreground,
                b"\x1b]10;rgb:12/34/ab\x1b\\",
            ),
            (
                ColourTarget::Dynamic(DynamicColour::Background),
                Target::Background,
                b"\x1b]11;rgb:12/34/ab\x1b\\",
            ),
            (
                ColourTarget::Dynamic(DynamicColour::Cursor),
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
            let read = read_osc(&b, |d, terminator| {
                let c = from_osc(d, terminator).expect("色の命令");
                assert_eq!(c.requests().collect::<Vec<_>>(), [request]);
            });
            assert_eq!(read.len(), 1);
        }
    }

    /// 返答は出す順に 1 つずつ出し、問い合わせはそれより前の変更を当てた色で答える。OSC 21 の返答は最後に 1 つ。
    #[test]
    fn apply_yields_replies_in_order() {
        let mut colours = ColorState::default();
        let command = from_osc(b"10;?;rgb:01/02/03", Terminator::Bel).unwrap();
        let replies: Vec<Vec<u8>> = apply(&mut colours, command)
            .map(|r| bytes(|o| r.write(o)))
            .collect();
        assert_eq!(replies, [b"\x1b]10;rgb:ffff/ffff/ffff\x07".to_vec()]);
        assert_eq!(colours.colors().background, [1, 2, 3]);

        let command = from_osc(
            b"21;background=?;background=#0a0b0c;background=?",
            Terminator::St,
        )
        .unwrap();
        let replies: Vec<Vec<u8>> = apply(&mut colours, command)
            .map(|r| bytes(|o| r.write(o)))
            .collect();
        assert_eq!(
            replies,
            [b"\x1b]21;background=rgb:01/02/03;background=rgb:0a/0b/0c\x1b\\".to_vec()]
        );
    }

    /// 返答を読まずに捨てても、要求は全部当てて色を確定する。
    #[test]
    fn apply_commits_even_when_dropped_early() {
        let mut colours = ColorState::default();
        let command = from_osc(b"4;1;?;1;rgb:01/02/03", Terminator::Bel).unwrap();
        drop(apply(&mut colours, command));
        assert_eq!(colours.colors().palette[1], [1, 2, 3]);
        assert!(colours.take_changed().palette);
    }
}
