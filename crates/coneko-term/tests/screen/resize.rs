//! 大きさの変更。代替画面で列を減らすと切ること、行を減らすとスクロールバックへ送ることを見る。

use super::*;

#[test]
fn resize_truncates_on_alt_screen() {
    let mut s = Screen::new(3, 6);
    s.enter_alt_screen();
    s.print_str("abcdef");
    s.resize(3, 3);
    assert_eq!(row_text(&s, 0), "abc");
    assert_eq!(s.cols(), 3);
    assert_eq!(s.cursor().x, 2);
    s.resize(3, 6);
    assert_eq!(row_text(&s, 0), "abc");
    assert_eq!(s.row(0).cells().len(), 6);
}

/// 代替画面で列の数を変えると、カーソルと保存したカーソルの折り返し待ちは解ける。広げたら、右端だった字の右から
/// 続け、狭めたら右端に寄せる。
#[test]
fn resize_releases_pending_wraps_on_alt_screen() {
    for restore in [false, true] {
        for (cols, want) in [(8, "abcdeX"), (3, "abX")] {
            let mut s = Screen::new(3, 5);
            s.enter_alt_screen();
            s.print_str("abcde");
            s.save_cursor();
            s.resize(3, cols);
            if restore {
                s.restore_cursor();
            }
            s.print('X');
            assert_eq!(row_text(&s, 0), want);
            assert_eq!(row_text(&s, 1), "");
        }
    }
}

/// 全角の字は 1 列に入らず空になる。カーソルより下の空になった行を捨てたら、最後の行に、続きのつながりは残らない。
#[test]
fn dropping_blank_rows_after_a_reflow_cuts_the_link_to_them() {
    let mut s = Screen::new(4, 4);
    s.print_str("ああああ");
    s.set_cursor(0, 0);
    s.resize(3, 1);
    assert!(s.row(1).is_wrapped());
    assert!(!s.row(2).is_wrapped());
}

/// 行の数だけを変えても、折り返し待ちは残る。行の続きを捨てたら、つながりは切れる。
#[test]
fn resizing_rows_keeps_the_pending_wrap_and_cuts_the_dropped_continuation() {
    let mut s = Screen::new(3, 5);
    s.print_str("abcdefg");
    s.set_cursor(0, 0);
    s.resize(1, 5);
    assert!(!s.row(0).is_wrapped());
    s.print_str("ABCDE");
    s.resize(2, 5);
    s.print('F');
    assert_eq!(
        (row_text(&s, 0), row_text(&s, 1)),
        ("ABCDE".into(), "F".into())
    );
}

#[test]
fn resize_cutting_wide_char_on_alt_screen_clears_it() {
    let mut s = Screen::new(2, 4);
    s.enter_alt_screen();
    s.print_str("abあ");
    s.resize(2, 3);
    assert_eq!(row_text(&s, 0), "ab");
}

#[test]
fn resize_rows() {
    let mut s = Screen::new(4, 5);
    for (y, w) in ["a", "b", "c", "d"].iter().enumerate() {
        s.set_cursor(0, y);
        s.print_str(w);
    }
    s.set_cursor(0, 1);
    s.resize(2, 5);
    assert_eq!(row_text(&s, 0), "a");
    assert_eq!(row_text(&s, 1), "b");
    assert_eq!(s.scrollback_len(), 0);

    s.set_cursor(0, 1);
    s.resize(1, 5);
    assert_eq!(s.scrollback_len(), 1);
    assert_eq!(scrollback_text(&s, 0), "a");
    assert_eq!(row_text(&s, 0), "b");
    assert_eq!(s.cursor().y, 0);

    s.resize(3, 5);
    assert_eq!(s.rows(), 3);
    assert_eq!(s.scroll_region(), (0, 2));
}
