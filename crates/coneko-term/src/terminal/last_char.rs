//! 直前に書いた字（[`LastChar`]）。REP（`crate::protocols::display::text::print`）が繰り返す。

use unicode_width::UnicodeWidthChar;

/// 直前に書いた字（REP で繰り返す）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LastChar(Option<char>);

impl LastChar {
    /// 書いた字を覚える。
    #[inline]
    pub(crate) fn remember(&mut self, c: char) {
        self.0 = Some(c);
    }

    /// 忘れる（RIS、OSC 66 の大きさを変えた字のあと）。
    pub(crate) fn forget(&mut self) {
        self.0 = None;
    }

    /// REP で繰り返す字。幅 0 の字（結合文字など）は前の字に足されるだけなので、繰り返さない。
    pub(crate) fn repeatable(&self) -> Option<char> {
        self.0.filter(|c| c.width() != Some(0))
    }
}
