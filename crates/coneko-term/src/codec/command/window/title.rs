//! 窓の題名とアイコンの名前の命令（xterm の OSC 0・1・2）。
//!
//! 番号の定義は `terminal-control-functions` の `xterm` のものを使う。名前のバイト列を文字列にすること
//! （UTF-8 でない字の置き換え）と、イベントを出すことは端末本体が持つ。

use terminal_control_functions::xterm::OperatingSystemCommand as XtermOsc;

use crate::codec::support::osc;
pub use crate::codec::support::osc::Terminator;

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
pub fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    let function = match XtermOsc::try_from(osc::number(osc::split(data).0)?).ok()? {
        XtermOsc::IconNameAndWindowTitle => Function::IconNameAndWindowTitle,
        XtermOsc::IconName => Function::IconName,
        XtermOsc::WindowTitle => Function::WindowTitle,
        _ => return None,
    };
    Some(Command {
        function,
        data,
        terminator: Terminator::from_bell(bell_terminated),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for (data, function) in [
            (&b"0;a"[..], Function::IconNameAndWindowTitle),
            (b"1;a", Function::IconName),
            (b"2;a", Function::WindowTitle),
        ] {
            let c = from_osc(data, true).expect("title");
            assert_eq!(c.function(), function);
            assert_eq!(c.terminator(), Terminator::Bel);
        }
        assert_eq!(from_osc(b"0;a", true).unwrap().number(), 0);
        assert_eq!(from_osc(b"1;a", true).unwrap().number(), 1);
        assert_eq!(from_osc(b"2;a", false).unwrap().number(), 2);
        assert_eq!(
            from_osc(b"2;a", false).unwrap().terminator(),
            Terminator::St
        );
        for data in [&b"02;a"[..], b"3;a", b"4;1;?", b"", b";a", b"20;a", b"2a;x"] {
            assert_eq!(from_osc(data, true), None, "{data:?}");
        }
    }

    #[test]
    fn title_is_after_first_separator() {
        let title = |data: &'static [u8]| from_osc(data, true).unwrap().title();
        assert_eq!(title(b"2;a;b"), Some(&b"a;b"[..]));
        assert_eq!(title(b"2;"), Some(&b""[..]));
        assert_eq!(title(b"2;\xff"), Some(&b"\xff"[..]));
        assert_eq!(title(b"2"), None);
        assert_eq!(from_osc(b"2", true).unwrap().text(), b"");
        assert_eq!(from_osc(b"0;x;y", true).unwrap().text(), b"x;y");
    }
}
