//! kitty の画像以外の拡張と OSC 7501（#170）の値の型・定数・字の判定を、型から独立して書いた一覧と比べる。

use crate::kitty::{
    self, clipboard, colour, dnd, file_transfer, keyboard, multi_cursor, notification,
    pointer_shape, text_sizing,
};
use crate::rex;

/// 全バイトで受理する集合と往復を確かめる。
fn scan_bytes(expected: &[u8], from: fn(u8) -> Option<u8>) {
    for b in 0..=255 {
        let value = from(b);
        assert_eq!(value.is_some(), expected.contains(&b), "{b}");
        if let Some(value) = value {
            assert_eq!(value, b);
        }
    }
}

/// 小さい数の全域と、上位ビットを立てた数を調べる。
fn scan_numbers(expected: &[u32], from: fn(u32) -> Option<u32>) {
    for n in 0..=65535 {
        let value = from(n);
        assert_eq!(value.is_some(), expected.contains(&n), "{n}");
        if let Some(value) = value {
            assert_eq!(value, n);
        }
    }
    assert_eq!(from(u32::MAX), None);
    for &e in expected {
        assert_eq!(from(e + 65536), None);
        assert_eq!(from(e + 131072), None);
        assert_eq!(from(u32::MAX - 65535 + e), None);
    }
}

/// 名前の往復・重複・紛らわしい変形を調べる。
fn check_names(expected: &[&str], from: NameParser) {
    assert_eq!(from(b""), Err(b"".as_slice()));
    assert_eq!(from(b"\xff"), Err(b"\xff".as_slice()));
    for (i, &word) in expected.iter().enumerate() {
        let bytes = word.as_bytes();
        assert!(!bytes.is_empty());
        assert!(bytes.len() < 64);
        assert_eq!(from(bytes), Ok(word));

        for &other in &expected[i + 1..] {
            assert_ne!(word, other);
            assert_ne!(from(bytes), from(other.as_bytes()));
        }

        let mut buffer = [0; 64];
        buffer[..bytes.len()].copy_from_slice(bytes);
        if bytes[0].is_ascii_alphabetic() {
            buffer[0] = if bytes[0].is_ascii_lowercase() {
                bytes[0].to_ascii_uppercase()
            } else {
                bytes[0].to_ascii_lowercase()
            };
            assert_eq!(
                from(&buffer[..bytes.len()]),
                Err(&buffer[..bytes.len()]),
                "{word}"
            );
            buffer[0] = bytes[0];
        }
        // 最後の 1 字を落とした語は、それ自体が一覧にあるとき（file transfer の `prm` と `pr`）を除いて読まない。
        let shorter = &bytes[..bytes.len() - 1];
        if !expected.iter().any(|w| w.as_bytes() == shorter) {
            assert_eq!(from(shorter), Err(shorter), "{word}");
        }
        buffer[bytes.len()] = b'x';
        assert_eq!(
            from(&buffer[..bytes.len() + 1]),
            Err(&buffer[..bytes.len() + 1]),
            "{word}"
        );
    }
}

#[test]
fn bytes_match_the_fixed_lists() {
    scan_bytes(b"swndvh", |b| {
        text_sizing::MetadataKey::from_byte(b).map(text_sizing::MetadataKey::byte)
    });
    scan_bytes(b"=><?", |b| {
        pointer_shape::Operation::from_byte(b).map(pointer_shape::Operation::byte)
    });
    scan_bytes(b"01", |b| {
        pointer_shape::Support::from_byte(b).map(pointer_shape::Support::byte)
    });
    scan_bytes(b"acdefginopstuw", |b| {
        notification::MetadataKey::from_byte(b).map(notification::MetadataKey::byte)
    });
    scan_bytes(b"tmioxyXY", |b| {
        dnd::MetadataKey::from_byte(b).map(dnd::MetadataKey::byte)
    });
    scan_bytes(b"aAmMrRopPeEkq", |b| {
        dnd::EventType::from_byte(b).map(dnd::EventType::byte)
    });
}

#[test]
fn numbers_match_the_fixed_lists() {
    scan_numbers(&[1, 2, 3], |n| {
        keyboard::SetMode::from_number(n).map(keyboard::SetMode::number)
    });
    scan_numbers(&[1, 2, 3], |n| {
        keyboard::EventType::from_number(n).map(keyboard::EventType::number)
    });
    scan_numbers(&[0, 1, 2, 3, 29, 30, 40, 100, 101], |n| {
        multi_cursor::Command::from_number(n).map(multi_cursor::Command::number)
    });
    scan_numbers(&[0, 2, 4], |n| {
        multi_cursor::CoordinateType::from_number(n).map(multi_cursor::CoordinateType::number)
    });
    scan_numbers(&[0, 1, 2, 5], |n| {
        multi_cursor::ColourSpace::from_number(n).map(multi_cursor::ColourSpace::number)
    });
    scan_numbers(&[0, 1, 2], |n| {
        text_sizing::VerticalAlignment::from_number(n).map(text_sizing::VerticalAlignment::number)
    });
    scan_numbers(&[0, 1, 2], |n| {
        text_sizing::HorizontalAlignment::from_number(n)
            .map(text_sizing::HorizontalAlignment::number)
    });
    scan_numbers(&[0, 1, 2], |n| {
        notification::Urgency::from_number(n).map(notification::Urgency::number)
    });
    scan_numbers(&[0, 1], |n| {
        notification::Encoding::from_number(n).map(notification::Encoding::number)
    });
    scan_numbers(&[0, 1], |n| {
        notification::Done::from_number(n).map(notification::Done::number)
    });
    scan_numbers(&[0, 1], |n| {
        notification::CloseReport::from_number(n).map(notification::CloseReport::number)
    });
    scan_numbers(&[0, 1, 2], |n| {
        file_transfer::Quiet::from_number(n).map(file_transfer::Quiet::number)
    });
    scan_numbers(&[0, 1], |n| {
        dnd::More::from_number(n).map(dnd::More::number)
    });
    scan_numbers(&[0, 1, 2], |n| {
        dnd::DropOperation::from_number(n).map(dnd::DropOperation::number)
    });
    scan_numbers(&[1, 2, 3], |n| {
        dnd::OfferedOperations::from_number(n).map(dnd::OfferedOperations::number)
    });
    scan_numbers(&[0, 24, 32, 100], |n| {
        dnd::ImageFormat::from_number(n).map(dnd::ImageFormat::number)
    });
    scan_numbers(&[1, 2, 3, 4, 5], |n| {
        dnd::OfferEvent::from_number(n).map(dnd::OfferEvent::number)
    });
    scan_numbers(&[0, 1], |n| {
        dnd::FinishOutcome::from_number(n).map(dnd::FinishOutcome::number)
    });
    scan_numbers(&[1, 2], |n| {
        dnd::OfferSwitch::from_number(n).map(dnd::OfferSwitch::number)
    });
}

/// 名前を読む関数。
type NameParser = fn(&[u8]) -> Result<&'static str, &[u8]>;

/// 固定の名前・類似語・変換関数。
type NameCase<'a> = (&'a [&'a str], &'a [&'a str], NameParser);

#[test]
fn names_match_the_fixed_lists() {
    let cases: &[NameCase] = &[
        (
            &[
                "foreground",
                "background",
                "selection_background",
                "selection_foreground",
                "cursor",
                "cursor_text",
                "visual_bell",
            ],
            &["Foreground", "fg", "transparent_background_color"],
            |b| colour::NamedColourKey::try_from(b).map(colour::NamedColourKey::name),
        ),
        (
            &[
                "alias",
                "cell",
                "copy",
                "crosshair",
                "default",
                "e-resize",
                "ew-resize",
                "grab",
                "grabbing",
                "help",
                "move",
                "n-resize",
                "ne-resize",
                "nesw-resize",
                "no-drop",
                "not-allowed",
                "ns-resize",
                "nw-resize",
                "nwse-resize",
                "pointer",
                "progress",
                "s-resize",
                "se-resize",
                "sw-resize",
                "text",
                "vertical-text",
                "w-resize",
                "wait",
                "zoom-in",
                "zoom-out",
            ],
            &["auto", "none", "hand", "e_resize"],
            |b| pointer_shape::Shape::try_from(b).map(pointer_shape::Shape::name),
        ),
        (
            &["__current__", "__default__", "__grabbed__"],
            &["current", "__Current__", "__active__"],
            |b| pointer_shape::QueryName::try_from(b).map(pointer_shape::QueryName::name),
        ),
        (
            &["title", "body", "close", "icon", "?", "alive", "buttons"],
            &["query", "button", "message"],
            |b| notification::PayloadType::try_from(b).map(notification::PayloadType::name),
        ),
        (
            &["report", "focus"],
            &["activate", "none", "dismiss"],
            |b| notification::Action::try_from(b).map(notification::Action::name),
        ),
        (
            &["always", "unfocused", "invisible"],
            &["never", "focused", "visible"],
            |b| notification::Occasion::try_from(b).map(notification::Occasion::name),
        ),
        (
            &["type", "status", "mime", "loc", "pw", "name", "id"],
            &["location", "password", "identifier"],
            |b| clipboard::MetadataKey::try_from(b).map(clipboard::MetadataKey::name),
        ),
        (
            &["read", "write", "wdata", "walias"],
            &["data", "alias", "rdata"],
            |b| clipboard::Type::try_from(b).map(clipboard::Type::name),
        ),
        (
            &["primary"],
            &["clipboard", "secondary", "selection"],
            |b| clipboard::Location::try_from(b).map(clipboard::Location::name),
        ),
        (
            &[
                "OK", "DATA", "DONE", "ENOSYS", "EPERM", "EBUSY", "EIO", "EINVAL", "EFBIG",
            ],
            &["ok", "ERROR", "ENOENT"],
            |b| clipboard::Status::try_from(b).map(clipboard::Status::name),
        ),
        (
            &[
                "ac", "zip", "ft", "tt", "id", "fid", "pw", "q", "mod", "prm", "sz", "n", "st",
                "pr", "d",
            ],
            &["action", "size", "mtime"],
            |b| file_transfer::Key::try_from(b).map(file_transfer::Key::name),
        ),
        (
            &[
                "send", "file", "data", "end_data", "receive", "cancel", "status", "finish",
            ],
            &["end", "end-data", "recv"],
            |b| file_transfer::Action::try_from(b).map(file_transfer::Action::name),
        ),
        (&["none", "zlib"], &["gzip", "deflate", "raw"], |b| {
            file_transfer::Compression::try_from(b).map(file_transfer::Compression::name)
        }),
        (
            &["regular", "directory", "symlink", "link"],
            &["file", "dir", "hardlink"],
            |b| file_transfer::FileType::try_from(b).map(file_transfer::FileType::name),
        ),
        (&["simple", "rsync"], &["direct", "delta", "stream"], |b| {
            file_transfer::TransmissionType::try_from(b).map(file_transfer::TransmissionType::name)
        }),
        (
            &["OK", "STARTED", "PROGRESS", "CANCELED"],
            &["CANCELLED", "DONE", "ERROR"],
            |b| file_transfer::Status::try_from(b).map(file_transfer::Status::name),
        ),
        (
            &["state", "id", "kind", "progress", "app", "title", "msg"],
            &["status", "message", "application"],
            |b| rex::Key::try_from(b).map(rex::Key::name),
        ),
        (&["states", "kinds"], &["state", "kind", "apps"], |b| {
            rex::ReplyKey::try_from(b).map(rex::ReplyKey::name)
        }),
        (
            &["idle", "working", "done", "blocked", "error", "clear"],
            &["running", "finished", "waiting"],
            |b| rex::State::try_from(b).map(rex::State::name),
        ),
        (
            &["permission", "question", "auth"],
            &["authentication", "approval", "prompt"],
            |b| rex::Kind::try_from(b).map(rex::Kind::name),
        ),
    ];
    for &(expected, near_misses, from) in cases {
        check_names(expected, from);
        for &word in near_misses {
            assert_eq!(from(word.as_bytes()), Err(word.as_bytes()), "{word}");
        }
    }
}

#[test]
fn colour_keys_match_literal_values() {
    use colour::{ColourKey, NamedColourKey};

    let cases: &[(&[u8], ColourKey)] = &[
        (b"foreground", ColourKey::Named(NamedColourKey::Foreground)),
        (b"0", ColourKey::Palette(0)),
        (b"255", ColourKey::Palette(255)),
        (b"007", ColourKey::Palette(7)),
        (b"0000000000255", ColourKey::Palette(255)),
        (
            b"transparent_background_color1",
            ColourKey::TransparentBackground(1),
        ),
        (
            b"transparent_background_color2",
            ColourKey::TransparentBackground(2),
        ),
        (
            b"transparent_background_color3",
            ColourKey::TransparentBackground(3),
        ),
        (
            b"transparent_background_color4",
            ColourKey::TransparentBackground(4),
        ),
        (
            b"transparent_background_color5",
            ColourKey::TransparentBackground(5),
        ),
        (
            b"transparent_background_color6",
            ColourKey::TransparentBackground(6),
        ),
        (
            b"transparent_background_color7",
            ColourKey::TransparentBackground(7),
        ),
        (
            b"transparent_background_color01",
            ColourKey::TransparentBackground(1),
        ),
    ];
    for &(bytes, expected) in cases {
        assert_eq!(ColourKey::try_from(bytes), Ok(expected), "{bytes:?}");
    }

    let invalid: &[&[u8]] = &[
        b"256",
        b"1000",
        b"",
        b"-1",
        b"+1",
        b" 1",
        b"1 ",
        b"0x1",
        b"99999999999999999999",
        b"transparent_background_color0",
        b"transparent_background_color8",
        b"transparent_background_color",
        b"transparent_background_color+1",
        b"Transparent_background_color1",
        b"transparent_background_color\xff",
        b"foreground\xff",
    ];
    for &bytes in invalid {
        assert_eq!(ColourKey::try_from(bytes), Err(bytes), "{bytes:?}");
    }

    for n in 0u32..=999 {
        // 末尾から書き、先頭のゼロを付けない。
        let mut digits = [0; 3];
        let mut start = digits.len();
        let mut remaining = n;
        loop {
            start -= 1;
            digits[start] = b'0' + (remaining % 10) as u8;
            remaining /= 10;
            if remaining == 0 {
                break;
            }
        }
        let expected = if n <= 255 {
            Some(ColourKey::Palette(n as u8))
        } else {
            None
        };
        assert_eq!(ColourKey::try_from(&digits[start..]).ok(), expected, "{n}");
    }
}

#[test]
fn spec_constants() {
    assert_eq!(keyboard::FIELD_SEPARATOR, b';');
    assert_eq!(keyboard::SUBFIELD_SEPARATOR, b':');
    assert_eq!(keyboard::DISAMBIGUATE_ESCAPE_CODES, 1);
    assert_eq!(keyboard::REPORT_EVENT_TYPES, 2);
    assert_eq!(keyboard::REPORT_ALTERNATE_KEYS, 4);
    assert_eq!(keyboard::REPORT_ALL_KEYS_AS_ESCAPE_CODES, 8);
    assert_eq!(keyboard::REPORT_ASSOCIATED_TEXT, 16);
    assert_eq!(keyboard::MODIFIER_SHIFT, 1);
    assert_eq!(keyboard::MODIFIER_ALT, 2);
    assert_eq!(keyboard::MODIFIER_CTRL, 4);
    assert_eq!(keyboard::MODIFIER_SUPER, 8);
    assert_eq!(keyboard::MODIFIER_HYPER, 16);
    assert_eq!(keyboard::MODIFIER_META, 32);
    assert_eq!(keyboard::MODIFIER_CAPS_LOCK, 64);
    assert_eq!(keyboard::MODIFIER_NUM_LOCK, 128);
    assert_eq!(keyboard::MODIFIER_OFFSET, 1);

    // 和と OR が等しく、ビットが重ならない。
    let flags = [
        keyboard::DISAMBIGUATE_ESCAPE_CODES,
        keyboard::REPORT_EVENT_TYPES,
        keyboard::REPORT_ALTERNATE_KEYS,
        keyboard::REPORT_ALL_KEYS_AS_ESCAPE_CODES,
        keyboard::REPORT_ASSOCIATED_TEXT,
    ];
    let flags_or = flags.iter().fold(0, |bits, &flag| bits | flag);
    assert_eq!(flags_or, 31);
    assert_eq!(flags.iter().sum::<u32>(), flags_or);
    let modifiers = [
        keyboard::MODIFIER_SHIFT,
        keyboard::MODIFIER_ALT,
        keyboard::MODIFIER_CTRL,
        keyboard::MODIFIER_SUPER,
        keyboard::MODIFIER_HYPER,
        keyboard::MODIFIER_META,
        keyboard::MODIFIER_CAPS_LOCK,
        keyboard::MODIFIER_NUM_LOCK,
    ];
    let modifiers_or = modifiers.iter().fold(0, |bits, &bit| bits | bit);
    assert_eq!(modifiers_or, 255);
    assert_eq!(modifiers.iter().sum::<u32>(), modifiers_or);

    assert_eq!(multi_cursor::FIELD_SEPARATOR, b';');
    assert_eq!(multi_cursor::SUBFIELD_SEPARATOR, b':');

    assert_eq!(text_sizing::METADATA_END, b';');
    assert_eq!(text_sizing::KEY_SEPARATOR, b':');
    assert_eq!(text_sizing::KEY_VALUE_SEPARATOR, b'=');
    assert_eq!(text_sizing::MIN_SCALE, 1);
    assert_eq!(text_sizing::MAX_SCALE, 7);
    assert_eq!(text_sizing::MAX_WIDTH, 7);
    assert_eq!(text_sizing::MAX_FRACTION, 15);
    assert_eq!(text_sizing::MAX_TEXT_BYTES, 4096);

    assert_eq!(colour::KEY_SEPARATOR, b';');
    assert_eq!(colour::KEY_VALUE_SEPARATOR, b'=');
    assert_eq!(colour::QUERY, b'?');
    assert_eq!(colour::UNKNOWN_KEY, "unknown");
    assert_eq!(colour::MAX_PALETTE_INDEX, 255);
    assert_eq!(
        colour::TRANSPARENT_BACKGROUND_PREFIX,
        "transparent_background_color"
    );
    assert_eq!(colour::TRANSPARENT_BACKGROUND_COUNT, 7);

    assert_eq!(pointer_shape::NAME_SEPARATOR, b',');
    assert_eq!(pointer_shape::NO_SHAPE, "0");
    assert_eq!(pointer_shape::MIN_STACK_DEPTH, 16);

    assert_eq!(notification::METADATA_END, b';');
    assert_eq!(notification::KEY_SEPARATOR, b':');
    assert_eq!(notification::KEY_VALUE_SEPARATOR, b'=');
    assert_eq!(notification::LIST_SEPARATOR, b',');
    assert_eq!(notification::BUTTON_SEPARATOR, '\u{2028}');
    assert_eq!(notification::ACTION_DISABLE, b'-');
    assert_eq!(notification::MIN_TIMEOUT, -1);
    assert_eq!(notification::TIMEOUT_SYSTEM, -1);
    assert_eq!(notification::TIMEOUT_NEVER, 0);
    assert_eq!(notification::RESERVED_IDENTIFIER, "0");
    assert_eq!(notification::UNTRACKED, "untracked");
    assert_eq!(notification::MAX_PAYLOAD_DECODED_BYTES, 2048);
    assert_eq!(notification::MAX_PAYLOAD_ENCODED_BYTES, 4096);

    assert_eq!(clipboard::METADATA_END, b';');
    assert_eq!(clipboard::KEY_SEPARATOR, b':');
    assert_eq!(clipboard::KEY_VALUE_SEPARATOR, b'=');
    assert_eq!(clipboard::MIME_SEPARATOR, b' ');
    assert_eq!(clipboard::LIST_MIME_TYPES, ".");
    assert_eq!(clipboard::PASTE_EVENT_NAME, "Paste event");
    assert_eq!(clipboard::MAX_CHUNK_BYTES, 4096);
    assert_eq!(clipboard::MIN_WRITE_CAPACITY, 67108864);

    assert_eq!(file_transfer::KEY_SEPARATOR, b';');
    assert_eq!(file_transfer::KEY_VALUE_SEPARATOR, b'=');
    assert_eq!(file_transfer::ERROR_SEPARATOR, b':');
    assert_eq!(file_transfer::MAX_CHUNK_BYTES, 4096);
    assert_eq!(file_transfer::MAX_PATH_COMPONENT_BYTES, 255);
    assert_eq!(file_transfer::MAX_PATH_BYTES, 4096);
    assert_eq!(file_transfer::UNSPECIFIED, -1);

    assert_eq!(dnd::METADATA_END, b';');
    assert_eq!(dnd::KEY_SEPARATOR, b':');
    assert_eq!(dnd::KEY_VALUE_SEPARATOR, b'=');
    assert_eq!(dnd::MIME_SEPARATOR, b' ');
    assert_eq!(dnd::OPACITY_SCALE, 1024);
    assert_eq!(dnd::START_DRAG_X, -1);
    assert_eq!(dnd::MAX_CHUNK_ENCODED_BYTES, 4096);
    assert_eq!(dnd::MIN_PRESENT_CAPACITY, 67108864);
    assert_eq!(dnd::ERROR_SEPARATOR, b':');
    assert_eq!(dnd::ERROR_UNKNOWN, "EUNKNOWN");
    assert_eq!(dnd::STATUS_OK, "OK");
    assert_eq!(dnd::CANCEL_DRAG_Y, -1);
    assert_eq!(dnd::LEFT_WINDOW, -1);
    assert_eq!(dnd::ACCEPT_MACHINE_ID_X, 1);
    assert_eq!(dnd::ENTRY_FILE, 0);
    assert_eq!(dnd::ENTRY_SYMLINK, 1);
    assert_eq!(dnd::ENTRY_SEPARATOR, 0x00);
    assert_eq!(dnd::REMOTE_SOURCE_X, 1);
    assert_eq!(dnd::URI_LIST_MIME, "text/uri-list");
    assert_eq!(dnd::MACHINE_ID_VERSION, "1");
    assert_eq!(dnd::MACHINE_ID_VERSION_SEPARATOR, b':');
    assert_eq!(dnd::MACHINE_ID_HMAC_KEY, b"tty-dnd-protocol-machine-id");

    assert_eq!(rex::KEY_SEPARATOR, b':');
    assert_eq!(rex::KEY_VALUE_SEPARATOR, b'=');
    assert_eq!(rex::ID_SEGMENT_SEPARATOR, b'/');
    assert_eq!(rex::LIST_SEPARATOR, b',');
    assert_eq!(rex::QUERY, b'?');
    assert_eq!(rex::MAX_PROGRESS, 100);
    assert_eq!(rex::MAX_SEQUENCE_BYTES, 4096);
    assert_eq!(rex::MAX_KEY_BYTES, 16);
    assert_eq!(rex::MAX_MESSAGE_ENCODED_BYTES, 2732);
    assert_eq!(rex::MAX_MESSAGE_DECODED_BYTES, 2048);
    assert_eq!(rex::MAX_TITLE_ENCODED_BYTES, 256);
    assert_eq!(rex::MAX_TITLE_DECODED_BYTES, 192);
    assert_eq!(rex::MAX_APP_BYTES, 32);
    assert_eq!(rex::MAX_ID_BYTES, 128);
    assert_eq!(rex::MAX_ID_SEGMENT_BYTES, 32);
    assert_eq!(rex::MAX_ID_DEPTH, 8);
    assert_eq!(rex::MAX_RECORDS, 256);
    assert_eq!(rex::MIN_RECORDS, 64);

    assert_eq!(kitty::MOUSE_LEAVE, 128);
}

#[test]
fn byte_predicates_match_literal_sets() {
    for b in 0..=255 {
        assert_eq!(
            notification::is_identifier_byte(b),
            b.is_ascii_alphanumeric() || b"_-+.".contains(&b),
            "{b}"
        );
        assert_eq!(
            clipboard::is_identifier_byte(b),
            b.is_ascii_alphanumeric() || b"_-+.".contains(&b),
            "{b}"
        );
        assert_eq!(
            file_transfer::is_safe_string_byte(b),
            b.is_ascii_alphanumeric() || b"_:./@-".contains(&b),
            "{b}"
        );
        assert_eq!(
            rex::is_value_byte(b),
            b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b),
            "{b}"
        );
        assert_eq!(
            rex::is_segment_byte(b),
            b.is_ascii_alphanumeric() || b"_.+-".contains(&b),
            "{b}"
        );
    }
}
