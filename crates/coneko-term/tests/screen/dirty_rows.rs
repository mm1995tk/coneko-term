//! 更新した行。書き込み・スクロール・代替画面の出入りで、更新した行が返ることを見る。

use super::*;

#[test]
fn dirty_rows_track_changes() {
    let mut s = Screen::new(4, 5);
    assert_eq!(s.take_dirty_rows(), vec![0, 1, 2, 3]);
    assert!(s.take_dirty_rows().is_empty());
    s.set_cursor(0, 2);
    s.print('x');
    assert_eq!(s.take_dirty_rows(), vec![2]);
    s.set_scroll_region(1, 2);
    s.scroll_up(1);
    assert_eq!(s.take_dirty_rows(), vec![1, 2]);
    s.enter_alt_screen();
    assert_eq!(s.take_dirty_rows(), vec![0, 1, 2, 3]);
    s.leave_alt_screen();
    assert_eq!(s.take_dirty_rows(), vec![0, 1, 2, 3]);
}
