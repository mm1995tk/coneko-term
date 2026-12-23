//! スクロールと行送りの検査（`scroll.rs`・`feed.rs` の中のテスト）が共有する、1 行ずつ動かす参照の実装と、
//! 試す状態（字・全角の字・折り返し・画像の配置・大きさを変えた字・空の行の並びを含む主画面）。

use super::*;
use crate::screen::{Align, Screen, SizedBlock};

// ---- 参照の実装（1 行ずつ動かす） ----

pub(super) fn ref_scroll_up(
    b: &mut Buffer,
    top: usize,
    bottom: usize,
    n: usize,
    pen: &Attrs,
    history: bool,
) {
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

pub(super) fn ref_scroll_down(b: &mut Buffer, top: usize, bottom: usize, n: usize, pen: &Attrs) {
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

pub(super) fn ref_unscroll(b: &mut Buffer, top: usize, bottom: usize, n: usize, pen: &Attrs) {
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

pub(super) fn ref_index(b: &mut Buffer, pen: &Attrs) {
    b.cursor.pending_wrap = false;
    if b.cursor.y == b.scroll_bottom {
        let (t, bt) = (b.scroll_top, b.scroll_bottom);
        ref_scroll_up(b, t, bt, 1, pen, t == 0);
    } else if b.cursor.y + 1 < b.rows {
        b.cursor.y += 1;
    }
}

// ---- 比べるもの ----

pub(super) type LineState = (Vec<Cell>, bool, bool, bool, bool, Vec<Placement>, bool);

/// 全部の行（スクロールバックを含む）と、捨てた行の数と、カーソル。
pub(super) fn state(b: &Buffer) -> (Vec<LineState>, u64, usize, usize, bool) {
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

pub(super) const ROWS: usize = 6;
pub(super) const COLS: usize = 8;

/// 字・全角の字・折り返した行・画像の配置・大きさを変えた字を書いた主画面。`lines` は書く行の数。
/// 最後に、画面の上から 3 行にまたがる字を書いて 1 行送るので、スクロールバックがあれば、その字は
/// スクロールバックの最後の行と画面の上の 2 行にまたがる。
pub(super) fn filled(max_scrollback: usize, lines: usize) -> Buffer {
    let mut s = Screen::with_scrollback(ROWS, COLS, max_scrollback);
    for i in 0..lines {
        if i > 0 {
            s.carriage_return();
            s.index();
        }
        match i % 5 {
            0 => s.print_str(&format!("r{i}\u{3042}")),
            1 => s.print_str(&format!("long line {i} wraps")),
            2 => {
                // 字のあとに、カーソルの位置から 2 x 2 セルの画像の配置（カーソルは動かさない）
                s.print_str(&format!("i{i}"));
                let col = s.cursor().x;
                s.add_placement(image(col));
            }
            3 => {
                s.print_str(&format!("s{i}"));
                print_sized(&mut s, "X", 2);
            }
            _ => s.print_str(&format!("t{i}")),
        }
    }
    // 画面の 3 行目から 3 行にまたがる字（範囲の下端・上端で切れうる）
    s.set_cursor(4, 2);
    print_sized(&mut s, "M", 3);
    // 画面の上から 3 行にまたがる字を書いて 1 行送る
    s.set_cursor(0, 0);
    print_sized(&mut s, "T", 3);
    s.set_cursor(0, ROWS - 1);
    s.index();
    s.primary
}

/// 1 x 1 画素の画像を、列 `col` から 2 x 2 セルに引き伸ばして置く配置。
fn image(col: usize) -> Placement {
    Placement {
        image_id: 1,
        placement_id: 0,
        col,
        src_x: 0,
        src_y: 0,
        src_w: 1,
        src_h: 1,
        offset_x: 0,
        offset_y: 0,
        cols: 2,
        rows: 2,
        z: 0,
        native_size: false,
        dest_size: None,
    }
}

/// 大きさ `scale`、幅 `scale` セルの字（OSC 66 の `s=scale`）を書く。
fn print_sized(s: &mut Screen, text: &str, scale: u8) {
    s.print_sized(SizedBlock {
        text: text.into(),
        cols: scale,
        scale,
        numerator: 0,
        denominator: 0,
        vertical: Align::default(),
        horizontal: Align::default(),
    });
}

/// 試す状態。スクロールバックの上限と、書いた行の数。
pub(super) fn states() -> Vec<(usize, usize, Buffer)> {
    let mut v = Vec::new();
    for max in [0, 2, ROWS, 40] {
        for lines in [3, ROWS + 3, 3 * ROWS] {
            v.push((max, lines, filled(max, lines)));
        }
    }
    v
}

pub(super) fn regions() -> Vec<(usize, usize)> {
    vec![(0, ROWS - 1), (0, 3), (1, ROWS - 1), (2, 4), (3, 3), (0, 0)]
}

pub(super) fn counts(height: usize) -> Vec<usize> {
    let mut v = vec![0, 1, 2, height.saturating_sub(1), height, height + 1, 13];
    v.sort_unstable();
    v.dedup();
    v
}

pub(super) fn pen() -> Attrs {
    Attrs {
        bg: crate::screen::Color::Palette(4),
        ..Attrs::default()
    }
}

/// 範囲・行数・ペンを受ける基本操作。
pub(super) type Op = fn(&mut Buffer, usize, usize, usize, &Attrs);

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

/// 空の行の並びを含む主画面と、その並びを全部本物の行にした参照の主画面の組。
/// 名前・スクロールバックの上限・主画面・参照の主画面を返す。並びが本当にできていることも確かめる。
pub(super) fn blank_run_states() -> Vec<(String, usize, Buffer, Buffer)> {
    let mut v = Vec::new();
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
                v.push((what, max, base, reference));
            }
        }
    }
    assert!(runs > 0);
    v
}
