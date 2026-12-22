//! 端末のバイト列と型付き命令の変換（コーデック）。
//!
//! バイト列の構文解析、型付き命令への変換、返答や復元用のバイト列の生成を受け持つ。
//! 画面の状態や描画には依存せず、命令を実行しない（実行は [`crate::terminal`] が受け持つ）。
//!
//! もとは別の crate `coneko-term-codec` だった。機能ごとにまとめ直す途中で（Issue #318）、ここはいずれ
//! パーサーなどの共通部品（`vt`）と各機能のファイルに分かれて無くなる。
//!
//! - [`support`] は VT の構文解析（[`support::parser`]）とペイロードの読み書き（[`support::base64`]）を提供する。
//! - [`command`] は受信したバイト列を [`command::Command`] に変換し、送信用の返答や報告をバイト列に書き出す。
//!   画面の復元に使う命令も機能ごとに書き出す。復元の対象と順序は端末本体の `Terminal::serialize` が決める。
//!
//! 守ること:
//! - 使ってよいのは、このモジュールの中と外部規格の定義 `terminal-control-functions` だけ。端末本体のほかのモジュールを使わない
//!   （`scripts/check-crate-deps.mjs` が検査する）。
//! - 規格の値を自前で持たず、`terminal-control-functions` のものを使う。再公開するときは必要な型だけにし、crate を丸ごと再公開しない。

pub mod command;
pub mod support;
