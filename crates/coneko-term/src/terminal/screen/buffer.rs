//! 1 枚分の画面（行の並びとカーソルなど）。主画面と代替画面で 1 つずつ持つ。
//!
//! ここには [`Buffer`] と [`Line`] のデータの定義と、行の読み書き・セルの消去や挿入・大きさの変更などの
//! 基本の操作を置く。ほかは担当ごとの子モジュールにある。
//!
//! - `print`: 字を 1 つ書く（ふつうの字・全角の字・結合文字・ZWJ でつなぐ字、行末での折り返し）。
//! - `sized`: 複数のセルにまたがる字（OSC 66）を置く処理と、上書き・消去・スクロール・大きさの変更で
//!   欠けた字を見つけて残りを消す処理。セルを上書きする前の後始末（全角の字の相方も消す）もここにある。
//! - `scroll`: 範囲を上下へ送る処理と、スクロールバック（履歴）の更新（押し出した行を残す・上限を
//!   超えた分を捨てる・kitty の unscrolling で戻す・全部捨てる）。
//! - `pushes`: 下に動かない行を残した行送りの記録。覚えておいた行の通し番号（選択の端）を、今の番号に直す。
//! - `wipes`: 画面全体を消した記録。覚えておいた行（選択の端）の字が、その後に消されたかを知るのに使う。
//! - `released`: 画面から外した行（捨てたスクロールバックなど）を、少しずつ解放する。
//! - `feed`: 行送りを何回もする手続きを、仕事量が画面の大きさまでの歩みに区切って進める（[`Feed`]）。
//! - `gaps`: スクロールバックの中の同じ空の行の並びを、行を作らずに数として持つ。
//! - `reflow`: 列の数が変わったときに、折り返した行を組み直す。

use std::collections::VecDeque;

use super::cell::{Attrs, Cell, Content};
use crate::support::work;
use crate::terminal::screen::{Placement, RelativePlacement};

mod feed;
mod gaps;
mod print;
mod pushes;
mod reflow;
mod released;
mod scroll;
mod sized;
mod wipes;

pub(crate) use feed::Feed;
pub(super) use pushes::Pushes;
pub(crate) use released::Released;
pub(super) use wipes::Wipes;

/// 行。
#[derive(Clone, Debug)]
pub struct Line {
    pub(crate) cells: Vec<Cell>,
    pub(crate) wrapped: bool,
    /// 折り返しているとき、最後の列が、次の行の頭の全角の字が入りきらずに空いた余りか（字の列ではない）。
    /// 折り返したときに立て、最後の列に字を書くと下ろす。読むのは [`Line::ends_with_leftover`] で。
    leftover: bool,
    /// シェルが入力を受けている行（OSC 133 の `A`・`B` から `C`・`D` まで、つまりプロンプトと打っている途中のコマンド）。
    pub(crate) input: bool,
    /// プロンプトの始まり（OSC 133 の `A`）の列。幅が変わったとき、ここから下はシェルが描き直す。行末まで
    /// 書いて折り返しを待っているところで受け取ったら、列の数と同じ。
    pub(crate) prompt: Option<usize>,
    pub(crate) dirty: bool,
    /// この行に左上のセルがある画像の配置。
    pub(crate) placements: Vec<Placement>,
    /// 複数のセルにまたがる字のセルがあるかもしれない（無いときは偽が確か）。
    pub(crate) sized: bool,
}

impl Line {
    pub(crate) fn blank(cols: usize, attrs: Attrs) -> Line {
        Line {
            cells: vec![Cell::blank(attrs); cols],
            wrapped: false,
            leftover: false,
            input: false,
            prompt: None,
            dirty: true,
            placements: Vec::new(),
            sized: false,
        }
    }

    /// 何も書かれていない行か。
    pub(crate) fn is_blank(&self) -> bool {
        self.cells.iter().all(Cell::is_empty)
    }

    /// 行のセル。列数と同じ数ある。
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// この行が、次の行へ折り返している（次の行に続く）か。
    pub fn is_wrapped(&self) -> bool {
        self.wrapped
    }

    /// 最後のセルが、次の行の頭の全角の字が入りきらずに空いた余りか。余りは、行をつなげて読むときには無いものと
    /// する。同じ空のセルでも、プログラムが空けた所（タブや、書いた字を消した所など）は余りではない。
    pub(crate) fn ends_with_leftover(&self) -> bool {
        let leftover = self.wrapped && self.leftover;
        debug_assert!(!leftover || self.cells.last().is_some_and(Cell::is_empty));
        leftover
    }

    /// シェルが入力を受けている行（プロンプトと、打っている途中のコマンド）か。
    /// シェルが OSC 133 を送らなければ、いつも偽。
    pub fn is_input(&self) -> bool {
        self.input
    }

    /// 前に描いてから変わったか。
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// 全角の字の半分が残らないよう、`x` のセルを上書きする前に相方を消す。
    fn clear_overlap(&mut self, x: usize) {
        if self.cells[x].is_wide_tail() && x > 0 {
            self.cells[x - 1] = Cell::default();
        }
        if self.cells[x].is_wide() && x + 1 < self.cells.len() {
            self.cells[x + 1] = Cell::default();
        }
    }

    /// `x` が全角の字の右半分なら、その字を左右とも消す。
    fn split_wide_at(&mut self, x: usize) {
        if self.cells[x].is_wide_tail() && x > 0 {
            self.cells[x - 1] = Cell::default();
            self.cells[x] = Cell::default();
        }
    }

    /// `x` に `blank` を `n` 個入れ、右のセルを押し出す。全角の字の半分は残さない。
    fn insert_blanks(&mut self, x: usize, n: usize, blank: Cell) {
        self.split_wide_at(x);
        self.leftover = false;
        self.cells[x..].rotate_right(n);
        self.cells[x..x + n].fill(blank);
        self.fix_wide();
    }

    /// `x` から `n` 個のセルを消し、右のセルを詰め、空いた右端に `blank` を入れる。全角の字の半分は残さない。
    fn delete_cells(&mut self, x: usize, n: usize, blank: Cell) {
        self.split_wide_at(x);
        self.cells[x..].rotate_left(n);
        let end = self.cells.len() - n;
        self.cells[end..].fill(blank);
        self.fix_wide();
    }

    /// 相方のいない全角の字の半分を消す。
    fn fix_wide(&mut self) {
        let n = self.cells.len();
        for i in 0..n {
            let c = &self.cells[i];
            let orphan = if c.is_wide() {
                !(i + 1 < n && self.cells[i + 1].is_wide_tail())
            } else if c.is_wide_tail() {
                !(i > 0 && self.cells[i - 1].is_wide())
            } else {
                false
            };
            if orphan {
                self.cells[i] = Cell::default();
            }
        }
    }

    fn resize(&mut self, cols: usize) {
        self.placements.retain(|p| p.col < cols);
        self.cells.resize(cols, Cell::default());
        self.leftover = false;
        self.prompt = self.prompt.map(|x| x.min(cols));
        // 切り詰めて全角の字の右半分だけが消えたら、左半分も消す
        if let Some(last) = self.cells.last_mut() {
            if last.is_wide() {
                *last = Cell::default();
            }
        }
        self.dirty = true;
    }
}

/// カーソルの位置。見た目の形は `Screen` が持つ。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CursorPos {
    pub x: usize,
    pub y: usize,
    /// 行末まで書いて、次の字で折り返す状態。
    pub pending_wrap: bool,
}

/// 保存したカーソル（DECSC）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedCursor {
    /// 列（0 始まり）。
    pub x: usize,
    /// 行（0 始まり）。
    pub y: usize,
    /// 折り返し待ちだったか。
    pub pending_wrap: bool,
    /// そのときの字の属性。
    pub attrs: Attrs,
}

#[derive(Clone, Debug)]
pub(crate) struct Buffer {
    /// 世代の番号。[`super::Screen`] がバッファを作るたびに新しい番号を渡すので、番号が違えば別のバッファ。覚えている
    /// 行の位置や記録の数が、このバッファのものかを知るのに使う。
    pub generation: u64,
    /// 先頭がスクロールバックの一番古い行。末尾の `rows` 行が見えている画面。
    pub lines: VecDeque<Line>,
    pub rows: usize,
    pub cols: usize,
    pub max_scrollback: usize,
    pub cursor: CursorPos,
    pub saved: Option<SavedCursor>,
    pub scroll_top: usize,
    pub scroll_bottom: usize,
    pub tabs: Vec<bool>,
    /// 列の数が変わったとき、折り返した行を組み直すか（主画面だけ）。
    pub reflow_enabled: bool,
    /// 上から捨てた行の数の合計。行の「通し番号」（位置 + この値）が変わらないので、選択の位置を覚えて
    /// おくのに使う。スクロールバックを持たない画面では、行送りで画面の上端から出た行を数える。
    pub trimmed: u64,
    /// 下に動かない行を残した行送りの記録。その行送りでは、動かない行の通し番号が増える。
    pub pushes: Pushes,
    /// 画面全体を消した記録。
    pub wipes: Wipes,
    /// ほかの配置を親にして、親からのずれで位置が決まる配置。足した順。
    pub relatives: Vec<RelativePlacement>,
    /// 画像の配置の数の見積もり。足すたびに増やし、数え直すまで減らさないので、本当の数以上。
    placements_bound: usize,
    /// 足した配置（相対の配置を含む）の数の合計。前の片付け（親の無くなった相対の配置を捨てること）のあとに、
    /// 配置が消えたかを見るのに使う。行の配置と相対の配置を新しく足す所は、必ずこれを増やす（増やし忘れると、
    /// 同じ間に消えた配置と数が合ってしまい、消えたことを見落とす）。
    pub placements_added: u64,
    /// 前の片付けを終えたときの、配置（相対の配置を含む）の数と [`Buffer::placements_added`]。`None` なら、
    /// 次の片付けは必ず全部を調べる。
    pub settled: Option<(usize, u64)>,
    /// まだ回収していない仕事量（[`crate::support::work`]）。操作が足し、書き込みの繰り返しが取り出す。
    pub work: u64,
    /// スクロールバックの中の、同じ空の行の並び（[`gaps`]）。前から順に。
    gaps: VecDeque<gaps::Gap>,
    /// 並びの行の数の合計。
    blank_lines: usize,
    /// `lines` の先頭から捨てた本物の行の数の合計。
    real_popped: u64,
    /// 並びから先頭で捨てた行の数の合計。
    gap_base: u64,
}

/// 1 つの画面（主画面か代替画面）が持つ画像の配置の数の上限。超えたら古いもの（上の行から）を捨てる。
pub const MAX_PLACEMENTS: usize = 4096;

fn default_tabs(cols: usize) -> Vec<bool> {
    (0..cols).map(|x| x % 8 == 0 && x != 0).collect()
}

impl Buffer {
    pub fn new(rows: usize, cols: usize, max_scrollback: usize, generation: u64) -> Buffer {
        Buffer {
            generation,
            lines: (0..rows)
                .map(|_| Line::blank(cols, Attrs::default()))
                .collect(),
            rows,
            cols,
            max_scrollback,
            cursor: CursorPos::default(),
            saved: None,
            scroll_top: 0,
            scroll_bottom: rows - 1,
            tabs: default_tabs(cols),
            reflow_enabled: true,
            trimmed: 0,
            pushes: Pushes::default(),
            wipes: Wipes::default(),
            relatives: Vec::new(),
            placements_bound: 0,
            placements_added: 0,
            settled: None,
            work: 0,
            gaps: VecDeque::new(),
            blank_lines: 0,
            real_popped: 0,
            gap_base: 0,
        }
    }

    /// 持てる行の数の上限（画面 + スクロールバック）。
    fn max_lines(&self) -> usize {
        self.rows.saturating_add(self.max_scrollback)
    }

    /// 代替画面のバッファ。スクロールバックを持たず、組み直しもしない。
    pub fn new_alt(rows: usize, cols: usize, generation: u64) -> Buffer {
        Buffer {
            reflow_enabled: false,
            ..Buffer::new(rows, cols, 0, generation)
        }
    }

    /// タブ位置が初めのまま（8 列ごと）か（画面の書き出しが使う）。
    pub fn has_default_tabs(&self) -> bool {
        self.tabs == default_tabs(self.cols)
    }

    pub fn scrollback_len(&self) -> usize {
        self.lines.len() + self.blank_lines - self.rows
    }

    /// 仕事量を足す（セル 1 つぶんの処理を 1 とする）。
    pub fn charge(&mut self, n: usize) {
        self.work = self.work.saturating_add(n as u64);
    }

    /// まとめて触ったセル（消す・埋める・ずらす・作る・捨てる・調べる）の分の仕事量を足す。
    pub fn charge_cells(&mut self, cells: usize) {
        self.charge(work::cells(cells));
    }

    fn idx(&self, y: usize) -> usize {
        self.lines.len() - self.rows + y
    }

    #[inline]
    pub fn line(&self, y: usize) -> &Line {
        &self.lines[self.idx(y)]
    }

    #[inline]
    pub fn line_mut(&mut self, y: usize) -> &mut Line {
        let i = self.idx(y);
        let line = &mut self.lines[i];
        line.dirty = true;
        line
    }

    /// 配置を足す。同じ画像の同じ（0 でない）配置の番号があれば、置き換える。
    pub fn add_placement(&mut self, y: usize, p: Placement) {
        if p.placement_id != 0 {
            self.remove_named(p.name());
        }
        self.line_mut(y).placements.push(p);
        self.placements_bound += 1;
        self.placements_added += 1;
        if self.placements_bound > MAX_PLACEMENTS {
            let keep = self.idx(y);
            self.trim_placements(keep);
        }
    }

    /// 配置を数え直し、上限を超えていたら、上の行（同じ行では先に足したもの）から上限の 3/4 まで捨てる。
    /// 少し多めに捨てて、足すたびに数え直さないようにする。いま足した配置（`keep` 番目の行の最後）は
    /// 捨てない。
    fn trim_placements(&mut self, keep: usize) {
        self.charge_cells(self.lines.len());
        let mut count: usize = self.lines.iter().map(|l| l.placements.len()).sum();
        if count > MAX_PLACEMENTS {
            let target = MAX_PLACEMENTS * 3 / 4;
            for (i, line) in self.lines.iter_mut().enumerate() {
                if count <= target {
                    break;
                }
                let len = line.placements.len() - usize::from(i == keep);
                if len == 0 {
                    continue;
                }
                let n = len.min(count - target);
                line.placements.drain(..n);
                line.dirty = true;
                count -= n;
            }
        }
        self.placements_bound = count;
    }

    /// `keep` が偽を返した配置を捨てる。`keep` には、見えている画面の一番上を 0 とした行と配置を渡す。
    /// 捨てた配置の画像の ID を返す。
    pub fn retain_placements(&mut self, mut keep: impl FnMut(i64, &Placement) -> bool) -> Vec<u32> {
        let base = self.scrollback_len() as i64;
        let mut blanks = self.blank_counter();
        let mut removed = Vec::new();
        let mut seen = 0;
        for (i, line) in self.lines.iter_mut().enumerate() {
            if line.placements.is_empty() {
                continue;
            }
            let row = (i + blanks.before(i)) as i64 - base;
            let before = line.placements.len();
            seen += before;
            line.placements.retain(|p| {
                let k = keep(row, p);
                if !k {
                    removed.push(p.image_id);
                }
                k
            });
            if line.placements.len() != before {
                line.dirty = true;
            }
        }
        self.charge_cells(self.lines.len());
        self.charge(seen);
        removed
    }

    /// 画像の配置の数の見積もり（本当の数以上）。
    pub fn placements_bound(&self) -> usize {
        self.placements_bound
    }

    pub fn mark_all_dirty(&mut self) {
        self.charge_cells(self.lines.len());
        for line in &mut self.lines {
            line.dirty = true;
        }
        self.charge_cells(self.gaps.len());
        self.for_each_gap_line(|line| line.dirty = true);
    }

    /// 全部の行（スクロールバックを含む）の「変わった」の印を消す。
    pub fn clear_dirty(&mut self) {
        for line in &mut self.lines {
            line.dirty = false;
        }
        self.for_each_gap_line(|line| line.dirty = false);
    }

    fn erase_attrs(pen: &Attrs) -> Attrs {
        Attrs {
            bg: pen.bg,
            ..Attrs::default()
        }
    }

    /// 行末で折り返して、次の行の頭へ動く。`leftover` は、最後の列が、全角の字が入りきらずに空いた余りか。
    fn wrap_to_next_line(&mut self, pen: &Attrs, leftover: bool) {
        let y = self.cursor.y;
        self.cursor.x = 0;
        if y != self.scroll_bottom {
            // 範囲より下にある画面の最後の行では、次の行が無いので、同じ行の頭から書く
            let wrapped = y + 1 < self.rows;
            let line = self.line_mut(y);
            line.wrapped = wrapped;
            line.leftover = leftover;
            self.index(pen);
            return;
        }
        self.index(pen);
        // 送ると、下端の行の印は下りる（下に入るのは続きの行ではない）ので、送ったあとに付ける。
        // 1 行だけの範囲で、送った行を残さずに捨てたときは、付ける行が無い。
        if self.scroll_top < y || (y == 0 && self.max_scrollback > 0) {
            let i = self.idx(y);
            self.lines[i - 1].wrapped = true;
            self.lines[i - 1].leftover = leftover;
        }
    }

    /// カーソルのある行に、シェルが入力を受けている行の印をつける。
    pub fn mark_input(&mut self) {
        let y = self.cursor.y;
        self.line_mut(y).input = true;
    }

    /// カーソルの位置に、プロンプトの始まりの印をつける。
    pub fn mark_prompt_start(&mut self) {
        let CursorPos { x, y, pending_wrap } = self.cursor;
        self.line_mut(y).prompt = Some(x + usize::from(pending_wrap));
    }

    /// 行 `y` の `x0..x1` のセルを消す。背景色は `pen` のものを使う。
    pub fn erase_cells(&mut self, y: usize, x0: usize, x1: usize, pen: &Attrs) {
        let x1 = x1.min(self.cols);
        if x0 >= x1 {
            return;
        }
        let erase = Self::erase_attrs(pen);
        self.charge_cells(x1 - x0);
        if self.line(y).sized {
            for x in x0..x1 {
                self.clear_sized_at(y, x);
            }
        }
        let line = self.line_mut(y);
        line.clear_overlap(x0);
        line.clear_overlap(x1 - 1);
        for cell in &mut line.cells[x0..x1] {
            *cell = Cell::blank(erase);
        }
        if x0 == 0 && x1 == line.cells.len() {
            line.wrapped = false;
            line.input = false;
            // シェルは、プロンプトの行を消してから描き直す。そのとき `A` を送り直さないシェルもあるので、
            // 始まりの印は残す（前にあった字は消えたので、行の頭から始まる）
            line.prompt = line.prompt.map(|_| 0);
            self.unlink_above(y);
        }
    }

    /// 行 `y` の 1 つ上の行（`y` が 0 ならスクロールバックの最後の行）の、折り返しの印を下ろす。行 `y` を
    /// 消したり、間に行が入ったりして、上の行の続きではなくなったときに呼ぶ。
    fn unlink_above(&mut self, y: usize) {
        // すぐ上が空の行の並び（[`gaps`]）のときは、並びの前の行に当たる。その行も折り返していない。
        let i = self.idx(y);
        if i > 0 {
            self.lines[i - 1].wrapped = false;
        }
    }

    /// カーソルの位置に空のセルを `n` 個入れ、右のセルを押し出す（ICH）。
    pub fn insert_cells(&mut self, n: usize, pen: &Attrs) {
        self.cursor.pending_wrap = false;
        self.insert_cells_at(self.cursor.x, n, pen);
    }

    /// カーソルの行の `x` 列に空のセルを `n` 個入れ、右のセルを押し出す。
    fn insert_cells_at(&mut self, x: usize, n: usize, pen: &Attrs) {
        let (y, cols) = (self.cursor.y, self.cols);
        let n = n.min(cols - x);
        let erase = Self::erase_attrs(pen);
        self.clear_sized_from(y, x);
        self.charge_cells(2 * cols);
        self.line_mut(y).insert_blanks(x, n, Cell::blank(erase));
        self.repair_line_sized(y);
    }

    /// カーソルの位置から `n` 個のセルを消し、右のセルを詰める（DCH）。
    pub fn delete_cells(&mut self, n: usize, pen: &Attrs) {
        let (x, y, cols) = (self.cursor.x, self.cursor.y, self.cols);
        let n = n.min(cols - x);
        let erase = Self::erase_attrs(pen);
        self.cursor.pending_wrap = false;
        self.clear_sized_from(y, x);
        self.charge_cells(2 * cols);
        self.line_mut(y).delete_cells(x, n, Cell::blank(erase));
        self.repair_line_sized(y);
    }

    /// スクロール範囲の全部の行で、`x` 列に空の列を `n` 個入れ、右の列を押し出す（SR・DECIC）。
    pub fn insert_columns(&mut self, x: usize, n: usize, pen: &Attrs) {
        self.shift_columns(x, n, pen, Line::insert_blanks);
    }

    /// スクロール範囲の全部の行で、`x` 列から `n` 列を消し、右の列を詰める（SL・DECDC）。
    pub fn delete_columns(&mut self, x: usize, n: usize, pen: &Attrs) {
        self.shift_columns(x, n, pen, Line::delete_cells);
    }

    /// スクロール範囲の全部の行に `shift` をする。どの行も右端の字が動くので、続きの行とのつながりを切る。
    /// 複数の行にまたがる字は、行がそろって動くので、範囲の端か `x` で切れなければ残る。
    fn shift_columns(
        &mut self,
        x: usize,
        n: usize,
        pen: &Attrs,
        shift: fn(&mut Line, usize, usize, Cell),
    ) {
        let n = n.min(self.cols - x);
        if n == 0 {
            return;
        }
        let blank = Cell::blank(Self::erase_attrs(pen));
        let (top, bottom) = (self.scroll_top, self.scroll_bottom);
        self.charge_cells((bottom - top + 1).saturating_mul(2 * self.cols));
        for y in top..=bottom {
            let line = self.line_mut(y);
            shift(line, x, n, blank.clone());
            line.wrapped = false;
        }
        self.unlink_above(top);
        self.repair_sized(top, bottom);
    }

    /// 全部のセルを `c` で埋める（DECALN）。
    pub fn fill(&mut self, c: char) {
        self.charge_cells(self.rows.saturating_mul(self.cols));
        for y in 0..self.rows {
            let line = self.line_mut(y);
            for cell in &mut line.cells {
                *cell = Cell {
                    content: Content::Char(c),
                    width: 1,
                    attrs: Attrs::default(),
                };
            }
            line.wrapped = false;
            line.input = false;
            line.prompt = None;
        }
        self.unlink_above(0);
        self.repair_sized(0, self.rows - 1);
    }

    /// 大きさを変える。主画面は折り返した行を組み直す（`reflow`）。代替画面は組み直さず、はみ出した
    /// 列を切り詰める（xterm.js と同じ）。
    pub fn resize(&mut self, rows: usize, cols: usize) {
        self.resize_rows(rows);
        if cols != self.cols {
            self.degrade_sized();
            if self.reflow_enabled {
                self.reflow(cols);
            } else {
                for line in &mut self.lines {
                    line.resize(cols);
                }
                self.for_each_gap_line(|line| line.resize(cols));
                self.cols = cols;
                // 折り返し待ちは解く。広げたときは、右端だった字の右から続ける（xterm.js と同じ）
                let release = |x: &mut usize, pending: &mut bool| {
                    *x += usize::from(std::mem::take(pending));
                };
                release(&mut self.cursor.x, &mut self.cursor.pending_wrap);
                if let Some(s) = &mut self.saved {
                    release(&mut s.x, &mut s.pending_wrap);
                }
            }
            // 広げた分には既定のタブ位置を足す
            let old = self.tabs.len();
            let defaults = default_tabs(cols);
            self.tabs.resize(cols, false);
            if old < cols {
                self.tabs[old..].copy_from_slice(&defaults[old..]);
            }
        }
        self.repair_sized_abs(0, self.lines.len() - 1);
        self.scroll_top = 0;
        self.scroll_bottom = rows - 1;
        self.cursor.y = self.cursor.y.min(rows - 1);
        self.cursor.x = self.cursor.x.min(cols - 1);
        if let Some(s) = &mut self.saved {
            s.y = s.y.min(rows - 1);
            s.x = s.x.min(cols - 1);
        }
        self.mark_all_dirty();
    }

    /// 行の数だけを変える（xterm.js 6.0.0 と同じ）。
    /// 減るとき: カーソルより下の行を捨て、足りなければ上の行をスクロールバックへ送る。
    /// 増えるとき: カーソルが最下行でスクロールバックがあれば、そこから行を引き戻す。
    /// そうでなければ下に空行を足す。
    fn resize_rows(&mut self, rows: usize) {
        if rows < self.rows {
            let remove = self.rows - rows;
            let below = self.rows - 1 - self.cursor.y;
            let drop_bottom = remove.min(below);
            for _ in 0..drop_bottom {
                self.lines.pop_back();
            }
            if let Some(last) = self.lines.back_mut().filter(|_| drop_bottom > 0) {
                last.wrapped = false;
            }
            let shifted = remove - drop_bottom;
            self.cursor.y -= shifted;
            if let Some(s) = &mut self.saved {
                s.y = s.y.saturating_sub(shifted);
            }
            self.rows = rows;
            let excess = self.total_lines().saturating_sub(self.max_lines());
            self.drop_front(excess, usize::MAX);
        } else if rows > self.rows {
            let add = rows - self.rows;
            let pulled = if self.cursor.y == self.rows - 1 {
                add.min(self.scrollback_len())
            } else {
                0
            };
            // 画面に戻す行が空の行の並びの中なら、その分を本物の行にする。
            self.materialize_last(self.rows + pulled);
            for _ in pulled..add {
                self.lines
                    .push_back(Line::blank(self.cols, Attrs::default()));
            }
            self.cursor.y += pulled;
            if let Some(s) = &mut self.saved {
                s.y += pulled;
            }
            self.rows = rows;
        }
    }
}
