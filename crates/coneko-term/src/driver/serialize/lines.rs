//! 行と折り返し: 行を上から順に書き、折り返しでつながる行は、行の頭へ行かずに続けて書く。
//!
//! 折り返しは、行の右端から次の行へ字を書いて作る。次の行の最初の字がそのまま折り返すとき
//! （[`first_character_wraps`]）のほかは、折り返すためだけの字（[`Filler`]）を書いて消す。

use super::cells::{
    background, block, ends_with_joiner, is_block_below, is_plain_blank, joins_left,
    prints_as_one_cell, prints_in_place, starts_wide, widens,
};
use super::{Out, Target};
use crate::semantics::display::editing::{erase, lines};
use crate::terminal::screen::{joins_emoji, Attrs, Color, Content, Line};

impl Out {
    /// 行を上から順に書く。[`Target::Scrollback`] の最初の行は、カーソルがいるところから書く。行に付いた画像の配置も
    /// 置く。`below` は、続きをあとで書くときの、最後の行の次の行。最後の行がそこへ折り返していれば、空のままの行へ
    /// 折り返しておき、真を返す。
    pub(super) fn rows(&mut self, lines: &[&Line], below: Option<&Line>, target: Target) -> bool {
        // 前の行から折り返して書く行か。
        let mut linked = false;
        // 前の行を書き終えて、折り返しを待っているか。
        let mut waiting = false;
        // 折り返しでつながっている行の、最初の行。
        let mut start = 0;
        for (i, line) in lines.iter().enumerate() {
            if linked {
                self.continue_line(lines[i - 1], line, waiting, target);
            } else {
                start = i;
                self.start_line(i, line, target);
            }
            waiting = self.row(line, target);
            let next = lines.get(i + 1).copied().or(below);
            linked = next.is_some_and(|next| can_wrap(line, next, target));
            if !(linked && joins_wrapped(line)) && self.joiners(line) {
                waiting = false;
            }
            if !linked || i + 1 == lines.len() {
                // カーソルが動き、折り返し待ちが消えるので、つながりを書き終えてから置く。
                self.line_placements(lines, start, i, target);
                waiting = false;
            }
        }
        if let (true, Some(above), Some(below)) = (linked, lines.last(), below) {
            self.wrap_with_filler(above, below, waiting, target);
        }
        linked
    }

    /// 前の行から続かない行 `line`（`i` 行目）の頭へ行き、行に付く入力の行の印を付ける。
    fn start_line(&mut self, i: usize, line: &Line, target: Target) {
        if target == Target::Screen {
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
        if let Some(x) = landing(line, target).filter(|_| unmarked) {
            self.write_and_erase(' ', line, x);
        }
    }

    /// 書き終えた行 `above` の右端から折り返して、行 `line` の頭へ行く。`waiting` は、右端で折り返しを待っているか。
    /// 行の最初の字がそのまま折り返すなら、折り返すためだけの字は書かない。
    fn continue_line(&mut self, above: &Line, line: &Line, waiting: bool, target: Target) {
        self.input_state(line.is_input());
        if above.ends_with_leftover() {
            // 右端に入りきらない全角の字は、右端へ書くと折り返す
            self.cha(above.cells().len() - 1);
        }
        if !first_character_wraps(above, line, waiting, target) {
            self.wrap_with_filler(above, line, waiting, target);
        }
    }

    /// 書き終えた行 `above` の右端から折り返して、行 `line` の頭へ行く。折り返すためだけの字を書いて消すので、
    /// `line` の字は書かない。`line` が入力の行なら、その印は付ける。
    fn wrap_with_filler(&mut self, above: &Line, line: &Line, waiting: bool, target: Target) {
        let edge = line.cells().len() - 1;
        self.input_state(line.is_input());
        self.set_pen(Attrs::default());
        let filler = filler(above, line, target);
        if filler != Filler::OneColumn {
            self.cha(edge);
        } else if !waiting {
            self.rewrite_edge(above, ' ', Out::cha);
            self.input_state(line.is_input());
            self.set_pen(Attrs::default());
        }
        match filler {
            Filler::WideBlank => self.char('\u{3000}'),
            Filler::TwoColumns => self.sized(&block(" ", 2, 1)),
            Filler::PastBlock | Filler::OneColumn => self.sized(&block(" ", 1, 1)),
        }
        let x = landing(line, target).unwrap_or(0);
        self.cha(x);
        self.erase(1, line);
        if needs_finish(above) {
            self.finish_wrapped(above, target);
            self.input_state(line.is_input());
        }
        if needs_input_mark(line) {
            self.cha(x);
            self.write_and_erase(' ', line, x);
        } else {
            self.cha(0);
        }
    }

    /// 折り返したあとで、1 行上の行 `above` の、折り返す前には書けなかったもの（[`needs_finish`]）を書く。
    fn finish_wrapped(&mut self, above: &Line, target: Target) {
        let edge = above.cells().len() - 1;
        self.input_state(above.is_input());
        self.on_row_above(1, target, |out| {
            out.joiners(above);
            out.cha(edge);
            out.set_pen(background(&above.cells()[edge]));
            out.erase(1, above);
        });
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
        while at > 0 && !cells[edge].is_sized() && ends_with_joiner(cells, head(at - 1)) {
            at = head(at - 1);
        }
        go(self, at);
        while at < edge {
            self.text(&cells[at], prints_in_place(cells, at));
            at += usize::from(cells[at].width);
        }
        let cell = &cells[edge];
        match &cell.content {
            Content::Char(_) | Content::Cluster(_) if ends_with_joiner(cells, edge) => {
                self.joiner_text(cell);
            }
            Content::Char(_) | Content::Cluster(_) => {
                self.text(cell, prints_in_place(cells, edge));
            }
            Content::Sized { block, .. } => {
                self.set_pen(cell.attrs);
                self.sized(block);
            }
            _ => {
                // ECH は折り返し待ちを動かさない。1 列の行では、行の印も消すので、呼ぶ側があとで消す
                self.set_pen(background(cell));
                // 左の字とつながる字（国旗の 2 字目）は、空白にする
                let joins = edge > 0 && joins_emoji(&cells[head(edge - 1)].text(), filler);
                self.char(if joins { ' ' } else { filler });
                if cells.len() > 1 {
                    erase::write_erase_characters(&mut self.buf, 1);
                }
            }
        }
    }
}

/// 折り返すためだけに、行の右端で書く字。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filler {
    /// 全角の空白。右端に入りきらずに折り返し、右端は余りになる。
    WideBlank,
    /// 1 列の OSC 66 の空白。右端が大きな字の下の行なので、そこを飛び越えて折り返す。
    PastBlock,
    /// 2 列の OSC 66 の空白。右端の字を変えずに、右端から折り返す。
    TwoColumns,
    /// 折り返し待ちから書く、1 列の OSC 66 の空白（折り返した先に 1 列しか無いとき）。右端の字の末尾の ZWJ とは
    /// つながらない。
    OneColumn,
}

/// 行 `above` の右端から行 `line` へ折り返すために書く字。
fn filler(above: &Line, line: &Line, target: Target) -> Filler {
    let cells = line.cells();
    let edge = cells.len() - 1;
    let x = landing(line, target).unwrap_or(0);
    if above.ends_with_leftover() {
        Filler::WideBlank
    } else if is_block_below(&above.cells()[edge], target) {
        Filler::PastBlock
    } else if x < edge && !is_block_below(&cells[x + 1], target) {
        Filler::TwoColumns
    } else {
        Filler::OneColumn
    }
}

/// 書き終えた行 `above` の右端で、行 `line` の最初の字を書くと、そのまま折り返して元の行になるか。`waiting` は、
/// 右端で折り返しを待っているか。
fn first_character_wraps(above: &Line, line: &Line, waiting: bool, target: Target) -> bool {
    let first = &line.cells()[0];
    // 右端の字（余りのときは、その左の字）とつながって 1 つの絵文字になる字は、折り返さない
    let last = above
        .cells()
        .iter()
        .rfind(|c| !c.is_wide_tail() && !c.is_empty());
    let joins = last.is_some_and(|last| joins_left(last, first));
    let wraps = match &first.content {
        Content::Char(_) | Content::Cluster(_) if above.ends_with_leftover() => {
            first.is_wide() && starts_wide(first) && prints_as_one_cell(first, false)
        }
        Content::Char(_) | Content::Cluster(_) => waiting && !widens(first),
        Content::Sized { block, dy: 0, .. } => {
            waiting && (block.scale == 1 || target == Target::Screen)
        }
        _ => false,
    };
    // 画面の外へ送りながら書くときは、折り返した先の行が、そのときの背景色で作られる
    let colourless = target == Target::Screen || first.attrs.bg == Color::Default;
    wraps
        && !joins
        && colourless
        && line.prompt != Some(0)
        && !needs_input_mark(line)
        && !needs_finish(above)
}

/// 行 `line` が、次の行 `next` へ折り返しているか（`next` に、折り返した字が入る所があること）。
fn can_wrap(line: &Line, next: &Line, target: Target) -> bool {
    line.is_wrapped()
        && landing(next, target)
            // 全角の字は、そこから 2 列なければ、さらに次の行へ折り返す
            .is_some_and(|x| !line.ends_with_leftover() || x + 1 < line.cells().len())
}

/// 行 `line` へ折り返した字が入る列。大きな字の下のセルは飛び越える。入る所が無ければ `None`。
fn landing(line: &Line, target: Target) -> Option<usize> {
    line.cells().iter().position(|c| !is_block_below(c, target))
}

/// 入力の行の印が、行のセルを書くだけでは付かないか。印は、ふつうの字を書いた行に付く（OSC 66 の字では付かない）。
fn needs_input_mark(line: &Line) -> bool {
    let cells = line.cells();
    let plain = |x: usize| {
        matches!(cells[x].content, Content::Char(_) | Content::Cluster(_))
            && prints_in_place(cells, x)
    };
    line.is_input() && !(0..cells.len()).any(plain)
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
    let cells = line.cells();
    let left = cells[..cells.len() - 1]
        .iter()
        .rposition(|c| !c.is_wide_tail());
    line.ends_with_leftover() && left.is_some_and(|x| ends_with_joiner(cells, x))
}

#[cfg(test)]
mod tests {
    //! 折り返しのつながりと、行に付く印の書き出し。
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
