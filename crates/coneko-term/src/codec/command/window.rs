//! 窓の題名、ポインターの形、デスクトップ通知。
//!
//! - [`title`] は、窓の題名とアイコンの名前の命令（OSC 0・1・2）。
//! - [`pointer_shape`] は、kitty のポインターの形の命令（OSC 22）と、問い合わせの返答の書き出し。
//! - [`notification`] は、kitty の通知の命令（OSC 99）と、その返答の書き出し。

pub mod notification;
pub mod pointer_shape;
pub mod title;
