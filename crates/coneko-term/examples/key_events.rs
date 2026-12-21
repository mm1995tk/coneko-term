//! キー入力（`coneko_term::keyboard::KeyEvent`）を Rust だけで組み立てる例。
//!
//! 実行: `cargo run -p coneko-term --example key_events`
//!
//! ネイティブのアプリは、GUI のキーイベントからこの値を作って端末へ渡す。
//! ここでは、入力の種類ごとに値を作って表示する。

use coneko_term::keyboard::{
    AlternateKeys, FunctionKey, Key, KeyEvent, KeyEventKind, KeypadKey, ModifierKey, Modifiers,
};

/// 定数にもできる（ホイールを矢印キーに変えるときなど）。
const UP: KeyEvent<'static> = KeyEvent::press(Key::Up);

fn main() {
    // IME が確定した文字列。入力元が持つバッファーを借りるだけで、コピーしない。
    let committed = String::from("日本語");

    let events = [
        ("上矢印", UP),
        (
            "Ctrl+F5",
            KeyEvent::press(Key::Function(FunctionKey::F5)).with_modifiers(Modifiers::CTRL),
        ),
        (
            "テンキーの 1（Num Lock あり）",
            KeyEvent::press(Key::Keypad(KeypadKey::Digit1))
                .with_modifiers(Modifiers::NUM_LOCK)
                .with_text("1"),
        ),
        (
            "テンキーの End（Num Lock なしの 1）",
            KeyEvent::press(Key::Keypad(KeypadKey::End)),
        ),
        ("a", KeyEvent::press(Key::Char('a')).with_text("a")),
        (
            "Shift+a",
            KeyEvent::press(Key::Char('a'))
                .with_modifiers(Modifiers::SHIFT)
                .with_alternates(AlternateKeys::NONE.with_shifted('A'))
                .with_text("A"),
        ),
        (
            "キリル文字の配列で Ctrl+с（US 配列の c の位置）",
            KeyEvent::press(Key::Char('с'))
                .with_modifiers(Modifiers::CTRL)
                .with_alternates(AlternateKeys::NONE.with_base_layout('c')),
        ),
        (
            "左 Shift だけを押した",
            KeyEvent::press(Key::Modifier(ModifierKey::LeftShift)).with_modifiers(Modifiers::SHIFT),
        ),
        (
            "左 Shift を離した",
            KeyEvent::press(Key::Modifier(ModifierKey::LeftShift)).with_kind(KeyEventKind::Release),
        ),
        ("上矢印を押したまま", UP.with_kind(KeyEventKind::Repeat)),
        ("IME の確定", KeyEvent::text_input(&committed)),
    ];

    for (label, event) in events {
        println!("{label}: {event:?}");
    }
}
