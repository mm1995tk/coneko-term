//! キー入力の報告を、公開 API（[`Terminal::write`]・[`Terminal::report_key`]・[`Terminal::take_output`]）で検査する結合テスト。
//!
//! 端末のモード（DECCKM、主画面・代替画面ごとの kitty のフラグ）に応じて、同じキー入力が期待するバイト列になることを、
//! 表（`key_report_cases.tsv`）の行ごとに確かめる。同じ表を npm パッケージのテスト（`test/key-report.test.ts`）も
//! 読み、ブラウザーが使う WASM の入口（`Terminal.encodeKey`）で同じ結果になることを照合する。
//!
//! 形の選び方の分岐ごとの検査は `src/semantics/input/keyboard.rs` の単体テスト、バイト列の書き方の検査は `src/semantics/input/keyboard/` の各ファイル（`kitty.rs`・`legacy.rs` など）の単体テストにある。

use coneko_term::keyboard::{
    AlternateKeys, FunctionKey, Key, KeyEncoding, KeyEvent, KeyEventKind, KeypadKey, MediaKey,
    ModifierKey, Modifiers,
};
use coneko_term::Terminal;

const CASES: &str = include_str!("key_report_cases.tsv");

/// 欄の書き方（`-` は空、`\e`・`\s`・`\xHH` など）を戻す。
fn unescape(field: &str) -> Vec<u8> {
    if field == "-" {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut bytes = field.bytes();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        out.push(match bytes.next().expect("escape") {
            b'e' => 0x1b,
            b's' => b' ',
            b'r' => b'\r',
            b't' => b'\t',
            b'0' => 0,
            b'\\' => b'\\',
            b'x' => {
                let hex = [bytes.next().expect("hex"), bytes.next().expect("hex")];
                u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).expect("hex")
            }
            other => panic!("unknown escape \\{}", other as char),
        });
    }
    out
}

fn text(field: &str) -> String {
    String::from_utf8(unescape(field)).expect("UTF-8")
}

fn one_char(field: &str) -> Option<char> {
    let s = text(field);
    let mut chars = s.chars();
    let c = chars.next();
    assert!(chars.next().is_none(), "{field}");
    c
}

fn key(field: &str) -> Key {
    let (name, value) = field.split_once(':').unwrap_or((field, ""));
    match name {
        "char" => Key::Char(one_char(value).expect("char")),
        "f" => Key::Function(FunctionKey::from_number(value.parse().unwrap()).expect("F1-F35")),
        "keypad" => Key::Keypad(match value {
            "decimal" => KeypadKey::Decimal,
            "divide" => KeypadKey::Divide,
            "multiply" => KeypadKey::Multiply,
            "subtract" => KeypadKey::Subtract,
            "add" => KeypadKey::Add,
            "enter" => KeypadKey::Enter,
            "equal" => KeypadKey::Equal,
            "separator" => KeypadKey::Separator,
            "left" => KeypadKey::Left,
            "right" => KeypadKey::Right,
            "up" => KeypadKey::Up,
            "down" => KeypadKey::Down,
            "pageUp" => KeypadKey::PageUp,
            "pageDown" => KeypadKey::PageDown,
            "home" => KeypadKey::Home,
            "end" => KeypadKey::End,
            "insert" => KeypadKey::Insert,
            "delete" => KeypadKey::Delete,
            "begin" => KeypadKey::Begin,
            digit => KeypadKey::from_digit(digit.parse().expect("keypad key")).expect("0-9"),
        }),
        "media" => Key::Media(match value {
            "play" => MediaKey::Play,
            "pause" => MediaKey::Pause,
            "playPause" => MediaKey::PlayPause,
            "reverse" => MediaKey::Reverse,
            "stop" => MediaKey::Stop,
            "fastForward" => MediaKey::FastForward,
            "rewind" => MediaKey::Rewind,
            "trackNext" => MediaKey::TrackNext,
            "trackPrevious" => MediaKey::TrackPrevious,
            "record" => MediaKey::Record,
            "lowerVolume" => MediaKey::LowerVolume,
            "raiseVolume" => MediaKey::RaiseVolume,
            "muteVolume" => MediaKey::MuteVolume,
            other => panic!("unknown media key {other}"),
        }),
        "modifier" => Key::Modifier(match value {
            "leftShift" => ModifierKey::LeftShift,
            "leftControl" => ModifierKey::LeftControl,
            "leftAlt" => ModifierKey::LeftAlt,
            "leftSuper" => ModifierKey::LeftSuper,
            "leftHyper" => ModifierKey::LeftHyper,
            "leftMeta" => ModifierKey::LeftMeta,
            "rightShift" => ModifierKey::RightShift,
            "rightControl" => ModifierKey::RightControl,
            "rightAlt" => ModifierKey::RightAlt,
            "rightSuper" => ModifierKey::RightSuper,
            "rightHyper" => ModifierKey::RightHyper,
            "rightMeta" => ModifierKey::RightMeta,
            "isoLevel3Shift" => ModifierKey::IsoLevel3Shift,
            "isoLevel5Shift" => ModifierKey::IsoLevel5Shift,
            other => panic!("unknown modifier key {other}"),
        }),
        "unidentified" => Key::Unidentified,
        "escape" => Key::Escape,
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "insert" => Key::Insert,
        "delete" => Key::Delete,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "pageUp" => Key::PageUp,
        "pageDown" => Key::PageDown,
        "home" => Key::Home,
        "end" => Key::End,
        "capsLock" => Key::CapsLock,
        "scrollLock" => Key::ScrollLock,
        "numLock" => Key::NumLock,
        "printScreen" => Key::PrintScreen,
        "pause" => Key::Pause,
        "menu" => Key::Menu,
        other => panic!("unknown key {other}"),
    }
}

fn modifiers(field: &str) -> Modifiers {
    if field == "-" {
        return Modifiers::NONE;
    }
    field.split('+').fold(Modifiers::NONE, |all, name| {
        all | match name {
            "shift" => Modifiers::SHIFT,
            "alt" => Modifiers::ALT,
            "ctrl" => Modifiers::CTRL,
            "super" => Modifiers::SUPER,
            "hyper" => Modifiers::HYPER,
            "meta" => Modifiers::META,
            "capsLock" => Modifiers::CAPS_LOCK,
            "numLock" => Modifiers::NUM_LOCK,
            other => panic!("unknown modifier {other}"),
        }
    })
}

#[test]
fn key_reports_follow_the_terminal_modes() {
    let mut checked = 0;
    for (index, line) in CASES.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = format!("key_report_cases.tsv:{}: {line}", index + 1);
        let fields: Vec<&str> = line.split('\t').collect();
        let [setup, kind, key_name, mods, shifted, base, typed, form, bytes] = fields[..] else {
            panic!("{at}: 9 fields expected");
        };
        let typed = text(typed);
        let event = KeyEvent::press(key(key_name))
            .with_kind(match kind {
                "press" => KeyEventKind::Press,
                "repeat" => KeyEventKind::Repeat,
                "release" => KeyEventKind::Release,
                other => panic!("{at}: unknown kind {other}"),
            })
            .with_modifiers(modifiers(mods))
            .with_alternates(AlternateKeys {
                shifted: one_char(shifted),
                base_layout: one_char(base),
            })
            .with_text(&typed);
        let form = match form {
            "none" => KeyEncoding::None,
            "text" => KeyEncoding::Text,
            "legacy" => KeyEncoding::Legacy,
            "kitty" => KeyEncoding::Kitty,
            other => panic!("{at}: unknown form {other}"),
        };
        let bytes = unescape(bytes);

        let mut term = Terminal::new(24, 80);
        term.write(&unescape(setup));
        assert!(term.take_output().is_empty(), "{at}");
        // 出口に入れずに書く入口と、出口に入れる入口が同じ結果になる。
        let mut encoded = b"x".to_vec();
        assert_eq!(term.encode_key(&mut encoded, &event), form, "{at}");
        assert_eq!(encoded[1..], bytes[..], "{at}");
        assert!(term.take_output().is_empty(), "{at}");
        assert_eq!(term.report_key(&event), form, "{at}");
        assert_eq!(term.take_output(), bytes, "{at}");
        checked += 1;
    }
    assert!(checked > 200, "{checked}");
}

/// キー入力の報告は、端末の返事（DSR への答え）と同じ出口に、呼んだ順に入る。IME で確定した字は、
/// kitty のフラグがあっても、キー入力に通さず字のまま送る。
#[test]
fn key_reports_share_the_output_with_replies() {
    let mut term = Terminal::new(24, 80);
    term.write(b"\x1b[>8u");
    assert_eq!(
        term.report_key(&KeyEvent::press(Key::Char('a')).with_text("a")),
        KeyEncoding::Kitty
    );
    term.write(b"\x1b[5n");
    term.queue_output("日本語".as_bytes());
    assert_eq!(
        term.report_key(&KeyEvent::press(Key::Enter)),
        KeyEncoding::Kitty
    );
    let mut want = b"\x1b[97u\x1b[0n".to_vec();
    want.extend_from_slice("日本語".as_bytes());
    want.extend_from_slice(b"\x1b[13u");
    assert_eq!(term.take_output(), want);
    assert!(term.take_output().is_empty());
    // 何も送らないキー入力は、出口を変えない。
    assert_eq!(
        term.report_key(&KeyEvent::press(Key::Char('a')).with_kind(KeyEventKind::Release)),
        KeyEncoding::None
    );
    assert!(term.take_output().is_empty());
}
