//! 画面操作の命令の実行: カーソル・消去・行の操作（行送り・タブ位置・挿入と削除・スクロール）・
//! 追加のカーソル・矩形の領域への属性。
//!
//! ここにあるのは、コーデックが分けた命令を画面（[`crate::screen::Screen`]）に当てる操作である。
//! 画面の状態そのもの（セル・カーソル・スクロール範囲・履歴）とその更新の手続きは [`crate::screen`] が持つ。
//!
//! 位置や範囲の決め方が込み入った命令は、計算と適用を分けている。カーソルの移動先は
//! [`cursor_move`]、消去の範囲と順序は [`erase_plan`] が、画面を借りずに決める。[`cursor`] と
//! [`erase`] は、決まった結果を画面に当てる。
//!
//! - [`cursor`]・[`cursor_move`] が受け持つもの: カーソルの保存と復元・移動と位置指定・形・BS・HT・CR。
//! - [`erase`]・[`erase_plan`] が受け持つもの: ED・EL・ECH。
//! - [`lines`] が受け持つもの: IND・NEL・RI・LF・タブ位置・ICH・DCH・IL・DL・スクロール・BEL・DECALN。
//! - [`multi_cursor`] が受け持つもの: kitty の multiple cursors protocol。
//! - [`rect`] が受け持つもの: DECCARA・DECRARA・DECSACE。

pub(super) mod cursor;
pub(super) mod cursor_move;
#[cfg(test)]
mod cursor_tests;
pub(super) mod erase;
pub(super) mod erase_plan;
#[cfg(test)]
mod erase_tests;
pub(super) mod lines;
pub(super) mod multi_cursor;
#[cfg(test)]
mod multi_cursor_tests;
pub(super) mod rect;
#[cfg(test)]
mod rect_tests;
#[cfg(test)]
mod unscroll_tests;
