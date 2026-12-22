//! 端末が受け取る命令の読み取りと、端末から送る返答・報告や画面の復元に使う命令の書き出し。
//!
//! 受信した命令の型は各機能のモジュールに置き、まとめた [`crate::terminal::decode::Command`] は
//! [`crate::terminal::decode`] に置く。送信時は呼び出し側が各機能の書き出し関数に値を渡す。
//! 例えばマウスの操作をアプリに報告するときは、端末本体が [`input::mouse::Report`] を組み立てて
//! [`input::mouse::write_report`] を呼ぶ。送信専用のマウス報告は `Command` に含めない。
//!
//! - 画面操作は [`screen`]、文字は [`text`]、色は [`colour`]、画像は [`graphics`] で扱う。
//! - キーボードとマウスは [`input`]、データの転送は [`transfer`]、シェル連携は [`shell`]、窓の操作と通知は [`window`] で扱う。
//! - モードの切り替えや保存は [`mode`]、端末への問い合わせと返答は [`report`]、ベルやリセットは [`terminal`] で扱う。
//!
//! 画面の復元では、端末本体の `Terminal::serialize` が選んだ命令を 1 つずつバイト列にする。
//! 例えば端末本体のカーソルの `write_motion`（`terminal/screen_ops/cursor.rs`）は、指定された移動だけを
//! 出力バッファーの末尾に書き足す。

pub mod colour;
pub mod graphics;
pub mod input;
pub mod mode;
pub mod report;
pub mod screen;
pub mod shell;
pub mod terminal;
pub mod text;
pub mod transfer;
pub mod window;
