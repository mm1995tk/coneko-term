//! 字を画面に書く処理と、REP で繰り返す直前の字。
//!
//! 字を書く処理は、端末の状態のうち画面・シェルの入力の状態・直前の字だけを借りる
//! （[`TextWriter`]）。画面は書き、シェルの入力の状態は読むだけ、直前の字は書く。

use crate::screen::Screen;
use crate::terminal::shell::shell_input::{LineMark, ShellInput};
use unicode_width::UnicodeWidthChar;

/// 直前に書いた字（REP で繰り返す）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::terminal) struct LastChar(Option<char>);

impl LastChar {
    /// 書いた字を覚える。
    fn remember(&mut self, c: char) {
        self.0 = Some(c);
    }

    /// 忘れる（RIS、OSC 66 の大きさを変えた字のあと）。
    pub(in crate::terminal) fn forget(&mut self) {
        self.0 = None;
    }

    /// REP で繰り返す字。幅 0 の字（結合文字など）は前の字に足されるだけなので、繰り返さない。
    pub(in crate::terminal) fn repeatable(&self) -> Option<char> {
        self.0.filter(|c| c.width() != Some(0))
    }
}

/// 画面の行に印を付ける。
pub(in crate::terminal) fn apply_line_mark(screen: &mut Screen, mark: LineMark) {
    match mark {
        LineMark::Input => screen.mark_input(),
        LineMark::PromptStart => screen.mark_prompt_start(),
    }
}

/// 字を書くときに借りる状態。
pub(in crate::terminal) struct TextWriter<'a> {
    pub(in crate::terminal) screen: &'a mut Screen,
    pub(in crate::terminal) shell: &'a ShellInput,
    pub(in crate::terminal) last: &'a mut LastChar,
}

impl TextWriter<'_> {
    /// 字を 1 つ書く。シェルが入力を受けている間なら行に印を付け、REP のために字を覚える。
    /// 文字集合の変換は済ませておくこと。
    pub(in crate::terminal) fn put(&mut self, c: char) {
        self.screen.print(c);
        if let Some(mark) = self.shell.line_mark_for_text() {
            apply_line_mark(self.screen, mark);
        }
        self.last.remember(c);
    }

    /// REP の繰り返しの 1 字を書く。今までどおり、行に印を付けず、直前の字も変えない。
    pub(in crate::terminal) fn repeat(&mut self, c: char) {
        self.screen.print(c);
    }
}
