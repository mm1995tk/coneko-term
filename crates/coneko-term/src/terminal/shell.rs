//! シェルとプログラムの状態: シェル連携のプロンプトの印（OSC 133）と、プログラムの状態の記録（OSC 7501）。
//!
//! コーデックの `coneko_term_codec::command::shell`（`prompt`・`program_status`）に対応する。印と報告の
//! 読み方、問い合わせへの返答のバイト列はコーデックが受け持つ。ここは、印からシェルの入力の状態を進めて
//! 画面の行に印を付けることと、プログラムの状態の記録を持って変化をイベントにすることをする。
//!
//! 状態は端末本体の [`State`](super::state::State) が持つ（`shell_input`・`program_status`）。
//!
//! - [`shell_input`] は、シェルの入力の状態（[`ShellInput`](shell_input::ShellInput)）。画面には触らない。
//!   字を書くときに行に付ける印は [`super::text::text_writer`] が読む。
//! - [`prompt`] は、OSC 133 の実行（印の記録と、新しいプロンプトでの古い記録の削除）。
//! - [`program_status`] は、記録（id ごとに 1 つ）と OSC 7501 の実行、その公開 API。

pub(super) mod program_status;
#[cfg(test)]
mod program_status_tests;
pub(super) mod prompt;
#[cfg(test)]
mod prompt_tests;
pub(super) mod shell_input;
#[cfg(test)]
mod shell_input_tests;
