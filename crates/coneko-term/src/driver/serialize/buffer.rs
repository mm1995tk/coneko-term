//! 1 枚の画面: scrollback と見えている行、タブ位置、スクロール範囲、保存したカーソル、カーソルの位置
//! （折り返し待ちを含む）を書く。

use super::{num, Out, Target};
use crate::protocols::display::editing::{cursor, erase, lines, tab};
use crate::terminal::screen::{Attrs, Buffer, Content, CursorPos, Line};

impl Out {
    /// 1 枚分の画面を書く。`scrollback` が真なら、新しいほうから `max_scrollback` 行の scrollback も。
    pub(super) fn buffer(&mut self, buf: &Buffer, max_scrollback: usize, scrollback: bool) {
        let rows = buf.rows;
        if let Some(s) = buf.saved {
            // 折り返し待ちは、右端に空白を書いて作る。まだ何も書いていない画面なので、消せば何も残らない
            self.cup(s.x, s.y);
            if s.pending_wrap {
                self.input_state(false);
                self.set_pen(Attrs::default());
                self.char(' ');
            }
            self.set_pen(s.attrs);
            cursor::write_save_cursor(&mut self.buf);
            self.set_pen(Attrs::default());
            if s.pending_wrap {
                erase::write_erase_characters(&mut self.buf, 1);
            }
            self.cup(0, 0);
        }
        if scrollback {
            let total = buf.scrollback_len();
            let n = total.min(max_scrollback);
            if n > 0 {
                let lines: Vec<&Line> = buf.all_lines().skip(total - n).take(n).collect();
                // 最後の行が画面の一番上の行へ折り返しているときは、空の行へ折り返しておく（中身はあとで書く）。
                let joined = self.rows(&lines, Some(buf.line(0)), Target::Scrollback { rows });
                // 書いた行を、画面の外（scrollback）へ押し出す。
                self.set_pen(Attrs::default());
                self.cup(0, rows - 1);
                for _ in 0..n.min(rows - usize::from(joined)) {
                    lines::write_line_feed(&mut self.buf);
                }
            }
        }
        let lines: Vec<&Line> = (0..rows).map(|y| buf.line(y)).collect();
        self.rows(&lines, None, Target::Screen);
        self.set_pen(Attrs::default());

        // タブ位置が初めのままでなければ、置き直す。
        if !buf.has_default_tabs() {
            tab::write_clear_all_tabs(&mut self.buf);
            for (x, _) in buf.tabs.iter().enumerate().filter(|(_, &t)| t) {
                self.cha(x);
                tab::write_tab_set(&mut self.buf);
            }
        }
        // スクロール範囲（決めるとカーソルが左上へ行く）。
        if (buf.scroll_top, buf.scroll_bottom) != (0, rows - 1) {
            lines::write_scroll_region(
                &mut self.buf,
                num(buf.scroll_top + 1),
                num(buf.scroll_bottom + 1),
            );
        }
        // 動いていない主画面のカーソル。動いている画面のカーソルは、最後に置き直す。
        let c = buf.cursor;
        self.place_cursor(buf, c, ' ', false, |out, x| out.cup(x, c.y));
    }

    /// カーソルを置く。折り返し待ちは、右端のセルの字を書き直して作る（字は変わらない。右端が空なら、`filler` を書いて
    /// 消す）。保存したカーソルと同じなら、戻すだけでよい（原点モード `origin` では、戻すと折り返し待ちが解ける）。
    /// `go` は、カーソルを、その行の列へ動かす。
    pub(super) fn place_cursor(
        &mut self,
        buf: &Buffer,
        CursorPos { x, y, pending_wrap }: CursorPos,
        filler: char,
        origin: bool,
        go: impl Fn(&mut Out, usize),
    ) {
        if can_recall(buf) && !origin {
            cursor::write_restore_cursor(&mut self.buf);
            self.pen = buf.saved.map_or(self.pen, |s| s.attrs);
            return;
        }
        go(self, x);
        if !pending_wrap {
            return;
        }
        let line = buf.line(y);
        match &line.cells()[x].content {
            Content::Sized { block, dy, .. } => {
                // 書き直すと行が変わる字（四角の下の行）と、範囲の下端に収まらず範囲を送ってしまう字は、書き直さない
                let bottom = if (buf.scroll_top..=buf.scroll_bottom).contains(&y) {
                    buf.scroll_bottom
                } else {
                    buf.rows - 1
                };
                if *dy > 0 || y + usize::from(block.scale) > bottom + 1 {
                    return;
                }
            }
            // 1 列の行の空のセルを空のまま折り返し待ちにすると、行の印と、上の行とのつながりが消える
            Content::Empty if buf.cols == 1 => {
                let i = buf.scrollback_len() + y;
                let linked = i > 0 && buf.nth_line(i - 1).is_wrapped() || line.is_wrapped();
                if !linked && !line.is_input() && line.prompt.is_none() {
                    self.rewrite_edge(line, filler, go);
                    erase::write_erase_characters(&mut self.buf, 1);
                }
                return;
            }
            _ => {}
        }
        self.rewrite_edge(line, filler, go);
    }
}

/// 折り返し待ちのカーソルが、保存したカーソルと同じ所にあるか。右端の字を書き直さずに、戻すだけで置ける。
pub(super) fn can_recall(buf: &Buffer) -> bool {
    let c = buf.cursor;
    c.pending_wrap
        && buf
            .saved
            .is_some_and(|s| (s.x, s.y, s.pending_wrap) == (c.x, c.y, true))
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
            &a.screen().buffers().main,
            &b.screen().buffers().main,
            "after next char",
        );
    }

    /// 右端が OSC 66 の字でも、折り返し待ちのカーソルと、保存した折り返し待ちのカーソルが戻る。
    #[test]
    fn cursor_waiting_to_wrap_after_sized_text() {
        for sized in ["w=2;xy", "s=2:w=1;x"] {
            for save in ["", "\x1b7\x1b[H"] {
                let mut t = term();
                w(
                    &mut t,
                    &format!("{}\x1b]66;{sized}\x07{save}", "a".repeat(COLS - 2)),
                );
                replay(&t, 5000);
            }
        }
    }

    #[test]
    fn cursor_waiting_to_wrap_on_an_erased_cell() {
        let mut t = term();
        w(&mut t, &format!("{}\x1b[X", "a".repeat(COLS)));
        assert!(t.screen().cursor().pending_wrap);
        let mut b = replay(&t, 5000);
        let mut a = t;
        w(&mut a, "n");
        w(&mut b, "n");
        same_buffer(
            &a.screen().buffers().main,
            &b.screen().buffers().main,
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

    /// 原点モードのまま代替画面から戻ると、カーソルはスクロール範囲の外にいることがある。
    #[test]
    fn a_cursor_outside_the_scroll_region_in_origin_mode() {
        for rest in ["", &"z".repeat(COLS - 2)] {
            for y in [1, ROWS] {
                let mut t = term();
                w(
                    &mut t,
                    &format!("\x1b[2;4r\x1b[?6h\x1b[?47h\x1b[{y};3H\x1b[?47l{rest}"),
                );
                assert_eq!(t.screen().cursor().y, y - 1);
                replay(&t, 5000);
            }
        }
    }

    /// 折り返し待ちのまま保存したカーソルは、右端とその左の字を変えずに戻る。
    #[test]
    fn a_saved_cursor_waiting_to_wrap_leaves_the_row_alone() {
        for (row, back) in [
            ("a\u{200D}", format!("\x1b[1;{COLS}Hb")),
            ("\u{200D}\u{200D}", String::new()),
        ] {
            let mut t = term();
            w(&mut t, &format!("{}\x1b7", "x".repeat(COLS)));
            w(&mut t, &format!("\x1b[1;{}H{row}{back}\r\nnext", COLS - 1));
            replay(&t, 5000);
        }
    }
}
