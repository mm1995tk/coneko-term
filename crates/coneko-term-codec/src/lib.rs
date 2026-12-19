//! 端末のバイト列と型付き命令の変換（コーデック）。
//!
//! バイト列の構文解析、型付き命令への変換、返答や復元用のバイト列の生成を受け持つ。
//! 画面の状態や描画には依存せず、命令を実行しない（実行は端末本体 `coneko-term` が受け持つ）。
//!
//! - [`parser`]: VT のパーサー。バイト列を、字と制御シーケンスに分ける。
//! - [`command`]: パーサーが分けたものを型付きの命令（[`command::Command`]）にして、1 つずつ渡す入口。
//! - [`charset`] は、文字集合の指定と使用枠の選択の命令。
//! - [`cursor`] は、カーソルの命令（保存と復元、移動と位置指定、形）。
//! - [`index`] は、行送りの命令（IND・NEL・RI と LF・VT・FF）。
//! - [`tab`] は、タブ位置の命令（HTS・TBC）。
//! - [`edit`] は、文字と行の挿入・削除の命令（ICH・DCH・IL・DL）。
//! - [`repeat`] は、直前の字の繰り返しの命令（REP）。
//! - [`terminal`] は、端末そのものの命令（BEL・RIS・DECALN）。
//! - [`erase`] は、行・画面・文字の消去の命令（ED・EL・ECH）。
//! - [`graphics`] は、kitty graphics（APC `G`）の命令の読み取りと、返事の書き出し。
//! - [`prompt`] は、シェル連携のプロンプトの印（OSC 133）。
//! - [`colour`] は、色の設定・問い合わせ・既定に戻す命令と、その返答の書き出し。
//! - [`report`] は、端末への問い合わせ（DA・DSR・DECRQM）と、その返答の書き出し。
//! - [`colour_stack`] は、色の積み上げ（`CSI #` の 3 つと OSC 30001・30101）と、その返答の書き出し。
//! - [`rendition`] は、SGR と、SGR のパラメーターの並びを属性に読む道具。
//! - [`rect`] は、矩形の範囲の属性の命令（DECCARA・DECRARA・DECSACE）。
//! - [`mode`] は、モードの切り替えと保存・復元の命令と、モードの番号の表。
//! - [`multi_cursor`] は、kitty の追加のカーソルの命令と、その返答の書き出し。
//! - [`scroll`] は、画面のスクロールの命令（SU・SD・DECSTBM と kitty の unscroll）。
//! - [`keyboard`] は、kitty のキーボードのフラグの命令と、問い合わせの返答の書き出し。
//! - [`mouse`] は、マウスの報告の書き出し（命令ではなく、端末が送る報告）。
//! - [`clipboard`] は、クリップボードの命令（OSC 52・5522）と、その返答の書き出し。
//! - [`notification`] は、kitty の通知の命令（OSC 99）と、その返答の書き出し。
//! - [`title`] は、窓の題名とアイコンの名前の命令（OSC 0・1・2）。
//! - [`pointer_shape`] は、kitty のポインターの形の命令（OSC 22）と、問い合わせの返答の書き出し。
//! - [`text_sizing`] は、kitty の字の大きさの命令（OSC 66）。
//! - [`program_status`] は、プログラムの状態の報告の命令（OSC 7501）と、問い合わせの返答の書き出し。
//! - [`dnd`] は、kitty のドラッグとドロップの命令（OSC 72）と、PTY へ出すパケットの書き出し。
//! - [`file_transfer`] は、kitty のファイルの転送の命令（OSC 5113）と、返事の書き出し。
//! - [`restore`] は、画面の復元（端末本体の `Terminal::serialize`）に使う命令の書き出し。
//! - [`base64`] は、OSC の中身の base64 の読み書き。
//!
//! 守ること:
//! - 依存してよいのは外部規格の定義 `terminal-control-functions` だけ。端末本体・WASM のバインディング・ブラウザーに依存しない。
//! - 規格の値を自前で持たず、`terminal-control-functions` のものを使う。再公開するときは必要な型だけにし、crate を丸ごと再公開しない。
#![warn(missing_docs)]

pub mod base64;
pub mod charset;
pub mod clipboard;
pub mod colour;
pub mod colour_stack;
pub mod command;
pub mod cursor;
pub mod dnd;
pub mod edit;
pub mod erase;
pub mod file_transfer;
pub mod graphics;
pub mod index;
pub mod keyboard;
pub mod mode;
pub mod mouse;
pub mod multi_cursor;
pub mod notification;
mod osc;
pub mod parser;
pub mod pointer_shape;
pub mod program_status;
pub mod prompt;
pub mod rect;
pub mod rendition;
pub mod repeat;
pub mod report;
pub mod restore;
pub mod scroll;
mod sequence;
pub mod tab;
pub mod terminal;
pub mod text_sizing;
pub mod title;

#[cfg(test)]
mod test_inputs;
