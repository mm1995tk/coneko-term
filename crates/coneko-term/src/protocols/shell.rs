//! シェル: シェル連携のプロンプトの印（OSC 133）とシェルの入力の状態、プログラムの状態の報告（OSC 7501）。
//!
//! ここは、シェルの入力の状態（`ShellInput`）を持つ。OSC 133 の印を受け取って状態を進め、画面の行に付ける印
//! （`LineMark`）を決める。印を付けるのは [`crate::screen::Screen`] の行で、字を書くとき（端末の字の書き込み）と
//! OSC 133 の実行（`prompt::apply`）が `LineMark::apply` で付ける。
//!
//! 実行は、自分の状態と命令を受け取り、自分の出力（PTY へ返す返答、記録の変化 [`ProgramStatusChange`]）を返す。
//! 返答を出口に入れること、記録の変化をイベント（[`crate::Event::ProgramStatus`]）にすること、呼ぶ側への公開の
//! メソッド（[`crate::Terminal::program_status`] など）は端末（`crate::terminal`）がする。
//!
//! - `prompt` は、OSC 133 の読み書きと実行（印の記録 `apply` と、新しいプロンプトでの古い記録の削除 `drop_stale`）。
//! - `program_status` は、OSC 7501 の読み書き、記録（id ごとに 1 つ）と実行。

pub(crate) mod program_status;
pub(crate) mod prompt;

pub use program_status::{ProgramKind, ProgramState, ProgramStatus, ProgramStatusChange};

use crate::screen::Screen;
use prompt::PromptMark;

/// 画面の行に付ける印。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineMark {
    /// シェルが入力を受けている行（`Screen::mark_input`）。
    Input,
    /// プロンプトの始まりの行（`Screen::mark_prompt_start`）。幅が変わったときの組み直しに使う。
    PromptStart,
}

impl LineMark {
    /// 画面のカーソルのある行に印を付ける。
    pub(crate) fn apply(self, screen: &mut Screen) {
        match self {
            LineMark::Input => screen.mark_input(),
            LineMark::PromptStart => screen.mark_prompt_start(),
        }
    }
}

/// シェルの入力の状態。既定値は、入力を受けておらず、`C` もまだ受け取っていない。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ShellInput {
    /// シェルが入力を受けている間（OSC 133 の `A`・`B` から `C`・`D` まで）。この間に書いた行に印をつける。
    input: bool,
    /// シェルが OSC 133 の `C` を一度でも出したか。出していないシェル（`A` だけ、`A` と `D` だけ）では、入力の行と
    /// 出力の行を区別できないので、プロンプトの始まりの印をつけない（幅が変わっても、今まで通り組み直す）。
    marks_output: bool,
}

impl ShellInput {
    /// OSC 133 の印を受け取って状態を進め、カーソルのある行に付ける印を返す。`A`・`B` で入力が
    /// 始まり、`C`・`D` で終わる。
    fn mark(&mut self, mark: PromptMark) -> Option<LineMark> {
        match mark {
            PromptMark::PromptStart => {
                self.input = true;
                if self.marks_output {
                    return Some(LineMark::PromptStart);
                }
            }
            PromptMark::CommandStart => self.input = true,
            PromptMark::CommandExecuted => {
                self.input = false;
                self.marks_output = true;
            }
            PromptMark::CommandFinished => self.input = false,
        }
        None
    }

    /// 字を 1 つ書いたとき、その行に付ける印。
    pub(crate) fn line_mark_for_text(&self) -> Option<LineMark> {
        self.input.then_some(LineMark::Input)
    }

    /// シェルが入力を受けている間か（画面の書き出しが使う）。
    pub(crate) fn is_taking_input(&self) -> bool {
        self.input
    }

    /// シェルが `C` を一度でも出したか（画面の書き出しが使う）。
    pub(crate) fn marks_output(&self) -> bool {
        self.marks_output
    }

    /// 既定値に戻す（RIS）。
    pub(crate) fn reset(&mut self) {
        *self = ShellInput::default();
    }
}

#[cfg(test)]
mod tests {
    //! シェルの入力の状態（`ShellInput`）の動き。端末や画面を作らずに確かめる。

    use super::prompt::PromptMark;
    use super::{LineMark, ShellInput};

    #[test]
    fn default_is_not_taking_input() {
        let s = ShellInput::default();
        assert!(!s.is_taking_input());
        assert!(!s.marks_output());
        assert_eq!(s.line_mark_for_text(), None);
    }

    #[test]
    fn prompt_start_and_command_start_begin_input() {
        for mark in [PromptMark::PromptStart, PromptMark::CommandStart] {
            let mut s = ShellInput::default();
            s.mark(mark);
            assert!(s.is_taking_input(), "{mark:?}");
            assert_eq!(s.line_mark_for_text(), Some(LineMark::Input));
        }
    }

    #[test]
    fn command_executed_ends_input_and_is_remembered() {
        let mut s = ShellInput::default();
        s.mark(PromptMark::PromptStart);
        assert_eq!(s.mark(PromptMark::CommandExecuted), None);
        assert!(!s.is_taking_input());
        assert!(s.marks_output());
        assert_eq!(s.line_mark_for_text(), None);
    }

    #[test]
    fn command_finished_ends_input_without_marking_output() {
        let mut s = ShellInput::default();
        s.mark(PromptMark::PromptStart);
        assert_eq!(s.mark(PromptMark::CommandFinished), None);
        assert!(!s.is_taking_input());
        assert!(!s.marks_output());
    }

    #[test]
    fn prompt_start_marks_the_line_only_after_command_executed() {
        let mut s = ShellInput::default();
        // `C` を受け取る前の `A` は、行に印を付けない
        assert_eq!(s.mark(PromptMark::PromptStart), None);
        s.mark(PromptMark::CommandExecuted);
        s.mark(PromptMark::CommandFinished);
        assert_eq!(s.mark(PromptMark::PromptStart), Some(LineMark::PromptStart));
        // `B` は、`C` の後でも行に印を付けない
        assert_eq!(s.mark(PromptMark::CommandStart), None);
    }

    #[test]
    fn reset_returns_to_default() {
        let mut s = ShellInput::default();
        s.mark(PromptMark::CommandExecuted);
        s.mark(PromptMark::PromptStart);
        s.reset();
        assert_eq!(s, ShellInput::default());
    }
}
