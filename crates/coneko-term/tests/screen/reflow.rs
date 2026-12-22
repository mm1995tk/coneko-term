//! 列の数が変わったときの組み直し（[`super::reflow`]）を `Screen` の大きさの変更から確かめる。

use coneko_term::screen::{Cell, Screen};

fn text(cells: &[Cell]) -> String {
    cells
        .iter()
        .map(|c| if c.is_empty() { " ".into() } else { c.text() })
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn row(s: &Screen, y: usize) -> String {
    text(s.row(y).cells())
}

fn back(s: &Screen, i: usize) -> String {
    text(s.scrollback_row(i).cells())
}

/// 見えている行を、折り返しの印つき（`+` が付くと次の行へ続く）で並べる。
fn rows(s: &Screen) -> Vec<String> {
    (0..s.rows())
        .map(|y| {
            format!(
                "{}{}",
                row(s, y),
                if s.row(y).is_wrapped() { "+" } else { "" }
            )
        })
        .collect()
}

#[test]
fn narrowing_wraps_a_long_line() {
    let mut s = Screen::new(4, 10);
    s.print_str("abcdefghij");
    s.resize(4, 4);
    assert_eq!(rows(&s), ["abcd+", "efgh+", "ij", ""]);
}

#[test]
fn widening_joins_wrapped_lines() {
    let mut s = Screen::new(4, 4);
    s.print_str("abcdefghij");
    assert_eq!(rows(&s), ["abcd+", "efgh+", "ij", ""]);
    s.resize(4, 10);
    assert_eq!(rows(&s), ["abcdefghij", "", "", ""]);
    assert!(!s.row(0).is_wrapped());
}

#[test]
fn hard_line_breaks_are_kept() {
    let mut s = Screen::new(4, 6);
    s.print_str("abc");
    s.carriage_return();
    s.index();
    s.print_str("de");
    s.resize(4, 2);
    assert_eq!(rows(&s), ["ab+", "c", "de", ""]);
    s.resize(4, 8);
    assert_eq!(rows(&s), ["abc", "de", "", ""]);
}

#[test]
fn narrowing_then_widening_restores_the_line() {
    let mut s = Screen::new(5, 12);
    s.print_str("hello world!");
    s.resize(5, 5);
    s.resize(5, 12);
    assert_eq!(row(&s, 0), "hello world!");
    assert_eq!(row(&s, 1), "");
}

#[test]
fn wide_char_at_the_edge_moves_to_the_next_line() {
    let mut s = Screen::new(3, 6);
    s.print_str("abあい");
    s.resize(3, 3);
    // 3 列目に「あ」の左半分だけは置けない
    assert_eq!(rows(&s), ["ab+", "あ+", "い"]);
    for y in 0..2 {
        let w = s.row(y).cells();
        assert!(w.iter().all(|c| !c.is_wide_tail() || w[0].width == 2));
    }
    assert_eq!(s.row(1).cells()[0].width, 2);
    assert!(s.row(1).cells()[1].is_wide_tail());
    // 戻すと余りの空きは消えて 1 本に戻る
    s.resize(3, 6);
    assert_eq!(rows(&s), ["abあい", "", ""]);
}

#[test]
fn wide_chars_split_across_wrapped_lines_join_without_gaps() {
    let mut s = Screen::new(3, 5);
    // 5 列目に全角が入りきらず、4 列目の後ろに空きが残る
    s.print_str("abcdあ");
    assert_eq!(rows(&s), ["abcd+", "あ", ""]);
    s.resize(3, 8);
    assert_eq!(rows(&s), ["abcdあ", "", ""]);
}

#[test]
fn one_column_drops_wide_chars() {
    let mut s = Screen::new(6, 4);
    s.print_str("aあb");
    s.resize(6, 1);
    assert_eq!(s.cols(), 1);
    assert_eq!(rows(&s)[..4], ["a+", "+", "+", "b"]);
}

#[test]
fn wrapped_lines_in_scrollback_are_reflowed() {
    let mut s = Screen::new(2, 4);
    s.print_str("abcdefghijkl"); // 3 行ぶん。先頭の 1 行はスクロールバックへ
    s.print_str("m");
    assert_eq!(s.scrollback_len(), 2);
    s.resize(2, 13);
    assert_eq!(s.scrollback_len(), 0);
    assert_eq!(row(&s, 0), "abcdefghijklm");
}

#[test]
fn line_spanning_scrollback_and_screen_is_reflowed() {
    let mut s = Screen::new(2, 4);
    s.print_str("abcdefghij"); // abcd+ / efgh+ / ij
    assert_eq!(s.scrollback_len(), 1);
    assert_eq!(back(&s, 0), "abcd");
    s.resize(2, 10);
    assert_eq!(s.scrollback_len(), 0);
    assert_eq!(rows(&s), ["abcdefghij", ""]);
    s.resize(2, 3);
    assert_eq!(s.scrollback_len(), 2);
    assert_eq!(back(&s, 0), "abc");
    assert_eq!(back(&s, 1), "def");
    assert_eq!(rows(&s), ["ghi+", "j"]);
}

#[test]
fn scrollback_limit_is_applied_after_reflow() {
    let mut s = Screen::with_scrollback(2, 10, 2);
    for _ in 0..3 {
        s.print_str("0123456789");
        s.index();
        s.carriage_return();
    }
    s.resize(2, 2);
    assert_eq!(s.scrollback_len(), 2);
}

#[test]
fn cursor_stays_on_the_same_char() {
    let mut s = Screen::new(5, 10);
    s.print_str("abcdefghij");
    s.carriage_return();
    s.index();
    s.print_str("xyz");
    s.set_cursor(7, 0); // 'h'
    s.resize(5, 4);
    // abcd+ / efgh+ / ij / xyz
    let c = s.cursor();
    assert_eq!((c.x, c.y, c.pending_wrap), (3, 1, false));
    assert_eq!(s.row(c.y).cells()[c.x].text(), "h");
    s.resize(5, 10);
    let c = s.cursor();
    assert_eq!((c.x, c.y), (7, 0));
    assert_eq!(s.row(0).cells()[7].text(), "h");
}

#[test]
fn cursor_after_the_text_follows_it() {
    let mut s = Screen::new(4, 10);
    s.print_str("$ ls -la");
    s.resize(4, 5);
    // "$ ls " / "-la"
    let c = s.cursor();
    assert_eq!((c.x, c.y), (3, 1));
    s.print('X');
    assert_eq!(rows(&s), ["$ ls+", "-laX", "", ""]);
}

#[test]
fn cursor_at_the_end_of_a_full_line_waits_to_wrap() {
    let mut s = Screen::new(3, 4);
    s.print_str("abc");
    s.resize(3, 3);
    let c = s.cursor();
    assert_eq!((c.x, c.y, c.pending_wrap), (2, 0, true));
    s.print('d');
    assert_eq!(rows(&s), ["abc+", "d", ""]);
}

#[test]
fn cursor_moves_up_when_lines_are_joined() {
    let mut s = Screen::new(5, 4);
    s.print_str("abcdefghij");
    assert_eq!(s.cursor().y, 2);
    s.resize(5, 10);
    let c = s.cursor();
    assert_eq!((c.x, c.y, c.pending_wrap), (9, 0, true));
}

#[test]
fn content_below_cursor_is_not_dropped_when_narrowing() {
    let mut s = Screen::new(3, 12);
    s.print_str("abcdefghijkl");
    s.carriage_return();
    s.index();
    s.print_str("second line");
    s.set_cursor(0, 0);
    s.resize(3, 3);
    // 下の行は捨てずに、見える範囲は末尾の 3 行（"second line" が残る）。カーソルは一番上に寄る
    assert_eq!(rows(&s), ["ond+", " li+", "ne"]);
    assert_eq!(s.cursor().y, 0);
    assert!(s.scrollback_len() > 0);
}

#[test]
fn saved_cursor_follows_the_reflow() {
    let mut s = Screen::new(5, 10);
    s.print_str("abcdefghij");
    s.set_cursor(5, 0);
    s.save_cursor();
    s.set_cursor(0, 1);
    s.resize(5, 4);
    let saved = s.saved_cursor().unwrap();
    assert_eq!((saved.x, saved.y), (1, 1));
    assert_eq!(s.row(saved.y).cells()[saved.x].text(), "f");
}

#[test]
fn alt_screen_is_not_reflowed() {
    let mut s = Screen::new(3, 6);
    s.enter_alt_screen();
    s.print_str("abcdefgh");
    assert_eq!(rows(&s)[..2], ["abcdef+", "gh"]);
    s.resize(3, 3);
    assert_eq!(rows(&s)[..2], ["abc+", "gh"]);
    // 主画面のほうは組み直される
    s.leave_alt_screen();
    s.print_str("abcdef");
    assert_eq!(s.cols(), 3);
    assert_eq!(rows(&s)[..2], ["abc+", "def"]);
}

#[test]
fn primary_is_reflowed_while_alt_screen_is_active() {
    let mut s = Screen::new(3, 6);
    s.print_str("abcdefgh");
    s.enter_alt_screen();
    s.resize(3, 4);
    s.leave_alt_screen();
    assert_eq!(rows(&s), ["abcd+", "efgh", ""]);
}

#[test]
fn growing_rows_pulls_lines_back_from_scrollback() {
    let mut s = Screen::new(2, 5);
    for w in ["a", "b", "c", "d"] {
        s.print_str(w);
        s.carriage_return();
        s.index();
    }
    // a, b, c は押し出されて、画面は "d" と空行。カーソルは最下行
    assert_eq!(s.scrollback_len(), 3);
    s.resize(4, 5);
    assert_eq!(s.scrollback_len(), 1);
    assert_eq!(back(&s, 0), "a");
    assert_eq!(rows(&s), ["b", "c", "d", ""]);
    assert_eq!(s.cursor().y, 3);
}

#[test]
fn growing_rows_adds_blank_lines_when_cursor_is_not_at_the_bottom() {
    let mut s = Screen::new(3, 5);
    for w in ["a", "b", "c", "d"] {
        s.print_str(w);
        s.carriage_return();
        s.index();
    }
    s.set_cursor(0, 0);
    let before = s.scrollback_len();
    s.resize(5, 5);
    assert_eq!(s.scrollback_len(), before);
    assert_eq!(s.cursor().y, 0);
}

#[test]
fn shrinking_rows_sends_top_lines_to_scrollback() {
    let mut s = Screen::new(4, 5);
    for w in ["a", "b", "c", "d"] {
        s.print_str(w);
        s.carriage_return();
        s.index();
    }
    s.set_cursor(0, 3);
    s.resize(2, 5);
    assert_eq!(s.scrollback_len(), 3);
    assert_eq!(back(&s, 1), "b");
    assert_eq!(s.cursor().y, 1);
}

#[test]
fn rows_and_columns_change_together() {
    let mut s = Screen::new(3, 8);
    s.print_str("abcdefgh");
    s.resize(5, 4);
    assert_eq!(s.rows(), 5);
    assert_eq!(rows(&s)[..2], ["abcd+", "efgh"]);
}

#[test]
fn tab_stops_follow_the_new_width() {
    let mut s = Screen::new(2, 8);
    s.resize(2, 20);
    assert_eq!(s.tab_stops(), vec![8, 16]);
}

#[test]
fn keeps_background_of_blank_cells_when_nothing_wraps() {
    let mut s = Screen::new(2, 6);
    s.pen.bg = coneko_term::screen::Color::Palette(1);
    s.print_str("ab");
    s.erase_cells(0, 2, 6);
    s.resize(2, 4);
    assert_eq!(
        s.row(0).cells()[3].attrs.bg,
        coneko_term::screen::Color::Palette(1)
    );
}

#[test]
fn lines_are_marked_dirty() {
    let mut s = Screen::new(2, 6);
    s.print_str("ab");
    s.take_dirty_rows();
    s.resize(2, 3);
    assert_eq!(s.dirty_rows(), vec![0, 1]);
}
