//! 代替画面。スクロールバックを持たないこと、主画面に戻したときに元の字とスクロールバックが残ることを見る。

use super::*;

#[test]
fn alt_screen_has_no_scrollback_and_restores_primary() {
    let mut s = Screen::new(2, 5);
    s.print_str("main");
    s.enter_alt_screen();
    assert!(s.is_alt_screen());
    assert_eq!(row_text(&s, 0), "");
    s.print_str("alt");
    for _ in 0..5 {
        s.index();
    }
    assert_eq!(s.scrollback_len(), 0);
    s.leave_alt_screen();
    assert!(!s.is_alt_screen());
    assert_eq!(row_text(&s, 0), "main");
    assert_eq!(s.cursor().x, 4);

    s.enter_alt_screen();
    assert_eq!(row_text(&s, 0), "");
}

#[test]
fn primary_scrollback_survives_alt_screen() {
    let mut s = Screen::new(2, 5);
    s.print_str("a");
    s.index();
    s.index();
    assert_eq!(s.scrollback_len(), 1);
    s.enter_alt_screen();
    assert_eq!(s.scrollback_len(), 0);
    s.leave_alt_screen();
    assert_eq!(s.scrollback_len(), 1);
}
