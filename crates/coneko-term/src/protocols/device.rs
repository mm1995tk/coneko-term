//! 端末そのもの（装置の全体）への命令: BEL（呼ぶ側に知らせる）と RIS（端末を初期の状態に戻す）の読み取りと、
//! RIS の書き出し（画面の復元に使う）。
//!
//! 値の定義は `terminal-control-functions` の ECMA-48 のものを使う。BEL は画面にも状態にも触らず、入出力の係
//! （`crate::driver`）が [`crate::Event::Bell`] にする。RIS は端末の状態のすべてを初期に戻す（組み合わせた端末の状態
//! `crate::terminal::State::full_reset` と、入出力の係が持つやり取りの途中を捨てること）ので、どの組にも入れない。

use terminal_control_functions::ecma48::{IndependentControl, C0};

/// 端末そのものへの命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// BEL（0x07）。呼び出し元に知らせる。
    Bell,
    /// RIS（RESET TO INITIAL STATE、`ESC c`）。端末を初期の状態に戻す。
    FullReset,
}

/// ESC シーケンスを端末そのものへの命令にする（RIS）。そうでなければ `None`。
#[inline]
pub(crate) fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command> {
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
pub(crate) fn from_control(byte: u8) -> Option<Command> {
    match C0::try_from(byte).ok()? {
        C0::Bel => Some(Command::Bell),
        _ => None,
    }
}

/// RIS（`ESC c`）。
pub(crate) fn write_reset(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), u8::from(IndependentControl::Ris)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::{read_each, Sequence};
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

    /// RIS の書き出し。
    #[test]
    fn reset_is_written() {
        assert_eq!(bytes(write_reset), b"\x1bc");
    }
}
