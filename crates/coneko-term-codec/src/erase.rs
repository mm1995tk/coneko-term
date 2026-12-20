//! 行・画面・文字の消去の命令（ED・EL・ECH）。
//!
//! 値の定義は `terminal-control-functions` のもの（ECMA-48 の ED・EL と、xterm・kitty が足した ED の値）を使う。
//! 省略の値・定義に無い値の扱いはここで決める。実際に消す範囲と、スクロールバック・画像の扱いは端末本体が持つ。

use crate::parser::Params;
use crate::sequence::count;
use terminal_control_functions::ecma48::{self, ControlSequence, CsiKey};
use terminal_control_functions::{kitty, xterm};

/// 消去の命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 何を消すか。値の解釈はここで済んでいる。
    pub function: Function,
    /// 元のパラメーター。省略と明示の `0` などの書き方の違いを、構文に戻せるように残す。
    ///
    /// 値の解釈は [`Command::function`] で済んでいるので、端末は読み直さない。
    pub params: &'a Params,
}

/// ED・EL・ECH のどれか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// ED（ERASE IN PAGE、`CSI Ps J`）。
    InPage(InPage),
    /// EL（ERASE IN LINE、`CSI Ps K`）。
    InLine(InLine),
    /// ECH（ERASE CHARACTER、`CSI Pn X`）。今の位置から Pn 個の字を消す（位置も右の字も動かさない）。
    /// 数は省略か 0 なら 1。
    Characters(u32),
}

/// ED で消す範囲。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InPage {
    /// 省略か 0（ECMA-48）。今の位置から画面の終わりまで。
    ToEnd,
    /// 1（ECMA-48）。画面の始めから今の位置まで（今の位置を含む）。
    FromStart,
    /// 2（ECMA-48）。画面全体。
    All,
    /// 3（xterm）。スクロールバックを消す。
    SavedLines,
    /// 22（kitty）。画面の内容をスクロールバックへ移してから、画面全体を消す。
    ScrollbackThenAll,
    /// 定義に無い値。そのままの数を持つ。
    Other(u32),
}

/// EL で消す範囲。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InLine {
    /// 省略か 0。今の位置から行の終わりまで。
    ToEnd,
    /// 1。行の始めから今の位置まで（今の位置を含む）。
    FromStart,
    /// 2。行全体。
    All,
    /// 定義に無い値（3・22 を含む）。そのままの数を持つ。
    Other(u32),
}

impl InPage {
    fn from_number(n: u32) -> Self {
        if let Some(e) = ecma48::EraseInPage::from_number(n) {
            return match e {
                ecma48::EraseInPage::ToEnd => Self::ToEnd,
                ecma48::EraseInPage::FromStart => Self::FromStart,
                ecma48::EraseInPage::All => Self::All,
                _ => Self::Other(n),
            };
        }
        if let Some(xterm::EraseInPage::SavedLines) = xterm::EraseInPage::from_number(n) {
            return Self::SavedLines;
        }
        if let Some(kitty::EraseInPage::ScrollbackThenAll) = kitty::EraseInPage::from_number(n) {
            return Self::ScrollbackThenAll;
        }
        Self::Other(n)
    }
}

impl InLine {
    fn from_number(n: u32) -> Self {
        match ecma48::EraseInLine::from_number(n) {
            Some(ecma48::EraseInLine::ToEnd) => Self::ToEnd,
            Some(ecma48::EraseInLine::FromStart) => Self::FromStart,
            Some(ecma48::EraseInLine::All) => Self::All,
            _ => Self::Other(n),
        }
    }
}

/// CSI を消去の命令にする。ED・EL・ECH でなければ `None`。
///
/// 私用の印も中間バイトも無いものだけを受ける（`CSI ? Ps J` の DECSED などは `None`）。値は最初の
/// パラメーターの最初の値で、パラメーターが無ければ 0（ECH の数は、無いか 0 なら 1）。2 つ目以降のパラメーターとサブパラメーターは使わない。
#[inline]
pub fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    if marker.is_some() || !intermediates.is_empty() {
        return None;
    }
    let n = || params.get(0).and_then(|p| p.first().copied()).unwrap_or(0);
    let function = match ControlSequence::from_key(CsiKey::new(None, None, action))? {
        ControlSequence::Ed => Function::InPage(InPage::from_number(n())),
        ControlSequence::El => Function::InLine(InLine::from_number(n())),
        ControlSequence::Ech => Function::Characters(count(params)),
        _ => return None,
    };
    Some(Command { function, params })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(action: u8, groups: &[&[u32]], expected: Function) {
        let params = Params::from_groups(groups);
        let cmd = from_csi(&params, b"", None, action).unwrap();
        assert_eq!(cmd.function, expected, "{groups:?}");
        assert_eq!(cmd.params, &params);
    }

    #[test]
    fn erase_in_page_values() {
        use InPage::*;
        check(b'J', &[], Function::InPage(ToEnd));
        for (n, scope) in [
            (0, ToEnd),
            (1, FromStart),
            (2, All),
            (3, SavedLines),
            (22, ScrollbackThenAll),
            (4, Other(4)),
            (u32::MAX, Other(u32::MAX)),
        ] {
            check(b'J', &[&[n]], Function::InPage(scope));
        }
    }

    #[test]
    fn erase_in_line_values() {
        use InLine::*;
        check(b'K', &[], Function::InLine(ToEnd));
        for (n, scope) in [
            (0, ToEnd),
            (1, FromStart),
            (2, All),
            (3, Other(3)),
            (22, Other(22)),
        ] {
            check(b'K', &[&[n]], Function::InLine(scope));
        }
    }

    #[test]
    fn erase_uses_first_value_and_keeps_params() {
        check(b'J', &[&[0], &[0]], Function::InPage(InPage::ToEnd));
        check(b'J', &[&[2], &[5]], Function::InPage(InPage::All));
        check(b'J', &[&[2, 1]], Function::InPage(InPage::All));
        check(b'K', &[&[0], &[2]], Function::InLine(InLine::ToEnd));
    }

    #[test]
    fn erase_characters_values() {
        for (params, n) in crate::sequence::count_cases() {
            let cmd = from_csi(&params, b"", None, b'X').unwrap();
            assert_eq!(cmd.function, Function::Characters(n));
            assert_eq!(cmd.params, &params);
        }
    }
}
