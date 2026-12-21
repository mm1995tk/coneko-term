//! キー入力。入力元（ブラウザーやネイティブのアプリ）が [`KeyEvent`] を組み立てて端末へ渡す。
//!
//! 型はコーデック（`coneko_term_codec::command::input::keyboard::key`）が定義し、ここで再公開する。
//! 本体を使う側は、このモジュールだけを見ればよい。
//!
//! # 入力元が受け持つこと
//!
//! [`KeyEvent`] は DOM や GUI の型を含まない。次の処理は、[`KeyEvent`] を作る前に入力元が済ませる。
//!
//! - DOM の `keyCode`・`code`・`key` や OS のキーコードから、[`Key`] と [`AlternateKeys`] を決める。
//! - IME の変換中のキーは渡さない。確定した文字列は [`KeyEvent::text_input`] で渡す。
//! - macOS の Option や Windows の AltGr が字を作るのに使われたときは、その修飾キーを
//!   [`KeyEvent::modifiers`] から外し、できた字を [`KeyEvent::text`] に入れる。
//! - アプリがショートカットとして処理するキーは渡さない。
//!
//! # 例
//!
//! ```
//! use coneko_term::keyboard::{AlternateKeys, FunctionKey, Key, KeyEvent, KeyEventKind, Modifiers};
//!
//! // 上矢印を押した。
//! let up = KeyEvent::press(Key::Up);
//! // Shift+F5 を押したままにした。
//! let shift_f5 = KeyEvent::press(Key::Function(FunctionKey::F5))
//!     .with_modifiers(Modifiers::SHIFT)
//!     .with_kind(KeyEventKind::Repeat);
//! // Shift+a。確定した字は "A"。
//! let upper_a = KeyEvent::press(Key::Char('a'))
//!     .with_modifiers(Modifiers::SHIFT)
//!     .with_alternates(AlternateKeys::NONE.with_shifted('A'))
//!     .with_text("A");
//! assert_eq!(up.text, "");
//! assert!(shift_f5.modifiers.contains(Modifiers::SHIFT));
//! assert_eq!(upper_a.key, Key::Char('a'));
//! ```

pub use coneko_term_codec::command::input::keyboard::key::{
    AlternateKeys, FunctionKey, Key, KeyEvent, KeyEventKind, KeypadKey, ModifierKey, Modifiers,
};
