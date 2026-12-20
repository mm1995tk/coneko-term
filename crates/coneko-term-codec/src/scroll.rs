//! 画面のスクロールの命令。SU・SD（`CSI Pn S`・`CSI Pn T`）、DECSTBM（`CSI Pt;Pb r`）と、kitty の unscroll（`CSI Pn + T`）。
//!
//! 構文だけで決まること（機能・数と範囲の省略値）をここで読む。値の定義は `terminal-control-functions` の
//! ECMA-48・DEC・kitty のものを使う。スクロールの範囲（原点モードでの読み替えを含む）と、画面の大きさに
//! 合わせた範囲の丸め、戻せる行の数は端末本体が決める。

use crate::parser::Params;
use crate::sequence::{count, first_param, param, single_intermediate};
use terminal_control_functions::ecma48::{self, CsiKey};
use terminal_control_functions::{dec, kitty};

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
    /// SU（SCROLL UP、`CSI Pn S`）。Pn 行だけ上へスクロールする。数は省略か 0 なら 1。
    Up(u32),
    /// SD（SCROLL DOWN、`CSI Pn T`）。Pn 行だけ下へスクロールする。数は省略か 0 なら 1。
    Down(u32),
    /// DECSTBM（`CSI Pt;Pb r`）。スクロールの範囲を決める。
    SetRegion(Region),
    /// unscroll（`CSI Pn + T`）。Pn 行だけ下へスクロールし、空いた行にスクロールバックの行を戻す。
    /// 数は省略か 0 なら 1。
    Unscroll(u32),
}

/// DECSTBM が決める範囲。行は 1 から数える（原点モードでの読み替えの前）。
///
/// 範囲として成り立つか（上が下より前か）と、画面の大きさに合わせた丸めは、端末が決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    /// 上の行。省略か 0 なら 1。
    pub top: u32,
    /// 下の行。省略か 0 なら `None`（画面の最後の行）。
    pub bottom: Option<u32>,
}

impl Function {
    /// この操作のキー（印・中間バイト・終端バイト）。
    pub const fn key(self) -> CsiKey {
        match self {
            Function::Up(_) => ecma48::ControlSequence::Su.key(),
            Function::Down(_) => ecma48::ControlSequence::Sd.key(),
            Function::SetRegion(_) => dec::ControlSequence::Decstbm.key(),
            Function::Unscroll(_) => kitty::ControlSequence::Unscroll.key(),
        }
    }
}

/// CSI をスクロールの命令にする。そうでなければ `None`。
///
/// パラメーターが 2 つ以上の SU・SD・unscroll（`CSI 1;2 S`・`CSI 1;2 + T`）は `None`（端末は何もしない）。
/// DECSTBM は、最初の 2 つのパラメーターの最初の値を上と下にして、ほかは読み捨てる。
#[inline]
pub fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    let function = if let Some(f) = ecma48::ControlSequence::from_key(key) {
        match f {
            ecma48::ControlSequence::Su if params.len() <= 1 => Function::Up(count(params)),
            ecma48::ControlSequence::Sd if params.len() <= 1 => Function::Down(count(params)),
            _ => return None,
        }
    } else if dec::ControlSequence::from_key(key) == Some(dec::ControlSequence::Decstbm) {
        let value = |index| param(params, index).filter(|&v| v != 0);
        Function::SetRegion(Region {
            top: value(0).unwrap_or(1),
            bottom: value(1),
        })
    } else if kitty::ControlSequence::from_key(key) == Some(kitty::ControlSequence::Unscroll)
        && params.len() <= 1
    {
        Function::Unscroll(first_param(params).max(1))
    } else {
        return None;
    };
    Some(Command { function, params })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_up_and_down_values() {
        for (params, n) in crate::sequence::count_cases() {
            for (action, expected) in [(b'S', Function::Up(n)), (b'T', Function::Down(n))] {
                let cmd = from_csi(&params, b"", None, action);
                if params.len() > 1 {
                    assert_eq!(cmd, None);
                } else {
                    let cmd = cmd.unwrap();
                    assert_eq!(cmd.function, expected);
                    assert_eq!(cmd.params, &params);
                }
            }
        }
    }

    #[test]
    fn scroll_region_values() {
        type Case<'a> = (&'a [&'a [u32]], u32, Option<u32>);
        let cases: &[Case<'_>] = &[
            (&[], 1, None),
            (&[&[0], &[0]], 1, None),
            (&[&[3]], 3, None),
            (&[&[0], &[4]], 1, Some(4)),
            (&[&[2], &[5]], 2, Some(5)),
            (&[&[5], &[2]], 5, Some(2)),
            (&[&[2], &[0]], 2, None),
            (&[&[2], &[u32::MAX]], 2, Some(u32::MAX)),
            (&[&[2], &[5], &[7]], 2, Some(5)),
            (&[&[2, 9], &[5, 9]], 2, Some(5)),
        ];
        for &(groups, top, bottom) in cases {
            let params = Params::from_groups(groups);
            let cmd = from_csi(&params, b"", None, b'r').unwrap();
            assert_eq!(
                cmd.function,
                Function::SetRegion(Region { top, bottom }),
                "{groups:?}"
            );
            assert_eq!(cmd.params, &params);
        }
    }
}
