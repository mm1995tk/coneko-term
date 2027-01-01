//! REP（`CSI n b`）で繰り返す字: 元と同じ字を、書き手に最後に書いた字として覚えさせる。

use super::cells::{block, ZWJ};
use super::Out;
use crate::terminal::screen::{joins_emoji, Buffer, Cell, Content, Line};
use unicode_width::UnicodeWidthChar;

impl Out {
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
                && !left.is_some_and(|l| l.text().ends_with(ZWJ) || joins_emoji(&l.text(), c))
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
}
