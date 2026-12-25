//! 行と折り返し・複数のセルにまたがる字: 行のセルを書き、折り返しでつながる行を行の頭へ行かずに続けて書く。

use super::Out;
use crate::protocols::display::editing::{erase, lines};
use crate::protocols::display::text::text_sizing::{
    self, HorizontalAlignment, SizedText, VerticalAlignment,
};
use crate::terminal::screen::{
    Align, Attrs, Buffer, Cell, Color, Content, Line, SizedBlock, MAX_CLUSTER_CHARS,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

impl Out {
    /// 行を上から順に書く。`absolute` が真なら各行の頭へ CUP で行く（見えている画面）。
    /// 偽なら CR LF でつなぐ（最初の行は、カーソルがいるところから。画面は `rows` 行）。
    /// 行に付いた画像の配置も置く。`below` は、続きをあとで書くときの、最後の行の次の行。最後の行がそこへ折り返して
    /// いれば、空のままの行へ折り返しておき、真を返す。
    pub(super) fn rows(
        &mut self,
        lines: &[&Line],
        below: Option<&Line>,
        rows: usize,
        absolute: bool,
    ) -> bool {
        // 前の行から折り返して書く行か。
        let mut linked = false;
        // 前の行を書き終えて、折り返しを待っているか。
        let mut waiting = false;
        // 折り返しでつながっている行の、最初の行。
        let mut start = 0;
        for (i, line) in lines.iter().enumerate() {
            if linked {
                self.input_state(line.is_input());
                self.wrap_into(lines[i - 1], line, waiting, absolute, rows);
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
                    self.write_and_erase(' ', line, x);
                }
            }
            waiting = self.row(line, absolute);
            linked = line.is_wrapped()
                && lines
                    .get(i + 1)
                    .copied()
                    .or(below)
                    .and_then(|next| landing(next, absolute))
                    // 全角の字は、そこから 2 列なければ、さらに次の行へ折り返す
                    .is_some_and(|x| !line.ends_with_leftover() || x + 1 < line.cells().len());
            if !(linked && joins_wrapped(line)) && self.joiners(line) {
                waiting = false;
            }
            if !linked || i + 1 == lines.len() {
                // カーソルが動き、折り返し待ちが消えるので、つながりを書き終えてから置く。
                self.line_placements(lines, start, i, absolute, rows);
                waiting = false;
            }
        }
        if let (true, Some(above), Some(below)) = (linked, lines.last(), below) {
            self.wrap_out_of(above, below, waiting, absolute, rows);
        }
        linked
    }

    /// 書き終えた行 `line` の、末尾が ZWJ の字を書き直す。行の字を書き終えてからなので、次の字はつながらない。右から順に
    /// 書くので、書き直す字が左の字につながることもない。カーソルは行にいること。書き直したものがあったかを返す。
    fn joiners(&mut self, line: &Line) -> bool {
        let cells = line.cells();
        let mut any = false;
        for x in (0..cells.len()).rev() {
            if ends_with_joiner(&cells[x], x + 1 == cells.len()) {
                self.cha(x);
                self.joiner_text(&cells[x]);
                any = true;
            }
        }
        any
    }

    /// 書き終えた行 `above` の右端から折り返して、行 `line` の頭へ行く。`waiting` は、右端で折り返しを待っているか。
    /// 行の最初の字がそのまま折り返すなら、何も書かない。
    fn wrap_into(&mut self, above: &Line, line: &Line, waiting: bool, absolute: bool, rows: usize) {
        let leftover = above.ends_with_leftover();
        if leftover {
            // 右端に入りきらない全角の字は、右端へ書くと折り返す
            self.cha(above.cells().len() - 1);
        }
        let first = &line.cells()[0];
        let wraps = match &first.content {
            Content::Char(_) | Content::Cluster(_) if leftover => {
                first.is_wide() && starts_wide(first) && prints_as_one_cell(first, false)
            }
            Content::Char(_) | Content::Cluster(_) => waiting && !widens(first),
            Content::Sized { block, dy: 0, .. } => waiting && (block.scale == 1 || absolute),
            _ => false,
        };
        // 画面の外へ送りながら書くときは、折り返した先の行が、そのときの背景色で作られる
        let colourless = absolute || first.attrs.bg == Color::Default;
        if !wraps
            || !colourless
            || line.prompt == Some(0)
            || needs_input_mark(line)
            || needs_finish(above)
        {
            self.wrap_out_of(above, line, waiting, absolute, rows);
        }
    }

    /// 書き終えた行 `above` の右端から折り返して、行 `line` の頭へ行く。折り返すためだけの字を書いて消すので、
    /// `line` の字は書かない。`line` が入力の行なら、その印は付ける。
    fn wrap_out_of(
        &mut self,
        above: &Line,
        line: &Line,
        waiting: bool,
        absolute: bool,
        rows: usize,
    ) {
        let cells = line.cells();
        let edge = cells.len() - 1;
        let x = landing(line, absolute).unwrap_or(0);
        self.input_state(line.is_input());
        self.set_pen(Attrs::default());
        if above.ends_with_leftover() {
            self.cha(edge);
            self.char(WIDE_BLANK);
        } else if is_block_below(&above.cells()[edge], absolute) {
            // 大きな字の下の行の右端へ書いた字は、そこを飛び越えて折り返す
            self.cha(edge);
            self.sized(&block(" ", 1, 1));
        } else if x < edge && !is_block_below(&cells[x + 1], absolute) {
            // 2 列の字は、右端の字を変えずに、右端から折り返す
            self.cha(edge);
            self.sized(&block(" ", 2, 1));
        } else {
            // 折り返した先に 1 列しか無い。OSC 66 の字は、右端の字の末尾の ZWJ とつながらない
            if !waiting {
                self.rewrite_edge(above, ' ', Out::cha);
                self.input_state(line.is_input());
                self.set_pen(Attrs::default());
            }
            self.sized(&block(" ", 1, 1));
        }
        self.cha(x);
        self.erase(1, line);
        if needs_finish(above) {
            self.input_state(above.is_input());
            self.on_row(0, 1, false, rows, |out| {
                out.joiners(above);
                out.cha(edge);
                out.set_pen(background(&above.cells()[edge]));
                out.erase(1, above);
            });
            self.input_state(line.is_input());
        }
        if needs_input_mark(line) {
            self.cha(x);
            self.write_and_erase(' ', line, x);
        } else {
            self.cha(0);
        }
    }

    /// 字を 1 つ書いて消し、行 `line` の頭へ行く。行に付く入力の行の印だけが残る。`x` は、字が入る列。
    fn write_and_erase(&mut self, c: char, line: &Line, x: usize) {
        self.set_pen(Attrs::default());
        self.char(c);
        self.cha(x);
        self.erase(1, line);
        if x > 0 {
            self.cha(0);
        }
    }

    /// カーソルの位置から `n` 個のセルを、いまの背景色で空にする。行 `line` の全部を ECH で消すと、折り返しと入力の行の
    /// 印も消えるので、そのときは DCH で消す。
    fn erase(&mut self, n: usize, line: &Line) {
        if n == line.cells().len() {
            lines::write_delete_characters(&mut self.buf, super::num(n));
        } else {
            erase::write_erase_characters(&mut self.buf, super::num(n));
        }
    }

    /// 行 `line` の右端の字を書き直して、折り返し待ちにする（字は変わらない）。右端が空なら、1 列の字 `filler` を
    /// 書いて消す。`go` は、カーソルを行の列へ動かす。
    pub(super) fn rewrite_edge(&mut self, line: &Line, filler: char, go: impl Fn(&mut Out, usize)) {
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
        // 左の字の末尾が ZWJ なら、書いた字（OSC 66 の字のほか）がつながってしまうので、左の字から ZWJ を除いて書き直す。
        let mut at = edge;
        while at > 0 && !cells[edge].is_sized() && ends_with_joiner(&cells[head(at - 1)], false) {
            at = head(at - 1);
        }
        go(self, at);
        while at < edge {
            self.text(&cells[at], false);
            at += usize::from(cells[at].width);
        }
        let (cell, at_edge) = (&cells[edge], edge + 1 == cells.len());
        match &cell.content {
            Content::Char(_) | Content::Cluster(_) if ends_with_joiner(cell, at_edge) => {
                self.joiner_text(cell);
            }
            Content::Char(_) | Content::Cluster(_) => self.text(cell, at_edge),
            Content::Sized { block, .. } => {
                self.set_pen(cell.attrs);
                self.sized(block);
            }
            _ => {
                // ECH は折り返し待ちを動かさない。1 列の行では、行の印も消すので、呼ぶ側があとで消す
                self.set_pen(background(cell));
                self.char(filler);
                if cells.len() > 1 {
                    erase::write_erase_characters(&mut self.buf, 1);
                }
            }
        }
    }

    /// 1 行のセルと、プロンプトの始まりの印を書く。書き終えたとき、右端で折り返しを待っているかを返す。
    fn row(&mut self, line: &Line, allow_tall: bool) -> bool {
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
                    {
                        e += 1;
                    }
                    if bg != Color::Default {
                        if cx != x {
                            self.cha(x);
                            cx = x;
                        }
                        self.set_pen(background(cell));
                        self.erase(e - x + 1, line);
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
                Content::Char(_) | Content::Cluster(_)
                    if x + 1 < cols
                        && widens(cell)
                        && !cells[x..].iter().any(|c| is_block_below(c, allow_tall)) =>
                {
                    // 右端では広がらないので、右端に書いてから、空のままの列を DCH で詰めて、ここへ動かす
                    self.cha(cols - 1);
                    self.text(cell, true);
                    self.cha(x);
                    self.set_pen(Attrs::default());
                    lines::write_delete_characters(&mut self.buf, super::num(cols - 1 - x));
                    cx = x;
                }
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

    /// 列 `x`（行の幅と同じなら、折り返し待ちのまま）に、プロンプトの始まりの印を付ける。`cx` は今のカーソルの列。
    fn prompt_start_at(&mut self, line: &Line, x: usize, cx: &mut usize) {
        if *cx != x {
            self.cha(x);
            *cx = x;
        }
        self.prompt_start();
        self.input_state(line.is_input());
    }

    pub(super) fn char(&mut self, c: char) {
        self.last_char.remember(c);
        self.buf
            .extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    }

    /// 字のセルを、その属性で書く。ふつうに書くと 1 つのセルに戻らない字（OSC 66 の字を、列の数を変えたときに
    /// ふつうのセルへ入れたもの）は、幅を決めて OSC 66 で書く。末尾の ZWJ は、次に書く字をつなげてしまうので、
    /// ここでは書かない（[`Out::joiner_text`] で書く）。`at_edge` は、セルが行の右端か。
    fn text(&mut self, cell: &Cell, at_edge: bool) {
        self.set_pen(cell.attrs);
        if prints_as_one_cell(cell, at_edge) {
            for c in cell.text().trim_end_matches(ZWJ).chars() {
                self.char(c);
            }
        } else {
            self.sized(&block(&cell.text(), cell.width, 1));
        }
    }

    /// 末尾が ZWJ の字のセルを、ZWJ まで書く。
    fn joiner_text(&mut self, cell: &Cell) {
        self.set_pen(cell.attrs);
        for c in cell.text().chars() {
            self.char(c);
        }
    }

    /// REP で繰り返す字を `want` にする。主画面を見せているときは、代替画面に書いて捨てる。代替画面（`alt`）を
    /// 見せているときは、書いても画面が変わらない所（同じ字のセルか、書いてから消せる空のセル）に書く。そういう所が
    /// 無ければ、何もしない（[`Out::forget_other_than`] が、違う字を繰り返さないようにする）。
    pub(super) fn restore_last_char(&mut self, alt: Option<&Buffer>, want: Option<char>) {
        let Some(c) = want.filter(|_| self.last_char.repeatable() != want) else {
            return;
        };
        let Some(alt) = alt else {
            self.on_alt_screen(|out| out.char(c));
            return;
        };
        let width = c.width().unwrap_or(0);
        let fits = |line: &Line, x: usize| {
            let cells = line.cells();
            let same = cells[x].content == Content::Char(c) && usize::from(cells[x].width) == width;
            let blank = |cell: &Cell| cell.is_empty() && cell.attrs.bg == cells[x].attrs.bg;
            let left = cells[..x].iter().rfind(|c| !c.is_wide_tail());
            (same || x + width < cells.len() && cells[x..x + width].iter().all(blank))
                && !left.is_some_and(|c| c.text().ends_with(ZWJ))
        };
        let place = (0..alt.rows)
            .flat_map(|y| (0..alt.cols).map(move |x| (x, y)))
            .find(|&(x, y)| fits(alt.line(y), x));
        if let Some((x, y)) = place {
            let line = alt.line(y);
            self.input_state(line.is_input());
            self.cup(x, y);
            self.set_pen(line.cells()[x].attrs);
            self.char(c);
            if line.cells()[x].is_empty() {
                self.cup(x, y);
                self.erase(width, line);
            }
        }
    }

    /// REP で繰り返す字を `want` にできていなければ、無くす。幅の無い字だけの OSC 66 は、何も書かずに、直前の字を
    /// 忘れさせる。
    pub(super) fn forget_other_than(&mut self, want: Option<char>) {
        if self.last_char.repeatable().is_some_and(|c| Some(c) != want) {
            self.sized(&block("\u{200D}", 0, 2));
        }
    }

    /// OSC 66。書いたあとは、REP で繰り返す字が無い。
    fn sized(&mut self, b: &SizedBlock) {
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
}

/// `cols` 列 `scale` 行に、字 `text` をそのままの大きさで書く OSC 66 の四角。
fn block(text: &str, cols: u8, scale: u8) -> SizedBlock {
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

const ZWJ: char = '\u{200D}';

/// 全角の空白。
const WIDE_BLANK: char = '\u{3000}';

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

/// 次の行へ折り返したあとで、書き終えるものがある行か。1 列の行の空のセル（空のままでは折り返せない）と、全角の字が
/// 入りきらなかった余りの背景色（折り返す字が消す）、余りの左の字の末尾の ZWJ（折り返す字がつながる）。
fn needs_finish(line: &Line) -> bool {
    let cells = line.cells();
    let last = &cells[cells.len() - 1];
    last.is_empty() && cells.len() == 1
        || line.ends_with_leftover() && !is_plain_blank(last)
        || joins_wrapped(line)
}

/// 全角の字が入りきらなかった余りの、左の字の末尾が ZWJ か。余りへ書いて折り返す字が、つながってしまう。
fn joins_wrapped(line: &Line) -> bool {
    let left = line
        .cells()
        .iter()
        .rev()
        .skip(1)
        .find(|c| !c.is_wide_tail());
    line.ends_with_leftover() && left.is_some_and(|c| ends_with_joiner(c, false))
}

/// 空のセル `cell` の背景色だけの属性。
fn background(cell: &Cell) -> Attrs {
    Attrs {
        bg: cell.attrs.bg,
        ..Attrs::default()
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

/// ふつうの字として書くと、行の右端でなければ 2 列に広がる字か（右端に書いた字を、列の数を変えて右端でない所へ
/// 動かしたもの）。
fn widens(cell: &Cell) -> bool {
    !prints_as_one_cell(cell, false)
        && prints_as_one_cell(cell, true)
        && !cell.text().ends_with(ZWJ)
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

    /// 折り返した行の右端に付いたプロンプトの始まりの印は、右端の字を消さずに戻る。
    #[test]
    fn a_prompt_start_on_the_last_column_of_a_wrapped_line_keeps_the_character() {
        for edge in [
            "\u{3042}",
            "yz",
            "y\u{200D}z",
            "yz\u{200D}",
            "\x1b]66;w=2;xy\x07",
            "\x1b]66;s=2;x\x07",
        ] {
            let mut t = term();
            w(&mut t, "\x1b]133;C\x07");
            w(&mut t, &format!("{}{edge}", "x".repeat(COLS - 2)));
            w(
                &mut t,
                &format!("\x1b]66;w=1;n\x07ext\x1b[1;{COLS}H\x1b]133;A\x07"),
            );
            assert!(t.screen().row(0).is_wrapped());
            replay(&t, 5000);
        }
    }

    /// 1 列の画面でも、折り返した行のつながり（scrollback と画面の間も）と、空の行の入力とプロンプトの印が戻る。
    #[test]
    fn one_column_keeps_wrapped_lines_and_marks() {
        for output in [
            "hello, world",
            "hello, world\x1b[2;1H\x1b[X\x1b[4;1H\x1b[P\x1b[6;1H",
            "ab\u{200D}cdefghij",
            "\x1b]133;C\x07o\x1b]133;A\x07$ \x1b]133;B\x07ls -la",
            "\x1b]133;C\x07\x1b]133;A\x07a\x1b[2'~",
        ] {
            let mut t = Terminal::new(ROWS, 1);
            w(&mut t, output);
            let mut b = replay(&t, 5000);
            t.resize(ROWS, COLS);
            b.resize(ROWS, COLS);
            same_buffer(
                &t.screen().buffers().main,
                &b.screen().buffers().main,
                output,
            );
        }
    }

    /// 画面より長くつながった行の上のほうでも、末尾が ZWJ の字と、全角の字が入りきらずに空いた余りの背景色が戻る。
    #[test]
    fn rows_of_a_line_longer_than_the_screen_come_back_as_they_were() {
        for head in [
            format!("ab\x1b[1;2H\u{200D}\x1b[1;4H{}", "c".repeat(COLS - 3)),
            format!("{}\u{200D}", "a".repeat(COLS)),
            format!(
                "{}\u{3042}\x1b[1;{COLS}H\x1b[44m\x1b[X\x1b[m\x1b[2;3H",
                "a".repeat(COLS - 1)
            ),
            format!(
                "{}b\x1b[1;{}H\u{200D}\u{3042}\u{3042}",
                "a".repeat(COLS - 2),
                COLS
            ),
        ] {
            let mut t = term();
            w(&mut t, &head);
            w(&mut t, &"\x1b]66;w=1;n\x07".repeat(COLS * (ROWS + 2)));
            assert!(t.screen().scrollback_len() > 0);
            replay(&t, 5000);
        }
    }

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
