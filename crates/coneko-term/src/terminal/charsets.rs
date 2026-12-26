//! 文字集合の状態: G0〜G3 に指定した文字集合と、GL に呼び出している枠。それと、書く字の置き換え。
//!
//! 値の定義は `terminal-specs` のもの（ECMA-35 の枠、ISO/IEC 646 と DEC の文字集合、登録簿の終端バイト）を使う。命令の読み取りは
//! プロトコル（`crate::protocols::display::text::charsets`）がする。置き換えは読み取り専用で、画面を用意せずに確かめられる。

use terminal_specs::registry;
use terminal_specs::spec::dec;
use terminal_specs::spec::ecma35::GraphicSet;
use terminal_specs::spec::iso646::{self, Byte94};

/// この端末が使い分ける 94 文字集合。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Charset {
    /// DEC Special Graphics。
    DecSpecialGraphics,

    /// イギリスの文字集合。
    Uk,

    /// ASCII。
    Ascii,
}

/// 指定の終端バイトを、それに当たる文字集合にする。使わない文字集合なら、元のバイトを返す。
impl TryFrom<u8> for Charset {
    type Error = u8;

    fn try_from(final_byte: u8) -> Result<Charset, u8> {
        match final_byte {
            dec::SPECIAL_GRAPHICS => Ok(Charset::DecSpecialGraphics),
            registry::UK => Ok(Charset::Uk),
            registry::ASCII => Ok(Charset::Ascii),
            _ => Err(final_byte),
        }
    }
}

/// 文字集合の指定と選択。既定値は G0〜G3 がすべて ASCII、GL は G0。DECSC は、この値をそのまま画面ごとに保存する
/// （端末の状態の `saved_charsets`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Charsets {
    /// G0 に指定した文字集合。
    g0: Charset,

    /// G1 に指定した文字集合。
    g1: Charset,

    /// G2 に指定した文字集合。
    g2: Charset,

    /// G3 に指定した文字集合。
    g3: Charset,

    /// GL に呼び出している枠。
    gl: GraphicSet,
}

impl Default for Charsets {
    fn default() -> Charsets {
        Charsets {
            g0: Charset::Ascii,
            g1: Charset::Ascii,
            g2: Charset::Ascii,
            g3: Charset::Ascii,
            gl: GraphicSet::G0,
        }
    }
}

impl Charsets {
    /// 枠 `set` に 94 文字集合 `charset` を指定する。定義に無い文字集合（`None`）は ASCII として扱う。
    pub(crate) fn designate(&mut self, set: GraphicSet, charset: Option<Charset>) {
        let designated = match set {
            GraphicSet::G0 => &mut self.g0,
            GraphicSet::G1 => &mut self.g1,
            GraphicSet::G2 => &mut self.g2,
            GraphicSet::G3 => &mut self.g3,
        };
        *designated = charset.unwrap_or(Charset::Ascii);
    }

    /// GL に枠 `set` を呼び出す。
    pub(crate) fn select(&mut self, set: GraphicSet) {
        self.gl = set;
    }

    /// 書く字を GL の文字集合で変換する。94 文字集合のバイトに当たらない字（空白、ASCII でない字など）は変換しない。
    pub(crate) fn map(&self, c: char) -> char {
        let Some(byte) = u8::try_from(c).ok().and_then(|b| Byte94::try_from(b).ok()) else {
            return c;
        };
        let charset = match self.gl {
            GraphicSet::G0 => self.g0,
            GraphicSet::G1 => self.g1,
            GraphicSet::G2 => self.g2,
            GraphicSet::G3 => self.g3,
        };
        match charset {
            Charset::DecSpecialGraphics => dec::special_graphics(byte),
            Charset::Uk => iso646::uk(byte),
            Charset::Ascii => iso646::ascii(byte),
        }
    }
}
