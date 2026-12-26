//! 従来の形式（xterm の ctlseqs の「PC-Style Function Keys」と制御文字）でのキーの書き出し。
//!
//! kitty の文書「Comprehensive keyboard handling in terminals」の「Legacy key event encoding」に合わせる。字のキーは、文書より
//! 多くの組み合わせを従来の形式で送る kitty 本体に合わせる（[`char_key`]）。

use super::key::{AlternateKeys, FunctionKey, Key, KeyEvent, KeyEventKind, KeypadKey, Modifiers};
use super::Held;
use terminal_specs::spec::ecma48::{write_csi, CsiKey, C0, DEL};
use terminal_specs::spec::kitty::keyboard::{control_byte, MODIFIER_HYPER, MODIFIER_META};
use terminal_specs::spec::xterm::{
    write_cursor_key, write_tilde_key, CursorKey, TildeKey, BACK_TAB_FINAL, KEY_MODIFIER_ALT,
    KEY_MODIFIER_CONTROL, KEY_MODIFIER_META, KEY_MODIFIER_SHIFT,
};

const ESC: u8 = C0::Esc as u8;

/// 従来の形式の書き方の設定。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct LegacyOptions {
    /// アプリケーションカーソルキー（DECCKM）。修飾キーの無い矢印・Home・End を `SS3` で書く。
    pub application_cursor_keys: bool,
}

/// キー入力を従来の形式で `out` の後ろに書く。書いたら `true`、このキー入力が従来の形式でバイト列を持たなければ
/// 何も書かずに `false`。
///
/// 修飾キーが無いか Shift だけのときの字（[`is_legacy_text`] が `true` のキー入力）は、[`KeyEvent::text`] をそのまま書く。
/// ブラウザーではこれらの字の一部（空白、2 つ以上の UTF-16 の単位になる字、どのキーか分からない字）を keydown ではなく
/// keypress・input で送るが、端末が受け取るバイト列は同じ。
///
/// Control・Alt つきの字は、DOM の `keyCode` ではなくキーの字（[`Key::Char`]）で決める（[`legacy_ascii`]）。
///
/// `false` になるのは次のとき。
///
/// - 離したとき。繰り返しは押したときと同じに書く。
/// - Super つきの矢印、Shift か Control つきの Insert、Shift つきの Page Up・Page Down（画面のスクロールは
///   呼ぶ側が受け持つ）。
/// - F13〜F35、Caps Lock などのロックのキー・Print Screen・Pause・メディアキー、修飾キー単独。
/// - 字のキーで、従来の形式に書き方が無い組み合わせ（Super・Hyper・Meta つき、Control+Shift+英字 など）。呼ぶ側が kitty の
///   形式で送る。
/// - 字を書く場面で [`KeyEvent::text`] が空のとき。
///
/// 修飾キーは、Shift・Alt・Control・Super を xterm の値（Super は meta の 8）にする。xterm に無い Hyper・Meta は、kitty
/// keyboard protocol の値（16・32）を足す。ロックの状態は落とす（kitty の仕様の「Legacy functional keys」と同じ）。
pub(crate) fn write_legacy(
    out: &mut Vec<u8>,
    event: &KeyEvent<'_>,
    options: LegacyOptions,
) -> bool {
    if event.kind == KeyEventKind::Release {
        return false;
    }
    if is_legacy_text(event) {
        return write_text(out, event.text);
    }
    let held = Held::of(event.modifiers);
    let value = modifier_value(event.modifiers);
    let app = options.application_cursor_keys;
    match event.key {
        Key::Escape => {
            if held.alt {
                out.push(ESC);
            }
            out.push(ESC);
            true
        }
        Key::Enter | Key::Keypad(KeypadKey::Enter) => {
            if held.alt {
                out.push(ESC);
            }
            out.push(C0::Cr.into());
            true
        }
        Key::Tab => {
            if held.alt {
                out.push(ESC);
            }
            if held.shift {
                write_csi(out, CsiKey::new(None, None, BACK_TAB_FINAL), []);
            } else {
                out.push(C0::Ht.into());
            }
            true
        }
        Key::Backspace => {
            if held.alt {
                out.push(ESC);
            }
            out.push(if held.ctrl { C0::Bs.into() } else { DEL });
            true
        }
        Key::Up | Key::Keypad(KeypadKey::Up) => arrow(out, CursorKey::Up, held, value, app),
        Key::Down | Key::Keypad(KeypadKey::Down) => arrow(out, CursorKey::Down, held, value, app),
        Key::Right | Key::Keypad(KeypadKey::Right) => {
            arrow(out, CursorKey::Right, held, value, app)
        }
        Key::Left | Key::Keypad(KeypadKey::Left) => arrow(out, CursorKey::Left, held, value, app),
        Key::Home | Key::Keypad(KeypadKey::Home) => {
            write_cursor_key(out, CursorKey::Home, value, app);
            true
        }
        Key::End | Key::Keypad(KeypadKey::End) => {
            write_cursor_key(out, CursorKey::End, value, app);
            true
        }
        Key::Keypad(KeypadKey::Begin) => {
            write_cursor_key(out, CursorKey::KeypadBegin, value, app);
            true
        }
        Key::Insert | Key::Keypad(KeypadKey::Insert) => {
            // Control・Shift つきはコピーと貼り付けに使われることがあるので送らない。
            if held.shift || held.ctrl {
                return false;
            }
            write_tilde_key(out, TildeKey::Insert, value);
            true
        }
        Key::Delete | Key::Keypad(KeypadKey::Delete) => {
            write_tilde_key(out, TildeKey::Delete, value);
            true
        }
        Key::PageUp | Key::Keypad(KeypadKey::PageUp) => page(out, TildeKey::PageUp, held, value),
        Key::PageDown | Key::Keypad(KeypadKey::PageDown) => {
            page(out, TildeKey::PageDown, held, value)
        }
        Key::Function(key) => function_key(out, key, value, app),
        Key::Menu => {
            write_tilde_key(out, TildeKey::Menu, value);
            true
        }
        Key::Char(c) => char_key(out, event, c, held),
        // どのキーか分からない字は、Control・Alt・Super・Hyper・Meta があると送らない。テンキーの数字と記号は、呼ぶ側が
        // 字のキーに替えて渡す。
        Key::Keypad(_)
        | Key::Unidentified
        | Key::CapsLock
        | Key::ScrollLock
        | Key::NumLock
        | Key::PrintScreen
        | Key::Pause
        | Key::Media(_)
        | Key::Modifier(_) => false,
    }
}

/// [`write_legacy`] が、このキー入力を [`KeyEvent::text`] そのままで書くか（書く字が空でも `true`）。
///
/// 字のキー・テンキーの数字と記号・[`Key::Unidentified`] を、Shift のほかの修飾キーなしで押した（繰り返した）とき。
/// ブラウザーは、この種類のキー入力の一部を keydown ではなく keypress・input で送るので、呼ぶ側が見分けるのに使う。
pub(super) fn is_legacy_text(event: &KeyEvent<'_>) -> bool {
    let held = Held::of(event.modifiers);
    if event.kind == KeyEventKind::Release || held.ctrl || held.alt || held.command() {
        return false;
    }
    match event.key {
        Key::Char(_) | Key::Unidentified => true,
        Key::Keypad(key) => types_text(key),
        _ => false,
    }
}

/// テンキーのキーが字を打つか（数字と記号）。移動のキー・Enter・真ん中のキーは打たない。
pub(super) fn types_text(key: KeypadKey) -> bool {
    !matches!(
        key,
        KeypadKey::Enter
            | KeypadKey::Left
            | KeypadKey::Right
            | KeypadKey::Up
            | KeypadKey::Down
            | KeypadKey::PageUp
            | KeypadKey::PageDown
            | KeypadKey::Home
            | KeypadKey::End
            | KeypadKey::Insert
            | KeypadKey::Delete
            | KeypadKey::Begin
    )
}

/// 修飾キーの値の和。xterm の値（Shift 1・Alt 2・Control 4・meta 8）と、kitty keyboard protocol の Hyper 16・Meta 32。
/// 0 なら修飾キーが無い。
fn modifier_value(modifiers: Modifiers) -> u32 {
    let held = Held::of(modifiers);
    u32::from(held.shift) * KEY_MODIFIER_SHIFT
        + u32::from(held.alt) * KEY_MODIFIER_ALT
        + u32::from(held.ctrl) * KEY_MODIFIER_CONTROL
        + u32::from(held.sup) * KEY_MODIFIER_META
        + u32::from(held.hyper) * MODIFIER_HYPER
        + u32::from(held.meta) * MODIFIER_META
}

/// 矢印。Super つきは送らない。
fn arrow(out: &mut Vec<u8>, key: CursorKey, held: Held, value: u32, app: bool) -> bool {
    if held.sup {
        return false;
    }
    write_cursor_key(out, key, value, app);
    true
}

/// Page Up・Page Down。Shift つきは送らない（画面のスクロール）。
fn page(out: &mut Vec<u8>, key: TildeKey, held: Held, value: u32) -> bool {
    if held.shift {
        return false;
    }
    write_tilde_key(out, key, value);
    true
}

/// F1〜F12。F13 以降は送らない。修飾キーつきの F3 は、`CSI 1 ; m R` がカーソル位置の報告とぶつかるので `CSI 13 ; m ~`。
fn function_key(out: &mut Vec<u8>, key: FunctionKey, value: u32, app: bool) -> bool {
    let cursor = match key {
        FunctionKey::F1 => Some(CursorKey::F1),
        FunctionKey::F2 => Some(CursorKey::F2),
        FunctionKey::F3 if value == 0 => Some(CursorKey::F3),
        FunctionKey::F4 => Some(CursorKey::F4),
        _ => None,
    };
    if let Some(cursor) = cursor {
        write_cursor_key(out, cursor, value, app);
        return true;
    }
    let tilde = match key {
        FunctionKey::F3 => TildeKey::F3,
        FunctionKey::F5 => TildeKey::F5,
        FunctionKey::F6 => TildeKey::F6,
        FunctionKey::F7 => TildeKey::F7,
        FunctionKey::F8 => TildeKey::F8,
        FunctionKey::F9 => TildeKey::F9,
        FunctionKey::F10 => TildeKey::F10,
        FunctionKey::F11 => TildeKey::F11,
        FunctionKey::F12 => TildeKey::F12,
        _ => return false,
    };
    write_tilde_key(out, tilde, value);
    true
}

/// 確定した字をそのまま書く。空なら書かない。
fn write_text(out: &mut Vec<u8>, text: &str) -> bool {
    out.extend_from_slice(text.as_bytes());
    !text.is_empty()
}

/// Shift のほかの修飾キーが付いた字のキー（付いていない字は [`is_legacy_text`] の側で書く）。
///
/// [`legacy_ascii`] の字を、Control があれば [`control_byte`] の表で写し、Alt があれば `ESC` を前に付けて書く。字が
/// 無いときと、Super・Hyper・Meta つきは書かない。
fn char_key(out: &mut Vec<u8>, event: &KeyEvent<'_>, c: char, held: Held) -> bool {
    if held.command() {
        return false;
    }
    let Some(ascii) = legacy_ascii(c, event.alternates, held) else {
        return false;
    };
    if held.alt {
        out.push(ESC);
    }
    out.push(if held.ctrl {
        control_byte(ascii)
    } else {
        ascii
    });
    true
}

/// Control・Alt つきの字のキーを、従来の形式で書くときの ASCII の字。書き方が無ければ `None`。kitty 本体に合わせる。
///
/// - Shift なし: キーの字。ASCII でなければ、標準の配列で同じ位置にある字（ロシア語配列の `с` のキーは `c`、ドイツ語配列の
///   `ü` のキーは `[`）。
/// - Shift あり: いまの配列で Shift をかけた字。分からなければ US 配列の Shift の字。キーの字と変わらなければ（テンキー
///   の数字など）`None`。ただし US 配列でない配列では、呼ぶ側が Shift なしの字を知らず、キーの字に Shift をかけた字を入れる
///   ことがある（ブラウザーでは、ドイツ語配列の Shift+`#` は、キーの字も `'`）ので、その字にする。
///   Control+Shift+英字は `None`。文書は Control+Shift を全部 `CSI u` で送るとしているが、kitty 本体は英字のほかを
///   Shift をかけた字で送る（Control+Shift+`-` は `_` の US）。
/// - 空白: Control と Alt の両方に Shift を足したときだけ `None`。
fn legacy_ascii(c: char, alternates: AlternateKeys, held: Held) -> Option<u8> {
    let printable = |c: char| u8::try_from(c).ok().filter(|a| matches!(a, b' '..=b'~'));
    let key = printable(c).map(|a| a.to_ascii_lowercase());
    if !held.shift {
        return key.or_else(|| alternates.base_layout.and_then(printable));
    }
    match key {
        Some(b' ') => key.filter(|_| !(held.ctrl && held.alt)),
        Some(b'a'..=b'z') if held.ctrl => None,
        _ => alternates
            .shifted
            .map_or_else(|| key.and_then(us_shifted), printable)
            .filter(|&shifted| Some(shifted) != key || alternates.base_layout.is_some()),
    }
}

/// US 配列で Shift をかけた字。
fn us_shifted(a: u8) -> Option<u8> {
    Some(match a {
        b'a'..=b'z' => a.to_ascii_uppercase(),
        b'0'..=b'9' => b")!@#$%^&*("[usize::from(a - b'0')],
        b';' => b':',
        b'=' => b'+',
        b',' => b'<',
        b'-' => b'_',
        b'.' => b'>',
        b'/' => b'?',
        b'`' => b'~',
        b'[' => b'{',
        b'\\' => b'|',
        b']' => b'}',
        b'\'' => b'"',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::key::ModifierKey;
    use super::*;

    const SHIFT: Modifiers = Modifiers::SHIFT;
    const ALT: Modifiers = Modifiers::ALT;
    const CTRL: Modifiers = Modifiers::CTRL;
    const SUPER: Modifiers = Modifiers::SUPER;

    fn legacy(event: KeyEvent<'_>, app: bool) -> Option<Vec<u8>> {
        let mut out = b"x".to_vec();
        let wrote = write_legacy(
            &mut out,
            &event,
            LegacyOptions {
                application_cursor_keys: app,
            },
        );
        assert_eq!(wrote, out.len() > 1, "{event:?}");
        wrote.then(|| out[1..].to_vec())
    }

    fn key(event: KeyEvent<'_>) -> Option<Vec<u8>> {
        legacy(event, false)
    }

    fn with(k: Key, m: Modifiers) -> KeyEvent<'static> {
        KeyEvent::press(k).with_modifiers(m)
    }

    fn char_with(c: char, m: Modifiers) -> KeyEvent<'static> {
        with(Key::Char(c), m)
    }

    /// 標準の配列（US 配列）で同じ位置にある字が `base` のキー。
    fn with_base_layout(c: char, base: char, m: Modifiers) -> KeyEvent<'static> {
        char_with(c, m).with_alternates(AlternateKeys::NONE.with_base_layout(base))
    }

    fn bytes(s: &str) -> Option<Vec<u8>> {
        Some(s.as_bytes().to_vec())
    }

    /// `test/keyboard.test.ts` の「keys: Enter, Backspace, Tab, Esc」。
    #[test]
    fn enter_backspace_tab_esc() {
        assert_eq!(key(KeyEvent::press(Key::Enter)), bytes("\r"));
        assert_eq!(key(with(Key::Enter, ALT)), bytes("\x1b\r"));
        assert_eq!(key(KeyEvent::press(Key::Backspace)), bytes("\x7f"));
        assert_eq!(key(with(Key::Backspace, CTRL)), bytes("\x08"));
        assert_eq!(key(with(Key::Backspace, ALT)), bytes("\x1b\x7f"));
        assert_eq!(key(KeyEvent::press(Key::Tab)), bytes("\t"));
        assert_eq!(key(with(Key::Tab, SHIFT)), bytes("\x1b[Z"));
        assert_eq!(key(with(Key::Tab, ALT)), bytes("\x1b\t"));
        assert_eq!(key(with(Key::Tab, ALT | SHIFT)), bytes("\x1b\x1b[Z"));
        assert_eq!(key(KeyEvent::press(Key::Escape)), bytes("\x1b"));
        assert_eq!(key(with(Key::Escape, ALT)), bytes("\x1b\x1b"));
    }

    /// 同「keys: arrows switch between CSI and SS3 with the cursor key mode」。
    #[test]
    fn arrows() {
        for (k, l) in [
            (Key::Up, "A"),
            (Key::Down, "B"),
            (Key::Right, "C"),
            (Key::Left, "D"),
        ] {
            assert_eq!(key(KeyEvent::press(k)), bytes(&format!("\x1b[{l}")));
            assert_eq!(
                legacy(KeyEvent::press(k), true),
                bytes(&format!("\x1bO{l}"))
            );
            assert_eq!(legacy(with(k, SHIFT), true), bytes(&format!("\x1b[1;2{l}")));
            assert_eq!(key(with(k, ALT)), bytes(&format!("\x1b[1;3{l}")));
            assert_eq!(key(with(k, CTRL)), bytes(&format!("\x1b[1;5{l}")));
            assert_eq!(key(with(k, SHIFT | CTRL)), bytes(&format!("\x1b[1;6{l}")));
            assert_eq!(key(with(k, SUPER)), None);
        }
    }

    /// 同「keys: Home, End, Insert, Delete, PageUp, PageDown」。
    #[test]
    fn editing_keys() {
        assert_eq!(key(KeyEvent::press(Key::Home)), bytes("\x1b[H"));
        assert_eq!(legacy(KeyEvent::press(Key::Home), true), bytes("\x1bOH"));
        assert_eq!(key(with(Key::Home, CTRL)), bytes("\x1b[1;5H"));
        assert_eq!(key(KeyEvent::press(Key::End)), bytes("\x1b[F"));
        assert_eq!(legacy(KeyEvent::press(Key::End), true), bytes("\x1bOF"));
        assert_eq!(key(with(Key::End, SHIFT)), bytes("\x1b[1;2F"));
        assert_eq!(key(KeyEvent::press(Key::Insert)), bytes("\x1b[2~"));
        assert_eq!(key(with(Key::Insert, SHIFT)), None);
        assert_eq!(key(with(Key::Insert, CTRL)), None);
        assert_eq!(key(with(Key::Insert, ALT)), bytes("\x1b[2;3~"));
        assert_eq!(key(KeyEvent::press(Key::Delete)), bytes("\x1b[3~"));
        assert_eq!(key(with(Key::Delete, ALT)), bytes("\x1b[3;3~"));
        assert_eq!(key(KeyEvent::press(Key::PageUp)), bytes("\x1b[5~"));
        assert_eq!(key(KeyEvent::press(Key::PageDown)), bytes("\x1b[6~"));
        assert_eq!(key(with(Key::PageUp, CTRL)), bytes("\x1b[5;5~"));
        assert_eq!(key(with(Key::PageDown, CTRL)), bytes("\x1b[6;5~"));
        assert_eq!(key(with(Key::PageUp, ALT)), bytes("\x1b[5;3~"));
        // Shift+PageUp・PageDown は画面のスクロール（呼ぶ側）なので送らない。
        assert_eq!(key(with(Key::PageUp, SHIFT)), None);
        assert_eq!(key(with(Key::PageDown, SHIFT)), None);
        // Super つきの Home・Delete は修飾キーの値 9 で書く。
        assert_eq!(key(with(Key::Home, SUPER)), bytes("\x1b[1;9H"));
        assert_eq!(key(with(Key::Delete, SUPER)), bytes("\x1b[3;9~"));
    }

    /// 同「keys: F1 to F12, with and without modifiers」。
    #[test]
    fn function_keys() {
        let plain = [
            "OP", "OQ", "OR", "OS", "[15~", "[17~", "[18~", "[19~", "[20~", "[21~", "[23~", "[24~",
        ];
        let shifted = [
            "[1;2P", "[1;2Q", "[13;2~", "[1;2S", "[15;2~", "[17;2~", "[18;2~", "[19;2~", "[20;2~",
            "[21;2~", "[23;2~", "[24;2~",
        ];
        for (i, (p, s)) in plain.iter().zip(shifted).enumerate() {
            let f = Key::Function(FunctionKey::ALL[i]);
            assert_eq!(key(KeyEvent::press(f)), bytes(&format!("\x1b{p}")));
            // F1〜F4 は DECCKM に依らず SS3。
            assert_eq!(legacy(KeyEvent::press(f), true), bytes(&format!("\x1b{p}")));
            assert_eq!(key(with(f, SHIFT)), bytes(&format!("\x1b{s}")));
        }
        assert_eq!(
            key(with(Key::Function(FunctionKey::F1), CTRL | ALT)),
            bytes("\x1b[1;7P")
        );
        assert_eq!(
            key(with(Key::Function(FunctionKey::F5), CTRL)),
            bytes("\x1b[15;5~")
        );
        assert_eq!(key(KeyEvent::press(Key::Menu)), bytes("\x1b[29~"));
        assert_eq!(key(with(Key::Menu, CTRL)), bytes("\x1b[29;5~"));
        for f in &FunctionKey::ALL[12..] {
            assert_eq!(key(KeyEvent::press(Key::Function(*f))), None);
        }
    }

    /// 同「keys: Ctrl + letter, Alt as an ESC prefix, plain characters」。
    #[test]
    fn control_alt_and_plain_characters() {
        assert_eq!(key(char_with('a', CTRL)), bytes("\x01"));
        assert_eq!(key(char_with('c', CTRL)), bytes("\x03"));
        assert_eq!(key(char_with('z', CTRL)), bytes("\x1a"));
        assert_eq!(key(char_with(' ', CTRL)), bytes("\0"));
        assert_eq!(key(char_with('3', CTRL)), bytes("\x1b"));
        assert_eq!(key(char_with('4', CTRL)), bytes("\x1c"));
        assert_eq!(key(char_with('5', CTRL)), bytes("\x1d"));
        assert_eq!(key(char_with('6', CTRL)), bytes("\x1e"));
        assert_eq!(key(char_with('7', CTRL)), bytes("\x1f"));
        assert_eq!(key(char_with('8', CTRL)), bytes("\x7f"));
        assert_eq!(key(char_with('[', CTRL)), bytes("\x1b"));
        assert_eq!(key(char_with('\\', CTRL)), bytes("\x1c"));
        assert_eq!(key(char_with(']', CTRL)), bytes("\x1d"));
        assert_eq!(
            key(char_with('2', CTRL | SHIFT).with_alternates(AlternateKeys::NONE.with_shifted('@'))),
            bytes("\0")
        );
        assert_eq!(
            key(char_with('-', CTRL | SHIFT).with_alternates(AlternateKeys::NONE.with_shifted('_'))),
            bytes("\x1f")
        );
        // Shift をかけた字が無ければ、US 配列の Shift の字で決める。
        assert_eq!(key(char_with('-', CTRL | SHIFT)), bytes("\x1f"));
        assert_eq!(key(char_with('/', CTRL | SHIFT)), bytes("\x7f"));
        assert_eq!(key(char_with('3', CTRL | SHIFT)), bytes("#"));
        assert_eq!(key(char_with(' ', CTRL | SHIFT)), bytes("\0"));
        // 制御文字の表に無い字は、そのまま送る。
        assert_eq!(key(char_with('1', CTRL)), bytes("1"));
        assert_eq!(key(char_with(';', CTRL)), bytes(";"));
        assert_eq!(key(char_with('/', CTRL)), bytes("\x1f"));
        assert_eq!(key(char_with('a', ALT)), bytes("\x1ba"));
        assert_eq!(key(char_with('a', ALT | SHIFT)), bytes("\x1bA"));
        assert_eq!(key(char_with('a', ALT | CTRL)), bytes("\x1b\x01"));
        assert_eq!(key(char_with(' ', ALT)), bytes("\x1b "));
        assert_eq!(key(char_with('1', ALT)), bytes("\x1b1"));
        assert_eq!(key(char_with('1', ALT | SHIFT)), bytes("\x1b!"));
        assert_eq!(key(char_with('.', ALT)), bytes("\x1b."));
        assert_eq!(
            key(KeyEvent::press(Key::Char('a')).with_text("a")),
            bytes("a")
        );
        assert_eq!(key(char_with('a', SHIFT).with_text("A")), bytes("A"));
        assert_eq!(
            key(KeyEvent::press(Key::Char('1')).with_text("1")),
            bytes("1")
        );
        // 1 字にならないキー（Num Lock、修飾キー単独）は送らない。
        assert_eq!(key(KeyEvent::press(Key::NumLock)), None);
        assert_eq!(
            key(with(Key::Modifier(ModifierKey::LeftShift), SHIFT)),
            None
        );
    }

    /// Control+Alt の字と、US 配列でない配列の英字・数字・記号のキー。
    #[test]
    fn control_alt_characters_follow_the_layout() {
        assert_eq!(key(char_with(' ', CTRL | ALT)), bytes("\x1b\0"));
        assert_eq!(key(char_with('1', CTRL | ALT)), bytes("\x1b1"));
        assert_eq!(key(char_with('3', CTRL | ALT)), bytes("\x1b\x1b"));
        assert_eq!(key(char_with(';', CTRL | ALT)), bytes("\x1b;"));
        assert_eq!(key(char_with('1', CTRL | ALT | SHIFT)), bytes("\x1b!"));
        assert_eq!(key(char_with('[', CTRL | ALT)), bytes("\x1b\x1b"));
        // ロシア語配列の `с` のキー（keyCode 67）。
        let cyrillic = |m| {
            char_with('с', m)
                .with_alternates(AlternateKeys::NONE.with_shifted('С').with_base_layout('c'))
        };
        assert_eq!(key(cyrillic(CTRL)), bytes("\x03"));
        assert_eq!(key(cyrillic(ALT)), bytes("\x1bc"));
        assert_eq!(key(cyrillic(ALT | SHIFT)), None);
        // AZERTY の `&`・`-` のキー（US 配列の `1`・`6` の位置）。
        let azerty = with_base_layout;
        assert_eq!(key(azerty('&', '1', ALT)), bytes("\x1b&"));
        assert_eq!(key(azerty('&', '1', CTRL)), bytes("&"));
        assert_eq!(key(azerty('-', '6', CTRL)), bytes("-"));
        // 数字は Shift を押して打つ。
        let digit = |m| {
            char_with('-', m)
                .with_alternates(AlternateKeys::NONE.with_shifted('6').with_base_layout('6'))
        };
        assert_eq!(key(digit(CTRL | SHIFT)), bytes("\x1e"));
        assert_eq!(key(digit(ALT | SHIFT)), bytes("\x1b6"));
        // AZERTY の `,` のキー（US 配列の `m` の位置、keyCode 188）。
        assert_eq!(key(azerty(',', 'm', CTRL)), bytes(","));
        assert_eq!(key(azerty(',', 'm', ALT)), bytes("\x1b,"));
        // AZERTY の英字は配列に従う（`a` のキーは US 配列の `q` の位置、keyCode 65）。
        assert_eq!(key(azerty('a', 'q', CTRL)), bytes("\x01"));
        // Dvorak の `;` のキー（US 配列の `z` の位置、keyCode 186）と `[` のキー（`-` の位置、keyCode 219）。
        assert_eq!(key(azerty(';', 'z', CTRL)), bytes(";"));
        assert_eq!(key(azerty('[', '-', CTRL)), bytes("\x1b"));
        assert_eq!(key(azerty(',', 'w', CTRL)), bytes(","));
    }

    /// US 配列でない配列の記号のキーと、ASCII でない字のキー。
    #[test]
    fn non_us_layout_symbols_and_non_ascii_letters() {
        let key_of = with_base_layout;
        // ドイツ語配列の `#`（US 配列の `\` の位置）と `+`（`]` の位置）。
        assert_eq!(key(key_of('#', '\\', ALT)), bytes("\x1b#"));
        assert_eq!(key(key_of('#', '\\', CTRL)), bytes("#"));
        assert_eq!(key(key_of('+', ']', ALT)), bytes("\x1b+"));
        assert_eq!(key(key_of('+', ']', CTRL | ALT)), bytes("\x1b+"));
        // Shift つきは、いまの配列で Shift をかけた字。分からなければ書かない。
        let shifted = |c, base, s| {
            char_with(c, ALT | SHIFT)
                .with_alternates(AlternateKeys::NONE.with_base_layout(base).with_shifted(s))
        };
        assert_eq!(key(shifted('#', '\\', '\'')), bytes("\x1b'"));
        assert_eq!(key(shifted(',', ',', ';')), bytes("\x1b;"));
        assert_eq!(key(key_of('+', ';', ALT | SHIFT)), None);
        // 日本語（JIS）配列の `@`（`[` の位置）、`:`（`'` の位置）、`^`（`=` の位置）。
        assert_eq!(key(key_of('@', '[', ALT)), bytes("\x1b@"));
        assert_eq!(key(key_of(':', '\'', ALT)), bytes("\x1b:"));
        assert_eq!(key(key_of('^', '=', ALT)), bytes("\x1b^"));
        assert_eq!(key(key_of('@', '[', CTRL)), bytes("\0"));
        assert_eq!(key(key_of('[', ']', CTRL)), bytes("\x1b"));
        // AZERTY の `)`（`-` の位置）と `!`（`/` の位置）、数字の段の `é`（`2` の位置）。
        assert_eq!(key(key_of(')', '-', ALT)), bytes("\x1b)"));
        assert_eq!(key(key_of('!', '/', ALT)), bytes("\x1b!"));
        assert_eq!(key(key_of('é', '2', ALT)), bytes("\x1b2"));
        // ASCII でない字は、標準の配列の字で決める。
        // ドイツ語配列の `ü`（`[` の位置）・`ö`（`;` の位置）・`ß`（`-` の位置）、スウェーデン語配列の `å`（`[` の位置）。
        for (c, base) in [('ü', '['), ('ö', ';'), ('ß', '-'), ('å', '[')] {
            let control = char::from(control_byte(base as u8));
            assert_eq!(key(key_of(c, base, CTRL)), bytes(&control.to_string()));
            assert_eq!(key(key_of(c, base, ALT)), bytes(&format!("\x1b{base}")));
        }
        assert_eq!(key(shifted('ü', '[', 'Ü')), None);
        // 標準の配列の字が分からなければ、書かない。
        assert_eq!(key(char_with('é', ALT)), None);
        assert_eq!(key(key_of('²', '`', ALT)), bytes("\x1b`"));
        // ギリシャ語配列の `α`、ロシア語配列の `х`。
        assert_eq!(key(key_of('α', 'a', CTRL)), bytes("\x01"));
        assert_eq!(key(key_of('х', '[', CTRL)), bytes("\x1b"));
        assert_eq!(key(key_of('х', '[', ALT)), bytes("\x1b["));
    }

    /// [`is_legacy_text`] は、字をそのまま書く場面だけ `true`。
    #[test]
    fn legacy_text() {
        let a = KeyEvent::press(Key::Char('a')).with_text("a");
        assert!(is_legacy_text(&a));
        assert!(is_legacy_text(&a.with_modifiers(SHIFT)));
        assert!(is_legacy_text(&a.with_kind(KeyEventKind::Repeat)));
        assert!(!is_legacy_text(&a.with_kind(KeyEventKind::Release)));
        for m in [CTRL, ALT, SUPER] {
            assert!(!is_legacy_text(&a.with_modifiers(m)));
        }
        assert!(is_legacy_text(&KeyEvent::text_input("日本語")));
        assert!(is_legacy_text(&KeyEvent::press(Key::Keypad(
            KeypadKey::Digit5
        ))));
        for k in [
            Key::Enter,
            Key::Up,
            Key::Keypad(KeypadKey::Enter),
            Key::Keypad(KeypadKey::Left),
            Key::Keypad(KeypadKey::Begin),
            Key::Modifier(ModifierKey::LeftShift),
        ] {
            assert!(!is_legacy_text(&KeyEvent::press(k)), "{k:?}");
        }
    }

    /// 従来の形式に書き方が無い、字のキーの組み合わせ。
    #[test]
    fn characters_not_sent() {
        assert_eq!(key(char_with('a', SUPER).with_text("a")), None);
        assert_eq!(key(char_with('a', ALT | SUPER)), None);
        assert_eq!(key(char_with('a', CTRL | SHIFT)), None);
        assert_eq!(key(char_with('a', CTRL | ALT | SHIFT)), None);
        assert_eq!(key(char_with(' ', CTRL | ALT | SHIFT)), None);
        assert_eq!(key(KeyEvent::press(Key::Char('a'))), None);
    }

    /// テンキー。数字と記号は修飾キーが無いか Shift だけのときの字、移動キーと Enter は本体側の同じキー。
    #[test]
    fn keypad() {
        let five = KeyEvent::press(Key::Keypad(KeypadKey::Digit5)).with_text("5");
        assert_eq!(key(five), bytes("5"));
        assert_eq!(key(five.with_modifiers(CTRL)), None);
        assert_eq!(key(five.with_modifiers(ALT)), None);
        assert_eq!(
            key(KeyEvent::press(Key::Keypad(KeypadKey::Enter))),
            bytes("\r")
        );
        assert_eq!(
            legacy(KeyEvent::press(Key::Keypad(KeypadKey::Left)), true),
            bytes("\x1bOD")
        );
        assert_eq!(
            key(KeyEvent::press(Key::Keypad(KeypadKey::End))),
            bytes("\x1b[F")
        );
        let begin = KeyEvent::press(Key::Keypad(KeypadKey::Begin));
        assert_eq!(key(begin), bytes("\x1b[E"));
        assert_eq!(legacy(begin, true), bytes("\x1bOE"));
        assert_eq!(key(begin.with_modifiers(CTRL)), bytes("\x1b[1;5E"));
    }

    /// 押す・繰り返し・離す。
    #[test]
    fn event_kinds() {
        let up = KeyEvent::press(Key::Up);
        assert_eq!(key(up.with_kind(KeyEventKind::Repeat)), bytes("\x1b[A"));
        assert_eq!(key(up.with_kind(KeyEventKind::Release)), None);
        let a = KeyEvent::press(Key::Char('a')).with_text("a");
        assert_eq!(key(a.with_kind(KeyEventKind::Repeat)), bytes("a"));
        assert_eq!(key(a.with_kind(KeyEventKind::Release)), None);
    }

    /// Hyper・Meta は、字を打たないキーでは修飾キーの値に足し、字のキーでは Super と同じく書かない。
    #[test]
    fn hyper_and_meta() {
        let hyper = Modifiers::HYPER;
        let meta = Modifiers::META;
        for (k, m, expected) in [
            (Key::Up, hyper, "\x1b[1;17A"),
            (Key::Up, meta | CTRL, "\x1b[1;37A"),
            (Key::Home, hyper | meta, "\x1b[1;49H"),
            (Key::Function(FunctionKey::F1), hyper, "\x1b[1;17P"),
            (Key::Delete, meta, "\x1b[3;33~"),
            (Key::Insert, hyper, "\x1b[2;17~"),
            (Key::PageUp, hyper, "\x1b[5;17~"),
        ] {
            assert_eq!(key(with(k, m)), bytes(expected), "{k:?}");
        }
        for m in [hyper, meta] {
            assert_eq!(key(char_with('a', m).with_text("a")), None);
            assert_eq!(key(char_with('a', m | CTRL)), None);
            assert_eq!(key(char_with('a', m | ALT)), None);
        }
    }

    /// ロックの状態は従来の形式に無いので落とす。
    #[test]
    fn locks_are_dropped() {
        let m = Modifiers::CAPS_LOCK | Modifiers::NUM_LOCK;
        assert_eq!(key(with(Key::Up, m)), bytes("\x1b[A"));
        assert_eq!(key(with(Key::Up, m | CTRL)), bytes("\x1b[1;5A"));
        assert_eq!(key(char_with('a', m | CTRL)), bytes("\x01"));
    }

    /// どのキーか分からない字は、修飾キーが無いか Shift だけなら字をそのまま書く。
    #[test]
    fn unidentified_text() {
        assert_eq!(key(KeyEvent::text_input("日本語")), bytes("日本語"));
        assert_eq!(key(KeyEvent::text_input("")), None);
        assert_eq!(key(KeyEvent::text_input("x").with_modifiers(CTRL)), None);
        // 空白や、2 つ以上のコードポイントの字もそのまま書く。
        assert_eq!(
            key(KeyEvent::press(Key::Char(' ')).with_text(" ")),
            bytes(" ")
        );
        assert_eq!(
            key(KeyEvent::press(Key::Char('´')).with_text("´´")),
            bytes("´´")
        );
    }
}
