//! カーソルを下げる画像の配置（kitty graphics の `a=p`・`a=T`）の行送り。

use super::{Pending, Terminal};
use crate::screen::Screen;

const IMAGE: &[u8] = b"\x1b_Ga=t,f=32,s=1,v=1,i=1,q=2;AAAAAA==\x1b\\";

fn place(cols: usize, rows: usize) -> Vec<u8> {
    format!("\x1b_Ga=p,i=1,c={cols},r={rows},q=2\x1b\\").into_bytes()
}

/// 同じ配置を、カーソルを動かさずに置いてから、IND を `rows - 1` 回して、カーソルを `cols` 右へ。
fn place_then_index(cols: usize, rows: usize) -> Vec<u8> {
    let mut v = format!("\x1b_Ga=p,i=1,c={cols},r={rows},C=1,q=2\x1b\\").into_bytes();
    v.extend(b"\x1bD".repeat(rows - 1));
    v.extend(format!("\x1b[{cols}C").into_bytes());
    v
}

fn term(rows: usize, cols: usize, scrollback: usize) -> Terminal {
    let mut t = Terminal::with_screen(Screen::with_scrollback(rows, cols, scrollback));
    t.write(IMAGE);
    for i in 0..rows + 3 {
        t.write(format!("line {i}\r\n").as_bytes());
    }
    t.write("\x1b]66;s=2;W\x07あ".as_bytes());
    t
}

/// 画面とスクロールバック（配置を含む）・捨てた行の数・カーソル。
fn outcome(t: &Terminal) -> (Vec<u8>, u64, (usize, usize, bool), bool) {
    let s = t.screen();
    let c = s.cursor();
    (
        t.serialize(usize::MAX),
        s.scrollback_trimmed(),
        (c.x, c.y, c.pending_wrap),
        t.write_pending(),
    )
}

/// 配置を読み終えた所（ST の ESC）で止める（行送りは残す）。ST の残りの 1 バイトは、
/// [`step`] と [`finish`] が渡す。
fn start_placing(t: &mut Terminal, input: &[u8]) {
    assert!(input.ends_with(b"\x1b\\"));
    let (head, last) = input.split_at(input.len() - 2);
    t.write(head);
    assert_eq!(t.write_budgeted(last, 0), 1);
    assert!(t.write_pending());
}

/// 残りを 1 歩進める（ST の残りは、残りが無くなるまで読まれない）。
fn step(t: &mut Terminal) {
    if !t.write_pending() {
        return;
    }
    assert_eq!(t.write_budgeted(b"\\", 0), 0);
}

fn finish(t: &mut Terminal) {
    t.write(b"\\");
    assert!(!t.write_pending());
}

fn write_all(t: &mut Terminal, input: &[u8], budget: u64) {
    let mut rest = input;
    while !rest.is_empty() || t.write_pending() {
        let n = t.write_budgeted(rest, budget);
        rest = &rest[n..];
    }
}

#[test]
fn placement_feeds_lines_like_index() {
    for (rows, cols, scrollback) in [(6, 10, 0), (6, 10, 3), (6, 10, 40), (12, 20, 1000)] {
        for region in [
            "",
            "\x1b[2;5r\x1b[4;3H",
            "\x1b[1;4r\x1b[2;3H",
            "\x1b[2;4r\x1b[6;2H",
        ] {
            for r in [1, 2, rows - 1, rows, rows + 1, rows + scrollback + 2, 3000] {
                let mut expected = term(rows, cols, scrollback);
                expected.write(region.as_bytes());
                expected.write(&place_then_index(2, r));
                for budget in [0, 50, u64::MAX] {
                    let mut t = term(rows, cols, scrollback);
                    t.write(region.as_bytes());
                    write_all(&mut t, &place(2, r), budget);
                    assert_eq!(
                        outcome(&t),
                        outcome(&expected),
                        "{rows}x{cols}, scrollback {scrollback}, region {region:?}, r {r}, budget {budget}"
                    );
                }
            }
        }
    }
}

#[test]
fn placement_feeds_one_region_at_a_time() {
    let mut t = term(6, 10, 1000);
    t.write(b"\x1b[6;1H");
    start_placing(&mut t, &place(1, 500));
    let mut steps = 0;
    while t.write_pending() {
        let before = t.screen().scrollback_trimmed() + t.screen().scrollback_len() as u64;
        step(&mut t);
        let after = t.screen().scrollback_trimmed() + t.screen().scrollback_len() as u64;
        assert!(after - before <= 6, "{before} -> {after}");
        steps += 1;
    }
    assert!(steps >= 499 / 6);
    finish(&mut t);
}

/// 途中で大きさを変えたら、残りは、新しい大きさの画面で IND を残りの回数したのと同じ。
#[test]
fn resize_in_the_middle_feeds_the_rest_on_the_new_screen() {
    let mut checked = 0;
    for (region, scrollback) in [
        ("", 5),
        ("", 1000),
        ("\x1b[1;4r\x1b[4;1H", 5),
        ("\x1b[2;5r\x1b[5;1H", 0),
    ] {
        for (rows, cols) in [(4, 10), (9, 10), (6, 7), (10, 14)] {
            for stop in [1, 2, 4, 10] {
                let start = |t: &mut Terminal| {
                    t.write(region.as_bytes());
                    start_placing(t, &place(3, 200));
                    for _ in 0..stop {
                        step(t);
                    }
                };
                let mut a = term(8, 12, scrollback);
                start(&mut a);
                let mut b = term(8, 12, scrollback);
                start(&mut b);
                let Some(Pending::Feed(feed)) = b.state.pending.take() else {
                    // 打ち切りまで送り終えた
                    assert!(!a.write_pending());
                    continue;
                };
                checked += 1;
                a.resize(rows, cols);
                finish(&mut a);
                b.resize(rows, cols);
                finish(&mut b);
                b.write(&b"\x1bD".repeat(feed.left));
                assert_eq!(
                    outcome(&a),
                    outcome(&b),
                    "region {region:?}, scrollback {scrollback}, {rows}x{cols}, after {stop} steps"
                );
            }
        }
    }
    assert!(checked >= 24, "{checked}");
}

#[test]
fn reset_drops_the_lines_left_to_feed() {
    let mut t = term(6, 10, 100);
    start_placing(&mut t, &place(1, 500));
    t.reset();
    assert!(!t.write_pending());
}

/// 配置 1 つの仕事量の合計は、画面とスクロールバックの大きさで決まり、配置の行数では増えない。
#[test]
fn work_of_one_placement_does_not_grow_with_its_rows() {
    let total = |r: usize| {
        let mut t = term(24, 80, 100);
        t.write(&place(1, r));
        t.work_spent()
    };
    let (half, full) = (total(5000), total(10_000));
    assert!(full <= half + 64, "{half} -> {full}");
    // 送る行（画面とスクロールバック）ぶん
    assert!(full < (24 + 100) as u64 * 80, "{full}");
}
