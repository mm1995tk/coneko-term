//! 複数のセルにまたがる字（OSC 66 の text sizing）の置き方と、欠けた字の検出と後始末。
//!
//! 1 つの字は四角（[`SizedBlock`]）として、縦 `scale` 行・横 `cols` 列のセルに同じ四角を指す
//! [`Content::Sized`] を置いて表す。上書き・消去・スクロール・行の挿入や削除・大きさの変更で四角の一部が
//! 消えたら、残りのセルも消して、字の一部だけが残らないようにする。列の数を変える前には、ふつうの大きさの
//! 字に戻す。

use std::sync::Arc;

use unicode_width::UnicodeWidthStr;

use super::{Attrs, Buffer, Cell, Content};
use crate::terminal::screen::cell::{SizedBlock, MAX_SCALE};

impl Buffer {
    /// 行 `y` の `x` のセルを上書きする前の後始末。複数のセルにまたがる字なら全体を消し、
    /// 全角の字なら相方を消す。
    pub(super) fn prepare_overwrite(&mut self, y: usize, x: usize) {
        if self.line(y).sized {
            self.clear_sized_at(y, x);
        }
        self.line_mut(y).clear_overlap(x);
    }

    /// 行 `y` の `x` 列から右に、複数のセルにまたがる字があれば全体を消す。
    pub(super) fn clear_sized_from(&mut self, y: usize, x: usize) {
        if self.line(y).sized {
            self.charge_cells(self.cols - x);
            for x in x..self.cols {
                let tall = matches!(&self.line(y).cells[x].content,
                    Content::Sized { block, .. } if block.scale > 1);
                if tall {
                    self.clear_sized_at(y, x);
                }
            }
        }
    }

    /// 行 `y` の `x` のセルが複数のセルにまたがる字の一部なら、その字を全部のセルから消す。
    pub(super) fn clear_sized_at(&mut self, y: usize, x: usize) {
        let i = self.idx(y);
        self.clear_sized_abs(i, x);
    }

    /// `lines` の `i` 番目の行の `x` のセルについて `clear_sized_at` と同じことをする。
    fn clear_sized_abs(&mut self, i: usize, x: usize) {
        let Content::Sized { block, dx, dy } = &self.lines[i].cells[x].content else {
            return;
        };
        let block = Arc::clone(block);
        let oi = i as isize - isize::from(*dy);
        let ox = x as isize - isize::from(*dx);
        self.work = self
            .work
            .saturating_add(u64::from(block.scale) * u64::from(block.cols));
        for r in 0..isize::from(block.scale) {
            for c in 0..isize::from(block.cols) {
                let (li, cx) = (oi + r, ox + c);
                if li < 0 || cx < 0 || li as usize >= self.lines.len() {
                    continue;
                }
                let line = &mut self.lines[li as usize];
                let Some(cell) = line.cells.get_mut(cx as usize) else {
                    continue;
                };
                if matches!(&cell.content, Content::Sized { block: b, .. } if Arc::ptr_eq(b, &block))
                {
                    *cell = Cell::default();
                    line.dirty = true;
                }
            }
        }
    }

    /// カーソルが、複数のセルにまたがる字の 2 行目より下の行の上にあるとき、その行のぶんを
    /// 飛び越える（OSC 66 の仕様。DECAWM に関わらず、行末まで飛び越えたら折り返す）。
    pub(super) fn skip_block_tails(&mut self, pen: &Attrs) {
        // 1 回ごとに右へ進むか次の行へ移るので終わる。念のための上限。
        for _ in 0..self.cols * usize::from(MAX_SCALE) {
            let (x, y) = (self.cursor.x, self.cursor.y);
            if self.cursor.pending_wrap || !self.line(y).sized {
                return;
            }
            self.charge(1);
            let Content::Sized { block, dx, dy } = &self.line(y).cells[x].content else {
                return;
            };
            if *dy == 0 {
                return;
            }
            let nx = x + usize::from(block.cols - dx);
            if nx < self.cols {
                self.cursor.x = nx;
            } else {
                self.cursor.x = self.cols - 1;
                self.cursor.pending_wrap = true;
                self.wrap_to_next_line(pen, false);
            }
        }
    }

    /// 複数のセルにまたがる字を、カーソルの位置に書く。入りきらない字は捨てる。
    /// 書いたあと、カーソルは同じ行の右へ動く。
    pub fn print_sized(&mut self, block: SizedBlock, pen: &Attrs, wraparound: bool) {
        self.charge(1);
        let (cols, rows) = (usize::from(block.cols), usize::from(block.scale));
        if cols == 0 || cols > self.cols || rows > self.rows {
            return;
        }
        if self.cursor.pending_wrap {
            if wraparound {
                self.wrap_to_next_line(pen, false);
            } else {
                self.cursor.pending_wrap = false;
            }
        }
        self.skip_block_tails(pen);
        if self.cursor.x + cols > self.cols {
            if wraparound {
                self.wrap_to_next_line(pen, false);
                self.skip_block_tails(pen);
            }
            self.cursor.x = self.cursor.x.min(self.cols - cols);
        }
        // 下に収まらなければ、範囲をスクロールして場所を作る
        let y = self.cursor.y;
        let (top, bottom) = if (self.scroll_top..=self.scroll_bottom).contains(&y) {
            (self.scroll_top, self.scroll_bottom)
        } else {
            (0, self.rows - 1)
        };
        if y + rows - 1 > bottom {
            if rows > bottom - top + 1 {
                return;
            }
            let n = y + rows - 1 - bottom;
            self.scroll_up(top, bottom, n, pen);
            self.cursor.y -= n;
        }
        let (x0, y0) = (self.cursor.x, self.cursor.y);
        let block = Arc::new(block);
        self.charge(rows * cols);
        for r in 0..rows {
            for c in 0..cols {
                self.prepare_overwrite(y0 + r, x0 + c);
            }
            let line = self.line_mut(y0 + r);
            line.sized = true;
            line.leftover &= x0 + cols < line.cells.len();
            for c in 0..cols {
                line.cells[x0 + c] = Cell {
                    content: Content::Sized {
                        block: Arc::clone(&block),
                        dx: c as u8,
                        dy: r as u8,
                    },
                    width: if r == 0 && c == 0 { cols as u8 } else { 0 },
                    attrs: *pen,
                };
            }
        }
        if x0 + cols >= self.cols {
            self.cursor.x = self.cols - 1;
            self.cursor.pending_wrap = true;
        } else {
            self.cursor.x = x0 + cols;
        }
    }

    /// `top..=bottom` の行（見えている画面の行番号）とその近くで、欠けた複数のセルにまたがる字を
    /// 消す。スクロールや行の挿入・削除などで四角が切れたときに呼ぶ。
    pub(super) fn repair_sized(&mut self, top: usize, bottom: usize) {
        let lo = self.idx(top).saturating_sub(usize::from(MAX_SCALE));
        let hi = (self.idx(bottom) + usize::from(MAX_SCALE)).min(self.lines.len() - 1);
        self.repair_sized_abs(lo, hi);
    }

    /// 行 `y` の、切れた 1 行の四角を消す（ICH・DCH のあと）。
    pub(super) fn repair_line_sized(&mut self, y: usize) {
        let i = self.idx(y);
        self.repair_sized_abs(i, i);
    }

    /// 先頭の行を捨てて、四角の上の行だけがなくなったかもしれないとき、残りの欠片を消す。
    pub(super) fn repair_sized_top(&mut self) {
        let hi = usize::from(MAX_SCALE).min(self.lines.len() - 1);
        self.repair_sized_abs(0, hi);
    }

    pub(super) fn repair_sized_abs(&mut self, lo: usize, hi: usize) {
        self.charge_cells(hi + 1 - lo);
        for i in lo..=hi {
            if !self.lines[i].sized {
                continue;
            }
            let mut checked = self.cols;
            let mut any = false;
            for x in 0..self.cols.min(self.lines[i].cells.len()) {
                if self.lines[i].cells[x].is_sized() {
                    checked += self.sized_check_cost(i, x);
                    if self.sized_intact(i, x) {
                        any = true;
                    } else {
                        self.clear_sized_abs(i, x);
                        // 同じ行の隣のセルも消えているかもしれない
                    }
                }
            }
            self.lines[i].sized = any;
            self.charge_cells(checked);
        }
    }

    /// [`Buffer::sized_intact`] が調べるセルの数。四角の左上のセルは四角の全部、ほかは左上の 1 つ。
    fn sized_check_cost(&self, i: usize, x: usize) -> usize {
        match &self.lines[i].cells[x].content {
            Content::Sized {
                block,
                dx: 0,
                dy: 0,
            } => usize::from(block.scale) * usize::from(block.cols),
            _ => 1,
        }
    }

    /// `lines` の `i` 番目の行の `x` のセルが、欠けていない四角の一部か。
    fn sized_intact(&self, i: usize, x: usize) -> bool {
        let Content::Sized { block, dx, dy } = &self.lines[i].cells[x].content else {
            return true;
        };
        let (oi, ox) = (i as isize - isize::from(*dy), x as isize - isize::from(*dx));
        let at = |r: isize, c: isize| -> Option<&Content> {
            let (li, cx) = (oi + r, ox + c);
            if li < 0 || cx < 0 {
                return None;
            }
            self.lines
                .get(li as usize)?
                .cells
                .get(cx as usize)
                .map(|cell| &cell.content)
        };
        let ok = |r: isize, c: isize| {
            matches!(at(r, c), Some(Content::Sized { block: b, dx, dy })
                if Arc::ptr_eq(b, block) && isize::from(*dx) == c && isize::from(*dy) == r)
        };
        if *dx == 0 && *dy == 0 {
            (0..isize::from(block.scale)).all(|r| (0..isize::from(block.cols)).all(|c| ok(r, c)))
        } else {
            ok(0, 0)
        }
    }

    /// 複数のセルにまたがる字を、ふつうの大きさの字に戻す。列の数を変えるときに、四角が組み直しで
    /// 崩れないよう先に呼ぶ。字は左上のセルに残し、ほかのセルは空にする。
    pub(super) fn degrade_sized(&mut self) {
        for line in &mut self.lines {
            if !line.sized {
                continue;
            }
            line.sized = false;
            for x in 0..line.cells.len() {
                let Content::Sized { block, dx, dy } = line.cells[x].content.clone() else {
                    continue;
                };
                let attrs = line.cells[x].attrs;
                if dx != 0 || dy != 0 {
                    line.cells[x] = Cell::blank(Self::erase_attrs(&attrs));
                    continue;
                }
                let width = UnicodeWidthStr::width(&*block.text)
                    .clamp(1, 2)
                    .min(usize::from(block.cols));
                let mut chars = block.text.chars();
                let content = match (chars.next(), chars.next()) {
                    (Some(c), None) => Content::Char(c),
                    _ => Content::Cluster(block.text.clone()),
                };
                line.cells[x] = Cell {
                    content,
                    width: width as u8,
                    attrs,
                };
                if width == 2 && x + 1 < line.cells.len() {
                    line.cells[x + 1] = Cell::wide_tail(attrs);
                }
            }
            line.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    //! 複数のセルにまたがる字（[`super::super::sized`]）を `Buffer` の上で確かめる。OSC 66 の命令から通した
    //! 検査は 結合テスト（`tests/terminal/text_sizing.rs`）にあり、ここではそこで見ていない、
    //! 字の一部を壊したときに残りが全部の行から消えること、触った行の dirty の印、全角の字との重なりを見る。

    use super::super::*;
    use crate::terminal::screen::cell::{Align, SizedBlock};

    fn block(text: &str, scale: u8, cols: u8) -> SizedBlock {
        SizedBlock {
            text: text.into(),
            cols,
            scale,
            numerator: 0,
            denominator: 0,
            vertical: Align::default(),
            horizontal: Align::default(),
        }
    }

    /// どの行にも四角のセルが残っていないか。
    fn no_sized_cells(b: &Buffer) -> bool {
        b.lines
            .iter()
            .all(|l| l.cells.iter().all(|c| !c.is_sized()))
    }

    /// 行 1・2、列 2・3 に、縦 2 行・横 2 列の字を置き、印を消した画面。
    fn placed() -> Buffer {
        let pen = Attrs::default();
        let mut b = Buffer::new(4, 6, 0, 0);
        b.cursor.x = 2;
        b.cursor.y = 1;
        b.print_sized(block("A", 2, 2), &pen, true);
        for (y, x) in [(1, 2), (1, 3), (2, 2), (2, 3)] {
            assert!(b.line(y).cells[x].is_sized());
        }
        b.clear_dirty();
        b
    }

    /// 四角のどのセルを書き換えても（ふつうの字で上書き・一部だけの消去・全角の字が半分重なる）、
    /// 四角の残りは両方の行から消え、その 2 行に dirty の印がつき、ほかの行にはつかない。
    #[test]
    fn breaking_any_cell_clears_the_whole_block_from_every_row() {
        let pen = Attrs::default();
        type Op = fn(&mut Buffer, &Attrs);
        let ops: [(&str, Op); 4] = [
            ("print on the top row", |b, pen| {
                b.cursor.x = 3;
                b.cursor.y = 1;
                b.print('x', 1, pen, true, false);
            }),
            ("erase one cell of the lower row", |b, pen| {
                b.erase_cells(2, 3, 4, pen)
            }),
            ("wide char over the left edge", |b, pen| {
                b.cursor.x = 1;
                b.cursor.y = 1;
                b.print('あ', 2, pen, true, false);
            }),
            ("insert cells on the lower row", |b, pen| {
                b.cursor.x = 0;
                b.cursor.y = 2;
                b.insert_cells(1, pen);
            }),
        ];
        for (name, op) in ops {
            let mut b = placed();
            op(&mut b, &pen);
            assert!(no_sized_cells(&b), "{name}");
            let dirty: Vec<bool> = (0..4).map(|y| b.line(y).dirty).collect();
            assert_eq!(dirty, [false, true, true, false], "{name}");
        }
    }

    /// 四角の上の行だけを範囲の外へ送ると、下の行の欠片も消える。
    #[test]
    fn scrolling_away_the_top_row_clears_the_rest() {
        let pen = Attrs::default();
        let mut b = placed();
        b.scroll_up(0, 1, 1, &pen);
        assert!(no_sized_cells(&b));
    }

    /// 列の数を変えると、字は左上のセルにふつうの大きさで残り、四角のセルはどこにも残らない。
    /// 行の数だけを変えたときは、四角を切らない限りそのまま残る。
    #[test]
    fn resizing_degrades_or_keeps_the_block() {
        let mut b = placed();
        b.resize(4, 8);
        assert!(no_sized_cells(&b));
        let found: Vec<String> = b
            .lines
            .iter()
            .flat_map(|l| l.cells.iter())
            .filter(|c| !c.is_empty())
            .map(|c| c.text())
            .collect();
        assert_eq!(found, ["A"]);

        let mut b = placed();
        b.resize(5, 6);
        let sized = b
            .lines
            .iter()
            .map(|l| l.cells.iter().filter(|c| c.is_sized()).count())
            .sum::<usize>();
        assert_eq!(sized, 4);
    }
}
