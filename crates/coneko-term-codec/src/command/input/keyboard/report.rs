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

#[cfg(test)]
mod bench {
    //! キー入力の書き出しの重さを測る（従来のベンチマーク `budget_bench` は端末への書き込みだけを測るため）。
    //!
    //! cargo test --release -p coneko-term-codec key_report_bench -- --ignored --nocapture

    use super::super::key::{AlternateKeys, FunctionKey, Key, KeyEvent, KeyEventKind, Modifiers};
    use super::{write_kitty, write_legacy, KittyFields, LegacyOptions};
    use std::hint::black_box;
    use std::time::Instant;

    #[test]
    #[ignore]
    fn key_report_bench() {
        let events = [
            KeyEvent::press(Key::Char('a')).with_text("a"),
            KeyEvent::press(Key::Char('a'))
                .with_modifiers(Modifiers::CTRL | Modifiers::SHIFT)
                .with_alternates(AlternateKeys::NONE.with_shifted('A')),
            KeyEvent::press(Key::Char('с'))
                .with_modifiers(Modifiers::ALT)
                .with_alternates(AlternateKeys::NONE.with_base_layout('c')),
            KeyEvent::press(Key::Up).with_modifiers(Modifiers::SHIFT),
            KeyEvent::press(Key::Function(FunctionKey::F5)).with_kind(KeyEventKind::Repeat),
            KeyEvent::text_input("日本語"),
        ];
        const ROUNDS: usize = 1_000_000;
        let mut out = Vec::with_capacity(64);
        for (name, write) in [
            (
                "write_legacy",
                (|out: &mut Vec<u8>, e: &KeyEvent<'_>| {
                    write_legacy(
                        out,
                        e,
                        LegacyOptions {
                            application_cursor_keys: true,
                        },
                    )
                }) as fn(&mut Vec<u8>, &KeyEvent<'_>) -> bool,
            ),
            ("write_kitty", |out, e| {
                write_kitty(out, e, KittyFields::from_flags(31))
            }),
        ] {
            let start = Instant::now();
            let mut bytes = 0;
            for _ in 0..ROUNDS {
                for e in &events {
                    out.clear();
                    black_box(write(&mut out, black_box(e)));
                    bytes += out.len();
                }
            }
            let ns = start.elapsed().as_nanos() as f64 / (ROUNDS * events.len()) as f64;
            println!("{name:<14} {ns:6.1} ns/key  ({bytes} bytes)");
        }
    }
}
