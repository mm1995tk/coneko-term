//! 画面のスクロールの命令。SU・SD（`CSI Pn S`・`CSI Pn T`）、DECSTBM（`CSI Pt;Pb r`）と、kitty の unscroll（`CSI Pn + T`）。
//!
//! 構文だけで決まること（機能・数と範囲の省略値）をここで読む。値の定義は `terminal-control-functions` の
//! ECMA-48・DEC・kitty のものを使う。スクロールの範囲（原点モードでの読み替えを含む）と、画面の大きさに
//! 合わせた範囲の丸め、戻せる行の数は端末本体が決める。

use crate::vt::parser::Params;
use crate::vt::sequence::{count, first_param, param, single_intermediate, write_csi};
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

/// DECSTBM（`CSI 上 ; 下 r`）。行は 1 から数える。
pub fn write_scroll_region(out: &mut Vec<u8>, top: u32, bottom: u32) {
    write_csi(
        out,
        dec::ControlSequence::Decstbm.key(),
        [u64::from(top), u64::from(bottom)],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::command::screen::scroll;
    use crate::terminal::decode::testing::{bytes, decode_all_splits, ps, raw_csi, Ev};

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

    /// 中間バイト + を含む T を通常の下スクロールと区別し、不正な引数や印がある場合は生の CSI に残す。
    #[test]
    fn unscroll_commands() {
        use scroll::Function::Unscroll;
        assert_eq!(
            decode_all_splits(b"\x1b[+T\x1b[0+T\x1b[5:1+T\x1b[1;2+T\x1b[1$T\x1b[?1+T"),
            vec![
                Ev::Scroll {
                    function: Unscroll(1),
                    params: vec![],
                },
                Ev::Scroll {
                    function: Unscroll(1),
                    params: ps(&[&[0]]),
                },
                Ev::Scroll {
                    function: Unscroll(5),
                    params: ps(&[&[5, 1]]),
                },
                raw_csi(&[&[1], &[2]], b"+", None, b'T'),
                raw_csi(&[&[1]], b"$", None, b'T'),
                raw_csi(&[&[1]], b"+", Some(b'?'), b'T'),
            ]
        );
    }

    /// 空欄も一つの引数に数える。
    /// 複数の引数を持つ SU・SD・unscroll を誤って実行可能な命令にしない。
    #[test]
    fn scroll_with_more_than_one_param_stays_raw() {
        assert_eq!(
            decode_all_splits(b"\x1b[2;9S\x1b[1;2T\x1b[;S\x1b[5;T\x1b[1;2+T"),
            vec![
                raw_csi(&[&[2], &[9]], b"", None, b'S'),
                raw_csi(&[&[1], &[2]], b"", None, b'T'),
                raw_csi(&[&[0], &[0]], b"", None, b'S'),
                raw_csi(&[&[5], &[0]], b"", None, b'T'),
                raw_csi(&[&[1], &[2]], b"+", None, b'T'),
            ]
        );
    }

    /// 回数の書き方を変えながら SU・SD を続けて送る。
    /// 先頭の値を回数として扱い、元の引数は命令ごとにそのまま残す。
    #[test]
    fn scroll_counts_route_by_final_byte() {
        use scroll::Function as S;
        assert_eq!(
            decode_all_splits(b"\x1b[5:7S\x1b[3T"),
            vec![
                Ev::Scroll {
                    function: S::Up(5),
                    params: ps(&[&[5, 7]])
                },
                Ev::Scroll {
                    function: S::Down(3),
                    params: ps(&[&[3]])
                },
            ]
        );
    }

    /// 空欄を含む領域指定で、命令が自分の引数をそのまま受け取る。
    #[test]
    fn region_keeps_its_parameters() {
        assert_eq!(
            decode_all_splits(b"\x1b[;4r"),
            vec![Ev::Scroll {
                function: scroll::Function::SetRegion(scroll::Region {
                    top: 1,
                    bottom: Some(4)
                }),
                params: ps(&[&[0], &[4]])
            }]
        );
    }

    /// スクロール領域を DECSTBM で書き出す。
    #[test]
    fn scroll_region_is_written() {
        assert_eq!(
            bytes(|o| scroll::write_scroll_region(o, 2, 5)),
            b"\x1b[2;5r"
        );
    }
}
