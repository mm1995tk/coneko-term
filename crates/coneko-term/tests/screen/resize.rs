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
