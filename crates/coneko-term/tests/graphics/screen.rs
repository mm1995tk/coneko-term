//! 置いた画像と画面の操作の連携の検査。
//!
//! スクロール・行の挿入と削除・消去・代替画面・RIS・大きさの変更による組み直しといった
//! 画面の操作に、配置が字と同じように付いて動くか、消えるかを確かめる。

use super::*;
use coneko_term::screen::Screen;

#[test]
fn placements_scroll_with_the_text() {
    let mut t = Terminal::new(4, 20);
    send_big(&mut t, "a=T,i=1,C=1");
    t.write(b"\x1b[4;1H\n\n");
    // 2 行上へ。スクロールバックの中は負の行
    assert_eq!(spots(&t), [(-2, 0, 1, 0)]);
    assert_eq!(t.screen().scrollback_len(), 2);
    // スクロールバックから出ると消える
    let mut s = Screen::with_scrollback(4, 20, 1);
    s.print('x');
    let mut t = Terminal::with_screen(s);
    send_big(&mut t, "a=T,i=1,C=1");
    t.write(b"\x1b[4;1H\n\n");
    assert!(t.placements().is_empty());
    assert!(t.image(1).is_some());
}

#[test]
fn insert_and_delete_lines_move_placements() {
    let mut t = Terminal::new(6, 20);
    t.write(b"\x1b[3;1H");
    send_big(&mut t, "a=T,i=1,C=1");
    t.write(b"\x1b[1;1H\x1b[2L");
    assert_eq!(spots(&t), [(4, 0, 1, 0)]);
    t.write(b"\x1b[1;1H\x1b[3M");
    assert_eq!(spots(&t), [(1, 0, 1, 0)]);
    t.write(b"\x1b[2;1H\x1b[M");
    assert!(t.placements().is_empty());
}

#[test]
fn clearing_the_screen_removes_visible_placements() {
    let mut t = Terminal::new(4, 20);
    send_big(&mut t, "a=T,i=1,C=1");
    // ED 0・EL は消さない
    t.write(b"\x1b[1;1H\x1b[K\x1b[J");
    assert_eq!(t.placements().len(), 1);
    t.write(b"\x1b[2J");
    assert!(t.placements().is_empty());
    assert!(t.image(1).is_some());
}

#[test]
fn clearing_scrollback_removes_placements_in_it() {
    let mut t = Terminal::new(2, 20);
    send_big(&mut t, "a=T,i=1,C=1");
    t.write(b"\x1b[2;1H\n\n");
    assert_eq!(spots(&t), [(-2, 0, 1, 0)]);
    t.write(b"\x1b[3J");
    assert!(t.placements().is_empty());
}

#[test]
fn alternate_screen_has_its_own_placements() {
    let mut t = Terminal::new(5, 20);
    send_big(&mut t, "a=T,i=1,C=1");
    t.write(b"\x1b[?1049h");
    assert!(t.placements().is_empty());
    send_big(&mut t, "a=T,i=2,C=1");
    assert_eq!(spots(&t), [(0, 0, 2, 0)]);
    t.write(b"\x1b[?1049l");
    assert_eq!(spots(&t), [(0, 0, 1, 0)]);
    t.write(b"\x1b[?1049h");
    assert!(t.placements().is_empty());
}

#[test]
fn full_reset_removes_everything() {
    let mut t = Terminal::new(5, 20);
    send_big(&mut t, "a=T,i=1,C=1");
    t.write(b"\x1bc");
    assert!(t.placements().is_empty());
    assert!(t.image(1).is_none());
}

#[test]
fn placements_follow_reflow() {
    let mut t = Terminal::new(4, 10);
    t.write(b"abcdefgh");
    send_big(&mut t, "a=T,i=1,C=1");
    assert_eq!(spots(&t), [(0, 8, 1, 0)]);
    t.resize(4, 5);
    // 8 列目の字（i）は 2 行目の 4 列目へ
    assert_eq!(spots(&t), [(1, 3, 1, 0)]);
    t.resize(4, 10);
    assert_eq!(spots(&t), [(0, 8, 1, 0)]);
    // 代替画面は組み直さず、はみ出した列の配置を捨てる
    t.write(b"\x1b[?1049h");
    t.write(b"\x1b[1;9H");
    send_big(&mut t, "a=T,i=2,C=1");
    t.resize(4, 5);
    assert!(t.placements().is_empty());
}
