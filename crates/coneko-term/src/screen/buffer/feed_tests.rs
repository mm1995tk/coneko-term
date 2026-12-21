//! 区切って進める行送り（[`super::feed`]）が、IND を 1 行ずつ同じ回数した参照の実装と同じ結果
//! （行の中身・dirty の印・捨てた行の数・カーソル）になるか。1 歩の仕事量が画面の大きさで収まるかも見る。

use super::scroll_reference::*;
use crate::screen::Screen;

#[test]
fn index_n_is_index_repeated_line_by_line() {
    let pen = pen();
    for (max, lines, base) in states() {
        for (top, bottom) in regions() {
            for y in 0..ROWS {
                let height = bottom - top + 1;
                let mut ns = counts(height);
                ns.extend([ROWS + max, ROWS + max + 1, ROWS + max + 7, 200]);
                for n in ns {
                    let mut s = Screen::with_scrollback(ROWS, COLS, max);
                    s.pen = pen;
                    s.primary = base.clone();
                    s.primary.scroll_top = top;
                    s.primary.scroll_bottom = bottom;
                    s.primary.cursor.y = y;
                    s.primary.cursor.x = 3;
                    let mut b = s.primary.clone();
                    s.index_n(n);
                    for _ in 0..n {
                        ref_index(&mut b, &pen);
                    }
                    assert_eq!(
                        state(&s.primary),
                        state(&b),
                        "scrollback {max}, {lines} lines, region {top}..={bottom}, y {y}, n {n}"
                    );
                }
            }
        }
    }
}

#[test]
fn feed_steps_are_bounded_by_the_screen() {
    // 1 歩の仕事は画面の大きさまで。打ち切った後も、IND を同じ回数したのと同じ
    let pen = pen();
    let base = filled(40, 3 * ROWS);
    let mut s = Screen::with_scrollback(ROWS, COLS, 40);
    s.pen = pen;
    s.primary = base.clone();
    s.primary.cursor.y = ROWS - 1;
    let mut b = s.primary.clone();
    let mut feed = s.feed_start(10_000);
    let mut steps = 0;
    while !feed.is_done() {
        s.take_work();
        s.feed_step(&mut feed);
        let work = s.take_work();
        assert!(work <= (2 * ROWS * COLS + 1024) as u64, "{work}");
        steps += 1;
    }
    assert!(steps <= (ROWS + 40) / ROWS + 2, "{steps} steps");
    for _ in 0..10_000 {
        ref_index(&mut b, &pen);
    }
    assert_eq!(state(&s.primary), state(&b));
}

#[test]
fn index_n_over_blank_runs_is_line_by_line() {
    // スクロールバックに空の行の並びがあっても、並びを全部本物の行にしてから IND を同じ回数したのと同じ
    let pen = pen();
    for (what, max, base, reference) in blank_run_states() {
        for (top, bottom) in regions() {
            for n in [1, ROWS, ROWS + max + 1, 200] {
                let mut s = Screen::with_scrollback(ROWS, COLS, max);
                s.pen = pen;
                s.primary = base.clone();
                s.primary.scroll_top = top;
                s.primary.scroll_bottom = bottom;
                s.primary.cursor.y = bottom;
                let mut b = reference.clone();
                b.scroll_top = top;
                b.scroll_bottom = bottom;
                b.cursor.y = bottom;
                s.index_n(n);
                for _ in 0..n {
                    ref_index(&mut b, &pen);
                }
                assert_eq!(
                    state(&s.primary),
                    state(&b),
                    "index {n}: {what}, region {top}..={bottom}"
                );
            }
        }
    }
}

#[test]
fn index_n_split_into_two_is_index_n_at_once() {
    // 行送りを 2 回に分けても（画像の後の行送りが書き込みの途中で区切れたときなど）、1 回でしたのと同じ。
    // 仕事量の合計も、打ち切った後の行数によらない
    let pen = pen();
    for (max, lines, base) in states() {
        for n in [ROWS, ROWS + max + 1, 200] {
            for first in [0, 1, ROWS - 1, n / 2, n] {
                let start = |s: &mut Screen| {
                    s.pen = pen;
                    s.primary = base.clone();
                    s.primary.cursor.y = ROWS - 1;
                };
                let mut whole = Screen::with_scrollback(ROWS, COLS, max);
                start(&mut whole);
                whole.index_n(n);
                let mut split = Screen::with_scrollback(ROWS, COLS, max);
                start(&mut split);
                split.index_n(first);
                split.index_n(n - first);
                assert_eq!(
                    state(&whole.primary),
                    state(&split.primary),
                    "scrollback {max}, {lines} lines, n {n}, first {first}"
                );
            }
        }
        let work = |n: usize| {
            let mut s = Screen::with_scrollback(ROWS, COLS, max);
            s.pen = pen;
            s.primary = base.clone();
            s.primary.cursor.y = ROWS - 1;
            s.take_work();
            s.index_n(n);
            s.take_work()
        };
        assert_eq!(
            work(10_000),
            work(1_000_000),
            "scrollback {max}, {lines} lines"
        );
    }
}
