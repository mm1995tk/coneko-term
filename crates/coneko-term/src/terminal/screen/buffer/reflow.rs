//! 列の数が変わったときの、折り返した行の組み直し（reflow）。

use std::collections::VecDeque;

use super::{Buffer, Line};
use crate::terminal::screen::cell::Cell;
use crate::terminal::screen::Placement;

/// 組み直しのあとも追いかける位置（カーソルなど）。
struct Tracked {
    /// 組み直す前の、バッファ全体での行番号（スクロールバックの先頭が 0）。
    abs: usize,
    x: usize,
    /// 折り返し待ちか。
    pending: bool,
    /// 組み直したあとの（行番号, 列, 折り返し待ち）。
    result: Option<(usize, usize, bool)>,
}

/// 折り返しでつながった行を 1 本にしたときの長さ（セルの数）。
fn trimmed_len(cells: &[Cell]) -> usize {
    cells
        .iter()
        .rposition(|c| !c.is_empty())
        .map_or(0, |i| i + 1)
}

/// 1 本に戻した行を `cols` 列で折り返したときの各行の（始まり, 長さ）。
/// 行末に全角の字が入りきらないときは、その行を 1 セル短くして字を次の行へ送る。
fn layout(flat: &[Cell], cols: usize) -> Vec<(usize, usize)> {
    let total = flat.len();
    let mut rows = Vec::new();
    let mut pos = 0;
    while pos < total || rows.is_empty() {
        let mut take = cols.min(total - pos);
        if take == cols && pos + take < total && flat[pos + take - 1].width == 2 {
            take -= 1;
        }
        rows.push((pos, take));
        pos += take;
    }
    rows
}

/// 1 本に戻した行の `offset` 番目の字が、`layout` のどこに来るか（行, 列, 折り返し待ち）。
/// 内容の外（行末より右）は、最後の行の右に空きがあれば列をそのまま、
/// ちょうど端なら折り返し待ち、はみ出すなら端に寄せる。
fn locate(
    layout: &[(usize, usize)],
    total: usize,
    cols: usize,
    offset: usize,
) -> (usize, usize, bool) {
    if offset < total {
        let r = layout
            .iter()
            .rposition(|&(s, _)| s <= offset)
            .expect("layout starts at 0");
        return (r, offset - layout[r].0, false);
    }
    let r = layout.len() - 1;
    let col = offset - layout[r].0;
    match col.cmp(&cols) {
        std::cmp::Ordering::Less => (r, col, false),
        std::cmp::Ordering::Equal => (r, cols - 1, true),
        std::cmp::Ordering::Greater => (r, cols - 1, false),
    }
}

/// カーソル（バッファ全体での行番号 `cursor`）が入力の行にあるとき、その行から上へ数えて
/// 最初の、プロンプトの始まりの行番号。シェルに描き直させる範囲の先頭になる。
/// 見える範囲の外にある、折り返した行の途中から始まる、といったときは `None`（普通に組み直す）。
fn prompt_start(lines: &[Line], view_start: usize, cursor: usize) -> Option<usize> {
    if !lines[cursor].input {
        return None;
    }
    let s = (view_start..=cursor).rev().find(|&y| lines[y].prompt)?;
    (s == 0 || !lines[s - 1].wrapped).then_some(s)
}

/// 組み直しと行の数の調整のあとで、元の行番号を画面の段目に直すための数。
#[derive(Clone, Copy)]
struct Shift {
    /// 組み直したあとの行番号に足す数。カーソルより前にある、空の行の並びの行の数。
    blanks: usize,
    /// 見える範囲の始まり（バッファ全体での行番号）。
    view_start: usize,
}

impl Buffer {
    /// 列の数を `cols` にして、折り返しでつながった行を 1 本に戻してから折り直す
    /// （スクロールバックも）。行の数は変えない。カーソルと保存したカーソルは、
    /// 組み直したあとも同じ字の上に来る。ただし見える範囲より上（スクロールバック）
    /// に出てしまうときは、列はそのままで一番上の行に寄せる。
    pub(super) fn reflow(&mut self, cols: usize) {
        // 空の行の並びは、`lines` の中の位置（その行の前にある）と一緒に外しておく。
        let gaps = self.take_gaps();
        let old: Vec<Line> = std::mem::take(&mut self.lines).into();
        let view_start = old.len() - self.rows;
        let mut tracked = self.track_cursors(view_start);

        // カーソルがプロンプトか入力の行にあるときは、プロンプトの始まりから下を組み直さず、
        // 行の数を変えずに新しい幅へ切り詰めるか延ばして、シェルに描き直させる。シェルは幅が変わると、
        // 始まりまで上へ戻って `\e[J` で消し、プロンプトを書き直す。上へ戻る段数は端末が組み直したことを
        // 知らずに決まっているので、組み直すと増えた行が切れ端として上に残る。
        // 空にはしない（描き直しが届くまで、前の中身が見え続ける）。カーソルは始まりから同じ段目に置く。
        let redraw = prompt_start(&old, view_start, tracked[0].abs);

        let (out, out_gaps) = rewrap_lines(old, gaps, redraw, cols, &mut tracked);
        self.lines = out;
        self.set_gaps(out_gaps);
        let cursor_row = tracked[0].result.expect("cursor is tracked").0;
        let shift = self.fit_rows(cols, cursor_row);
        self.place_cursors(&tracked, shift);
    }

    /// カーソルと保存したカーソル（あれば）を、組み直しで追いかける位置にする。
    /// `view_start` は組み直す前の見える範囲の始まり。先頭がカーソル、2 つ目が保存したカーソル。
    fn track_cursors(&self, view_start: usize) -> Vec<Tracked> {
        let rows = self.rows;
        let mut tracked = vec![Tracked {
            abs: view_start + self.cursor.y.min(rows - 1),
            x: self.cursor.x,
            pending: self.cursor.pending_wrap,
            result: None,
        }];
        if let Some(s) = &self.saved {
            tracked.push(Tracked {
                abs: view_start + s.y.min(rows - 1),
                x: s.x,
                pending: s.pending_wrap,
                result: None,
            });
        }
        tracked
    }

    /// 組み直した行の数を画面に合わせ、列の数を `cols` にする。`cursor_row` は組み直したあとの
    /// カーソルの行番号（`lines` の中の位置）。
    ///
    /// 行の数は 2 通りに数える。`total_lines()` は空の行の並びも数えた全部の行、`lines.len()` は
    /// 本物の行だけ。見える範囲の始まりやスクロールバックの上限は全部の行で、`lines` の中の位置は
    /// 本物の行で決まる。
    fn fit_rows(&mut self, cols: usize, cursor_row: usize) -> Shift {
        let rows = self.rows;
        // 行が足りなければ下に空行を足す
        while self.total_lines() < rows {
            self.lines.push_back(Line::blank(cols, Default::default()));
        }
        // 行が増えて画面に収まらないときは、カーソルより下の空行から先に捨てる
        // （xterm.js と同じく、上の行をスクロールバックへ送るのはそのあと）。
        // カーソルより下に並びは無い。
        while self.total_lines() > rows
            && self.lines.len() - 1 > cursor_row
            && self.lines[self.lines.len() - 1].is_blank()
        {
            self.lines.pop_back();
        }
        // カーソルより前の並びの行の数。並びはどれもカーソルより前にある
        let blanks = self.total_lines() - self.lines.len();
        // 見える範囲は常に末尾の `rows` 行。中身のある行は捨てない
        let view_start = self.total_lines() - rows;
        // スクロールバックの上限を超えた古い行を捨てる
        let excess = view_start.saturating_sub(self.max_scrollback);
        self.cols = cols;
        self.drop_front(excess, usize::MAX);
        // 画面に入った並びの行は、本物の行にする
        self.materialize_last(rows);
        Shift { blanks, view_start }
    }

    /// 組み直した位置（`tracked` の先頭がカーソル、2 つ目が保存したカーソル）へ、カーソルと
    /// 保存したカーソルを置く。見える範囲より上に出るものは一番上の行に寄せる。
    fn place_cursors(&mut self, tracked: &[Tracked], shift: Shift) {
        let rows = self.rows;
        let y = |abs: usize| {
            (abs + shift.blanks)
                .saturating_sub(shift.view_start)
                .min(rows - 1)
        };
        let (abs, x, pending) = tracked[0].result.expect("cursor is tracked");
        self.cursor.x = x;
        self.cursor.y = y(abs);
        self.cursor.pending_wrap = pending;
        if let Some(s) = &mut self.saved {
            let (abs, x, pending) = tracked[1].result.expect("saved cursor is tracked");
            s.y = y(abs);
            s.x = x;
            s.pending_wrap = pending;
        }
    }
}

/// 元の行 `old` と空の行の並び `gaps`（`old` の中の位置・行の数・見本の行）を `cols` 列で組み直し、
/// 組み直した行と並びを返す。`redraw` が `Some(s)` なら、`s` 行目から下は組み直さずに
/// 描き直しのために残す（[`keep_for_redraw`]）。`tracked` のうち組み直した行の上にあるものは、
/// 新しい位置を決める。
fn rewrap_lines(
    mut old: Vec<Line>,
    gaps: Vec<(usize, usize, Line)>,
    redraw: Option<usize>,
    cols: usize,
    tracked: &mut [Tracked],
) -> (VecDeque<Line>, Vec<(usize, usize, Line)>) {
    let n = old.len();
    let mut out: VecDeque<Line> = VecDeque::with_capacity(n);
    let mut out_gaps: Vec<(usize, usize, Line)> = Vec::with_capacity(gaps.len());
    let mut gaps = gaps.into_iter().peekable();
    let mut i = 0;
    while i < redraw.unwrap_or(n) {
        // この行の前にある並びは、折り返していない同じ行の並びとして、見本を 1 回だけ組み直す。
        // 並びの前の行は折り返していないので、前のまとまりにはつながらない。
        while let Some((_, count, line)) = gaps.next_if(|g| g.0 == i) {
            reflow_gap(line, count, cols, &mut out, &mut out_gaps);
        }
        let mut j = i;
        while j + 1 < n && old[j].wrapped && gaps.peek().is_none_or(|g| g.0 != j + 1) {
            j += 1;
        }
        rewrap_group(&mut old[i..=j], i, cols, &mut out, tracked);
        i = j + 1;
    }
    // 描き直しに残すプロンプトの行のすぐ前（画面の一番上の前）にある並びも、ここで置く。
    while let Some((_, count, line)) = gaps.next_if(|g| g.0 == i) {
        reflow_gap(line, count, cols, &mut out, &mut out_gaps);
    }
    // 並びはスクロールバックの中にだけあるので、ここまでで全部置いた。
    debug_assert!(gaps.next().is_none());

    if let Some(s) = redraw {
        keep_for_redraw(&mut out, old.drain(s..), s, cols, tracked);
    }
    (out, out_gaps)
}

/// 空の行の並び（同じ行が `count` 行）を `cols` 列で組み直し、`out` の末尾の位置に並びとして置く。
/// 折り返していない空の行は 1 行のまま組み直るので、ふつうは並びのまま。そうでなければ行を作る。
fn reflow_gap(
    line: Line,
    count: usize,
    cols: usize,
    out: &mut VecDeque<Line>,
    out_gaps: &mut Vec<(usize, usize, Line)>,
) {
    let mut one = VecDeque::with_capacity(1);
    rewrap_group(&mut [line], 0, cols, &mut one, &mut []);
    if one.len() == 1 {
        let line = one.pop_front().expect("one line");
        out_gaps.push((out.len(), count, line));
    } else {
        for _ in 0..count {
            out.extend(one.iter().cloned());
        }
    }
}

/// プロンプトから下（元の `from` 行目から）を組み直さず、1 行ずつ `cols` 列に切り詰めるか延ばして
/// `out` の末尾に足す。行の数は変わらない。`tracked` のうちその範囲にあるものは、
/// 始まりからの段目をそのまま残して新しい位置を決める。
fn keep_for_redraw(
    out: &mut VecDeque<Line>,
    lines: impl Iterator<Item = Line>,
    from: usize,
    cols: usize,
    tracked: &mut [Tracked],
) {
    let at = out.len();
    for mut line in lines {
        line.resize(cols);
        // 切り詰めた行どうしは続きではないので、折り返しの印は外す。
        // 入力・プロンプトの印は残す（描き直しが届く前にまた幅が変わっても、同じように扱う）
        line.wrapped = false;
        out.push_back(line);
    }
    for t in tracked.iter_mut().filter(|t| t.abs >= from) {
        t.result = Some((at + t.abs - from, t.x.min(cols - 1), false));
    }
}

/// 折り返しでつながった行 `group`（バッファの `first_abs` 行目から）を `cols` 列で組み直し、
/// `out` の末尾に足す。`tracked` のうちこの行たちの上にあるものは、新しい位置を決める。
fn rewrap_group(
    group: &mut [Line],
    first_abs: usize,
    cols: usize,
    out: &mut VecDeque<Line>,
    tracked: &mut [Tracked],
) {
    let last_wrapped = group[group.len() - 1].wrapped;
    let input = group.iter().any(|l| l.input);
    let prompt = group.iter().any(|l| l.prompt);
    let out_start = out.len();
    let last = group.len() - 1;
    let single = group.len() == 1;

    // 1 本に戻す。折り返した行の最後の空のセルは、全角の字が入りきらなかった余りなので捨てる。
    // 最後の行は、右端の空のセルを捨てる。
    let mut starts = Vec::with_capacity(group.len());
    let mut flat: Vec<Cell> = Vec::new();
    // 配置は、持っていたセルの字の並びの中の位置（offset）を覚えておき、組み直したあとの位置へ移す。
    let mut placements: Vec<(usize, Placement)> = Vec::new();
    for k in 0..group.len() {
        starts.push(flat.len());
        for p in std::mem::take(&mut group[k].placements) {
            placements.push((flat.len() + p.col, p));
        }
        // 次の行が全角の字で始まるなら、この行の最後の空のセルは入りきらなかった余り
        let next_wide = group.get(k + 1).is_some_and(|l| l.cells[0].width == 2);
        let mut cells = std::mem::take(&mut group[k].cells);
        let keep = if single && trimmed_len(&cells) <= cols {
            // 組み直す必要が無い行は、右端の空のセルの属性も残す
            cells.len().min(cols)
        } else if k == last {
            trimmed_len(&cells)
        } else if next_wide && cells.last().is_some_and(|c| c.is_empty()) {
            cells.len() - 1
        } else {
            cells.len()
        };
        cells.truncate(keep);
        flat.append(&mut cells);
    }
    if cols < 2 {
        // 1 列には全角の字が入らない
        for c in &mut flat {
            if c.width == 2 || c.is_wide_tail() {
                *c = Cell::default();
            }
        }
    }

    let lay = layout(&flat, cols);
    let total = flat.len();

    for t in tracked.iter_mut() {
        if t.abs >= first_abs && t.abs <= first_abs + last {
            let offset = starts[t.abs - first_abs] + t.x + usize::from(t.pending);
            let (r, x, p) = locate(&lay, total, cols, offset);
            t.result = Some((out_start + r, x, p));
        }
    }

    let mut moved: Vec<Vec<Placement>> = vec![Vec::new(); lay.len()];
    for (offset, mut p) in placements {
        let (r, x, _) = locate(&lay, total, cols, offset);
        p.col = x;
        moved[r].push(p);
    }

    let nrows = lay.len();
    let mut cells = flat.into_iter();
    for (r, &(_, len)) in lay.iter().enumerate() {
        let mut row: Vec<Cell> = cells.by_ref().take(len).collect();
        row.resize(cols, Cell::default());
        out.push_back(Line {
            cells: row,
            wrapped: if r + 1 < nrows { true } else { last_wrapped },
            input,
            prompt: prompt && r == 0,
            dirty: true,
            placements: std::mem::take(&mut moved[r]),
            sized: false,
        });
    }
}
