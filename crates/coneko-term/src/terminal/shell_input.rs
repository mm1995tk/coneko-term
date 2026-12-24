//! シェルの入力の状態（OSC 133）: シェルが入力を受けている間か、`C` を一度でも出したかと、印を受け取って状態を
//! 進め、プロンプトの始まりの印を付けるかを決めること。印を画面の行に付けるのはプロトコル
//! （`crate::protocols::display::prompt`）と字の書き込み。

use terminal_control_functions::finalterm::PromptMark;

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
    /// OSC 133 の印を受け取って状態を進める。`A`・`B` で入力が始まり、`C`・`D` で終わる。カーソルのある行に
    /// プロンプトの始まりの印（幅が変わったときの組み直しに使う）を付けるなら真を返す。
    pub(crate) fn mark(&mut self, mark: PromptMark) -> bool {
        match mark {
            PromptMark::PromptStart => {
                self.input = true;
                return self.marks_output;
            }
            PromptMark::CommandStart => self.input = true,
            PromptMark::CommandExecuted => {
                self.input = false;
                self.marks_output = true;
            }
            PromptMark::CommandFinished => self.input = false,
        }
        false
    }

    /// シェルが入力を受けている間か。この間に字を書いた行には、入力の行の印を付ける。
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
    //! シェルの入力の状態の動き。端末や画面を作らずに確かめる。端末に OSC 133 を書いたときの動きは
    //! `tests/terminal/prompt.rs` にある。

    use super::*;

    #[test]
    fn default_is_not_taking_input() {
        let s = ShellInput::default();
        assert!(!s.is_taking_input());
        assert!(!s.marks_output());
    }

    #[test]
    fn prompt_start_and_command_start_begin_input() {
        for mark in [PromptMark::PromptStart, PromptMark::CommandStart] {
            let mut s = ShellInput::default();
            s.mark(mark);
            assert!(s.is_taking_input(), "{mark:?}");
        }
    }

    #[test]
    fn command_executed_ends_input_and_is_remembered() {
        let mut s = ShellInput::default();
        s.mark(PromptMark::PromptStart);
        assert!(!s.mark(PromptMark::CommandExecuted));
        assert!(!s.is_taking_input());
        assert!(s.marks_output());
    }

    #[test]
    fn command_finished_ends_input_without_marking_output() {
        let mut s = ShellInput::default();
        s.mark(PromptMark::PromptStart);
        assert!(!s.mark(PromptMark::CommandFinished));
        assert!(!s.is_taking_input());
        assert!(!s.marks_output());
    }

    #[test]
    fn prompt_start_marks_the_line_only_after_command_executed() {
        let mut s = ShellInput::default();
        // `C` を受け取る前の `A` は、行に印を付けない
        assert!(!s.mark(PromptMark::PromptStart));
        s.mark(PromptMark::CommandExecuted);
        s.mark(PromptMark::CommandFinished);
        assert!(s.mark(PromptMark::PromptStart));
        // `B` は、`C` の後でも行に印を付けない
        assert!(!s.mark(PromptMark::CommandStart));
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
