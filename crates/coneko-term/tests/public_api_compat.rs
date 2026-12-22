//! 外から使う側が受け取る結果が、crate を分ける前（v0.2.5）と変わらないことの回帰テスト（Issue #185）。
//!
//! 公開の API だけを使う。同じファイルを v0.2.5 の作業コピーに置いても、そのまま通る
//! （期待値は v0.2.5 で動かして確かめた）。ここにある期待値が変わったら、利用者の見える結果が
//! 変わったということなので、意図した変更かを確かめてから直す。
//!
//! 見るもの: 今の公開のパス、入力の分割、未知のシーケンス、画面・カーソル・履歴、イベント、返信、復元。
//!
//! 名前のパスの検査と、振る舞いの検査を分けている。パスは、公開 API の整理（Issue #275・#332）で廃止したもの
//! （`coneko_term::parser`・`coneko_term::terminal`・`coneko_term::selection` など）を外し、0.4 の公開のパス
//! （`lib.rs` の `pub mod` と `pub use`）に改めた。振る舞いの期待値は v0.2.5 のまま変えていない。

// 今の公開のパスで名前が引けること（消えたり動いたりするとコンパイルで落ちる）。公開するモジュールごとに 1 つ以上。
use coneko_term::clipboard::ClipboardItem;
use coneko_term::color::Colors;
use coneko_term::dnd::DndEvent;
use coneko_term::file_transfer::FileTransferEvent;
use coneko_term::graphics::Image;
use coneko_term::keyboard::KeyEvent;
use coneko_term::mouse::{
    encode, MouseAction, MouseButton, MouseEncoding, MouseEvent, MouseProtocol,
};
use coneko_term::notification::Notification;
use coneko_term::screen::selection::{line_range, text as selected_text, total_rows, word_at, Pos};
use coneko_term::screen::urls::FoundUrl;
use coneko_term::screen::{Attrs, Cell, Cursor, Line, Screen};
use coneko_term::shell::ProgramStatus;
use coneko_term::{version, Event, Modes, Terminal, UnhandledReply};

/// 型の名前が引けることだけを確かめる（使わない名前の警告を避ける）。
#[allow(dead_code)]
struct Paths(
    Option<Image>,
    Option<Pos>,
    Option<Modes>,
    Option<Cell>,
    Option<Line>,
    Option<Attrs>,
    Option<FoundUrl>,
    Option<KeyEvent<'static>>,
    Option<ClipboardItem>,
    Option<DndEvent>,
    Option<FileTransferEvent>,
    Option<Notification>,
    Option<Colors>,
    Option<ProgramStatus>,
    Option<UnhandledReply>,
);

fn row_text(t: &Terminal, y: usize) -> String {
    t.screen()
        .row(y)
        .cells()
        .iter()
        .map(|c| c.text())
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// 入力の分け方に依らず比べる、端末の見える結果。
fn observe(t: &mut Terminal) -> String {
    let screen = t.screen();
    let mut out = String::new();
    for y in 0..screen.rows() {
        out += &format!("{y}: {:?}\n", screen.row(y).cells());
    }
    for i in 0..screen.scrollback_len() {
        out += &format!("sb{i}: {:?}\n", screen.scrollback_row(i).cells());
    }
    out += &format!("{:?}\n", screen.cursor());
    out += &format!("{:?}\n", t.modes());
    out += &format!("{:?}\n", String::from_utf8_lossy(&t.serialize(usize::MAX)));
    out += &format!("{:?}\n", t.take_output());
    out += &format!("{:?}\n", t.take_events());
    out
}

fn written(rows: usize, cols: usize, input: &[u8]) -> Terminal {
    let mut t = Terminal::new(rows, cols);
    t.write(input);
    t
}

/// 区切りをまたぐシーケンス（CSI・OSC・DCS・APC・UTF-8・ST の ESC \）を一通り含む入力。
const MIXED: &str =
    "hello\x1b[1;31mred\x1b[0m\r\n日本語e\u{301}\x1b]0;題名\x07\x1b]2;two\x1b\\\x07\
\x1b[6n\x1b[c\x1b[?2004$p\x1bP1$rm\x1b\\\x1b_Ga=q\x1b\\\x1bXjunk\x1b\\\
\x1b(0lqk\x1b(B\x1b[2;3H\x1b7\x1b[5;5H\x1b8\x1b]52;c;aGk=\x07\x1b[?1049hALT\x1b[?1049l\
\x1b[2J\x1b[Hafter\n\n\n\n\n\n\n\nscroll\x1b]7501;?\x07\x1b]66;s=2;ab\x07";

#[test]
fn version_is_the_cargo_version() {
    assert_eq!(version(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn split_input_gives_the_same_result_as_one_write() {
    let bytes = MIXED.as_bytes();
    let mut whole = written(5, 20, bytes);
    let expected = observe(&mut whole);

    // 1 バイトずつ。
    let mut one = Terminal::new(5, 20);
    for b in bytes {
        one.write(std::slice::from_ref(b));
    }
    assert_eq!(observe(&mut one), expected, "1 byte at a time");

    // いろいろな長さで区切る（全部の区切り位置をまたぐように、長さをずらす）。
    for size in [2, 3, 5, 7, 11, 13] {
        let mut t = Terminal::new(5, 20);
        for chunk in bytes.chunks(size) {
            t.write(chunk);
        }
        assert_eq!(observe(&mut t), expected, "chunks of {size}");
    }

    // 予算つきの書き込みでも、全部書けば同じ結果になる。
    let mut budgeted = Terminal::new(5, 20);
    let mut rest = bytes;
    while !rest.is_empty() || budgeted.write_pending() {
        let end = rest.len().min(7);
        let n = budgeted.write_budgeted(&rest[..end], 40);
        rest = &rest[n..];
    }
    assert_eq!(observe(&mut budgeted), expected, "budgeted");
}

#[test]
fn unknown_sequences_are_ignored_and_the_text_around_them_stays() {
    let plain = written(3, 20, b"ab\r\ncd");
    let mut with_unknown = Terminal::new(3, 20);
    // 知らない CSI・OSC・DCS・APC・PM・SOS・ESC を、字の間に挟む。
    with_unknown.write(
        b"a\x1b[9999;1;2zb\x1b]31337;whatever\x07\r\n\x1bP9;9xyz\x1b\\c\x1b_unknown\x1b\\\x1b^pm\x1b\\\x1bXsos\x1b\\\x1b%Zd",
    );
    assert_eq!(row_text(&with_unknown, 0), "ab");
    assert_eq!(row_text(&with_unknown, 1), "cd");
    assert_eq!(
        with_unknown.screen().cursor(),
        plain.screen().cursor(),
        "unknown sequences must not move the cursor"
    );
    assert!(with_unknown.take_output().is_empty(), "no reply");
    assert!(with_unknown.take_events().is_empty(), "no event");

    // 途中で打ち切られたシーケンスの後の字は、普通に書かれる（CAN・SUB・ESC で中断）。
    let mut t = Terminal::new(3, 20);
    t.write(b"\x1b[12\x18x\x1b[3\x1ay\x1b]0;t\x1b\x1b[Hz");
    // 中断のあとの x と y は書かれ、ESC [ H でカーソルが戻って z が x を上書きする
    assert_eq!(row_text(&t, 0), "zy");
}

#[test]
fn screen_cursor_and_scrollback() {
    let mut t = Terminal::new(3, 5);
    t.write(b"1\r\n2\r\n3\r\n4\r\n5");
    // 3 行の画面に 5 行書いたので、先頭の 2 行が履歴に入る。
    assert_eq!(t.screen().scrollback_len(), 2);
    assert_eq!(t.screen().scrollback_row(0).cells()[0].text(), "1");
    assert_eq!(t.screen().scrollback_row(1).cells()[0].text(), "2");
    assert_eq!(
        [row_text(&t, 0), row_text(&t, 1), row_text(&t, 2)],
        ["3", "4", "5"]
    );
    let c: Cursor = t.screen().cursor();
    assert_eq!((c.x, c.y), (1, 2));
    assert!(c.visible);

    // 全角の字・折り返し・カーソルの位置指定。
    let mut t = Terminal::new(3, 4);
    t.write("日本語x\x1b[3;2Hy".as_bytes());
    assert_eq!(row_text(&t, 0), "日本");
    assert_eq!(t.screen().row(0).cells()[1].width, 0, "right half of wide");
    assert_eq!(t.screen().row(1).cells()[0].text(), "語");
    assert_eq!(row_text(&t, 2), "y");

    // 消去・スクロール領域・タブ。
    let mut t = Terminal::new(4, 10);
    t.write(b"abc\r\ndef\r\nghi\x1b[2;3r\x1b[2;1H\x1bM\x1b[1;1H\x1b[2K\tx\x1b[J");
    assert_eq!(row_text(&t, 0), "x");
    assert_eq!(t.screen().cursor().x, 9);
    assert_eq!(t.screen().scroll_region(), (1, 2));
    assert!(t.screen().tab_stops().contains(&8));
}

#[test]
fn selection_reads_the_screen() {
    let t = written(3, 20, b"one two\r\nthree");
    let screen = t.screen();
    assert_eq!(total_rows(screen), 3);
    let (start, end) = word_at(screen, 0, 5, " ");
    assert_eq!(selected_text(screen, start, end), "two");
    let (start, end) = line_range(screen, 1);
    assert_eq!(selected_text(screen, start, end), "three");
}

#[test]
fn events() {
    let mut t = Terminal::new(3, 20);
    t.write(b"\x07\x1b]0;both\x07\x1b]1;icon\x07\x1b]2;title\x1b\\");
    assert_eq!(
        t.take_events(),
        vec![
            Event::Bell,
            Event::IconName("both".into()),
            Event::Title("both".into()),
            Event::IconName("icon".into()),
            Event::Title("title".into()),
        ]
    );
    assert!(t.take_events().is_empty(), "taking drains the queue");

    // 呼ぶ側が登録した番号の OSC は、実行せずに転送される。
    t.register_osc(31337);
    t.write(b"\x1b]31337;hello\x07\x1b]31337\x07");
    assert_eq!(
        t.take_events(),
        vec![
            Event::Osc {
                ident: 31337,
                data: b"hello".to_vec()
            },
            Event::Osc {
                ident: 31337,
                data: Vec::new()
            },
        ]
    );
    t.unregister_osc(31337);
    t.write(b"\x1b]31337;hello\x07");
    assert!(t.take_events().is_empty());

    // クリップボードの書き込みはイベントになり、PTY への出力は無い。
    t.write(b"\x1b]52;c;aGk=\x07");
    assert!(matches!(
        t.take_events().as_slice(),
        [Event::ClipboardWrite(_)]
    ));
    assert!(t.take_output().is_empty());
}

#[test]
fn replies_to_queries() {
    let mut t = Terminal::new(10, 40);
    // DSR・CPR（カーソルの位置は 1 始まり）・DA1・DA2・DECRQM。
    t.write(b"\x1b[5n");
    assert_eq!(t.take_output(), b"\x1b[0n");
    t.write(b"\x1b[4;7H\x1b[6n");
    assert_eq!(t.take_output(), b"\x1b[4;7R");
    t.write(b"\x1b[?25$p");
    assert_eq!(t.take_output(), b"\x1b[?25;1$y");
    t.write(b"\x1b[?2004$p\x1b[?2004h\x1b[?2004$p");
    assert_eq!(t.take_output(), b"\x1b[?2004;2$y\x1b[?2004;1$y");
    // 問い合わせは、続けて書いた順に答える。
    t.write(b"\x1b[6n\x1b[5n");
    assert_eq!(t.take_output(), b"\x1b[4;7R\x1b[0n");
    // 取り出したあとは空。
    assert!(t.take_output().is_empty());
    // 呼ぶ側が積む出力は、その順で出る。
    t.queue_output(b"X");
    t.write(b"\x1b[5n");
    t.queue_output(b"Y");
    assert_eq!(t.take_output(), b"X\x1b[0nY");
}

#[test]
fn modes_and_mouse_reports() {
    let mut t = Terminal::new(5, 10);
    assert_eq!(t.modes().mouse_protocol, MouseProtocol::None);
    t.write(b"\x1b[?1002h\x1b[?1006h");
    assert_eq!(t.modes().mouse_protocol, MouseProtocol::Drag);
    assert_eq!(t.modes().mouse_encoding, MouseEncoding::Sgr);
    assert!(t.mouse_reporting());
    let e = MouseEvent::new(MouseButton::Left, MouseAction::Press, 2, 3);
    assert!(t.report_mouse(&e));
    assert_eq!(t.take_output(), b"\x1b[<0;3;4M");
    assert_eq!(
        encode(MouseProtocol::Drag, MouseEncoding::Sgr, &e).as_deref(),
        Some(&b"\x1b[<0;3;4M"[..])
    );
}

#[test]
fn restoring_from_serialize_gives_the_same_screen() {
    let mut t = Terminal::new(5, 20);
    t.write(MIXED.as_bytes());
    t.take_output();
    t.take_events();
    t.write(b"\x1b[?1049h\x1b[1;1H\x1b[1;4;38;2;1;2;3malt\x1b[0m\x1b[?25l\x1b[5 q\x1b[3;18r\x1b[?7l\x1b[?1h\x1b=");
    for max in [usize::MAX, 0, 3] {
        let bytes = t.serialize(max);
        let mut r = Terminal::new(5, 20);
        r.write(&bytes);
        assert!(r.take_output().is_empty(), "restore asks nothing");
        assert!(r.take_events().is_empty(), "restore raises no event");
        assert_eq!(r.screen().cursor(), t.screen().cursor(), "max {max}");
        assert_eq!(r.screen().is_alt_screen(), t.screen().is_alt_screen());
        assert_eq!(r.screen().scroll_region(), t.screen().scroll_region());
        assert_eq!(format!("{:?}", r.modes()), format!("{:?}", t.modes()));
        // 字だけでなく属性（色・太字など）と複数のセルにまたがる字も、セルの中身ごと比べる。
        for y in 0..5 {
            assert_eq!(
                format!("{:?}", r.screen().row(y).cells()),
                format!("{:?}", t.screen().row(y).cells()),
                "row {y} (max {max})"
            );
        }
        // 履歴は、書き出した行数（新しいほうから `max` 行）だけが同じ中身で戻る。
        let kept = t.screen().scrollback_len().min(max);
        assert_eq!(
            r.screen().scrollback_len(),
            kept,
            "scrollback rows (max {max})"
        );
        let skipped = t.screen().scrollback_len() - kept;
        for i in 0..kept {
            assert_eq!(
                format!("{:?}", r.screen().scrollback_row(i).cells()),
                format!("{:?}", t.screen().scrollback_row(skipped + i).cells()),
                "scrollback row {i} (max {max})"
            );
        }
        // もう一度書き出すと、同じバイト列になる。
        assert_eq!(r.serialize(max), bytes, "serialize is stable (max {max})");
    }
}

#[test]
fn screen_can_be_built_and_handed_to_a_terminal() {
    let mut screen = Screen::with_scrollback(3, 8, 10);
    screen.print_str("hi");
    let mut t = Terminal::with_screen(screen);
    t.write(b"!");
    assert_eq!(row_text(&t, 0), "hi!");
    t.resize(4, 6);
    assert_eq!((t.screen().rows(), t.screen().cols()), (4, 6));
    t.reset();
    assert_eq!(row_text(&t, 0), "");
}
