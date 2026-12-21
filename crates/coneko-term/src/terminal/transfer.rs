//! データの受け渡し: クリップボード（OSC 52・OSC 5522）・drag and drop（OSC 72）・ファイル転送（OSC 5113）。
//!
//! コーデックの `coneko_term_codec::command::transfer`（`clipboard`・`dnd`・`file_transfer`）に対応する。
//! 1 つの OSC の読み方と、PTY へ出すパケットのバイト列はコーデックが受け持つ。ここは、分けて送られた
//! パケットを組み立ててイベント（[`Event`](super::Event)）にすることと、呼ぶ側の答えを返事にすることを
//! する。OS のクリップボードやドラッグとドロップにつなぐこと、ファイルの読み書き、許すかどうかの判断は
//! 呼ぶ側がする。
//!
//! 状態は端末本体の [`State`](super::state::State) が持つ（`clipboard`・`dnd`・`file_transfer`）。
//!
//! - [`clipboard`] は、書き込みの組み立てと読み取りの頼み、その答え。
//! - [`dnd`] は、ドロップを受ける側とドラッグを始める側の状態と、その API。
//! - [`file_transfer`] は、クライアントの命令のイベント化と、セッションごとの quiet、その答え。
//! - [`unhandled`] は、ホストが処理しない要求への既定の応答（上の 3 つの答えの関数を通す）。

pub(super) mod clipboard;
pub(super) mod dnd;
#[cfg(test)]
mod dnd_file_transfer_tests;
pub(super) mod file_transfer;
pub(super) mod unhandled;
