//! kitty の形式（kitty の文書「Comprehensive keyboard handling in terminals」）でのキーの書き出し。
//!
//! 形は `CSI key:shifted:base ; modifiers:event ; text final`。終端は `u` か、矢印・Home・F5 などでは xterm の
//! 従来の終端（`~`・`A`〜`D`・`H`・`F`・`P`・`Q`・`S`）。ブラウザー版の `src/kitty-keyboard.ts` の
//! `formatKittyKey` と同じバイト列を書く。
//!
//! どのキーを kitty の形式で送るか（kitty のフラグ 1 と 8）は呼ぶ側が決める。ここは、渡されたキー入力を
//! [`KittyFields`] の欄を付けて書くだけ。

use super::super::key::{
    FunctionKey, Key, KeyEvent, KeyEventKind, KeypadKey, ModifierKey, Modifiers,
};
use super::Held;
use crate::support::sequence::write_decimal;
use terminal_control_functions::ecma48::sequence_byte::{SEPARATOR, SUB_SEPARATOR};
use terminal_control_functions::ecma48::{C0, C1};
use terminal_control_functions::kitty::keyboard::{
    EventType, FunctionalKey, LegacyFinalKey, MODIFIER_OFFSET, REPORT_ALL_KEYS_AS_ESCAPE_CODES,
    REPORT_ALTERNATE_KEYS, REPORT_ASSOCIATED_TEXT, REPORT_EVENT_TYPES, UNIDENTIFIED_KEY,
};
use terminal_control_functions::kitty::Report;

/// kitty の形式の報告に付ける欄。
///
/// kitty のフラグの数ではなく欄ごとの値にしているのは、フラグ 1 と 8 が「どのキーを kitty の形式で送るか」を
/// 決めるもので、書き方には関わらないため。フラグの数から作るときは [`KittyFields::from_flags`] を使う。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KittyFields {
    /// 修飾キーの欄に、繰り返し（`:2`）と離した（`:3`）を書く（フラグ 2）。
    ///
    /// `false` なら、繰り返しは押したときと同じに書き、離したときは何も書かない。
    pub event_type: bool,
    /// 字のキーに、Shift をかけた字（Shift を押しているときだけ）と標準の配列の字を書く（フラグ 4）。
    pub alternates: bool,
    /// 関連する字の欄に、確定した字のコードポイントを書く。
    ///
    /// kitty の文書では、フラグ 16 は「全キーをエスケープコードで報告」（フラグ 8）の拡張で、8 が無いときの動きは
    /// 決まっていない。そのため、フラグ 16 と 8 の両方があるときだけ `true` にする（[`KittyFields::from_flags`]）。
    /// Control・Alt・Super のように字を作るのを妨げる修飾キーがあるときに字を付けないのは、呼ぶ側が
    /// このキー入力だけ `false` にして渡す。
    pub text: bool,
    /// 修飾キーの欄に、ロックの状態（[`Modifiers::CAPS_LOCK`]・[`Modifiers::NUM_LOCK`]）のビットを書く。
    ///
    /// `false` なら、[`KeyEvent::modifiers`] にロックのビットがあっても落として書く。ブラウザー版の
    /// `src/kitty-keyboard.ts` は修飾キーを Shift・Alt・Control・Super からしか作らず、ロックのビットを書かないので、
    /// [`KittyFields::from_flags`] はいつも `false` にして、いまのバイト列を保つ。
    ///
    /// kitty の文書の「Modifiers」の節は、ロックの修飾キーを、字を作るキーには報告せず、全キーをエスケープコードで
    /// 報告する（フラグ 8）ときだけ報告するとしている。文書に合わせるなら、呼ぶ側がフラグ 8 のときに `true` にする。
    pub lock_modifiers: bool,
}

impl KittyFields {
    /// 欄を付けない。
    pub const NONE: Self = Self {
        event_type: false,
        alternates: false,
        text: false,
        lock_modifiers: false,
    };

    /// kitty のフラグ（`CSI > flags u` などで決まったもの）から欄を決める。
    ///
    /// 関連する字の欄は、フラグ 16 と 8 の両方があるときだけ付ける（[`KittyFields::text`]）。
    /// ロックのビットは、フラグによらず書かない（[`KittyFields::lock_modifiers`]）。
    pub const fn from_flags(flags: u32) -> Self {
        Self {
            event_type: flags & REPORT_EVENT_TYPES != 0,
            alternates: flags & REPORT_ALTERNATE_KEYS != 0,
            text: flags & REPORT_ASSOCIATED_TEXT != 0
                && flags & REPORT_ALL_KEYS_AS_ESCAPE_CODES != 0,
            lock_modifiers: false,
        }
    }
}

/// kitty の形式でのキーの番号と終端。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KittyKey {
    /// キーの番号。終端が `u` なら字のコードポイントか機能キーの番号、ほかの終端なら番号の欄に書く数。
    pub number: u32,
    /// 終端。`u`・`~`、または `A`・`B`・`C`・`D`・`H`・`F`・`P`・`Q`・`S`。
    pub final_byte: u8,
}

impl KittyKey {
    /// 終端が `u` か。`false` なら、xterm の従来の終端を使う機能キー。
    pub const fn is_u(self) -> bool {
        self.final_byte == Report::Key.key().final_byte
    }
}

/// キーを kitty の番号と終端に引く。
///
/// - 字のキーは、修飾キーなしで出る字（[`Key::Char`]）のコードポイント。
/// - [`Key::Unidentified`] は番号 0（文書の「Text as code points」）。
/// - テンキーの移動キーは、本体側のキーと区別して 57417 以降の番号。本体側の矢印として書くかは呼ぶ側が
///   キーを替えて決める。
/// - テンキーの真ん中のキーは `57427 u`。文書の表は `1 E` か `57427 ~` と書くが、ブラウザー版の TypeScript と
///   同じバイト列にしている。
pub const fn kitty_key(key: Key) -> KittyKey {
    let functional = match key {
        Key::Char(c) => return u_key(c as u32),
        Key::Unidentified => return u_key(UNIDENTIFIED_KEY),
        Key::Escape => FunctionalKey::Escape,
        Key::Enter => FunctionalKey::Enter,
        Key::Tab => FunctionalKey::Tab,
        Key::Backspace => FunctionalKey::Backspace,
        Key::Insert => return legacy_key(LegacyFinalKey::Insert),
        Key::Delete => return legacy_key(LegacyFinalKey::Delete),
        Key::Left => return legacy_key(LegacyFinalKey::Left),
        Key::Right => return legacy_key(LegacyFinalKey::Right),
        Key::Up => return legacy_key(LegacyFinalKey::Up),
        Key::Down => return legacy_key(LegacyFinalKey::Down),
        Key::PageUp => return legacy_key(LegacyFinalKey::PageUp),
        Key::PageDown => return legacy_key(LegacyFinalKey::PageDown),
        Key::Home => return legacy_key(LegacyFinalKey::Home),
        Key::End => return legacy_key(LegacyFinalKey::End),
        Key::CapsLock => FunctionalKey::CapsLock,
        Key::ScrollLock => FunctionalKey::ScrollLock,
        Key::NumLock => FunctionalKey::NumLock,
        Key::PrintScreen => FunctionalKey::PrintScreen,
        Key::Pause => FunctionalKey::Pause,
        Key::Menu => FunctionalKey::Menu,
        Key::Function(f) => return function_key(f),
        Key::Keypad(k) => keypad_key(k),
        Key::Modifier(m) => modifier_key(m),
    };
    u_key(functional as u32)
}

const fn u_key(number: u32) -> KittyKey {
    KittyKey {
        number,
        final_byte: Report::Key.key().final_byte,
    }
}

const fn legacy_key(key: LegacyFinalKey) -> KittyKey {
    KittyKey {
        number: key.number(),
        final_byte: key.final_byte(),
    }
}

const fn function_key(key: FunctionKey) -> KittyKey {
    let legacy = match key {
        FunctionKey::F1 => LegacyFinalKey::F1,
        FunctionKey::F2 => LegacyFinalKey::F2,
        FunctionKey::F3 => LegacyFinalKey::F3,
        FunctionKey::F4 => LegacyFinalKey::F4,
        FunctionKey::F5 => LegacyFinalKey::F5,
        FunctionKey::F6 => LegacyFinalKey::F6,
        FunctionKey::F7 => LegacyFinalKey::F7,
        FunctionKey::F8 => LegacyFinalKey::F8,
        FunctionKey::F9 => LegacyFinalKey::F9,
        FunctionKey::F10 => LegacyFinalKey::F10,
        FunctionKey::F11 => LegacyFinalKey::F11,
        FunctionKey::F12 => LegacyFinalKey::F12,
        // F13〜F35 は 57376 から続く番号。
        _ => return u_key(FunctionalKey::F13 as u32 + key.number() as u32 - 13),
    };
    legacy_key(legacy)
}

const fn keypad_key(key: KeypadKey) -> FunctionalKey {
    match key {
        KeypadKey::Digit0 => FunctionalKey::Keypad0,
        KeypadKey::Digit1 => FunctionalKey::Keypad1,
        KeypadKey::Digit2 => FunctionalKey::Keypad2,
        KeypadKey::Digit3 => FunctionalKey::Keypad3,
        KeypadKey::Digit4 => FunctionalKey::Keypad4,
        KeypadKey::Digit5 => FunctionalKey::Keypad5,
        KeypadKey::Digit6 => FunctionalKey::Keypad6,
        KeypadKey::Digit7 => FunctionalKey::Keypad7,
        KeypadKey::Digit8 => FunctionalKey::Keypad8,
        KeypadKey::Digit9 => FunctionalKey::Keypad9,
        KeypadKey::Decimal => FunctionalKey::KeypadDecimal,
        KeypadKey::Divide => FunctionalKey::KeypadDivide,
        KeypadKey::Multiply => FunctionalKey::KeypadMultiply,
        KeypadKey::Subtract => FunctionalKey::KeypadSubtract,
        KeypadKey::Add => FunctionalKey::KeypadAdd,
        KeypadKey::Enter => FunctionalKey::KeypadEnter,
        KeypadKey::Equal => FunctionalKey::KeypadEqual,
        KeypadKey::Separator => FunctionalKey::KeypadSeparator,
        KeypadKey::Left => FunctionalKey::KeypadLeft,
        KeypadKey::Right => FunctionalKey::KeypadRight,
        KeypadKey::Up => FunctionalKey::KeypadUp,
        KeypadKey::Down => FunctionalKey::KeypadDown,
        KeypadKey::PageUp => FunctionalKey::KeypadPageUp,
        KeypadKey::PageDown => FunctionalKey::KeypadPageDown,
        KeypadKey::Home => FunctionalKey::KeypadHome,
        KeypadKey::End => FunctionalKey::KeypadEnd,
        KeypadKey::Insert => FunctionalKey::KeypadInsert,
        KeypadKey::Delete => FunctionalKey::KeypadDelete,
        KeypadKey::Begin => FunctionalKey::KeypadBegin,
    }
}

const fn modifier_key(key: ModifierKey) -> FunctionalKey {
    match key {
        ModifierKey::LeftShift => FunctionalKey::LeftShift,
        ModifierKey::LeftControl => FunctionalKey::LeftControl,
        ModifierKey::LeftAlt => FunctionalKey::LeftAlt,
        ModifierKey::LeftSuper => FunctionalKey::LeftSuper,
        ModifierKey::LeftHyper => FunctionalKey::LeftHyper,
        ModifierKey::LeftMeta => FunctionalKey::LeftMeta,
        ModifierKey::RightShift => FunctionalKey::RightShift,
        ModifierKey::RightControl => FunctionalKey::RightControl,
        ModifierKey::RightAlt => FunctionalKey::RightAlt,
        ModifierKey::RightSuper => FunctionalKey::RightSuper,
        ModifierKey::RightHyper => FunctionalKey::RightHyper,
        ModifierKey::RightMeta => FunctionalKey::RightMeta,
        ModifierKey::IsoLevel3Shift => FunctionalKey::IsoLevel3Shift,
        ModifierKey::IsoLevel5Shift => FunctionalKey::IsoLevel5Shift,
    }
}

/// キー入力を kitty の形式で `out` の後ろに書く。書いたら `true`、書かなければ `out` を変えずに `false`。
///
/// 書かないのは次のとき。
///
/// - [`KittyFields::event_type`] が `false` で、離したとき（繰り返しは押したときと同じに書く）。
/// - [`Key::Unidentified`] で、確定した字（[`KeyEvent::text`]）が空のとき。字があれば番号 0 で書く
///   （`CSI 0 ; ; 128512 u`、関連する字の欄が無効なら `CSI 0 u`）。離したときの字は空なので、どのキーか分からない
///   字の解放は書かない。
///
/// 欄の省き方:
///
/// - 修飾キーが無く押したときで、関連する字も書かなければ、修飾キーの欄を省く（`CSI 97 u`、`CSI A`）。
/// - 関連する字だけを書くときは、修飾キーの欄を空にする（`CSI 97 ; ; 97 u`）。
/// - 終端が `~` でも `u` でもないキーは、欄が要るときだけ番号の 1 を書く（`CSI 1 ; 1:3 A`）。
///
/// 修飾キーの値は、[`KeyEvent::modifiers`] の 8 つのビットの和に 1 を足したもの。ただし
/// [`KittyFields::lock_modifiers`] が `false` なら、Caps Lock と Num Lock のビットを落としてから足す。関連する字は、離したときでなく、
/// 字に制御文字（U+0020 未満、DEL、C1）が無いときだけ書く。
pub fn write_kitty(out: &mut Vec<u8>, event: &KeyEvent<'_>, fields: KittyFields) -> bool {
    let event_type = match (event.kind, fields.event_type) {
        (KeyEventKind::Release, false) => return false,
        (KeyEventKind::Release, true) => EventType::Release,
        (KeyEventKind::Repeat, true) => EventType::Repeat,
        (KeyEventKind::Press, _) | (KeyEventKind::Repeat, false) => EventType::Press,
    };
    if event.key == Key::Unidentified && event.text.is_empty() {
        return false;
    }
    let key = kitty_key(event.key);
    let modifiers = if fields.lock_modifiers {
        event.modifiers
    } else {
        event
            .modifiers
            .difference(Modifiers::CAPS_LOCK.union(Modifiers::NUM_LOCK))
    };
    let modifiers = u32::from(modifiers.bits());
    let text = fields.text
        && event_type != EventType::Release
        && !event.text.is_empty()
        && !event.text.chars().any(is_control);
    let modifier_field = modifiers != 0 || event_type != EventType::Press;
    let needs_fields = modifier_field || text;

    out.extend_from_slice(&[u8::from(C0::Esc), C1::Csi.esc_final()]);
    // 終端が `u` か `~` なら番号をいつも書き、`A` などは欄が要るときだけ書く。
    if key.is_u() || key.final_byte == LegacyFinalKey::Insert.final_byte() {
        write_decimal(out, u64::from(key.number));
        if let (true, Key::Char(c)) = (fields.alternates, event.key) {
            write_alternates(out, event, c);
        }
    } else if needs_fields {
        write_decimal(out, u64::from(key.number));
    }
    if needs_fields {
        out.push(SEPARATOR);
        if modifier_field {
            write_decimal(out, u64::from(modifiers + MODIFIER_OFFSET));
            if event_type != EventType::Press {
                out.push(SUB_SEPARATOR);
                write_decimal(out, u64::from(u32::from(event_type)));
            }
        }
    }
    if text {
        out.push(SEPARATOR);
        for (i, c) in event.text.chars().enumerate() {
            if i > 0 {
                out.push(SUB_SEPARATOR);
            }
            write_decimal(out, u64::from(u32::from(c)));
        }
    }
    out.push(key.final_byte);
    true
}

/// `:shifted:base`。Shift をかけた字は Shift を押しているときだけ。どちらもキーの字と同じなら書かない。
fn write_alternates(out: &mut Vec<u8>, event: &KeyEvent<'_>, c: char) {
    let shifted = event
        .alternates
        .shifted
        .filter(|&s| Held::of(event.modifiers).shift && s != c);
    let base = event.alternates.base_layout.filter(|&b| b != c);
    if shifted.is_none() && base.is_none() {
        return;
    }
    out.push(SUB_SEPARATOR);
    if let Some(s) = shifted {
        write_decimal(out, u64::from(u32::from(s)));
    }
    if let Some(b) = base {
        out.push(SUB_SEPARATOR);
        write_decimal(out, u64::from(u32::from(b)));
    }
}

/// 関連する字に入れてはいけない制御文字（文書の「Text as code points」: U+0020 未満と C0・C1。DEL も含める）。
fn is_control(c: char) -> bool {
    c < ' ' || ('\u{7f}'..='\u{9f}').contains(&c)
}

#[cfg(test)]
mod tests {
    use super::super::super::key::AlternateKeys;
    use super::*;

    const SHIFT: Modifiers = Modifiers::SHIFT;
    const ALT: Modifiers = Modifiers::ALT;
    const CTRL: Modifiers = Modifiers::CTRL;
    const SUPER: Modifiers = Modifiers::SUPER;
    const REPEAT: KeyEventKind = KeyEventKind::Repeat;
    const RELEASE: KeyEventKind = KeyEventKind::Release;

    /// フラグの数で欄を決めて書く。`test/keyboard.test.ts` のフラグをそのまま使えるようにする。
    fn kitty(event: KeyEvent<'_>, flags: u32) -> Option<String> {
        let mut out = b"x".to_vec();
        let wrote = write_kitty(&mut out, &event, KittyFields::from_flags(flags));
        assert_eq!(wrote, out.len() > 1, "{event:?}");
        wrote.then(|| String::from_utf8(out[1..].to_vec()).unwrap())
    }

    fn s(text: &str) -> Option<String> {
        Some(text.replace("ESC", "\x1b"))
    }

    fn letter(c: char, m: Modifiers) -> KeyEvent<'static> {
        KeyEvent::press(Key::Char(c)).with_modifiers(m)
    }

    fn with(k: Key, m: Modifiers) -> KeyEvent<'static> {
        KeyEvent::press(k).with_modifiers(m)
    }

    #[test]
    fn fields_from_flags() {
        assert_eq!(KittyFields::from_flags(0), KittyFields::NONE);
        assert_eq!(KittyFields::from_flags(1 | 8), KittyFields::NONE);
        assert!(KittyFields::from_flags(2).event_type);
        assert!(KittyFields::from_flags(4).alternates);
        // 関連する字の欄は、フラグ 16 と 8 の両方があるときだけ。
        assert!(!KittyFields::from_flags(16).text);
        assert!(!KittyFields::from_flags(1 | 2 | 4 | 16).text);
        assert!(KittyFields::from_flags(8 | 16).text);
        assert_eq!(
            KittyFields::from_flags(31),
            KittyFields {
                event_type: true,
                alternates: true,
                text: true,
                lock_modifiers: false
            }
        );
    }

    /// `test/keyboard.test.ts` の「kitty flag 1: Esc and modified Esc」。
    #[test]
    fn escape() {
        assert_eq!(kitty(KeyEvent::press(Key::Escape), 1), s("ESC[27u"));
        assert_eq!(kitty(with(Key::Escape, SHIFT), 1), s("ESC[27;2u"));
        assert_eq!(kitty(with(Key::Escape, ALT), 1), s("ESC[27;3u"));
    }

    /// 同「kitty flag 1: Ctrl/Alt/Super with text keys use the unshifted code」。
    #[test]
    fn modified_text_keys() {
        assert_eq!(kitty(letter('a', CTRL), 1), s("ESC[97;5u"));
        assert_eq!(kitty(letter('a', ALT), 1), s("ESC[97;3u"));
        assert_eq!(kitty(letter('a', ALT | SHIFT), 1), s("ESC[97;4u"));
        assert_eq!(kitty(letter('a', CTRL | ALT), 1), s("ESC[97;7u"));
        assert_eq!(kitty(letter('a', SUPER), 1), s("ESC[97;9u"));
        assert_eq!(kitty(letter(' ', CTRL), 1), s("ESC[32;5u"));
        assert_eq!(kitty(letter('1', CTRL), 1), s("ESC[49;5u"));
        assert_eq!(kitty(letter('1', ALT | SHIFT), 1), s("ESC[49;4u"));
        assert_eq!(kitty(letter('[', CTRL), 1), s("ESC[91;5u"));
    }

    /// 同「kitty flag 1: Enter, Tab, Backspace stay legacy unless modified」の kitty の形式の行。
    #[test]
    fn enter_tab_backspace() {
        assert_eq!(kitty(with(Key::Enter, CTRL), 1), s("ESC[13;5u"));
        assert_eq!(kitty(with(Key::Enter, ALT), 1), s("ESC[13;3u"));
        assert_eq!(kitty(with(Key::Tab, SHIFT), 1), s("ESC[9;2u"));
        assert_eq!(kitty(with(Key::Backspace, CTRL), 1), s("ESC[127;5u"));
    }

    /// 同「kitty flag 1: F3 avoids CSI R; other functional keys are unchanged」の kitty の形式の行。
    #[test]
    fn f3() {
        let f3 = Key::Function(FunctionKey::F3);
        assert_eq!(kitty(KeyEvent::press(f3), 1), s("ESC[13~"));
        assert_eq!(kitty(with(f3, SHIFT), 1), s("ESC[13;2~"));
    }

    /// 同「kitty flag 2: event types on keys that are already escape codes」。
    #[test]
    fn event_types() {
        let up = KeyEvent::press(Key::Up);
        assert_eq!(kitty(up, 2), s("ESC[A"));
        assert_eq!(kitty(up.with_kind(REPEAT), 2), s("ESC[1;1:2A"));
        assert_eq!(kitty(up.with_kind(RELEASE), 2), s("ESC[1;1:3A"));
        assert_eq!(
            kitty(with(Key::Up, CTRL).with_kind(RELEASE), 2),
            s("ESC[1;5:3A")
        );
        assert_eq!(
            kitty(KeyEvent::press(Key::Delete).with_kind(REPEAT), 2),
            s("ESC[3;1:2~")
        );
        let f = |n| KeyEvent::press(Key::Function(FunctionKey::from_number(n).unwrap()));
        assert_eq!(kitty(f(1).with_kind(RELEASE), 2), s("ESC[1;1:3P"));
        assert_eq!(kitty(f(5).with_kind(RELEASE), 2), s("ESC[15;1:3~"));
        assert_eq!(kitty(f(3).with_kind(REPEAT), 2), s("ESC[13;1:2~"));
        let esc = KeyEvent::press(Key::Escape);
        assert_eq!(kitty(esc.with_kind(REPEAT), 1 | 2), s("ESC[27;1:2u"));
        assert_eq!(kitty(esc.with_kind(RELEASE), 1 | 2), s("ESC[27;1:3u"));
        assert_eq!(
            kitty(letter('a', CTRL).with_kind(RELEASE), 1 | 2),
            s("ESC[97;5:3u")
        );
        assert_eq!(
            kitty(letter('a', CTRL).with_kind(REPEAT), 1 | 2),
            s("ESC[97;5:2u")
        );
        // 同「KeyHandler: flag 2 without flag 8 sends the release of a text key」の離す。
        assert_eq!(
            kitty(KeyEvent::press(Key::Char('\\')).with_kind(RELEASE), 2),
            s("ESC[92;1:3u")
        );
    }

    /// フラグ 2 が無いとき、繰り返しは押したときと同じ、離したときは書かない。
    ///
    /// ブラウザー版の `evaluateKeyboardEvent` は、フラグ 2 が無いと離したときも押したときとして書く
    /// （`test/keyboard.test.ts` の「kitty flags: eventType is ignored without flag 2」）が、これは `KeyHandler` が
    /// フラグ 2 の無いときに keyup で呼ばないことに頼っていて、端末から見たバイト列は変わらない。
    #[test]
    fn without_event_types() {
        let a = KeyEvent::press(Key::Char('a'));
        assert_eq!(kitty(a.with_kind(REPEAT), 8), s("ESC[97u"));
        assert_eq!(kitty(a.with_kind(RELEASE), 8), None);
        assert_eq!(kitty(KeyEvent::press(Key::Up).with_kind(RELEASE), 1), None);
    }

    /// 同「kitty flag 8: every key is an escape code」。
    #[test]
    fn all_keys() {
        assert_eq!(kitty(letter('a', Modifiers::NONE), 8), s("ESC[97u"));
        assert_eq!(kitty(letter('a', SHIFT), 8), s("ESC[97;2u"));
        assert_eq!(kitty(letter('a', CTRL), 8), s("ESC[97;5u"));
        assert_eq!(kitty(letter(' ', Modifiers::NONE), 8), s("ESC[32u"));
        assert_eq!(kitty(letter('1', Modifiers::NONE), 8), s("ESC[49u"));
        assert_eq!(kitty(letter('1', SHIFT), 8), s("ESC[49;2u"));
        assert_eq!(kitty(KeyEvent::press(Key::Enter), 8), s("ESC[13u"));
        assert_eq!(kitty(KeyEvent::press(Key::Tab), 8), s("ESC[9u"));
        assert_eq!(kitty(with(Key::Tab, SHIFT), 8), s("ESC[9;2u"));
        assert_eq!(kitty(KeyEvent::press(Key::Backspace), 8), s("ESC[127u"));
        assert_eq!(kitty(KeyEvent::press(Key::Escape), 8), s("ESC[27u"));
        assert_eq!(kitty(KeyEvent::press(Key::Up), 8), s("ESC[A"));
        assert_eq!(kitty(with(Key::Up, SHIFT), 8), s("ESC[1;2A"));
        let f = |n| KeyEvent::press(Key::Function(FunctionKey::from_number(n).unwrap()));
        assert_eq!(kitty(f(1), 8), s("ESC[P"));
        assert_eq!(kitty(f(3), 8), s("ESC[13~"));
        assert_eq!(kitty(f(5), 8), s("ESC[15~"));
        assert_eq!(kitty(f(13), 8), s("ESC[57376u"));
        assert_eq!(kitty(f(35), 8), s("ESC[57398u"));
        assert_eq!(kitty(KeyEvent::press(Key::CapsLock), 8), s("ESC[57358u"));
        assert_eq!(kitty(KeyEvent::press(Key::Pause), 8), s("ESC[57362u"));
    }

    /// 同「kitty flag 8: modifier keys alone and the keypad」。
    #[test]
    fn modifier_keys_and_keypad() {
        let shift_l = with(Key::Modifier(ModifierKey::LeftShift), SHIFT);
        assert_eq!(kitty(shift_l, 8), s("ESC[57441;2u"));
        assert_eq!(kitty(shift_l.with_kind(REPEAT), 8 | 2), s("ESC[57441;2:2u"));
        assert_eq!(
            kitty(
                KeyEvent::press(Key::Modifier(ModifierKey::LeftShift)).with_kind(RELEASE),
                8 | 2
            ),
            s("ESC[57441;1:3u")
        );
        assert_eq!(
            kitty(with(Key::Modifier(ModifierKey::LeftControl), CTRL), 8),
            s("ESC[57442;5u")
        );
        assert_eq!(
            kitty(with(Key::Modifier(ModifierKey::RightAlt), ALT), 8),
            s("ESC[57449;3u")
        );
        assert_eq!(
            kitty(with(Key::Modifier(ModifierKey::LeftSuper), SUPER), 8),
            s("ESC[57444;9u")
        );
        assert_eq!(
            kitty(
                KeyEvent::press(Key::Modifier(ModifierKey::IsoLevel3Shift)),
                8
            ),
            s("ESC[57453u")
        );
        let kp = |k| KeyEvent::press(Key::Keypad(k));
        assert_eq!(kitty(kp(KeypadKey::Enter), 8), s("ESC[57414u"));
        assert_eq!(kitty(kp(KeypadKey::Digit5), 8), s("ESC[57404u"));
        assert_eq!(kitty(kp(KeypadKey::Add), 8), s("ESC[57413u"));
        assert_eq!(kitty(kp(KeypadKey::Left), 8), s("ESC[57417u"));
        assert_eq!(kitty(kp(KeypadKey::Begin), 8), s("ESC[57427u"));
    }

    /// 同「kitty flag 16: the text the key makes」。
    #[test]
    fn associated_text() {
        let all = 8 | 16;
        let typed = |c, m, text| letter(c, m).with_text(text);
        assert_eq!(
            kitty(typed('a', Modifiers::NONE, "a"), all),
            s("ESC[97;;97u")
        );
        assert_eq!(kitty(typed('a', SHIFT, "A"), all), s("ESC[97;2;65u"));
        assert_eq!(
            kitty(typed(' ', Modifiers::NONE, " "), all),
            s("ESC[32;;32u")
        );
        assert_eq!(kitty(typed('1', SHIFT, "!"), all), s("ESC[49;2;33u"));
        assert_eq!(
            kitty(typed('é', Modifiers::NONE, "é"), all),
            s("ESC[233;;233u")
        );
        // どのキーか分からない字は番号 0。
        assert_eq!(kitty(KeyEvent::text_input("😀"), all), s("ESC[0;;128512u"));
        let a = typed('a', Modifiers::NONE, "a");
        assert_eq!(kitty(a.with_kind(REPEAT), all | 2), s("ESC[97;1:2;97u"));
        assert_eq!(
            kitty(KeyEvent::press(Key::Char('a')).with_kind(RELEASE), all | 2),
            s("ESC[97;1:3u")
        );
        // 字を作らないキーには添えない。
        assert_eq!(
            kitty(KeyEvent::press(Key::Enter).with_text("\r"), all),
            s("ESC[13u")
        );
        assert_eq!(kitty(KeyEvent::press(Key::Escape), all), s("ESC[27u"));
        assert_eq!(kitty(KeyEvent::press(Key::Up), all), s("ESC[A"));
        assert_eq!(
            kitty(with(Key::Modifier(ModifierKey::LeftShift), SHIFT), all),
            s("ESC[57441;2u")
        );
        assert_eq!(
            kitty(
                KeyEvent::press(Key::Keypad(KeypadKey::Digit5)).with_text("5"),
                all
            ),
            s("ESC[57404;;53u")
        );
        // Control・Alt つきの字に字を添えないのは呼ぶ側の選択（ここでは text を無効にして渡す）。
        let ctrl_a = typed('a', CTRL, "a");
        assert_eq!(
            kitty(ctrl_a, 1 | 16),
            s("ESC[97;5u"),
            "フラグ 8 が無ければ字を添えない"
        );
        // 2 つ以上のコードポイントは `:` で区切る。
        assert_eq!(
            kitty(typed('´', Modifiers::NONE, "´´"), all),
            s("ESC[180;;180:180u")
        );
    }

    /// どのキーか分からない入力。字があればキーの番号 0 で書く（kitty の文書の「Text as code points」。ブラウザー版の
    /// `src/kitty-keyboard.ts` と同じバイト列）。字が無ければ書かない。
    #[test]
    fn unidentified() {
        // 同「kitty flags 2|4|8|16 together」: 字の無い Unidentified は押しても離しても書かない。
        let none = KeyEvent::press(Key::Unidentified);
        assert_eq!(kitty(none, 2 | 4 | 8 | 16), None);
        assert_eq!(kitty(none.with_kind(RELEASE), 2 | 4 | 8 | 16), None);
        // 字があれば番号 0。関連する字の欄が無効なら `CSI 0 u`。
        assert_eq!(kitty(KeyEvent::text_input("😀"), 8), s("ESC[0u"));
        assert_eq!(
            kitty(KeyEvent::text_input("😀"), 8 | 4 | 16),
            s("ESC[0;;128512u")
        );
        assert_eq!(
            kitty(KeyEvent::text_input("日本").with_modifiers(SHIFT), 8 | 16),
            s("ESC[0;2;26085:26412u")
        );
        assert_eq!(
            kitty_key(Key::Unidentified),
            KittyKey {
                number: 0,
                final_byte: b'u'
            }
        );
    }

    /// 同「kitty flag 4: shifted key and base layout key」。
    #[test]
    fn alternate_keys() {
        let shifted = |c, s_, m| letter(c, m).with_alternates(AlternateKeys::NONE.with_shifted(s_));
        assert_eq!(kitty(shifted('a', 'A', SHIFT), 8 | 4), s("ESC[97:65;2u"));
        assert_eq!(
            kitty(shifted('a', 'A', Modifiers::NONE), 8 | 4),
            s("ESC[97u")
        );
        assert_eq!(
            kitty(shifted('a', 'A', CTRL | SHIFT), 1 | 4),
            s("ESC[97:65;6u")
        );
        assert_eq!(
            kitty(shifted('1', '!', SHIFT | CTRL), 1 | 4),
            s("ESC[49:33;6u")
        );
        let cyrillic = |m| {
            letter('с', m)
                .with_alternates(AlternateKeys::NONE.with_shifted('С').with_base_layout('c'))
        };
        assert_eq!(kitty(cyrillic(CTRL), 1 | 4), s("ESC[1089::99;5u"));
        assert_eq!(
            kitty(cyrillic(CTRL | SHIFT), 1 | 4),
            s("ESC[1089:1057:99;6u")
        );
        assert_eq!(kitty(cyrillic(CTRL), 1), s("ESC[1089;5u"));
        // キーの字と同じ代替キーは書かない。
        let same = letter('a', SHIFT)
            .with_alternates(AlternateKeys::NONE.with_shifted('a').with_base_layout('a'));
        assert_eq!(kitty(same, 4), s("ESC[97;2u"));
        // 機能キーには付けない。
        assert_eq!(
            kitty(
                KeyEvent::press(Key::Up).with_alternates(AlternateKeys::NONE.with_base_layout('x')),
                4
            ),
            s("ESC[A")
        );
        // 同「kitty flag 1/4: macOptionIsMeta letters follow the layout (Dvorak)」: Dvorak の e のキー。
        let dvorak_e = letter('e', ALT).with_alternates(AlternateKeys::NONE.with_base_layout('d'));
        assert_eq!(kitty(dvorak_e, 1 | 4), s("ESC[101::100;3u"));
    }

    /// 同「kitty flags 2|4|8|16 together」。
    #[test]
    fn all_flags() {
        let all = 2 | 4 | 8 | 16;
        let shift_a = letter('a', SHIFT)
            .with_alternates(AlternateKeys::NONE.with_shifted('A'))
            .with_text("A");
        assert_eq!(kitty(shift_a, all), s("ESC[97:65;2;65u"));
        assert_eq!(
            kitty(shift_a.with_kind(REPEAT), all),
            s("ESC[97:65;2:2;65u")
        );
        assert_eq!(
            kitty(shift_a.with_kind(RELEASE).with_text(""), all),
            s("ESC[97:65;2:3u")
        );
        assert_eq!(
            kitty(KeyEvent::press(Key::Char('a')).with_kind(RELEASE), all),
            s("ESC[97;1:3u")
        );
        assert_eq!(
            kitty(KeyEvent::press(Key::Enter).with_kind(RELEASE), all),
            s("ESC[13;1:3u")
        );
        assert_eq!(
            kitty(KeyEvent::press(Key::Backspace).with_kind(REPEAT), all),
            s("ESC[127;1:2u")
        );
        assert_eq!(
            kitty(KeyEvent::press(Key::Up).with_kind(RELEASE), all),
            s("ESC[1;1:3A")
        );
    }

    /// 関連する字に制御文字があれば、字の欄を書かない。
    #[test]
    fn control_text_is_not_written() {
        for text in ["\x01", "a\x7f", "\u{85}"] {
            assert_eq!(
                kitty(KeyEvent::press(Key::Char('a')).with_text(text), 8 | 16),
                s("ESC[97u"),
                "{text:?}"
            );
        }
    }

    /// 修飾キーの値は、ロックの欄が有効なら 8 つのビットすべてに 1 を足す。
    #[test]
    fn all_modifier_bits() {
        let locks = KittyFields {
            lock_modifiers: true,
            ..KittyFields::NONE
        };
        let write = |event: KeyEvent<'_>| {
            let mut out = Vec::new();
            assert!(write_kitty(&mut out, &event, locks));
            String::from_utf8(out).unwrap()
        };
        let m = Modifiers::from_bits(u8::MAX);
        assert_eq!(Some(write(letter('a', m))), s("ESC[97;256u"));
        assert_eq!(
            Some(write(with(Key::Home, Modifiers::NUM_LOCK))),
            s("ESC[1;129H")
        );
    }

    /// ロックの欄が無効なら（フラグから作ったときはいつも）、Caps Lock と Num Lock のビットを書かない。
    /// ブラウザー版の `src/kitty-keyboard.ts` と同じバイト列。
    #[test]
    fn lock_bits_are_dropped() {
        let caps = Modifiers::CAPS_LOCK;
        let num = Modifiers::NUM_LOCK;
        assert_eq!(kitty(letter('a', caps | CTRL), 1), s("ESC[97;5u"));
        assert_eq!(kitty(letter('a', caps | num), 1), s("ESC[97u"));
        assert_eq!(kitty(with(Key::Home, num), 1), s("ESC[H"));
        assert_eq!(kitty(with(Key::Home, num | SHIFT), 31), s("ESC[1;2H"));
        // ロックのほかの 6 つのビットは書く。
        assert_eq!(
            kitty(letter('a', Modifiers::from_bits(u8::MAX)), 1),
            s("ESC[97;64u")
        );
    }

    /// 番号の表を、`terminal-control-functions` の文書の表の値と照らす。
    #[test]
    fn key_numbers() {
        let u = |n| KittyKey {
            number: n,
            final_byte: b'u',
        };
        let k = |n, f| KittyKey {
            number: n,
            final_byte: f,
        };
        assert_eq!(kitty_key(Key::Char('a')), u(97));
        assert_eq!(kitty_key(Key::Escape), u(27));
        assert_eq!(kitty_key(Key::Enter), u(13));
        assert_eq!(kitty_key(Key::Tab), u(9));
        assert_eq!(kitty_key(Key::Backspace), u(127));
        assert_eq!(kitty_key(Key::Insert), k(2, b'~'));
        assert_eq!(kitty_key(Key::Delete), k(3, b'~'));
        assert_eq!(kitty_key(Key::Left), k(1, b'D'));
        assert_eq!(kitty_key(Key::PageDown), k(6, b'~'));
        assert_eq!(kitty_key(Key::End), k(1, b'F'));
        assert_eq!(kitty_key(Key::Menu), u(57363));
        for (i, f) in FunctionKey::ALL.into_iter().enumerate().skip(12) {
            assert_eq!(kitty_key(Key::Function(f)), u(57376 + i as u32 - 12));
        }
        for d in 0..10 {
            assert_eq!(
                kitty_key(Key::Keypad(KeypadKey::from_digit(d).unwrap())),
                u(57399 + u32::from(d))
            );
        }
        assert_eq!(kitty_key(Key::Keypad(KeypadKey::Delete)), u(57426));
        assert_eq!(kitty_key(Key::Modifier(ModifierKey::RightMeta)), u(57452));
        assert_eq!(
            kitty_key(Key::Modifier(ModifierKey::IsoLevel5Shift)),
            u(57454)
        );
        assert!(kitty_key(Key::Char('x')).is_u());
        assert!(!kitty_key(Key::Up).is_u());
    }
}
