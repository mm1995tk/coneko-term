//! キーボードの設定とマウスの報告。
//!
//! - [`keyboard`] は、kitty のキーボードのフラグの命令と、問い合わせの返答の書き出し。
//!   [`keyboard::key`] は、入力元から受け取るキー入力の型。
//! - [`mouse`] は、端末から送るマウス報告の書き出し。

pub mod keyboard;
pub mod mouse;
