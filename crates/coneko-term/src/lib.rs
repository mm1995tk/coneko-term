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
//! | 描き直す行を知る、カーソルの点滅の既定を決める | [`Terminal::take_dirty_rows`]、[`Terminal::set_default_cursor_blinking`] |
//! | 選択の範囲を持つ・文字を取り出す | [`screen::selection`] |
//! | 画面の URL を探す | [`screen::urls`] |
//! | 画像を描く | [`Terminal::placements`]、[`Terminal::image`]（[`graphics`]） |
//! | 画面を保存して復元する | [`Terminal::serialize`] |
//!
//! クリップボード・drag and drop・ファイル転送・通知の返事は、[`Terminal`] の `clipboard_*`・`drop_*`・
//! `drag_*`・`file_transfer_*`・`notification_*` で始まるメソッドで、型は [`clipboard`]・[`dnd`]・
//! [`file_transfer`]・[`notification`] にある。
//!
//! # 公開しているもの
//!
//! 公開の範囲は、このファイルの `pub mod` と `pub use` がすべて。
//!
//! | パス | 中身 |
//! | --- | --- |
//! | [`Terminal`]・[`Event`]・[`Modes`]・[`UnhandledReply`]・[`version`] | 端末の本体、外へ知らせること、モード、扱わない要求への既定の応答、版 |
//! | [`screen`] | 画面（セル・カーソル・スクロールバック・代替画面）。[`screen::selection`]（選択）・[`screen::urls`]（URL の検出） |
//! | [`keyboard`] | キー入力の型と、PTY へ送るバイト列への変換 |
//! | [`mouse`] | マウスとホイールの型と報告の形（[`mouse::MouseProtocol`]・[`mouse::MouseEncoding`]） |
//! | [`clipboard`] | クリップボード（OSC 52・5522） |
//! | [`dnd`] | drag and drop（OSC 72） |
//! | [`file_transfer`] | ファイル転送（OSC 5113） |
//! | [`notification`] | 通知（OSC 99） |
//! | [`color`] | 色（パレット・テーマ・色の変化） |
//! | [`shell`] | プログラムの状態（OSC 7501） |
//! | [`graphics`] | 画像（kitty graphics） |

// 公開しない。入出力の係（driver: バイト列を受け取って命令を振り分け、副作用を受け持つ）、プロトコルごとの部品、
// 端末に限らず使える道具、端末の状態（terminal: 画面と各プロトコルの状態）、端末の線の上の形（VT の構文）。
mod driver;
mod semantics;
mod support;
mod terminal;
mod vt;

// 公開するもの（型は `driver` が選んで出す）。
// 画面（セル・カーソル・スクロールバック・代替画面）。端末の状態（terminal）の 1 つのモジュール。
pub use terminal::screen;

pub use driver::{
    clipboard, color, dnd, file_transfer, graphics, keyboard, mouse, notification, shell, Event,
    Modes, Terminal, UnhandledReply,
};

/// このライブラリの版を返す。
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
