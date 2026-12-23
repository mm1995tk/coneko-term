//! 文字装飾（SGR）の検査。ペンの属性と、書いたセルの属性を見る。基本の属性・下線・色の読み方と、その境目の
//! 入力（省略・0・大きい値・1 つの命令に複数の色・コロン区切り・未対応の値・kitty の 221・222・印や中間バイト）。

use super::*;
use coneko_term::screen::{AttrFlags, Color, UnderlineStyle};

// ---- 属性 ----

/// 基本の属性（太字・薄字・斜体・点滅・反転・不可視・取り消し線）を付けて外せ、0 と省略はすべてを既定に戻す。
#[test]
fn sgr_basic_attrs_set_and_clear() {
    let mut t = term(2, 10);
    let on = [
        (1, AttrFlags::BOLD),
        (2, AttrFlags::DIM),
        (3, AttrFlags::ITALIC),
        (5, AttrFlags::BLINK),
        (7, AttrFlags::INVERSE),
        (8, AttrFlags::INVISIBLE),
        (9, AttrFlags::STRIKETHROUGH),
    ];
    for (n, flag) in on {
        w(&mut t, &format!("\x1b[{n}m"));
        assert!(pen(&t).flags.contains(flag), "sgr {n}");
    }
    for off in [22, 23, 25, 27, 28, 29] {
        w(&mut t, &format!("\x1b[{off}m"));
    }
    assert_eq!(pen(&t).flags, AttrFlags::default());
    w(&mut t, "\x1b[1;3;4;31;42m\x1b[0m");
    assert_eq!(pen(&t), Attrs::default());
    w(&mut t, "\x1b[1m\x1b[m");
    assert_eq!(pen(&t), Attrs::default());
}

#[test]
fn sgr_empty_params_reset() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[1;31m\x1b[;m");
    assert_eq!(pen(&t), Attrs::default());
    w(&mut t, "\x1b[1;31m\x1b[0;m");
    assert_eq!(pen(&t), Attrs::default());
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
fn sgr_221_mixes_with_other_params() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[1;2;31;222;3mA");
    let c = &t.screen().row(0).cells()[0].attrs;
    assert!(c.flags.contains(AttrFlags::BOLD));
    assert!(!c.flags.contains(AttrFlags::DIM));
    assert!(c.flags.contains(AttrFlags::ITALIC));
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

// ---- 下線 ----

/// 下線の種類（4・21・24 と、`4:x` のサブパラメーター）を読み、続く属性も読む。
#[test]
fn sgr_underline_styles() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[4m");
    assert_eq!(pen(&t).underline.style, UnderlineStyle::Single);
    w(&mut t, "\x1b[21m");
    assert_eq!(pen(&t).underline.style, UnderlineStyle::Double);
    w(&mut t, "\x1b[24m");
    assert_eq!(pen(&t).underline.style, UnderlineStyle::None);
    let cases = [
        (0, UnderlineStyle::None),
        (1, UnderlineStyle::Single),
        (2, UnderlineStyle::Double),
        (3, UnderlineStyle::Curly),
        (4, UnderlineStyle::Dotted),
        (5, UnderlineStyle::Dashed),
    ];
    for (x, style) in cases {
        w(&mut t, &format!("\x1b[4:{x}m"));
        assert_eq!(pen(&t).underline.style, style, "4:{x}");
    }
    // 他の属性と続けても読める
    w(&mut t, "\x1b[4:3;1m");
    assert_eq!(pen(&t).underline.style, UnderlineStyle::Curly);
    assert!(pen(&t).flags.contains(AttrFlags::BOLD));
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

// ---- 色 ----

/// 16 色（30〜37・40〜47・90〜97・100〜107）と既定の色（39・49）。
#[test]
fn sgr_16_colors() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[31;44m");
    assert_eq!(pen(&t).fg, Color::Palette(1));
    assert_eq!(pen(&t).bg, Color::Palette(4));
    w(&mut t, "\x1b[91;104m");
    assert_eq!(pen(&t).fg, Color::Palette(9));
    assert_eq!(pen(&t).bg, Color::Palette(12));
    w(&mut t, "\x1b[97;107m");
    assert_eq!(pen(&t).fg, Color::Palette(15));
    assert_eq!(pen(&t).bg, Color::Palette(15));
    w(&mut t, "\x1b[39;49m");
    assert_eq!(pen(&t).fg, Color::Default);
    assert_eq!(pen(&t).bg, Color::Default);
}

/// `;` で区切った 256 色と RGB の色を読み、続くパラメーターも読む。
#[test]
fn sgr_256_and_rgb_semicolon_form() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[38;5;200;48;5;17m");
    assert_eq!(pen(&t).fg, Color::Palette(200));
    assert_eq!(pen(&t).bg, Color::Palette(17));
    w(&mut t, "\x1b[38;2;1;2;3;48;2;4;5;6m");
    assert_eq!(pen(&t).fg, Color::Rgb(1, 2, 3));
    assert_eq!(pen(&t).bg, Color::Rgb(4, 5, 6));
    // 続きのパラメーターも読める
    w(&mut t, "\x1b[38;5;1;1m");
    assert_eq!(pen(&t).fg, Color::Palette(1));
    assert!(pen(&t).flags.contains(AttrFlags::BOLD));
}

/// `:` で区切った 256 色と RGB の色を、色空間の欄の有無にかかわらず読む。
#[test]
fn sgr_256_and_rgb_colon_form() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[38:5:200m\x1b[48:5:17m");
    assert_eq!(pen(&t).fg, Color::Palette(200));
    assert_eq!(pen(&t).bg, Color::Palette(17));
    w(&mut t, "\x1b[38:2:1:2:3m\x1b[48:2:4:5:6m");
    assert_eq!(pen(&t).fg, Color::Rgb(1, 2, 3));
    assert_eq!(pen(&t).bg, Color::Rgb(4, 5, 6));
    // 色空間の欄が空
    w(&mut t, "\x1b[38:2::7:8:9m");
    assert_eq!(pen(&t).fg, Color::Rgb(7, 8, 9));
    // 色空間の欄に値
    w(&mut t, "\x1b[48:2:0:10:11:12m");
    assert_eq!(pen(&t).bg, Color::Rgb(10, 11, 12));
    // `:` 形式のあとの `;` の属性は別
    w(&mut t, "\x1b[38:5:3;1m");
    assert_eq!(pen(&t).fg, Color::Palette(3));
    assert!(pen(&t).flags.contains(AttrFlags::BOLD));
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

/// 範囲外の色番号、値の足りない色、未知の色の形式は無視し、今の色を変えない。
#[test]
fn sgr_bad_extended_colors_are_ignored() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[31m\x1b[38;5;300m");
    assert_eq!(pen(&t).fg, Color::Palette(1));
    w(&mut t, "\x1b[38;2;1;2m");
    assert_eq!(pen(&t).fg, Color::Palette(1));
    w(&mut t, "\x1b[38m\x1b[38;5m\x1b[38:7:1m");
    assert_eq!(pen(&t).fg, Color::Palette(1));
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

// ---- 書いたセル ----

/// ペンの属性は、その後に書いたセルにだけ付く。
#[test]
fn sgr_applies_to_written_cells() {
    let mut t = term(2, 10);
    w(&mut t, "a\x1b[1;31mb\x1b[0mc");
    let cells = t.screen().row(0).cells();
    assert_eq!(cells[0].attrs, Attrs::default());
    assert_eq!(cells[1].attrs.fg, Color::Palette(1));
    assert!(cells[1].attrs.flags.contains(AttrFlags::BOLD));
    assert_eq!(cells[2].attrs, Attrs::default());
}
