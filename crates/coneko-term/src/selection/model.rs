//! 選択の状態。どこからどこまでを、どの単位（セル・単語・行）で選んでいるかを覚える。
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
//!   変わっていたら（主画面と代替画面の切り替え、列や行の数の変更）、選択を消す。消した
//!   選択は、大きさや画面を元に戻しても戻らない。
//! - 端末を初期状態に戻したとき（`Terminal::reset`）は、[`Selection::clear`] を呼ぶ。
//!   画面を見ただけでは、初期状態に戻したことは分からない。
//!
//! スクロールバックの上から行が捨てられたときは、何も呼ばなくてよい。位置を
//! `Screen::scrollback_trimmed` を足した通し番号で覚えているので、範囲を読むときに今の行の
//! 番号に直り、捨てられた行にかかった分は切り詰められる。

use super::{char_span, line_range, text, total_rows, word_at, Pos, DEFAULT_WORD_SEPARATORS};
use crate::screen::Screen;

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
    alt: bool,
    rows: usize,
    cols: usize,
}

impl Layout {
    fn of(screen: &Screen) -> Layout {
        Layout {
            alt: screen.is_alt_screen(),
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
    /// 数の変更）、選択を消す。端末に書き込んだあとと、大きさを変えたあとに呼ぶ。
    ///
    /// 同じ大きさへの変更では消さない（行の並びが変わらない）。
    pub fn sync(&mut self, screen: &Screen) {
        if self.held.is_some_and(|h| h.layout != Layout::of(screen)) {
            self.held = None;
        }
    }

    /// `at` から選び始める。`kind` が単語か行なら、その単語・行をすぐ選ぶ。
    /// `side` は、押した場所がセルの左右どちらの半分か（セルのときだけ使う）。
    pub fn start(&mut self, screen: &Screen, kind: SelectionKind, at: Pos, side: Option<CellSide>) {
        let p = clamp(screen, at);
        let layout = Layout::of(screen);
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
        let held = self.held.filter(|h| h.layout == Layout::of(screen))?;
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

    /// 選んだ字（[`text`](super::text) と同じ決まり）。選択が無ければ空文字列。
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Terminal;

    fn term(rows: usize, cols: usize, input: &str) -> Terminal {
        let mut t = Terminal::with_screen(Screen::with_scrollback(rows, cols, 100));
        t.write(input.as_bytes());
        t
    }

    fn p(row: usize, col: usize) -> Pos {
        Pos::new(row, col)
    }

    fn range(sel: &Selection, s: &Screen) -> Option<(Pos, Pos)> {
        sel.range(s).map(|r| (r.start, r.end))
    }

    fn drag(sel: &mut Selection, s: &Screen, from: Pos, to: Pos) {
        sel.start(s, SelectionKind::Cell, from, None);
        sel.extend(s, to, None);
    }

    #[test]
    fn drag_selects_both_ends_in_either_direction() {
        let t = term(3, 20, "hello world\r\nsecond line");
        let s = t.screen();
        let mut sel = Selection::new();
        assert_eq!(sel.range(s), None);
        drag(&mut sel, s, p(0, 6), p(0, 10));
        assert_eq!(range(&sel, s), Some((p(0, 6), p(0, 11))));
        assert_eq!(sel.text(s), "world");
        drag(&mut sel, s, p(0, 10), p(0, 6));
        assert_eq!(range(&sel, s), Some((p(0, 6), p(0, 11))));
        drag(&mut sel, s, p(0, 6), p(1, 5));
        assert_eq!(sel.text(s), "world\nsecond");
        drag(&mut sel, s, p(1, 5), p(0, 6));
        assert_eq!(sel.text(s), "world\nsecond");
    }

    #[test]
    fn press_without_moving_selects_nothing() {
        let t = term(2, 10, "abc");
        let s = t.screen();
        let mut sel = Selection::new();
        sel.start(s, SelectionKind::Cell, p(0, 1), None);
        assert!(!sel.is_active(s));
        sel.extend(s, p(0, 1), None);
        assert!(!sel.is_active(s));
        assert_eq!(sel.text(s), "");
    }

    #[test]
    fn extend_without_start_does_nothing() {
        let t = term(2, 10, "abc");
        let mut sel = Selection::new();
        sel.extend(t.screen(), p(0, 2), None);
        assert_eq!(sel.range(t.screen()), None);
    }

    #[test]
    fn with_sides_the_ends_are_the_borders_between_characters() {
        let t = term(3, 20, "shj platform");
        let s = t.screen();
        let mut sel = Selection::new();
        // 1 字の左半分から右半分へ: その 1 字
        sel.start(s, SelectionKind::Cell, p(0, 0), Some(CellSide::Left));
        sel.extend(s, p(0, 0), Some(CellSide::Right));
        assert_eq!(range(&sel, s), Some((p(0, 0), p(0, 1))));
        // 同じ半分の中: 選ばない
        sel.start(s, SelectionKind::Cell, p(0, 1), Some(CellSide::Left));
        sel.extend(s, p(0, 1), Some(CellSide::Left));
        assert_eq!(sel.range(s), None);
        // 右半分から、右の字の左半分へ: 切れ目が同じなので選ばない
        sel.start(s, SelectionKind::Cell, p(0, 1), Some(CellSide::Right));
        sel.extend(s, p(0, 2), Some(CellSide::Left));
        assert_eq!(sel.range(s), None);
        // 後ろから前へ
        sel.start(s, SelectionKind::Cell, p(0, 2), Some(CellSide::Right));
        sel.extend(s, p(0, 0), Some(CellSide::Left));
        assert_eq!(sel.text(s), "shj");
    }

    #[test]
    fn with_sides_a_wide_character_is_selected_whole() {
        let t = term(2, 10, "aあいb");
        let s = t.screen();
        let mut sel = Selection::new();
        // 「あ」の左のセルの右半分から、右のセルの右半分へ
        sel.start(s, SelectionKind::Cell, p(0, 1), Some(CellSide::Right));
        sel.extend(s, p(0, 2), Some(CellSide::Right));
        assert_eq!(range(&sel, s), Some((p(0, 1), p(0, 3))));
        assert_eq!(sel.text(s), "あ");
        // 右のセルの左半分は、字の真ん中より右なので右端
        sel.start(s, SelectionKind::Cell, p(0, 0), Some(CellSide::Left));
        sel.extend(s, p(0, 2), Some(CellSide::Left));
        assert_eq!(sel.text(s), "aあ");
    }

    #[test]
    fn without_sides_wide_characters_are_read_once() {
        let t = term(2, 10, "あいう");
        let s = t.screen();
        let mut sel = Selection::new();
        drag(&mut sel, s, p(0, 0), p(0, 3));
        assert_eq!(sel.text(s), "あい");
    }

    #[test]
    fn word_then_drag_extends_by_words_in_both_directions() {
        let t = term(2, 30, "foo bar-baz qux");
        let s = t.screen();
        let mut sel = Selection::new();
        sel.start(s, SelectionKind::Word, p(0, 5), None);
        assert_eq!(sel.text(s), "bar-baz");
        sel.extend(s, p(0, 13), None);
        assert_eq!(sel.text(s), "bar-baz qux");
        sel.extend(s, p(0, 1), None);
        assert_eq!(sel.text(s), "foo bar-baz");
    }

    #[test]
    fn word_separators_can_be_changed() {
        let t = term(2, 30, "foo bar-baz");
        let s = t.screen();
        let mut sel = Selection::new();
        assert_eq!(sel.word_separators(), DEFAULT_WORD_SEPARATORS);
        sel.set_word_separators(" -");
        sel.start(s, SelectionKind::Word, p(0, 5), None);
        assert_eq!(sel.text(s), "bar");
    }

    #[test]
    fn word_with_wide_characters() {
        let t = term(2, 10, "あい う");
        let s = t.screen();
        let mut sel = Selection::new();
        sel.start(s, SelectionKind::Word, p(0, 3), None);
        assert_eq!(range(&sel, s), Some((p(0, 0), p(0, 4))));
        assert_eq!(sel.text(s), "あい");
    }

    #[test]
    fn line_selects_the_wrapped_lines_and_drag_extends_by_lines() {
        let t = term(5, 5, "abcdefghijk\r\nxyz\r\nlast");
        let s = t.screen();
        let mut sel = Selection::new();
        sel.start(s, SelectionKind::Line, p(1, 2), None);
        assert_eq!(range(&sel, s), Some((p(0, 0), p(2, 5))));
        assert_eq!(sel.text(s), "abcdefghijk");
        sel.extend(s, p(3, 0), None);
        assert_eq!(sel.text(s), "abcdefghijk\nxyz");
        sel.start(s, SelectionKind::Line, p(3, 1), None);
        sel.extend(s, p(0, 0), None);
        assert_eq!(sel.text(s), "abcdefghijk\nxyz");
    }

    #[test]
    fn extend_to_keeps_the_first_cell_or_the_last_cell() {
        let t = term(2, 20, "0123456789");
        let s = t.screen();
        let mut sel = Selection::new();
        drag(&mut sel, s, p(0, 2), p(0, 4));
        sel.extend_to(s, p(0, 7), None);
        assert_eq!(sel.text(s), "234567");
        // 選択より前を押すと、最後のセルを残して前へ広げる
        sel.extend_to(s, p(0, 0), None);
        assert_eq!(sel.text(s), "01234567");
    }

    #[test]
    fn extend_to_with_a_side_keeps_the_far_end() {
        let t = term(2, 20, "0123456789");
        let s = t.screen();
        let mut sel = Selection::new();
        sel.start(s, SelectionKind::Cell, p(0, 2), Some(CellSide::Left));
        sel.extend(s, p(0, 4), Some(CellSide::Right));
        assert_eq!(sel.text(s), "234");
        sel.extend_to(s, p(0, 7), Some(CellSide::Right));
        assert_eq!(sel.text(s), "234567");
        sel.extend_to(s, p(0, 0), Some(CellSide::Left));
        assert_eq!(sel.text(s), "01234567");
    }

    #[test]
    fn extend_to_before_a_selection_that_ends_at_the_head_of_a_row() {
        let t = term(3, 10, "0123456789abcdefghij");
        let s = t.screen();
        let mut sel = Selection::new();
        // 字の切れ目で選ぶと、終わりが次の行の頭（列 0）になる
        sel.start(s, SelectionKind::Cell, p(0, 5), Some(CellSide::Left));
        sel.extend(s, p(1, 0), Some(CellSide::Left));
        assert_eq!(range(&sel, s), Some((p(0, 5), p(1, 0))));
        assert_eq!(sel.text(s), "56789");
        // 左右の無い Shift を押したクリックで前へ広げても、終わりは動かない
        sel.extend_to(s, p(0, 2), None);
        assert_eq!(sel.text(s), "23456789");
    }

    #[test]
    fn extend_to_without_a_selection_starts_one() {
        let t = term(2, 20, "0123456789");
        let s = t.screen();
        let mut sel = Selection::new();
        sel.extend_to(s, p(0, 2), None);
        assert_eq!(sel.range(s), None);
        sel.extend(s, p(0, 4), None);
        assert_eq!(sel.text(s), "234");
    }

    #[test]
    fn select_all_and_clear() {
        let t = term(3, 10, "ab\r\ncd");
        let s = t.screen();
        let mut sel = Selection::new();
        sel.select_all(s);
        assert_eq!(range(&sel, s), Some((p(0, 0), p(2, 10))));
        assert_eq!(sel.text(s), "ab\ncd\n");
        sel.clear();
        assert_eq!(sel.range(s), None);
    }

    #[test]
    fn positions_outside_the_screen_are_clamped() {
        let t = term(2, 5, "ab\r\ncd");
        let s = t.screen();
        let mut sel = Selection::new();
        drag(&mut sel, s, p(0, 0), p(99, 99));
        assert_eq!(range(&sel, s), Some((p(0, 0), p(1, 5))));
    }

    #[test]
    fn columns_in_row_gives_the_columns_of_each_row() {
        let t = term(4, 10, "0123456789abcdefghijklm");
        let s = t.screen();
        let mut sel = Selection::new();
        drag(&mut sel, s, p(0, 1), p(2, 2));
        assert_eq!(sel.columns_in_row(s, 0), Some((1, 10)));
        assert_eq!(sel.columns_in_row(s, 1), Some((0, 10)));
        assert_eq!(sel.columns_in_row(s, 2), Some((0, 3)));
        assert_eq!(sel.columns_in_row(s, 3), None);
        sel.clear();
        assert_eq!(sel.columns_in_row(s, 0), None);
    }
}
