//! 端末の返答（DSR・DA）と、呼ぶ側が送るバイト列（[`Terminal::queue_output`]）の出口の順序を検査する。
//!
//! 返答は問い合わせを読んだ機能が、呼ぶ側の出力はキー入力や貼り付けの機能が出す。どちらも 1 本の列に
//! 出た順に入り、[`Terminal::take_output`] で一度に取り出せることは、出口を共有する複数の機能を通さないと
//! 確かめられない。

use super::*;

#[test]
fn output_is_one_queue_in_order() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b[5n");
    t.queue_output(b"key");
    w(&mut t, "\x1b[c");
    assert_eq!(t.take_output(), b"\x1b[0nkey\x1b[?1;2c");
    assert!(t.take_output().is_empty());
}
