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
    pub fn charset(self) -> Option<Charset94> {
        Charset94::try_from(self.final_byte).ok()
    }
}

/// ESC シーケンスを文字集合の命令にする。文字集合の命令でなければ `None`。
///
/// 中間バイトが 94 文字集合の指定のもの 1 つだけなら、終端バイトが何でも [`Command::Designate`] にする。
/// 中間バイトが 2 つ以上の指定（`ESC ( % 5` など）と、96 文字集合の指定（`ESC - A` など）は `None`。
#[inline]
pub fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command> {
    match intermediates {
        [] => {
            LockingShift::from_independent_control(IndependentControl::try_from(final_byte).ok()?)
                .map(Command::Select)
        }
        &[designator] => GraphicSet::from_designator_94(designator)
            .map(|set| Command::Designate(Designation { set, final_byte })),
        _ => None,
    }
}

/// C0 の制御を文字集合の命令にする（SI・SO）。ほかの制御なら `None`。
#[inline]
pub fn from_control(byte: u8) -> Option<Command> {
    LockingShift::from_c0(C0::try_from(byte).ok()?).map(Command::Select)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::command::terminal;
    use crate::codec::command::text::charset;
    use crate::terminal::decode::testing::{decode_all_splits, Ev};

    fn designate(set: GraphicSet, final_byte: u8) -> Ev {
        Ev::Charset(charset::Command::Designate(Designation { set, final_byte }))
    }

    fn select(shift: LockingShift) -> Ev {
        Ev::Charset(charset::Command::Select(shift))
    }

    /// G1 の文字集合を指定してから SO・SI で使用枠を切り替える。
    /// 間にある文字と切り替えの順序を保つ。
    #[test]
    fn designation_and_shift_controls() {
        assert_eq!(
            decode_all_splits(b"\x1b)0\x0ex\x0fx"),
            vec![
                designate(GraphicSet::G1, b'0'),
                select(LockingShift::Ls1),
                Ev::Print('x'),
                select(LockingShift::Ls0),
                Ev::Print('x'),
            ]
        );
    }

    /// ESC の中間バイトで指定先の枠が決まる。
    /// 連続する指定でも、各枠と終端バイトの組が入れ替わらない。
    #[test]
    fn designation_to_each_set() {
        assert_eq!(
            decode_all_splits(b"\x1b(B\x1b)A\x1b*0\x1b+B"),
            vec![
                designate(GraphicSet::G0, b'B'),
                designate(GraphicSet::G1, b'A'),
                designate(GraphicSet::G2, b'0'),
                designate(GraphicSet::G3, b'B'),
            ]
        );
    }

    /// 未知の文字集合でも指定の構文は成立する。
    /// 呼び出し側が判断できるよう、枠と未知の終端バイトを渡す。
    #[test]
    fn unsupported_designation_keeps_final_byte() {
        assert_eq!(
            decode_all_splits(b"\x1b(C\x1b)Z"),
            vec![
                designate(GraphicSet::G0, b'C'),
                designate(GraphicSet::G1, b'Z')
            ]
        );
    }

    /// 未対応の文字集合指定を生の ESC として渡し、直後の画面調整命令は通常どおり認識する。
    #[test]
    fn other_designations_stay_raw() {
        // 中間バイトが 2 つの指定と、96 文字集合の指定は、型を割り当てない
        assert_eq!(
            decode_all_splits(b"\x1b(%5\x1b-A\x1b#8"),
            vec![
                Ev::Esc(b"(%".to_vec(), b'5'),
                Ev::Esc(b"-".to_vec(), b'A'),
                Ev::Terminal(terminal::Command::AlignmentTest),
            ]
        );
    }

    /// ESC で使用枠を切り替えた直後のリセットが、文字集合の命令に吸収されない。
    #[test]
    fn locking_shifts_by_escape() {
        assert_eq!(
            decode_all_splits(b"\x1bn\x1bo\x1bc"),
            vec![
                select(LockingShift::Ls2),
                select(LockingShift::Ls3),
                Ev::Terminal(terminal::Command::FullReset),
            ]
        );
    }
}
