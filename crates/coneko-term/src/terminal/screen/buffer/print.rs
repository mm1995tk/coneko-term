//! 字を 1 つ書く処理（ふつうの字・全角の字・結合文字・つながる絵文字）。
//!
//! 結合文字・ZWJ のあとの字・絵文字の肌の色・国旗の 2 字目は直前のセルに足し、絵文字の異体字選択子などで 2 セルぶんになったら右へ
//! 広げる。行末での折り返しと、DECAWM が切れているときの上書きもここで決める。上書きする前の後始末
//! （全角の字の相方や、複数のセルにまたがる字の全体を消す）は [`super::sized`] の
//! [`Buffer::prepare_overwrite`] を使う。

use unicode_width::UnicodeWidthStr;

use super::super::cell::joins_emoji;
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

    /// 直前のセルに字を足す。足せなかったら（直前のセルが無い・上限に達している）false。`insert` なら、字が
    /// 2 セルぶんになるとき、右のセルを 1 つ押し出す。
    fn append_to_previous(&mut self, c: char, insert: bool) -> bool {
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
            if insert {
                self.insert_cells_at(tx + 1, 1, &attrs);
            }
            self.prepare_overwrite(y, tx + 1);
            let line = self.line_mut(y);
            line.cells[tx].width = 2;
            line.cells[tx + 1] = Cell::wide_tail(attrs);
            line.leftover &= tx + 2 < cols;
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

    /// 幅のある字 `c` が、肌の色か国旗の 2 字目として、直前のセルの字につながるか。
    fn joins_previous_emoji(&self, c: char) -> bool {
        self.combine_target().is_some_and(|tx| {
            let cell = &self.line(self.cursor.y).cells[tx];
            !cell.is_sized() && joins_emoji(&cell.text(), c)
        })
    }

    #[inline(always)]
    fn previous_ends_with_zwj(&self) -> bool {
        let Some(tx) = self.combine_target() else {
            return false;
        };
        matches!(&self.line(self.cursor.y).cells[tx].content,
            Content::Cluster(s) if s.ends_with('\u{200D}'))
    }

    /// 行末に入りきらない全角の字のために、右端のセルを空けて次の行へ折り返す。
    fn wrap_wide(&mut self, pen: &Attrs) {
        // 次の行で、大きな字（OSC 66）の下の行を飛び越えた先にも入りきらなければ、また折り返す。
        // 1 回ごとに下の行へ移るか送るので終わる。範囲より下の最後の行では動かないので、回数で止める。
        for _ in 0..=self.rows {
            let (x, y) = (self.cursor.x, self.cursor.y);
            if x + 1 < self.cols {
                return;
            }
            self.prepare_overwrite(y, x);
            self.line_mut(y).cells[x] = Cell::default();
            self.wrap_to_next_line(pen, true);
            self.skip_block_tails(pen);
        }
        self.cursor.x = self.cursor.x.min(self.cols - 2);
    }

    /// 字を 1 つ書く。`width` は字の幅（0 は結合文字）。`insert`（IRM）なら、字が新しく使うセルの分だけ、
    /// 右のセルを押し出す。
    // 最も熱い経路なので、[`super::super::Screen::print`] と同じく、呼ぶ所に展開させる。
    #[inline(always)]
    pub fn print(&mut self, c: char, width: usize, pen: &Attrs, wraparound: bool, insert: bool) {
        self.charge(1);
        if width == 0 {
            self.append_to_previous(c, insert);
            return;
        }
        // ZWJ のあとの幅のある字・絵文字の肌の色・国旗の 2 字目は前の字につなぐ。つなげないときは、普通の字として書く。
        // 絵文字より前の字（ほとんどの字）では、絵文字がつながるかを調べない。
        let joins =
            self.previous_ends_with_zwj() || c >= '\u{1F1E6}' && self.joins_previous_emoji(c);
        if joins && self.append_to_previous(c, insert) {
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
        if width == 2 && self.cursor.x + 1 >= self.cols {
            // 行末に全角の字が入りきらない（xterm.js と同じ）
            if self.cols < 2 {
                return;
            }
            if wraparound {
                self.wrap_wide(pen);
            } else {
                self.cursor.x = self.cols - 2;
            }
        }
        let (x, y) = (self.cursor.x, self.cursor.y);
        if insert {
            self.insert_cells_at(x, width, pen);
        }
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
            // 右端に字を書いたので、折り返しの余りではなくなる
            self.line_mut(y).leftover = false;
            self.cursor.x = self.cols - 1;
            self.cursor.pending_wrap = true;
        } else {
            self.cursor.x = x + width;
        }
    }
}

#[cfg(test)]
mod tests {
    //! 字を 1 つ書く処理（[`super::super::print`]）を `Buffer` の上で確かめる。端末の命令から通した検査は
    //! `crate::screen` と `crate::semantics::display::text` の検査にあり、ここではそこで見ていない、触った行の印
    //! （dirty）・仕事量・右端で広がる字・大きさの変更の後のセルとカーソルを見る。

    use super::super::*;
    use unicode_width::UnicodeWidthChar;

    /// `s` を 1 字ずつ、字の幅を付けて書く（`Screen::print` と同じ幅の決め方）。
    fn print_str(b: &mut Buffer, s: &str, wraparound: bool) {
        let pen = Attrs::default();
        for c in s.chars() {
            let width = c.width().unwrap_or(0);
            b.print(c, width, &pen, wraparound, false);
        }
    }

    fn row_text(b: &Buffer, y: usize) -> String {
        b.line(y)
            .cells
            .iter()
            .map(|c| {
                if c.is_empty() {
                    " ".to_string()
                } else {
                    c.text()
                }
            })
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    /// 相方のいない全角の字の半分が無いか。
    fn assert_no_orphan_halves(b: &Buffer) {
        for (i, line) in b.lines.iter().enumerate() {
            let n = line.cells.len();
            for x in 0..n {
                let c = &line.cells[x];
                if c.is_wide() {
                    assert!(
                        x + 1 < n && line.cells[x + 1].is_wide_tail(),
                        "line {i} col {x}"
                    );
                }
                if c.is_wide_tail() {
                    assert!(x > 0 && line.cells[x - 1].is_wide(), "line {i} col {x}");
                }
            }
        }
    }

    /// ふつうの字・全角の字・結合文字・ZWJ でつなぐ字は、どれも 1 字につき仕事量 1 で、
    /// 書いた行だけに dirty の印をつける。
    #[test]
    fn printing_charges_one_per_char_and_marks_only_the_written_row() {
        for s in [
            "a",
            "あ",
            "e\u{301}",
            "\u{1F468}\u{200D}\u{1F469}",
            "\u{2764}\u{FE0F}",
        ] {
            let mut b = Buffer::new(3, 10, 0, 0);
            b.cursor.y = 1;
            b.clear_dirty();
            b.work = 0;
            print_str(&mut b, s, true);
            assert_eq!(b.work, s.chars().count() as u64, "{s:?}");
            let dirty: Vec<bool> = (0..3).map(|y| b.line(y).dirty).collect();
            assert_eq!(dirty, [false, true, false], "{s:?}");
        }
    }

    /// 異体字選択子で 2 セルぶんになった字は右へ広げ、行末に届いたら折り返し待ちにする。
    /// 右端の列にある字は広げられないので 1 セルのまま。
    #[test]
    fn a_char_widened_at_the_right_edge() {
        let mut b = Buffer::new(2, 4, 0, 0);
        print_str(&mut b, "ab\u{2764}\u{FE0F}", true);
        let cells = &b.line(0).cells;
        assert_eq!(cells[2].width, 2);
        assert!(cells[3].is_wide_tail());
        assert_eq!((b.cursor.x, b.cursor.pending_wrap), (3, true));
        print_str(&mut b, "c", true);
        assert!(b.line(0).wrapped);
        assert_eq!(row_text(&b, 1), "c");

        let mut b = Buffer::new(2, 4, 0, 0);
        print_str(&mut b, "abc\u{2764}\u{FE0F}", true);
        let cells = &b.line(0).cells;
        assert_eq!(cells[3].text(), "\u{2764}\u{FE0F}");
        assert_eq!(cells[3].width, 1);
        assert_eq!((b.cursor.x, b.cursor.pending_wrap), (3, true));
    }

    /// 全角の字の右半分に結合文字の付いた字を上書きすると、左半分も消える。結合文字は、上書きした字に付く。
    #[test]
    fn overwriting_a_wide_char_with_a_combining_mark() {
        let mut b = Buffer::new(2, 6, 0, 0);
        print_str(&mut b, "あ\u{3099}い", true);
        b.cursor.x = 1;
        print_str(&mut b, "e\u{301}", true);
        let cells = &b.line(0).cells;
        assert!(cells[0].is_empty());
        assert_eq!(cells[1].text(), "e\u{301}");
        assert_eq!(cells[2].text(), "い");
        assert_eq!(b.cursor.x, 2);
        assert_no_orphan_halves(&b);
    }

    /// 列の数を変えた後も、全角の字・結合文字の付いた字は 1 つのセル（と相方）にまとまったままで、
    /// カーソルは最後に書いた字の右にある。
    #[test]
    fn wide_and_combined_chars_survive_a_column_change() {
        for alt in [false, true] {
            for cols in [3, 5, 8] {
                let mut b = if alt {
                    Buffer::new_alt(3, 6, 0)
                } else {
                    Buffer::new(3, 6, 10, 0)
                };
                print_str(&mut b, "aあ\u{3099}e\u{301}", true);
                b.resize(3, cols);
                assert_no_orphan_halves(&b);
                let text: String = (0..3).map(|y| row_text(&b, y)).collect();
                if alt {
                    // 代替画面は組み直さず、はみ出した列を切り詰める
                    let expected = ["aあ\u{3099}", "aあ\u{3099}e\u{301}", "aあ\u{3099}e\u{301}"];
                    assert_eq!(
                        text,
                        expected[[3, 5, 8].iter().position(|&c| c == cols).unwrap()]
                    );
                    assert_eq!(b.cursor.x, 4.min(cols - 1), "cols {cols}");
                } else {
                    assert_eq!(text, "aあ\u{3099}e\u{301}", "cols {cols}");
                    let y = b.cursor.y;
                    let line = b.line(y);
                    let last = line.cells[..b.cursor.x.min(cols)]
                        .iter()
                        .rposition(|c| !c.is_empty() && !c.is_wide_tail());
                    assert_eq!(line.cells[last.unwrap()].text(), "e\u{301}", "cols {cols}");
                }
            }
        }
    }
}
