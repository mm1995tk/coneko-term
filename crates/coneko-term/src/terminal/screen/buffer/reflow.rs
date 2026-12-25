//! 列の数が変わったときの、折り返した行の組み直し（reflow）。

use std::collections::VecDeque;
use std::ops::Range;

use super::{Attrs, Buffer, Line};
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

/// カーソル（バッファ全体での行番号 `cursor`）が入力の行にあるとき、今のプロンプトの始まりの（行番号, 列）。
/// シェルに描き直させる範囲の先頭になる。カーソルの行から上へ、入力の行と空の行だけをたどって探す。始まりが
/// 見つかる前に出力の行に当たったときと、始まりが見える範囲の外にあるときは `None`（普通に組み直す）。
fn prompt_start(lines: &[Line], view_start: usize, cursor: usize) -> Option<(usize, usize)> {
    if !lines[cursor].input {
        return None;
    }
    for y in (view_start..=cursor).rev() {
        let line = &lines[y];
        match line.prompt {
            // 前のプロンプトの行に、あとから出力が書かれた
            Some(x) if !line.input && !line.cells[x..].iter().all(Cell::is_empty) => return None,
            // 行末まで書いて折り返しを待っているところで始まったプロンプトは、次の行の頭から始まる
            Some(x) if x == line.cells.len() => return (y < cursor).then_some((y + 1, 0)),
            // 左に字が無ければ、行の頭から始まったのと同じ
            Some(x) if line.cells[..x].iter().all(Cell::is_empty) => return Some((y, 0)),
            Some(x) => return Some((y, x)),
            None if is_output(line) => return None,
            None => {}
        }
    }
    None
}

/// 出力の字がある行か。
fn is_output(line: &Line) -> bool {
    !line.input && !line.is_blank()
}

/// 今のプロンプト（`y` 行目の `x` 列から）の左や上に、改行の無い出力がつながっていれば、その間で行を切り、
/// プロンプトを次の行の頭から置き直す（幅は変えない）。`tracked` も置き直した先に直す。プロンプトの始まりの行番号を
/// 返す。
///
/// シェルは、プロンプトが行の頭から始まったと思って描き直す（bash は、カーソルの行を頭から消す）ので、同じ行に
/// 出力を残すと、出力まで消えてしまう。
fn break_before_prompt(
    lines: &mut Vec<Line>,
    (y, x): (usize, usize),
    tracked: &mut [Tracked],
) -> usize {
    if x == 0 {
        lines[y].prompt = Some(0);
        if y > 0 {
            let output = &mut lines[y - 1];
            output.wrapped = false;
            output.prompt = output.prompt.filter(|&x| x < output.cells.len());
        }
        return y;
    }
    let last = (y..lines.len())
        .find(|&i| !lines[i].wrapped)
        .unwrap_or(lines.len() - 1);
    let cols = lines[y].cells.len();
    let prompt = split_off_prompt(&mut lines[y], x);

    // プロンプトを行の頭から折り直す。`tracked` のうちプロンプトの上にあるものは折り直した先へ、下にあるものは
    // 行の数が変わった分だけ動かす。
    let moves: Vec<bool> = tracked
        .iter()
        .map(|t| t.abs > y || (t.abs == y && t.x >= x))
        .collect();
    for (t, _) in tracked
        .iter_mut()
        .zip(&moves)
        .filter(|(t, &moves)| moves && t.abs == y)
    {
        t.x -= x;
    }
    let mut group = vec![prompt];
    group.extend(lines.drain(y + 1..=last));
    let mut rows = VecDeque::new();
    rewrap_group(&mut group, y, cols, &mut rows, tracked);
    for (t, moves) in tracked.iter_mut().zip(moves) {
        match t.result.take() {
            Some((row, x, pending)) if moves => {
                (t.abs, t.x, t.pending) = (y + 1 + row, x, pending);
            }
            None if moves => t.abs = t.abs + rows.len() - (last - y),
            _ => {}
        }
    }
    lines.splice(y + 1..y + 1, rows);
    y + 1
}

/// 行 `line` を `x` 列で切り、左を出力の行として残して、右をプロンプトから始まる行として返す（幅は揃えない）。
fn split_off_prompt(line: &mut Line, x: usize) -> Line {
    let cols = line.cells.len();
    line.split_wide_at(x);
    let cells = line.cells.split_off(x);
    let (left, right) = std::mem::take(&mut line.placements)
        .into_iter()
        .partition(|p| p.col < x);
    let mut prompt = Line {
        cells,
        prompt: Some(0),
        placements: right,
        ..line.clone()
    };
    for p in &mut prompt.placements {
        p.col -= x;
    }
    line.cells.resize(cols, Cell::default());
    line.wrapped = false;
    line.input = false;
    line.prompt = None;
    line.placements = left;
    prompt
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
        let mut old: Vec<Line> = std::mem::take(&mut self.lines).into();
        let view_start = old.len() - self.rows;
        let mut tracked = self.track_cursors(view_start);

        // カーソルがプロンプトか入力の行にあるときは、プロンプトを（始まりから、カーソルより下の最初の出力の行の
        // 手前まで）組み直さず、行の数を変えずに新しい幅へ切り詰めるか延ばして、シェルに描き直させる。シェルは
        // 幅が変わると、始まりまで上へ戻って `\e[J` で消し、プロンプトを書き直す。上へ戻る段数は端末が
        // 組み直したことを知らずに決まっているので、組み直すと増えた行が切れ端として上に残る。
        // 空にはしない（描き直しが届くまで、前の中身が見え続ける）。カーソルは始まりから同じ段目に置く。
        let redraw = prompt_start(&old, view_start, tracked[0].abs).map(|start| {
            let start = break_before_prompt(&mut old, start, &mut tracked);
            let below = tracked[0].abs + 1;
            let end = (below..old.len()).find(|&y| is_output(&old[y]));
            start..end.unwrap_or(old.len())
        });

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
            // 続きの行が無くなったので、折り返しの印を下ろす
            if let Some(last) = self.lines.back_mut() {
                last.wrapped = false;
            }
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
/// 組み直した行と並びを返す。`redraw` の行は組み直さずに描き直しのために残す（[`keep_for_redraw`]）。
/// `tracked` は、新しい位置を決める。
fn rewrap_lines(
    mut old: Vec<Line>,
    gaps: Vec<(usize, usize, Line)>,
    redraw: Option<Range<usize>>,
    cols: usize,
    tracked: &mut [Tracked],
) -> (VecDeque<Line>, Vec<(usize, usize, Line)>) {
    let n = old.len();
    let mut out: VecDeque<Line> = VecDeque::with_capacity(n);
    let mut out_gaps: Vec<(usize, usize, Line)> = Vec::with_capacity(gaps.len());
    let mut gaps = gaps.into_iter().peekable();
    let mut i = 0;
    while i < n {
        // この行の前にある並びは、折り返していない同じ行の並びとして、見本を 1 回だけ組み直す。
        // 並びの前の行は折り返していないので、前のまとまりにはつながらない。
        while let Some((_, count, line)) = gaps.next_if(|g| g.0 == i) {
            reflow_gap(line, count, cols, &mut out, &mut out_gaps);
        }
        if let Some(r) = redraw.as_ref().filter(|r| r.start == i) {
            keep_for_redraw(&mut out, &mut old[r.clone()], i, cols, tracked);
            i = r.end;
            continue;
        }
        let mut j = i;
        while j + 1 < n && old[j].wrapped && gaps.peek().is_none_or(|g| g.0 != j + 1) {
            j += 1;
        }
        rewrap_group(&mut old[i..=j], i, cols, &mut out, tracked);
        i = j + 1;
    }
    // 並びはスクロールバックの中にだけあるので、ここまでで全部置いた。
    debug_assert!(gaps.next().is_none());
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

/// プロンプトの行 `lines`（元の `from` 行目から）を組み直さず、1 行ずつ `cols` 列に切り詰めるか延ばして
/// `out` の末尾に足す。行の数は変わらない。`tracked` のうちその範囲にあるものは、
/// 始まりからの段目をそのまま残して新しい位置を決める。
fn keep_for_redraw(
    out: &mut VecDeque<Line>,
    lines: &mut [Line],
    from: usize,
    cols: usize,
    tracked: &mut [Tracked],
) {
    let at = out.len();
    let kept = from..from + lines.len();
    for line in lines {
        line.resize(cols);
        // 切り詰めた行どうしは続きではないので、折り返しの印は外す。
        // 入力・プロンプトの印は残す（描き直しが届く前にまた幅が変わっても、同じように扱う）
        line.wrapped = false;
        out.push_back(std::mem::replace(line, Line::blank(0, Attrs::default())));
    }
    for t in tracked.iter_mut().filter(|t| kept.contains(&t.abs)) {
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
    let joined = Joined::new(group, cols);
    let layout = Layout::new(&joined.cells, cols);
    let first_row = out.len();
    let abs = first_abs..first_abs + group.len();
    for t in tracked.iter_mut().filter(|t| abs.contains(&t.abs)) {
        let offset = joined.starts[t.abs - first_abs] + t.x + usize::from(t.pending);
        let (row, x, pending) = layout.locate(offset);
        t.result = Some((first_row + row, x, pending));
    }
    out.extend(joined.split(&layout));
}

/// 折り返しでつながった行を 1 本に戻したもの。行に付いていたものは、字の並びの中の位置で覚えておき、折り直した先の
/// 行へ付け直す。
struct Joined {
    cells: Vec<Cell>,
    /// 元の各行の始まり。
    starts: Vec<usize>,
    /// 最後の行も、（組み直さない）次の行へ折り返しているか。
    wrapped: bool,
    /// シェルの入力の行の範囲。
    inputs: Vec<Range<usize>>,
    /// プロンプトの始まり。
    prompts: Vec<usize>,
    /// 画像の配置と、その左上のセル。
    placements: Vec<(usize, Placement)>,
}

impl Joined {
    /// 行 `group` の中身を取り出してつなげる。`cols` は、このあと折り直す幅。
    fn new(group: &mut [Line], cols: usize) -> Joined {
        let last = group.len() - 1;
        let mut joined = Joined {
            cells: Vec::new(),
            starts: Vec::with_capacity(group.len()),
            wrapped: group[last].wrapped,
            inputs: Vec::new(),
            prompts: Vec::new(),
            placements: Vec::new(),
        };
        for (i, line) in group.iter_mut().enumerate() {
            let start = joined.cells.len();
            let keep = if last == 0 && trimmed_len(&line.cells) <= cols {
                // 組み直す必要が無い行は、右端の空のセルの属性も残す
                line.cells.len().min(cols)
            } else if i == last {
                trimmed_len(&line.cells)
            } else {
                // 全角の字が入りきらずに空いた余りは、字の並びには無い
                line.cells.len() - usize::from(line.ends_with_leftover())
            };
            joined.starts.push(start);
            joined.cells.extend(line.cells.drain(..).take(keep));
            let prompt = line.prompt.map(|x| start + x);
            joined.prompts.extend(prompt);
            if line.input {
                // プロンプトの左にある、改行の無い出力は入力ではない。最後の行の入力は、行末の右の空きも含む
                let end = if i == last { usize::MAX } else { start + keep };
                joined.inputs.push(prompt.unwrap_or(start)..end);
            }
            let placements = std::mem::take(&mut line.placements);
            joined
                .placements
                .extend(placements.into_iter().map(|p| (start + p.col, p)));
        }
        if cols < 2 {
            // 1 列には全角の字が入らない
            for c in &mut joined.cells {
                if c.width == 2 || c.is_wide_tail() {
                    *c = Cell::default();
                }
            }
        }
        joined
    }

    /// `layout` のとおりに折り返した行にする。
    fn split(self, layout: &Layout) -> Vec<Line> {
        let mut cells = self.cells.into_iter();
        let mut rows: Vec<Line> = Vec::with_capacity(layout.rows.len());
        for (r, &(start, len)) in layout.rows.iter().enumerate() {
            let next = layout.rows.get(r + 1).map(|&(start, _)| start);
            let end = next.unwrap_or(usize::MAX);
            let mut row: Vec<Cell> = cells.by_ref().take(len).collect();
            row.resize(layout.cols, Cell::default());
            rows.push(Line {
                cells: row,
                wrapped: next.is_some() || self.wrapped,
                leftover: next.is_some() && len < layout.cols,
                input: self.inputs.iter().any(|i| i.start < end && start < i.end),
                prompt: None,
                dirty: true,
                placements: Vec::new(),
                sized: false,
            });
        }
        for offset in self.prompts {
            let (r, x, pending) = layout.locate(offset);
            rows[r].prompt = Some(x + usize::from(pending));
        }
        for (offset, mut p) in self.placements {
            let (r, x, _) = layout.locate(offset);
            p.col = x;
            rows[r].placements.push(p);
        }
        rows
    }
}

/// 1 本に戻した行を `cols` 列で折り返したときの、各行の範囲。
struct Layout {
    /// 各行の（始まり, 長さ）。
    rows: Vec<(usize, usize)>,
    /// 1 本に戻した行の長さ。
    total: usize,
    cols: usize,
}

impl Layout {
    /// 行末に全角の字が入りきらないときは、その行を 1 セル短くして字を次の行へ送る。
    fn new(cells: &[Cell], cols: usize) -> Layout {
        let total = cells.len();
        let mut rows = Vec::new();
        let mut pos = 0;
        while pos < total || rows.is_empty() {
            let mut take = cols.min(total - pos);
            if take == cols && pos + take < total && cells[pos + take - 1].width == 2 {
                take -= 1;
            }
            rows.push((pos, take));
            pos += take;
        }
        Layout { rows, total, cols }
    }

    /// `offset` 番目の字が、どこに来るか（行, 列, 折り返し待ち）。
    /// 内容の外（行末より右）は、最後の行の右に空きがあれば列をそのまま、
    /// ちょうど端なら折り返し待ち、はみ出すなら端に寄せる（端まで字があれば、上書きしないよう折り返し待ち）。
    fn locate(&self, offset: usize) -> (usize, usize, bool) {
        let (rows, cols) = (&self.rows, self.cols);
        if offset < self.total {
            let r = rows
                .iter()
                .rposition(|&(s, _)| s <= offset)
                .expect("layout starts at 0");
            return (r, offset - rows[r].0, false);
        }
        let r = rows.len() - 1;
        let col = offset - rows[r].0;
        match col.cmp(&cols) {
            std::cmp::Ordering::Less => (r, col, false),
            std::cmp::Ordering::Equal => (r, cols - 1, true),
            std::cmp::Ordering::Greater => (r, cols - 1, rows[r].1 == cols),
        }
    }
}
