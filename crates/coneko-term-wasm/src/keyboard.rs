//! キー入力のバイト列への変換（従来の形式と kitty の形式）。

use coneko_term::keyboard::{
    AlternateKeys, FunctionKey, Key, KeyEncoding, KeyEvent, KeyEventKind, KeypadKey, ModifierKey,
    Modifiers,
};
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

/// `encode_key` の `value` が指すテンキーのキー。npm パッケージの `KEYPAD_KEYS`（`src/key-event.ts`）と同じ並び。
const KEYPAD_KEYS: [KeypadKey; 29] = [
    KeypadKey::Digit0,
    KeypadKey::Digit1,
    KeypadKey::Digit2,
    KeypadKey::Digit3,
    KeypadKey::Digit4,
    KeypadKey::Digit5,
    KeypadKey::Digit6,
    KeypadKey::Digit7,
    KeypadKey::Digit8,
    KeypadKey::Digit9,
    KeypadKey::Decimal,
    KeypadKey::Divide,
    KeypadKey::Multiply,
    KeypadKey::Subtract,
    KeypadKey::Add,
    KeypadKey::Enter,
    KeypadKey::Equal,
    KeypadKey::Separator,
    KeypadKey::Left,
    KeypadKey::Right,
    KeypadKey::Up,
    KeypadKey::Down,
    KeypadKey::PageUp,
    KeypadKey::PageDown,
    KeypadKey::Home,
    KeypadKey::End,
    KeypadKey::Insert,
    KeypadKey::Delete,
    KeypadKey::Begin,
];

/// `encode_key` の `value` が指す修飾キー。npm パッケージの `MODIFIER_KEYS`（`src/key-event.ts`）と同じ並び。
const MODIFIER_KEYS: [ModifierKey; 14] = [
    ModifierKey::LeftShift,
    ModifierKey::LeftControl,
    ModifierKey::LeftAlt,
    ModifierKey::LeftSuper,
    ModifierKey::LeftHyper,
    ModifierKey::LeftMeta,
    ModifierKey::RightShift,
    ModifierKey::RightControl,
    ModifierKey::RightAlt,
    ModifierKey::RightSuper,
    ModifierKey::RightHyper,
    ModifierKey::RightMeta,
    ModifierKey::IsoLevel3Shift,
    ModifierKey::IsoLevel5Shift,
];

/// `encode_key` の `key`・`value` からキーを作る。知らない値は [`Key::Unidentified`]。
fn key_of(key: u8, value: u32) -> Key {
    let index = value as usize;
    match key {
        0 => char::from_u32(value).map(Key::Char),
        2 => Some(Key::Escape),
        3 => Some(Key::Enter),
        4 => Some(Key::Tab),
        5 => Some(Key::Backspace),
        6 => Some(Key::Insert),
        7 => Some(Key::Delete),
        8 => Some(Key::Left),
        9 => Some(Key::Right),
        10 => Some(Key::Up),
        11 => Some(Key::Down),
        12 => Some(Key::PageUp),
        13 => Some(Key::PageDown),
        14 => Some(Key::Home),
        15 => Some(Key::End),
        16 => Some(Key::CapsLock),
        17 => Some(Key::ScrollLock),
        18 => Some(Key::NumLock),
        19 => Some(Key::PrintScreen),
        20 => Some(Key::Pause),
        21 => Some(Key::Menu),
        22 => u8::try_from(value)
            .ok()
            .and_then(FunctionKey::from_number)
            .map(Key::Function),
        23 => KEYPAD_KEYS.get(index).copied().map(Key::Keypad),
        24 => MODIFIER_KEYS.get(index).copied().map(Key::Modifier),
        _ => None,
    }
    .unwrap_or(Key::Unidentified)
}

#[wasm_bindgen]
impl WasmTerminal {
    /// キー入力を、いまの DECCKM と、いまの画面の kitty のフラグに応じた形のバイト列にする。出口には入れない
    /// （送るときは `queue_output` に渡す）。戻り値は、先頭の 1 バイトが形（0 何も送らない、1 字そのまま、
    /// 2 従来の形式、3 kitty の形式）で、残りがバイト列。値を 2 つ返すためのオブジェクトをキーごとに作らないよう、
    /// 1 つの配列にしている。
    ///
    /// - `kind`: 0 押した、1 繰り返した、2 離した。
    /// - `key`・`value`: キーの種類と、その中の値。0 字のキー（`value` はコードポイント）、1 どのキーか分からない、
    ///   2 Esc、3 Enter、4 Tab、5 Backspace、6 Insert、7 Delete、8 左、9 右、10 上、11 下、12 Page Up、13 Page Down、
    ///   14 Home、15 End、16 Caps Lock、17 Scroll Lock、18 Num Lock、19 Print Screen、20 Pause、21 メニュー、
    ///   22 ファンクションキー（`value` は 1〜35）、23 テンキー（`value` は `KEYPAD_KEYS` の番号）、
    ///   24 修飾キー（`value` は `MODIFIER_KEYS` の番号）。知らない値は、どのキーか分からないものとして扱う。
    /// - `modifiers`: 修飾キーとロックの状態のビット（kitty の修飾キーのビットと同じ）。
    /// - `shifted`・`base_layout`: Shift をかけた字と、標準の配列の字のコードポイント。無ければ 0。
    /// - `text`: このキーで確定した字。
    #[allow(clippy::too_many_arguments)] // JS から引数を並べて呼ぶ wasm-bindgen の境目なので、構造体にまとめない
    pub fn encode_key(
        &self,
        kind: u8,
        key: u8,
        value: u32,
        modifiers: u8,
        shifted: u32,
        base_layout: u32,
        text: &str,
    ) -> Vec<u8> {
        let event = KeyEvent::press(key_of(key, value))
            .with_kind(match kind {
                0 => KeyEventKind::Press,
                1 => KeyEventKind::Repeat,
                _ => KeyEventKind::Release,
            })
            .with_modifiers(Modifiers::from_bits(modifiers))
            .with_alternates(AlternateKeys {
                shifted: char::from_u32(shifted).filter(|&c| c != '\0'),
                base_layout: char::from_u32(base_layout).filter(|&c| c != '\0'),
            })
            .with_text(text);
        let mut out = vec![0];
        out[0] = match self.term.encode_key(&mut out, &event) {
            KeyEncoding::None => 0,
            KeyEncoding::Text => 1,
            KeyEncoding::Legacy => 2,
            KeyEncoding::Kitty => 3,
        };
        out
    }

    /// いまの画面の kitty keyboard protocol のフラグ（`CSI ? u` で答える値）。
    /// 1 が立っていれば disambiguate escape codes。
    pub fn keyboard_flags(&self) -> u32 {
        self.term.keyboard_flags()
    }
}
