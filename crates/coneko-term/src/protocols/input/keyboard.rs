//! キー入力。入力元（ブラウザーやネイティブのアプリ）が [`KeyEvent`] を組み立てて端末へ渡し、端末が PTY へ送る
//! バイト列にする。
//!
//! - 端末に渡す: [`Terminal::report_key`](crate::Terminal::report_key)。いまの DECCKM と、いまの画面（主画面・
//!   代替画面）の kitty のフラグで形を選び、バイト列を [`Terminal::take_output`](crate::Terminal::take_output) の
//!   出口に入れる。送る前にバイト列を見たいときは [`Terminal::encode_key`](crate::Terminal::encode_key)。
//! - 端末なしで形を選ぶ: [`encode`] に [`KeyModes`] を渡す。
//!
//! ここは、端末の状態からどの形で送るか（送らない・従来の形式・kitty の形式）を決め、決まった形のバイト列を書く。
//! 書き出しは形ごとに、書き方の設定と書き出しの関数を 1 組ずつ子のモジュールに置く。
//!
//! - `key`: キー入力 1 つを表す型（[`KeyEvent`] など）。DOM や GUI に依らない。ここで再公開する。
//! - `legacy`: 従来の形式（xterm と同じ。US 配列では xterm.js 6.0.0 と同じバイト列）。`write_legacy` と
//!   `LegacyOptions`。
//! - `kitty`: kitty の形式（`CSI ... u` と、従来の終端を使う `CSI ... ~` など）。`write_kitty` と `KittyFields`。
//! - `flags`: kitty のフラグの命令（`CSI > u`・`CSI < u`・`CSI = u`・`CSI ? u`）の読み取りと書き出し、フラグの
//!   積み重ね（`KeyboardFlagStack`）と命令の実行。積み重ねは端末本体が画面ごとに持ち、いまの画面のフラグを
//!   [`KeyModes::kitty_flags`] で渡す。
//!
//! 書き出しの関数は、決まった形のとおりに書くだけで、端末の状態を持たない。どれも `out` の後ろに足し、書いたかどうかを
//! 返す。書かないときは `out` を変えない。
//!
//! # 入力元が受け持つこと
//!
//! [`KeyEvent`] は DOM や GUI の型を含まない。次の処理は、[`KeyEvent`] を作る前に入力元が済ませる。
//!
//! - DOM の `keyCode`・`code`・`key` や OS のキーコードから、[`Key`] と [`AlternateKeys`] を決める。
//! - IME の変換中のキーは渡さない。IME で確定した文字列は、キー入力として渡さず、字のまま
//!   [`Terminal::queue_output`](crate::Terminal::queue_output) で送る（kitty のフラグがあっても字のまま送るため）。
//!   [`KeyEvent::text_input`] は、どのキーか分からない字だけの入力（絵文字のパネルなど）に使う。
//! - macOS の Option や Windows の AltGr が字を作るのに使われたときは、その修飾キーを
//!   [`KeyEvent::modifiers`] から外し、できた字を [`KeyEvent::text`] に入れる。
//! - アプリがショートカットとして処理するキーは渡さない。
//! - 離したことを渡すのは、押したことを渡したキーだけにする（押したことを送っていないキーの解放だけが
//!   送られないように）。
//!
//! # 形の選び方
//!
//! kitty のフラグは 1（disambiguate escape codes）・2（report event types）・4（report alternate keys）・
//! 8（report all keys as escape codes）・16（report associated text）。
//!
//! 1. フラグ 1・2・8 のどれも無ければ、従来の形式。離したときは何も送らない。字のキー（[`Key::Char`]）で、従来の形式に
//!    書き方が無い組み合わせ（Control+Shift+英字、Super・Hyper・Meta つき、ASCII でない字と Alt+Shift など）は、
//!    フラグが無くても kitty の形式で送る（文書の「Legacy text keys」）。
//! 2. フラグ 2 が無ければ、離したときは何も送らず、繰り返しは押したときと同じに扱う。
//! 3. フラグ 1 も 8 も無ければ、テンキーのキーは、本体側の同じキーとして扱う（数字と記号は、その字のキー）。
//! 4. キーごとに、kitty の形式で送るかを決める。
//!    - 修飾キー単独・ロックのキー: フラグ 8 のときだけ。
//!    - Print Screen・Pause・F13 以降・メディアキー・テンキーの移動のキーと Enter: フラグ 1 か 8。
//!    - Menu: フラグ 1・2・8 のどれか。
//!    - テンキーの真ん中のキー: フラグ 1 か 8。繰り返しと解放は、フラグ 2 だけでも。
//!    - テンキーの数字と記号: 字のキーと同じ。
//!    - Esc: フラグ 1 か 8。
//!    - Enter・Tab・Backspace: フラグ 8、またはフラグ 1 で修飾キーがあるとき。離したときはフラグ 8 のときだけ
//!      （プログラムがフラグを戻さずに終わっても、シェルで `reset` と打てるように）。
//!    - 矢印・Home・End・Insert・Delete・Page Up・Page Down・F1〜F12: 従来の形式でバイト列が無い組み合わせ
//!      （Shift+Page Up、Control・Shift+Insert、Super+矢印）は、どのフラグでも送らない。押したときは、フラグ 8 か、
//!      フラグ 1 の F3（`CSI R` がカーソル位置の報告とぶつかる）か、フラグ 1 で Caps Lock・Num Lock が
//!      入っている（従来の形式では報告できない）ときだけ kitty の形式。繰り返しと解放は
//!      kitty の形式。
//!    - 字のキー（[`Key::Char`]）と、どのキーか分からない字（[`Key::Unidentified`]）: フラグ 8、またはフラグ 1 で
//!      Alt・Control・Super・Hyper・Meta があるとき。字のキーを離したときは、フラグ 2 があれば kitty の形式
//!      （押したときに字のまま送ったキーも、修飾キーを先に離したキーも、解放を送る）。
//!    - どれにも当たらなければ、押下と繰り返しは 1 と同じ形、解放は送らない。
//! 5. kitty の形式に付ける欄は、フラグから決める（`KittyFields::from_flags`）。関連する字は、Alt・Control・
//!    Super・Hyper・Meta があるときは付けない。Caps Lock・Num Lock の状態は、フラグ 8 ならどのキーにも、
//!    フラグ 1 なら字を作らないキーにだけ、修飾キーの値に書く。
//!
//! # 例
//!
//! ```
//! use coneko_term::keyboard::{
//!     encode, AlternateKeys, FunctionKey, Key, KeyEncoding, KeyEvent, KeyEventKind, KeyModes, Modifiers,
//! };
//! use coneko_term::Terminal;
//!
//! // 上矢印を押した。端末がアプリケーションカーソルキー（DECCKM）なら `SS3 A`。
//! let up = KeyEvent::press(Key::Up);
//! let mut term = Terminal::new(24, 80);
//! term.write(b"\x1b[?1h");
//! assert_eq!(term.report_key(&up), KeyEncoding::Legacy);
//! assert_eq!(term.take_output(), b"\x1bOA");
//! // 端末なしで、kitty のフラグ 1 のときの Control+a。
//! let mut out = Vec::new();
//! let ctrl_a = KeyEvent::press(Key::Char('a')).with_modifiers(Modifiers::CTRL);
//! let modes = KeyModes { application_cursor_keys: false, kitty_flags: 1 };
//! assert_eq!(encode(&mut out, &ctrl_a, modes), KeyEncoding::Kitty);
//! assert_eq!(out, b"\x1b[97;5u");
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

// kitty keyboard protocol のフラグの命令（読み取り・実行・書き出し）は、入出力の係（driver）の読み取りと振り分けが使う
pub(crate) mod flags;
mod key;
mod kitty;
mod legacy;

pub use key::{
    AlternateKeys, FunctionKey, Key, KeyEvent, KeyEventKind, KeypadKey, MediaKey, ModifierKey,
    Modifiers,
};
pub(crate) use legacy::{write_legacy, LegacyOptions};

use crate::terminal::keyboard_flags::KeyboardFlagStack;
use crate::terminal::modes::Modes;
use kitty::{write_kitty, KittyFields};
use legacy::{is_legacy_text, types_text};
use terminal_specs::spec::kitty::keyboard::{
    DISAMBIGUATE_ESCAPE_CODES, REPORT_ALL_KEYS_AS_ESCAPE_CODES, REPORT_EVENT_TYPES,
};

/// キー入力の形を選ぶのに読む端末の状態。値で受け取るので、端末が無くても [`encode`] を呼べる。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyModes {
    /// アプリケーションカーソルキー（DECCKM、`CSI ? 1 h`）。
    pub application_cursor_keys: bool,
    /// いまの画面の kitty keyboard protocol のフラグ。
    pub kitty_flags: u32,
}

/// キー入力をどの形で書いたか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyEncoding {
    /// 何も書かなかった。
    None,
    /// 従来の形式で、[`KeyEvent::text`] をそのまま書いた（修飾キーが無いか Shift だけの字）。
    ///
    /// ブラウザーは、この種類の字の一部を keydown ではなく keypress・input で送るので、ほかの従来の形式と分けている。
    Text,
    /// 従来の形式の、字そのまま以外（制御文字、`ESC` つきの字、`CSI`・`SS3` の列）。
    Legacy,
    /// kitty の形式。kitty keyboard protocol のフラグが無くても、従来の形式に書き方が無い字のキーの組み合わせはこの形。
    Kitty,
}

/// キー入力の書き方を決めるモード: 端末の状態のモードの DECCKM と、今の画面の kitty のフラグの積み重ね（`flags`）の
/// いまの値。
pub(crate) fn key_modes(modes: &Modes, flags: &KeyboardFlagStack) -> KeyModes {
    KeyModes {
        application_cursor_keys: modes.application_cursor_keys,
        kitty_flags: flags.flags(),
    }
}

/// キー入力を、端末の状態（`modes`）に応じた形で `out` の後ろに書く。何も書かなければ `out` を変えず、
/// [`KeyEncoding::None`] を返す。形の選び方は、このモジュールの説明のとおり。
pub fn encode(out: &mut Vec<u8>, event: &KeyEvent<'_>, modes: KeyModes) -> KeyEncoding {
    let flags = modes.kitty_flags;
    let options = LegacyOptions {
        application_cursor_keys: modes.application_cursor_keys,
    };
    let legacy = |out: &mut Vec<u8>, event: &KeyEvent<'_>| {
        let text = is_legacy_text(event);
        if write_legacy(out, event, options) {
            return if text {
                KeyEncoding::Text
            } else {
                KeyEncoding::Legacy
            };
        }
        // 従来の形式に書き方が無い、字を打つキーと修飾キーの組み合わせ。
        if matches!(event.key, Key::Char(_) | Key::Keypad(KeypadKey::Separator))
            && !text
            && write_kitty(out, event, KittyFields::from_flags(flags))
        {
            return KeyEncoding::Kitty;
        }
        KeyEncoding::None
    };
    let all = flags & REPORT_ALL_KEYS_AS_ESCAPE_CODES != 0;
    let disambiguate = all || flags & DISAMBIGUATE_ESCAPE_CODES != 0;
    let event_types = flags & REPORT_EVENT_TYPES != 0;
    let mut event = *event;
    // フラグ 1 と 8 では、テンキーを本体側と別のキーとして送る。
    if !disambiguate {
        event = main_key_of_keypad(event);
    }
    if !disambiguate && !event_types {
        return legacy(out, &event);
    }
    if !event_types {
        match event.kind {
            KeyEventKind::Release => return KeyEncoding::None,
            KeyEventKind::Repeat => event.kind = KeyEventKind::Press,
            KeyEventKind::Press => {}
        }
    }
    let press = event.kind == KeyEventKind::Press;
    let release = event.kind == KeyEventKind::Release;
    let lock = Modifiers::CAPS_LOCK | Modifiers::NUM_LOCK;
    let modified = !event.modifiers.difference(lock).is_empty();
    // ロックの状態を報告するか。字を作るキーでは、フラグ 8 のときだけ。
    let produces_text = match event.key {
        Key::Keypad(key) => types_text(key),
        key => matches!(key, Key::Char(_) | Key::Unidentified),
    };
    let reports_locks = all || (disambiguate && !produces_text);
    let locked = reports_locks && !(event.modifiers & lock).is_empty();
    // 字を作るのを妨げる修飾キー。
    let command = !event
        .modifiers
        .difference(lock | Modifiers::SHIFT)
        .is_empty();

    let kitty = match event.key {
        Key::Escape => disambiguate,
        Key::Enter | Key::Tab | Key::Backspace => {
            if release && !all {
                return KeyEncoding::None;
            }
            all || (disambiguate && modified)
        }
        Key::Insert
        | Key::Delete
        | Key::Left
        | Key::Right
        | Key::Up
        | Key::Down
        | Key::PageUp
        | Key::PageDown
        | Key::Home
        | Key::End
        | Key::Function(_)
            if !matches!(event.key, Key::Function(f) if f.number() > 12) =>
        {
            // 従来の形式でバイト列が無い組み合わせは、端末やアプリが自分で使うので、どのフラグでも送らない。
            let start = out.len();
            if !write_legacy(out, &event.with_kind(KeyEventKind::Press), options) {
                return KeyEncoding::None;
            }
            let f3 = event.key == Key::Function(FunctionKey::F3);
            if press && !all && !(f3 && disambiguate) && !locked {
                return KeyEncoding::Legacy;
            }
            out.truncate(start);
            true
        }
        Key::Char(_) => all || (disambiguate && command) || release,
        Key::Unidentified => all || (disambiguate && command),
        // 字を打つテンキーのキーは、字のキーと同じ。ほか（移動のキー・Enter・真ん中のキー）は、フラグ 1 でも送る。真ん中の
        // キーの繰り返しは、矢印と同じくフラグ 2 で区別する。
        Key::Keypad(key) => {
            all || (disambiguate && (command || !types_text(key)))
                || release
                || (key == KeypadKey::Begin && !press)
        }
        // 修飾キー単独とロックのキーは、フラグ 8 のときだけ。
        Key::Modifier(_) | Key::CapsLock | Key::ScrollLock | Key::NumLock => {
            if !all {
                return KeyEncoding::None;
            }
            true
        }
        // ここに来るのは、フラグ 1・2・8 のどれかがあるときだけ。
        Key::Menu => true,
        // Print Screen・Pause・メディアキー・F13 以降（と、これから足されるキー）。従来の形式には無い。
        _ => {
            if !disambiguate {
                return KeyEncoding::None;
            }
            true
        }
    };
    if !kitty {
        return legacy(out, &event);
    }
    let mut fields = KittyFields::from_flags(flags);
    fields.text &= !command;
    fields.lock_modifiers = reports_locks;
    if write_kitty(out, &event, fields) {
        KeyEncoding::Kitty
    } else {
        KeyEncoding::None
    }
}

/// テンキーのキーを、本体側の同じキーにする。数字と記号は、Shift で変わらない字のキーにする。区切りと真ん中のキーは、本体側に
/// 同じキーが無いので、そのまま（kitty 本体と同じ）。
fn main_key_of_keypad(mut event: KeyEvent<'_>) -> KeyEvent<'_> {
    let Key::Keypad(keypad) = event.key else {
        return event;
    };
    let mut char_key = |c| {
        event.alternates = AlternateKeys::NONE.with_shifted(c);
        Key::Char(c)
    };
    event.key = match keypad {
        KeypadKey::Digit0 => char_key('0'),
        KeypadKey::Digit1 => char_key('1'),
        KeypadKey::Digit2 => char_key('2'),
        KeypadKey::Digit3 => char_key('3'),
        KeypadKey::Digit4 => char_key('4'),
        KeypadKey::Digit5 => char_key('5'),
        KeypadKey::Digit6 => char_key('6'),
        KeypadKey::Digit7 => char_key('7'),
        KeypadKey::Digit8 => char_key('8'),
        KeypadKey::Digit9 => char_key('9'),
        KeypadKey::Decimal => char_key('.'),
        KeypadKey::Divide => char_key('/'),
        KeypadKey::Multiply => char_key('*'),
        KeypadKey::Subtract => char_key('-'),
        KeypadKey::Add => char_key('+'),
        KeypadKey::Equal => char_key('='),
        KeypadKey::Enter => Key::Enter,
        KeypadKey::Left => Key::Left,
        KeypadKey::Right => Key::Right,
        KeypadKey::Up => Key::Up,
        KeypadKey::Down => Key::Down,
        KeypadKey::PageUp => Key::PageUp,
        KeypadKey::PageDown => Key::PageDown,
        KeypadKey::Home => Key::Home,
        KeypadKey::End => Key::End,
        KeypadKey::Insert => Key::Insert,
        KeypadKey::Delete => Key::Delete,
        KeypadKey::Separator | KeypadKey::Begin => event.key,
    };
    event
}

/// 修飾キーのうち、どれを押しているか。
#[derive(Clone, Copy)]
struct Held {
    shift: bool,
    alt: bool,
    ctrl: bool,
    sup: bool,
    hyper: bool,
    meta: bool,
}

impl Held {
    fn of(modifiers: Modifiers) -> Self {
        Self {
            shift: modifiers.contains(Modifiers::SHIFT),
            alt: modifiers.contains(Modifiers::ALT),
            ctrl: modifiers.contains(Modifiers::CTRL),
            sup: modifiers.contains(Modifiers::SUPER),
            hyper: modifiers.contains(Modifiers::HYPER),
            meta: modifiers.contains(Modifiers::META),
        }
    }

    /// Super・Hyper・Meta のどれかを押しているか。従来の形式には、これらと字を合わせた書き方が無い。
    fn command(self) -> bool {
        self.sup || self.hyper || self.meta
    }
}

#[cfg(test)]
mod tests {
    //! 形の選び方の分岐。端末のモードとの組み合わせは `tests/key_report.rs` の表で確かめる。

    use super::*;

    fn enc(event: KeyEvent<'_>, flags: u32) -> (KeyEncoding, Vec<u8>) {
        let mut out = b"x".to_vec();
        let modes = KeyModes {
            application_cursor_keys: false,
            kitty_flags: flags,
        };
        let encoding = encode(&mut out, &event, modes);
        // 何も書かないときは `out` を変えない。書くときは後ろに足す。
        assert_eq!(encoding == KeyEncoding::None, out == b"x", "{event:?}");
        (encoding, out[1..].to_vec())
    }

    fn kitty(s: &str) -> (KeyEncoding, Vec<u8>) {
        (KeyEncoding::Kitty, s.as_bytes().to_vec())
    }

    fn legacy(s: &str) -> (KeyEncoding, Vec<u8>) {
        (KeyEncoding::Legacy, s.as_bytes().to_vec())
    }

    const NONE: (KeyEncoding, Vec<u8>) = (KeyEncoding::None, Vec::new());
    const RELEASE: KeyEventKind = KeyEventKind::Release;
    const REPEAT: KeyEventKind = KeyEventKind::Repeat;

    #[test]
    fn without_flags_everything_is_legacy() {
        // フラグ 4・16 だけでは、形は変わらない。
        for flags in [0, 4, 16, 20] {
            assert_eq!(enc(KeyEvent::press(Key::Escape), flags), legacy("\x1b"));
            assert_eq!(
                enc(KeyEvent::press(Key::Char('a')).with_text("a"), flags),
                (KeyEncoding::Text, b"a".to_vec())
            );
            assert_eq!(
                enc(KeyEvent::press(Key::Up).with_kind(RELEASE), flags),
                NONE
            );
        }
    }

    #[test]
    fn characters_without_legacy_bytes_use_the_kitty_form() {
        let a = KeyEvent::press(Key::Char('a')).with_text("a");
        let ctrl_shift = a.with_modifiers(Modifiers::CTRL | Modifiers::SHIFT);
        for flags in [0, 2, 16] {
            assert_eq!(enc(ctrl_shift, flags), kitty("\x1b[97;6u"));
            assert_eq!(
                enc(a.with_modifiers(Modifiers::SUPER), flags),
                kitty("\x1b[97;9u")
            );
        }
        // 繰り返しはフラグ 2 のときだけ区別し、離したことはフラグ 2 が無ければ送らない。
        assert_eq!(enc(ctrl_shift.with_kind(REPEAT), 0), kitty("\x1b[97;6u"));
        assert_eq!(enc(ctrl_shift.with_kind(REPEAT), 2), kitty("\x1b[97;6:2u"));
        assert_eq!(enc(ctrl_shift.with_kind(RELEASE), 0), NONE);
        // 字を打つ場面で確定した字が無いときは、送らない。
        assert_eq!(enc(KeyEvent::press(Key::Char('a')), 0), NONE);
    }

    #[test]
    fn application_cursor_keys_only_change_the_legacy_form() {
        let app = |flags| KeyModes {
            application_cursor_keys: true,
            kitty_flags: flags,
        };
        let mut out = Vec::new();
        assert_eq!(
            encode(&mut out, &KeyEvent::press(Key::Up), app(0)),
            KeyEncoding::Legacy
        );
        assert_eq!(
            encode(&mut out, &KeyEvent::press(Key::Up), app(8)),
            KeyEncoding::Kitty
        );
        assert_eq!(out, b"\x1bOA\x1b[A");
    }

    #[test]
    fn keys_without_legacy_bytes_are_never_sent() {
        let shift_page_up = KeyEvent::press(Key::PageUp).with_modifiers(Modifiers::SHIFT);
        let super_up = KeyEvent::press(Key::Up).with_modifiers(Modifiers::SUPER);
        for flags in [1, 2, 8, 31] {
            for kind in [KeyEventKind::Press, REPEAT, RELEASE] {
                assert_eq!(enc(shift_page_up.with_kind(kind), flags), NONE);
                assert_eq!(enc(super_up.with_kind(kind), flags), NONE);
            }
        }
        // テンキーの Page Up は、フラグ 1 か 8 のとき別のキーとして送る。
        let keypad =
            KeyEvent::press(Key::Keypad(KeypadKey::PageUp)).with_modifiers(Modifiers::SHIFT);
        assert_eq!(enc(keypad, 2), NONE);
        assert_eq!(enc(keypad, 1), kitty("\x1b[57421;2u"));
        assert_eq!(enc(keypad, 8), kitty("\x1b[57421;2u"));
    }

    #[test]
    fn release_of_a_text_key_needs_only_flag_2() {
        let a = KeyEvent::press(Key::Char('a')).with_kind(RELEASE);
        assert_eq!(enc(a, 1), NONE);
        assert_eq!(enc(a, 2), kitty("\x1b[97;1:3u"));
        assert_eq!(enc(a, 3), kitty("\x1b[97;1:3u"));
        // Enter・Tab・Backspace の解放はフラグ 8 のときだけ。どのキーか分からない字の解放は送らない。
        for key in [Key::Enter, Key::Tab, Key::Backspace, Key::Unidentified] {
            assert_eq!(enc(KeyEvent::press(key).with_kind(RELEASE), 3), NONE);
        }
        assert_eq!(
            enc(KeyEvent::press(Key::Tab).with_kind(RELEASE), 10),
            kitty("\x1b[9;1:3u")
        );
        assert_eq!(
            enc(KeyEvent::press(Key::Unidentified).with_kind(RELEASE), 10),
            NONE
        );
    }

    #[test]
    fn associated_text_needs_flags_8_and_16_and_no_command_modifier() {
        let a = KeyEvent::press(Key::Char('a')).with_text("a");
        assert_eq!(enc(a, 8), kitty("\x1b[97u"));
        assert_eq!(enc(a, 24), kitty("\x1b[97;;97u"));
        assert_eq!(
            enc(a.with_modifiers(Modifiers::SHIFT).with_text("A"), 24),
            kitty("\x1b[97;2;65u")
        );
        for m in [
            Modifiers::CTRL,
            Modifiers::ALT,
            Modifiers::SUPER,
            Modifiers::HYPER,
            Modifiers::META,
        ] {
            let (encoding, bytes) = enc(a.with_modifiers(m), 24);
            assert_eq!(encoding, KeyEncoding::Kitty);
            assert!(bytes.ends_with(b"u") && !bytes.ends_with(b";97u"), "{m:?}");
        }
    }
}

#[cfg(test)]
mod bench {
    //! キー入力の書き出しの重さを測る（従来のベンチマーク `support::work` の `bench` は端末への書き込みだけを測るため）。
    //!
    //! cargo test --release -p coneko-term key_report_bench -- --ignored --nocapture

    use super::{
        write_kitty, write_legacy, AlternateKeys, FunctionKey, Key, KeyEvent, KeyEventKind,
        KittyFields, LegacyOptions, Modifiers,
    };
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
