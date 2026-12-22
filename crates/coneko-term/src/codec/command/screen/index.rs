//! 行送りの命令（IND・NEL・RI と、LF・VT・FF）。
//!
//! 行の移動と、スクロール範囲の端での画面のスクロールは端末本体が決める。LF・VT・FF で行頭へも動くかどうか
//! （改行のモード LNM）も端末本体が決める。この命令は、モードを参照せずに渡す。

use terminal_control_functions::dec;
use terminal_control_functions::ecma48::{C0, C1};

/// 行送りの命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// IND（INDEX、`ESC D`）。1 行下へ。下端ならスクロール。
    Index,
    /// NEL（NEXT LINE、`ESC E`）。行頭へ動かして、1 行下へ。下端ならスクロール。
    NextLine,
    /// RI（REVERSE LINE FEED、`ESC M`）。1 行上へ。上端なら逆向きにスクロール。
    ReverseIndex,
    /// LF・VT・FF。端末は IND と同じに行を送り、改行のモード（LNM）なら行頭へも動かす。
    LineFeed(Control),
}

/// [`Command::LineFeed`] の元の制御文字。端末の扱いはどれも同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// LF（0x0A）。
    Lf,
    /// VT（0x0B）。
    Vt,
    /// FF（0x0C）。
    Ff,
}

/// ESC シーケンスを行送りの命令にする。そうでなければ `None`。
#[inline]
pub fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command> {
    if !intermediates.is_empty() {
        return None;
    }
    if dec::C1::from_esc_final(final_byte) == Some(dec::C1::Ind) {
        return Some(Command::Index);
    }
    match C1::from_esc_final(final_byte)? {
        C1::Nel => Some(Command::NextLine),
        C1::Ri => Some(Command::ReverseIndex),
        _ => None,
    }
}

/// C0 の制御を行送りの命令にする（LF・VT・FF）。ほかの制御なら `None`。
#[inline]
pub fn from_control(byte: u8) -> Option<Command> {
    match C0::try_from(byte).ok()? {
        C0::Lf => Some(Command::LineFeed(Control::Lf)),
        C0::Vt => Some(Command::LineFeed(Control::Vt)),
        C0::Ff => Some(Command::LineFeed(Control::Ff)),
        _ => None,
    }
}

/// CR LF。
pub fn write_line_break(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Cr), u8::from(C0::Lf)]);
}

/// LF。
pub fn write_line_feed(out: &mut Vec<u8>) {
    out.push(u8::from(C0::Lf));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::decode::testing::{bytes, decode_all_splits, Ev};

    /// ESC 命令と制御文字を混ぜ、行送りの命令が入力順に届くかを見る。
    #[test]
    fn index_commands() {
        use Command as I;
        assert_eq!(
            decode_all_splits(b"\x1bD\x1bE\x1bM\x0a\x0b\x0c"),
            vec![
                Ev::Index(I::Index),
                Ev::Index(I::NextLine),
                Ev::Index(I::ReverseIndex),
                Ev::Index(I::LineFeed(Control::Lf)),
                Ev::Index(I::LineFeed(Control::Vt)),
                Ev::Index(I::LineFeed(Control::Ff)),
            ]
        );
    }

    /// 改行の書き出しで CR と LF を区別する。
    #[test]
    fn line_breaks_are_written() {
        assert_eq!(bytes(write_line_break), b"\r\n");
        assert_eq!(bytes(write_line_feed), b"\n");
    }
}
