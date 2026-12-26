//! 端末に限らず使える道具。公開しない。
//!
//! - [`base64`] は、base64 の読み書き。
//! - [`blocks`] は、伸ばさずに溜めるバイト列と、それを 1 つにまとめる手続き。
//! - [`color_space`] は、OKLCH と CIE Lab の色を RGB にする計算。
//! - [`decimal`] は、字で書いた 10 進の整数の読み取り。
//! - [`utf8`] は、分けて届くバイト列が UTF-8 かを、続きから確かめる道具。
//! - [`work`] は、予算つきの書き込みが使う仕事量の数え方と計器、その検査の道具。
//!
//! 道具は VT の構文（[`crate::vt`]）・画面・端末の機能と本体を使わない。使ってよいのは、このモジュールの中と外部規格の
//! 定義 `terminal-specs` だけ（`scripts/check-crate-deps.mjs` が検査する。テストの中も見る）。
//! このファイルは状態を持たず、子の宣言と説明だけを持つ（置き方の決まりの例外）。

pub(crate) mod base64;
pub(crate) mod blocks;
pub(crate) mod color_space;
pub(crate) mod decimal;
pub(crate) mod utf8;
pub(crate) mod work;
