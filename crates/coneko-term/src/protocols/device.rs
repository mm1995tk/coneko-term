//! 端末そのもの（装置の全体）への命令: BEL（呼ぶ側に知らせる）・RIS（端末を初期の状態に戻す）・DECSTR（画面の内容を
//! 残して、設定を初期に戻す）の読み取りと、DECSTR の実行、RIS の書き出し（画面の復元に使う）。
//!
//! 値の定義は `terminal-control-functions` の ECMA-48 と DEC のものを使う。BEL は画面にも状態にも触らず、入出力の係
//! （`crate::driver`）が [`crate::Event::Bell`] にする。RIS は端末の状態のすべてを初期に戻す（組み合わせた端末の状態
//! `crate::terminal::State::full_reset` と、入出力の係が持つやり取りの途中を捨てること）ので、どの組にも入れない。

use crate::terminal::charsets::Charsets;
use crate::terminal::modes::Modes;
use crate::terminal::screen::Screen;
use crate::vt::parser::Params;
use crate::vt::sequence::single_intermediate;
use terminal_control_functions::dec;
use terminal_control_functions::ecma48::{CsiKey, IndependentControl, C0};

/// 端末そのものへの命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command<'a> {
    /// BEL（0x07）。呼び出し元に知らせる。
    Bell,
    /// RIS（RESET TO INITIAL STATE、`ESC c`）。端末を初期の状態に戻す。
    FullReset,
    /// DECSTR（SOFT TERMINAL RESET、`CSI ! p`）。端末の設定を初期に戻す（[`soft_reset`]）。
    SoftReset {
        /// 書かれたままのパラメーター（元の構文に戻すため。使わない）。
        params: &'a Params,
    },
}

/// ESC シーケンスを端末そのものへの命令にする（RIS）。そうでなければ `None`。
#[inline]
pub(crate) fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command<'static>> {
    if !intermediates.is_empty() {
        return None;
    }
    match IndependentControl::try_from(final_byte).ok()? {
        IndependentControl::Ris => Some(Command::FullReset),
        _ => None,
    }
}

/// C0 の制御を端末そのものへの命令にする（BEL）。ほかの制御なら `None`。
#[inline]
pub(crate) fn from_control(byte: u8) -> Option<Command<'static>> {
    match C0::try_from(byte).ok()? {
        C0::Bel => Some(Command::Bell),
        _ => None,
    }
}

/// CSI を端末そのものへの命令にする（DECSTR）。そうでなければ `None`。
#[inline]
pub(crate) fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    match dec::ControlSequence::from_key(key)? {
        dec::ControlSequence::Decstr => Some(Command::SoftReset { params }),
        _ => None,
    }
}

/// DECSTR。画面が持つ設定（`Screen::soft_reset`）・モード（`Modes::soft_reset`）・文字集合を初期に戻す。
///
/// 戻すものは xterm.js 6.0.0 に合わせる（xterm.js に無いクリップボードの貼り付けイベント 5522 は、bracketed paste と
/// 同じに戻す）。画面とスクロールバックの内容・カーソルの位置・タブ位置・色・プログラムの状態の記録（OSC 7501）など、
/// ほかは変えない。保存したカーソルを消すので、いっしょに保存した文字集合も意味を持たなくなる。
pub(crate) fn soft_reset(modes: &mut Modes, screen: &mut Screen, charsets: &mut Charsets) {
    screen.soft_reset();
    modes.soft_reset();
    *charsets = Charsets::default();
}

/// RIS（`ESC c`）。
pub(crate) fn write_reset(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), u8::from(IndependentControl::Ris)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::{read_csi, read_each, Sequence};
    use crate::vt::sequence::bytes;

    /// ESC 命令と制御文字を混ぜ、リセットとベルが入力順に届き、ほかの ESC（DECALN）は受けないかを見る。
    #[test]
    fn terminal_commands() {
        let got = read_each(b"\x1bc\x1b#8\x07", |s| match s {
            Sequence::Esc {
                intermediates,
                final_byte,
            } => from_esc(intermediates, final_byte),
            Sequence::Execute(byte) => from_control(byte),
            other => panic!("{other:?}"),
        });
        assert_eq!(got, [Some(Command::FullReset), None, Some(Command::Bell)]);
    }

    /// DECSTR は `CSI ! p` だけ。同じ終端の DECRQM（`$`）などは受けない。
    #[test]
    fn soft_reset_is_read() {
        let got = read_csi(b"\x1b[!p\x1b[1!p\x1b[$p\x1b[?!p\x1b[p", |p, i, m, a| {
            matches!(from_csi(p, i, m, a), Some(Command::SoftReset { .. }))
        });
        assert_eq!(got, [true, true, false, false, false]);
    }

    /// RIS の書き出し。
    #[test]
    fn reset_is_written() {
        assert_eq!(bytes(write_reset), b"\x1bc");
    }
}
