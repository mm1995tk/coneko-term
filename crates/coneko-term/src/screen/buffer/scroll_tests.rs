//! 範囲の送り（[`super::scroll`]）が、1 行ずつ動かす参照の実装（[`super::scroll_reference`]）と同じ
//! 結果（行の中身・dirty の印・捨てた行の数・カーソル）になるか。まとめて動かす処理と 1 行ずつの処理を比べる。

use super::scroll_reference::*;
use super::*;

/// 基本操作を、すべての状態・範囲・行数で、参照の実装と比べる。
fn check(
    name: &str,
    new: impl Fn(&mut Buffer, usize, usize, usize, &Attrs),
    reference: impl Fn(&mut Buffer, usize, usize, usize, &Attrs),
) {
    let pen = pen();
    for (max, lines, base) in states() {
        for (top, bottom) in regions() {
            for n in counts(bottom - top + 1) {
                let mut a = base.clone();
                let mut b = base.clone();
                new(&mut a, top, bottom, n, &pen);
                reference(&mut b, top, bottom, n, &pen);
                assert_eq!(
                    state(&a),
                    state(&b),
                    "{name}: scrollback {max}, {lines} lines, region {top}..={bottom}, n {n}"
                );
            }
        }
    }
}

#[test]
fn the_states_have_text_that_crosses_the_edge_of_the_scrollback() {
    // 試す状態に、スクロールバックの最後の行と画面の 1 行目にまたがる字が本当にあるか
    let b = filled(40, 3 * ROWS);
    let last = b.lines.len() - ROWS - 1;
    assert!(b.lines[last].sized && b.lines[last + 1].sized);
    assert!(b.lines.iter().any(|l| !l.placements.is_empty()));
    assert!(b.lines.iter().any(|l| l.wrapped));
}

#[test]
fn scroll_up_keeping_lines_is_line_by_line() {
    // LF・IND（範囲の下端で）、CSI 22 J、大きさを変えた字の行送り。上端が 0 ならスクロールバックに残す
    check(
        "scroll up",
        |b, t, bt, n, p| b.scroll_up(t, bt, n, p),
        |b, t, bt, n, p| ref_scroll_up(b, t, bt, n, p, t == 0),
    );
}

#[test]
fn scroll_up_discarding_lines_is_line_by_line() {
    // SU、DL（上端がカーソルの行）
    check(
        "scroll up discard",
        |b, t, bt, n, p| b.scroll_up_discard(t, bt, n, p),
        |b, t, bt, n, p| ref_scroll_up(b, t, bt, n, p, false),
    );
}

#[test]
fn scroll_down_is_line_by_line() {
    // SD、RI（範囲の上端で）、IL（上端がカーソルの行）
    check(
        "scroll down",
        |b, t, bt, n, p| b.scroll_down(t, bt, n, p),
        ref_scroll_down,
    );
}

#[test]
fn unscroll_is_line_by_line() {
    // CSI n + T
    check(
        "unscroll",
        |b, t, bt, n, p| b.unscroll(t, bt, n, p),
        ref_unscroll,
    );
}

#[test]
fn text_across_the_edge_of_the_scrollback_stays_when_lines_go_up() {
    // 上端が 0 の範囲を送っても、スクロールバックの最後の行と画面の 1 行目の境は切れない
    let pen = pen();
    let base = filled(40, 3 * ROWS);
    let crossing = |b: &Buffer| {
        b.lines
            .iter()
            .flat_map(|l| l.cells.iter())
            .filter(|c| matches!(&c.content, Content::Sized { block, .. } if &*block.text == "T"))
            .count()
    };
    let before = crossing(&base);
    assert_eq!(before, 9);
    // LF（範囲の下端で）、CSI 22 J（画面全体）、CSI n + T
    for (name, op) in [("line feed", 0), ("move to scrollback", 1), ("unscroll", 2)] {
        for n in 1..=ROWS {
            let mut a = base.clone();
            let mut b = base.clone();
            match op {
                0 => {
                    a.scroll_up(0, ROWS - 1, n, &pen);
                    ref_scroll_up(&mut b, 0, ROWS - 1, n, &pen, true);
                }
                1 => {
                    a.scroll_up(0, ROWS - 1, ROWS, &pen);
                    ref_scroll_up(&mut b, 0, ROWS - 1, ROWS, &pen, true);
                }
                _ => {
                    a.unscroll(0, ROWS - 1, n, &pen);
                    ref_unscroll(&mut b, 0, ROWS - 1, n, &pen);
                }
            }
            assert_eq!(state(&a), state(&b), "{name}, n {n}");
            if op < 2 {
                assert_eq!(crossing(&a), before, "{name}, n {n}");
            }
        }
    }
}

#[test]
fn operations_over_blank_runs_are_line_by_line() {
    // スクロールバックに空の行の並びがあっても、並びを全部本物の行にしてから 1 行ずつ動かしたのと同じ
    let pen = pen();
    for (what, _, base, reference) in blank_run_states() {
        for (top, bottom) in regions() {
            for n in counts(bottom - top + 1) {
                let ops: [(&str, Op); 4] = [
                    ("scroll up", |b, t, bt, n, p| b.scroll_up(t, bt, n, p)),
                    ("scroll up discard", |b, t, bt, n, p| {
                        b.scroll_up_discard(t, bt, n, p)
                    }),
                    ("scroll down", |b, t, bt, n, p| b.scroll_down(t, bt, n, p)),
                    ("unscroll", |b, t, bt, n, p| b.unscroll(t, bt, n, p)),
                ];
                let refs: [Op; 4] = [
                    |b, t, bt, n, p| ref_scroll_up(b, t, bt, n, p, t == 0),
                    |b, t, bt, n, p| ref_scroll_up(b, t, bt, n, p, false),
                    ref_scroll_down,
                    ref_unscroll,
                ];
                for ((name, op), r) in ops.into_iter().zip(refs) {
                    let mut a = base.clone();
                    let mut b = reference.clone();
                    op(&mut a, top, bottom, n, &pen);
                    r(&mut b, top, bottom, n, &pen);
                    assert_eq!(
                        state(&a),
                        state(&b),
                        "{name}: {what}, region {top}..={bottom}, n {n}"
                    );
                }
            }
        }
        let mut a = base.clone();
        let mut b = reference.clone();
        a.clear_scrollback();
        b.clear_scrollback();
        assert_eq!(state(&a), state(&b), "clear scrollback: {what}");
        assert_eq!(a.gap_count(), 0);
    }
}
