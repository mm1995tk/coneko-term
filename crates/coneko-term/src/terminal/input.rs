//! 入力の状態と報告: kitty keyboard protocol のフラグ（`CSI > u`・`CSI < u`・`CSI = u`・`CSI ? u`）と、
//! マウスの報告（DECSET 9・1000・1002・1003 と、書き方の 1005・1006・1015・1016）、貼り付け（DECSET 2004）。
//!
//! コーデックの `coneko_term_codec::command::input`（`keyboard`・`mouse`・`paste`）に対応する。命令の読み分けと
//! 報告や返答のバイト列はコーデックが受け持ち、ここは端末の状態に応じて何を覚え、何を報告するかを決める。
//! キー入力とマウスのイベントの型と、報告の形の選択は crate 直下の [`crate::keyboard`]・[`crate::mouse`] にある。
//!
//! 状態は端末本体が持つ。フラグの積み重ねは [`State`](super::state::State) の `keyboard_flags`（主画面と
//! 代替画面で 1 つずつ）、マウスの報告のモードは [`Modes`](super::Modes)、同じ位置の動きを続けて報告しない
//! ための記録は [`Terminal`](super::Terminal) の `last_mouse_move`。
//!
//! - [`key_report`] は、キー入力の報告の公開 API（`Terminal::report_key`・`Terminal::encode_key`）。DECCKM と
//!   いまの画面のフラグを読み、形の選択は [`crate::keyboard::encode`] に任せる。
//! - [`kitty_keyboard`] は、フラグの積み重ね（[`KeyboardFlagStack`](kitty_keyboard::KeyboardFlagStack)）と
//!   命令の実行。
//! - [`mouse_report`] は、マウスの報告の公開 API（`Terminal::report_mouse` など）と、重複を見分ける印。
//! - [`paste`] は、貼り付けの公開 API（`Terminal::paste`）。bracketed paste（DECSET 2004）に応じて囲む。
//! - [`wheel_report`] は、ホイールの公開 API（`Terminal::wheel_action`・`Terminal::report_wheel`）。マウスの報告か、
//!   代替画面の矢印キーかを決める。

pub(super) mod key_report;
#[cfg(test)]
mod keyboard_mouse_tests;
pub(super) mod kitty_keyboard;
pub(super) mod mouse_report;
pub(super) mod paste;
pub(super) mod wheel_report;
