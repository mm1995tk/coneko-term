//! 画面と行の消去（ED・EL・ECH・DECSED・DECSEL）と、消去から守る字（DECSCA）の検査。

use super::*;
use coneko_term::screen::{AttrFlags, Color};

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

/// 行末まで書いて折り返しを待っているとき、右を消す EL・ED・DECSEL・DECSED の 0 は、書いたばかりの字を消さず、
/// 折り返し待ちのままにする。ED・DECSED は下の行を消す。ほかの範囲と ECH は、右端の桁を含む。
#[test]
fn erasing_to_the_right_at_the_pending_wrap_keeps_the_row() {
    let after = |cols: usize, first: &str, seq: &str| {
        let mut t = term(3, cols);
        w(&mut t, &format!("\x1b[3;1Hz\x1b[1;1H{first}\x1b[44m{seq}"));
        assert!(t.screen().cursor().pending_wrap, "{seq:?}");
        w(&mut t, "\x1b[mX");
        assert!(t.screen().row(0).is_wrapped(), "{seq:?}");
        lines(&t)
    };
    for seq in ["\x1b[K", "\x1b[?K"] {
        assert_eq!(after(5, "abcde", seq), ["abcde", "X", "z"]);
        assert_eq!(after(5, "abc\u{3042}", seq), ["abc\u{3042}", "X", "z"]);
        assert_eq!(after(1, "a", seq), ["a", "X", "z"]);
    }
    for seq in ["\x1b[J", "\x1b[?J"] {
        assert_eq!(after(5, "abcde", seq), ["abcde", "X", ""]);
        assert_eq!(after(1, "a", seq), ["a", "X", ""]);
    }
    assert_eq!(after(5, "abcde", "\x1b[X"), ["abcd", "X", "z"]);
    assert_eq!(after(5, "abcde", "\x1b[1K"), ["", "X", "z"]);
    assert_eq!(after(5, "abcde", "\x1b[2K"), ["", "X", "z"]);
    assert_eq!(after(5, "abcde", "\x1b[1J"), ["", "X", "z"]);
    // 上の行から続いた行で待っていても、つながりは切れない
    let mut t = term(3, 5);
    w(&mut t, "abcdefghij\x1b[J");
    assert_eq!(lines(&t), ["abcde", "fghij", ""]);
    assert!(t.screen().row(0).is_wrapped());
}

/// 定義に無い値（ED・DECSED の 4、EL の 3・22、DECSED の 22）は、画面もスクロールバックも変えない。
#[test]
fn erase_with_unknown_values_changes_nothing() {
    for seq in [
        "\x1b[4J",
        "\x1b[3K",
        "\x1b[22K",
        "\x1b[?4J",
        "\x1b[?22J",
        "\x1b[?3K",
        "\x1b[2$J",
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

/// DECSCA で守った字は、DECSED・DECSEL では残り、ED・EL・ECH では消える。守っていない字は、どちらでも同じ範囲で消える。
#[test]
fn protected_chars_survive_only_selective_erasure() {
    // 「P」を守って書く。全角の字も、左右の半分がそろって残る。
    let protected = || {
        let mut t = term(3, 6);
        for y in 1..=3 {
            w(
                &mut t,
                &format!("\x1b[{y};1Hab\x1b[1\"qP\u{3042}\x1b[2\"qc"),
            );
        }
        w(&mut t, "\x1b[2;3H\x1b[41m");
        t
    };
    let (all, kept) = ("abP\u{3042}c", "  P\u{3042}");
    for (seq, rows) in [
        ("\x1b[?J", [all, "abP\u{3042}", kept]),
        ("\x1b[?1J", [kept, "  P\u{3042}c", all]),
        ("\x1b[?2J", [kept; 3]),
        ("\x1b[?K", [all, "abP\u{3042}", all]),
        ("\x1b[?1K", [all, "  P\u{3042}c", all]),
        ("\x1b[?2K", [all, kept, all]),
        ("\x1b[2J", [""; 3]),
        ("\x1b[2K", [all, "", all]),
        ("\x1b[X", [all, "ab \u{3042}c", all]),
    ] {
        let mut t = protected();
        w(&mut t, seq);
        assert_eq!(lines(&t), rows, "{seq:?}");
        assert_eq!(pos(&t), (2, 1), "{seq:?}");
    }
    // 残した字の属性は変わらず、消した所はペンの背景色になる
    let mut t = protected();
    w(&mut t, "\x1b[?2K");
    let cells = t.screen().row(1).cells();
    assert_eq!(cells[2].attrs.bg, Color::Default);
    assert_eq!(cells[1].attrs.bg, Color::Palette(1));
    // 消した所は守られない。DECSED の 3 はスクロールバックを消す
    w(&mut t, "\x1b[1\"q\x1b[2K\x1b[?1K");
    assert_eq!(text(&t, 1), "");
    w(&mut t, "\x1b[3;1H\n");
    assert_eq!(t.screen().scrollback_len(), 1);
    w(&mut t, "\x1b[?3J");
    assert_eq!(t.screen().scrollback_len(), 0);
}

/// 守る印はペンに付く: SGR 0 と DECCARA の 0 では消えず、DECSC・DECRC で保存と復元をし、DECSTR と RIS で消える。
#[test]
fn protection_belongs_to_the_pen_but_not_to_sgr() {
    let protects = |setup: &str| {
        let mut t = term(2, 5);
        w(&mut t, setup);
        w(&mut t, "x\x1b[1;1;2;5;0$r\x1b[?2J");
        text(&t, 0) + &text(&t, 1) == "x"
    };
    assert!(protects("\x1b[1\"q\x1b[1;31m\x1b[0m"));
    assert!(protects("\x1b[1\"q\x1b7\x1b[\"q\x1b8"));
    for off in [
        "\x1b[\"q",
        "\x1b[0\"q",
        "\x1b[2\"q",
        "\x1b[!p",
        "\x1bc",
        "\x1b8",
    ] {
        assert!(!protects(&format!("\x1b[1\"q{off}")), "{off:?}");
    }
    // 定義に無い値は変えない
    assert!(protects("\x1b[1\"q\x1b[3\"q"));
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
