//! シェル連携のプロンプトの印（OSC 133）の実行。
//!
//! 状態の進め方は [`super::shell_input`] にある（画面には触らない）。ここは、印を記録して行に付けることと、
//! 新しいプロンプトで古いプログラムの状態の記録を消すことをする。

use super::program_status::{self, Records};
use super::shell_input::ShellInput;
use crate::screen::Screen;
use crate::terminal::outbox::Outbox;
use crate::terminal::text::text_writer;
use coneko_term_codec::command::shell::prompt::{self, PromptMark};

/// 印を見て、シェルが入力を受けている間かどうかを覚え、カーソルのある行に印を付ける。呼ぶ側が 133 を拾う
/// （`register_osc`）ときも、これは呼ぶ。`A`・`B` で始まり、`C`・`D` で終わる。
pub(in crate::terminal) fn mark(
    shell: &mut ShellInput,
    screen: &mut Screen,
    command: prompt::Command<'_>,
) {
    if let Some(mark) = command.mark {
        if let Some(line) = shell.mark(mark) {
            text_writer::apply_line_mark(screen, line);
        }
    }
}

/// 呼ぶ側が 133 を拾わないときの処理。新しいシェルのプロンプト（`A`）なら、動いている・待っている状態の
/// 記録は、もう古いので消す。
pub(in crate::terminal) fn prompt(
    records: &mut Records,
    outbox: &mut Outbox,
    command: prompt::Command<'_>,
) {
    if command.mark == Some(PromptMark::PromptStart) {
        program_status::drop_running(records, outbox);
    }
}

#[cfg(test)]
mod tests {
    //! リセットでプロンプトの印（行の `prompt`）を忘れるかの検査。行の印は公開しないため、ここで確かめる。
    //! OSC 133 のほかの動きは `tests/terminal/prompt.rs` にある。

    use crate::terminal::*;

    fn term(rows: usize, cols: usize) -> Terminal {
        Terminal::new(rows, cols)
    }

    fn w(t: &mut Terminal, s: &str) {
        t.write(s.as_bytes());
    }

    // ---- リセットのあと ----

    /// OSC 133 の `C` を受け取らせ、入力中にしてから、`reset` で初期状態へ戻す。
    fn shell_state_after(reset: impl Fn(&mut Terminal)) -> Terminal {
        let mut t = term(5, 10);
        w(
            &mut t,
            "\x1b]133;A\x07$ \x1b]133;C\x07\r\n\x1b]133;D\x07\x1b]133;A\x07\x1b]133;B\x07",
        );
        reset(&mut t);
        t
    }

    fn ris(t: &mut Terminal) {
        w(t, "\x1bc");
    }

    #[test]
    fn reset_forgets_that_the_shell_marks_output() {
        for reset in [ris, Terminal::reset] {
            let mut t = shell_state_after(reset);
            w(&mut t, "\x1b]133;A\x07$ ");
            assert!(!t.screen().row(0).prompt);
            let s = String::from_utf8(t.serialize(0)).unwrap();
            assert!(!s.contains("133;C"), "{s:?}");
        }
    }
}
