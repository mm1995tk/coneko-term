//! 制御文字（C0）の検査。

use super::*;
use coneko_term::Event;

/// BEL は字を書かずにベルのイベントになり、イベントは一度取り出すと消える。
#[test]
fn bell_becomes_event() {
    let mut t = term(3, 10);
    w(&mut t, "a\x07b");
    assert_eq!(t.take_events(), vec![Event::Bell]);
    assert!(t.take_events().is_empty());
    assert_eq!(text(&t, 0), "ab");
}

/// BS・HT・CR は列を、VT・FF・LF は列を変えずに行を動かす。
#[test]
fn bs_ht_lf_vt_ff_cr() {
    let mut t = term(5, 20);
    w(&mut t, "abc\x08X");
    assert_eq!(text(&t, 0), "abX");
    w(&mut t, "\r\t1");
    assert_eq!(text(&t, 0), "abX     1");
    // LF は列を変えない
    w(&mut t, "\x0b");
    assert_eq!(pos(&t), (9, 1));
    w(&mut t, "\x0c");
    assert_eq!(pos(&t), (9, 2));
    w(&mut t, "\n");
    assert_eq!(pos(&t), (9, 3));
    w(&mut t, "\r");
    assert_eq!(pos(&t), (0, 3));
}

/// 最下行での LF は画面をスクロールし、押し出した行をスクロールバックに入れる。
#[test]
fn lf_at_bottom_scrolls() {
    let mut t = term(2, 5);
    w(&mut t, "a\r\nb\r\nc");
    assert_eq!(lines(&t), vec!["b", "c"]);
    assert_eq!(t.screen().scrollback_len(), 1);
}
