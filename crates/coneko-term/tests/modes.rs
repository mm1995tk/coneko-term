//! モードの切り替え（DECSET・DECRST・SM・RM・DECKPAM・DECKPNM）と、保存・復元（XTSAVE・XTRESTORE）のテスト。
//!
//! 端末にモードの命令を書き、[`Modes`] と画面のモード、モードで変わる動き（折り返し・挿入・代替画面・
//! 原点モードでの位置・フォーカスとマウスの報告）を見る。命令の読み分けとモードの番号の表は本体のモードのファイル
//! （`src/protocols/modes.rs`）の単体テストが確かめる。ここでは、番号の名前空間・印・中間バイト・
//! 複数の指定といった境目の入力を、端末がどのモードに当てるかを見る。

use coneko_term::{Modes, Terminal};

use coneko_term::mouse::{MouseAction, MouseButton, MouseEncoding, MouseEvent, MouseProtocol};

fn term(rows: usize, cols: usize) -> Terminal {
    Terminal::new(rows, cols)
}

fn w(t: &mut Terminal, s: &str) {
    t.write(s.as_bytes());
}

fn out(t: &mut Terminal) -> String {
    String::from_utf8(t.take_output()).unwrap()
}

fn text(t: &Terminal, y: usize) -> String {
    t.screen()
        .row(y)
        .cells()
        .iter()
        .map(|c| if c.is_empty() { " ".into() } else { c.text() })
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn pos(t: &Terminal) -> (usize, usize) {
    let c = t.screen().cursor();
    (c.x, c.y)
}

// ---- DECSET・DECRST ----

#[test]
fn decckm_and_decnkm() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?1h");
    assert!(t.modes().application_cursor_keys);
    w(&mut t, "\x1b[?1l");
    assert!(!t.modes().application_cursor_keys);
    w(&mut t, "\x1b[?66h");
    assert!(t.modes().application_keypad);
    w(&mut t, "\x1b[?66l");
    assert!(!t.modes().application_keypad);
    w(&mut t, "\x1b=");
    assert!(t.modes().application_keypad);
}

#[test]
fn several_modes_in_one_sequence() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?1;2004;1004h");
    assert!(t.modes().application_cursor_keys);
    assert!(t.modes().bracketed_paste);
    assert!(t.modes().send_focus);
    w(&mut t, "\x1b[?1;2004;1004l");
    assert_eq!(t.modes(), &Modes::default());
}

#[test]
fn origin_mode_positions_inside_scroll_region() {
    let mut t = term(10, 10);
    w(&mut t, "\x1b[3;6r");
    assert_eq!(pos(&t), (0, 0));
    w(&mut t, "\x1b[?6h");
    assert_eq!(pos(&t), (0, 2));
    w(&mut t, "\x1b[1;4H");
    assert_eq!(pos(&t), (3, 2));
    w(&mut t, "\x1b[99;1H");
    assert_eq!(pos(&t), (0, 5));
    w(&mut t, "\x1b[2d");
    assert_eq!(pos(&t), (0, 3));
    // DECSTBM でも範囲の左上へ。
    w(&mut t, "\x1b[5;8r");
    assert_eq!(pos(&t), (0, 4));
    w(&mut t, "\x1b[?6l");
    assert_eq!(pos(&t), (0, 0));
    w(&mut t, "\x1b[2;2H");
    assert_eq!(pos(&t), (1, 1));
}

#[test]
fn autowrap_mode() {
    let mut t = term(3, 4);
    w(&mut t, "\x1b[?7l");
    w(&mut t, "abcdef");
    assert_eq!(text(&t, 0), "abcf");
    assert_eq!(text(&t, 1), "");
    w(&mut t, "\x1b[?7h\r");
    w(&mut t, "abcdef");
    assert_eq!(text(&t, 1), "ef");
}

#[test]
fn cursor_blink_and_visibility() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?12h");
    assert!(t.screen().cursor().blinking);
    w(&mut t, "\x1b[?12l");
    assert!(!t.screen().cursor().blinking);
    w(&mut t, "\x1b[?25l");
    assert!(!t.screen().cursor().visible);
    w(&mut t, "\x1b[?25h");
    assert!(t.screen().cursor().visible);
}

#[test]
fn reverse_wraparound() {
    let mut t = term(3, 4);
    w(&mut t, "abcde\x08");
    // 45 が無いときは行頭で止まる。
    assert_eq!(pos(&t), (0, 1));
    w(&mut t, "\x08");
    assert_eq!(pos(&t), (0, 1));
    w(&mut t, "\x1b[?45h\x08");
    assert_eq!(pos(&t), (3, 0));
    // 折り返されていない行には戻らない。
    w(&mut t, "\r\n\r\n\x08");
    assert_eq!(pos(&t), (0, 2));
}

#[test]
fn reverse_wraparound_stops_at_region_top() {
    let mut t = term(5, 4);
    w(&mut t, "abcde\x1b[?45h\x1b[2;4r\x1b[2;1H\x08");
    assert_eq!(pos(&t), (0, 1));
}

#[test]
fn alt_screen_47_and_1047() {
    for n in [47, 1047] {
        let mut t = term(3, 10);
        w(&mut t, "main");
        w(&mut t, &format!("\x1b[?{n}h"));
        assert!(t.screen().is_alt_screen());
        assert_eq!(text(&t, 0), "");
        assert_eq!(pos(&t), (4, 0), "the cursor is carried over");
        w(&mut t, "alt");
        w(&mut t, &format!("\x1b[?{n}l"));
        assert!(!t.screen().is_alt_screen());
        assert_eq!(text(&t, 0), "main");
        assert_eq!(pos(&t), (7, 0));
    }
}

#[test]
fn save_restore_cursor_1048() {
    let mut t = term(5, 10);
    w(&mut t, "\x1b[3;4H\x1b[?1048h\x1b[1;1H");
    assert_eq!(pos(&t), (0, 0));
    w(&mut t, "\x1b[?1048l");
    assert_eq!(pos(&t), (3, 2));
}

#[test]
fn alt_screen_1049_saves_and_restores_cursor() {
    let mut t = term(5, 10);
    w(&mut t, "hello\x1b[3;4H");
    w(&mut t, "\x1b[?1049h");
    assert!(t.screen().is_alt_screen());
    assert_eq!(text(&t, 0), "");
    w(&mut t, "\x1b[1;1Hvim");
    assert_eq!(text(&t, 0), "vim");
    w(&mut t, "\x1b[?1049l");
    assert!(!t.screen().is_alt_screen());
    assert_eq!(text(&t, 0), "hello");
    assert_eq!(pos(&t), (3, 2));
    // 代替画面に入り直すと空から始まる。
    w(&mut t, "\x1b[?1049h");
    assert_eq!(text(&t, 0), "");
}

#[test]
fn alt_screen_1049_twice_keeps_first_save() {
    let mut t = term(5, 10);
    w(
        &mut t,
        "\x1b[2;2H\x1b[?1049h\x1b[4;4H\x1b[?1049h\x1b[?1049l",
    );
    assert_eq!(pos(&t), (1, 1));
}

#[test]
fn origin_mode_restore_cursor_stays_in_region() {
    let mut t = term(10, 10);
    w(&mut t, "\x1b7\x1b[3;6r\x1b[?6h\x1b8");
    assert_eq!(pos(&t), (0, 2));
    w(&mut t, "\x1b[6n");
    assert_eq!(out(&mut t), "\x1b[1;1R");
}

#[test]
fn mouse_protocols() {
    let mut t = term(3, 10);
    for (n, p) in [
        (9, MouseProtocol::X10),
        (1000, MouseProtocol::Vt200),
        (1002, MouseProtocol::Drag),
        (1003, MouseProtocol::Any),
    ] {
        w(&mut t, &format!("\x1b[?{n}h"));
        assert_eq!(t.modes().mouse_protocol, p);
        w(&mut t, &format!("\x1b[?{n}l"));
        assert_eq!(t.modes().mouse_protocol, MouseProtocol::None);
    }
    // あとから設定したものに替わる。
    w(&mut t, "\x1b[?1000h\x1b[?1003h");
    assert_eq!(t.modes().mouse_protocol, MouseProtocol::Any);
    assert!(out(&mut t).is_empty(), "no bytes are sent for mouse modes");
}

#[test]
fn mouse_encodings() {
    let mut t = term(3, 10);
    for (n, e) in [
        (1005, MouseEncoding::Utf8),
        (1006, MouseEncoding::Sgr),
        (1015, MouseEncoding::Urxvt),
        (1016, MouseEncoding::SgrPixels),
    ] {
        w(&mut t, &format!("\x1b[?{n}h"));
        assert_eq!(t.modes().mouse_encoding, e);
        w(&mut t, &format!("\x1b[?{n}l"));
        assert_eq!(t.modes().mouse_encoding, MouseEncoding::Default);
    }
}

/// マウスの報告は、報告のモード（1003）と形（1006）に従って出口に入る。同じ位置の動きは続けて報告しない。
/// 報告のモードを切ると、何も出さない。
#[test]
fn terminal_reports_through_the_output_and_skips_repeated_motion() {
    use MouseAction::{Move, Press, Release};
    use MouseButton::{Left, NoButton};
    let ev = MouseEvent::new;
    let mut t = term(5, 20);
    assert!(!t.mouse_reporting());
    assert!(!t.report_mouse(&ev(Left, Press, 0, 0)));
    assert!(t.take_output().is_empty());
    w(&mut t, "\x1b[?1003h\x1b[?1006h");
    assert!(t.mouse_reporting());
    assert!(t.report_mouse(&ev(Left, Press, 2, 3)));
    assert_eq!(t.take_output(), b"\x1b[<0;3;4M");
    assert!(t.report_mouse(&ev(NoButton, Move, 5, 5)));
    assert!(!t.report_mouse(&ev(NoButton, Move, 5, 5)));
    assert!(t.report_mouse(&ev(NoButton, Move, 6, 5)));
    assert_eq!(t.take_output(), b"\x1b[<35;6;6M\x1b[<35;7;6M");
    // 動き以外が挟まれば、同じ位置でももう一度報告する
    assert!(t.report_mouse(&ev(Left, Release, 6, 5)));
    assert!(t.report_mouse(&ev(NoButton, Move, 6, 5)));
    t.take_output();
    // 報告をやめると何も出ない
    w(&mut t, "\x1b[?1003l");
    assert!(!t.mouse_reporting());
    assert!(!t.report_mouse(&ev(Left, Press, 0, 0)));
    assert!(t.take_output().is_empty());
}

#[test]
fn focus_reporting() {
    let mut t = term(3, 10);
    t.set_focus(true);
    assert!(out(&mut t).is_empty());
    w(&mut t, "\x1b[?1004h");
    t.set_focus(true);
    t.set_focus(false);
    assert_eq!(out(&mut t), "\x1b[I\x1b[O");
}

#[test]
fn bracketed_paste_and_synchronized_output() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?2004h\x1b[?2026h");
    assert!(t.modes().bracketed_paste);
    assert!(t.modes().synchronized_output);
    w(&mut t, "\x1b[?2004l\x1b[?2026l");
    assert!(!t.modes().bracketed_paste);
    assert!(!t.modes().synchronized_output);
}

#[test]
fn unknown_modes_are_ignored() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?9999h\x1b[9999h\x1b[?1h");
    assert!(t.modes().application_cursor_keys);
}

#[test]
fn several_modes_in_one_and_sub_params() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?25l\x1b[?1;25;9999;4294967295h");
    assert!(t.modes().application_cursor_keys);
    assert!(t.screen().cursor_visible);
    // `:` で区切った値も、`;` で区切った値と同じに読む
    w(&mut t, "\x1b[?25:1l");
    assert!(!t.screen().cursor_visible);
    assert!(!t.modes().application_cursor_keys);
    w(&mut t, "\x1b[4;20h");
    assert!(t.screen().insert_mode);
    assert!(t.modes().linefeed_newline);
    w(&mut t, "\x1b[4;20l\x1b[h\x1b[?h");
    assert!(!t.screen().insert_mode);
    assert!(!t.modes().linefeed_newline);
}

#[test]
fn mode_namespaces_markers_and_intermediates() {
    let mut t = term(3, 10);
    // ANSI の 25・1 は知らないモード。DEC の 4・20 も知らないモード
    w(&mut t, "\x1b[25l\x1b[1h\x1b[?4h\x1b[?20h");
    assert!(t.screen().cursor_visible);
    assert!(!t.modes().application_cursor_keys);
    assert!(!t.screen().insert_mode);
    assert!(!t.modes().linefeed_newline);
    // 印が違うもの・中間バイトの付いたものは何もしない
    w(
        &mut t,
        "\x1b[>25l\x1b[=25l\x1b[<25l\x1b[?25!l\x1b[?25$l\x1b[?1!$h",
    );
    assert!(t.screen().cursor_visible);
    assert!(!t.modes().application_cursor_keys);
}

#[test]
fn keypad_by_escape() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b=");
    assert!(t.modes().application_keypad);
    w(&mut t, "\x1b>");
    assert!(!t.modes().application_keypad);
    w(&mut t, "\x1b[?66h\x1b>");
    assert!(!t.modes().application_keypad);
    // 中間バイトの付いたものは別の命令
    w(&mut t, "\x1b (=");
    assert!(!t.modes().application_keypad);
}

// ---- SM・RM ----

#[test]
fn insert_mode_pushes_cells_right() {
    let mut t = term(3, 8);
    w(&mut t, "abcd\r\x1b[4hXY");
    assert_eq!(text(&t, 0), "XYabcd");
    w(&mut t, "\x1b[4l\rZ");
    assert_eq!(text(&t, 0), "ZYabcd");
}

#[test]
fn insert_mode_at_line_end_does_not_lose_chars() {
    let mut t = term(3, 4);
    w(&mut t, "\x1b[4habcdef");
    assert_eq!(text(&t, 0), "abcd");
    assert_eq!(text(&t, 1), "ef");
    // 折り返した先に字があれば、そこで押し出す
    w(&mut t, "\x1b[1;4Hgh");
    assert_eq!(text(&t, 0), "abcg");
    assert_eq!(text(&t, 1), "hef");
}

/// 前の字に付く字（結合文字・ZWJ でつなぐ字・異体字選択子）は、新しいセルを使った分だけ押し出す。
#[test]
fn insert_mode_pushes_only_for_new_cells() {
    for (typed, x) in [
        ("e\u{301}", 1),
        ("\u{1F468}\u{200D}\u{1F469}", 2),
        ("\u{2764}\u{FE0F}", 2),
        ("\u{2764}\u{FE0F}\u{200D}\u{1F525}", 2),
    ] {
        let mut t = term(2, 8);
        w(&mut t, &format!("abc\r\x1b[4h{typed}"));
        assert_eq!(text(&t, 0), format!("{typed}abc"));
        assert_eq!(pos(&t), (x, 0), "{typed:?}");
    }
    // 広がる字が右端まで押し出すとき、全角の字の片方だけを残さない
    let mut t = term(2, 5);
    w(&mut t, "ab\u{3042}\r\x1b[4h\u{2764}");
    assert_eq!(text(&t, 0), "\u{2764}ab\u{3042}");
    w(&mut t, "\u{FE0F}");
    assert_eq!(text(&t, 0), "\u{2764}\u{FE0F}ab");
}

#[test]
fn lnm_makes_lf_return_carriage() {
    let mut t = term(3, 10);
    w(&mut t, "ab\n");
    assert_eq!(pos(&t), (2, 1));
    w(&mut t, "\x1b[20h\n");
    assert_eq!(pos(&t), (0, 2));
    w(&mut t, "x\x0b");
    assert_eq!(pos(&t), (0, 2));
    w(&mut t, "\x1b[20l");
    assert!(!t.modes().linefeed_newline);
}

#[test]
fn ris_resets_modes() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?1h\x1b[?2004h\x1b[?1000h\x1b[4h\x1b[20h\x1bc");
    assert_eq!(t.modes(), &Modes::default());
    assert!(!t.screen().insert_mode);
}

// ---- XTSAVE・XTRESTORE ----

#[test]
fn save_and_restore_all_modes() {
    let mut t = term(3, 10);
    w(
        &mut t,
        "\x1b[?1h\x1b[?2004h\x1b[?1004h\x1b[?25l\x1b[?1003h\x1b[?1006h",
    );
    w(&mut t, "\x1b[?s");
    w(
        &mut t,
        "\x1b[?1l\x1b[?2004l\x1b[?1004l\x1b[?25h\x1b[?1003l\x1b[?1006l\x1b[?7l\x1b[?1000h",
    );
    w(&mut t, "\x1b[?r");
    let m = t.modes();
    assert!(m.application_cursor_keys);
    assert!(m.bracketed_paste);
    assert!(m.send_focus);
    assert!(!t.screen().cursor_visible);
    // マウスの種類は 1003 に戻り、1000 は残らない
    assert_eq!(m.mouse_protocol, MouseProtocol::Any);
    assert_eq!(m.mouse_encoding, MouseEncoding::Sgr);
    // 保存したときは設定中だった自動折り返しも戻る
    assert!(t.screen().wraparound);
}

#[test]
fn restore_without_save_changes_nothing() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?1h\x1b[?r");
    assert!(t.modes().application_cursor_keys);
}

#[test]
fn modes_with_side_effects_are_not_saved_without_a_list() {
    let mut t = term(5, 10);
    w(&mut t, "\x1b[?s");
    // DECOM と代替画面は、保存の対象ではない
    w(&mut t, "\x1b[?6h\x1b[?1049h");
    w(&mut t, "\x1b[3;3H\x1b[?r");
    assert!(t.modes().origin);
    assert!(t.screen().is_alt_screen());
    assert_eq!((t.screen().cursor().x, t.screen().cursor().y), (2, 2));
}

#[test]
fn xtsave_with_a_list_saves_only_those() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?2004h\x1b[?1004h\x1b[?2004;1004s");
    w(&mut t, "\x1b[?2004l\x1b[?1004l");
    w(&mut t, "\x1b[?2004r");
    assert!(t.modes().bracketed_paste);
    assert!(!t.modes().send_focus);
    w(&mut t, "\x1b[?1004r");
    assert!(t.modes().send_focus);
}

#[test]
fn saving_again_replaces_the_saved_value() {
    let mut t = term(3, 10);
    w(
        &mut t,
        "\x1b[?2004h\x1b[?s\x1b[?2004l\x1b[?s\x1b[?2004h\x1b[?r",
    );
    assert!(!t.modes().bracketed_paste);
}

#[test]
fn ris_forgets_saved_modes() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?2004h\x1b[?s\x1bc\x1b[?r");
    assert!(!t.modes().bracketed_paste);
}

#[test]
fn xtsave_without_numbers_and_restore_order() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?1003h\x1b[?1006h\x1b[?s");
    w(&mut t, "\x1b[?1000h\x1b[?1006l");
    assert_eq!(t.modes().mouse_protocol, MouseProtocol::Vt200);
    // 解除（1000）を先、設定（1003）を後に当てる
    w(&mut t, "\x1b[?r");
    assert_eq!(t.modes().mouse_protocol, MouseProtocol::Any);
    assert_eq!(t.modes().mouse_encoding, MouseEncoding::Sgr);
}

#[test]
fn xtsave_skips_screen_modes_and_unknown_numbers() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?1049;1048;47;1047;9999;7;12s");
    w(&mut t, "\x1b[?1049h\x1b[?7l\x1b[?12h");
    w(&mut t, "\x1b[?1049;9999;7;12r");
    assert!(t.screen().is_alt_screen());
    assert!(t.screen().wraparound);
    assert!(!t.screen().cursor_blinking);
    // 保存していないモードは戻さない
    w(&mut t, "\x1b[?25l\x1b[?25r");
    assert!(!t.screen().cursor_visible);
}

#[test]
fn xtsave_with_other_markers_does_nothing() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?7s\x1b[?7l\x1b[>7r\x1b[7$r");
    assert!(!t.screen().wraparound);
    w(&mut t, "\x1b[?7r");
    assert!(t.screen().wraparound);
}
