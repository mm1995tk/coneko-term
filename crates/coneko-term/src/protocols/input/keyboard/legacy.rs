//! 従来の形式（xterm の ctlseqs の「PC-Style Function Keys」と制御文字）でのキーの書き出し。
//!
//! xterm.js 6.0.0 の `evaluateKeyboardEvent` が US 配列で送るバイト列と同じものを書く。xterm.js の癖
//! （Page Up・Page Down は Control のときだけ修飾キーの値を付ける、Insert は修飾キーの値を付けない など）も保つ。
//! xterm.js は Control・Alt つきの字を DOM の `keyCode` で決めるが、ここはキーの字で決める（[`write_legacy`]）。

use super::key::{FunctionKey, Key, KeyEvent, KeyEventKind, KeypadKey, Modifiers};
use super::Held;
use terminal_specs::spec::ecma48::{write_csi, CsiKey, C0, DEL};
use terminal_specs::spec::kitty::keyboard::{MODIFIER_HYPER, MODIFIER_META};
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
/// US 配列では、ブラウザー版が Rust に移る前の `legacyKeyboardEvent`（xterm.js 6.0.0 と同じ）が送っていたものと
/// 同じバイト列を書く。違いは 2 つ。
///
/// - 修飾キーが無いか Shift だけのときの字（[`is_legacy_text`] が `true` のキー入力）は、[`KeyEvent::text`] を
///   そのまま書く。ブラウザーではこれらの字の一部（空白、2 つ以上の UTF-16 の単位になる字、どのキーか分からない字）を
///   keydown ではなく keypress・input で送るが、端末が受け取るバイト列は同じ。そのため `false` を「従来の形式では
///   送らない」と同じ意味で使えるのは、字を打たないキー（矢印・Home など）だけ。
/// - Control・Alt つきの字は、DOM の `keyCode` ではなくキーの字（[`Key::Char`]）で決める。US 配列でない配列の
///   記号のキーや ASCII でない字のキーでは、`keyCode` で決めていたときと違うバイト列になる（[`ascii_of`] と
///   [`alt_byte`] の決まり）。
///
/// `false` になるのは次のとき。
///
/// - 離したとき。繰り返しは押したときと同じに書く。
/// - Super つきの矢印、Shift か Control つきの Insert、Shift つきの Page Up・Page Down（画面のスクロールは
///   呼ぶ側が受け持つ）。
/// - F13〜F35、Caps Lock などのロックのキー・Print Screen・Pause・メニューキー・メディアキー、修飾キー単独、
///   テンキーの真ん中のキー。
/// - 字のキーで、xterm.js が送らない組み合わせ（Super・Hyper・Meta つき、Control だけで制御文字の表に無い字 など）。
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
        Key::Insert | Key::Keypad(KeypadKey::Insert) => {
            // Control・Shift つきはコピーと貼り付けに使われることがあるので送らない。修飾キーの値は、Hyper・Meta の
            // ときだけ付ける。
            if held.shift || held.ctrl {
                return false;
            }
            write_tilde_key(
                out,
                TildeKey::Insert,
                if held.hyper || held.meta { value } else { 0 },
            );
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
        Key::Char(c) => char_key(out, event, c, held),
        // テンキーの数字と記号・どのキーか分からない字は、Control・Alt・Super・Hyper・Meta があると送らない。
        Key::Keypad(_)
        | Key::Unidentified
        | Key::CapsLock
        | Key::ScrollLock
        | Key::NumLock
        | Key::PrintScreen
        | Key::Pause
        | Key::Menu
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

/// Page Up・Page Down。Shift つきは送らない（画面のスクロール）。修飾キーの値は、Control・Hyper・Meta の
/// どれかがあるときだけ付ける。
fn page(out: &mut Vec<u8>, key: TildeKey, held: Held, value: u32) -> bool {
    if held.shift {
        return false;
    }
    let writes_value = held.ctrl || held.hyper || held.meta;
    write_tilde_key(out, key, if writes_value { value } else { 0 });
    true
}

/// F1〜F12。F13 以降は送らない。
fn function_key(out: &mut Vec<u8>, key: FunctionKey, value: u32, app: bool) -> bool {
    let cursor = match key {
        FunctionKey::F1 => Some(CursorKey::F1),
        FunctionKey::F2 => Some(CursorKey::F2),
        FunctionKey::F3 => Some(CursorKey::F3),
        FunctionKey::F4 => Some(CursorKey::F4),
        _ => None,
    };
    if let Some(cursor) = cursor {
        write_cursor_key(out, cursor, value, app);
        return true;
    }
    let tilde = match key {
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
fn char_key(out: &mut Vec<u8>, event: &KeyEvent<'_>, c: char, held: Held) -> bool {
    let ascii = ascii_of(c, event.alternates.base_layout);
    if held.alt && !held.command() {
        return alt_key(out, event, c, ascii, held);
    }
    let byte = if !held.ctrl {
        // Super・Hyper・Meta だけか、それと Shift。
        None
    } else if !held.shift && !held.command() {
        ascii.and_then(control_byte)
    } else {
        // Control+Shift（と Super・Hyper・Meta つき）: Shift をかけた字が `_` なら US、`@` なら NUL。
        let shifted = if held.shift {
            event
                .alternates
                .shifted
                .or_else(|| ascii.and_then(us_shifted).map(char::from))
        } else {
            Some(c)
        };
        match shifted {
            Some('_') => Some(0x1F),
            Some('@') => Some(0x00),
            _ => None,
        }
    };
    match byte {
        Some(byte) => {
            out.push(byte);
            true
        }
        None => false,
    }
}

/// Alt つき（Control の有無を問わない）の字。`ESC` の後に字を書く。
///
/// ASCII の字に引けたら [`alt_byte`] の字。引けない字（ドイツ語配列の `ü` など）は、その字を UTF-8 で書く
/// （Shift つきで、いまの配列で Shift をかけた字が分かっていればそれ）。何も書かないと入力が消えるため。
fn alt_key(
    out: &mut Vec<u8>,
    event: &KeyEvent<'_>,
    c: char,
    ascii: Option<u8>,
    held: Held,
) -> bool {
    let shifted = event.alternates.shifted.filter(|_| held.shift);
    match ascii {
        Some(a) => {
            let Some(byte) = alt_byte(a, held.ctrl, held.shift, shifted) else {
                return false;
            };
            out.extend_from_slice(&[ESC, byte]);
        }
        None => {
            let c = shifted.unwrap_or(c);
            if c.is_control() {
                return false;
            }
            out.push(ESC);
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
    true
}

/// Control・Alt つきの字を決める ASCII の字。次の順で引く。引けなければ `None`。
///
/// 1. [`Key::Char`] が ASCII の英字なら、それ（小文字にそろえる）。
/// 2. 標準の配列の字が ASCII の数字なら、それ（AZERTY の `&` のキーは `1`）。数字の段は、配列によらず位置で決める。
/// 3. [`Key::Char`] が ASCII なら、それ（Dvorak の `;` のキーは `;`、ドイツ語配列の `#` のキーは `#`）。
/// 4. [`Key::Char`] がラテン文字でない文字（キリル文字・ギリシャ文字・かな など）で、標準の配列の字が ASCII なら、
///    それ（ロシア語配列の `с` のキーは `c`）。ASCII の字を打てない配列でも、Control+C などを位置で打てるようにする。
///
/// ラテン文字の配列にある ASCII でない字（`ü`・`ß`・`å`）と ASCII でない記号（`§`・`²`）は、4 に当てない。
/// ドイツ語配列の `ü` のキーは US 配列の `[` の位置にあるが、Control+ü を `ESC`（Control+[）にはしない。
fn ascii_of(c: char, base_layout: Option<char>) -> Option<u8> {
    let ascii = |c: char| u8::try_from(c).ok().filter(u8::is_ascii);
    let key = ascii(c);
    let base = base_layout.and_then(ascii);
    key.filter(u8::is_ascii_alphabetic)
        .map(|a| a.to_ascii_lowercase())
        .or(base.filter(u8::is_ascii_digit))
        .or(key)
        .or(base.filter(|_| c.is_alphabetic() && !is_latin(c)))
}

/// ASCII の外のラテン文字か（Latin-1 Supplement から Latin Extended-B まで、Latin Extended Additional）。
fn is_latin(c: char) -> bool {
    matches!(c, '\u{80}'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}')
}

/// Control だけのときの制御文字。
fn control_byte(a: u8) -> Option<u8> {
    Some(match a {
        b'a'..=b'z' => a - 0x60,
        b' ' => 0x00,
        // ESC・FS・GS・RS・US
        b'3'..=b'7' => a - b'3' + ESC,
        b'8' => DEL,
        b'[' => ESC,
        b'\\' => 0x1C,
        b']' => 0x1D,
        _ => return None,
    })
}

/// Alt（Control の有無を問わない）のとき、ESC の後に書く ASCII の字。`shifted` は、Shift を押しているときの、
/// いまの配列で Shift をかけた字。
///
/// - 英字: Control があれば制御文字、Shift があれば大文字。
/// - 空白: Control があれば NUL。
/// - 数字: Shift があれば US 配列の Shift の字。
/// - 記号: Control があっても制御文字にしない。Shift があれば、いまの配列で Shift をかけた字（ASCII の記号のとき）、
///   分からなければ US 配列の Shift の字、それも無ければキーの字。US 配列でない配列の記号（ドイツ語配列の `#`、
///   日本語（JIS）配列の `@`）も、その字のまま書く。
fn alt_byte(a: u8, ctrl: bool, shift: bool, shifted: Option<char>) -> Option<u8> {
    match a {
        b'0'..=b'9' => Some(if shift { us_shifted(a)? } else { a }),
        b'a'..=b'z' if ctrl => Some(a - 0x60),
        b'a'..=b'z' if shift => Some(a.to_ascii_uppercase()),
        b'a'..=b'z' => Some(a),
        b' ' => Some(if ctrl { 0x00 } else { b' ' }),
        b'!'..=b'~' if shift => Some(
            shifted
                .and_then(|s| u8::try_from(s).ok())
                .filter(u8::is_ascii_punctuation)
                .or_else(|| us_shifted(a))
                .unwrap_or(a),
        ),
        b'!'..=b'~' => Some(a),
        _ => None,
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
    use super::super::key::{AlternateKeys, ModifierKey};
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
        assert_eq!(key(with(Key::Insert, ALT)), bytes("\x1b[2~"));
        assert_eq!(key(KeyEvent::press(Key::Delete)), bytes("\x1b[3~"));
        assert_eq!(key(with(Key::Delete, ALT)), bytes("\x1b[3;3~"));
        assert_eq!(key(KeyEvent::press(Key::PageUp)), bytes("\x1b[5~"));
        assert_eq!(key(KeyEvent::press(Key::PageDown)), bytes("\x1b[6~"));
        assert_eq!(key(with(Key::PageUp, CTRL)), bytes("\x1b[5;5~"));
        assert_eq!(key(with(Key::PageDown, CTRL)), bytes("\x1b[6;5~"));
        assert_eq!(key(with(Key::PageUp, ALT)), bytes("\x1b[5~"));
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
            "[1;2P", "[1;2Q", "[1;2R", "[1;2S", "[15;2~", "[17;2~", "[18;2~", "[19;2~", "[20;2~",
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

    /// xterm.js の `evaluateKeyboardEvent` に、ブラウザーが返す `keyCode` を渡したときと同じになる組み合わせ。
    #[test]
    fn control_alt_characters_by_key_code() {
        // Control+Alt の空白と数字（数字と記号は Control があっても制御文字にしない）。
        assert_eq!(key(char_with(' ', CTRL | ALT)), bytes("\x1b\0"));
        assert_eq!(key(char_with('1', CTRL | ALT)), bytes("\x1b1"));
        assert_eq!(key(char_with('1', CTRL | ALT | SHIFT)), bytes("\x1b!"));
        assert_eq!(key(char_with('[', CTRL | ALT)), bytes("\x1b["));
        // ロシア語配列の `с` のキー（keyCode 67）。
        let cyrillic = |m| {
            char_with('с', m)
                .with_alternates(AlternateKeys::NONE.with_shifted('С').with_base_layout('c'))
        };
        assert_eq!(key(cyrillic(CTRL)), bytes("\x03"));
        assert_eq!(key(cyrillic(ALT)), bytes("\x1bc"));
        assert_eq!(key(cyrillic(ALT | SHIFT)), bytes("\x1bC"));
        // AZERTY の `&` のキー（数字の段の 1、keyCode 49）と `-` のキー（keyCode 54）。
        let azerty = with_base_layout;
        assert_eq!(key(azerty('&', '1', ALT)), bytes("\x1b1"));
        assert_eq!(key(azerty('&', '1', CTRL)), None);
        assert_eq!(key(azerty('-', '6', CTRL)), bytes("\x1e"));
        // AZERTY の `,` のキー（US 配列の `m` の位置、keyCode 188）。
        assert_eq!(key(azerty(',', 'm', CTRL)), None);
        assert_eq!(key(azerty(',', 'm', ALT)), bytes("\x1b,"));
        // AZERTY の英字は配列に従う（`a` のキーは US 配列の `q` の位置、keyCode 65）。
        assert_eq!(key(azerty('a', 'q', CTRL)), bytes("\x01"));
        // Dvorak の `;` のキー（US 配列の `z` の位置、keyCode 186）と `[` のキー（`-` の位置、keyCode 219）。
        assert_eq!(key(azerty(';', 'z', CTRL)), None);
        assert_eq!(key(azerty('[', '-', CTRL)), bytes("\x1b"));
        assert_eq!(key(azerty(',', 'w', CTRL)), None);
    }

    /// US 配列でない配列の記号のキーと、ASCII でない字のキー。Alt つきは入力が消えないように字を書き、
    /// Control だけは、制御文字の表に無ければ何も書かない。
    #[test]
    fn non_us_layout_symbols_and_non_ascii_letters() {
        let key_of = with_base_layout;
        // ドイツ語配列の `#`（US 配列の `\` の位置）と `+`（`]` の位置）。
        assert_eq!(key(key_of('#', '\\', ALT)), bytes("\x1b#"));
        assert_eq!(key(key_of('#', '\\', CTRL)), None);
        assert_eq!(key(key_of('+', ']', ALT)), bytes("\x1b+"));
        assert_eq!(key(key_of('+', ']', CTRL | ALT)), bytes("\x1b+"));
        // Shift つきは、いまの配列で Shift をかけた字。分からなければキーの字。
        let shifted = |c, base, s| {
            char_with(c, ALT | SHIFT)
                .with_alternates(AlternateKeys::NONE.with_base_layout(base).with_shifted(s))
        };
        assert_eq!(key(shifted('#', '\\', '\'')), bytes("\x1b'"));
        assert_eq!(key(shifted(',', ',', ';')), bytes("\x1b;"));
        assert_eq!(key(key_of('+', ';', ALT | SHIFT)), bytes("\x1b+"));
        // 日本語（JIS）配列の `@`（`[` の位置）、`:`（`'` の位置）、`^`（`=` の位置）。
        assert_eq!(key(key_of('@', '[', ALT)), bytes("\x1b@"));
        assert_eq!(key(key_of(':', '\'', ALT)), bytes("\x1b:"));
        assert_eq!(key(key_of('^', '=', ALT)), bytes("\x1b^"));
        assert_eq!(key(key_of('@', '[', CTRL)), None);
        assert_eq!(key(key_of('[', ']', CTRL)), bytes("\x1b"));
        // AZERTY の `)`（`-` の位置）と `!`（`/` の位置）、数字の段の `é`（`2` の位置）。
        assert_eq!(key(key_of(')', '-', ALT)), bytes("\x1b)"));
        assert_eq!(key(key_of('!', '/', ALT)), bytes("\x1b!"));
        assert_eq!(key(key_of('é', '2', ALT)), bytes("\x1b2"));
        // ラテン文字の配列にある ASCII でない字は、標準の配列の字に読み替えない。
        // ドイツ語配列の `ü`（`[` の位置）・`ö`（`;` の位置）・`ß`（`-` の位置）、スウェーデン語配列の `å`（`[` の位置）。
        for (c, base) in [('ü', '['), ('ö', ';'), ('ß', '-'), ('å', '[')] {
            assert_eq!(key(key_of(c, base, CTRL)), None, "{c}");
            assert_eq!(key(key_of(c, base, ALT)), bytes(&format!("\x1b{c}")), "{c}");
        }
        assert_eq!(key(shifted('ü', '[', 'Ü')), bytes("\x1bÜ"));
        assert_eq!(key(char_with('é', ALT)), bytes("\x1bé"));
        // ASCII でない記号（フランス語配列の `²`、`` ` `` の位置）も同じ。
        assert_eq!(key(key_of('²', '`', CTRL)), None);
        assert_eq!(key(key_of('²', '`', ALT)), bytes("\x1b²"));
        // ラテン文字でない文字は、標準の配列の字で決める（ギリシャ語配列の `α`、ロシア語配列の `х`）。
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

    /// xterm.js が送らない、字のキーの組み合わせ。
    #[test]
    fn characters_not_sent() {
        assert_eq!(key(char_with('a', SUPER).with_text("a")), None);
        assert_eq!(key(char_with('a', ALT | SUPER)), None);
        assert_eq!(key(char_with('1', CTRL)), None);
        assert_eq!(key(char_with('a', CTRL | SHIFT)), None);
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
        assert_eq!(key(KeyEvent::press(Key::Keypad(KeypadKey::Begin))), None);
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

    /// Hyper・Meta は、字を打たないキーでは修飾キーの値に足し、字のキーでは Super と同じく送らない。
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
