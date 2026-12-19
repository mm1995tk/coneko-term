//! 復元の書き出しのテスト。期待するバイト列はリテラルで書き、テストする側のコードから作らない
//! （規格の値を誤って変えたときに気づけるように）。書いたものを [`Decoder`] で読み戻し、同じ値の命令に
//! なることも確かめる。

use super::*;
use crate::colour::{Dynamic, Request, Target};
use crate::command::{Command, Decoder, Handler};
use crate::cursor;
use crate::mode::{AnsiMode, PrivateMode};
use crate::text_sizing::{HorizontalAlignment, VerticalAlignment};

/// 読み戻した命令の、比べる部分（`Debug` の書き方）。
#[derive(Default)]
struct Got(Vec<String>);

impl Handler for Got {
    fn command(&mut self, command: Command<'_>) {
        let s = match command {
            Command::Cursor(cursor::Command::Move(m)) => format!("{:?}", m.motion),
            Command::Cursor(cursor::Command::Style(s)) => format!("{:?}", s.appearance),
            Command::Cursor(c) => format!("{c:?}"),
            Command::Mode(crate::mode::Command::Set(m)) => {
                format!("set {:?}", m.into_iter().collect::<Vec<_>>())
            }
            Command::Mode(crate::mode::Command::Reset(m)) => {
                format!("reset {:?}", m.into_iter().collect::<Vec<_>>())
            }
            Command::Rendition(r) => {
                format!("{:?}", r.attributes().into_iter().collect::<Vec<_>>())
            }
            Command::Keyboard(k) => format!("{:?}", k.function),
            Command::TextSizing(t) => format!("{:?}", t.sized_text()),
            Command::Prompt(p) => format!("{:?}", p.mark),
            Command::Colour(c) => format!("{:?}", c.requests().collect::<Vec<_>>()),
            Command::Graphics(g) => format!(
                "G {} {}",
                String::from_utf8_lossy(g.control()),
                g.payload().map_or(0, <[u8]>::len)
            ),
            other => format!("{other:?}"),
        };
        self.0.push(s);
    }
}

fn decode(bytes: &[u8]) -> Vec<String> {
    let mut got = Got::default();
    Decoder::new().advance(&mut got, bytes);
    got.0
}

fn bytes(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut out = Vec::new();
    f(&mut out);
    out
}

#[test]
fn reset_save_cursor_and_line_breaks() {
    assert_eq!(bytes(write_reset), b"\x1bc");
    assert_eq!(bytes(write_save_cursor), b"\x1b7");
    assert_eq!(bytes(write_line_break), b"\r\n");
    assert_eq!(bytes(write_line_feed), b"\n");
    assert_eq!(decode(&bytes(write_save_cursor)), vec!["Save"]);
}

#[test]
fn motions() {
    let cases: [(Motion, &[u8], cursor::Motion); 4] = [
        (
            Motion::Position { row: 3, column: 12 },
            b"\x1b[3;12H",
            cursor::Motion::Position { row: 3, column: 12 },
        ),
        (Motion::Column(7), b"\x1b[7G", cursor::Motion::Column(7)),
        (Motion::Up(2), b"\x1b[2A", cursor::Motion::Up(2)),
        (Motion::Down(15), b"\x1b[15B", cursor::Motion::Down(15)),
    ];
    for (m, want, read) in cases {
        let b = bytes(|o| write_motion(o, m));
        assert_eq!(b, want, "{m:?}");
        assert_eq!(decode(&b), vec![format!("{read:?}")]);
    }
}

#[test]
fn modes() {
    let cases: [(Mode, bool, &[u8]); 5] = [
        (Mode::Private(PrivateMode::CursorKeys), true, b"\x1b[?1h"),
        (
            Mode::Private(PrivateMode::ClipboardPasteEvents),
            false,
            b"\x1b[?5522l",
        ),
        (
            Mode::Private(PrivateMode::AlternateScreenClear),
            true,
            b"\x1b[?1047h",
        ),
        (Mode::Ansi(AnsiMode::Insert), true, b"\x1b[4h"),
        (Mode::Ansi(AnsiMode::LinefeedNewline), false, b"\x1b[20l"),
    ];
    for (mode, on, want) in cases {
        let b = bytes(|o| write_mode(o, mode, on));
        assert_eq!(b, want, "{mode:?}");
        let verb = if on { "set" } else { "reset" };
        assert_eq!(decode(&b), vec![format!("{verb} [{mode:?}]")]);
    }
}

#[test]
fn rendition() {
    let attrs = [
        Attribute::Reset,
        Attribute::Bold,
        Attribute::Faint,
        Attribute::Italic,
        Attribute::SlowBlink,
        Attribute::Inverse,
        Attribute::Conceal,
        Attribute::CrossedOut,
        Attribute::Underline(UnderlineStyle::Single),
        Attribute::Underline(UnderlineStyle::Double),
        Attribute::Underline(UnderlineStyle::Curly),
        Attribute::Underline(UnderlineStyle::Dotted),
        Attribute::Underline(UnderlineStyle::Dashed),
        Attribute::Foreground(Colour::Indexed(1)),
        Attribute::Background(Colour::Rgb(1, 2, 3)),
        Attribute::UnderlineColour(Colour::Indexed(200)),
    ];
    // パーサーが読むパラメーターの数には上限があるので、2 つに分けて確かめる。
    let b = bytes(|o| write_rendition(o, attrs));
    assert_eq!(
        b,
        b"\x1b[0;1;2;3;5;7;8;9;4;4:2;4:3;4:4;4:5;38;5;1;48;2;1;2;3;58;5;200m"
    );
    assert_eq!(decode(&b), vec![format!("{attrs:?}")]);

    let rest = [
        Attribute::RapidBlink,
        Attribute::NormalIntensity,
        Attribute::NotBold,
        Attribute::NotFaint,
        Attribute::NotItalic,
        Attribute::NotUnderlined,
        Attribute::NotBlinking,
        Attribute::NotInverse,
        Attribute::Reveal,
        Attribute::NotCrossedOut,
        Attribute::Underline(UnderlineStyle::None),
        Attribute::Underline(UnderlineStyle::Other(9)),
        Attribute::UnderlineColour(Colour::Rgb(9, 8, 7)),
        Attribute::Foreground(Colour::Default),
        Attribute::Background(Colour::Default),
        Attribute::UnderlineColour(Colour::Default),
    ];
    let b = bytes(|o| write_rendition(o, rest));
    assert_eq!(
        b,
        b"\x1b[6;22;221;222;23;24;25;27;28;29;4:0;4:9;58;2;9;8;7;39;49;59m"
    );
    assert_eq!(decode(&b), vec![format!("{rest:?}")]);
}

#[test]
fn screen_controls() {
    assert_eq!(bytes(|o| write_scroll_region(o, 2, 5)), b"\x1b[2;5r");
    assert_eq!(bytes(write_clear_all_tabs), b"\x1b[3g");
    assert_eq!(bytes(write_tab_set), b"\x1bH");
    assert_eq!(bytes(|o| write_erase_characters(o, 3)), b"\x1b[3X");
    for (shape, blinking, want) in [
        (Shape::Block, true, b"\x1b[1 q"),
        (Shape::Block, false, b"\x1b[2 q"),
        (Shape::Underline, true, b"\x1b[3 q"),
        (Shape::Underline, false, b"\x1b[4 q"),
        (Shape::Bar, true, b"\x1b[5 q"),
        (Shape::Bar, false, b"\x1b[6 q"),
    ] {
        let appearance = Appearance { shape, blinking };
        let b = bytes(|o| write_cursor_style(o, appearance));
        assert_eq!(b, want);
        assert_eq!(decode(&b), vec![format!("{:?}", Some(appearance))]);
    }
}

#[test]
fn keyboard_push() {
    let b = bytes(|o| write_keyboard_push(o, 13));
    assert_eq!(b, b"\x1b[>13u");
    assert_eq!(decode(&b), vec!["Push { flags: 13 }"]);
}

#[test]
fn colours() {
    let cases: [(XtermTarget, Target, &[u8]); 4] = [
        (
            XtermTarget::Palette(200),
            Target::Palette(200),
            b"\x1b]4;200;rgb:12/34/ab\x1b\\",
        ),
        (
            XtermTarget::Dynamic(Dynamic::Foreground),
            Target::Foreground,
            b"\x1b]10;rgb:12/34/ab\x1b\\",
        ),
        (
            XtermTarget::Dynamic(Dynamic::Background),
            Target::Background,
            b"\x1b]11;rgb:12/34/ab\x1b\\",
        ),
        (
            XtermTarget::Dynamic(Dynamic::Cursor),
            Target::Cursor,
            b"\x1b]12;rgb:12/34/ab\x1b\\",
        ),
    ];
    for (target, read, want) in cases {
        let b = bytes(|o| write_colour(o, target, [0x12, 0x34, 0xab]));
        assert_eq!(b, want, "{target:?}");
        let request = Request::Set {
            target: read,
            colour: [0x12, 0x34, 0xab],
        };
        assert_eq!(decode(&b), vec![format!("{:?}", [request])]);
    }
}

#[test]
fn prompt_marks() {
    for (mark, want) in [
        (PromptMark::CommandStart, b"\x1b]133;B\x07"),
        (PromptMark::CommandExecuted, b"\x1b]133;C\x07"),
        (PromptMark::CommandFinished, b"\x1b]133;D\x07"),
    ] {
        let b = bytes(|o| write_prompt_mark(o, mark));
        assert_eq!(b, want);
        assert_eq!(decode(&b), vec![format!("{:?}", Some(mark))]);
    }
}

#[test]
fn sized_text() {
    let whole = SizedText {
        scale: 2,
        width: 1,
        numerator: 0,
        denominator: 0,
        vertical: VerticalAlignment::Top,
        horizontal: HorizontalAlignment::Left,
        text: "ab",
    };
    let b = bytes(|o| write_sized_text(o, &whole));
    assert_eq!(b, b"\x1b]66;s=2:w=1;ab\x1b\\");
    assert_eq!(decode(&b), vec![format!("{:?}", Some(whole))]);

    let fraction = SizedText {
        scale: 1,
        width: 1,
        numerator: 1,
        denominator: 3,
        vertical: VerticalAlignment::Bottom,
        horizontal: HorizontalAlignment::Centre,
        text: "x",
    };
    let b = bytes(|o| write_sized_text(o, &fraction));
    assert_eq!(b, b"\x1b]66;s=1:w=1:n=1:d=3:v=1:h=2;x\x1b\\");
    assert_eq!(decode(&b), vec![format!("{:?}", Some(fraction))]);
}

#[test]
fn image_in_one_chunk() {
    let image = Image {
        id: 7,
        number: Some(3),
        format: Format::Rgb,
        compressed: true,
        width: 2,
        height: 1,
        data: &[1, 2, 3, 4, 5, 6],
    };
    let b = bytes(|o| write_image(o, &image));
    assert_eq!(b, b"\x1b_Ga=t,i=7,f=24,I=3,o=z,s=2,v=1,q=2;AQIDBAUG\x1b\\");
    assert_eq!(decode(&b), vec!["G a=t,i=7,f=24,I=3,o=z,s=2,v=1,q=2 8"]);

    let plain = Image {
        number: None,
        compressed: false,
        width: 0,
        height: 0,
        format: Format::Png,
        ..image
    };
    assert_eq!(
        bytes(|o| write_image(o, &plain)),
        b"\x1b_Ga=t,i=7,f=100,q=2;AQIDBAUG\x1b\\"
    );
    let empty = Image { data: &[], ..image };
    assert_eq!(bytes(|o| write_image(o, &empty)), b"");
}

#[test]
fn image_in_chunks() {
    // base64 で 4096 + 4096 + 4 字。
    let data = vec![0u8; 3 * (2 * 4096 / 4 + 1)];
    let image = Image {
        id: 1,
        number: None,
        format: Format::Rgba,
        compressed: false,
        width: 0,
        height: 0,
        data: &data,
    };
    let b = bytes(|o| write_image(o, &image));
    let a = "A".repeat(4096);
    let want =
        format!("\x1b_Ga=t,i=1,f=32,q=2,m=1;{a}\x1b\\\x1b_Gm=1;{a}\x1b\\\x1b_Gm=0;AAAA\x1b\\");
    assert_eq!(String::from_utf8(b.clone()).unwrap(), want);
    assert_eq!(
        decode(&b),
        vec!["G a=t,i=1,f=32,q=2,m=1 4096", "G m=1 4096", "G m=0 4"]
    );
}

#[test]
fn placements() {
    let p = Placement {
        image_id: 7,
        placement_id: 1,
        source: [3, 4, 10, 12],
        offset: [2, 3],
        cells: Some((2, 2)),
        z: -1,
        virtual_placement: false,
    };
    let b = bytes(|o| write_placement(o, &p));
    assert_eq!(
        b,
        b"\x1b_Ga=p,i=7,p=1,x=3,y=4,w=10,h=12,X=2,Y=3,c=2,r=2,z=-1,C=1,q=2\x1b\\"
    );
    assert_eq!(
        decode(&b),
        vec!["G a=p,i=7,p=1,x=3,y=4,w=10,h=12,X=2,Y=3,c=2,r=2,z=-1,C=1,q=2 0"]
    );

    let bare = Placement {
        image_id: 5,
        placement_id: 0,
        source: [0; 4],
        offset: [0; 2],
        cells: None,
        z: 0,
        virtual_placement: false,
    };
    assert_eq!(
        bytes(|o| write_placement(o, &bare)),
        b"\x1b_Ga=p,i=5,C=1,q=2\x1b\\"
    );
    let virtual_placement = Placement {
        cells: Some((2, 1)),
        z: 4,
        virtual_placement: true,
        ..bare
    };
    assert_eq!(
        bytes(|o| write_placement(o, &virtual_placement)),
        b"\x1b_Ga=p,i=5,c=2,r=1,z=4,U=1,C=1,q=2\x1b\\"
    );
}
