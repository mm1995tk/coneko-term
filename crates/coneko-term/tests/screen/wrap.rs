//! 行末での折り返し。自動折り返しの有無と、行に収まらない全角の字を見る。

use super::*;

#[test]
fn wraps_at_end_of_line() {
    let mut s = Screen::new(3, 4);
    s.print_str("abcd");
    let c = s.cursor();
    assert_eq!((c.x, c.y, c.pending_wrap), (3, 0, true));
    assert!(!s.row(0).is_wrapped());
    s.print('e');
    assert_eq!(row_text(&s, 0), "abcd");
    assert_eq!(row_text(&s, 1), "e");
    assert!(s.row(0).is_wrapped());
    assert!(!s.row(1).is_wrapped());
    assert_eq!(s.cursor().y, 1);
}

#[test]
fn no_wraparound_overwrites_last_cell() {
    let mut s = Screen::new(3, 4);
    s.wraparound = false;
    s.print_str("abcdef");
    assert_eq!(row_text(&s, 0), "abcf");
    assert_eq!(s.cursor().y, 0);
    assert!(!s.row(0).is_wrapped());
}

#[test]
fn wide_char_that_does_not_fit_moves_to_next_line() {
    let mut s = Screen::new(3, 4);
    s.print_str("abc");
    s.print('あ');
    assert_eq!(row_text(&s, 0), "abc");
    assert!(s.row(0).is_wrapped());
    assert_eq!(s.row(1).cells()[0].text(), "あ");
    assert_eq!(s.cursor().x, 2);
    assert_eq!(s.cursor().y, 1);
}

#[test]
fn wide_char_that_does_not_fit_without_wraparound_backs_up() {
    let mut s = Screen::new(3, 4);
    s.wraparound = false;
    s.print_str("abc");
    s.print('あ');
    assert_eq!(row_text(&s, 0), "abあ");
    assert_eq!(s.cursor().y, 0);
}
