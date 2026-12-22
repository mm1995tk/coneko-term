//! coneko-term の本体。ブラウザーに依存しない。
//!
//! # 使い方の流れ
//!
//! 初期化は要らない。[`Terminal::new`] で作り、次の順で使う。
//!
//! 1. PTY から読んだバイト列を [`Terminal::write`] に渡す。
//! 2. 利用者の入力を渡す。どの形のバイト列にするかは、端末がいまのモードを見て決める。
//! 3. [`Terminal::take_output`] で取り出したバイト列を PTY に書く。
//! 4. [`Terminal::take_events`] で取り出した [`Event`] に答える。
//!
//! ```
//! use coneko_term::keyboard::{Key, KeyEvent};
//! use coneko_term::Terminal;
//!
//! let mut terminal = Terminal::new(24, 80); // 行数, 列数
//! terminal.write(b"\x1b[?1h"); // プログラムが DECCKM を有効にした
//! terminal.report_key(&KeyEvent::press(Key::Up));
//! assert_eq!(terminal.take_output(), b"\x1bOA"); // PTY に書くバイト列
//! ```
//!
//! 貼り付け・ホイール・イベントへの返事まで通す例は `examples/pty_input.rs` にある
//! （`cargo run -p coneko-term --example pty_input`）。
//!
//! # 目的ごとの入口
//!
//! | 目的 | 入口 |
//! | --- | --- |
//! | PTY の出力を画面に反映する | [`Terminal::write`]、[`Terminal::screen`]（[`screen`]） |
//! | キー入力を送る | [`Terminal::report_key`]（[`keyboard`]）。送る前にバイト列を見るなら [`Terminal::encode_key`] |
//! | 貼り付ける | [`Terminal::paste`] |
//! | マウスとホイールを送る | [`Terminal::report_mouse`]、[`Terminal::report_wheel`]（[`mouse`]） |
//! | IME の確定など、アプリが作ったバイト列を送る | [`Terminal::queue_output`] |
//! | PTY へ送るバイト列を取り出す | [`Terminal::take_output`] |
//! | プログラムからの頼みを受け取り、答える | [`Terminal::take_events`]、[`Event`]。扱わないものは [`Terminal::decline`] |
//! | モードと色を読む | [`Terminal::modes`]、[`Terminal::colors`]、[`Terminal::take_color_changes`] |
//! | 選択の範囲を持つ・文字を取り出す | [`screen::selection`] |
//! | 画面の URL を探す | [`screen::urls`] |
//! | 画像を描く | [`Terminal::placements`]、[`Terminal::image`]（[`graphics`]） |
//! | 画面を保存して復元する | [`Terminal::serialize`] |
//!
//! クリップボード・drag and drop・ファイル転送・通知の返事は、[`Terminal`] の `clipboard_*`・`drop_*`・
//! `drag_*`・`file_transfer_*`・`notification_*` で始まるメソッドで、型は [`clipboard`]・[`dnd`]・
//! [`file_transfer`]・[`terminal`] にある。
#![warn(missing_docs)]

pub mod screen;

pub mod mouse;

pub mod keyboard;

pub mod graphics;

pub mod clipboard;

pub mod dnd;

pub mod file_transfer;

pub mod notification;

pub mod color;

pub mod shell;

pub mod terminal;

mod support;

pub use terminal::{Event, Terminal};

// 0.3 の公開パス。#332 の最後の PR で消す（新しいパスは `screen::selection`・`screen::urls`）。
pub use screen::{selection, urls};

/// このライブラリの版を返す。
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_cargo_version() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }
}
