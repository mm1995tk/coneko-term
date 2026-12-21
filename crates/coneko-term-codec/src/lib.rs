//! 端末のバイト列と型付き命令の変換（コーデック）。
//!
//! バイト列の構文解析、型付き命令への変換、返答や復元用のバイト列の生成を受け持つ。
//! 画面の状態や描画には依存せず、命令を実行しない（実行は端末本体 `coneko-term` が受け持つ）。
//!
//! - [`support`] は VT の構文解析（[`support::parser`]）とペイロードの読み書き（[`support::base64`]）を提供する。
//! - [`command`] は解析結果を型付きの命令（[`command::Command`]）にして、1 つずつ渡す入口。
//!   画面操作（[`command::screen`]）、文字（[`command::text`]）、色（[`command::colour`]）、画像（[`command::graphics`]）の命令を含む。
//! - [`terminal`] は、端末そのものの命令（BEL・RIS・DECALN）。
//! - [`prompt`] は、シェル連携のプロンプトの印（OSC 133）。
//! - [`report`] は、端末への問い合わせ（DA・DSR・DECRQM）と、その返答の書き出し。
//! - [`mode`] は、モードの切り替えと保存・復元の命令と、モードの番号の表。
//! - [`keyboard`] は、kitty のキーボードのフラグの命令と、問い合わせの返答の書き出し。
//! - [`mouse`] は、マウスの報告の書き出し（命令ではなく、端末が送る報告）。
//! - [`clipboard`] は、クリップボードの命令（OSC 52・5522）と、その返答の書き出し。
//! - [`notification`] は、kitty の通知の命令（OSC 99）と、その返答の書き出し。
//! - [`title`] は、窓の題名とアイコンの名前の命令（OSC 0・1・2）。
//! - [`pointer_shape`] は、kitty のポインターの形の命令（OSC 22）と、問い合わせの返答の書き出し。
//! - [`program_status`] は、プログラムの状態の報告の命令（OSC 7501）と、問い合わせの返答の書き出し。
//! - [`dnd`] は、kitty のドラッグとドロップの命令（OSC 72）と、PTY へ出すパケットの書き出し。
//! - [`file_transfer`] は、kitty のファイルの転送の命令（OSC 5113）と、返事の書き出し。
//! - [`restore`] は、画面の復元（端末本体の `Terminal::serialize`）に使う命令の書き出し。
//!
//! 守ること:
//! - 依存してよいのは外部規格の定義 `terminal-control-functions` だけ。端末本体・WASM のバインディング・ブラウザーに依存しない。
//! - 規格の値を自前で持たず、`terminal-control-functions` のものを使う。再公開するときは必要な型だけにし、crate を丸ごと再公開しない。
#![warn(missing_docs)]

pub mod clipboard;
pub mod command;
pub mod dnd;
pub mod file_transfer;
pub mod keyboard;
pub mod mode;
pub mod mouse;
pub mod notification;
pub mod pointer_shape;
pub mod program_status;
pub mod prompt;
pub mod report;
pub mod restore;
pub mod support;
pub mod terminal;
pub mod title;
