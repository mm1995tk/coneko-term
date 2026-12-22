//! 復元用に書き出した命令を公開 API の Decoder で読み戻す。
//! 読み手と書き手が同時に変わっても規格とのずれを検出できるよう、出力バイト列も直接比較する。

use coneko_term::codec::command::colour::{self, Dynamic, Request, Target, XtermTarget};
use coneko_term::codec::command::graphics::{
    write_image, write_placement, Format, Image, Placement,
};
use coneko_term::codec::command::input::keyboard;
use coneko_term::codec::command::mode::{self, AnsiMode, Mode, PrivateMode};
use coneko_term::codec::command::screen::cursor::{self, Appearance, RestoreMotion, Shape};
use coneko_term::codec::command::screen::{erase, index, scroll, tab};
use coneko_term::codec::command::shell::prompt::{self, PromptMark};
use coneko_term::codec::command::terminal;
use coneko_term::codec::command::text::rendition::{self, Attribute, Colour, UnderlineStyle};
use coneko_term::codec::command::text::text_sizing::{
    self, HorizontalAlignment, SizedText, VerticalAlignment,
};
use coneko_term::terminal::decode::{Command, Decoder, Handler};

struct Check<F>(F);

impl<F: FnMut(Command<'_>)> Handler for Check<F> {
    fn command(&mut self, command: Command<'_>) {
        (self.0)(command);
    }
}

fn check_one(bytes: &[u8], check: impl FnOnce(Command<'_>)) {
    let mut pending = Some(check);
    Decoder::new().advance(
        &mut Check(|cmd: Command<'_>| {
            pending.take().expect("余分な命令が届いた")(cmd);
        }),
        bytes,
    );
    assert!(pending.is_none(), "命令が届かなかった");
}

fn bytes(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut out = Vec::new();
    f(&mut out);
    out
}

/// カーソル保存を読み戻し、リセットと改行の書き出しで CR と LF を区別する。
#[test]
fn reset_save_cursor_and_line_breaks() {
    assert_eq!(bytes(terminal::write_reset), b"\x1bc");
    assert_eq!(bytes(cursor::write_save_cursor), b"\x1b7");
    assert_eq!(bytes(index::write_line_break), b"\r\n");
    assert_eq!(bytes(index::write_line_feed), b"\n");
    check_one(&bytes(cursor::write_save_cursor), |cmd| {
        let Command::Cursor(cursor::Command::Save) = cmd else {
            panic!("想定外の命令: {cmd:?}")
        };
    });
}

/// 位置指定と相対移動を読み戻し、行・列の順序と移動方向を確認する。
#[test]
fn motions() {
    let cases: [(RestoreMotion, &[u8], cursor::Motion); 4] = [
        (
            RestoreMotion::Position { row: 3, column: 12 },
            b"\x1b[3;12H",
            cursor::Motion::Position { row: 3, column: 12 },
        ),
        (
            RestoreMotion::Column(7),
            b"\x1b[7G",
            cursor::Motion::Column(7),
        ),
        (RestoreMotion::Up(2), b"\x1b[2A", cursor::Motion::Up(2)),
        (
            RestoreMotion::Down(15),
            b"\x1b[15B",
            cursor::Motion::Down(15),
        ),
    ];
    for (m, want, read) in cases {
        let b = bytes(|o| cursor::write_motion(o, m));
        assert_eq!(b, want, "{m:?}");
        check_one(&b, |cmd| {
            let Command::Cursor(cursor::Command::Move(movement)) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
            assert_eq!(movement.motion, read);
        });
    }
}

/// ANSI と私用モードの区別、モード番号、設定と解除の向きが保たれる。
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
        let b = bytes(|o| mode::write_mode(o, mode, on));
        assert_eq!(b, want, "{mode:?}");
        check_one(&b, |cmd| {
            let modes = match cmd {
                Command::Mode(mode::Command::Set(m)) if on => m,
                Command::Mode(mode::Command::Reset(m)) if !on => m,
                _ => panic!("想定外の命令: {cmd:?}"),
            };
            assert!(modes.into_iter().eq([mode]));
        });
    }
}

/// 複数の文字属性を一度に書き、下線の種類や色の引数が次の属性に混ざらないことを確かめる。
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
    let b = bytes(|o| rendition::write_rendition(o, attrs));
    assert_eq!(
        b,
        b"\x1b[0;1;2;3;5;7;8;9;4;4:2;4:3;4:4;4:5;38;5;1;48;2;1;2;3;58;5;200m"
    );
    check_one(&b, |cmd| {
        let Command::Rendition(r) = cmd else {
            panic!("想定外の命令: {cmd:?}")
        };
        assert_eq!(r.attributes().into_iter().collect::<Vec<_>>(), attrs);
    });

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
    let b = bytes(|o| rendition::write_rendition(o, rest));
    assert_eq!(
        b,
        b"\x1b[6;22;221;222;23;24;25;27;28;29;4:0;4:9;58;2;9;8;7;39;49;59m"
    );
    check_one(&b, |cmd| {
        let Command::Rendition(r) = cmd else {
            panic!("想定外の命令: {cmd:?}")
        };
        assert_eq!(r.attributes().into_iter().collect::<Vec<_>>(), rest);
    });
}

/// スクロール領域、タブ、消去の出力を確認し、カーソルの形と点滅を読み戻す。
#[test]
fn screen_controls() {
    assert_eq!(
        bytes(|o| scroll::write_scroll_region(o, 2, 5)),
        b"\x1b[2;5r"
    );
    assert_eq!(bytes(tab::write_clear_all_tabs), b"\x1b[3g");
    assert_eq!(bytes(tab::write_tab_set), b"\x1bH");
    assert_eq!(bytes(|o| erase::write_erase_characters(o, 3)), b"\x1b[3X");
    for (shape, blinking, want) in [
        (Shape::Block, true, b"\x1b[1 q"),
        (Shape::Block, false, b"\x1b[2 q"),
        (Shape::Underline, true, b"\x1b[3 q"),
        (Shape::Underline, false, b"\x1b[4 q"),
        (Shape::Bar, true, b"\x1b[5 q"),
        (Shape::Bar, false, b"\x1b[6 q"),
    ] {
        let appearance = Appearance { shape, blinking };
        let b = bytes(|o| cursor::write_cursor_style(o, appearance));
        assert_eq!(b, want);
        check_one(&b, |cmd| {
            let Command::Cursor(cursor::Command::Style(style)) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
            assert_eq!(style.appearance, Some(appearance));
        });
    }
}

/// キーボードのフラグがスタックへの追加として読み戻せる。
#[test]
fn keyboard_push() {
    let b = bytes(|o| keyboard::write_keyboard_push(o, 13));
    assert_eq!(b, b"\x1b[>13u");
    check_one(&b, |cmd| {
        let Command::Keyboard(k) = cmd else {
            panic!("想定外の命令: {cmd:?}")
        };
        assert_eq!(k.function, keyboard::Function::Push { flags: 13 });
    });
}

/// パレットと前景・背景・カーソルの色を読み戻し、変更先と RGB 値を確認する。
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
        let b = bytes(|o| colour::write_colour(o, target, [0x12, 0x34, 0xab]));
        assert_eq!(b, want, "{target:?}");
        let request = Request::Set {
            target: read,
            colour: [0x12, 0x34, 0xab],
        };
        check_one(&b, |cmd| {
            let Command::Colour(c) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
            assert_eq!(c.requests().collect::<Vec<_>>(), [request]);
        });
    }
}

/// OSC 133 の終端が BEL であり、コマンドの開始・実行・終了を区別できる。
#[test]
fn prompt_marks() {
    for (mark, want) in [
        (PromptMark::CommandStart, b"\x1b]133;B\x07"),
        (PromptMark::CommandExecuted, b"\x1b]133;C\x07"),
        (PromptMark::CommandFinished, b"\x1b]133;D\x07"),
    ] {
        let b = bytes(|o| prompt::write_prompt_mark(o, mark));
        assert_eq!(b, want);
        check_one(&b, |cmd| {
            let Command::Prompt(p) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
            assert_eq!(p.mark, Some(mark));
        });
    }
}

/// 文字サイズの整数倍率と分数倍率を読み戻し、位置合わせと本文が保たれる。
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
    let b = bytes(|o| text_sizing::write_sized_text(o, &whole));
    assert_eq!(b, b"\x1b]66;s=2:w=1;ab\x1b\\");
    check_one(&b, |cmd| {
        let Command::TextSizing(t) = cmd else {
            panic!("想定外の命令: {cmd:?}")
        };
        assert_eq!(t.sized_text(), Some(whole));
    });

    let fraction = SizedText {
        scale: 1,
        width: 1,
        numerator: 1,
        denominator: 3,
        vertical: VerticalAlignment::Bottom,
        horizontal: HorizontalAlignment::Centre,
        text: "x",
    };
    let b = bytes(|o| text_sizing::write_sized_text(o, &fraction));
    assert_eq!(b, b"\x1b]66;s=1:w=1:n=1:d=3:v=1:h=2;x\x1b\\");
    check_one(&b, |cmd| {
        let Command::TextSizing(t) = cmd else {
            panic!("想定外の命令: {cmd:?}")
        };
        assert_eq!(t.sized_text(), Some(fraction));
    });
}

/// 画像が一つの APC に収まる場合の制御情報とデータを確認する。空の画像は出力しない。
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
    check_one(&b, |cmd| {
        let Command::Graphics(g) = cmd else {
            panic!("想定外の命令: {cmd:?}")
        };
        assert_eq!(g.control(), b"a=t,i=7,f=24,I=3,o=z,s=2,v=1,q=2");
        assert_eq!(g.payload(), Some(b"AQIDBAUG".as_slice()));
    });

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

/// 画像の分割境界をまたいで読み戻し、最初の APC だけに画像情報が付き、最後に継続指定が解除されることを確認する。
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
    assert_eq!(b, want.as_bytes());
    let mut chunks = Vec::new();
    Decoder::new().advance(
        &mut Check(|cmd: Command<'_>| {
            let Command::Graphics(g) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
            chunks.push((g.control().to_vec(), g.payload().unwrap().len()));
        }),
        &b,
    );
    assert_eq!(
        chunks,
        [
            (b"a=t,i=1,f=32,q=2,m=1".to_vec(), 4096),
            (b"m=1".to_vec(), 4096),
            (b"m=0".to_vec(), 4),
        ]
    );
}

/// 画像の切り出し範囲や負の重なり順を確認し、通常配置と仮配置の出力を区別する。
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
    check_one(&b, |cmd| {
        let Command::Graphics(g) = cmd else {
            panic!("想定外の命令: {cmd:?}")
        };
        assert_eq!(
            g.control(),
            b"a=p,i=7,p=1,x=3,y=4,w=10,h=12,X=2,Y=3,c=2,r=2,z=-1,C=1,q=2"
        );
        assert_eq!(g.payload(), None);
    });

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
