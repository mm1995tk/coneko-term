//! シェルとプログラムの状態: シェル連携のプロンプトの印（OSC 133）と、プログラムの状態の報告（OSC 7501）。
//!
//! 各機能のファイルが、命令の読み方と返答のバイト列、実行をまとめて持つ。印からシェルの入力の状態を進めて
//! 画面の行に印を付けることと、プログラムの状態の記録を持って変化をイベントにすることをする。
//!
//! 状態は端末本体の [`State`](super::state::State) が持つ（`shell_input`・`program_status`）。
//!
//! - [`shell_input`] は、シェルの入力の状態（[`ShellInput`](shell_input::ShellInput)）。画面には触らない。
//!   字を書くときに行に付ける印は [`super::text::text_writer`] が読む。
//! - [`prompt`] は、OSC 133 の読み書きと実行（印の記録と、新しいプロンプトでの古い記録の削除）。
//! - [`program_status`] は、OSC 7501 の読み書き、記録（id ごとに 1 つ）と実行、その公開 API。

pub(super) mod program_status;
pub(super) mod prompt;
pub(super) mod shell_input;
