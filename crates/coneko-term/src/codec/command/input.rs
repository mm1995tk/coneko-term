//! キーボードの設定、マウスの報告と貼り付け。
//!
//! - [`keyboard`] は、kitty のキーボードのフラグの命令と、問い合わせの返答の書き出し。
//!   [`keyboard::key`] は、入力元から受け取るキー入力の型。
//! - [`mouse`] は、端末から送るマウス報告の書き出し。
//! - [`paste`] は、貼り付ける文字列の書き出し（改行の変換と bracketed paste の囲み）。

pub mod keyboard;
pub mod mouse;
pub mod paste;
