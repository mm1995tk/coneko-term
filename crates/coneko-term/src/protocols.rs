//! 端末が話すプロトコルごとの部品。公開しない。
//!
//! 各プロトコル（キー入力・マウス・貼り付け・画像・シェルのプロンプトの印・プログラムの状態・色・通知・クリップボード・
//! drag and drop・ファイル転送・文字・モード・問い合わせ・窓・追加のカーソル・画面の編集）は、命令の型と読み書き、自分の状態と実行を持つ。端末の本体（[`crate::terminal`]）は
//! 使わず、ほかのプロトコルも使わない（例外なし。2 つのプロトコルが共有する値、たとえばマウスの報告のモードは `terminal-control-functions` に置く）。
//! 「何が起きたか」を自分の出力の型で返し、それをほかのプロトコルの呼び出しに変えるのは端末の本体。使う側に見せる型は、端末の本体が選んで出し、crate の根（`lib.rs`）がそれを公開する。
//! このファイルは状態を持たず、子の宣言と説明だけを持つ（置き方の決まりの例外）。
//!
//! `pub mod` のものは、端末の本体がモジュールごと使う側に見せる。`pub(crate) mod` のものは、端末の本体だけが
//! 使う（[`modes::Modes`] と [`program_status`] の記録の型だけは、端末の本体が型を選んで出す）。

pub mod clipboard;
pub mod color;
pub mod dnd;
pub(crate) mod editing;
pub mod file_transfer;
pub mod graphics;
pub mod keyboard;
pub(crate) mod modes;
pub mod mouse;
pub(crate) mod multi_cursor;
pub mod notification;
pub(crate) mod paste;
pub(crate) mod program_status;
pub(crate) mod prompt;
pub(crate) mod report;
pub(crate) mod text;
pub(crate) mod window;
