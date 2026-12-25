//! スクロールとスクロールバック。行数の上限、スクロール範囲の中と外、`index_n` が `index` の繰り返しと同じになることを見る。

use super::*;

#[test]
fn line_feed_at_bottom_scrolls_into_scrollback() {
    let mut s = Screen::new(3, 5);
    for (i, w) in ["one", "two", "three", "four"].iter().enumerate() {
        if i > 0 {
            s.index();
            s.carriage_return();
        }
        s.print_str(w);
    }
    assert_eq!(s.scrollback_len(), 1);
    assert_eq!(scrollback_text(&s, 0), "one");
    assert_eq!(row_text(&s, 0), "two");
    assert_eq!(row_text(&s, 2), "four");
}

#[test]
fn scrollback_is_limited() {
    let mut s = Screen::with_scrollback(2, 5, 3);
    for i in 0..10 {
        s.print_str(&i.to_string());
        s.index();
        s.carriage_return();
    }
    assert_eq!(s.scrollback_len(), 3);
    assert_eq!(scrollback_text(&s, 0), "6");
    assert_eq!(scrollback_text(&s, 2), "8");
}

/// 行数の上限が無いとき（`usize::MAX`）も、1 行ずつの行送り・まとめた行送り・高さの変更で、行を捨てない。
#[test]
fn scrollback_without_a_limit_keeps_every_line() {
    let mut s = Screen::with_scrollback(3, 5, usize::MAX);
    for i in 0..5 {
        s.print_str(&i.to_string());
        s.index();
        s.carriage_return();
    }
    s.index_n(20);
    assert_eq!(s.scrollback_len(), 23);
    s.resize(2, 5);
    assert_eq!(s.scrollback_len(), 24);
    assert_eq!(scrollback_text(&s, 0), "0");
    assert_eq!(scrollback_text(&s, 4), "4");
}

#[test]
fn default_scrollback_is_5000() {
    let mut s = Screen::new(2, 3);
    for _ in 0..6000 {
        s.index();
    }
    assert_eq!(s.scrollback_len(), 5000);
}

#[test]
fn scroll_inside_region_does_not_touch_outside_or_scrollback() {
    let mut s = Screen::new(5, 5);
    for (y, w) in ["a", "b", "c", "d", "e"].iter().enumerate() {
        s.set_cursor(0, y);
        s.print_str(w);
    }
    assert!(s.set_scroll_region(1, 3));
    assert_eq!(s.scroll_region(), (1, 3));
    s.set_cursor(0, 3);
    s.index();
    assert_eq!(s.cursor().y, 3);
    assert_eq!(
        (0..5).map(|y| row_text(&s, y)).collect::<Vec<_>>(),
        ["a", "c", "d", "", "e"]
    );
    assert_eq!(s.scrollback_len(), 0);

    s.set_cursor(0, 1);
    s.reverse_index();
    assert_eq!(
        (0..5).map(|y| row_text(&s, y)).collect::<Vec<_>>(),
        ["a", "", "c", "d", "e"]
    );
}

#[test]
fn region_starting_at_top_sends_lines_to_scrollback() {
    let mut s = Screen::new(4, 5);
    for (y, w) in ["a", "b", "c", "d"].iter().enumerate() {
        s.set_cursor(0, y);
        s.print_str(w);
    }
    s.set_scroll_region(0, 2);
    s.scroll_up(1);
    assert_eq!(scrollback_text(&s, 0), "a");
    assert_eq!(
        (0..4).map(|y| row_text(&s, y)).collect::<Vec<_>>(),
        ["b", "c", "", "d"]
    );
}

#[test]
fn scroll_down_and_invalid_region() {
    let mut s = Screen::new(3, 5);
    for (y, w) in ["a", "b", "c"].iter().enumerate() {
        s.set_cursor(0, y);
        s.print_str(w);
    }
    s.scroll_down(1);
    assert_eq!(
        (0..3).map(|y| row_text(&s, y)).collect::<Vec<_>>(),
        ["", "a", "b"]
    );
    assert!(!s.set_scroll_region(2, 1));
    assert!(!s.set_scroll_region(0, 3));
    assert_eq!(s.scroll_region(), (0, 2));
}

/// 画面とスクロールバックの字と、カーソル。
fn snapshot(s: &Screen) -> (Vec<String>, Vec<String>, usize, usize) {
    let rows = (0..s.rows()).map(|y| row_text(s, y)).collect();
    let back = (0..s.scrollback_len())
        .map(|i| scrollback_text(s, i))
        .collect();
    let c = s.cursor();
    (rows, back, c.x, c.y)
}

#[test]
fn index_n_is_index_repeated() {
    for (top, bottom, scrollback) in [
        (0, 5, 0),
        (0, 5, 100),
        (0, 5, 4),
        (1, 3, 100),
        (0, 2, 100),
        (2, 5, 100),
    ] {
        for y in 0..6 {
            for n in [0, 1, 2, 3, 5, 7, 13] {
                let mut a = Screen::with_scrollback(6, 8, scrollback);
                for i in 0..6 {
                    a.set_cursor(0, i);
                    a.print_str(&format!("r{i}"));
                }
                a.set_scroll_region(top, bottom);
                a.set_cursor(1, y);
                let mut b = a.clone();
                a.index_n(n);
                for _ in 0..n {
                    b.index();
                }
                assert_eq!(
                    snapshot(&a),
                    snapshot(&b),
                    "region {top}..={bottom}, scrollback {scrollback}, y {y}, n {n}"
                );
            }
        }
    }
}
