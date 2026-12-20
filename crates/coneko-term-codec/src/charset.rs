//! 文字集合の指定（G0〜G3 に入れる）と、使用枠の選択（GL に呼び出す枠を選ぶ）。
//!
//! 値の定義は `terminal-control-functions` のもの（ECMA-35 の枠と指定、ECMA-48 の locking shift、
//! 文字集合の終端バイト）を使う。文字の置き換えと、指定・選択の状態は端末本体が持つ。

pub use terminal_control_functions::charset::Charset94;
pub use terminal_control_functions::ecma35::GraphicSet;
pub use terminal_control_functions::ecma48::LockingShift;

use terminal_control_functions::ecma48::{IndependentControl, C0};

/// 文字集合の命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// 枠に 94 文字集合を指定する（`ESC ( F`・`ESC ) F`・`ESC * F`・`ESC + F`）。
    Designate(Designation),
    /// GL に呼び出す枠を選ぶ（SI・SO・`ESC n`・`ESC o`）。
    Select(LockingShift),
}

/// 94 文字集合の指定 1 つ。終端バイトは、定義に無い値でもそのまま持つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Designation {
    /// 指定する枠。
    pub set: GraphicSet,
    /// 指定の終端バイト F。
    pub final_byte: u8,
}

impl Designation {
    /// 指定する文字集合。終端バイトが定義に無い値なら `None`（扱いは使う側が決める）。
    pub const fn charset(self) -> Option<Charset94> {
        Charset94::from_final(self.final_byte)
    }
}

/// ESC シーケンスを文字集合の命令にする。文字集合の命令でなければ `None`。
///
/// 中間バイトが 94 文字集合の指定のもの 1 つだけなら、終端バイトが何でも [`Command::Designate`] にする。
/// 中間バイトが 2 つ以上の指定（`ESC ( % 5` など）と、96 文字集合の指定（`ESC - A` など）は `None`。
#[inline]
pub fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command> {
    match intermediates {
        [] => match IndependentControl::from_byte(final_byte) {
            Some(control) => LockingShift::from_independent_control(control).map(Command::Select),
            None => None,
        },
        &[designator] => GraphicSet::from_designator_94(designator)
            .map(|set| Command::Designate(Designation { set, final_byte })),
        _ => None,
    }
}

/// C0 の制御を文字集合の命令にする（SI・SO）。ほかの制御なら `None`。
#[inline]
pub fn from_control(byte: u8) -> Option<Command> {
    match C0::from_byte(byte) {
        Some(c0) => LockingShift::from_c0(c0).map(Command::Select),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn designated_charset() {
        for (set, final_byte, expected) in [
            (GraphicSet::G1, b'0', Some(Charset94::DecSpecialGraphics)),
            (GraphicSet::G0, b'A', Some(Charset94::Uk)),
            (GraphicSet::G0, b'B', Some(Charset94::Ascii)),
            (GraphicSet::G0, b'C', None),
        ] {
            assert_eq!(Designation { set, final_byte }.charset(), expected);
        }
    }
}
