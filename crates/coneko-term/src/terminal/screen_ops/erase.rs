//! 行・画面・文字の消去の命令（ED・EL・ECH）の読み取りと書き出し、その実行。
//!
//! 値の定義は `terminal-control-functions` のもの（ECMA-48 の ED・EL と、xterm・kitty が足した ED の値）を使う。
//! 省略の値・定義に無い値の扱いは読み取り（[`from_csi`]）で決める。実行は値を読み直さない。
//! 消す範囲と操作の順序は [`erase_plan`] が決める（画面の大きさとカーソルの位置だけを見る）。実行は計画を
//! 画面に当てる。

use super::erase_plan;
use crate::screen::Screen;
use crate::support::vt::parser::Params;
use crate::support::vt::sequence::{count, write_csi};
use crate::support::work;
use crate::support::work::WorkMeter;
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

/// CSI を消去の命令にする。ED・EL・ECH でなければ `None`。
///
/// 私用の印も中間バイトも無いものだけを受ける（`CSI ? Ps J` の DECSED などは `None`）。値は最初の
/// パラメーターの最初の値で、パラメーターが無ければ 0（ECH の数は、無いか 0 なら 1）。2 つ目以降のパラメーターとサブパラメーターは使わない。
#[inline]
pub(in crate::terminal) fn from_csi<'a>(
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

/// ECH（`CSI n X`）。
pub(in crate::terminal) fn write_erase_characters(out: &mut Vec<u8>, n: u32) {
    write_csi(out, ControlSequence::Ech.key(), [u64::from(n)]);
}

/// ED・EL・ECH。追加のカーソルを消した数を、仕事量（`work`）に数える。
pub(in crate::terminal) fn erase(screen: &mut Screen, work: &mut WorkMeter, command: Command<'_>) {
    match command.function {
        Function::InPage(range) => {
            let plan = erase_plan::in_page(range, plan_cursor(screen), plan_size(screen));
            run(screen, work, plan);
        }
        Function::InLine(range) => {
            let plan = erase_plan::in_line(range, plan_cursor(screen), plan_size(screen));
            run(screen, work, plan);
        }
        Function::Characters(n) => {
            let c = screen.cursor();
            screen.erase_cells(c.y, c.x, c.x.saturating_add(n as usize));
        }
    }
}

fn plan_cursor(screen: &Screen) -> erase_plan::Cursor {
    let c = screen.cursor();
    erase_plan::Cursor { x: c.x, y: c.y }
}

fn plan_size(screen: &Screen) -> erase_plan::Size {
    erase_plan::Size {
        rows: screen.rows(),
        cols: screen.cols(),
    }
}

/// 消す計画を反映する。追加のカーソルを消すときは、消す数を仕事量に数える。
fn run(screen: &mut Screen, work: &mut WorkMeter, plan: erase_plan::Plan) {
    if plan.clear_extra_cursors {
        work.charge(work::cells(screen.extra_cursors.len()));
        screen.extra_cursors.clear();
    }
    erase_plan::apply(&plan, screen);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::decode::testing::{bytes, decode_all_splits, Ev};
    use crate::terminal::screen_ops::erase;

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

    fn erase_ev(function: Function, params: &[&[u32]]) -> Ev {
        Ev::Erase {
            function,
            params: params.iter().map(|p| p.to_vec()).collect(),
        }
    }

    /// 同じ引数 2 を渡しても、終端が J なら画面全体、K なら行全体の消去として届く。
    #[test]
    fn page_and_line_erasure_are_distinct() {
        assert_eq!(
            decode_all_splits(b"\x1b[2J\x1b[2K"),
            vec![
                erase_ev(Function::InPage(InPage::All), &[&[2]]),
                erase_ev(Function::InLine(InLine::All), &[&[2]])
            ]
        );
    }

    /// 消去範囲には最初の値だけを使い、パーサーが読んだ空欄やサブパラメーターも命令に残す。
    #[test]
    fn erase_uses_first_value_and_keeps_params() {
        let page = Function::InPage;
        assert_eq!(
            decode_all_splits(b"\x1b[;J\x1b[2;5J\x1b[2:1J\x1b[99999999999J\x1b[;2K"),
            vec![
                erase_ev(page(InPage::ToEnd), &[&[0], &[0]]),
                erase_ev(page(InPage::All), &[&[2], &[5]]),
                erase_ev(page(InPage::All), &[&[2, 1]]),
                erase_ev(page(InPage::Other(u32::MAX)), &[&[u32::MAX]]),
                erase_ev(Function::InLine(InLine::ToEnd), &[&[0], &[2]]),
            ]
        );
    }

    /// 私用の印や中間バイトを含む消去命令を、通常の行・画面消去に誤分類しない。
    #[test]
    fn erase_with_marker_or_intermediate_stays_raw() {
        let csi = |params: Vec<Vec<u32>>, inter: &[u8], marker, action| Ev::Csi {
            params,
            inter: inter.to_vec(),
            marker,
            action,
        };
        assert_eq!(
            decode_all_splits(b"\x1b[?2J\x1b[?2K\x1b[2$J\x1b[>K"),
            vec![
                csi(vec![vec![2]], b"", Some(b'?'), b'J'),
                csi(vec![vec![2]], b"", Some(b'?'), b'K'),
                csi(vec![vec![2]], b"$", None, b'J'),
                csi(vec![], b"", Some(b'>'), b'K'),
            ]
        );
    }

    /// ECH の回数には先頭の値を使い、元の引数はそのまま残す。
    #[test]
    fn erase_characters_count_uses_first_value() {
        assert_eq!(
            decode_all_splits(b"\x1b[2;9X"),
            vec![erase_ev(Function::Characters(2), &[&[2], &[9]])]
        );
    }

    /// 消す字の数を、ECH の書き方で書き出す。
    #[test]
    fn erase_characters_is_written() {
        assert_eq!(bytes(|o| erase::write_erase_characters(o, 3)), b"\x1b[3X");
    }
}
