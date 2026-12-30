//! 選択の範囲の計算。範囲を字にする、ダブルクリックの単語、トリプルクリックの行。
//!
//! 位置は、スクロールバックと見えている画面をつなげた行の並び（0 がスクロールバックの
//! 一番古い行。代替画面ではスクロールバックが無いので、画面の 0 行目）での
//! `(行, 列)`。範囲は `[start, end)`（`end` は含まない）。
//!
//! 範囲の関数は、画面の中身を読んで計算するだけで、状態を持たない。選択の状態
//! （起点と終点、選択の単位、履歴から行が捨てられたときの補正）は、同じファイルの [`Selection`] が持つ。
//! [`Selection`] は端末の外にあり、ビューごとに持てる。xterm.js 6.0.0 の `SelectionService`
//! に合わせてある。
//!
//! # 選択の状態
//!
//! どこからどこまでを、どの単位（セル・単語・行）で選んでいるかを覚える。
//!
//! [`Selection`] は端末にも画面にも入っていない。画面を読む操作は、呼ぶたびに `&Screen` を
//! 受け取る。1 台の端末を複数のビューで見せるときは、ビューごとに別の [`Selection`] を持てば、
//! 互いに干渉しない。
//!
//! クリックの回数の判定、ドラッグ、座標の変換、スクロール、コピー、ハイライトの描画は
//! ホスト（ビュー）の仕事で、ここには無い。
//!
//! # ホストが守る決まり
//!
//! - 端末に書き込んだあとと、大きさを変えたあとに、[`Selection::sync`] を呼ぶ。行の並びが
//!   変わっていたら（主画面と代替画面の切り替え、列や行の数の変更、初期状態に戻した、スクロールバックの行を
//!   動かない行の間に戻した）、選択を消す。消した選択は、大きさや画面を元に戻しても戻らない。
//!
//! 画面全体が消されたとき（`clear` や Ctrl+L）は、選んだ字の一部でも画面にあれば、選択を消す。スクロールバックに
//! 残っている字だけの選択と、画面の一部だけを消したときの選択は、消さない。
//!
//! 画面かスクロールバックの上から行が捨てられたときは、何も呼ばなくてよい。位置を
//! `Screen::scrollback_trimmed` を足した通し番号で覚えているので、範囲を読むときに今の行の
//! 番号に直り、捨てられた行にかかった分は切り詰められる。スクロール範囲の下に動かない行を残して行が送られた
//! ときも同じで、動いた字の上の端は字に、動かない行の上の端はその行に付いたままになる。
use super::{Cell, Line, Screen};

/// 単語の区切りの既定の字（xterm.js 6.0.0 の `wordSeparator` の既定。空白も区切り）。
pub const DEFAULT_WORD_SEPARATORS: &str = " ()[]{}',\"`";

/// 行の並びの中での位置。大小は行、列の順。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    /// 行。
    pub row: usize,
    /// 列（0 始まり）。
    pub col: usize,
}

impl Pos {
    /// 位置。
    pub fn new(row: usize, col: usize) -> Pos {
        Pos { row, col }
    }
}

/// 行の数（スクロールバック + 画面）。
pub fn total_rows(screen: &Screen) -> usize {
    screen.scrollback_len() + screen.rows()
}

fn line(screen: &Screen, row: usize) -> &Line {
    let sb = screen.scrollback_len();
    if row < sb {
        screen.scrollback_row(row)
    } else {
        screen.row(row - sb)
    }
}

/// `row` 行目から、折り返しでつながった行の範囲 `(最初の行, 最後の行)` を出す。
fn logical_line(screen: &Screen, row: usize) -> (usize, usize) {
    let total = total_rows(screen);
    let mut first = row;
    while first > 0 && line(screen, first - 1).is_wrapped() {
        first -= 1;
    }
    let mut last = row;
    while last + 1 < total && line(screen, last).is_wrapped() {
        last += 1;
    }
    (first, last)
}

/// 行のうち、折り返しでつながった行全体 `[start, end)`。
pub fn line_range(screen: &Screen, row: usize) -> (Pos, Pos) {
    let row = row.min(total_rows(screen) - 1);
    let (first, last) = logical_line(screen, row);
    (Pos::new(first, 0), Pos::new(last, screen.cols()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Separator,
}

fn classify(cell: &Cell, separators: &str) -> Class {
    match cell.text().chars().next() {
        None | Some(' ') => Class::Space,
        Some(c) if separators.contains(c) => Class::Separator,
        Some(_) => Class::Word,
    }
}

/// `(row, col)` の字を含む単語 `[start, end)`。折り返しでつながった行をまたぐ。
///
/// 区切りの字（`separators`。空白は区切りでなくても空白として扱う）でない字が続く範囲が単語。
/// 空白の上なら空白が続く範囲、区切りの字の上ならその 1 字だけ。全角の字は左右で 1 字。
pub fn word_at(screen: &Screen, row: usize, col: usize, separators: &str) -> (Pos, Pos) {
    let total = total_rows(screen);
    let row = row.min(total - 1);
    let cols = screen.cols();
    let (first, last) = logical_line(screen, row);
    // 行をつなげたセルの並び。`i` 番目は (first + i / cols, i % cols)
    let n = (last - first + 1) * cols;
    let cell_at = |i: usize| &line(screen, first + i / cols).cells()[i % cols];
    // 全角の右半分は左半分として扱う
    let head = |mut i: usize| {
        while i > 0 && (cell_at(i).is_wide_tail() || cell_at(i).is_sized_tail_right()) {
            i -= 1;
        }
        i
    };
    let pos_of = |i: usize| Pos::new(first + i / cols, i % cols);
    let class_at = |i: usize| {
        // 入りきらなかった余りは、次の行の頭の字に合わせる
        let leftover = i % cols == cols - 1
            && i + 1 < n
            && line(screen, first + i / cols).ends_with_leftover();
        classify(cell_at(head(i + usize::from(leftover))), separators)
    };
    let at = head((row - first) * cols + col.min(cols - 1));
    let class = class_at(at);
    let mut start = at;
    let mut end = at + 1;
    if class != Class::Separator {
        while start > 0 && class_at(start - 1) == class {
            start = head(start - 1);
        }
        while end < n && class_at(end) == class {
            end += 1;
        }
    }
    let start_pos = pos_of(start);
    let end_pos = if end % cols == 0 {
        // 行の最後まで: 次の行の頭ではなく、その行の端（列の数）にする
        Pos::new(first + end / cols - 1, cols)
    } else {
        pos_of(end)
    };
    (start_pos, end_pos)
}

/// `(row, col)` のセルを含む字が占める列 `[start, end)`。全角の字なら 2 列、複数のセルに
/// またがる字ならその幅。ドラッグで選ぶ範囲の端を、字の切れ目にそろえるために使う。
///
/// 行の並びの外なら `(col, col + 1)`。
pub fn char_span(screen: &Screen, row: usize, col: usize) -> (usize, usize) {
    let cols = screen.cols();
    if row >= total_rows(screen) || col >= cols {
        return (col, col + 1);
    }
    let cells = line(screen, row).cells();
    // 同じ行で横に続く字の一部か（縦に続く部分は、その行では字の頭として扱う）
    let tail = |c: usize| cells[c].is_wide_tail() || cells[c].is_sized_tail_right();
    let mut start = col;
    while start > 0 && tail(start) {
        start -= 1;
    }
    let mut end = col + 1;
    while end < cols && tail(end) {
        end += 1;
    }
    (start, end)
}

/// 範囲 `[start, end)` の字。
///
/// - 折り返しでつながった行は、改行を入れずにつなげる。それ以外は `\n` で区切る。
/// - 行末の何も書かれていないセルは捨てる（折り返す行の末尾は、空白として残す。ただし、次の行の頭の
///   全角の字が入りきらなかった余りは捨てる）。
/// - 全角の字は 1 字。空のセルは、行の途中なら空白。
pub fn text(screen: &Screen, start: Pos, end: Pos) -> String {
    let total = total_rows(screen);
    if total == 0 || start >= end {
        return String::new();
    }
    let cols = screen.cols();
    let last_row = end.row.min(total - 1);
    let end = if end.row > last_row {
        Pos::new(last_row, cols)
    } else {
        end
    };
    let mut out = String::new();
    for row in start.row..=last_row {
        let l = line(screen, row);
        let c0 = if row == start.row {
            start.col.min(cols)
        } else {
            0
        };
        let c1 = if row == end.row {
            end.col.min(cols)
        } else {
            cols
        };
        let wraps = l.is_wrapped() && row < last_row;
        let cells = l.cells();
        // 折り返さない行は、最後に字のあるセルまで
        let mut stop = c1;
        if !wraps {
            while stop > c0 && cells[stop - 1].is_empty() {
                stop -= 1;
            }
        } else if stop == cols && stop > c0 && l.ends_with_leftover() {
            stop -= 1;
        }
        for cell in &cells[c0.min(stop)..stop] {
            match cell.text() {
                s if s.is_empty() && !cell.is_continuation() => out.push(' '),
                s => out.push_str(&s),
            }
        }
        if !wraps && row < last_row {
            out.push('\n');
        }
    }
    out
}

/// 選択の単位。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionKind {
    /// セル（ドラッグ）。
    Cell,
    /// 単語（ダブルクリック）。
    Word,
    /// 折り返しでつながった行（トリプルクリック）。
    Line,
}

/// 押した場所が、セルの左右どちらの半分か。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellSide {
    /// 左半分。
    Left,
    /// 右半分。
    Right,
}

/// 選択の範囲 `[start, end)`（`end` は含まない）。位置は今の行の番号。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionRange {
    /// 始まり。
    pub start: Pos,
    /// 終わり（含まない）。列は、行の端なら列の数になる。
    pub end: Pos,
}

/// 通し番号（行の番号に `Screen::scrollback_trimmed` を足したもの）での位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Stable {
    row: u64,
    col: usize,
}

/// 今の行の番号に直した位置。捨てられた行は負になる。
type Current = (i128, usize);

/// 行の並びの素性。これが変わると、覚えている位置は別の行を指す。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Layout {
    /// 画面のバッファの世代の番号。主画面と代替画面でも、作り直す前と後でも違う。
    generation: u64,
    rows: usize,
    cols: usize,
}

impl Layout {
    fn of(screen: &Screen) -> Layout {
        Layout {
            generation: screen.generation(),
            rows: screen.rows(),
            cols: screen.cols(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    kind: SelectionKind,
    /// 起点・終点が、セルではなく字の切れ目（列は 0 から列の数まで）か。
    edges: bool,
    /// 起点。単語・行のときは、その単位の `[anchor, anchor_end)`。
    anchor: Stable,
    anchor_end: Stable,
    /// 終点。単語・行のときは、その単位の `[head, head_end)`。
    head: Stable,
    head_end: Stable,
    /// 選び始めたときの行の並びの素性。
    layout: Layout,
    /// 上の 4 つの通し番号を決めたときの、下に動かない行を残した行送りで押し出した行の数の合計。
    pushed: u64,
    /// 上の 4 つの通し番号を決めたときまでに、画面全体を消した回数。
    wiped: u64,
}

/// 選択の状態。使い方と、ホストが守る決まりは、このモジュールの説明にある。
///
/// ドラッグの範囲の端は、押した場所がセルの左右どちらの半分か（[`CellSide`]）を渡せば、
/// 字の切れ目で決める（xterm や Terminal.app と同じ）。字の左半分から右半分へ動かせば、
/// その 1 字を選ぶ。渡さなければ、押したセルから今のセルまでを、両端を含めて選ぶ
/// （同じセルなら選ばない）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    held: Option<Held>,
    separators: String,
}

impl Default for Selection {
    fn default() -> Selection {
        Selection::new()
    }
}

impl Selection {
    /// 何も選んでいない状態。単語の区切りは [`DEFAULT_WORD_SEPARATORS`]。
    pub fn new() -> Selection {
        Selection {
            held: None,
            separators: DEFAULT_WORD_SEPARATORS.to_string(),
        }
    }

    /// 単語の区切りの字。
    pub fn word_separators(&self) -> &str {
        &self.separators
    }

    /// 単語の区切りの字を変える。次に単語を選ぶときから使う。
    pub fn set_word_separators(&mut self, separators: impl Into<String>) {
        self.separators = separators.into();
    }

    /// 行の並びが、選び始めたときから変わっていたら（主画面と代替画面の切り替え、列や行の
    /// 数の変更、初期状態に戻したなど）、または選んだ字のある画面が全部消されていたら、選択を消す。端末に書き込んだ
    /// あとと、大きさを変えたあとに呼ぶ。
    ///
    /// 同じ大きさへの変更では消さない（行の並びが変わらない）。
    pub fn sync(&mut self, screen: &Screen) {
        self.held = self.current(screen);
    }

    /// 覚えている選択を、今の通し番号に直したもの。行の並びが変わっていたら `None`。
    fn current(&self, screen: &Screen) -> Option<Held> {
        let held = self.held.filter(|h| h.layout == Layout::of(screen))?;
        let (pushes, wipes) = (screen.pushes(), screen.wipes());
        // 選んだ後に画面全体が消され、選んだ字が（一部でも）そこにあった
        let end = held.anchor_end.max(held.head_end);
        let last_at = |pushed| {
            let row = pushes.follow_to(held.pushed, pushed, end.row)?;
            // 字の切れ目で選んだ範囲が行の頭で終わるなら、その行の字は含まない
            Some(if held.edges && end.col == 0 {
                row.saturating_sub(1)
            } else {
                row
            })
        };
        if wipes.erased(held.wiped, last_at) {
            return None;
        }
        let follow = |p: Stable| {
            let row = pushes.follow(held.pushed, p.row)?;
            Some(Stable { row, ..p })
        };
        Some(Held {
            anchor: follow(held.anchor)?,
            anchor_end: follow(held.anchor_end)?,
            head: follow(held.head)?,
            head_end: follow(held.head_end)?,
            pushed: pushes.total(),
            wiped: wipes.count(),
            ..held
        })
    }

    /// `at` から選び始める。`kind` が単語か行なら、その単語・行をすぐ選ぶ。
    /// `side` は、押した場所がセルの左右どちらの半分か（セルのときだけ使う）。
    pub fn start(&mut self, screen: &Screen, kind: SelectionKind, at: Pos, side: Option<CellSide>) {
        let p = clamp(screen, at);
        let layout = Layout::of(screen);
        let pushed = screen.pushes().total();
        let wiped = screen.wipes().count();
        self.held = Some(match kind {
            SelectionKind::Cell => {
                let a = stable(
                    screen,
                    match side {
                        Some(side) => edge(screen, p, side),
                        None => p,
                    },
                );
                Held {
                    kind,
                    edges: side.is_some(),
                    anchor: a,
                    anchor_end: a,
                    head: a,
                    head_end: a,
                    layout,
                    pushed,
                    wiped,
                }
            }
            SelectionKind::Word | SelectionKind::Line => {
                let (s, e) = self.unit(screen, kind, p);
                let (s, e) = (stable(screen, s), stable(screen, e));
                Held {
                    kind,
                    edges: false,
                    anchor: s,
                    anchor_end: e,
                    head: s,
                    head_end: e,
                    layout,
                    pushed,
                    wiped,
                }
            }
        });
    }

    /// ドラッグして `at` まで広げる（選び始めていなければ何もしない）。`side` は、`at` が
    /// セルの左右どちらの半分か。字の切れ目で選び始めていて `side` が無ければ、左として扱う。
    pub fn extend(&mut self, screen: &Screen, at: Pos, side: Option<CellSide>) {
        self.sync(screen);
        let Some(held) = self.held else { return };
        let p = clamp(screen, at);
        let (head, head_end) = match held.kind {
            SelectionKind::Cell => {
                let h = if held.edges {
                    edge(screen, p, side.unwrap_or(CellSide::Left))
                } else {
                    p
                };
                let h = stable(screen, h);
                (h, h)
            }
            kind => {
                let (s, e) = self.unit(screen, kind, p);
                (stable(screen, s), stable(screen, e))
            }
        };
        self.held = Some(Held {
            head,
            head_end,
            ..held
        });
    }

    /// 今の選択を `at` まで広げる（Shift を押したクリック）。選択が無ければ、`at` から
    /// セルの単位で選び始める。`side` は、`at` がセルの左右どちらの半分か。
    ///
    /// 広げたあとの単位はセルになる。`side` があれば、動かさない側は `at` から遠いほうの端。
    /// 無ければ、`at` が選択より前なら選択の最後のセル、そうでなければ選択の先頭。
    pub fn extend_to(&mut self, screen: &Screen, at: Pos, side: Option<CellSide>) {
        let Some(r) = self.range(screen) else {
            self.start(screen, SelectionKind::Cell, at, side);
            return;
        };
        let p = clamp(screen, at);
        let (anchor, head) = match side {
            Some(side) => {
                let e = edge(screen, p, side);
                (if e < r.start { r.end } else { r.start }, e)
            }
            None => {
                // 最後のセルは `end` の 1 つ前。字の切れ目で選んだ範囲は終わりが行の頭
                // （列 0）になることがあり、そのときは前の行の最後の列。`range` は空の
                // 範囲を返さないので、終わりが列 0 なら `end.row` は 1 以上
                let last = if r.end.col == 0 {
                    Pos::new(r.end.row - 1, screen.cols().saturating_sub(1))
                } else {
                    Pos::new(r.end.row, r.end.col - 1)
                };
                (if p < r.start { last } else { r.start }, p)
            }
        };
        let (anchor, head) = (stable(screen, anchor), stable(screen, head));
        self.held = Some(Held {
            kind: SelectionKind::Cell,
            edges: side.is_some(),
            anchor,
            anchor_end: anchor,
            head,
            head_end: head,
            layout: Layout::of(screen),
            pushed: screen.pushes().total(),
            wiped: screen.wipes().count(),
        });
    }

    /// 全部（スクロールバックも）を選ぶ。
    pub fn select_all(&mut self, screen: &Screen) {
        let anchor = stable(screen, Pos::new(0, 0));
        let head = stable(
            screen,
            Pos::new(total_rows(screen) - 1, screen.cols().saturating_sub(1)),
        );
        self.held = Some(Held {
            kind: SelectionKind::Cell,
            edges: false,
            anchor,
            anchor_end: anchor,
            head,
            head_end: head,
            layout: Layout::of(screen),
            pushed: screen.pushes().total(),
            wiped: screen.wipes().count(),
        });
    }

    /// 選択を消す。
    pub fn clear(&mut self) {
        self.held = None;
    }

    /// 今の範囲。選択が無い・空（押しただけで動かしていない）・全部が履歴から捨てられた
    /// ときは `None`。一部が捨てられたときは、残った先頭まで切り詰める。
    ///
    /// 行の並びが選び始めたときと違うときも `None`（覚えている位置が別の行を指すため）。
    pub fn range(&self, screen: &Screen) -> Option<SelectionRange> {
        let held = self.current(screen)?;
        let trimmed = screen.scrollback_trimmed();
        let cur = |p: Stable| -> Current { (i128::from(p.row) - i128::from(trimmed), p.col) };
        let (a, c) = (cur(held.anchor), cur(held.head));
        let (mut start, end) = match held.kind {
            SelectionKind::Cell => {
                if a == c {
                    return None;
                }
                let (lo, hi) = if a < c { (a, c) } else { (c, a) };
                if held.edges {
                    // 字の切れ目どうしの範囲
                    (lo, hi)
                } else {
                    (lo, (hi.0, hi.1 + 1))
                }
            }
            SelectionKind::Word | SelectionKind::Line => {
                (a.min(c), cur(held.anchor_end).max(cur(held.head_end)))
            }
        };
        // 捨てられた行にかかった分は切る
        if end.0 < 0 {
            return None;
        }
        if start.0 < 0 {
            start = (0, 0);
        }
        if start >= end {
            return None;
        }
        let pos = |p: Current| Pos::new(p.0 as usize, p.1);
        Some(SelectionRange {
            start: pos(start),
            end: pos(end),
        })
    }

    /// 選択があるか（[`Selection::range`] が `Some` か）。
    pub fn is_active(&self, screen: &Screen) -> bool {
        self.range(screen).is_some()
    }

    /// 選んだ字（[`text`] と同じ決まり）。選択が無ければ空文字列。
    pub fn text(&self, screen: &Screen) -> String {
        self.range(screen)
            .map(|r| text(screen, r.start, r.end))
            .unwrap_or_default()
    }

    /// `row` 行目（今の行の番号）のうち、選ばれている列 `[開始, 終わり)`。ハイライトの描画に
    /// 使う。その行に選択が無ければ `None`。表示位置から行の番号への変換は呼ぶ側がする。
    pub fn columns_in_row(&self, screen: &Screen, row: usize) -> Option<(usize, usize)> {
        let r = self.range(screen)?;
        if row < r.start.row || row > r.end.row {
            return None;
        }
        let c0 = if row == r.start.row { r.start.col } else { 0 };
        let c1 = if row == r.end.row {
            r.end.col
        } else {
            screen.cols()
        };
        (c1 > c0).then_some((c0, c1))
    }

    fn unit(&self, screen: &Screen, kind: SelectionKind, p: Pos) -> (Pos, Pos) {
        match kind {
            SelectionKind::Word => word_at(screen, p.row, p.col, &self.separators),
            _ => line_range(screen, p.row),
        }
    }
}

fn stable(screen: &Screen, p: Pos) -> Stable {
    Stable {
        row: p.row as u64 + screen.scrollback_trimmed(),
        col: p.col,
    }
}

fn clamp(screen: &Screen, p: Pos) -> Pos {
    Pos::new(
        p.row.min(total_rows(screen).saturating_sub(1)),
        p.col.min(screen.cols().saturating_sub(1)),
    )
}

/// `p` のセルの `side` の半分から近いほうの、字の切れ目。全角の字なら、左のセルは字の左端、
/// 右のセルは字の右端。
fn edge(screen: &Screen, p: Pos, side: CellSide) -> Pos {
    let (s, e) = char_span(screen, p.row, p.col);
    // 字の幅を 1 としたときの、押した場所（セルの 1/4 か 3/4）が半分以上か
    let quarter = match side {
        CellSide::Left => 1,
        CellSide::Right => 3,
    };
    let right = 4 * (p.col - s) + quarter >= 2 * (e - s).max(1);
    Pos::new(p.row, if right { e } else { s })
}
