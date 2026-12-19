//! 端末のバイト列と型付き命令の変換（コーデック）。
//!
//! バイト列の構文解析、型付き命令への変換、返答や復元用のバイト列の生成を受け持つ。
//! 画面の状態や描画には依存せず、命令を実行しない（実行は端末本体 `coneko-term` が受け持つ）。
//!
//! - [`parser`]: VT のパーサー。バイト列を、字と制御シーケンスに分ける。
//! - [`command`]: パーサーが分けたものを型付きの命令（[`command::Command`]）にして、1 つずつ渡す入口。
//! - [`charset`] は、文字集合の指定と使用枠の選択の命令。
//! - [`cursor`] は、カーソルの命令（保存と復元）。
//!
//! 守ること:
//! - 依存してよいのは外部規格の定義 `terminal-control-functions` だけ。端末本体・WASM のバインディング・ブラウザーに依存しない。
//! - 規格の値を自前で持たず、`terminal-control-functions` のものを使う。再公開するときは必要な型だけにし、crate を丸ごと再公開しない。
//!   今は例外が 1 つある: [`parser`] の状態機械のバイトの値（ESC・CAN・SUB・BEL、`[` `]` `P` `_` `X` `^`、
//!   中間バイト・パラメーター・終端バイトの範囲など）はリテラルのまま。#193 で規格定義のものに置き換える。
#![warn(missing_docs)]

pub mod charset;
pub mod command;
pub mod cursor;
pub mod parser;

#[cfg(test)]
mod test_inputs;
