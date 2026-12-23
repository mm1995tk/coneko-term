//! 画面を書き換えるプロトコル: 画面（[`crate::screen`]）の字・カーソル・行・印・画像の置き場所を変える。
//!
//! - [`text`] は字の書き込みと REP・文字集合・SGR・矩形の領域への属性・text sizing
//! - [`editing`] はカーソル・消去・行の操作・タブ位置と DECALN
//! - [`graphics`] はkitty graphics protocol（画像を受け取って持ち、画面に置く）
//! - [`multi_cursor`] はkitty の multiple cursors protocol（追加のカーソル）
//! - [`prompt`] はシェル連携のプロンプトの印（OSC 133、画面の行に印を付ける）
//!
//! このファイルは状態を持たず、子の宣言と説明だけを持つ（置き方の決まりの例外）。子のプロトコルどうしは使い合わない。

pub(crate) mod editing;
pub mod graphics;
pub(crate) mod multi_cursor;
pub(crate) mod prompt;
pub(crate) mod text;
