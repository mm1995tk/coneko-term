//! カーソル。タブストップ、保存と復元、見た目の形を見る。

use super::*;

#[test]
fn tabs() {
    let mut s = Screen::new(2, 20);
    assert_eq!(s.tab_stops(), vec![8, 16]);
    s.tab();
    assert_eq!(s.cursor().x, 8);
    s.tab();
    s.tab();
    assert_eq!(s.cursor().x, 19);
    s.back_tab();
    assert_eq!(s.cursor().x, 16);
    s.set_cursor(4, 0);
    s.set_tab_stop();
    assert_eq!(s.tab_stops(), vec![4, 8, 16]);
    s.clear_all_tab_stops();
    assert!(s.tab_stops().is_empty());
}

#[test]
fn save_and_restore_cursor() {
    let mut s = Screen::new(3, 5);
    s.pen.fg = Color::Palette(2);
    s.set_cursor(3, 1);
    s.save_cursor();
    s.pen = Attrs::default();
    s.set_cursor(0, 0);
    s.restore_cursor();
    assert_eq!((s.cursor().x, s.cursor().y), (3, 1));
    assert_eq!(s.pen.fg, Color::Palette(2));
}

#[test]
fn cursor_appearance() {
    let mut s = Screen::new(3, 5);
    s.cursor_shape = CursorShape::Bar;
    s.cursor_blinking = true;
    let c = s.cursor();
    assert_eq!(c.shape, CursorShape::Bar);
    assert!(c.blinking && c.visible);
}
