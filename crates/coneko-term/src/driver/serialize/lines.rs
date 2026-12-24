//! 行と折り返し・複数のセルにまたがる字: 行のセルを書き、折り返しでつながる行を行の頭へ行かずに続けて書く。

use super::Out;
use crate::protocols::display::editing::{erase, lines};
use crate::protocols::display::text::text_sizing::{
    self, HorizontalAlignment, SizedText, VerticalAlignment,
};
use crate::terminal::screen::{Align, Line};
use crate::terminal::screen::{Attrs, Cell, Color, Content, SizedBlock};

impl Out {
    pub(super) fn text(&mut self, cell: &Cell) {
        match &cell.content {
            Content::Char(c) if !c.is_control() => {
                self.buf
                    .extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
            Content::Cluster(s) => self.buf.extend_from_slice(s.as_bytes()),
            _ => {}
        }
    }

    /// 行を上から順に書く。`absolute` が真なら各行の頭へ CUP で行く（見えている画面）。
    /// 偽なら CR LF でつなぐ（最初の行は、カーソルがいるところから。画面は `rows` 行）。
    /// 行に付いた画像の配置も置く。
    pub(super) fn rows(&mut self, lines: &[&Line], cols: usize, rows: usize, absolute: bool) {
        // 前の行が折り返していて、続きの行がその続きから書けるとき、行の頭へ行かずにそのまま書く。
        let mut carry = false;
        // 折り返しでつながっている行の、最初の行。
        let mut start = 0;
        for (i, line) in lines.iter().enumerate() {
            if !carry {
                start = i;
                if absolute {
                    self.cup(0, i);
                } else if i > 0 {
                    self.set_pen(Attrs::default());
                    lines::write_line_break(&mut self.buf);
                }
            }
            if line.prompt && !carry {
                self.prompt_start();
            }
            self.input_state(line.is_input());
            let cx = self.row(line.cells(), absolute);
            carry = self.carry(line, lines.get(i + 1), cx, cols, absolute);
            if !carry {
                // 配置を置くとカーソルが動き、折り返し待ちが消えるので、つながりを書き終えてから置く。
                self.line_placements(lines, start, i, absolute, rows);
            }
        }
    }

    /// 書き終えた行 `line`（カーソルは列 `cx`）の次の行 `next` を、行の頭へ行かずにそのまま
    /// 書けるか。書けるならそのための位置へカーソルを置く。
    fn carry(
        &mut self,
        line: &Line,
        next: Option<&&Line>,
        cx: usize,
        cols: usize,
        absolute: bool,
    ) -> bool {
        let Some(next) = next else { return false };
        if !line.is_wrapped() {
            return false;
        }
        let first = &next.cells()[0];
        if cx == cols && starts_text(first, absolute) {
            true
        } else if cx < cols
            && is_plain_blank(&line.cells()[cols - 1])
            && first.is_wide()
            && matches!(first.content, Content::Char(_))
        {
            // 全角の字が入りきらずに折り返した行。右端で次の全角の字を書くと、折り返す。
            self.cha(cols - 1);
            true
        } else {
            false
        }
    }

    /// 1 行のセルを書く。書き終えたときのカーソルの列を返す（行の幅と同じなら、折り返し待ち）。
    fn row(&mut self, cells: &[Cell], allow_tall: bool) -> usize {
        let cols = cells.len();
        let Some(last) = cells.iter().rposition(|c| !is_plain_blank(c)) else {
            return 0;
        };
        let mut cx = 0usize;
        let mut x = 0usize;
        while x <= last {
            let cell = &cells[x];
            match &cell.content {
                Content::Empty => {
                    let bg = cell.attrs.bg;
                    let mut e = x;
                    while e < last
                        && cells[e + 1].content == Content::Empty
                        && cells[e + 1].attrs.bg == bg
                    {
                        e += 1;
                    }
                    if bg != Color::Default {
                        if cx != x {
                            self.cha(x);
                            cx = x;
                        }
                        self.set_pen(Attrs {
                            bg,
                            ..Attrs::default()
                        });
                        erase::write_erase_characters(&mut self.buf, super::num(e - x + 1));
                    }
                    x = e + 1;
                    continue;
                }
                Content::WideTail => {}
                Content::Sized {
                    block,
                    dx: 0,
                    dy: 0,
                } => {
                    if block.scale == 1 || allow_tall {
                        if cx != x {
                            self.cha(x);
                        }
                        self.set_pen(cell.attrs);
                        self.sized(block);
                        cx = x + usize::from(block.cols);
                    }
                }
                Content::Sized { .. } => {}
                Content::Char(_) | Content::Cluster(_) => {
                    if cx != x {
                        self.cha(x);
                    }
                    self.set_pen(cell.attrs);
                    self.text(cell);
                    cx = (x + usize::from(cell.width.max(1))).min(cols);
                }
            }
            x += 1;
        }
        cx
    }

    /// OSC 66。
    fn sized(&mut self, b: &SizedBlock) {
        let text = SizedText {
            scale: b.scale,
            width: b.cols / b.scale.max(1),
            numerator: b.numerator,
            denominator: b.denominator,
            vertical: match b.vertical {
                Align::Start => VerticalAlignment::Top,
                Align::End => VerticalAlignment::Bottom,
                Align::Center => VerticalAlignment::Centre,
            },
            horizontal: match b.horizontal {
                Align::Start => HorizontalAlignment::Left,
                Align::End => HorizontalAlignment::Right,
                Align::Center => HorizontalAlignment::Centre,
            },
            text: &b.text,
        };
        text_sizing::write_sized_text(&mut self.buf, &text);
    }
}

/// 何も書かれておらず、背景色も既定のセル。
fn is_plain_blank(c: &Cell) -> bool {
    c.content == Content::Empty && c.attrs.bg == Color::Default
}

/// 折り返しの続きとして、字を書けるセルか。
fn starts_text(c: &Cell, allow_tall: bool) -> bool {
    match &c.content {
        Content::Char(_) | Content::Cluster(_) => true,
        Content::Sized {
            block,
            dx: 0,
            dy: 0,
        } => block.scale == 1 || allow_tall,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    //! 行のセル・折り返しのつながり・複数のセルにまたがる字の書き出し。
    //!
    //! 書き戻しの検査の道具（`replay` など）は、親（`serialize.rs`）のテストに置く。

    use super::super::tests::*;

    #[test]
    fn wrapped_lines_keep_their_flag() {
        let mut t = term();
        // 画面の幅を超える行（折り返す）。全角の字が右端に入りきらずに折り返す行もある。
        w(&mut t, &"a".repeat(COLS * 2 + 5));
        w(&mut t, "\r\n");
        w(&mut t, &format!("{}\u{3042}tail", "b".repeat(COLS - 1)));
        let b = replay(&t, 5000);
        assert!(b.screen().row(0).is_wrapped());
    }

    #[test]
    fn text_sizing() {
        let mut t = term();
        w(
            &mut t,
            "\x1b[2;3H\x1b]66;s=2;ab\x07 \x1b]66;n=1:d=3:v=1:h=2;x\x07end",
        );
        for y in 0..3 {
            w(&mut t, &format!("\x1b[{};1Hmark", y + 5));
        }
        replay(&t, 5000);
    }

    #[test]
    fn scrollback_wrapped_line_followed_by_tall_text() {
        let mut t = term();
        w(
            &mut t,
            &format!("{}\x1b]66;s=2;X\x07y\r\n", "a".repeat(COLS)),
        );
        for i in 0..ROWS + 1 {
            w(&mut t, &format!("r{i}\r\n"));
        }
        // 高い字は scrollback には書かないが、前の行は壊れず、行の数も変わらない。
        let mut b = term();
        b.write(&t.serialize(5000));
        let (sa, sb) = (t.screen(), b.screen());
        assert_eq!(sa.scrollback_len(), sb.scrollback_len());
        assert_eq!(sa.scrollback_row(0).cells(), sb.scrollback_row(0).cells());
        for y in 0..ROWS {
            assert_eq!(sa.row(y).cells(), sb.row(y).cells());
        }
    }
}
