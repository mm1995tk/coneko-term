//! 文字の命令の読み取り・書き出しと実行: 字の書き込みと REP・文字集合・SGR・矩形の領域への属性
//! （DECCARA・DECRARA・DECSACE）・kitty の text sizing（OSC 66）。
//!
//! 字を置くセルの決め方と書き込みそのもの（折り返し・複数のセルにまたがる字）は [`crate::screen`] が持つ。
//! ここは、命令を読み、文字集合で字を置き換え、字の属性（ペン）を変え、OSC 66 の字の置き方を決めて
//! 画面に渡す。たくさんの字を書く命令（REP・OSC 66）は、その場では書かず、まだ書いていない分を値で返す。入出力の係
//! （`crate::driver`）がそれを持ち、書き込みの繰り返しごとに 1 歩進める関数（`print::repeat_step`・
//! `text_sizing::step`）に渡す。シェルが入力を受けている間は、
//! 字を書いた行に印も付ける（[`print`](mod@print) の `put`）。
//!
//! - [`print`](mod@print) は、字（`Print`）と REP。REP で繰り返す直前の字は [`crate::terminal::last_char`] が持つ。
//! - [`charsets`] は、文字集合の指定と使用枠の選択の命令。文字集合の状態と字の置き換えは [`crate::terminal::charsets`] が持つ。
//! - [`sgr`] は、SGR の読み取りと書き出し、属性をペンに当てること。読んだ属性は、矩形の領域への属性
//!   （[`rect`]）と画面の書き出しも使う。
//! - [`rect`] は、DECCARA・DECRARA・DECSACE の読み取りと、範囲のセルに SGR の属性を当てることと反転すること。
//! - [`text_sizing`] は、OSC 66 の読み取りと書き出し、字をふつうの字として書くか、複数のセルの四角に分けるかを決めること。

pub(crate) mod charsets;
pub(crate) mod print;
pub(crate) mod rect;
pub(crate) mod sgr;
pub(crate) mod text_sizing;
