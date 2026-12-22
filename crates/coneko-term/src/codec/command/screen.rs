//! カーソルの移動、行や文字の編集、スクロールなどの画面操作。
//!
//! - [`cursor`] は、カーソルの命令（保存と復元、移動と位置指定、形）。
//! - [`multi_cursor`] は、kitty の追加のカーソルの命令と、その返答の書き出し。
//! - [`edit`] は、文字と行の挿入・削除の命令（ICH・DCH・IL・DL）。
//! - [`erase`] は、行・画面・文字の消去の命令（ED・EL・ECH）。
//! - [`index`] は、行送りの命令（IND・NEL・RI と LF・VT・FF）。
//! - [`repeat`] は、直前の字の繰り返しの命令（REP）。
//! - [`scroll`] は、画面のスクロールの命令（SU・SD・DECSTBM と kitty の unscroll）。
//! - [`tab`] は、タブ位置の命令（HTS・TBC）。

pub mod cursor;
pub mod edit;
pub mod erase;
pub mod index;
pub mod multi_cursor;
pub mod repeat;
pub mod scroll;
pub mod tab;
