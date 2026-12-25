//! 行と折り返し・複数のセルにまたがる字: 行のセルを書き、折り返しでつながる行を行の頭へ行かずに続けて書く。

use super::Out;
use crate::protocols::display::editing::{erase, lines};
use crate::protocols::display::text::text_sizing::{
    self, HorizontalAlignment, SizedText, VerticalAlignment,
};
use crate::terminal::screen::{Align, Line};
use crate::terminal::screen::{Attrs, Cell, Color, Content, SizedBlock, MAX_CLUSTER_CHARS};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

impl Out {
    /// 行を上から順に書く。`absolute` が真なら各行の頭へ CUP で行く（見えている画面）。
    /// 偽なら CR LF でつなぐ（最初の行は、カーソルがいるところから。画面は `rows` 行）。
    /// 行に付いた画像の配置も置く。`joined` は、最初の行へ、もう書いた行から折り返してあるか。
    pub(super) fn rows(&mut self, lines: &[&Line], rows: usize, absolute: bool, joined: bool) {
        // 前の行から折り返して書く行か。
        let mut linked = false;
        // 折り返しでつながっている行の、最初の行。
        let mut start = 0;
        for (i, line) in lines.iter().enumerate() {
            if linked {
                self.input_state(line.is_input());
                self.wrap_into(line, lines[i - 1].ends_with_leftover(), absolute);
            } else {
                start = i;
                if absolute {
                    self.cup(0, i);
                } else if i > 0 {
                    self.set_pen(Attrs::default());
                    lines::write_line_break(&mut self.buf);
                }
                // 行の頭から始まるプロンプトの印は、入力の状態も決める
                let unmarked = needs_input_mark(line);
                if line.prompt != Some(0) || unmarked {
                    self.input_state(line.is_input());
                }
                if let Some(x) = landing(line, absolute).filter(|_| unmarked) {
                    self.write_and_erase(' ', x);
                }
            }
            let keep_marks = linked || line.is_input() || (joined && i == 0);
            let cx = self.row(line, absolute, keep_marks);
            linked = line.is_wrapped()
                && lines
                    .get(i + 1)
                    .and_then(|next| landing(next, absolute))
                    // 全角の字は、そこから 2 列なければ、さらに次の行へ折り返す
                    .is_some_and(|x| !line.ends_with_leftover() || x + 1 < line.cells().len());
            if linked {
                self.wait_to_wrap(line, cx, absolute);
            } else {
                // カーソルが動き、折り返し待ちが消えるので、つながりを書き終えてから置く。
                self.touch_up(lines, start, i, absolute, rows);
                self.line_placements(lines, start, i, absolute, rows);
            }
        }
    }

    /// 書き終えた行 `line`（カーソルは列 `cx`）の右端で、次の字が折り返すようにする。
    fn wait_to_wrap(&mut self, line: &Line, cx: usize, absolute: bool) {
        let edge = line.cells().len() - 1;
        let last = &line.cells()[edge];
        if line.ends_with_leftover() || is_block_below(last, absolute) {
            // 右端に入りきらない全角の字と、大きな字の下の行を飛び越えた字は、右端へ書くと折り返す
            self.cha(edge);
        } else if cx <= edge {
            self.cha(edge);
            self.blank_waiting_to_wrap(last);
        }
    }

    /// 前の行の右端から折り返して、行 `line` の頭（大きな字の下にあるセルは飛び越えた先）へ行く。`leftover` は、
    /// 前の行の右端が、全角の字が入りきらなかった余りか。行の最初の字がそのまま折り返すなら、何も書かない。
    fn wrap_into(&mut self, line: &Line, leftover: bool, absolute: bool) {
        let x = landing(line, absolute).unwrap_or(0);
        let first = &line.cells()[x];
        let wraps = match &first.content {
            Content::Char(_) | Content::Cluster(_) => {
                !leftover
                    || (first.is_wide() && starts_wide(first) && prints_as_one_cell(first, false))
            }
            Content::Sized { block, .. } => !leftover && (block.scale == 1 || absolute),
            _ => false,
        };
        // 画面の外へ送りながら書くときは、折り返した先の行が、そのときの背景色で作られる
        let colourless = absolute || first.attrs.bg == Color::Default;
        if x == 0 && wraps && colourless && line.prompt != Some(0) && !needs_input_mark(line) {
            return;
        }
        self.write_and_erase(filler(leftover), x);
    }

    /// 字を 1 つ書いて消し、行の頭へ行く。字を書いたときの折り返しと、行に付く入力の行の印だけが残る。`x` は、字が
    /// 入る列。
    fn write_and_erase(&mut self, c: char, x: usize) {
        self.set_pen(Attrs::default());
        self.char(c);
        self.cha(x);
        erase::write_erase_characters(&mut self.buf, 1);
        if x > 0 {
            self.cha(0);
        }
    }

    /// 画面の外へ送りながら書き終えた行 `line`（カーソルはその行にある）から、行 `next` を書く行へ折り返す。`next` の
    /// 字は書かない。
    pub(super) fn wrap_out_of(&mut self, line: &Line, next: &Line) {
        let edge = line.cells().len() - 1;
        self.cha(edge);
        if matches!(&line.cells()[edge].content, Content::Sized { block, .. } if block.scale > 1) {
            // 高さが 2 行以上の字は書いていない
            self.blank_waiting_to_wrap(&Cell::default());
        } else if !line.ends_with_leftover() {
            self.rewrite_edge(line, false, Out::cha);
        }
        self.input_state(next.is_input());
        self.write_and_erase(filler(line.ends_with_leftover()), 0);
    }

    /// 行 `line` の右端の字を書き直して、折り返し待ちにする（字は変わらない）。カーソルは、その行の右端にいること。
    /// `joiner` が偽なら、次に書く字がつながらないよう、右端の字の末尾の ZWJ を除く。`go` は、カーソルを行の列へ
    /// 動かす。
    pub(super) fn rewrite_edge(&mut self, line: &Line, joiner: bool, go: impl Fn(&mut Out, usize)) {
        let cells = line.cells();
        // `x` 列のセルの字の、左端の列
        let head = |x: usize| {
            x - match cells[x].content {
                Content::WideTail => x.min(1),
                Content::Sized { dx, .. } => usize::from(dx),
                _ => 0,
            }
        };
        self.input_state(line.is_input());
        let edge = head(cells.len() - 1);
        // 左の字の末尾が ZWJ なら、書いた字がつながってしまうので、左の字から ZWJ を除いて書き直す。
        let mut at = edge;
        while at > 0 && ends_with_joiner(&cells[head(at - 1)], false) {
            at = head(at - 1);
        }
        let cell = &cells[edge];
        if at < edge || !cell.is_empty() {
            go(self, at);
        }
        while at < edge {
            self.text(&cells[at], false);
            at += usize::from(cells[at].width);
        }
        let at_edge = edge + 1 == cells.len();
        match &cell.content {
            Content::Char(_) | Content::Cluster(_) => {
                self.text(cell, at_edge);
                if joiner && ends_with_joiner(cell, at_edge) {
                    self.char(ZWJ);
                }
            }
            Content::Sized { block, .. } => {
                self.set_pen(cell.attrs);
                self.sized(block);
            }
            _ => self.blank_waiting_to_wrap(cell),
        }
    }

    /// 1 行のセルと、プロンプトの始まりの印を書く。書き終えたときのカーソルの列を返す（行の幅と同じなら、折り返し
    /// 待ち）。`keep_marks` なら、もう付けた印（前の行からの折り返し・入力の行）が消えないよう、行の全部を 1 回では
    /// 消さない。
    fn row(&mut self, line: &Line, allow_tall: bool, keep_marks: bool) -> usize {
        let cells = line.cells();
        let cols = cells.len();
        let mut prompt = line.prompt;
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
            match &cell.content {
                Content::Empty => {
                    let bg = cell.attrs.bg;
                    let mut e = x;
                    while e + 1 < end
                        && cells[e + 1].content == Content::Empty
                        && cells[e + 1].attrs.bg == bg
                        && !(keep_marks && x == 0 && e + 2 == cols)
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
                    self.text(cell, x + 1 == cols);
                    cx = (x + usize::from(cell.width.max(1))).min(cols);
                }
            }
            x += 1;
        }
        if let Some(p) = prompt {
            if p == cols && cx < cols && cells[cols - 1].is_empty() {
                self.cha(cols - 1);
                self.blank_waiting_to_wrap(&cells[cols - 1]);
                cx = cols;
            }
            self.prompt_start_at(line, p, &mut cx);
        }
        cx
    }

    /// 列 `x`（行の幅と同じなら、折り返し待ちのまま）に、プロンプトの始まりの印を付ける。`cx` は今のカーソルの列。
    fn prompt_start_at(&mut self, line: &Line, x: usize, cx: &mut usize) {
        if *cx != x {
            self.cha(x);
            *cx = x;
        }
        self.prompt_start();
        self.input_state(line.is_input());
    }

    /// 右端にいるカーソルを、右端の空のセル `cell` を空のまま、折り返し待ちにする。空のセルは字を書けないので、
    /// 空白を書いてから ECH で消す（ECH は折り返し待ちを動かさない）。
    fn blank_waiting_to_wrap(&mut self, cell: &Cell) {
        self.set_pen(Attrs {
            bg: cell.attrs.bg,
            ..Attrs::default()
        });
        self.char(' ');
        erase::write_erase_characters(&mut self.buf, 1);
    }

    fn char(&mut self, c: char) {
        self.buf
            .extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    }

    /// 字のセルを、その属性で書く。ふつうに書くと 1 つのセルに戻らない字（OSC 66 の字を、列の数を変えたときに
    /// ふつうのセルへ入れたもの）は、幅を決めて OSC 66 で書く。末尾の ZWJ は、次に書く字をつなげてしまうので、
    /// ここでは書かない（[`Out::touch_up`] があとで書く）。`at_edge` は、セルが行の右端か。
    fn text(&mut self, cell: &Cell, at_edge: bool) {
        self.set_pen(cell.attrs);
        if prints_as_one_cell(cell, at_edge) {
            match &cell.content {
                Content::Char(c) => self.char(*c),
                _ => self
                    .buf
                    .extend_from_slice(cell.text().trim_end_matches(ZWJ).as_bytes()),
            }
        } else {
            self.sized(&SizedBlock {
                text: cell.text().into(),
                cols: cell.width,
                scale: 1,
                numerator: 0,
                denominator: 0,
                vertical: Align::Start,
                horizontal: Align::Start,
            });
        }
    }

    /// 書き終えた行 `from..=last` のうち、続きを書き終えるまで書けなかったセルを書き直す。末尾が ZWJ の字と、背景色の
    /// 付いた、全角の字が入りきらなかった余り。後ろのセルから順に書くので、書き直す字が左の字につながることはない。
    /// `last`・`absolute`・`rows` は [`Out::on_row`] と同じ。
    pub(super) fn touch_up(
        &mut self,
        lines: &[&Line],
        from: usize,
        last: usize,
        absolute: bool,
        rows: usize,
    ) {
        for (j, line) in lines.iter().enumerate().take(last + 1).skip(from) {
            let cells = line.cells();
            let edge = cells.len() - 1;
            let coloured =
                |x: usize| x == edge && line.ends_with_leftover() && !is_plain_blank(&cells[x]);
            let left: Vec<usize> = (0..cells.len())
                .rev()
                .filter(|&x| ends_with_joiner(&cells[x], x == edge) || coloured(x))
                .collect();
            if left.is_empty() {
                continue;
            }
            self.input_state(line.is_input());
            self.on_row(j, last, absolute, rows, |out| {
                for x in left {
                    if absolute {
                        out.cup(x, j);
                    } else {
                        out.cha(x);
                    }
                    out.set_pen(cells[x].attrs);
                    if cells[x].is_empty() {
                        erase::write_erase_characters(&mut out.buf, 1);
                    }
                    out.buf.extend_from_slice(cells[x].text().as_bytes());
                }
            });
        }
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

const ZWJ: char = '\u{200D}';

/// 何も書かれておらず、背景色も既定のセル。
fn is_plain_blank(c: &Cell) -> bool {
    c.content == Content::Empty && c.attrs.bg == Color::Default
}

/// 書いた大きな字の、2 行目より下のセルか（`absolute` が偽なら、大きな字は書かない）。字はここを飛び越える。
fn is_block_below(c: &Cell, absolute: bool) -> bool {
    absolute && matches!(c.content, Content::Sized { dy, .. } if dy > 0)
}

/// 行 `line` へ折り返した字が入る列。大きな字の下のセルは飛び越える。入る所が無ければ `None`。
fn landing(line: &Line, absolute: bool) -> Option<usize> {
    line.cells()
        .iter()
        .position(|c| !is_block_below(c, absolute))
}

/// 入力の行の印が、行のセルを書くだけでは付かないか。印は、ふつうの字を書いた行に付く（OSC 66 の字では付かない）。
fn needs_input_mark(line: &Line) -> bool {
    let cells = line.cells();
    let plain = |(x, c): (usize, &Cell)| {
        matches!(c.content, Content::Char(_) | Content::Cluster(_))
            && prints_as_one_cell(c, x + 1 == cells.len())
    };
    line.is_input() && !cells.iter().enumerate().any(plain)
}

/// 折り返すためだけに書く字。前の行の右端に、全角の字が入りきらなかった余りがあるなら（`leftover`）全角。
fn filler(leftover: bool) -> char {
    if leftover {
        '\u{3000}'
    } else {
        ' '
    }
}

/// 最初の字が全角か。
fn starts_wide(c: &Cell) -> bool {
    c.text().chars().next().and_then(char::width) == Some(2)
}

/// セルの字を 1 字ずつ書くと、同じ幅の 1 つのセルに戻るか。`at_edge` は、セルが行の右端か（右端の字は、あとから
/// 右へ広がらない）。
fn prints_as_one_cell(cell: &Cell, at_edge: bool) -> bool {
    let cluster = match &cell.content {
        Content::Char(c) => return c.width() == Some(usize::from(cell.width)),
        Content::Cluster(s) => s,
        _ => return false,
    };
    let mut width = 0;
    for (i, (at, c)) in cluster.char_indices().enumerate() {
        let joins = c.width() == Some(0) || cluster[..at].ends_with(ZWJ);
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

/// ふつうの字として書くセルで、末尾が ZWJ か。
fn ends_with_joiner(cell: &Cell, at_edge: bool) -> bool {
    matches!(&cell.content, Content::Cluster(s) if s.ends_with(ZWJ))
        && prints_as_one_cell(cell, at_edge)
}

#[cfg(test)]
mod tests {
    //! 行のセル・折り返しのつながり・複数のセルにまたがる字の書き出し。
    //!
    //! 書き戻しの検査の道具（`replay` など）は、親（`serialize.rs`）のテストに置く。

    use super::super::tests::*;
    use crate::driver::Terminal;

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

    /// 折り返した行のつながりは、右端や次の行の頭が空でも、scrollback の最後の行と画面の一番上の行の間でも残る。
    /// 折り返すときに、続きの行の背景色が、行の右端まで広がることもない。
    #[test]
    fn wrapped_lines_come_back_as_they_were() {
        let scenes = [
            // 続きの行の頭が背景色つき
            format!("{}\x1b[42mdir name\x1b[m", "a".repeat(COLS - 4)),
            // 右端が空（続きが全角の字のときと、そうでないとき）
            format!("{}\u{3042}\x1b[A\x1b[20G\x1b[X\x1b[B\r", "b".repeat(COLS)),
            format!("{}cd\x1b[A\x1b[18G\x1b[K\x1b[B\r", "c".repeat(COLS)),
            // 続きの行の頭が空
            format!("{}def\r\x1b[X", "d".repeat(COLS)),
            // 続きの行の全部が、背景色つきの空
            format!("{}e\r\x1b[41m\x1b[P\x1b[19X\x1b[m", "e".repeat(COLS)),
            // 全角の字が入りきらずに空いた余りに、背景色が付いた
            format!(
                "{}\u{3042}\x1b[A\x1b[20G\x1b[44m\x1b[X\x1b[m\x1b[B\r",
                "f".repeat(COLS - 1)
            ),
        ];
        for scene in &scenes {
            for feeds in 0..ROWS + 2 {
                let mut t = term();
                w(&mut t, "\r\n\r\n");
                w(&mut t, scene);
                w(&mut t, &"\r\n".repeat(feeds));
                let b = replay(&t, 5000);
                assert!(
                    (0..b.screen().scrollback_len())
                        .map(|i| b.screen().scrollback_row(i))
                        .chain((0..ROWS).map(|y| b.screen().row(y)))
                        .any(|l| l.is_wrapped()),
                    "{scene:?}"
                );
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
