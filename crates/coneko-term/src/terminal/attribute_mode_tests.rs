//! SGR・DECCARA・DECRARA・DECSACE・モードの切り替えと保存・復元・追加のカーソル・unscroll の、
//! 境目の入力の動き（省略・0・大きい値・複数指定・コロン区切り・未対応の値・印や中間バイトの違い）。
//!
//! これらの命令の構文をコーデックに移す前に足し、移す前と後で同じ結果になることを確かめるために使う。

use super::*;
use crate::screen::cell::{AttrFlags, Attrs, Color, UnderlineStyle};
use crate::screen::{ExtraCursorColor, ExtraCursorShape};

fn term(rows: usize, cols: usize) -> Terminal {
    Terminal::new(rows, cols)
}

fn w(t: &mut Terminal, s: &str) {
    t.write(s.as_bytes());
}

fn out(t: &mut Terminal) -> String {
    String::from_utf8(t.take_output()).unwrap()
}

fn pen(t: &Terminal) -> Attrs {
    t.screen().pen
}

/// `(x, y)`（0 始まり）のセルの属性。
fn at(t: &Terminal, x: usize, y: usize) -> Attrs {
    t.screen().row(y).cells()[x].attrs
}

// ---- SGR ----

#[test]
fn sgr_empty_params_reset() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[1;31m\x1b[;m");
    assert_eq!(pen(&t), Attrs::default());
    w(&mut t, "\x1b[1;31m\x1b[0;m");
    assert_eq!(pen(&t), Attrs::default());
}

#[test]
fn sgr_unknown_colour_space_drops_one_param() {
    // `;` 形式で 2 つ目が 5・2 以外なら、その 1 つだけを読み捨てる
    let mut t = term(2, 10);
    w(&mut t, "\x1b[31m\x1b[38;9;1m");
    assert_eq!(pen(&t).fg, Color::Palette(1));
    assert!(pen(&t).flags.contains(AttrFlags::BOLD));
    assert!(!pen(&t).flags.contains(AttrFlags::STRIKETHROUGH));
}

#[test]
fn sgr_bad_colours_keep_the_rest() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[32m\x1b[38;2;300;0;0;3m");
    assert_eq!(pen(&t).fg, Color::Palette(2));
    assert!(pen(&t).flags.contains(AttrFlags::ITALIC));
    w(&mut t, "\x1b[48:5:256m\x1b[48:2:1:2m\x1b[48:9:1:2:3m");
    assert_eq!(pen(&t).bg, Color::Default);
    w(&mut t, "\x1b[38;5m");
    assert_eq!(pen(&t).fg, Color::Palette(2));
}

#[test]
fn sgr_several_colours_in_one() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[38;5;1;48;2;1;2;3;58:2::4:5:6;4m");
    assert_eq!(pen(&t).fg, Color::Palette(1));
    assert_eq!(pen(&t).bg, Color::Rgb(1, 2, 3));
    assert_eq!(pen(&t).underline.color, Color::Rgb(4, 5, 6));
    assert_eq!(pen(&t).underline.style, UnderlineStyle::Single);
    w(&mut t, "\x1b[58;5;9m");
    assert_eq!(pen(&t).underline.color, Color::Palette(9));
    w(&mut t, "\x1b[59m");
    assert_eq!(pen(&t).underline.color, Color::Default);
}

#[test]
fn sgr_underline_sub_values() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[4:9m");
    assert_eq!(pen(&t).underline.style, UnderlineStyle::Single);
    w(&mut t, "\x1b[4:0m");
    assert_eq!(pen(&t).underline.style, UnderlineStyle::None);
    w(&mut t, "\x1b[4:4294967295m");
    assert_eq!(pen(&t).underline.style, UnderlineStyle::Single);
}

#[test]
fn sgr_kitty_221_222_and_sub_params_on_plain_values() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[1;2m\x1b[221m");
    assert!(!pen(&t).flags.contains(AttrFlags::BOLD));
    assert!(pen(&t).flags.contains(AttrFlags::DIM));
    w(&mut t, "\x1b[1m\x1b[222m");
    assert!(pen(&t).flags.contains(AttrFlags::BOLD));
    assert!(!pen(&t).flags.contains(AttrFlags::DIM));
    // サブパラメーターの付いた番号は、先頭の値で読む
    w(&mut t, "\x1b[0m\x1b[3:5m");
    assert!(pen(&t).flags.contains(AttrFlags::ITALIC));
}

#[test]
fn sgr_unknown_values_are_ignored() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[1m\x1b[10;26;50;60;99;108;4294967295m");
    let mut want = Attrs::default();
    want.flags.insert(AttrFlags::BOLD);
    assert_eq!(pen(&t), want);
}

#[test]
fn sgr_with_marker_or_intermediate_does_nothing() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[1m\x1b[>4m\x1b[?0m\x1b[0$m\x1b[0 m\x1b[0!$m");
    assert!(pen(&t).flags.contains(AttrFlags::BOLD));
}

// ---- DECCARA・DECRARA・DECSACE ----

#[test]
fn deccara_with_only_the_area_resets_attributes() {
    let mut t = term(3, 5);
    w(&mut t, "\x1b[1;4;31mabc\x1b[m");
    w(&mut t, "\x1b[1;1;1;2$r");
    assert_eq!(at(&t, 0, 0), Attrs::default());
    assert_eq!(at(&t, 1, 0), Attrs::default());
    assert!(at(&t, 2, 0).flags.contains(AttrFlags::BOLD));
}

#[test]
fn deccara_zero_edges_mean_defaults() {
    let mut t = term(3, 4);
    w(&mut t, "\x1b[0;0;0;0;7$r");
    for y in 0..3 {
        for x in 0..4 {
            assert!(at(&t, x, y).flags.contains(AttrFlags::INVERSE), "{x},{y}");
        }
    }
}

#[test]
fn decrara_with_only_the_area_toggles_the_dec_four() {
    let mut t = term(2, 3);
    w(&mut t, "\x1b[1;1;1;1$t");
    let a = at(&t, 0, 0);
    assert!(a.flags.contains(AttrFlags::BOLD));
    assert!(a.flags.contains(AttrFlags::BLINK));
    assert!(a.flags.contains(AttrFlags::INVERSE));
    assert_eq!(a.underline.style, UnderlineStyle::Single);
    assert_eq!(at(&t, 1, 0), Attrs::default());
}

#[test]
fn decrara_does_not_drop_an_unknown_colour_space() {
    // DECRARA は `38;9` の 9 を読み捨てない（SGR とは違う）。9 も 1 も反転する
    let mut t = term(2, 3);
    w(&mut t, "\x1b[1;1;1;1;38;9;1$t");
    let a = at(&t, 0, 0);
    assert!(a.flags.contains(AttrFlags::STRIKETHROUGH));
    assert!(a.flags.contains(AttrFlags::BOLD));
    // `5;n`・`2;r;g;b` の続きは読み飛ばす
    w(&mut t, "\x1b[1;2;1;2;48;5;7;38;2;1;2;3;9$t");
    let b = at(&t, 1, 0);
    assert!(!b.flags.contains(AttrFlags::INVERSE));
    assert!(b.flags.contains(AttrFlags::STRIKETHROUGH));
    assert_eq!(b.bg, Color::Default);
}

#[test]
fn decrara_underline_styles() {
    let mut t = term(2, 3);
    w(
        &mut t,
        "\x1b[1;1;1;1;4:0$t\x1b[1;2;1;2;4:3$t\x1b[1;3;1;3;21$t",
    );
    assert_eq!(at(&t, 0, 0).underline.style, UnderlineStyle::Single);
    assert_eq!(at(&t, 1, 0).underline.style, UnderlineStyle::Curly);
    assert_eq!(at(&t, 2, 0).underline.style, UnderlineStyle::Double);
    // 下線があれば消す
    w(&mut t, "\x1b[1;1;1;3;4:2$t");
    for x in 0..3 {
        assert_eq!(at(&t, x, 0).underline.style, UnderlineStyle::None, "{x}");
    }
}

#[test]
fn decsace_unknown_value_keeps_the_extent() {
    let mut t = term(3, 3);
    w(&mut t, "\x1b[2*x\x1b[3*x\x1b[1;2;2;1;1$r");
    // 矩形のまま（左が右より大きい矩形は何もしない）
    for y in 0..3 {
        for x in 0..3 {
            assert!(!at(&t, x, y).flags.contains(AttrFlags::BOLD), "{x},{y}");
        }
    }
    w(&mut t, "\x1b[1*x\x1b[1;2;2;1;1$r");
    assert!(at(&t, 1, 0).flags.contains(AttrFlags::BOLD));
    assert!(at(&t, 0, 1).flags.contains(AttrFlags::BOLD));
}

#[test]
fn rect_with_marker_or_two_intermediates_does_nothing() {
    let mut t = term(2, 2);
    w(
        &mut t,
        "\x1b[?1;1;2;2;1$r\x1b[1;1;2;2;1!$r\x1b[>2*x\x1b[1;1;2;2;1$t\x1b[1;1;2;2;1$t",
    );
    for y in 0..2 {
        for x in 0..2 {
            assert_eq!(at(&t, x, y), Attrs::default(), "{x},{y}");
        }
    }
}

// ---- モード ----

#[test]
fn several_modes_in_one_and_sub_params() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[?25l\x1b[?1;25;9999;4294967295h");
    assert!(t.modes().application_cursor_keys);
    assert!(t.screen().cursor_visible);
    w(&mut t, "\x1b[?25:1l");
    assert!(!t.screen().cursor_visible);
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
    w(&mut t, "\x1b[?1049;1048;47;1047;9999;7;12:1s");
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

// ---- 追加のカーソル ----

#[test]
fn multi_cursor_edge_inputs() {
    let mut t = term(4, 6);
    // 知らない形・知らない座標の種類・足りない座標
    w(&mut t, "\x1b[>7;2:1:1 q\x1b[>1;9:1:1 q\x1b[>1;4:1:1:2 q");
    assert_eq!(t.screen().extra_cursors.len(), 0);
    // 組の余りは捨てる。0 の座標は画面の外
    w(&mut t, "\x1b[>1;2:1:1:2 q\x1b[>2;2:0:1 q");
    let got: Vec<_> = t.screen().extra_cursors.iter().collect();
    assert_eq!(got, vec![(0, 0, ExtraCursorShape::Block)]);
    // `4` だけの欄は画面全体
    w(&mut t, "\x1b[>3;4 q");
    assert_eq!(t.screen().extra_cursors.len(), 24);
    w(&mut t, "\x1b[>0;4 q");
    assert_eq!(t.screen().extra_cursors.len(), 0);
    // サブパラメーターの付いた最初の値は、先頭の値で読む
    w(&mut t, "\x1b[>29:5;2:2:2 q");
    let got: Vec<_> = t.screen().extra_cursors.iter().collect();
    assert_eq!(got, vec![(1, 1, ExtraCursorShape::Follow)]);
}

#[test]
fn multi_cursor_colours_and_queries() {
    let mut t = term(4, 6);
    w(&mut t, "\x1b[>30;2:1:2:3 q\x1b[>40;5:9 q");
    // 読めない色は捨てる
    w(
        &mut t,
        "\x1b[>30;9 q\x1b[>40;2:1:2 q\x1b[>40;5:256 q\x1b[>30 q",
    );
    assert_eq!(
        t.screen().extra_cursors.text_color,
        ExtraCursorColor::Rgb(1, 2, 3)
    );
    assert_eq!(
        t.screen().extra_cursors.cursor_color,
        ExtraCursorColor::Indexed(9)
    );
    w(&mut t, "\x1b[>101 q\x1b[>30;1 q\x1b[>40;0 q\x1b[>101 q");
    assert_eq!(
        out(&mut t),
        "\x1b[>101;30:2:1:2:3;40:5:9 q\x1b[>101;30:1;40:0 q"
    );
    w(
        &mut t,
        "\x1b[>2;2:3:4 q\x1b[>29;2:1:1 q\x1b[>100 q\x1b[>100:1 q",
    );
    assert_eq!(
        out(&mut t),
        "\x1b[>100;29:2:1:1;2:2:3:4 q\x1b[>100;29:2:1:1;2:2:3:4 q"
    );
    // 印が無いもの・中間バイトが 2 つのものは別の命令
    w(&mut t, "\x1b[>1;2:1:1!  q\x1b[>  q");
    assert_eq!(out(&mut t), "");
    assert_eq!(t.screen().extra_cursors.len(), 2);
}

// ---- unscroll ----

#[test]
fn unscroll_zero_and_extra_params() {
    let mut t = term(3, 5);
    w(&mut t, "a\r\nb\r\nc\r\nd\r\ne");
    let before: Vec<String> = (0..3).map(|y| row_text(&t, y)).collect();
    w(&mut t, "\x1b[1;2+T\x1b[0;0+T");
    let same: Vec<String> = (0..3).map(|y| row_text(&t, y)).collect();
    assert_eq!(before, same);
    w(&mut t, "\x1b[0+T");
    let after: Vec<String> = (0..3).map(|y| row_text(&t, y)).collect();
    assert_eq!(after[0].trim_end(), "b");
    w(&mut t, "\x1b[1:5+T");
    let after: Vec<String> = (0..3).map(|y| row_text(&t, y)).collect();
    assert_eq!(after[0].trim_end(), "a");
}

fn row_text(t: &Terminal, y: usize) -> String {
    t.screen()
        .row(y)
        .cells()
        .iter()
        .map(|c| if c.is_empty() { " ".into() } else { c.text() })
        .collect()
}
