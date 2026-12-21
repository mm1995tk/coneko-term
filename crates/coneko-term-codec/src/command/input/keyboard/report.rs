//! キー入力 1 つ（[`KeyEvent`](super::key::KeyEvent)）を、PTY へ送るバイト列に書き出す。
//!
//! 形ごとに、書き方の設定と書き出しの関数を 1 組ずつ置く。
//!
//! - [`legacy`]: 従来の形式（xterm と同じ。ブラウザー版の `src/keyboard.ts` の `evaluateKeyboardEvent`、つまり
//!   xterm.js 6.0.0 と同じバイト列）。[`write_legacy`] と [`LegacyOptions`]。
//! - [`kitty`]: kitty の形式（`CSI ... u` と、従来の終端を使う `CSI ... ~` など）。[`write_kitty`] と [`KittyFields`]。
//!
//! どの形で送るか（送らない・従来の形式・kitty の形式）と、kitty の形式にどの欄を付けるかは、端末本体が
//! DECCKM と kitty のフラグを読んで決める。ここは決まった形のとおりに書くだけで、端末の状態を持たない。
//! どの関数も `out` の後ろに足し、書いたかどうかを返す。書かないときは `out` を変えない。

pub mod kitty;
pub mod legacy;

pub use kitty::{kitty_key, write_kitty, KittyFields, KittyKey};
pub use legacy::{write_legacy, LegacyOptions};

use super::key::Modifiers;

/// 修飾キーのうち、Shift・Alt・Control・Super のどれを押しているか。
#[derive(Clone, Copy)]
struct Held {
    shift: bool,
    alt: bool,
    ctrl: bool,
    sup: bool,
}

impl Held {
    fn of(modifiers: Modifiers) -> Self {
        Self {
            shift: modifiers.contains(Modifiers::SHIFT),
            alt: modifiers.contains(Modifiers::ALT),
            ctrl: modifiers.contains(Modifiers::CTRL),
            sup: modifiers.contains(Modifiers::SUPER),
        }
    }
}
