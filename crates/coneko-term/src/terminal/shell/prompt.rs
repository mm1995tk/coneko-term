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
