//! 字を 1 つ書く処理（ふつうの字・全角の字・結合文字・ZWJ でつなぐ字）。
//!
//! 結合文字と ZWJ のあとの字は直前のセルに足し、絵文字の異体字選択子などで 2 セルぶんになったら右へ
//! 広げる。行末での折り返しと、DECAWM が切れているときの上書きもここで決める。上書きする前の後始末
//! （全角の字の相方や、複数のセルにまたがる字の全体を消す）は [`super::sized`] の
//! [`Buffer::prepare_overwrite`] を使う。

use unicode_width::UnicodeWidthStr;

use super::{Attrs, Buffer, Cell, Content};

impl Buffer {
    /// 結合文字をつける先のセルの x。
    fn combine_target(&self) -> Option<usize> {
        let x = if self.cursor.pending_wrap {
            self.cursor.x
        } else {
            self.cursor.x.checked_sub(1)?
        };
        let line = self.line(self.cursor.y);
        let x = if line.cells[x].is_wide_tail() {
            x.checked_sub(1)?
        } else {
            x
        };
        (!line.cells[x].is_empty()).then_some(x)
    }

    /// 直前のセルに字を足す。足せなかったら（直前のセルが無い・上限に達している）false。
    fn append_to_previous(&mut self, c: char) -> bool {
        let Some(tx) = self.combine_target() else {
            return false;
        };
        let (y, cols) = (self.cursor.y, self.cols);
        if self.line(y).cells[tx].is_sized() {
            return false;
        }
        let line = self.line_mut(y);
        if !line.cells[tx].push_char(c) {
            return false;
        }
        // 絵文字の異体字選択子などで、字が 2 セルぶんになるときは右へ広げる
        let cell = &line.cells[tx];
        if cell.width == 1 && tx + 1 < cols && UnicodeWidthStr::width(cell.text().as_str()) == 2 {
            let attrs = cell.attrs;
            line.clear_overlap(tx + 1);
            line.cells[tx].width = 2;
            line.cells[tx + 1] = Cell::wide_tail(attrs);
            if !self.cursor.pending_wrap {
                if tx + 2 >= self.cols {
                    self.cursor.x = self.cols - 1;
                    self.cursor.pending_wrap = true;
                } else {
                    self.cursor.x = tx + 2;
                }
            }
        }
        true
    }

    fn previous_ends_with_zwj(&self) -> bool {
        let Some(tx) = self.combine_target() else {
            return false;
        };
        matches!(&self.line(self.cursor.y).cells[tx].content,
            Content::Cluster(s) if s.ends_with('\u{200D}'))
    }

    /// 字を 1 つ書く。`width` は字の幅（0 は結合文字）。
    pub fn print(&mut self, c: char, width: usize, pen: &Attrs, wraparound: bool) {
        self.charge(1);
        if width == 0 {
            self.append_to_previous(c);
            return;
        }
        // ZWJ のあとの幅のある字は前の字につなぐ。つなげないときは、普通の字として書く。
        if self.previous_ends_with_zwj() && self.append_to_previous(c) {
            return;
        }
        if self.cursor.pending_wrap {
            if wraparound {
                self.wrap_to_next_line(pen);
            } else {
                self.cursor.pending_wrap = false;
            }
        }
        self.skip_block_tails(pen);
        if width == 2 && self.cursor.x + 1 >= self.cols {
            // 行末に全角の字が入りきらない（xterm.js と同じ）
            if self.cols < 2 {
                return;
            }
            if wraparound {
                let (x, y) = (self.cursor.x, self.cursor.y);
                self.prepare_overwrite(y, x);
                self.line_mut(y).cells[x] = Cell::default();
                self.wrap_to_next_line(pen);
            } else {
                self.cursor.x = self.cols - 2;
            }
        }
        let (x, y) = (self.cursor.x, self.cursor.y);
        self.prepare_overwrite(y, x);
        if width == 2 {
            self.prepare_overwrite(y, x + 1);
        }
        let line = self.line_mut(y);
        line.cells[x] = Cell {
            content: Content::Char(c),
            width: width as u8,
            attrs: *pen,
        };
        if width == 2 {
            line.cells[x + 1] = Cell::wide_tail(*pen);
        }
        if x + width >= self.cols {
            self.cursor.x = self.cols - 1;
            self.cursor.pending_wrap = true;
        } else {
            self.cursor.x = x + width;
        }
    }
}
