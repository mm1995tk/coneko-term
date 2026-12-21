//! 画面と行の消去（ED・EL・ECH）の検査。

use super::*;
use coneko_term::screen::cell::{AttrFlags, Color};

/// 3 行 5 列を字で埋め、カーソルを 2 行目の 3 列目に置いた端末。
fn filled() -> Terminal {
    let mut t = term(3, 5);
    w(&mut t, "AAAAA\r\nBBBBB\r\nCCCCC\x1b[2;3H");
    t
}

/// ED の 0（省略）・1・2 は、カーソルから後・カーソルまで・画面全体を消し、カーソルは動かさない。
#[test]
fn ed_modes() {
    let mut t = filled();
    w(&mut t, "\x1b[J");
    assert_eq!(lines(&t), vec!["AAAAA", "BB", ""]);
    let mut t = filled();
    w(&mut t, "\x1b[0J");
    assert_eq!(lines(&t), vec!["AAAAA", "BB", ""]);
    let mut t = filled();
    w(&mut t, "\x1b[1J");
    assert_eq!(lines(&t), vec!["", "   BB", "CCCCC"]);
    let mut t = filled();
    w(&mut t, "\x1b[2J");
    assert_eq!(lines(&t), vec!["", "", ""]);
    assert_eq!(pos(&t), (2, 1));
}

/// ED の 3 はスクロールバックだけを消し、画面は残す。
#[test]
fn ed3_clears_scrollback() {
    let mut t = term(2, 3);
    w(&mut t, "a\r\nb\r\nc\r\nd");
    assert_eq!(t.screen().scrollback_len(), 2);
    w(&mut t, "\x1b[3J");
    assert_eq!(t.screen().scrollback_len(), 0);
    assert_eq!(lines(&t), vec!["c", "d"]);
}

/// EL の 0（省略）・1・2 は、カーソルの行のうちカーソルから後・カーソルまで・行全体を消す。
#[test]
fn el_modes() {
    let mut t = filled();
    w(&mut t, "\x1b[K");
    assert_eq!(text(&t, 1), "BB");
    let mut t = filled();
    w(&mut t, "\x1b[1K");
    assert_eq!(text(&t, 1), "   BB");
    let mut t = filled();
    w(&mut t, "\x1b[2K");
    assert_eq!(text(&t, 1), "");
    assert_eq!(text(&t, 0), "AAAAA");
}

/// 定義に無い値（ED の 4、EL の 3・22）と、私用の印のある DECSED・DECSEL は、画面もスクロールバックも変えない。
#[test]
fn erase_with_unknown_values_changes_nothing() {
    for seq in [
        "\x1b[4J", "\x1b[3K", "\x1b[22K", "\x1b[?2J", "\x1b[?2K", "\x1b[2$J",
    ] {
        let mut t = term(3, 5);
        w(&mut t, "AAAAA\r\nBBBBB\r\nCCCCC\r\nDDDDD\x1b[2;3H");
        assert_eq!(t.screen().scrollback_len(), 1);
        w(&mut t, seq);
        assert_eq!(lines(&t), vec!["BBBBB", "CCCCC", "DDDDD"], "{seq:?}");
        assert_eq!(t.screen().scrollback_len(), 1, "{seq:?}");
        assert_eq!(pos(&t), (2, 1), "{seq:?}");
    }
}

/// 値は最初のパラメーターの最初の値で決まる（2 つ目以降のパラメーターとサブパラメーターは使わない）。
#[test]
fn erase_uses_only_the_first_value() {
    for seq in ["\x1b[2;5J", "\x1b[2:1J"] {
        let mut t = filled();
        w(&mut t, seq);
        assert_eq!(lines(&t), vec!["", "", ""], "{seq:?}");
    }
    let mut t = filled();
    w(&mut t, "\x1b[;1K");
    assert_eq!(text(&t, 1), "BB");
}

/// ECH はカーソルから指定した数のセルを消し、カーソルは動かさず、行末を越える数は行末までにする。
#[test]
fn ech_erases_without_moving() {
    let mut t = filled();
    w(&mut t, "\x1b[2X");
    assert_eq!(text(&t, 1), "BB  B");
    assert_eq!(pos(&t), (2, 1));
    w(&mut t, "\x1b[99X");
    assert_eq!(text(&t, 1), "BB");
}

/// 消したセルはペンの背景色だけを受け継ぎ、前景色と太字などは受け継がない。
#[test]
fn erase_uses_background_color() {
    let mut t = filled();
    w(&mut t, "\x1b[41;1;32m\x1b[K");
    let cell = &t.screen().row(1).cells()[4];
    assert!(cell.is_empty());
    assert_eq!(cell.attrs.bg, Color::Palette(1));
    assert_eq!(cell.attrs.fg, Color::Default);
    assert!(!cell.attrs.flags.contains(AttrFlags::BOLD));
}
