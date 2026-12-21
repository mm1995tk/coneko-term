//! 端末のバイト列と型付き命令の変換（コーデック）。
//!
//! バイト列の構文解析、型付き命令への変換、返答や復元用のバイト列の生成を受け持つ。
//! 画面の状態や描画には依存せず、命令を実行しない（実行は端末本体 `coneko-term` が受け持つ）。
//!
//! - [`support`] は VT の構文解析（[`support::parser`]）とペイロードの読み書き（[`support::base64`]）を提供する。
//! - [`command`] は受信したバイト列を [`command::Command`] に変換し、送信用の返答や報告をバイト列に書き出す。
//! - [`restore`] は、画面の復元（端末本体の `Terminal::serialize`）に使う命令の書き出し。
//!
//! 守ること:
//! - 依存してよいのは外部規格の定義 `terminal-control-functions` だけ。端末本体・WASM のバインディング・ブラウザーに依存しない。
//! - 規格の値を自前で持たず、`terminal-control-functions` のものを使う。再公開するときは必要な型だけにし、crate を丸ごと再公開しない。
#![warn(missing_docs)]

pub mod command;
pub mod restore;
pub mod support;
