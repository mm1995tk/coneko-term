//! 文字集合の状態: G0〜G3 に指定した文字集合と、GL に呼び出している枠。それと、書く字の置き換え。
//!
//! 値の定義は `terminal-control-functions` のもの（ECMA-35 の枠、文字集合の終端バイト）を使う。命令の読み取りは
//! プロトコル（`crate::protocols::display::text::charsets`）がする。置き換えは読み取り専用で、画面を用意せずに確かめられる。

use terminal_control_functions::charset::Charset94;
use terminal_control_functions::ecma35::GraphicSet;

/// 文字集合の指定と選択。既定値は G0〜G3 がすべて ASCII、GL は G0。DECSC は、この値をそのまま画面ごとに保存する
/// （端末の状態の `saved_charsets`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Charsets {
    /// G0〜G3 に指定した文字集合。
    sets: [Charset; 4],
    /// GL に呼び出している枠。
    gl: GraphicSet,
}

impl Default for Charsets {
    fn default() -> Charsets {
        Charsets {
            sets: [Charset::Ascii; 4],
            gl: GraphicSet::G0,
        }
    }
}

impl Charsets {
    /// 枠 `set` に 94 文字集合 `charset` を指定する。定義に無い文字集合（`None`）は ASCII として扱う。
    pub(crate) fn designate(&mut self, set: GraphicSet, charset: Option<Charset94>) {
        self.sets[graphic_set_index(set)] = Charset::from_designated(charset);
    }

    /// GL に枠 `set` を呼び出す。
    pub(crate) fn select(&mut self, set: GraphicSet) {
        self.gl = set;
    }

    /// 書く字を GL の文字集合で変換する。ASCII でない字は変換しない。
    pub(crate) fn map(&self, c: char) -> char {
        if c.is_ascii() {
            self.sets[graphic_set_index(self.gl)].map(c)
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

#[cfg(test)]
mod tests {
    use super::*;
    use terminal_control_functions::ecma48::LockingShift;

    /// 終端バイト `final_byte` の指定（定義に無い値は `None`）。
    fn charset(final_byte: u8) -> Option<Charset94> {
        Charset94::try_from(final_byte).ok()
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
        c.designate(GraphicSet::G0, charset(b'A'));
        assert_eq!(c.map('#'), '£');
        assert_eq!(c.map('q'), 'q');
    }

    #[test]
    fn dec_special_graphics() {
        let mut c = Charsets::default();
        c.designate(GraphicSet::G0, charset(b'0'));
        assert_eq!(c.map('q'), '─');
        assert_eq!(c.map('x'), '│');
        assert_eq!(c.map('A'), 'A');
    }

    #[test]
    fn unknown_final_byte_is_ascii() {
        let mut c = Charsets::default();
        c.designate(GraphicSet::G0, charset(b'A'));
        c.designate(GraphicSet::G0, charset(b'C'));
        assert_eq!(c.map('#'), '#');
    }

    #[test]
    fn select_g1_to_g3() {
        let mut c = Charsets::default();
        c.designate(GraphicSet::G1, charset(b'A'));
        c.designate(GraphicSet::G2, charset(b'0'));
        c.designate(GraphicSet::G3, charset(b'A'));
        // 指定しただけでは GL（G0）は変わらない
        assert_eq!(c.map('#'), '#');
        c.select(LockingShift::Ls1.invokes());
        assert_eq!(c.map('#'), '£');
        c.select(LockingShift::Ls2.invokes());
        assert_eq!(c.map('q'), '─');
        c.select(LockingShift::Ls3.invokes());
        assert_eq!(c.map('#'), '£');
        c.select(LockingShift::Ls0.invokes());
        assert_eq!(c.map('#'), '#');
    }

    #[test]
    fn non_ascii_is_not_mapped() {
        let mut c = Charsets::default();
        c.designate(GraphicSet::G0, charset(b'0'));
        assert_eq!(c.map('あ'), 'あ');
        assert_eq!(c.map('£'), '£');
    }
}
