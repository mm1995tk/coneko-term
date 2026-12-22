//! 画面操作の命令の読み取りと書き出し、その実行: カーソル・消去・行の操作（行送り・挿入と削除・スクロール）・
//! タブ位置・追加のカーソル・矩形の領域への属性。
//!
//! 各ファイルが、命令の型と読み取り（`from_*`）・書き出し（`write_*`）と、命令を画面（[`crate::screen::Screen`]）に
//! 当てる操作を並べて持つ。画面の状態そのもの（セル・カーソル・スクロール範囲・タブ位置・履歴）とその更新の
//! 手続きは [`crate::screen`] が持つ。
//!
//! 位置や範囲の決め方が込み入った命令は、計算と適用を分けている。カーソルの移動先は
//! [`cursor_move`]、消去の範囲と順序は [`erase_plan`] が、画面を借りずに決める。[`cursor`] と
//! [`erase`] は、決まった結果を画面に当てる。
//!
//! - [`cursor`]・[`cursor_move`] が受け持つもの: カーソルの保存と復元・移動と位置指定・形・BS・HT・CR。
//! - [`erase`]・[`erase_plan`] が受け持つもの: ED・EL・ECH。
//! - [`lines`] が受け持つもの: IND・NEL・RI・LF・VT・FF・ICH・DCH・IL・DL・スクロール・BEL・DECALN。
//! - [`tab`] が受け持つもの: HTS・TBC。
//! - [`multi_cursor`] が受け持つもの: kitty の multiple cursors protocol。
//! - [`rect`] が受け持つもの: DECCARA・DECRARA・DECSACE。

// #318 の途中: 残った codec のテストが命令の型を使うので、cursor と lines は crate の中に見せる
pub(crate) mod cursor;
pub(super) mod cursor_move;
pub(super) mod erase;
pub(super) mod erase_plan;
pub(crate) mod lines;
pub(super) mod multi_cursor;
pub(super) mod rect;
pub(super) mod tab;
