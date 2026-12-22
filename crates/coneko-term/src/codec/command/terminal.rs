//! 端末そのものへの命令（BEL・RIS・DECALN）。
//!
//! 何が初期化されるか（画面・文字集合・モード・画像・通知など）と、BEL をどう知らせるかは端末本体が決める。

use terminal_control_functions::dec::HashFinal;
use terminal_control_functions::ecma48::{IndependentControl, C0};

/// 端末そのものへの命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// BEL（0x07）。呼び出し元に知らせる。
    Bell,
    /// RIS（RESET TO INITIAL STATE、`ESC c`）。端末を初期の状態に戻す。
    FullReset,
    /// DECALN（`ESC # 8`）。画面を `E` で埋める（画面の位置合わせの試験）。
    AlignmentTest,
}

/// ESC シーケンスを端末そのものへの命令にする。そうでなければ `None`。
#[inline]
pub fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command> {
    match intermediates {
        [] => match IndependentControl::try_from(final_byte).ok()? {
            IndependentControl::Ris => Some(Command::FullReset),
            _ => None,
        },
        &[HashFinal::INTERMEDIATE] => match HashFinal::try_from(final_byte).ok()? {
            HashFinal::Decaln => Some(Command::AlignmentTest),
        },
        _ => None,
    }
}

/// C0 の制御を端末そのものへの命令にする（BEL）。ほかの制御なら `None`。
#[inline]
pub fn from_control(byte: u8) -> Option<Command> {
    match C0::try_from(byte).ok()? {
        C0::Bel => Some(Command::Bell),
        _ => None,
    }
}

/// RIS（`ESC c`）。
pub fn write_reset(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), u8::from(IndependentControl::Ris)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::decode::testing::{bytes, decode_all_splits, Ev};

    /// ESC 命令と制御文字を混ぜ、リセット、画面調整、ベルが入力順に届くかを見る。
    #[test]
    fn terminal_commands() {
        assert_eq!(
            decode_all_splits(b"\x1bc\x1b#8\x07"),
            vec![
                Ev::Terminal(Command::FullReset),
                Ev::Terminal(Command::AlignmentTest),
                Ev::Terminal(Command::Bell),
            ]
        );
    }

    /// RIS の書き出し。
    #[test]
    fn reset_is_written() {
        assert_eq!(bytes(write_reset), b"\x1bc");
    }
}
