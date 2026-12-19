//! カーソルの命令。今はカーソルの保存と復元（DECSC・DECRC）だけ。
//!
//! 何を保存し戻すか（位置・属性・原点モード・文字集合の指定と選択など）は端末本体が決める。

use terminal_control_functions::dec::EscFinal;

/// カーソルの命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// DECSC（`ESC 7`）。カーソルと、それに付く状態を保存する。
    Save,
    /// DECRC（`ESC 8`）。[`Command::Save`] で保存したものを戻す。
    Restore,
}

/// ESC シーケンスをカーソルの命令にする。カーソルの命令でなければ `None`。
#[inline]
pub fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command> {
    if !intermediates.is_empty() {
        return None;
    }
    match EscFinal::from_byte(final_byte) {
        Some(EscFinal::Decsc) => Some(Command::Save),
        Some(EscFinal::Decrc) => Some(Command::Restore),
        _ => None,
    }
}
