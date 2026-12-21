//! 文字の命令の実行: 字の書き込みと REP・文字集合・SGR・kitty の text sizing（OSC 66）。
//!
//! 字を置くセルの決め方と書き込みそのもの（折り返し・複数のセルにまたがる字）は [`crate::screen`] が持つ。
//! ここは、命令を受け取って、文字集合で字を置き換え、字の属性（ペン）を変え、OSC 66 の字の置き方を決めて
//! 画面に渡す。
//!
//! - [`print`](mod@print)・[`text_writer`] は、字（`Print`）と REP。画面・シェルの入力の状態・直前の字だけを借りて書く。
//! - [`charsets`] は、G0〜G3 と GL の文字集合の状態と、字の置き換え。
//! - [`sgr`] は、SGR の属性をペンに当てる。矩形の領域への属性（[`super::screen_ops::rect`]）も使う。
//! - [`text_sizing`] は、OSC 66 の字を、ふつうの字として書くか、複数のセルの四角に分けるかを決める。

pub(super) mod charsets;
#[cfg(test)]
mod charsets_tests;
pub(super) mod print;
pub(super) mod sgr;
#[cfg(test)]
mod sgr_tests;
pub(super) mod text_sizing;
#[cfg(test)]
mod text_sizing_tests;
pub(super) mod text_writer;
