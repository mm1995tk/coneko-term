//! 端末が話すプロトコルごとの部品。公開しない。
//!
//! 各プロトコル（キー入力・マウス・画像・シェル・色・通知・クリップボード・drag and drop・ファイル転送）は、
//! 命令の型と読み書き、自分の状態と実行を持つ。端末の本体（[`crate::terminal`]）は使わない。使う側に見せる
//! 型は、端末の本体がプロトコルのモジュールごと選んで出し、crate の根（`lib.rs`）がそれを公開する。
//! このファイルは状態を持たず、子の宣言と説明だけを持つ（置き方の決まりの例外）。

pub mod clipboard;
pub mod color;
pub mod dnd;
pub mod file_transfer;
pub mod graphics;
pub mod keyboard;
pub mod mouse;
pub mod notification;
pub mod shell;
