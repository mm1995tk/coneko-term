//! スクロールの基本操作が、1 行ずつ動かす実装（ここに残した参照の実装）と同じ結果になるか。

use super::*;
use crate::screen::Screen;
use crate::Terminal;

// ---- 参照の実装（1 行ずつ動かす） ----

fn ref_scroll_up(b: &mut Buffer, top: usize, bottom: usize, n: usize, pen: &Attrs, history: bool) {
    let n = n.min(bottom - top + 1);
    let erase = Buffer::erase_attrs(pen);
    for _ in 0..n {
        if history && b.max_scrollback > 0 {
            let at = b.idx(bottom) + 1;
            b.lines.insert(at, Line::blank(b.cols, erase));
            while b.lines.len() > b.rows + b.max_scrollback {
                b.lines.pop_front();
                b.trimmed += 1;
            }
            b.repair_sized_top();
        } else {
            let (t, bt) = (b.idx(top), b.idx(bottom));
            b.lines.remove(t);
            b.lines.insert(bt, Line::blank(b.cols, erase));
        }
    }
    for y in top..=bottom {
        b.line_mut(y);
    }
    b.repair_sized(top, bottom);
}

fn ref_scroll_down(b: &mut Buffer, top: usize, bottom: usize, n: usize, pen: &Attrs) {
    let n = n.min(bottom - top + 1);
    let erase = Buffer::erase_attrs(pen);
    for _ in 0..n {
        let (t, bt) = (b.idx(top), b.idx(bottom));
        b.lines.remove(bt);
        b.lines.insert(t, Line::blank(b.cols, erase));
    }
    for y in top..=bottom {
        b.line_mut(y);
    }
    b.repair_sized(top, bottom);
}

fn ref_unscroll(b: &mut Buffer, top: usize, bottom: usize, n: usize, pen: &Attrs) {
    let n = n.min(bottom - top + 1);
    let erase = Buffer::erase_attrs(pen);
    for _ in 0..n {
        let sb = b.scrollback_len();
        let (t, bt) = (b.idx(top), b.idx(bottom));
        b.lines.remove(bt);
        if sb > 0 {
            let mut line = b.lines.remove(sb - 1).expect("scrollback line");
            line.dirty = true;
            b.lines.insert(sb - 1 + top, line);
        } else {
            b.lines.insert(t, Line::blank(b.cols, erase));
        }
    }
    for y in top..=bottom {
        b.line_mut(y);
    }
    b.repair_sized_top();
    b.repair_sized(top, bottom);
}

fn ref_index(b: &mut Buffer, pen: &Attrs) {
    b.cursor.pending_wrap = false;
    if b.cursor.y == b.scroll_bottom {
        let (t, bt) = (b.scroll_top, b.scroll_bottom);
        ref_scroll_up(b, t, bt, 1, pen, t == 0);
    } else if b.cursor.y + 1 < b.rows {
        b.cursor.y += 1;
    }
}

// ---- 比べるもの ----

type LineState = (Vec<Cell>, bool, bool, bool, bool, Vec<Placement>, bool);

/// 全部の行（スクロールバックを含む）と、捨てた行の数と、カーソル。
fn state(b: &Buffer) -> (Vec<LineState>, u64, usize, usize, bool) {
    let lines = b
        .all_lines()
        .map(|l| {
            (
                l.cells.clone(),
                l.wrapped,
                l.input,
                l.prompt,
                l.dirty,
                l.placements.clone(),
                l.sized,
            )
        })
        .collect();
    (
        lines,
        b.trimmed,
        b.cursor.x,
        b.cursor.y,
        b.cursor.pending_wrap,
    )
}

// ---- 試す状態 ----

const ROWS: usize = 6;
const COLS: usize = 8;

/// 字・全角の字・折り返した行・画像の配置・大きさを変えた字を書いた主画面。`lines` は書く行の数。
/// 最後に、画面の上から 3 行にまたがる字を書いて 1 行送るので、スクロールバックがあれば、その字は
/// スクロールバックの最後の行と画面の上の 2 行にまたがる。
fn filled(max_scrollback: usize, lines: usize) -> Buffer {
    let mut t = Terminal::with_screen(Screen::with_scrollback(ROWS, COLS, max_scrollback));
    t.write(b"\x1b_Ga=t,f=32,s=1,v=1,i=1,q=2;AAAAAA==\x1b\\");
    for i in 0..lines {
        if i > 0 {
            t.write(b"\r\n");
        }
        match i % 5 {
            0 => t.write(format!("r{i}\u{3042}").as_bytes()),
            1 => t.write(format!("long line {i} wraps").as_bytes()),
            2 => t.write(format!("i{i}\x1b_Ga=p,i=1,c=2,r=2,C=1,q=2\x1b\\").as_bytes()),
            3 => t.write(format!("s{i}\x1b]66;s=2;X\x07").as_bytes()),
            _ => t.write(format!("t{i}").as_bytes()),
        }
    }
    // 画面の 3 行目から 3 行にまたがる字（範囲の下端・上端で切れうる）
    t.write(b"\x1b[3;5H\x1b]66;s=3;M\x07");
    // 画面の上から 3 行にまたがる字を書いて 1 行送る
    t.write(format!("\x1b[1;1H\x1b]66;s=3;T\x07\x1b[{ROWS};1H\n").as_bytes());
    t.screen().primary.clone()
}

/// 試す状態。スクロールバックの上限と、書いた行の数。
fn states() -> Vec<(usize, usize, Buffer)> {
    let mut v = Vec::new();
    for max in [0, 2, ROWS, 40] {
        for lines in [3, ROWS + 3, 3 * ROWS] {
            v.push((max, lines, filled(max, lines)));
        }
    }
    v
}

fn regions() -> Vec<(usize, usize)> {
    vec![(0, ROWS - 1), (0, 3), (1, ROWS - 1), (2, 4), (3, 3), (0, 0)]
}

fn counts(height: usize) -> Vec<usize> {
    let mut v = vec![0, 1, 2, height.saturating_sub(1), height, height + 1, 13];
    v.sort_unstable();
    v.dedup();
    v
}

fn pen() -> Attrs {
    Attrs {
        bg: crate::screen::Color::Palette(4),
        ..Attrs::default()
    }
}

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

/// 範囲・行数・ペンを受ける基本操作。
type Op = fn(&mut Buffer, usize, usize, usize, &Attrs);

/// `filled` に、画像の配置と同じ行送り（空の行の並びができる）と字の行を交互に足した主画面。
fn with_blank_runs(max_scrollback: usize, lines: usize, feed: usize) -> Buffer {
    let mut s = Screen::with_scrollback(ROWS, COLS, max_scrollback);
    s.pen = pen();
    s.primary = filled(max_scrollback, lines);
    for i in 0..3 {
        s.primary.cursor.y = ROWS - 1;
        s.index_n(feed);
        for c in format!("g{i}").chars() {
            s.print(c);
        }
        s.index();
    }
    s.primary
}

#[test]
fn operations_over_blank_runs_are_line_by_line() {
    let pen = pen();
    let mut runs = 0;
    for max in [2, ROWS, 40] {
        for lines in [3, 3 * ROWS] {
            for feed in [ROWS + 2, 3 * ROWS, 200] {
                let base = with_blank_runs(max, lines, feed);
                runs += base.gap_count();
                let mut reference = base.clone();
                reference.materialize_all();
                assert_eq!(reference.gap_count(), 0);
                assert_eq!(state(&base), state(&reference));
                let what = format!("scrollback {max}, {lines} lines, feed {feed}");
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
                let mut a = base.clone();
                let mut b = reference.clone();
                a.clear_scrollback();
                b.clear_scrollback();
                assert_eq!(state(&a), state(&b), "clear scrollback: {what}");
                assert_eq!(a.gap_count(), 0);
            }
        }
    }
    assert!(runs > 0);
}
