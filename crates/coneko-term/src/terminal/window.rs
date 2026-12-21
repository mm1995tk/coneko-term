//! 窓に関わる知らせ: 題名とアイコンの名前（OSC 0・1・2）・マウスポインターの形（OSC 22）・
//! デスクトップの通知（OSC 99）。
//!
//! コーデックの `coneko_term_codec::command::window`（`title`・`pointer_shape`・`notification`）に対応する。
//! 1 つの OSC の読み方と返答のバイト列はコーデックが受け持つ。ここは、題名をイベントにすること、
//! ポインターの形を積み重ねて今の形を決めること、分けて送られた通知を組み立ててイベントにすることをする。
//! 窓の題名を変えること、ポインターを描くこと、OS の通知を出すことは呼ぶ側がする。
//!
//! 状態は端末本体の [`State`](super::state::State) が持つ（`pointer_shapes`・`notifications`）。題名は
//! 状態を持たない。
//!
//! - [`title`] は、OSC 0・1・2 の実行。
//! - [`pointer_shape`] は、主画面と代替画面の形の積み重ねと、その公開 API。
//! - [`notification`] は、通知の組み立てと、呼ぶ側の答え（押された・閉じた・問い合わせ）の公開 API。

pub(super) mod notification;
pub(super) mod pointer_shape;
#[cfg(test)]
mod pointer_shape_tests;
pub(super) mod title;
