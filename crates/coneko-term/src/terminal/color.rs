//! 色の命令の実行と色の状態: 色の表の読み書き（OSC 4・10・11・12・104・110〜112・OSC 21）・色の積み重ね・
//! 色の問い合わせに返す色（テーマ）。
//!
//! セルに付く色（パレットの番号や RGB）は [`crate::screen`] の字の属性が持つ。ここは、その番号や
//! 既定の色が実際にどの色になるかの表と、その変更・リセット・積み重ねを持つ。
//!
//! - [`color_control`] は、色の表（[`Colors`](color_control::Colors)）と色の状態（テーマ・積み重ね・変わった印）、OSC の命令の実行。
//! - [`theme`] は、呼ぶ側が与える既定の色（[`Theme`](theme::Theme)）。

pub(super) mod color_control;
#[cfg(test)]
mod color_control_tests;
#[cfg(test)]
mod color_state_tests;
pub(super) mod theme;
#[cfg(test)]
mod theme_tests;
