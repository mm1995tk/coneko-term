//! 文字集合: 指定（G0〜G3 に入れる）と使用枠の選択（GL に呼び出す枠を選ぶ）の命令の読み取りと、その状態
//! （G0〜G3 に指定した文字集合、GL に呼び出している枠、DECSC で保存した組）。
//!
//! 値の定義は `terminal-control-functions` のもの（ECMA-35 の枠と指定、ECMA-48 の locking shift、
//! 文字集合の終端バイト）を使う。指定・選択の命令を受け取って状態を変え、書く字を GL の文字集合で変換する。
//! 変換は読み取り専用で、画面を用意せずに確かめられる。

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
pub(crate) fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command> {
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
pub(crate) fn from_control(byte: u8) -> Option<Command> {
    LockingShift::from_c0(C0::try_from(byte).ok()?).map(Command::Select)
}

/// 文字集合の状態。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Charsets {
    /// 今の指定と選択。
    active: Shifts,
    /// DECSC で保存した組。保存が無ければ `None`。
    saved: Option<Shifts>,
}

/// 指定と選択の組。既定値は G0〜G3 がすべて ASCII、GL は G0。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shifts {
    /// G0〜G3 に指定した文字集合。
    sets: [Charset; 4],
    /// GL に呼び出している枠。
    gl: GraphicSet,
}

impl Default for Shifts {
    fn default() -> Shifts {
        Shifts {
            sets: [Charset::Ascii; 4],
            gl: GraphicSet::G0,
        }
    }
}

impl Charsets {
    /// 今の指定と選択を保存する（DECSC）。
    pub(crate) fn save(&mut self) {
        self.saved = Some(self.active);
    }

    /// 保存した指定と選択に戻す（DECRC）。保存が無ければ既定値に戻す。
    pub(crate) fn restore(&mut self) {
        self.active = self.saved.unwrap_or_default();
    }

    /// 既定値に戻し、保存も消す（RIS）。
    pub(crate) fn reset(&mut self) {
        *self = Charsets::default();
    }

    /// 書く字を GL の文字集合で変換する。ASCII でない字は変換しない。
    pub(crate) fn map(&self, c: char) -> char {
        if c.is_ascii() {
            self.active.sets[graphic_set_index(self.active.gl)].map(c)
        } else {
            c
        }
    }
}

/// 指定（枠に文字集合を入れる）か選択（GL に呼び出す枠を変える）をする。
pub(crate) fn apply(charsets: &mut Charsets, command: Command) {
    match command {
        Command::Designate(d) => {
            charsets.active.sets[graphic_set_index(d.set)] = Charset::from_designated(d.charset());
        }
        Command::Select(shift) => charsets.active.gl = shift.invokes(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Charset {
    Ascii,
    Uk,
    DecSpecial,
}

/// 枠 G0〜G3 の、`Shifts::sets` の添字。
fn graphic_set_index(set: GraphicSet) -> usize {
    match set {
        GraphicSet::G0 => 0,
        GraphicSet::G1 => 1,
        GraphicSet::G2 => 2,
        GraphicSet::G3 => 3,
    }
}

impl Charset {
    /// 定義にない文字集合を指定されたときは ASCII として扱う。
    fn from_designated(charset: Option<Charset94>) -> Charset {
        match charset {
            Some(Charset94::DecSpecialGraphics) => Charset::DecSpecial,
            Some(Charset94::Uk) => Charset::Uk,
            Some(Charset94::Ascii) | None => Charset::Ascii,
        }
    }

    fn map(self, c: char) -> char {
        match self {
            Charset::Ascii => c,
            Charset::Uk => {
                if c == '#' {
                    '£'
                } else {
                    c
                }
            }
            Charset::DecSpecial => match c {
                '_' => ' ',
                '`' => '◆',
                'a' => '▒',
                'b' => '␉',
                'c' => '␌',
                'd' => '␍',
                'e' => '␊',
                'f' => '°',
                'g' => '±',
                'h' => '␤',
                'i' => '␋',
                'j' => '┘',
                'k' => '┐',
                'l' => '┌',
                'm' => '└',
                'n' => '┼',
                'o' => '⎺',
                'p' => '⎻',
                'q' => '─',
                'r' => '⎼',
                's' => '⎽',
                't' => '├',
                'u' => '┤',
                'v' => '┴',
                'w' => '┬',
                'x' => '│',
                'y' => '≤',
                'z' => '≥',
                '{' => 'π',
                '|' => '≠',
                '}' => '£',
                '~' => '·',
                _ => c,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::{read_each, Sequence};

    /// パーサーが分けたもの 1 つずつを、文字集合の命令として読む。字やほかの命令は `None`。
    fn read(bytes: &[u8]) -> Vec<Option<Command>> {
        read_each(bytes, |s| match s {
            Sequence::Execute(byte) => from_control(byte),
            Sequence::Esc {
                intermediates,
                final_byte,
            } => from_esc(intermediates, final_byte),
            _ => None,
        })
    }

    fn designate_ev(set: GraphicSet, final_byte: u8) -> Option<Command> {
        Some(Command::Designate(Designation { set, final_byte }))
    }

    fn select_ev(shift: LockingShift) -> Option<Command> {
        Some(Command::Select(shift))
    }

    /// G1 の文字集合を指定してから SO・SI で使用枠を切り替える。
    /// 間にある文字と切り替えの順序を保つ。
    #[test]
    fn designation_and_shift_controls() {
        assert_eq!(
            read(b"\x1b)0\x0ex\x0fx"),
            [
                designate_ev(GraphicSet::G1, b'0'),
                select_ev(LockingShift::Ls1),
                None,
                select_ev(LockingShift::Ls0),
                None,
            ]
        );
    }

    /// ESC の中間バイトで指定先の枠が決まる。
    /// 連続する指定でも、各枠と終端バイトの組が入れ替わらない。
    #[test]
    fn designation_to_each_set() {
        assert_eq!(
            read(b"\x1b(B\x1b)A\x1b*0\x1b+B"),
            [
                designate_ev(GraphicSet::G0, b'B'),
                designate_ev(GraphicSet::G1, b'A'),
                designate_ev(GraphicSet::G2, b'0'),
                designate_ev(GraphicSet::G3, b'B'),
            ]
        );
    }

    /// 未知の文字集合でも指定の構文は成立する。
    /// 呼び出し側が判断できるよう、枠と未知の終端バイトを渡す。
    #[test]
    fn unsupported_designation_keeps_final_byte() {
        assert_eq!(
            read(b"\x1b(C\x1b)Z"),
            [
                designate_ev(GraphicSet::G0, b'C'),
                designate_ev(GraphicSet::G1, b'Z')
            ]
        );
    }

    /// 未対応の文字集合指定と、直後の画面調整命令（DECALN）を、文字集合の命令にしない。
    #[test]
    fn other_designations_stay_raw() {
        // 中間バイトが 2 つの指定と、96 文字集合の指定は、型を割り当てない
        assert_eq!(read(b"\x1b(%5\x1b-A\x1b#8"), [None, None, None]);
    }

    /// ESC で使用枠を切り替えた直後のリセットが、文字集合の命令に吸収されない。
    #[test]
    fn locking_shifts_by_escape() {
        assert_eq!(
            read(b"\x1bn\x1bo\x1bc"),
            [
                select_ev(LockingShift::Ls2),
                select_ev(LockingShift::Ls3),
                None
            ]
        );
    }

    // ---- 文字集合の状態（`Charsets`）の動き。端末や画面を作らずに確かめる ----

    fn designate(set: GraphicSet, final_byte: u8) -> Command {
        Command::Designate(Designation { set, final_byte })
    }

    #[test]
    fn default_is_ascii() {
        let c = Charsets::default();
        assert_eq!(c.map('#'), '#');
        assert_eq!(c.map('q'), 'q');
    }

    #[test]
    fn uk_maps_only_hash() {
        let mut c = Charsets::default();
        apply(&mut c, designate(GraphicSet::G0, b'A'));
        assert_eq!(c.map('#'), '£');
        assert_eq!(c.map('q'), 'q');
    }

    #[test]
    fn dec_special_graphics() {
        let mut c = Charsets::default();
        apply(&mut c, designate(GraphicSet::G0, b'0'));
        assert_eq!(c.map('q'), '─');
        assert_eq!(c.map('x'), '│');
        assert_eq!(c.map('A'), 'A');
    }

    #[test]
    fn unknown_final_byte_is_ascii() {
        let mut c = Charsets::default();
        apply(&mut c, designate(GraphicSet::G0, b'A'));
        apply(&mut c, designate(GraphicSet::G0, b'C'));
        assert_eq!(c.map('#'), '#');
    }

    #[test]
    fn select_g1_to_g3() {
        let mut c = Charsets::default();
        apply(&mut c, designate(GraphicSet::G1, b'A'));
        apply(&mut c, designate(GraphicSet::G2, b'0'));
        apply(&mut c, designate(GraphicSet::G3, b'A'));
        // 指定しただけでは GL（G0）は変わらない
        assert_eq!(c.map('#'), '#');
        apply(&mut c, Command::Select(LockingShift::Ls1));
        assert_eq!(c.map('#'), '£');
        apply(&mut c, Command::Select(LockingShift::Ls2));
        assert_eq!(c.map('q'), '─');
        apply(&mut c, Command::Select(LockingShift::Ls3));
        assert_eq!(c.map('#'), '£');
        apply(&mut c, Command::Select(LockingShift::Ls0));
        assert_eq!(c.map('#'), '#');
    }

    #[test]
    fn non_ascii_is_not_mapped() {
        let mut c = Charsets::default();
        apply(&mut c, designate(GraphicSet::G0, b'0'));
        assert_eq!(c.map('あ'), 'あ');
        assert_eq!(c.map('£'), '£');
    }

    #[test]
    fn save_and_restore() {
        let mut c = Charsets::default();
        apply(&mut c, designate(GraphicSet::G1, b'0'));
        apply(&mut c, Command::Select(LockingShift::Ls1));
        c.save();
        apply(&mut c, designate(GraphicSet::G1, b'B'));
        apply(&mut c, Command::Select(LockingShift::Ls0));
        assert_eq!(c.map('q'), 'q');
        c.restore();
        assert_eq!(c.map('q'), '─');
        // 保存は復元しても残る
        apply(&mut c, Command::Select(LockingShift::Ls0));
        c.restore();
        assert_eq!(c.map('q'), '─');
    }

    #[test]
    fn restore_without_save_is_default() {
        let mut c = Charsets::default();
        apply(&mut c, designate(GraphicSet::G0, b'0'));
        apply(&mut c, designate(GraphicSet::G1, b'A'));
        apply(&mut c, Command::Select(LockingShift::Ls1));
        c.restore();
        assert_eq!(c, Charsets::default());
    }

    #[test]
    fn reset_clears_saved() {
        let mut c = Charsets::default();
        apply(&mut c, designate(GraphicSet::G0, b'0'));
        c.save();
        c.reset();
        assert_eq!(c, Charsets::default());
        // 保存も消えているので、復元しても既定値のまま
        c.restore();
        assert_eq!(c.map('q'), 'q');
    }
}
