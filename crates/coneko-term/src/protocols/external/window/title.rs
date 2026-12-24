//! 窓の題名とアイコンの名前（xterm の OSC 0・1・2）: 命令の読み取りと、その実行。
//!
//! 番号の定義は `terminal-control-functions` の `xterm` のものを使う。題名は状態を持たない。実行（[`apply`]）は、
//! 名前のバイト列を文字列にして（UTF-8 でない字は置き換える）、変わった名前を返すだけ。イベントにするのは入出力の係、
//! 窓の題名を変えることは呼ぶ側がする。

use terminal_control_functions::xterm::OperatingSystemCommand as XtermOsc;

use crate::vt::osc;
use crate::vt::osc::Terminator;

/// どの名前を変えるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// OSC 0。アイコンの名前と窓の題名の両方。
    IconNameAndWindowTitle,
    /// OSC 1。アイコンの名前。
    IconName,
    /// OSC 2。窓の題名。
    WindowTitle,
}

impl Function {
    /// OSC の番号（Ps）。
    pub fn number(self) -> u32 {
        match self {
            Function::IconNameAndWindowTitle => XtermOsc::IconNameAndWindowTitle,
            Function::IconName => XtermOsc::IconName,
            Function::WindowTitle => XtermOsc::WindowTitle,
        }
        .into()
    }
}

/// 題名の OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    function: Function,
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// どの名前を変えるか。
    pub fn function(self) -> Function {
        self.function
    }

    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        self.function.number()
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`2;title` など）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        osc::split(self.data).1
    }

    /// OSC の終わり。
    #[cfg(test)]
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// 名前（最初の `;` の後ろ全部）。`;` が無ければ `None`（何も変えない）。UTF-8 とは限らない。
    pub fn title(self) -> Option<&'a [u8]> {
        let sep = self.data.iter().position(|&b| b == b';')?;
        Some(&self.data[sep + 1..])
    }
}

/// OSC の中身を題名の命令にする。Ps（最初の `;` の前）がちょうど 0・1・2 でなければ `None`
/// （`02` のような先頭が `0` の 2 桁以上のものも `None`）。
#[inline]
pub(crate) fn from_osc(data: &[u8], terminator: Terminator) -> Option<Command<'_>> {
    let function = match XtermOsc::try_from(osc::number(osc::split(data).0)?).ok()? {
        XtermOsc::IconNameAndWindowTitle => Function::IconNameAndWindowTitle,
        XtermOsc::IconName => Function::IconName,
        XtermOsc::WindowTitle => Function::WindowTitle,
        _ => return None,
    };
    Some(Command {
        function,
        data,
        terminator,
    })
}

// ---- 実行 ----

/// 変わった名前（[`apply`] の出力）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Output {
    /// アイコンの名前（OSC 0・1）。
    pub(crate) icon_name: Option<String>,
    /// 窓の題名（OSC 0・2）。
    pub(crate) window_title: Option<String>,
}

/// OSC 0・1・2。名前が無ければ（`;` が無ければ）`None`。
pub(crate) fn apply(command: Command<'_>) -> Option<Output> {
    let name = command.title()?;
    let text = || Some(String::from_utf8_lossy(name).into_owned());
    Some(match command.function() {
        Function::IconNameAndWindowTitle => Output {
            icon_name: text(),
            window_title: text(),
        },
        Function::IconName => Output {
            icon_name: text(),
            window_title: None,
        },
        Function::WindowTitle => Output {
            icon_name: None,
            window_title: text(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::read_osc;

    #[test]
    fn numbers() {
        for (data, function) in [
            (&b"0;a"[..], Function::IconNameAndWindowTitle),
            (b"1;a", Function::IconName),
            (b"2;a", Function::WindowTitle),
        ] {
            let c = from_osc(data, Terminator::Bel).expect("title");
            assert_eq!(c.function(), function);
            assert_eq!(c.terminator(), Terminator::Bel);
        }
        assert_eq!(from_osc(b"0;a", Terminator::Bel).unwrap().number(), 0);
        assert_eq!(from_osc(b"1;a", Terminator::Bel).unwrap().number(), 1);
        assert_eq!(from_osc(b"2;a", Terminator::St).unwrap().number(), 2);
        assert_eq!(
            from_osc(b"2;a", Terminator::St).unwrap().terminator(),
            Terminator::St
        );
        for data in [&b"02;a"[..], b"3;a", b"4;1;?", b"", b";a", b"20;a", b"2a;x"] {
            assert_eq!(from_osc(data, Terminator::Bel), None, "{data:?}");
        }
    }

    #[test]
    fn title_is_after_first_separator() {
        let title = |data: &'static [u8]| from_osc(data, Terminator::Bel).unwrap().title();
        assert_eq!(title(b"2;a;b"), Some(&b"a;b"[..]));
        assert_eq!(title(b"2;"), Some(&b""[..]));
        assert_eq!(title(b"2;\xff"), Some(&b"\xff"[..]));
        assert_eq!(title(b"2"), None);
        assert_eq!(from_osc(b"2", Terminator::Bel).unwrap().text(), b"");
        assert_eq!(from_osc(b"0;x;y", Terminator::Bel).unwrap().text(), b"x;y");
    }

    /// 題名の OSC を続けて送り、振り分けと入力順を確かめる。先頭にゼロのある番号は未解釈のまま届く。
    #[test]
    fn title_osc_is_typed() {
        let kinds = read_osc(
            b"\x1b]0;a\x07\x1b]1;b\x1b\\\x1b]2\x07\x1b]02;x\x07",
            |d, terminator| {
                from_osc(d, terminator).map(|c| {
                    let value = format!("{:?} {:?}", c.function(), c.title());
                    (c.data().to_vec(), c.terminator() == Terminator::Bel, value)
                })
            },
        );
        let s = |v: &str| v.to_string();
        assert_eq!(
            kinds,
            [
                Some((
                    b"0;a".to_vec(),
                    true,
                    s("IconNameAndWindowTitle Some([97])")
                )),
                Some((b"1;b".to_vec(), false, s("IconName Some([98])"))),
                Some((b"2".to_vec(), true, s("WindowTitle None"))),
                // 先頭が `0` の Ps は型を割り当てない
                None,
            ]
        );
    }
}
