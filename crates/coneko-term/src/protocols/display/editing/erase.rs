//! 行・画面・文字の消去の命令（ED・EL・ECH と、守られた字を残す DECSED・DECSEL）と、続けて書く字を DECSED・DECSEL から
//! 守る命令（DECSCA）の読み取りと書き出し、その実行。
//!
//! 値の定義は `terminal-control-functions` のもの（ECMA-48 の ED・EL、xterm・kitty が足した ED の値、DEC の DECSCA）を使う。
//! 省略の値・定義に無い値の扱いは読み取り（[`from_csi`]）で決める。実行は値を読み直さず、何を消すかを画面の型
//! （[`crate::screen::Erase`]）に読み替えて画面に渡す。定義に無い値は何も消さない。消す範囲と操作の順序、
//! 消す仕事量は、画面（`Screen::erase`）が決める。守る印は、字を書く属性（ペン）の印
//! （[`AttrFlags::PROTECTED`]）としてセルに付く。SGR の属性ではないので、SGR では付きも消えもしない。

use crate::terminal::screen::{AttrFlags, Erase, Released, Screen};
use crate::vt::parser::Params;
use crate::vt::sequence::{count, first_param, single_intermediate, write_csi};
use terminal_control_functions::dec::{self, CharacterProtection};
use terminal_control_functions::ecma48::{self, ControlSequence, CsiKey};
use terminal_control_functions::{kitty, xterm};

/// 消去の命令（と DECSCA）1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 何を消すか。値の解釈はここで済んでいる。
    pub function: Function,
    /// 元のパラメーター。省略と明示の `0` などの書き方の違いを、構文に戻せるように残す。
    ///
    /// 値の解釈は [`Command::function`] で済んでいるので、端末は読み直さない。
    pub params: &'a Params,
}

/// 消去の操作と、消去から守る字の指定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// ED（ERASE IN PAGE、`CSI Ps J`）。
    InPage(InPage),
    /// EL（ERASE IN LINE、`CSI Ps K`）。
    InLine(InLine),
    /// ECH（ERASE CHARACTER、`CSI Pn X`）。今の位置から Pn 個の字を消す（位置も右の字も動かさない）。
    /// 数は省略か 0 なら 1。
    Characters(u32),
    /// DECSED（`CSI ? Ps J`）。ED と同じ範囲の、守られていない字を消す。kitty が ED に足した 22 は、定義に無い値。
    SelectiveInPage(InPage),
    /// DECSEL（`CSI ? Ps K`）。EL と同じ範囲の、守られていない字を消す。
    SelectiveInLine(InLine),
    /// DECSCA（`CSI Ps " q`）。続けて書く字を、DECSED・DECSEL から守る（真。1）か、守らない（偽。省略・0・2）か。
    Protect(bool),
}

impl Function {
    /// この操作のキー（印・中間バイト・終端バイト）。
    #[cfg(test)]
    pub(crate) const fn key(self) -> CsiKey {
        match self {
            Function::InPage(_) => ControlSequence::Ed.key(),
            Function::InLine(_) => ControlSequence::El.key(),
            Function::Characters(_) => ControlSequence::Ech.key(),
            Function::SelectiveInPage(_) => dec::ControlSequence::Decsed.key(),
            Function::SelectiveInLine(_) => dec::ControlSequence::Decsel.key(),
            Function::Protect(_) => dec::ControlSequence::Decsca.key(),
        }
    }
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
        if let Ok(e) = ecma48::EraseInPage::try_from(n) {
            return match e {
                ecma48::EraseInPage::ToEnd => Self::ToEnd,
                ecma48::EraseInPage::FromStart => Self::FromStart,
                ecma48::EraseInPage::All => Self::All,
            };
        }
        match xterm::EraseInPage::try_from(n) {
            Ok(xterm::EraseInPage::SavedLines) => Self::SavedLines,
            Err(n) => match kitty::EraseInPage::try_from(n) {
                Ok(kitty::EraseInPage::ScrollbackThenAll) => Self::ScrollbackThenAll,
                Err(n) => Self::Other(n),
            },
        }
    }
}

impl InLine {
    fn from_number(n: u32) -> Self {
        match ecma48::EraseInLine::try_from(n) {
            Ok(ecma48::EraseInLine::ToEnd) => Self::ToEnd,
            Ok(ecma48::EraseInLine::FromStart) => Self::FromStart,
            Ok(ecma48::EraseInLine::All) => Self::All,
            Err(n) => Self::Other(n),
        }
    }
}

/// CSI を消去の命令（と DECSCA）にする。そうでなければ `None`。DECSCA の値が定義に無いときも `None`（端末は何もしない）。
///
/// 値は最初のパラメーターの最初の値で、パラメーターが無ければ 0（ECH の数は、無いか 0 なら 1）。2 つ目以降のパラメーターとサブパラメーターは使わない。
#[inline]
pub(crate) fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    let n = || first_param(params);
    let function = if let Some(f) = ControlSequence::from_key(key) {
        match f {
            ControlSequence::Ed => Function::InPage(InPage::from_number(n())),
            ControlSequence::El => Function::InLine(InLine::from_number(n())),
            ControlSequence::Ech => Function::Characters(count(params)),
            _ => return None,
        }
    } else {
        match dec::ControlSequence::from_key(key)? {
            dec::ControlSequence::Decsed => {
                Function::SelectiveInPage(match InPage::from_number(n()) {
                    InPage::ScrollbackThenAll => InPage::Other(n()),
                    range => range,
                })
            }
            dec::ControlSequence::Decsel => Function::SelectiveInLine(InLine::from_number(n())),
            dec::ControlSequence::Decsca => {
                Function::Protect(match CharacterProtection::try_from(n()).ok()? {
                    CharacterProtection::Protected => true,
                    CharacterProtection::Default | CharacterProtection::Erasable => false,
                })
            }
            _ => return None,
        }
    };
    Some(Command { function, params })
}

/// ECH（`CSI n X`）。
pub(crate) fn write_erase_characters(out: &mut Vec<u8>, n: u32) {
    write_csi(out, ControlSequence::Ech.key(), [u64::from(n)]);
}

/// DECSCA（`CSI Ps " q`、1 か 0）。
pub(crate) fn write_protection(out: &mut Vec<u8>, protect: bool) {
    let n = u32::from(if protect {
        CharacterProtection::Protected
    } else {
        CharacterProtection::Default
    });
    write_csi(out, dec::ControlSequence::Decsca.key(), [u64::from(n)]);
}

/// 消去と DECSCA。定義に無い値は何もしない。スクロールバックを消す（ED 3）ときは、外した行を返す。
pub(super) fn erase(screen: &mut Screen, command: Command<'_>) -> Option<Released> {
    let (range, selective) = match command.function {
        Function::InPage(range) => (in_page(range), false),
        Function::InLine(range) => (in_line(range), false),
        Function::Characters(n) => (Some(Erase::Chars(n as usize)), false),
        Function::SelectiveInPage(range) => (in_page(range), true),
        Function::SelectiveInLine(range) => (in_line(range), true),
        Function::Protect(true) => {
            screen.pen.flags.insert(AttrFlags::PROTECTED);
            return None;
        }
        Function::Protect(false) => {
            screen.pen.flags.remove(AttrFlags::PROTECTED);
            return None;
        }
    };
    screen.erase(range?, selective)
}

/// ED・DECSED の範囲を画面の型にする。定義に無い値なら `None`。
fn in_page(range: InPage) -> Option<Erase> {
    match range {
        InPage::ToEnd => Some(Erase::Below),
        InPage::FromStart => Some(Erase::Above),
        InPage::All => Some(Erase::Page),
        InPage::ScrollbackThenAll => Some(Erase::PageToScrollback),
        InPage::SavedLines => Some(Erase::Scrollback),
        InPage::Other(_) => None,
    }
}

/// EL・DECSEL の範囲を画面の型にする。定義に無い値なら `None`。
fn in_line(range: InLine) -> Option<Erase> {
    match range {
        InLine::ToEnd => Some(Erase::LineRight),
        InLine::FromStart => Some(Erase::LineLeft),
        InLine::All => Some(Erase::Line),
        InLine::Other(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::display::editing::erase;
    use crate::vt::parser::read_csi;
    use crate::vt::sequence::bytes;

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

    /// 読んだ命令の消し方と引数。消去の命令でなければ `None`。
    fn read(bytes: &[u8]) -> Vec<Option<(Function, Vec<Vec<u32>>)>> {
        read_csi(bytes, |p, i, m, a| {
            from_csi(p, i, m, a).map(|c| (c.function, c.params.to_groups()))
        })
    }

    /// 同じ引数 2 を渡しても、終端が J なら画面全体、K なら行全体の消去として届く。
    #[test]
    fn page_and_line_erasure_are_distinct() {
        assert_eq!(
            read(b"\x1b[2J\x1b[2K"),
            [
                Some((Function::InPage(InPage::All), vec![vec![2]])),
                Some((Function::InLine(InLine::All), vec![vec![2]])),
            ]
        );
    }

    /// 消去範囲には最初の値だけを使い、パーサーが読んだ空欄やサブパラメーターも命令に残す。
    #[test]
    fn erase_uses_first_value_and_keeps_params() {
        let page = Function::InPage;
        assert_eq!(
            read(b"\x1b[;J\x1b[2;5J\x1b[2:1J\x1b[99999999999J\x1b[;2K"),
            [
                Some((page(InPage::ToEnd), vec![vec![0], vec![0]])),
                Some((page(InPage::All), vec![vec![2], vec![5]])),
                Some((page(InPage::All), vec![vec![2, 1]])),
                Some((page(InPage::Other(u32::MAX)), vec![vec![u32::MAX]])),
                Some((Function::InLine(InLine::ToEnd), vec![vec![0], vec![2]])),
            ]
        );
    }

    /// `?` の付いた消去は、守られた字を残す消去として届く。ED に足された値のうち、3 は同じに読み、22 は読まない。
    /// ほかの印や中間バイトの付いたものは、消去の命令にしない。
    #[test]
    fn marked_erasure_is_selective() {
        use Function::{SelectiveInLine as Line, SelectiveInPage as Page};
        let got = read(b"\x1b[?J\x1b[?2;1J\x1b[?3J\x1b[?22J\x1b[?1K\x1b[?3K");
        let functions: Vec<_> = got.into_iter().map(|c| c.expect("消去の命令").0).collect();
        assert_eq!(
            functions,
            [
                Page(InPage::ToEnd),
                Page(InPage::All),
                Page(InPage::SavedLines),
                Page(InPage::Other(22)),
                Line(InLine::FromStart),
                Line(InLine::Other(3)),
            ]
        );
        assert_eq!(
            read(b"\x1b[2$J\x1b[>K\x1b[?2X\x1b[?2$K"),
            [None, None, None, None]
        );
    }

    /// DECSCA の 1 だけが守り、0（省略）と 2 は守らない。定義に無い値は命令にしない。書き出しは読み戻せる。
    #[test]
    fn protection_values() {
        let got =
            |bytes: &[u8]| -> Vec<_> { read(bytes).into_iter().map(|c| c.map(|c| c.0)).collect() };
        let (on, off) = (
            Some(Function::Protect(true)),
            Some(Function::Protect(false)),
        );
        assert_eq!(
            got(b"\x1b[1\"q\x1b[\"q\x1b[0\"q\x1b[2;1\"q\x1b[3\"q\x1b[?1\"q"),
            [on, off, off, off, None, None]
        );
        assert_eq!(got(&bytes(|o| erase::write_protection(o, true))), [on]);
        assert_eq!(got(&bytes(|o| erase::write_protection(o, false))), [off]);
    }

    /// ECH の回数には先頭の値を使い、元の引数はそのまま残す。
    #[test]
    fn erase_characters_count_uses_first_value() {
        assert_eq!(
            read(b"\x1b[2;9X"),
            [Some((Function::Characters(2), vec![vec![2], vec![9]]))]
        );
    }

    /// 消す字の数を、ECH の書き方で書き出す。
    #[test]
    fn erase_characters_is_written() {
        assert_eq!(bytes(|o| erase::write_erase_characters(o, 3)), b"\x1b[3X");
    }
}
