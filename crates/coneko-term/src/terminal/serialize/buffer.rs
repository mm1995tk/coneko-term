//! 1 枚の画面: scrollback と見えている行、タブ位置、スクロール範囲、保存したカーソル、カーソルの位置
//! （折り返し待ちを含む）を書く。

use super::{num, Out};
use crate::screen::cell::{Attrs, Content};
use crate::screen::{Buffer, Line};
use coneko_term_codec::command::screen::cursor;
use coneko_term_codec::command::screen::{erase, index, scroll, tab};

impl Out {
    /// 1 枚分の画面を書く。`scrollback` が真なら、新しいほうから `max_scrollback` 行の scrollback も。
    pub(super) fn buffer(&mut self, buf: &Buffer, max_scrollback: usize, scrollback: bool) {
        let (rows, cols) = (buf.rows, buf.cols);
        if scrollback {
            let total = buf.scrollback_len();
            let n = total.min(max_scrollback);
            if n > 0 {
                let lines: Vec<&Line> = buf.all_lines().skip(total - n).take(n).collect();
                self.rows(&lines, cols, rows, false);
                // 書いた行を、画面の外（scrollback）へ押し出す。
                self.set_pen(Attrs::default());
                self.cup(0, rows - 1);
                for _ in 0..n.min(rows) {
                    index::write_line_feed(&mut self.buf);
                }
            }
        }
        let lines: Vec<&Line> = (0..rows).map(|y| buf.line(y)).collect();
        self.rows(&lines, cols, rows, true);
        self.set_pen(Attrs::default());

        // タブ位置が初めのままでなければ、置き直す。
        let default_tabs: Vec<bool> = (0..cols).map(|x| x % 8 == 0 && x != 0).collect();
        if buf.tabs != default_tabs {
            tab::write_clear_all_tabs(&mut self.buf);
            for (x, _) in buf.tabs.iter().enumerate().filter(|(_, &t)| t) {
                self.cha(x);
                tab::write_tab_set(&mut self.buf);
            }
        }
        // スクロール範囲（決めるとカーソルが左上へ行く）。
        if (buf.scroll_top, buf.scroll_bottom) != (0, rows - 1) {
            scroll::write_scroll_region(
                &mut self.buf,
                num(buf.scroll_top + 1),
                num(buf.scroll_bottom + 1),
            );
        }
        if let Some(s) = buf.saved {
            self.place_cursor(buf, s.x, s.y, s.pending_wrap, false);
            self.set_pen(s.attrs);
            cursor::write_save_cursor(&mut self.buf);
        }
        // 動いていない主画面のカーソル。動いている画面のカーソルは、最後に置き直す。
        self.place_cursor(
            buf,
            buf.cursor.x,
            buf.cursor.y,
            buf.cursor.pending_wrap,
            false,
        );
    }

    /// カーソルを置く。`origin` が真なら、スクロール範囲の上端からの行で。折り返し待ちは、
    /// 右端のセルの字を書き直して作る（字は変わらない）。
    pub(super) fn place_cursor(
        &mut self,
        buf: &Buffer,
        x: usize,
        y: usize,
        pending: bool,
        origin: bool,
    ) {
        let row = if origin {
            y.saturating_sub(buf.scroll_top)
        } else {
            y
        };
        self.cup(x, row);
        if !pending {
            return;
        }
        let cells = buf.line(y).cells();
        let Some(cell) = cells.get(x) else { return };
        let (at, cell) = match cell.content {
            Content::WideTail if x > 0 => (x - 1, &cells[x - 1]),
            _ => (x, cell),
        };
        if matches!(cell.content, Content::Char(_) | Content::Cluster(_)) {
            self.cup(at, row);
            self.set_pen(cell.attrs);
            self.text(cell);
        } else if cell.content == Content::Empty {
            // 空のセルは字を書けない。空白を書いてから ECH で消す（ECH は折り返し待ちを動かさない）。
            self.set_pen(cell.attrs);
            self.buf.push(b' ');
            erase::write_erase_characters(&mut self.buf, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    //! 1 枚の画面の書き出し。scrollback の行数、保存したカーソル、折り返し待ちのカーソル、タブ位置、スクロール範囲と原点モード。
    //!
    //! 書き戻しの検査の道具（`replay` など）は、親（`serialize.rs`）のテストに置く。

    use super::super::tests::*;

    #[test]
    fn limits_scrollback_to_the_requested_rows() {
        let mut t = term();
        for i in 0..40 {
            w(&mut t, &format!("row {i}\r\n"));
        }
        let b = replay(&t, 5000);
        assert_eq!(b.screen().scrollback_len(), t.screen().scrollback_len());

        let bytes = t.serialize(3);
        let mut c = term();
        c.write(&bytes);
        let s = c.screen();
        assert_eq!(s.scrollback_len(), 3);
        let total = t.screen().scrollback_len();
        for i in 0..3 {
            assert_eq!(
                s.scrollback_row(i).cells(),
                t.screen().scrollback_row(total - 3 + i).cells()
            );
        }
        for y in 0..ROWS {
            assert_eq!(s.row(y).cells(), t.screen().row(y).cells());
        }

        let none = t.serialize(0);
        let mut d = term();
        d.write(&none);
        assert_eq!(d.screen().scrollback_len(), 0);
        for y in 0..ROWS {
            assert_eq!(d.screen().row(y).cells(), t.screen().row(y).cells());
        }
    }

    #[test]
    fn fewer_scrollback_rows_than_screen_rows() {
        let mut t = term();
        for i in 0..(ROWS + 2) {
            w(&mut t, &format!("r{i}\r\n"));
        }
        assert!(t.screen().scrollback_len() < ROWS);
        replay(&t, 5000);
    }

    #[test]
    fn saved_cursor_and_pen() {
        let mut t = term();
        w(&mut t, "\x1b[2;3H\x1b[31;1m\x1b7\x1b[5;7H\x1b[32mtext");
        let mut b = replay(&t, 5000);
        let mut a = t;
        w(&mut a, "\x1b8");
        w(&mut b, "\x1b8");
        assert_eq!(a.screen().cursor(), b.screen().cursor());
        assert_eq!(a.screen().pen, b.screen().pen);
    }

    #[test]
    fn cursor_waiting_to_wrap() {
        let mut t = term();
        w(&mut t, &format!("\x1b[3;1H\x1b[33m{}", "z".repeat(COLS)));
        assert!(t.screen().cursor().pending_wrap);
        let mut b = replay(&t, 5000);
        let mut a = t;
        // 次の字は同じように折り返す。
        w(&mut a, "n");
        w(&mut b, "n");
        same_buffer(
            a.screen().buffers().0,
            b.screen().buffers().0,
            "after next char",
        );
    }

    #[test]
    fn cursor_waiting_to_wrap_on_an_erased_cell() {
        let mut t = term();
        w(&mut t, &format!("{}\x1b[K", "a".repeat(COLS)));
        assert!(t.screen().cursor().pending_wrap);
        let mut b = replay(&t, 5000);
        let mut a = t;
        w(&mut a, "n");
        w(&mut b, "n");
        same_buffer(
            a.screen().buffers().0,
            b.screen().buffers().0,
            "after next char",
        );
    }

    #[test]
    fn tab_stops() {
        let mut t = term();
        w(&mut t, "\x1b[3g\x1b[4G\x1bH\x1b[11G\x1bH");
        let b = replay(&t, 5000);
        assert_eq!(b.screen().tab_stops(), vec![3, 10]);
    }

    #[test]
    fn origin_mode_and_scroll_region() {
        let mut t = term();
        w(&mut t, "\x1b[2;5r\x1b[?6h\x1b[2;3Hxyz");
        replay(&t, 5000);
    }
}
