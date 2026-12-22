//! 選択の状態（`coneko_term::screen::selection::Selection`）を、公開 API から確かめる結合テスト。
//!
//! 履歴から行が捨てられたときの補正、大きさの変更、画面の切り替え、同じ端末を見る複数の
//! ビューが別々に選択を持つ場合を確かめる。入力と期待値は、ブラウザー側のテスト
//! `test/mouse.test.ts` の選択のテストと同じにしてある。

use coneko_term::screen::selection::{CellSide, Pos, Selection, SelectionKind};
use coneko_term::screen::Screen;
use coneko_term::Terminal;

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
