//! 選択（`coneko_term::screen::selection`）を、公開 API から確かめる結合テスト。
//!
//! 前半は、画面（[`Screen`]）の公開メソッドで字を書いて、範囲の関数（範囲の字・単語・行・字の幅）と
//! [`Selection`] の操作（ドラッグ、字の左右の半分、単語と行の単位、Shift を押したクリック、全選択）を確かめる。
//!
//! 後半は、端末（[`Terminal`]）に書いて、履歴から行が捨てられたときの補正、大きさの変更、画面の切り替え、
//! 同じ端末を見る複数のビューが別々に選択を持つ場合を確かめる。入力と期待値は、ブラウザー側のテスト
//! `test/mouse.test.ts` の選択のテストと同じにしてある。

use coneko_term::screen::selection::{
    char_span, line_range, text, total_rows, word_at, CellSide, Pos, Selection, SelectionKind,
    DEFAULT_WORD_SEPARATORS,
};
use coneko_term::screen::Screen;
use coneko_term::Terminal;

/// 画面に字を書く。`\r\n` で区切った行を、改行（CR と LF）でつないで書く。スクロールバックは 100 行。
fn screen(rows: usize, cols: usize, input: &str) -> Screen {
    let mut s = Screen::with_scrollback(rows, cols, 100);
    for (i, line) in input.split("\r\n").enumerate() {
        if i > 0 {
            s.carriage_return();
            s.index();
        }
        s.print_str(line);
    }
    s
}

fn term(rows: usize, cols: usize, scrollback: usize, input: &str) -> Terminal {
    let mut t = Terminal::with_screen(Screen::with_scrollback(rows, cols, scrollback));
    t.write(input.as_bytes());
    t
}

fn p(row: usize, col: usize) -> Pos {
    Pos::new(row, col)
}

fn drag(sel: &mut Selection, s: &Screen, from: Pos, to: Pos) {
    sel.start(s, SelectionKind::Cell, from, None);
    sel.extend(s, to, None);
}

fn lines(prefix: &str, n: usize) -> String {
    (0..n)
        .map(|i| format!("{prefix}{i}"))
        .collect::<Vec<_>>()
        .join("\r\n")
}

fn word(s: &Screen, row: usize, col: usize) -> (Pos, Pos) {
    word_at(s, row, col, DEFAULT_WORD_SEPARATORS)
}

fn range(sel: &Selection, s: &Screen) -> Option<(Pos, Pos)> {
    sel.range(s).map(|r| (r.start, r.end))
}

#[test]
fn range_text_within_a_line() {
    let s = screen(3, 10, "hello world");
    // 1 行目 "hello worl" 2 行目 "d" （折り返し）
    assert_eq!(text(&s, p(0, 0), p(0, 5)), "hello");
    assert_eq!(text(&s, p(0, 6), p(0, 10)), "worl");
    assert_eq!(text(&s, p(0, 2), p(0, 2)), "");
}

#[test]
fn wrapped_lines_are_joined_without_a_newline() {
    let s = screen(3, 10, "hello world");
    assert!(s.row(0).is_wrapped());
    assert_eq!(text(&s, p(0, 0), p(1, 1)), "hello world");
    // 折り返す行の末尾は切らない
    let s = screen(3, 5, "ab   cd");
    assert_eq!(text(&s, p(0, 0), p(1, 2)), "ab   cd");
}

#[test]
fn separate_lines_get_a_newline_and_lose_trailing_blanks() {
    let s = screen(3, 10, "one\r\ntwo\r\n\r\nfour");
    assert_eq!(text(&s, p(0, 0), p(1, 10)), "one\ntwo");
    assert_eq!(text(&s, p(0, 0), p(3, 4)), "one\ntwo\n\nfour");
    // 途中までの選択
    assert_eq!(text(&s, p(0, 1), p(1, 2)), "ne\ntw");
    // 空のセルが範囲の最後でも切る
    assert_eq!(text(&s, p(0, 0), p(0, 8)), "one");
}

#[test]
fn blank_cells_in_the_middle_are_spaces() {
    // a のあとカーソルを 3 列右へ動かしてから b
    let mut s = screen(2, 10, "a");
    s.set_cursor(4, 0);
    s.print('b');
    assert_eq!(text(&s, p(0, 0), p(0, 10)), "a   b");
}

#[test]
fn typed_spaces_at_line_end_are_kept_empty_cells_are_not() {
    // 空白を打ったセルは字なので残る
    let s = screen(2, 10, "ab  ");
    assert_eq!(text(&s, p(0, 0), p(0, 10)), "ab  ");
}

#[test]
fn wide_characters_and_clusters_count_once() {
    let s = screen(2, 6, "あいx\u{65}\u{301}");
    assert_eq!(text(&s, p(0, 0), p(0, 6)), "あいxe\u{301}");
    // 全角の途中から始めても右半分は字にならない
    assert_eq!(text(&s, p(0, 1), p(0, 4)), "い");
}

#[test]
fn text_spans_scrollback() {
    let s = screen(2, 8, "l1\r\nl2\r\nl3\r\nl4");
    assert_eq!(s.scrollback_len(), 2);
    assert_eq!(total_rows(&s), 4);
    assert_eq!(text(&s, p(0, 0), p(3, 8)), "l1\nl2\nl3\nl4");
    assert_eq!(text(&s, p(1, 0), p(2, 2)), "l2\nl3");
}

#[test]
fn range_past_the_end_is_clamped() {
    let s = screen(2, 8, "ab");
    assert_eq!(text(&s, p(0, 0), p(50, 50)), "ab\n");
    assert_eq!(text(&s, p(5, 0), p(9, 0)), "");
}

#[test]
fn word_selects_non_separator_run() {
    let s = screen(2, 30, "foo-bar (baz) 'qux'");
    assert_eq!(word(&s, 0, 1), (p(0, 0), p(0, 7)));
    assert_eq!(word(&s, 0, 6), (p(0, 0), p(0, 7)));
    // 括弧は区切りなので、その 1 字だけ
    assert_eq!(word(&s, 0, 8), (p(0, 8), p(0, 9)));
    assert_eq!(word(&s, 0, 10), (p(0, 9), p(0, 12)));
    assert_eq!(word(&s, 0, 12), (p(0, 12), p(0, 13)));
}

#[test]
fn word_on_whitespace_selects_the_blank_run() {
    let s = screen(2, 30, "foo   bar");
    assert_eq!(word(&s, 0, 4), (p(0, 3), p(0, 6)));
    // 行末の空のセルも空白
    assert_eq!(word(&s, 0, 20), (p(0, 9), p(0, 30)));
}

/// 全角の字が行末に入りきらずに折り返したとき、空いた 1 セルは空白にしない。
#[test]
fn the_cell_left_before_a_wrapped_wide_char_is_not_text() {
    let input = "ab日本語 x日本";
    for cols in 3..=20 {
        let s = screen(8, cols, input);
        let all = text(&s, p(0, 0), p(8, 0));
        assert_eq!(all.trim_end(), input, "{cols} columns");
        let (from, to) = word_at(&s, 0, 0, DEFAULT_WORD_SEPARATORS);
        assert_eq!(text(&s, from, to), "ab日本語", "{cols} columns");
    }
    // 空いたセルの上なら、続きの字の単語
    let s = screen(8, 5, input);
    assert!(s.row(0).cells()[4].is_empty());
    let (from, to) = word_at(&s, 0, 4, DEFAULT_WORD_SEPARATORS);
    assert_eq!(text(&s, from, to), "ab日本語");
}

/// 全角の字が入りきらずに空いた余りは読まないが、そこへ字を書いてから消したら、空白として読む。幅を変えても同じ。
#[test]
fn a_leftover_that_was_written_and_erased_is_a_blank() {
    for (then, want) in [
        ("", "abc漢"),
        ("\x1b[1;4H\x1b[X", "abc漢"),
        ("\x1b[1;4HX\x1b[X", "abc 漢"),
        ("\x1b[1;3Hあ\x1b[1;4H\x1b[X", "ab  漢"),
        ("\x1b[1;4H\x1b]66;w=1;X\x07\x1b[1;4H\x1b[X", "abc 漢"),
    ] {
        let mut t = term(3, 4, 100, &format!("abc漢{then}"));
        for cols in [4, 10] {
            t.resize(3, cols);
            let all = text(t.screen(), p(0, 0), p(total_rows(t.screen()), 0));
            assert_eq!(all.trim_end(), want, "{then:?} at {cols} columns");
        }
    }
}

/// タブなどで空けたセルは、すぐ右の全角の字が次の行へ行っても、入りきらずに空いた余りと取り違えず、空白のまま残す。
#[test]
fn a_blank_cell_before_a_wide_char_on_the_next_line_is_kept() {
    let mut t = term(6, 20, 100, "ab\t日本語\r\nabc\t漢字");
    let want = "ab      日本語\nabc     漢字";
    for cols in [8, 9, 5, 3, 20] {
        t.resize(6, cols);
        let s = t.screen();
        let all = text(s, p(0, 0), p(total_rows(s), 0));
        assert_eq!(all.trim_end(), want, "{cols} columns");
    }
}

#[test]
fn word_follows_wrapped_lines() {
    let s = screen(3, 5, "abc defghijk lm");
    // "abc d" / "efghi" / "jk lm"
    assert!(s.row(0).is_wrapped() && s.row(1).is_wrapped());
    assert_eq!(word(&s, 1, 2), (p(0, 4), p(2, 2)));
    assert_eq!(word(&s, 0, 4), (p(0, 4), p(2, 2)));
    assert_eq!(text(&s, p(0, 4), p(2, 2)), "defghijk");
}

#[test]
fn word_ending_at_the_last_column_ends_at_the_edge() {
    let s = screen(2, 5, "abcde\r\nfg");
    assert_eq!(word(&s, 0, 2), (p(0, 0), p(0, 5)));
}

#[test]
fn word_handles_wide_characters() {
    let s = screen(2, 10, "あい う");
    assert_eq!(word(&s, 0, 1), (p(0, 0), p(0, 4)));
    assert_eq!(word(&s, 0, 2), (p(0, 0), p(0, 4)));
    assert_eq!(word(&s, 0, 4), (p(0, 4), p(0, 5)));
    assert_eq!(word(&s, 0, 5), (p(0, 5), p(0, 7)));
    assert_eq!(word(&s, 0, 6), (p(0, 5), p(0, 7)));
}

#[test]
fn custom_separators() {
    let s = screen(2, 30, "a.b/c d");
    assert_eq!(word_at(&s, 0, 0, " "), (p(0, 0), p(0, 5)));
    assert_eq!(word_at(&s, 0, 0, " ./"), (p(0, 0), p(0, 1)));
}

#[test]
fn line_range_covers_the_wrapped_lines() {
    let s = screen(5, 5, "abcdefghijk\r\nxyz");
    assert_eq!(line_range(&s, 0), (p(0, 0), p(2, 5)));
    assert_eq!(line_range(&s, 1), (p(0, 0), p(2, 5)));
    assert_eq!(line_range(&s, 2), (p(0, 0), p(2, 5)));
    assert_eq!(line_range(&s, 3), (p(3, 0), p(3, 5)));
    assert_eq!(text(&s, p(0, 0), p(2, 5)), "abcdefghijk");
}

#[test]
fn char_span_covers_the_whole_character() {
    let s = screen(2, 10, "aあいb");
    assert_eq!(char_span(&s, 0, 0), (0, 1));
    assert_eq!(char_span(&s, 0, 1), (1, 3));
    assert_eq!(char_span(&s, 0, 2), (1, 3));
    assert_eq!(char_span(&s, 0, 4), (3, 5));
    assert_eq!(char_span(&s, 0, 5), (5, 6));
    // 空のセルと、行の並びの外
    assert_eq!(char_span(&s, 0, 8), (8, 9));
    assert_eq!(char_span(&s, 5, 2), (2, 3));
}

#[test]
fn drag_selects_both_ends_in_either_direction() {
    let s = &screen(3, 20, "hello world\r\nsecond line");
    let mut sel = Selection::new();
    assert_eq!(sel.range(s), None);
    drag(&mut sel, s, p(0, 6), p(0, 10));
    assert_eq!(range(&sel, s), Some((p(0, 6), p(0, 11))));
    assert_eq!(sel.text(s), "world");
    drag(&mut sel, s, p(0, 10), p(0, 6));
    assert_eq!(range(&sel, s), Some((p(0, 6), p(0, 11))));
    drag(&mut sel, s, p(0, 6), p(1, 5));
    assert_eq!(sel.text(s), "world\nsecond");
    drag(&mut sel, s, p(1, 5), p(0, 6));
    assert_eq!(sel.text(s), "world\nsecond");
}

#[test]
fn press_without_moving_selects_nothing() {
    let s = &screen(2, 10, "abc");
    let mut sel = Selection::new();
    sel.start(s, SelectionKind::Cell, p(0, 1), None);
    assert!(!sel.is_active(s));
    sel.extend(s, p(0, 1), None);
    assert!(!sel.is_active(s));
    assert_eq!(sel.text(s), "");
}

#[test]
fn extend_without_start_does_nothing() {
    let s = &screen(2, 10, "abc");
    let mut sel = Selection::new();
    sel.extend(s, p(0, 2), None);
    assert_eq!(sel.range(s), None);
}

#[test]
fn with_sides_the_ends_are_the_borders_between_characters() {
    let s = &screen(3, 20, "shj platform");
    let mut sel = Selection::new();
    // 1 字の左半分から右半分へ: その 1 字
    sel.start(s, SelectionKind::Cell, p(0, 0), Some(CellSide::Left));
    sel.extend(s, p(0, 0), Some(CellSide::Right));
    assert_eq!(range(&sel, s), Some((p(0, 0), p(0, 1))));
    // 同じ半分の中: 選ばない
    sel.start(s, SelectionKind::Cell, p(0, 1), Some(CellSide::Left));
    sel.extend(s, p(0, 1), Some(CellSide::Left));
    assert_eq!(sel.range(s), None);
    // 右半分から、右の字の左半分へ: 切れ目が同じなので選ばない
    sel.start(s, SelectionKind::Cell, p(0, 1), Some(CellSide::Right));
    sel.extend(s, p(0, 2), Some(CellSide::Left));
    assert_eq!(sel.range(s), None);
    // 後ろから前へ
    sel.start(s, SelectionKind::Cell, p(0, 2), Some(CellSide::Right));
    sel.extend(s, p(0, 0), Some(CellSide::Left));
    assert_eq!(sel.text(s), "shj");
}

#[test]
fn with_sides_a_wide_character_is_selected_whole() {
    let s = &screen(2, 10, "aあいb");
    let mut sel = Selection::new();
    // 「あ」の左のセルの右半分から、右のセルの右半分へ
    sel.start(s, SelectionKind::Cell, p(0, 1), Some(CellSide::Right));
    sel.extend(s, p(0, 2), Some(CellSide::Right));
    assert_eq!(range(&sel, s), Some((p(0, 1), p(0, 3))));
    assert_eq!(sel.text(s), "あ");
    // 右のセルの左半分は、字の真ん中より右なので右端
    sel.start(s, SelectionKind::Cell, p(0, 0), Some(CellSide::Left));
    sel.extend(s, p(0, 2), Some(CellSide::Left));
    assert_eq!(sel.text(s), "aあ");
}

#[test]
fn without_sides_wide_characters_are_read_once() {
    let s = &screen(2, 10, "あいう");
    let mut sel = Selection::new();
    drag(&mut sel, s, p(0, 0), p(0, 3));
    assert_eq!(sel.text(s), "あい");
}

#[test]
fn word_then_drag_extends_by_words_in_both_directions() {
    let s = &screen(2, 30, "foo bar-baz qux");
    let mut sel = Selection::new();
    sel.start(s, SelectionKind::Word, p(0, 5), None);
    assert_eq!(sel.text(s), "bar-baz");
    sel.extend(s, p(0, 13), None);
    assert_eq!(sel.text(s), "bar-baz qux");
    sel.extend(s, p(0, 1), None);
    assert_eq!(sel.text(s), "foo bar-baz");
}

#[test]
fn word_separators_can_be_changed() {
    let s = &screen(2, 30, "foo bar-baz");
    let mut sel = Selection::new();
    assert_eq!(sel.word_separators(), DEFAULT_WORD_SEPARATORS);
    sel.set_word_separators(" -");
    sel.start(s, SelectionKind::Word, p(0, 5), None);
    assert_eq!(sel.text(s), "bar");
}

#[test]
fn word_with_wide_characters() {
    let s = &screen(2, 10, "あい う");
    let mut sel = Selection::new();
    sel.start(s, SelectionKind::Word, p(0, 3), None);
    assert_eq!(range(&sel, s), Some((p(0, 0), p(0, 4))));
    assert_eq!(sel.text(s), "あい");
}

#[test]
fn line_selects_the_wrapped_lines_and_drag_extends_by_lines() {
    let s = &screen(5, 5, "abcdefghijk\r\nxyz\r\nlast");
    let mut sel = Selection::new();
    sel.start(s, SelectionKind::Line, p(1, 2), None);
    assert_eq!(range(&sel, s), Some((p(0, 0), p(2, 5))));
    assert_eq!(sel.text(s), "abcdefghijk");
    sel.extend(s, p(3, 0), None);
    assert_eq!(sel.text(s), "abcdefghijk\nxyz");
    sel.start(s, SelectionKind::Line, p(3, 1), None);
    sel.extend(s, p(0, 0), None);
    assert_eq!(sel.text(s), "abcdefghijk\nxyz");
}

#[test]
fn extend_to_keeps_the_first_cell_or_the_last_cell() {
    let s = &screen(2, 20, "0123456789");
    let mut sel = Selection::new();
    drag(&mut sel, s, p(0, 2), p(0, 4));
    sel.extend_to(s, p(0, 7), None);
    assert_eq!(sel.text(s), "234567");
    // 選択より前を押すと、最後のセルを残して前へ広げる
    sel.extend_to(s, p(0, 0), None);
    assert_eq!(sel.text(s), "01234567");
}

#[test]
fn extend_to_with_a_side_keeps_the_far_end() {
    let s = &screen(2, 20, "0123456789");
    let mut sel = Selection::new();
    sel.start(s, SelectionKind::Cell, p(0, 2), Some(CellSide::Left));
    sel.extend(s, p(0, 4), Some(CellSide::Right));
    assert_eq!(sel.text(s), "234");
    sel.extend_to(s, p(0, 7), Some(CellSide::Right));
    assert_eq!(sel.text(s), "234567");
    sel.extend_to(s, p(0, 0), Some(CellSide::Left));
    assert_eq!(sel.text(s), "01234567");
}

#[test]
fn extend_to_before_a_selection_that_ends_at_the_head_of_a_row() {
    let s = &screen(3, 10, "0123456789abcdefghij");
    let mut sel = Selection::new();
    // 字の切れ目で選ぶと、終わりが次の行の頭（列 0）になる
    sel.start(s, SelectionKind::Cell, p(0, 5), Some(CellSide::Left));
    sel.extend(s, p(1, 0), Some(CellSide::Left));
    assert_eq!(range(&sel, s), Some((p(0, 5), p(1, 0))));
    assert_eq!(sel.text(s), "56789");
    // 左右の無い Shift を押したクリックで前へ広げても、終わりは動かない
    sel.extend_to(s, p(0, 2), None);
    assert_eq!(sel.text(s), "23456789");
}

#[test]
fn extend_to_without_a_selection_starts_one() {
    let s = &screen(2, 20, "0123456789");
    let mut sel = Selection::new();
    sel.extend_to(s, p(0, 2), None);
    assert_eq!(sel.range(s), None);
    sel.extend(s, p(0, 4), None);
    assert_eq!(sel.text(s), "234");
}

#[test]
fn select_all_and_clear() {
    let s = &screen(3, 10, "ab\r\ncd");
    let mut sel = Selection::new();
    sel.select_all(s);
    assert_eq!(range(&sel, s), Some((p(0, 0), p(2, 10))));
    assert_eq!(sel.text(s), "ab\ncd\n");
    sel.clear();
    assert_eq!(sel.range(s), None);
}

#[test]
fn positions_outside_the_screen_are_clamped() {
    let s = &screen(2, 5, "ab\r\ncd");
    let mut sel = Selection::new();
    drag(&mut sel, s, p(0, 0), p(99, 99));
    assert_eq!(range(&sel, s), Some((p(0, 0), p(1, 5))));
}

#[test]
fn columns_in_row_gives_the_columns_of_each_row() {
    let s = &screen(4, 10, "0123456789abcdefghijklm");
    let mut sel = Selection::new();
    drag(&mut sel, s, p(0, 1), p(2, 2));
    assert_eq!(sel.columns_in_row(s, 0), Some((1, 10)));
    assert_eq!(sel.columns_in_row(s, 1), Some((0, 10)));
    assert_eq!(sel.columns_in_row(s, 2), Some((0, 3)));
    assert_eq!(sel.columns_in_row(s, 3), None);
    sel.clear();
    assert_eq!(sel.columns_in_row(s, 0), None);
}

#[test]
fn selection_follows_the_lines_as_the_scrollback_grows() {
    let mut t = term(3, 10, 100, &lines("row", 8));
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(1, 3));
    assert_eq!(sel.text(t.screen()), "row0\nrow1");
    t.write(b"\r\nrow8\r\nrow9");
    sel.sync(t.screen());
    assert_eq!(sel.text(t.screen()), "row0\nrow1");
    let r = sel.range(t.screen()).unwrap();
    assert_eq!((r.start, r.end), (p(0, 0), p(1, 4)));
}

#[test]
fn lines_dropped_from_the_scrollback_shrink_then_remove_the_selection() {
    // スクロールバックは r1 r2 r3、画面は r4 r5
    let mut t = term(2, 10, 3, &lines("r", 6));
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(1, 1));
    assert_eq!(sel.text(t.screen()), "r1\nr2");
    // r1 が捨てられる: 残った先頭まで切り詰める
    t.write(b"\r\nr6");
    sel.sync(t.screen());
    assert_eq!(sel.text(t.screen()), "r2");
    let r = sel.range(t.screen()).unwrap();
    assert_eq!((r.start, r.end), (p(0, 0), p(0, 2)));
    // r2 も捨てられる: 選択は無くなる
    t.write(b"\r\nr7");
    sel.sync(t.screen());
    assert_eq!(sel.range(t.screen()), None);
    assert_eq!(sel.text(t.screen()), "");
    assert_eq!(sel.columns_in_row(t.screen(), 0), None);
}

#[test]
fn a_selection_whose_start_was_dropped_starts_at_the_first_remaining_line() {
    let mut t = term(2, 10, 3, &lines("r", 6));
    let mut sel = Selection::new();
    // r1 の途中から r3 まで
    drag(&mut sel, t.screen(), p(0, 1), p(2, 1));
    assert_eq!(sel.text(t.screen()), "1\nr2\nr3");
    t.write(b"\r\nr6");
    let r = sel.range(t.screen()).unwrap();
    assert_eq!((r.start, r.end), (p(0, 0), p(1, 2)));
    assert_eq!(sel.text(t.screen()), "r2\nr3");
}

#[test]
fn word_and_line_selections_are_trimmed_too() {
    let mut t = term(2, 10, 3, &lines("r", 6));
    let mut sel = Selection::new();
    sel.start(t.screen(), SelectionKind::Line, p(0, 0), None);
    sel.extend(t.screen(), p(1, 0), None);
    assert_eq!(sel.text(t.screen()), "r1\nr2");
    t.write(b"\r\nr6");
    assert_eq!(sel.text(t.screen()), "r2");
    sel.start(t.screen(), SelectionKind::Word, p(0, 0), None);
    assert_eq!(sel.text(t.screen()), "r2");
    t.write(b"\r\nr7");
    assert_eq!(sel.range(t.screen()), None);
}

/// 代替画面とスクロールバックの無い主画面でも、行送りで動いた字についていき、画面から出たら消える。
#[test]
fn the_selection_follows_the_text_without_scrollback() {
    for (scrollback, alt) in [(0, ""), (100, "\x1b[?1049h\x1b[H")] {
        let mut t = term(3, 10, scrollback, &format!("{alt}one\r\ntwo\r\nthree"));
        let mut sel = Selection::new();
        drag(&mut sel, t.screen(), p(1, 0), p(1, 2));
        assert_eq!(sel.text(t.screen()), "two");
        t.write(b"\r\nfour");
        assert_eq!(sel.text(t.screen()), "two");
        assert_eq!(sel.range(t.screen()).unwrap().start, p(0, 0));
        t.write(b"\r\nfive");
        assert_eq!(sel.range(t.screen()), None);
        // スクロール範囲の下にある行は動かないので、その行の選択も動かない
        let mut t = term(3, 10, scrollback, &format!("{alt}one\r\ntwo\r\nstatus"));
        drag(&mut sel, t.screen(), p(2, 0), p(2, 5));
        t.write(b"\x1b[1;2r\x1b[2;1H\n\n\n\n\n");
        assert_eq!(sel.text(t.screen()), "status");
    }
}

/// スクロール範囲の下に動かない行があるとき、その行の上の端はその行に、動いた字の上の端は字に付いたままになる。
/// 書き込みの間に範囲が変わっても、呼ぶのが遅れても同じ。
#[test]
fn ends_on_fixed_rows_stay_while_ends_on_scrolled_text_follow_it() {
    for (scrollback, alt) in [(100, ""), (1, ""), (0, ""), (100, "\x1b[?1049h\x1b[H")] {
        for sync in [true, false] {
            let mut t = term(
                4,
                10,
                scrollback,
                &format!("{alt}one\r\ntwo\r\nthree\r\nSTATUS"),
            );
            let (mut across, mut fixed) = (Selection::new(), Selection::new());
            drag(&mut across, t.screen(), p(2, 0), p(3, 5));
            drag(&mut fixed, t.screen(), p(3, 0), p(3, 5));
            for (output, text, rows) in [
                ("\x1b[1;3r\x1b[3;1H\r\nfour", "three\nfour\nSTATUS", 3),
                (
                    "\x1b[1;2r\x1b[2;1H\r\nx\x1b[1;3r\x1b[3;1H\r\nfive",
                    "x\nfour\nfive\nSTATUS",
                    4,
                ),
            ] {
                t.write(output.as_bytes());
                let s = t.screen();
                if sync {
                    across.sync(s);
                    fixed.sync(s);
                }
                let top = s.scrollback_len();
                assert_eq!(fixed.text(s), "STATUS");
                assert_eq!(range(&fixed, s), Some((p(top + 3, 0), p(top + 3, 6))));
                if rows == 3 {
                    assert_eq!(across.text(s), text);
                }
                // 画面から出た行は、残った先頭まで切り詰める
                let highlighted = (0..4)
                    .filter(|&y| across.columns_in_row(s, top + y).is_some())
                    .count();
                assert_eq!(highlighted, rows);
            }
        }
    }
}

/// スクロールバックの行を、動かない行の上に戻したら（kitty の unscrolling）、行の順が入れ替わるので、選択は消える。
#[test]
fn unscrolling_above_fixed_rows_clears_the_selection() {
    let mut t = term(3, 10, 100, "a\r\nb\r\nc\r\nd\r\ne");
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(4, 0), p(4, 1));
    t.write(b"\x1b[1;2r\x1b[1+T");
    assert_eq!(sel.range(t.screen()), None);
}

/// プログラムが初期状態に戻したら（RIS）、選択は消える。
#[test]
fn ris_clears_the_selection() {
    let mut t = term(3, 10, 100, "secret");
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(0, 3));
    t.write(b"\x1bcnew text");
    sel.sync(t.screen());
    assert_eq!(sel.range(t.screen()), None);
}

/// 1 回の書き込みで代替画面を出て入り直したら、中身は新しいので、代替画面の選択は消える。
#[test]
fn reopening_the_alternate_screen_in_one_write_clears_the_selection() {
    let mut t = term(4, 10, 100, "\x1b[?1049habc");
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(0, 2));
    t.write(b"\x1b[?1049l\x1b[?1049hxyz");
    sel.sync(t.screen());
    assert_eq!(sel.range(t.screen()), None);
    // 入り直す前と後に、下に動かない行を残した行送りがあり、入り直した後に画面全体を消しても同じ
    let mut t = term(4, 10, 100, "\x1b[?1049h\x1b[1;2r\x1b[2;1Habc\n");
    drag(&mut sel, t.screen(), p(0, 0), p(0, 2));
    sel.sync(t.screen());
    t.write(b"\x1b[?1049l\x1b[?1049h\x1b[H\x1b[2J\x1b[1;2r\x1b[2;1H\n\x1b[1;3r\x1b[3;1H\n\n");
    sel.sync(t.screen());
    assert_eq!(sel.range(t.screen()), None);
}

/// 代替画面に入って主画面に戻るだけなら、主画面の字は変わらないので、選択は残る。
#[test]
fn visiting_the_alternate_screen_in_one_write_keeps_the_main_selection() {
    let mut t = term(3, 10, 100, "hello");
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(0, 3));
    t.write(b"\x1b[?1049halt\x1b[?1049l");
    sel.sync(t.screen());
    assert_eq!(sel.text(t.screen()), "hell");
}

#[test]
fn resize_clears_the_selection_and_resizing_back_does_not_restore_it() {
    let mut t = term(3, 10, 100, "hello");
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(0, 3));
    assert_eq!(sel.text(t.screen()), "hell");
    t.resize(3, 12);
    sel.sync(t.screen());
    assert_eq!(sel.range(t.screen()), None);
    // 元の大きさに戻しても、消えたまま
    t.resize(3, 10);
    sel.sync(t.screen());
    assert_eq!(sel.range(t.screen()), None);
    // 行の数だけの変更でも消える
    drag(&mut sel, t.screen(), p(0, 0), p(0, 3));
    t.resize(5, 10);
    sel.sync(t.screen());
    assert_eq!(sel.range(t.screen()), None);
}

#[test]
fn reads_give_nothing_while_the_size_differs_even_without_sync() {
    let mut t = term(3, 10, 100, "hello");
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(0, 3));
    t.resize(3, 12);
    assert_eq!(sel.range(t.screen()), None);
    assert_eq!(sel.text(t.screen()), "");
    // 広げる操作も、先に行の並びを確かめるので、消えた選択を広げない
    sel.extend(t.screen(), p(0, 4), None);
    t.resize(3, 10);
    assert_eq!(sel.range(t.screen()), None);
}

#[test]
fn resize_to_the_same_size_keeps_the_selection() {
    let mut t = term(3, 10, 100, "hello");
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(0, 3));
    t.resize(3, 10);
    sel.sync(t.screen());
    assert_eq!(sel.text(t.screen()), "hell");
}

#[test]
fn switching_screens_clears_the_selection() {
    let mut t = term(3, 10, 100, "hello");
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(0, 3));
    t.write(b"\x1b[?1049h");
    sel.sync(t.screen());
    assert_eq!(sel.range(t.screen()), None);
    t.write(b"\x1b[Halt");
    sel.sync(t.screen());
    drag(&mut sel, t.screen(), p(0, 0), p(0, 2));
    assert_eq!(sel.text(t.screen()), "alt");
    // 主画面に戻ると、代替画面で選んだものは消える。主画面で前に選んだものも戻らない
    t.write(b"\x1b[?1049l");
    sel.sync(t.screen());
    assert_eq!(sel.range(t.screen()), None);
}

#[test]
fn two_views_of_one_terminal_keep_separate_selections() {
    let mut t = term(2, 10, 3, &lines("r", 6));
    let mut first = Selection::new();
    let mut second = Selection::new();
    second.set_word_separators(" r");
    drag(&mut first, t.screen(), p(0, 0), p(1, 1));
    assert_eq!(second.range(t.screen()), None);
    second.start(
        t.screen(),
        SelectionKind::Word,
        p(3, 1),
        Some(CellSide::Left),
    );
    assert_eq!(first.text(t.screen()), "r1\nr2");
    assert_eq!(second.text(t.screen()), "4");
    // 片方を消しても、もう片方は残る
    first.clear();
    assert_eq!(second.text(t.screen()), "4");
    drag(&mut first, t.screen(), p(0, 0), p(1, 1));
    // 履歴から行が捨てられると、それぞれが自分の範囲を補正する
    t.write(b"\r\nr6\r\nr7");
    first.sync(t.screen());
    second.sync(t.screen());
    assert_eq!(first.range(t.screen()), None);
    assert_eq!(second.text(t.screen()), "4");
    let r = second.range(t.screen()).unwrap();
    assert_eq!((r.start, r.end), (p(1, 1), p(1, 2)));
}

/// 画面全体を消したら（`clear` や Ctrl+L）、消した字にかかっていた選択は消え、同じ所に書いた字も選ばない。
#[test]
fn erasing_the_whole_screen_clears_the_selection_on_it() {
    for erase in [
        "\x1b[H\x1b[2J\x1b[3J", // clear（xterm-256color）
        "\x1b[3J\x1b[H\x1b[2J", // macOS の clear
        "\x1b[H\x1b[2J",        // Ctrl+L
        "\x1b[H\x1b[J",         // Ctrl+L（カーソルから下を消す形）
    ] {
        for scrolled in [0, 5] {
            let mut t = term(3, 10, 100, &lines("line", 3 + scrolled));
            let mut sel = Selection::new();
            drag(&mut sel, t.screen(), p(scrolled + 1, 0), p(scrolled + 2, 3));
            t.write(erase.as_bytes());
            assert_eq!(sel.range(t.screen()), None, "{erase:?}, {scrolled}");
            t.write(b"$ next\r\n$ next\r\n$ next");
            sel.sync(t.screen());
            assert_eq!(sel.range(t.screen()), None, "{erase:?}, {scrolled}");
        }
    }
}

/// 画面を消しても、履歴に残っている字の選択は残る。消した所にかかる選択は、全部消える。
#[test]
fn erasing_the_whole_screen_keeps_a_selection_in_the_scrollback() {
    let mut t = term(3, 10, 100, &lines("line", 6));
    let (mut above, mut across) = (Selection::new(), Selection::new());
    drag(&mut above, t.screen(), p(1, 0), p(2, 4));
    drag(&mut across, t.screen(), p(1, 0), p(3, 4));
    t.write(b"\x1b[H\x1b[2J");
    assert_eq!(above.text(t.screen()), "line1\nline2");
    assert_eq!(across.range(t.screen()), None);
}

/// 字の切れ目で選び、画面の一番上の行の頭で終わる選択は、画面の字を含まないので残る。
#[test]
fn erasing_the_whole_screen_keeps_a_selection_that_ends_at_its_top_left() {
    let mut t = term(3, 10, 100, &lines("line", 6));
    let mut sel = Selection::new();
    let left = Some(CellSide::Left);
    sel.start(t.screen(), SelectionKind::Cell, p(1, 0), left);
    sel.extend(t.screen(), p(3, 0), left);
    let before = sel.text(t.screen());
    t.write(b"\x1b[H\x1b[2J");
    assert_eq!(sel.text(t.screen()), before);
    assert!(before.starts_with("line1\nline2"));
}

/// 1 回の書き込みで、消す・送る・もう一度消すが続いても、最初に消された字の選択は残らない。
#[test]
fn an_earlier_erase_in_the_same_write_clears_the_selection() {
    let mut t = term(3, 10, 100, "gone");
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(0, 3));
    t.write(b"\x1b[H\x1b[2Jnext\x1b[3;1H\r\n\x1b[2J");
    sel.sync(t.screen());
    assert_eq!(sel.range(t.screen()), None);
}

/// スクロールバックの行を画面に戻してから消したら、戻した行の選択も消える。
#[test]
fn erasing_text_brought_back_from_the_scrollback_clears_the_selection() {
    let mut t = term(3, 10, 100, &lines("line", 6));
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(2, 0), p(2, 4));
    t.write(b"\x1b[2J\x1b[1+T\x1b[H\x1b[2Jnext");
    sel.sync(t.screen());
    assert_eq!(sel.range(t.screen()), None);
}

/// 画面の字を履歴へ移してから消す形（ED 22）では、選択は字に付いて履歴へ移る。
#[test]
fn a_selection_follows_the_text_moved_to_the_scrollback_before_erasing() {
    let mut t = term(3, 10, 100, &lines("line", 3));
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(1, 4));
    t.write(b"\x1b[22J");
    assert_eq!(sel.text(t.screen()), "line0\nline1");
}

/// 画面の一部だけを消したときと、消した後に選んだものは、消えない。
#[test]
fn erasing_a_part_of_the_screen_keeps_the_selection() {
    let mut t = term(3, 10, 100, "\x1b[2Jhead\r\nbody");
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(0, 0), p(0, 3));
    t.write(b"\x1b[2;1H\x1b[J\x1b[K\x1b[1;1H\x1b[1J");
    sel.sync(t.screen());
    assert!(sel.is_active(t.screen()));
}

/// 消した後に、スクロールバックから戻した行が下に残ったまま上の行が送られても、消されていない字の選択は残る。
#[test]
fn a_later_scroll_above_the_selection_does_not_count_as_erasing_it() {
    let mut t = term(3, 10, 100, &lines("line", 6));
    let mut sel = Selection::new();
    drag(&mut sel, t.screen(), p(2, 0), p(2, 4));
    t.write(b"\x1b[2J\x1b[3+T\x1b[1;2r\x1b[2;1H\r\n");
    sel.sync(t.screen());
    assert_eq!(sel.text(t.screen()), "line2");
}
