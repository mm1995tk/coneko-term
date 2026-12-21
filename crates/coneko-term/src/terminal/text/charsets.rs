//! 文字集合の状態: G0〜G3 に指定した文字集合、GL に呼び出している枠、DECSC で保存した組。
//!
//! 指定・選択の命令を受け取って状態を変え、書く字を GL の文字集合で変換する。変換は読み取り専用で、
//! 画面を用意せずに確かめられる。

use coneko_term_codec::command::text::charset::{self, Charset94, GraphicSet};

/// 文字集合の状態。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::terminal) struct Charsets {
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
    /// 指定（枠に文字集合を入れる）か選択（GL に呼び出す枠を変える）をする。
    pub(in crate::terminal) fn apply(&mut self, command: charset::Command) {
        match command {
            charset::Command::Designate(d) => {
                self.active.sets[graphic_set_index(d.set)] = Charset::from_designated(d.charset());
            }
            charset::Command::Select(shift) => self.active.gl = shift.invokes(),
        }
    }

    /// 今の指定と選択を保存する（DECSC）。
    pub(in crate::terminal) fn save(&mut self) {
        self.saved = Some(self.active);
    }

    /// 保存した指定と選択に戻す（DECRC）。保存が無ければ既定値に戻す。
    pub(in crate::terminal) fn restore(&mut self) {
        self.active = self.saved.unwrap_or_default();
    }

    /// 既定値に戻し、保存も消す（RIS）。
    pub(in crate::terminal) fn reset(&mut self) {
        *self = Charsets::default();
    }

    /// 書く字を GL の文字集合で変換する。ASCII でない字は変換しない。
    pub(in crate::terminal) fn map(&self, c: char) -> char {
        if c.is_ascii() {
            self.active.sets[graphic_set_index(self.active.gl)].map(c)
        } else {
            c
        }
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
