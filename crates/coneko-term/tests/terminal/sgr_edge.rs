//! SGR の境目の入力のテスト: 省略・0・大きい値・1 つの命令に複数の色・コロン区切り・未対応の値・
//! kitty の 221・222・印や中間バイトの違い。
//!
//! 基本の属性と色の読み方は結合テスト（`tests/terminal/sgr.rs`）が確かめる。ここでは、読み捨てる値と
//! 続く値の読み方の境目を、ペンとセルの属性で見る。

use coneko_term::screen::cell::{AttrFlags, Attrs, Color, UnderlineStyle};
use coneko_term::terminal::*;

fn term(rows: usize, cols: usize) -> Terminal {
    Terminal::new(rows, cols)
}

fn w(t: &mut Terminal, s: &str) {
    t.write(s.as_bytes());
}

fn pen(t: &Terminal) -> Attrs {
    t.screen().pen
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
