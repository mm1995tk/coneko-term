//! 画面のスクロールの命令。今は kitty の unscroll（`CSI Pn + T`）だけ。
//!
//! SU・SD（`CSI Pn S`・`CSI Pn T`）は、まだ型を割り当てていない（#209 でここに足す）。値の定義は
//! `terminal-control-functions` の `kitty` のものを使う。スクロールの範囲と、戻せる行の数は端末本体が決める。

use crate::parser::Params;
use crate::sequence::{first_param, single_intermediate};
use terminal_control_functions::ecma48::CsiKey;
use terminal_control_functions::kitty::ControlSequence;

/// スクロールの命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 何をするか。
    pub function: Function,
    /// 書かれたままのパラメーター（元の構文に戻すため）。
    pub params: &'a Params,
}

/// スクロールの操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// unscroll（`CSI Pn + T`）。Pn 行だけ下へスクロールし、空いた行にスクロールバックの行を戻す。
    /// 数は省略か 0 なら 1。
    Unscroll(u32),
}

impl Function {
    /// この操作のキー（印・中間バイト・終端バイト）。
    pub const fn key(self) -> CsiKey {
        match self {
            Function::Unscroll(_) => ControlSequence::Unscroll.key(),
        }
    }
}

/// CSI をスクロールの命令にする。そうでなければ `None`。
///
/// パラメーターが 2 つ以上のもの（`CSI 1;2 + T`）は `None`（端末は何もしない）。
#[inline]
pub fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    match ControlSequence::from_key(key)? {
        ControlSequence::Unscroll if params.len() <= 1 => Some(Command {
            function: Function::Unscroll(first_param(params).max(1)),
            params,
        }),
        _ => None,
    }
}
