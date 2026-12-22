//! タブ位置の命令（HTS・TBC）の読み取りと書き出し、その実行。
//!
//! 読み取りは、構文だけで決まること（機能・消し方の値）を読む。タブ位置と初期のタブ位置は画面が持ち、
//! 実行は画面のタブ位置を置き、消す。タブ位置への移動（HT・CHT・CBT）は [`super::cursor`]。

use crate::screen::Screen;
use crate::support::vt::parser::Params;
use crate::support::vt::sequence::{first_param, write_csi};
use terminal_control_functions::ecma48::{self, ControlSequence, CsiKey, C0, C1};

/// タブ位置の命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command<'a> {
    /// HTS（CHARACTER TABULATION SET、`ESC H`）。今の位置にタブ位置を置く。
    Set,
    /// TBC（TABULATION CLEAR、`CSI Ps g`）。タブ位置を消す。
    Clear(Clear<'a>),
}

/// TBC 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clear<'a> {
    /// 何を消すか。値の解釈はここで済んでいる。
    pub scope: Scope,
    /// 元のパラメーター。省略と明示の `0` などの書き方の違いを、構文に戻せるように残す。
    ///
    /// 値の解釈は [`Clear::scope`] で済んでいるので、端末は読み直さない。
    pub params: &'a Params,
}

/// TBC で消すタブ位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// 省略か 0。今の位置のタブ位置。
    AtCursor,
    /// 3。すべてのタブ位置。
    All,
    /// 定義に無い値、または端末が扱わない値（`CSI 2 g` など）。そのままの数を持つ。端末は何もしない。
    Other(u32),
}

impl Scope {
    fn from_number(n: u32) -> Self {
        match ecma48::TabulationClear::try_from(n) {
            Ok(ecma48::TabulationClear::CharacterAtActivePosition) => Self::AtCursor,
            Ok(ecma48::TabulationClear::AllCharacter) => Self::All,
            Err(n) => Self::Other(n),
        }
    }
}

/// ESC シーケンスをタブ位置の命令にする。HTS でなければ `None`。
#[inline]
pub(in crate::terminal) fn from_esc(
    intermediates: &[u8],
    final_byte: u8,
) -> Option<Command<'static>> {
    if !intermediates.is_empty() {
        return None;
    }
    match C1::from_esc_final(final_byte) {
        Some(C1::Hts) => Some(Command::Set),
        _ => None,
    }
}

/// CSI をタブ位置の命令にする。TBC でなければ `None`。
///
/// 私用の印も中間バイトも無いものだけを受ける。値は最初のパラメーターの最初の値で、パラメーターが無ければ 0。
/// 2 つ目以降のパラメーターとサブパラメーターは使わない。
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
    match ControlSequence::from_key(CsiKey::new(None, None, action))? {
        ControlSequence::Tbc => Some(Command::Clear(Clear {
            scope: Scope::from_number(first_param(params)),
            params,
        })),
        _ => None,
    }
}

/// TBC で、タブ位置を全部消す（`CSI 3 g`）。
pub(in crate::terminal) fn write_clear_all_tabs(out: &mut Vec<u8>) {
    write_csi(
        out,
        ControlSequence::Tbc.key(),
        [u64::from(u32::from(ecma48::TabulationClear::AllCharacter))],
    );
}

/// HTS（`ESC H`）。いまの列をタブ位置にする。
pub(in crate::terminal) fn write_tab_set(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), C1::Hts.esc_final()]);
}

/// HTS・TBC。タブ位置は画面が持つ。
pub(in crate::terminal) fn tab_stops(screen: &mut Screen, command: Command<'_>) {
    match command {
        Command::Set => screen.set_tab_stop(),
        Command::Clear(clear) => match clear.scope {
            Scope::AtCursor => screen.clear_tab_stop(),
            Scope::All => screen.clear_all_tab_stops(),
            Scope::Other(_) => {}
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::decode::testing::{bytes, decode_all_splits, ps, Ev, TabOp};
    use crate::terminal::screen_ops::tab;

    #[test]
    fn tab_stop_commands() {
        use Scope::*;
        let check = |groups: &[&[u32]], expected| {
            let params = Params::from_groups(groups);
            let Some(Command::Clear(clear)) = from_csi(&params, b"", None, b'g') else {
                panic!("{groups:?}")
            };
            assert_eq!(clear.scope, expected);
            assert_eq!(clear.params, &params);
        };
        check(&[], AtCursor);
        check(&[&[0]], AtCursor);
        check(&[&[3]], All);
        for n in [1, 2, 4, 5, 99, u32::MAX] {
            check(&[&[n]], Other(n));
        }
        check(&[&[3], &[1]], All);
        check(&[&[0, 3]], AtCursor);
        check(&[&[0], &[3]], AtCursor);
    }

    /// タブ消去の命令が、自分の引数をそのまま受け取る。
    #[test]
    fn clear_keeps_its_parameters() {
        assert_eq!(
            decode_all_splits(b"\x1b[3g"),
            vec![Ev::Tab {
                op: TabOp::Clear(tab::Scope::All),
                params: ps(&[&[3]])
            }]
        );
    }

    /// HTS（`ESC H`）がタブ位置の設定として届く。
    #[test]
    fn set_by_escape() {
        assert_eq!(
            decode_all_splits(b"\x1bH"),
            vec![Ev::Tab {
                op: TabOp::Set,
                params: vec![]
            }]
        );
    }

    /// タブ位置の消去と設定の書き出し。
    #[test]
    fn tab_stops_are_written() {
        assert_eq!(bytes(tab::write_clear_all_tabs), b"\x1b[3g");
        assert_eq!(bytes(tab::write_tab_set), b"\x1bH");
    }
}
