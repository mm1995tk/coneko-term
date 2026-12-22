//! 文字の命令の読み取り・書き出しと実行: 字の書き込みと REP・文字集合・SGR・kitty の text sizing（OSC 66）。
//!
//! 字を置くセルの決め方と書き込みそのもの（折り返し・複数のセルにまたがる字）は [`crate::screen`] が持つ。
//! ここは、命令を読み、文字集合で字を置き換え、字の属性（ペン）を変え、OSC 66 の字の置き方を決めて
//! 画面に渡す。
//!
//! - [`print`](mod@print)・[`text_writer`] は、字（`Print`）と REP。画面・シェルの入力の状態・直前の字だけを借りて書く。
//! - [`charsets`] は、文字集合の指定と使用枠の選択の命令、G0〜G3 と GL の文字集合の状態と、字の置き換え。
//! - [`sgr`] は、SGR の読み取りと書き出し、属性をペンに当てること。矩形の領域への属性（[`super::screen_ops::rect`]）も使う。
//! - [`text_sizing`] は、OSC 66 の読み取りと書き出し、字をふつうの字として書くか、複数のセルの四角に分けるかを決めること。

pub(super) mod charsets;
pub(super) mod print;
pub(super) mod sgr;
// 字の大きさの上限（`MAX_SCALE`）は画面（`crate::screen`）も使う
pub(crate) mod text_sizing;
pub(super) mod text_writer;
