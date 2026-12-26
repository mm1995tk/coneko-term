//! 外とやり取りするプロトコル: 画面を書き換えず、呼ぶ側（イベントと答えのメソッド）や PTY の先のプログラム
//! （問い合わせへの返事）とやり取りする。
//!
//! - [`clipboard`] はクリップボード（OSC 52・OSC 5522）
//! - [`notification`] は通知（OSC 99）
//! - [`file_transfer`] はファイル転送（OSC 5113）
//! - [`window`] は窓の題名とアイコンの名前・マウスポインターの形（OSC 0・1・2・22）
//! - [`dnd`] はdrag and drop（OSC 72）
//! - [`color`] は色の設定・問い合わせ・既定に戻す命令と色の表
//! - [`report`] は端末への問い合わせ（DA・DSR・DECRQM）への返答
//! - [`program_status`] はプログラムの状態の報告（OSC 7501）
//!
//! このファイルは状態を持たず、子の宣言と説明だけを持つ（置き方の決まりの例外）。子のプロトコルどうしは使い合わない。

pub mod clipboard;
pub mod color;
pub mod dnd;
pub mod file_transfer;
pub mod notification;
pub(crate) mod program_status;
pub(crate) mod report;
pub(crate) mod window;
