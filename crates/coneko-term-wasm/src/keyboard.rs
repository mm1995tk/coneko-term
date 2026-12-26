//! キー入力のバイト列への変換（従来の形式と kitty の形式）。

use coneko_term::keyboard::{
    AlternateKeys, FunctionKey, Key, KeyEncoding, KeyEvent, KeyEventKind, KeypadKey, MediaKey,
    ModifierKey, Modifiers,
};
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

/// `encode_key` の `key`: キーの種類。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmKeyKind {
    /// 字のキー。`value` はコードポイント。
    Char = 0,
    /// どのキーか分からない（確定した字だけが届いた）。
    Unidentified = 1,
    /// Esc。
    Escape = 2,
    /// Enter。
    Enter = 3,
    /// Tab。
    Tab = 4,
    /// Backspace。
    Backspace = 5,
    /// Insert。
    Insert = 6,
    /// Delete。
    Delete = 7,
    /// 左。
    Left = 8,
    /// 右。
    Right = 9,
    /// 上。
    Up = 10,
    /// 下。
    Down = 11,
    /// Page Up。
    PageUp = 12,
    /// Page Down。
    PageDown = 13,
    /// Home。
    Home = 14,
    /// End。
    End = 15,
    /// Caps Lock。
    CapsLock = 16,
    /// Scroll Lock。
    ScrollLock = 17,
    /// Num Lock。
    NumLock = 18,
    /// Print Screen。
    PrintScreen = 19,
    /// Pause。
    Pause = 20,
    /// メニュー。
    Menu = 21,
    /// ファンクションキー。`value` は 1〜35。
    Function = 22,
    /// テンキー。どのキーかは `keypad`。
    Keypad = 23,
    /// 修飾キーそのもの。どのキーかは `modifier`。
    Modifier = 24,
    /// メディアキー。どのキーかは `media`。
    Media = 25,
}

/// `encode_key` の `kind`: 押した・繰り返した・離した。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmKeyEventKind {
    /// 押した。
    Press = 0,
    /// 繰り返した。
    Repeat = 1,
    /// 離した。
    Release = 2,
}

/// `encode_key` の戻り値の先頭の 1 バイト: 送る形。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmKeyEncoding {
    /// 何も送らない。
    None = 0,
    /// 確定した字そのまま。
    Text = 1,
    /// 従来の形式。
    Legacy = 2,
    /// kitty keyboard protocol の形式。
    Kitty = 3,
}

/// `encode_key` の `keypad`: テンキーのキー（本体の [`KeypadKey`]）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmKeypadKey {
    /// 0。
    Digit0 = 0,
    /// 1。
    Digit1 = 1,
    /// 2。
    Digit2 = 2,
    /// 3。
    Digit3 = 3,
    /// 4。
    Digit4 = 4,
    /// 5。
    Digit5 = 5,
    /// 6。
    Digit6 = 6,
    /// 7。
    Digit7 = 7,
    /// 8。
    Digit8 = 8,
    /// 9。
    Digit9 = 9,
    /// 小数点。
    Decimal = 10,
    /// /。
    Divide = 11,
    /// *。
    Multiply = 12,
    /// -。
    Subtract = 13,
    /// +。
    Add = 14,
    /// Enter。
    Enter = 15,
    /// =。
    Equal = 16,
    /// 区切り。
    Separator = 17,
    /// 左（Num Lock が切れているとき）。
    Left = 18,
    /// 右。
    Right = 19,
    /// 上。
    Up = 20,
    /// 下。
    Down = 21,
    /// Page Up。
    PageUp = 22,
    /// Page Down。
    PageDown = 23,
    /// Home。
    Home = 24,
    /// End。
    End = 25,
    /// Insert。
    Insert = 26,
    /// Delete。
    Delete = 27,
    /// 真ん中（Num Lock が切れているときの 5）。
    Begin = 28,
}

impl From<WasmKeypadKey> for KeypadKey {
    fn from(k: WasmKeypadKey) -> KeypadKey {
        match k {
            WasmKeypadKey::Digit0 => KeypadKey::Digit0,
            WasmKeypadKey::Digit1 => KeypadKey::Digit1,
            WasmKeypadKey::Digit2 => KeypadKey::Digit2,
            WasmKeypadKey::Digit3 => KeypadKey::Digit3,
            WasmKeypadKey::Digit4 => KeypadKey::Digit4,
            WasmKeypadKey::Digit5 => KeypadKey::Digit5,
            WasmKeypadKey::Digit6 => KeypadKey::Digit6,
            WasmKeypadKey::Digit7 => KeypadKey::Digit7,
            WasmKeypadKey::Digit8 => KeypadKey::Digit8,
            WasmKeypadKey::Digit9 => KeypadKey::Digit9,
            WasmKeypadKey::Decimal => KeypadKey::Decimal,
            WasmKeypadKey::Divide => KeypadKey::Divide,
            WasmKeypadKey::Multiply => KeypadKey::Multiply,
            WasmKeypadKey::Subtract => KeypadKey::Subtract,
            WasmKeypadKey::Add => KeypadKey::Add,
            WasmKeypadKey::Enter => KeypadKey::Enter,
            WasmKeypadKey::Equal => KeypadKey::Equal,
            WasmKeypadKey::Separator => KeypadKey::Separator,
            WasmKeypadKey::Left => KeypadKey::Left,
            WasmKeypadKey::Right => KeypadKey::Right,
            WasmKeypadKey::Up => KeypadKey::Up,
            WasmKeypadKey::Down => KeypadKey::Down,
            WasmKeypadKey::PageUp => KeypadKey::PageUp,
            WasmKeypadKey::PageDown => KeypadKey::PageDown,
            WasmKeypadKey::Home => KeypadKey::Home,
            WasmKeypadKey::End => KeypadKey::End,
            WasmKeypadKey::Insert => KeypadKey::Insert,
            WasmKeypadKey::Delete => KeypadKey::Delete,
            WasmKeypadKey::Begin => KeypadKey::Begin,
        }
    }
}

/// `encode_key` の `modifier`: 修飾キーそのもの（本体の [`ModifierKey`]）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmModifierKey {
    /// 左の Shift。
    LeftShift = 0,
    /// 左の Control。
    LeftControl = 1,
    /// 左の Alt。
    LeftAlt = 2,
    /// 左の Super。
    LeftSuper = 3,
    /// 左の Hyper。
    LeftHyper = 4,
    /// 左の Meta。
    LeftMeta = 5,
    /// 右の Shift。
    RightShift = 6,
    /// 右の Control。
    RightControl = 7,
    /// 右の Alt。
    RightAlt = 8,
    /// 右の Super。
    RightSuper = 9,
    /// 右の Hyper。
    RightHyper = 10,
    /// 右の Meta。
    RightMeta = 11,
    /// ISO Level 3 Shift（AltGr）。
    IsoLevel3Shift = 12,
    /// ISO Level 5 Shift。
    IsoLevel5Shift = 13,
}

impl From<WasmModifierKey> for ModifierKey {
    fn from(k: WasmModifierKey) -> ModifierKey {
        match k {
            WasmModifierKey::LeftShift => ModifierKey::LeftShift,
            WasmModifierKey::LeftControl => ModifierKey::LeftControl,
            WasmModifierKey::LeftAlt => ModifierKey::LeftAlt,
            WasmModifierKey::LeftSuper => ModifierKey::LeftSuper,
            WasmModifierKey::LeftHyper => ModifierKey::LeftHyper,
            WasmModifierKey::LeftMeta => ModifierKey::LeftMeta,
            WasmModifierKey::RightShift => ModifierKey::RightShift,
            WasmModifierKey::RightControl => ModifierKey::RightControl,
            WasmModifierKey::RightAlt => ModifierKey::RightAlt,
            WasmModifierKey::RightSuper => ModifierKey::RightSuper,
            WasmModifierKey::RightHyper => ModifierKey::RightHyper,
            WasmModifierKey::RightMeta => ModifierKey::RightMeta,
            WasmModifierKey::IsoLevel3Shift => ModifierKey::IsoLevel3Shift,
            WasmModifierKey::IsoLevel5Shift => ModifierKey::IsoLevel5Shift,
        }
    }
}

/// `encode_key` の `media`: メディアキー（本体の [`MediaKey`]）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmMediaKey {
    /// 再生。
    Play = 0,

    /// 一時停止。
    Pause = 1,

    /// 再生と一時停止の切り替え。
    PlayPause = 2,

    /// 逆再生。
    Reverse = 3,

    /// 停止。
    Stop = 4,

    /// 早送り。
    FastForward = 5,

    /// 巻き戻し。
    Rewind = 6,

    /// 次の曲。
    TrackNext = 7,

    /// 前の曲。
    TrackPrevious = 8,

    /// 録音。
    Record = 9,

    /// 音量を下げる。
    LowerVolume = 10,

    /// 音量を上げる。
    RaiseVolume = 11,

    /// 消音。
    MuteVolume = 12,
}

impl From<WasmMediaKey> for MediaKey {
    fn from(k: WasmMediaKey) -> MediaKey {
        match k {
            WasmMediaKey::Play => MediaKey::Play,
            WasmMediaKey::Pause => MediaKey::Pause,
            WasmMediaKey::PlayPause => MediaKey::PlayPause,
            WasmMediaKey::Reverse => MediaKey::Reverse,
            WasmMediaKey::Stop => MediaKey::Stop,
            WasmMediaKey::FastForward => MediaKey::FastForward,
            WasmMediaKey::Rewind => MediaKey::Rewind,
            WasmMediaKey::TrackNext => MediaKey::TrackNext,
            WasmMediaKey::TrackPrevious => MediaKey::TrackPrevious,
            WasmMediaKey::Record => MediaKey::Record,
            WasmMediaKey::LowerVolume => MediaKey::LowerVolume,
            WasmMediaKey::RaiseVolume => MediaKey::RaiseVolume,
            WasmMediaKey::MuteVolume => MediaKey::MuteVolume,
        }
    }
}

/// `encode_key` の引数からキーを作る。作れない組（字にならないコードポイント、範囲の外の
/// ファンクションキー、`keypad`・`modifier`・`media` の無いテンキー・修飾キー・メディアキー）は [`Key::Unidentified`]。
fn key_of(
    key: WasmKeyKind,
    value: u32,
    keypad: Option<WasmKeypadKey>,
    modifier: Option<WasmModifierKey>,
    media: Option<WasmMediaKey>,
) -> Key {
    match key {
        WasmKeyKind::Char => char::from_u32(value).map(Key::Char),
        WasmKeyKind::Unidentified => None,
        WasmKeyKind::Escape => Some(Key::Escape),
        WasmKeyKind::Enter => Some(Key::Enter),
        WasmKeyKind::Tab => Some(Key::Tab),
        WasmKeyKind::Backspace => Some(Key::Backspace),
        WasmKeyKind::Insert => Some(Key::Insert),
        WasmKeyKind::Delete => Some(Key::Delete),
        WasmKeyKind::Left => Some(Key::Left),
        WasmKeyKind::Right => Some(Key::Right),
        WasmKeyKind::Up => Some(Key::Up),
        WasmKeyKind::Down => Some(Key::Down),
        WasmKeyKind::PageUp => Some(Key::PageUp),
        WasmKeyKind::PageDown => Some(Key::PageDown),
        WasmKeyKind::Home => Some(Key::Home),
        WasmKeyKind::End => Some(Key::End),
        WasmKeyKind::CapsLock => Some(Key::CapsLock),
        WasmKeyKind::ScrollLock => Some(Key::ScrollLock),
        WasmKeyKind::NumLock => Some(Key::NumLock),
        WasmKeyKind::PrintScreen => Some(Key::PrintScreen),
        WasmKeyKind::Pause => Some(Key::Pause),
        WasmKeyKind::Menu => Some(Key::Menu),
        WasmKeyKind::Function => u8::try_from(value)
            .ok()
            .and_then(FunctionKey::from_number)
            .map(Key::Function),
        WasmKeyKind::Keypad => keypad.map(|k| Key::Keypad(k.into())),
        WasmKeyKind::Modifier => modifier.map(|k| Key::Modifier(k.into())),
        WasmKeyKind::Media => media.map(|k| Key::Media(k.into())),
    }
    .unwrap_or(Key::Unidentified)
}

#[wasm_bindgen]
impl WasmTerminal {
    /// キー入力を、いまの DECCKM と、いまの画面の kitty のフラグに応じた形のバイト列にする。出口には入れない
    /// （送るときは `queue_output` に渡す）。戻り値は、先頭の 1 バイトが形（[`WasmKeyEncoding`]）で、
    /// 残りがバイト列。値を 2 つ返すためのオブジェクトをキーごとに作らないよう、1 つの配列にしている。
    ///
    /// - `kind`: 押した・繰り返した・離した。
    /// - `key`・`value`・`keypad`・`modifier`・`media`: キーの種類と、その中のどのキーか（[`WasmKeyKind`] の説明を参照。
    ///   使わないものは 0 か `undefined`）。
    /// - `modifiers`: 修飾キーとロックの状態のビット（kitty の修飾キーのビットと同じ）。
    /// - `shifted`・`base_layout`: Shift をかけた字と、標準の配列の字のコードポイント。無ければ 0。
    /// - `text`: このキーで確定した字。
    #[allow(clippy::too_many_arguments)] // JS から引数を並べて呼ぶ wasm-bindgen の境目なので、構造体にまとめない
    pub fn encode_key(
        &self,
        kind: WasmKeyEventKind,
        key: WasmKeyKind,
        value: u32,
        keypad: Option<WasmKeypadKey>,
        modifier: Option<WasmModifierKey>,
        media: Option<WasmMediaKey>,
        modifiers: u8,
        shifted: u32,
        base_layout: u32,
        text: &str,
    ) -> Vec<u8> {
        let event = KeyEvent::press(key_of(key, value, keypad, modifier, media))
            .with_kind(match kind {
                WasmKeyEventKind::Press => KeyEventKind::Press,
                WasmKeyEventKind::Repeat => KeyEventKind::Repeat,
                WasmKeyEventKind::Release => KeyEventKind::Release,
            })
            .with_modifiers(Modifiers::from_bits(modifiers))
            .with_alternates(AlternateKeys {
                shifted: char::from_u32(shifted).filter(|&c| c != '\0'),
                base_layout: char::from_u32(base_layout).filter(|&c| c != '\0'),
            })
            .with_text(text);
        let mut out = vec![0];
        let form = match self.term.encode_key(&mut out, &event) {
            KeyEncoding::None => WasmKeyEncoding::None,
            KeyEncoding::Text => WasmKeyEncoding::Text,
            KeyEncoding::Legacy => WasmKeyEncoding::Legacy,
            KeyEncoding::Kitty => WasmKeyEncoding::Kitty,
        };
        out[0] = form as u8;
        out
    }

    /// いまの画面の kitty keyboard protocol のフラグ（`CSI ? u` で答える値）。
    /// 1 が立っていれば disambiguate escape codes。
    pub fn keyboard_flags(&self) -> u32 {
        self.term.keyboard_flags()
    }
}
