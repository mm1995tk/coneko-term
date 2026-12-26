//! 画面の編集。ECMA-48 の編集・カーソル・書式の関数（と DEC・xterm・kitty が足したもの）の読み取りと書き出し、
//! その実行: カーソル・消去・行の操作（行送り・挿入と削除・スクロール）・タブ位置と DECALN。追加のカーソル
//! （kitty の multiple cursors protocol）は `multi_cursor`、矩形の領域への属性（DECCARA・DECRARA・DECSACE）は
//! `text::rect` の受け持ち。
//!
//! 子の各ファイルが、命令の型と読み取り（`from_*`）・書き出し（`write_*`）と、命令を画面
//! （[`crate::screen::Screen`]）に当てる操作を並べて持つ。画面の状態そのもの（セル・カーソル・スクロール範囲・
//! タブ位置・履歴）とその更新の手続きは [`crate::screen`] が持つ。位置や範囲の決め方が込み入った命令は、命令を
//! 画面の型に読み替えて画面に渡し、決め方は画面に任せる（カーソルの移動先は `Screen::move_cursor`・
//! `Screen::step_back`、消去の範囲と順序は `Screen::erase`）。
//!
//! このファイルは、子が共有するもの（命令が読むモードの値 [`Modes`]・出力 [`Output`]）と、実行の入口
//! [`apply`] を持つ。この機能は自分の状態を持たない（状態はどれも端末の状態の画面にある）。モードは端末の
//! モードから値にして子に渡す。カーソルの保存と復元は、カーソルに付く状態（端末の状態の文字集合）もいっしょに
//! 保存と復元する（子が「保存した」「戻した」を出力で返し、[`apply`] が文字集合に当てる）。
//!
//! - [`cursor`] が受け持つもの: カーソルの保存と復元・移動と位置指定・形・BS・HT・CR。
//! - [`erase`] が受け持つもの: ED・EL・ECH・DECSED・DECSEL・DECSCA。
//! - [`lines`] が受け持つもの: IND・NEL・RI・LF・VT・FF・ICH・DCH・IL・DL・DECIC・DECDC・スクロール・DECALN。
//! - [`tab`] が受け持つもの: HTS・TBC。

pub(crate) mod cursor;
pub(crate) mod erase;
pub(crate) mod lines;
pub(crate) mod tab;

use crate::terminal::charsets::Charsets;
use crate::terminal::modes::Modes as TerminalModes;
use crate::terminal::screen::{PerScreen, Released, Screen};

/// 編集の命令が読むモード。[`apply`] が端末のモードから作って子に渡す（この機能はモードを書かない）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Modes {
    /// 原点モード（DECOM）。位置指定・スクロール範囲を決めた後の左上・戻したカーソルを、スクロール範囲で
    /// 読み替える。
    pub(crate) origin: bool,
    /// 逆方向の折り返し（xterm の 45）。行頭の BS で、前の行の終わりへ戻る。
    pub(crate) reverse_wraparound: bool,
    /// 改行のモード（LNM）。LF・VT・FF で行頭へも動く。
    pub(crate) linefeed_newline: bool,
}

/// 編集の命令。命令の読み取りが分けた種類ごとの命令を、実行の入口 1 つで受けるために包む。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command<'a> {
    /// カーソルの命令（保存と復元、移動と位置指定、形、BS・HT・CR）。
    Cursor(cursor::Command<'a>),
    /// 行送り（IND・NEL・RI と LF・VT・FF）。
    Index(lines::IndexCommand),
    /// 文字・行・列の挿入・削除（ICH・DCH・IL・DL・DECIC・DECDC）。
    Edit(lines::EditCommand<'a>),
    /// 画面のスクロール（SU・SD・SL・SR・DECSTBM と kitty の unscroll）。
    Scroll(lines::ScrollCommand<'a>),
    /// 行・画面・文字の消去（ED・EL・ECH・DECSED・DECSEL）と、消去から守る字の指定（DECSCA）。
    Erase(erase::Command<'a>),
    /// タブ位置（HTS・TBC）。
    Tab(tab::Command<'a>),
    /// DECALN（`ESC # 8`）。画面を `E` で埋める。
    AlignmentTest(lines::AlignmentTest),
}

/// 画面への実行で起きたことのうち、文字集合に伝えるもの（[`apply`] が当てる）と、後に回す仕事。
#[derive(Debug)]
enum Output {
    /// カーソルを保存した（DECSC・SCOSC）。カーソルに付く状態（文字集合）も保存する。
    CursorSaved,
    /// 保存したカーソルを戻した（DECRC・SCORC）。カーソルに付く状態（文字集合）も戻す。
    CursorRestored,
    /// スクロールバックを消した（ED 3）。外した行の解放は後に回す（[`apply`] が返す）。
    Released(Released),
}

/// 編集の命令を画面に当てる。モード（`modes`）は読むだけ。カーソルを保存・復元したら、カーソルに付く文字集合
/// （`charsets`）も、カーソルと同じく画面ごと（`saved_charsets`）に保存して戻す（DECSC・DECRC）。保存したカーソルが
/// 無い画面では、文字集合もカーソルと同じく既定に戻す。スクロールバックを消したら、外した行を返す（呼ぶ側が
/// [`release_step`] で少しずつ解放する）。
///
/// 呼ぶ所ごとに展開させ、命令の種類で分ける `match` と出力の `match` を消す（CR・LF・BS・HT と
/// カーソルの移動は多い。これらでは出力が無いと決まるので、出力の `match` は消える）。
#[inline(always)]
pub(crate) fn apply(
    screen: &mut Screen,
    charsets: &mut Charsets,
    saved_charsets: &mut PerScreen<Charsets>,
    modes: &TerminalModes,
    command: Command<'_>,
) -> Option<Released> {
    let modes = Modes {
        origin: modes.origin,
        reverse_wraparound: modes.reverse_wraparound,
        linefeed_newline: modes.linefeed_newline,
    };
    match edit_screen(screen, modes, command) {
        None => None,
        Some(Output::Released(released)) => Some(released),
        Some(Output::CursorSaved) => {
            *saved_charsets.get_mut(screen.is_alt_screen()) = *charsets;
            None
        }
        Some(Output::CursorRestored) => {
            *charsets = match screen.saved_cursor() {
                Some(_) => *saved_charsets.get(screen.is_alt_screen()),
                None => Charsets::default(),
            };
            None
        }
    }
}

/// ED 3 と RIS で外した行を、画面のセルの数ほど解放する。まだ残っていれば真。
pub(crate) fn release_step(screen: &mut Screen, released: &mut Released) -> bool {
    screen.release_step(released)
}

/// 編集の命令を画面だけに当てる。文字集合に伝えることと後に回す仕事があれば返す（ほとんどの命令は `None`）。
#[inline(always)]
fn edit_screen(screen: &mut Screen, modes: Modes, command: Command<'_>) -> Option<Output> {
    match command {
        Command::Cursor(c) => return cursor::apply(screen, modes, c),
        Command::Index(c) => lines::index(screen, modes.linefeed_newline, c),
        Command::Edit(c) => lines::edit(screen, c),
        Command::Scroll(c) => lines::scroll(screen, modes.origin, c),
        Command::Erase(c) => return erase::erase(screen, c).map(Output::Released),
        Command::Tab(c) => tab::tab_stops(screen, c),
        Command::AlignmentTest(c) => lines::alignment_test(screen, c),
    }
    None
}
