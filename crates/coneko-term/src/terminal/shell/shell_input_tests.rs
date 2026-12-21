//! シェルの入力の状態（`ShellInput`）の動き。端末や画面を作らずに確かめる。

use super::shell_input::{LineMark, ShellInput};
use coneko_term_codec::command::shell::prompt::PromptMark;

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
