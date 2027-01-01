//! 行のセル: ふつうの字・複数のセルにまたがる字・背景色だけのセルと、プロンプトの始まりの印を書く。
//!
//! ふつうに書くと元のセルに戻らない字（OSC 66 の字をふつうのセルへ入れたもの、末尾が ZWJ の字、右端でだけ
//! 1 列に収まる字）を見分けて、書き方を変えるのもここ。

use super::{num, Out, Target};
use crate::semantics::display::editing::{erase, lines};
use crate::semantics::display::text::text_sizing::{
    self, HorizontalAlignment, SizedText, VerticalAlignment,
};
use crate::terminal::screen::{
    joins_emoji, Align, Attrs, Cell, Color, Content, Line, SizedBlock, MAX_CLUSTER_CHARS,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

impl Out {
    /// 1 行のセルと、プロンプトの始まりの印を書く。書き終えたとき、右端で折り返しを待っているかを返す。
    pub(super) fn row(&mut self, line: &Line, target: Target) -> bool {
        let cells = line.cells();
        let cols = cells.len();
        let mut prompt = line.prompt;
        // 今のカーソルの列。折り返しを待っているときは `cols`。
        let mut cx = 0usize;
        let mut x = 0usize;
        let end = cells
            .iter()
            .rposition(|c| !is_plain_blank(c))
            .map_or(0, |last| last + 1);
        while x < end {
            if let Some(p) = prompt.take_if(|p| *p <= x) {
                self.prompt_start_at(line, p, &mut cx);
            }
            let cell = &cells[x];
            let run = blank_run(&cells[x..end]);
            if run > 0 {
                if cell.attrs.bg != Color::Default {
                    self.go_to(x, &mut cx);
                    self.set_pen(background(cell));
                    self.erase(run, line);
                }
                x += run;
                continue;
            }
            match &cell.content {
                Content::Sized {
                    block,
                    dx: 0,
                    dy: 0,
                } if block.scale == 1 || target == Target::Screen => {
                    self.go_to(x, &mut cx);
                    self.set_pen(cell.attrs);
                    self.sized(block);
                    cx = x + usize::from(block.cols);
                }
                // 左や上のセルの字と一緒に書いた。scrollback の大きな字は書かない
                Content::Empty | Content::WideTail | Content::Sized { .. } => {}
                Content::Char(_) | Content::Cluster(_)
                    if x + 1 < cols
                        && widens(cell)
                        && !cells[x..].iter().any(|c| is_block_below(c, target)) =>
                {
                    self.narrow_text(cell, x, cols);
                    cx = x;
                }
                Content::Char(_) | Content::Cluster(_) => {
                    self.go_to(x, &mut cx);
                    self.text(cell, prints_in_place(cells, x));
                    cx = (x + usize::from(cell.width.max(1))).min(cols);
                }
            }
            x += 1;
        }
        if let Some(p) = prompt {
            if p == cols && cx < cols && cells[cols - 1].is_empty() {
                // 右端が空でも、折り返し待ちにしてから印を付ける
                self.cha(cols - 1);
                self.set_pen(background(&cells[cols - 1]));
                self.char(' ');
                cx = cols;
                self.prompt_start_at(line, p, &mut cx);
                self.erase(1, line);
                cx = 0;
            } else {
                self.prompt_start_at(line, p, &mut cx);
            }
        }
        cx == cols
    }

    /// 列 `x` へ行く。`cx` は今のカーソルの列で、もうそこにいれば何も書かない。
    fn go_to(&mut self, x: usize, cx: &mut usize) {
        if *cx != x {
            self.cha(x);
            *cx = x;
        }
    }

    /// 書くと 2 列に広がる字（[`widens`]）を、1 列のまま列 `x` に書く。右端では広がらないので、右端に書いてから、
    /// 空のままの列を DCH で詰めて動かす。列 `x` から右は、まだ何も書いていないこと。
    fn narrow_text(&mut self, cell: &Cell, x: usize, cols: usize) {
        self.cha(cols - 1);
        // 左のセルはまだ空なので、左の字とはつながらない
        self.text(cell, prints_as_one_cell(cell, true));
        self.cha(x);
        self.set_pen(Attrs::default());
        lines::write_delete_characters(&mut self.buf, num(cols - 1 - x));
    }

    /// 列 `x`（行の幅と同じなら、折り返し待ちのまま）に、プロンプトの始まりの印を付ける。`cx` は今のカーソルの列。
    fn prompt_start_at(&mut self, line: &Line, x: usize, cx: &mut usize) {
        self.go_to(x, cx);
        self.prompt_start();
        self.input_state(line.is_input());
    }

    /// 書き終えた行 `line` の、末尾が ZWJ の字を書き直す。行の字を書き終えてからなので、次の字はつながらない。右から順に
    /// 書くので、書き直す字が左の字につながることもない。カーソルは行にいること。書き直したものがあったかを返す。
    pub(super) fn joiners(&mut self, line: &Line) -> bool {
        let cells = line.cells();
        let mut any = false;
        for x in (0..cells.len()).rev() {
            if ends_with_joiner(cells, x) {
                self.cha(x);
                self.joiner_text(&cells[x]);
                any = true;
            }
        }
        any
    }

    pub(super) fn char(&mut self, c: char) {
        self.last_char.remember(c);
        self.buf
            .extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    }

    /// 字のセルを、その属性で書く。ふつうに書くと 1 つのセルに戻らない字（OSC 66 の字を、列の数を変えたときに
    /// ふつうのセルへ入れたもの）は、幅を決めて OSC 66 で書く。末尾の ZWJ は、次に書く字をつなげてしまうので、
    /// ここでは書かない（[`Out::joiner_text`] で書く）。`plain` は、ふつうに書くと元のセルに戻るか（[`prints_in_place`]）。
    pub(super) fn text(&mut self, cell: &Cell, plain: bool) {
        self.set_pen(cell.attrs);
        if plain {
            for c in cell.text().trim_end_matches(ZWJ).chars() {
                self.char(c);
            }
        } else {
            self.sized(&block(&cell.text(), cell.width, 1));
        }
    }

    /// 末尾が ZWJ の字のセルを、ZWJ まで書く。
    pub(super) fn joiner_text(&mut self, cell: &Cell) {
        self.set_pen(cell.attrs);
        for c in cell.text().chars() {
            self.char(c);
        }
    }

    /// OSC 66。書いたあとは、REP で繰り返す字が無い。
    pub(super) fn sized(&mut self, b: &SizedBlock) {
        self.last_char.forget();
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

    /// カーソルの位置から `n` 個のセルを、いまの背景色で空にする。行 `line` の全部を ECH で消すと、折り返しと入力の行の
    /// 印も消えるので、そのときは DCH で消す。
    pub(super) fn erase(&mut self, n: usize, line: &Line) {
        if n == line.cells().len() {
            lines::write_delete_characters(&mut self.buf, num(n));
        } else {
            erase::write_erase_characters(&mut self.buf, num(n));
        }
    }
}

/// `cols` 列 `scale` 行に、字 `text` をそのままの大きさで書く OSC 66 の四角。
pub(super) fn block(text: &str, cols: u8, scale: u8) -> SizedBlock {
    SizedBlock {
        text: text.into(),
        cols,
        scale,
        numerator: 0,
        denominator: 0,
        vertical: Align::Start,
        horizontal: Align::Start,
    }
}

pub(super) const ZWJ: char = '\u{200D}';

/// 何も書かれておらず、背景色も既定のセル。
pub(super) fn is_plain_blank(c: &Cell) -> bool {
    c.content == Content::Empty && c.attrs.bg == Color::Default
}

/// `cells` の先頭から続く、同じ背景色の空のセルの数。
fn blank_run(cells: &[Cell]) -> usize {
    let blank = |c: &&Cell| c.content == Content::Empty && c.attrs.bg == cells[0].attrs.bg;
    cells.iter().take_while(blank).count()
}

/// 書いた大きな字の、2 行目より下のセルか（scrollback には、大きな字を書かない）。字はここを飛び越える。
pub(super) fn is_block_below(c: &Cell, target: Target) -> bool {
    target == Target::Screen && matches!(c.content, Content::Sized { dy, .. } if dy > 0)
}

/// 空のセル `cell` の背景色だけの属性。
pub(super) fn background(cell: &Cell) -> Attrs {
    Attrs {
        bg: cell.attrs.bg,
        ..Attrs::default()
    }
}

/// 最初の字が全角か。
pub(super) fn starts_wide(c: &Cell) -> bool {
    c.text().chars().next().and_then(char::width) == Some(2)
}

/// セルの字を 1 字ずつ書くと、同じ幅の 1 つのセルに戻るか。`at_edge` は、セルが行の右端か（右端の字は、あとから
/// 右へ広がらない）。
pub(super) fn prints_as_one_cell(cell: &Cell, at_edge: bool) -> bool {
    let cluster = match &cell.content {
        Content::Char(c) => return c.width() == Some(usize::from(cell.width)),
        Content::Cluster(s) => s,
        _ => return false,
    };
    let mut width = 0;
    for (i, (at, c)) in cluster.char_indices().enumerate() {
        let before = &cluster[..at];
        let joins = c.width() == Some(0) || before.ends_with(ZWJ) || joins_emoji(before, c);
        if i >= MAX_CLUSTER_CHARS || c.is_control() || (i == 0) == joins {
            return false;
        }
        if i == 0 {
            width = c.width().unwrap_or(0);
        } else if !at_edge && cluster[..at + c.len_utf8()].width() == 2 {
            width = 2;
        }
    }
    width == usize::from(cell.width)
}

/// 行 `cells` の列 `x` の字をふつうに書くと、同じ 1 つのセルに戻るか。左の字とつながって 1 つの絵文字になる字
/// （別々に書いて隣り合った、国旗の 2 字など）は戻らない。
pub(super) fn prints_in_place(cells: &[Cell], x: usize) -> bool {
    let left = cells[..x].iter().rfind(|c| !c.is_wide_tail());
    prints_as_one_cell(&cells[x], x + 1 == cells.len())
        && !left.is_some_and(|left| joins_left(left, &cells[x]))
}

/// セル `cell` の字を、セル `left` の字に続けてふつうに書くと、つながって 1 つの絵文字になるか。`left` の末尾の ZWJ は、
/// 続けて書くときには無い（[`Out::text`]）。
pub(super) fn joins_left(left: &Cell, cell: &Cell) -> bool {
    let first = match &cell.content {
        Content::Char(c) => Some(*c),
        Content::Cluster(s) => s.chars().next(),
        _ => None,
    };
    first.is_some_and(|c| {
        !c.is_ascii() && !left.is_sized() && joins_emoji(left.text().trim_end_matches(ZWJ), c)
    })
}

/// ふつうの字として書くと、行の右端でなければ 2 列に広がる字か（右端に書いた字を、列の数を変えて右端でない所へ
/// 動かしたもの）。
pub(super) fn widens(cell: &Cell) -> bool {
    !prints_as_one_cell(cell, false)
        && prints_as_one_cell(cell, true)
        && !cell.text().ends_with(ZWJ)
}

/// 行 `cells` の列 `x` が、ふつうの字として書くセルで、末尾が ZWJ か。
pub(super) fn ends_with_joiner(cells: &[Cell], x: usize) -> bool {
    matches!(&cells[x].content, Content::Cluster(s) if s.ends_with(ZWJ))
        && prints_in_place(cells, x)
}

#[cfg(test)]
mod tests {
    //! 行のセルと、複数のセルにまたがる字の書き出し。
    //!
    //! 書き戻しの検査の道具（`replay` など）は、親（`serialize.rs`）のテストに置く。

    use super::super::tests::*;
    use crate::driver::Terminal;

    /// 幅を変えて右端でなくなった ZWJ の字も、1 行の画面でも、セルの数を変えずに戻る。
    #[test]
    fn joined_cells_moved_by_a_resize_come_back_as_they_were() {
        for (from, to) in [((2, 4), (2, 5)), ((4, 5), (1, 4))] {
            let mut t = Terminal::new(from.0, from.1);
            w(&mut t, &format!("v\u{200D}\x1b[{}G\u{200D}", from.1));
            w(&mut t, "x\u{200D}motvjz");
            t.resize(to.0, to.1);
            replay(&t, 5000);
        }
    }

    /// 肌の色つきの絵文字と国旗は、行の途中でも、右端や折り返しの境目でも、1 つのセルのまま戻る。
    #[test]
    fn skin_tones_and_flags_come_back_as_they_were() {
        for emoji in [
            "\u{1F44D}\u{1F3FD}",
            "\u{261D}\u{1F3FD}",
            "\u{1F1EF}\u{1F1F5}\u{1F1FA}\u{1F1F8}",
            "\u{1F469}\u{1F3FD}\u{200D}\u{1F4BB}",
        ] {
            for before in 0..=COLS {
                let mut t = term();
                w(&mut t, &format!("{}{emoji}x", "a".repeat(before)));
                replay(&t, 5000);
            }
        }
    }

    /// 別々に書いて隣り合った 2 字は、続けて書くとつながる字でも、書き戻したあとも別のセルのまま。どこで折り返しても、
    /// 幅を変えたあとでも、各セルの字と幅とカーソルが同じになる。
    #[test]
    fn neighbours_that_would_join_stay_apart() {
        let look = |t: &Terminal| {
            let s = t.screen();
            let rows = (0..s.rows()).map(|y| {
                let cells = s.row(y).cells().iter().map(|c| (c.text(), c.width));
                (cells.collect::<Vec<_>>(), s.row(y).is_wrapped())
            });
            (rows.collect::<Vec<_>>(), s.cursor())
        };
        // 右の字を先に書き、左の字をあとから書く
        for (left, right) in [
            ("\u{1F44D}", "\u{1F3FD}"),
            ("\u{1F1EF}", "\u{1F1F5}"),
            ("\u{1F44D}\u{200D}", "\u{1F3FD}"),
            ("\u{1F1EF}", "\u{1F1F5}\u{200D}"),
        ] {
            for x in 1..=COLS - 4 {
                let mut t = term();
                w(&mut t, &"a".repeat(COLS + 3));
                let at = x + if left.starts_with('\u{1F44D}') { 2 } else { 1 };
                w(&mut t, &format!("\x1b[1;{at}H{right}\x1b[1;{x}H{left}"));
                let cells = t.screen().row(0).cells();
                assert_eq!(
                    (cells[x - 1].text(), cells[at - 1].text()),
                    (left.into(), right.into())
                );
                for cols in 2..=COLS {
                    t.resize(ROWS, cols);
                    let mut b = Terminal::new(ROWS, cols);
                    b.write(&t.serialize(5000));
                    assert_eq!(look(&b), look(&t), "{left:?} {right:?} x {x} cols {cols}");
                }
            }
        }
    }

    /// 末尾が ZWJ のセルは、右の字とも、次の行の頭の字ともつながらない。
    #[test]
    fn a_cell_ending_in_a_joiner_stays_apart_from_the_next_cell() {
        for at in [
            "\x1b[1;4H",
            "\x1b[1;3H\u{200D}\x1b[1;4H",
            "\x1b[1;20H\x1b[C",
        ] {
            let mut t = term();
            w(&mut t, &format!("{}xyz", "a".repeat(COLS)));
            w(&mut t, at);
            w(&mut t, "\u{200D}");
            replay(&t, 5000);
        }
        // 右端の字と、その ZWJ のあとの折り返し待ち
        let mut t = term();
        w(&mut t, &"a".repeat(COLS));
        w(&mut t, "\u{200D}");
        replay(&t, 5000);
    }

    /// 列の数を変えて、ふつうのセルに入った OSC 66 の字は、書き戻しても同じ数の列を使い、右の字がずれない。
    #[test]
    fn text_sizing_degraded_by_a_resize_keeps_its_columns() {
        for sized in ["n=1:d=2:w=1;ab", "w=1;\u{3042}", "w=2;abc", "w=3;x"] {
            let mut t = term();
            w(&mut t, &format!("\x1b]66;{sized}\x07cdef"));
            t.resize(ROWS, COLS + 2);
            let mut b = Terminal::new(ROWS, COLS + 2);
            b.write(&t.serialize(5000));
            let columns = |t: &Terminal| {
                let cells = t.screen().row(0).cells();
                (0..cells.len())
                    .filter(|&x| !cells[x].text().is_empty())
                    .map(|x| (x, cells[x].text()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(columns(&t), columns(&b), "{sized:?}");
            assert_eq!(t.screen().cursor(), b.screen().cursor());
        }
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
}
