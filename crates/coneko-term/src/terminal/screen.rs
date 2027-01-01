//! 画面のモデル。セル・カーソル・スクロールバック・代替画面を持つ。
//!
//! シーケンスの解釈（#4）はここに含まない。ここにあるのは、解釈した結果から呼ぶ操作。
//!
//! あとで足すもの（セルに付く画像）のために、
//! `Content` などの enum は `#[non_exhaustive]`、カーソルは `Buffer` の 1 つの値にまとめてある。追加のカーソルは [`ExtraCursors`] で `Screen` が持つ。
//!
//! 左右のマージン（DECSLRM）は持たない。xterm.js 6.0.0 が対応していないため。
//!
//! 画面を読む道具は子のモジュールに置く。選択の範囲と選んだ字の取り出しは [`selection`]、URL の検出は [`urls`]。
//! 画像の配置（[`Placement`]。セルに錨を下ろした画像の置き方）を行と一緒に持つ操作は `placement` に置く。
//!
//! 画面そのものの規則で、位置や範囲の決め方が込み入った操作も子のモジュールに置く。どれも命令の書き方
//! （VT の構文・パラメーターの省略値・1 から数える位置）を知らず、画面の型だけで受ける。
//! - `motion`: カーソルの移動先（スクロール範囲・原点モード・逆方向の折り返し）と、その移動（`Screen::move_cursor`・
//!   `Screen::step_back`・`Screen::restrict_cursor_to_region`）。
//! - `erase`: 行と画面の消去の範囲と順序と、その消去（`Screen::erase`）。
//! - `area`: 範囲を原点モード・スクロール範囲に当てたセルの属性の書き換え（`Screen::change_attrs_in`）。

mod area;
mod buffer;
mod cell;
mod erase;
mod extra_cursors;
mod motion;
mod placement;
pub mod selection;
pub mod urls;

use unicode_width::UnicodeWidthChar;

use crate::support::work;
pub(crate) use area::{Area, Extent};
pub(crate) use buffer::{Buffer, CursorPos, Feed, Released};
pub use buffer::{Line, SavedCursor, MAX_PLACEMENTS};
use buffer::{Pushes, Wipes};
pub use cell::{
    Align, AttrFlags, Attrs, Cell, Color, Content, SizedBlock, Underline, UnderlineStyle,
};
// 1 つのセルに入る字の数の上限は、画面の書き出しも使う
pub(crate) use cell::MAX_CLUSTER_CHARS;
// 絵文字がつながる条件は、OSC 66 の字の分け方と、画面の書き出しも使う
pub(crate) use cell::joins_emoji;
pub(crate) use erase::Erase;
pub use extra_cursors::{ExtraCursorColor, ExtraCursorShape, ExtraCursors, MAX_EXTRA_CURSORS};
pub(crate) use motion::Motion;
pub(crate) use placement::AutoSide;
pub use placement::{Placement, MAX_RELATIVES};
pub(crate) use placement::{PlacementName, RelativePlacement};

/// スクロールバックの既定の行数。
pub const DEFAULT_SCROLLBACK: usize = 5000;

/// カーソルの見た目の形。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CursorShape {
    #[default]
    /// ブロック。
    Block,
    /// 下線。
    Underline,
    /// 縦棒。
    Bar,
}

/// カーソルの状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    /// 列（0 始まり）。
    pub x: usize,
    /// 行（0 始まり）。
    pub y: usize,
    /// 行末まで書いて、次の字で折り返す状態。
    pub pending_wrap: bool,
    /// 見た目の形。
    pub shape: CursorShape,
    /// 点滅するか。
    pub blinking: bool,
    /// 表示するか。
    pub visible: bool,
}

/// 主画面と代替画面で 1 つずつ持つ値。どちらを使うかは、代替画面に切り替わっているか
/// （[`Screen::is_alt_screen`]）で選ぶ。画面のバッファのほか、端末の状態が画面ごとに持つもの
/// （kitty keyboard protocol のフラグ・ポインターの形の積み重ね）にも使う。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PerScreen<T> {
    /// 主画面の値。
    pub(crate) main: T,
    /// 代替画面の値。
    pub(crate) alt: T,
}

impl<T> PerScreen<T> {
    /// `alt` なら代替画面の値、でなければ主画面の値。
    pub(crate) fn get(&self, alt: bool) -> &T {
        if alt {
            &self.alt
        } else {
            &self.main
        }
    }

    /// `alt` なら代替画面の値、でなければ主画面の値（書く）。
    pub(crate) fn get_mut(&mut self, alt: bool) -> &mut T {
        if alt {
            &mut self.alt
        } else {
            &mut self.main
        }
    }
}

#[derive(Clone, Debug)]
/// 画面。主画面と代替画面を持ち、字の書き込み・カーソル・スクロール・タブ・大きさの変更を受ける。
pub struct Screen {
    /// 主画面のバッファ（スクロールバックを持つ）と代替画面のバッファ（持たない）。
    buffers: PerScreen<Buffer>,
    alt_active: bool,
    /// 字を書くときに使う属性。
    pub pen: Attrs,
    /// 行末で折り返すか（DECAWM）。
    pub wraparound: bool,
    /// カーソルの形。
    pub cursor_shape: CursorShape,
    /// カーソルが点滅するか。
    pub cursor_blinking: bool,
    /// カーソルが点滅するかの既定（[`Screen::set_default_cursor_blinking`]）。
    default_cursor_blinking: bool,
    /// カーソルを表示するか。
    pub cursor_visible: bool,
    /// 挿入モード（IRM）。字が新しく使うセルの分だけ、右のセルを押し出す。
    pub insert_mode: bool,
    /// 追加のカーソル（kitty の multiple cursors protocol）。主画面と代替画面で共有し、
    /// 画面の切り替えと RIS で空になる。
    pub extra_cursors: ExtraCursors,
    /// まだ回収していない仕事量のうち、どちらのバッファのものでもない分（[`crate::support::work`]）。
    work: u64,
    /// 次に作るバッファの世代の番号（[`Buffer::generation`]）。作るたびに増やし、初期の状態に戻しても 0 に戻さない。
    next_generation: u64,
}

impl Screen {
    /// `rows` 行 `cols` 列の画面。スクロールバックは既定の行数。
    pub fn new(rows: usize, cols: usize) -> Screen {
        Screen::with_scrollback(rows, cols, DEFAULT_SCROLLBACK)
    }

    /// スクロールバックの行数を指定する。行数と列数は 1 以上。
    pub fn with_scrollback(rows: usize, cols: usize, scrollback: usize) -> Screen {
        Screen::with_generation(rows, cols, scrollback, 0)
    }

    /// 新しい画面。バッファの世代の番号は `generation` から付ける。
    fn with_generation(rows: usize, cols: usize, scrollback: usize, generation: u64) -> Screen {
        assert!(rows >= 1 && cols >= 1, "rows and cols must be at least 1");
        Screen {
            buffers: PerScreen {
                main: Buffer::new(rows, cols, scrollback, generation),
                alt: Buffer::new_alt(rows, cols, generation + 1),
            },
            alt_active: false,
            pen: Attrs::default(),
            wraparound: true,
            cursor_shape: CursorShape::default(),
            cursor_blinking: false,
            default_cursor_blinking: false,
            cursor_visible: true,
            insert_mode: false,
            extra_cursors: ExtraCursors::default(),
            work: 0,
            next_generation: generation + 2,
        }
    }

    /// カーソルが点滅するかの既定を決め、今のカーソルにも当てる。[`Screen::reset`]（RIS）と DECSTR と、既定の形を選ぶ
    /// DECSCUSR（`CSI 0 SP q`）は、この既定に戻す。決めなければ点滅しない。
    pub fn set_default_cursor_blinking(&mut self, blinking: bool) {
        self.default_cursor_blinking = blinking;
        self.cursor_blinking = blinking;
    }

    /// カーソルの形と点滅を既定に戻す。
    pub(crate) fn reset_cursor_style(&mut self) {
        self.cursor_shape = CursorShape::default();
        self.cursor_blinking = self.default_cursor_blinking;
    }

    /// 今の画面のバッファの世代の番号（[`Buffer::generation`]）。
    pub(crate) fn generation(&self) -> u64 {
        self.buf().generation
    }

    /// まだ回収していない仕事量を取り出して 0 に戻す。主画面と代替画面の両方のバッファの分を含む
    /// （使っていない方のバッファにも、切り替えの直後は量が残っている）。
    pub(crate) fn take_work(&mut self) -> u64 {
        let w = self
            .work
            .saturating_add(self.buffers.main.work)
            .saturating_add(self.buffers.alt.work);
        // 1 バイトごとに呼ぶので、溜まっていないとき（シーケンスの途中のバイトなど）は書き込まない
        if w != 0 {
            self.work = 0;
            self.buffers.main.work = 0;
            self.buffers.alt.work = 0;
        }
        w
    }

    /// まだ回収していない仕事量（テスト用。取り出さない）。
    #[cfg(test)]
    pub(crate) fn pending_work(&self) -> u64 {
        self.work
            .saturating_add(self.buffers.main.work)
            .saturating_add(self.buffers.alt.work)
    }

    fn charge(&mut self, n: usize) {
        self.work = self.work.saturating_add(n as u64);
    }

    /// 代替画面のバッファを空に作り直す。まだ回収していない仕事量は引き継ぎ、作り直す分を足す。
    fn renew_alt(&mut self) {
        let (rows, cols) = (self.buffers.main.rows, self.buffers.main.cols);
        let carried = self.buffers.alt.work;
        self.buffers.alt = Buffer::new_alt(rows, cols, self.next_generation);
        self.next_generation += 1;
        self.buffers.alt.work = carried;
        // 古いバッファを捨て、新しいバッファを作る
        self.charge(work::cells(rows.saturating_mul(cols).saturating_mul(2)));
    }

    /// 主画面と代替画面のバッファ（書き出し用）。
    pub(crate) fn buffers(&self) -> &PerScreen<Buffer> {
        &self.buffers
    }

    fn buf(&self) -> &Buffer {
        self.buffers.get(self.alt_active)
    }

    fn buf_mut(&mut self) -> &mut Buffer {
        self.buffers.get_mut(self.alt_active)
    }

    /// 行数。
    pub fn rows(&self) -> usize {
        self.buf().rows
    }

    /// 列数。
    pub fn cols(&self) -> usize {
        self.buf().cols
    }

    // ---- 読む ----

    /// 見えている画面の `y` 行目（0 始まり）。
    pub fn row(&self, y: usize) -> &Line {
        self.buf().line(y)
    }

    /// スクロールバックの行数。代替画面では常に 0。
    pub fn scrollback_len(&self) -> usize {
        self.buf().scrollback_len()
    }

    /// 上から捨てた行の数の合計。スクロールバックがあれば、その上から捨てた行。代替画面のように
    /// 無ければ、行送りで画面の上端から出た行。
    /// 行の位置にこの値を足した「通し番号」は、スクロールで行が捨てられても変わらない（スクロール範囲の下に
    /// 残った動かない行だけは、押し出した行の数だけ増える）。
    /// 大きさを変えて組み直したときは、通し番号は引き継がれない。
    pub fn scrollback_trimmed(&self) -> u64 {
        self.buf().trimmed
    }

    /// 下に動かない行を残した行送りの記録（[`selection::Selection`] が、覚えた通し番号を直すのに使う）。
    fn pushes(&self) -> &Pushes {
        &self.buf().pushes
    }

    /// 画面全体を消した記録（[`selection::Selection`] が、選んだ字が消されたかを知るのに使う）。
    fn wipes(&self) -> &Wipes {
        &self.buf().wipes
    }

    /// 画面全体を消したことを記録する。
    fn record_wipe(&mut self) {
        let top = self.scrollback_trimmed() + self.scrollback_len() as u64;
        let pushed = self.pushes().total();
        self.buf_mut().wipes.add(top, pushed);
    }

    /// スクロールバックの `i` 行目。0 が一番古い行。
    pub fn scrollback_row(&self, i: usize) -> &Line {
        assert!(i < self.scrollback_len());
        self.buf().nth_line(i)
    }

    /// カーソルの状態。
    pub fn cursor(&self) -> Cursor {
        let c = self.buf().cursor;
        Cursor {
            x: c.x,
            y: c.y,
            pending_wrap: c.pending_wrap,
            shape: self.cursor_shape,
            blinking: self.cursor_blinking,
            visible: self.cursor_visible,
        }
    }

    /// 保存したカーソル（DECSC）。
    pub fn saved_cursor(&self) -> Option<SavedCursor> {
        self.buf().saved
    }

    /// スクロール範囲の上端と下端（どちらも含む、0 始まり）。
    pub fn scroll_region(&self) -> (usize, usize) {
        (self.buf().scroll_top, self.buf().scroll_bottom)
    }

    /// 代替画面に切り替わっているか。
    pub fn is_alt_screen(&self) -> bool {
        self.alt_active
    }

    /// タブ位置の列（昇順）。
    pub fn tab_stops(&self) -> Vec<usize> {
        let tabs = &self.buf().tabs;
        (0..tabs.len()).filter(|&x| tabs[x]).collect()
    }

    /// 変わった行（見えている画面の行番号）。
    pub fn dirty_rows(&self) -> Vec<usize> {
        (0..self.rows())
            .filter(|&y| self.row(y).is_dirty())
            .collect()
    }

    /// 変わった行を返し、「変わった」の印を消す。スクロールバックの行の印も消す。
    pub fn take_dirty_rows(&mut self) -> Vec<usize> {
        let rows = self.dirty_rows();
        self.buf_mut().clear_dirty();
        rows
    }

    // ---- 書く ----

    /// カーソルのある行に、シェルが入力を受けている行の印をつける。
    pub fn mark_input(&mut self) {
        self.buf_mut().mark_input();
    }

    /// カーソルの位置に、プロンプトの始まり（OSC 133 の `A`）の印をつける。
    pub fn mark_prompt_start(&mut self) {
        self.buf_mut().mark_prompt_start();
    }

    /// 字を 1 つ、カーソルの位置に書く。結合文字は直前の字につく。制御文字は無視する。
    // 字の書き込みは最も熱い経路なので、呼ぶ所（プロトコルの字の書き込み）に展開させる。展開しないと、
    // 1 MiB のふつうの字の書き込みで命令の数が 2〜3 % 増えた（モジュールの置き場所が変わると、LLVM が展開しなくなる）。
    #[inline(always)]
    pub fn print(&mut self, c: char) {
        let Some(width) = c.width() else { return };
        let (pen, wrap, insert) = (self.pen, self.wraparound, self.insert_mode);
        self.buf_mut().print(c, width, &pen, wrap, insert);
    }

    /// 複数のセルにまたがる字をカーソルの位置に書く（kitty の text sizing）。
    pub fn print_sized(&mut self, block: SizedBlock) {
        let (pen, wrap) = (self.pen, self.wraparound);
        self.buf_mut().print_sized(block, &pen, wrap);
    }

    /// 文字列を 1 字ずつ `print` する。
    pub fn print_str(&mut self, s: &str) {
        for c in s.chars() {
            self.print(c);
        }
    }

    /// 行 `y` の `x0..x1` を消す。背景色は `pen` のものを使う。
    pub fn erase_cells(&mut self, y: usize, x0: usize, x1: usize) {
        let pen = self.pen;
        self.buf_mut().erase_cells(y, x0, x1, &pen);
    }

    /// 行 `y` の `x0..x1`（列の数で切る）のセルの属性を `f` で書き換える。字は変えない。
    pub fn update_attrs(&mut self, y: usize, x0: usize, x1: usize, mut f: impl FnMut(&mut Attrs)) {
        if y >= self.rows() {
            return;
        }
        let x1 = x1.min(self.cols());
        if x0 >= x1 {
            return;
        }
        self.charge(work::cells(x1 - x0));
        let line = self.buf_mut().line_mut(y);
        for cell in &mut line.cells[x0..x1] {
            f(&mut cell.attrs);
        }
    }

    // ---- カーソル ----

    /// カーソルを動かす。画面の中に収める。
    pub fn set_cursor(&mut self, x: usize, y: usize) {
        let (rows, cols) = (self.rows(), self.cols());
        let c = &mut self.buf_mut().cursor;
        c.x = x.min(cols - 1);
        c.y = y.min(rows - 1);
        c.pending_wrap = false;
    }

    /// カーソルを左端へ（CR）。
    pub fn carriage_return(&mut self) {
        let c = &mut self.buf_mut().cursor;
        c.x = 0;
        c.pending_wrap = false;
    }

    /// LF / IND。範囲の下端ならスクロールする。
    pub fn index(&mut self) {
        let pen = self.pen;
        self.buf_mut().index(&pen);
    }

    /// IND を `n` 回したのと同じ（`feed_start` から `feed_step` を終わるまで）。
    pub fn index_n(&mut self, n: usize) {
        let mut feed = self.feed_start(n);
        while !feed.is_done() {
            self.feed_step(&mut feed);
        }
    }

    /// IND を `n` 回する手続きを始める。カーソルを下げる所（スクロールしない所）だけをして、残りを返す。
    pub(crate) fn feed_start(&mut self, n: usize) -> Feed {
        let alt = self.alt_active;
        let mut feed = self.buf_mut().feed_start(n);
        feed.alt = alt;
        feed
    }

    /// [`Screen::feed_start`] の残りを 1 歩進める（カーソルを下げるか、範囲の高さまで送る）。
    /// 何で区切っても、結果は IND を同じ回数したのと同じ。
    pub(crate) fn feed_step(&mut self, feed: &mut Feed) {
        if feed.alt != self.alt_active {
            feed.alt = self.alt_active;
            feed.restart();
        }
        let pen = self.pen;
        self.buf_mut().feed_step(feed, &pen);
    }

    /// RI。範囲の上端ならスクロールする。
    pub fn reverse_index(&mut self) {
        let pen = self.pen;
        self.buf_mut().reverse_index(&pen);
    }

    /// DECSC。位置・折り返し待ち・属性を保存する。
    pub fn save_cursor(&mut self) {
        let attrs = self.pen;
        let b = self.buf_mut();
        b.saved = Some(SavedCursor {
            x: b.cursor.x,
            y: b.cursor.y,
            pending_wrap: b.cursor.pending_wrap,
            attrs,
        });
    }

    /// DECRC。保存が無ければ左上と既定の属性に戻す。
    pub fn restore_cursor(&mut self) {
        let saved = self.buf().saved.unwrap_or(SavedCursor {
            x: 0,
            y: 0,
            pending_wrap: false,
            attrs: Attrs::default(),
        });
        let b = self.buf_mut();
        b.cursor.x = saved.x;
        b.cursor.y = saved.y;
        b.cursor.pending_wrap = saved.pending_wrap;
        self.pen = saved.attrs;
    }

    // ---- スクロール ----

    /// スクロール範囲を決める（どちらも含む）。不正なら何もしない。成功したらカーソルは左上へ。
    pub fn set_scroll_region(&mut self, top: usize, bottom: usize) -> bool {
        let rows = self.rows();
        if top >= bottom || bottom >= rows {
            return false;
        }
        let b = self.buf_mut();
        b.scroll_top = top;
        b.scroll_bottom = bottom;
        b.cursor.x = 0;
        b.cursor.y = 0;
        b.cursor.pending_wrap = false;
        true
    }

    /// スクロール範囲を画面全体に戻す。
    pub fn reset_scroll_region(&mut self) {
        let rows = self.rows();
        let b = self.buf_mut();
        b.scroll_top = 0;
        b.scroll_bottom = rows - 1;
    }

    /// スクロール範囲を `n` 行ぶん上へ送る。
    pub fn scroll_up(&mut self, n: usize) {
        let (pen, (t, b)) = (self.pen, self.scroll_region());
        self.buf_mut().scroll_up(t, b, n, &pen);
    }

    /// スクロール範囲を `n` 行ぶん下へ送る。
    pub fn scroll_down(&mut self, n: usize) {
        let (pen, (t, b)) = (self.pen, self.scroll_region());
        self.buf_mut().scroll_down(t, b, n, &pen);
    }

    /// スクロール範囲を `n` 行ぶん下へ送り、空きにスクロールバックの行を戻す（`CSI n + T`）。
    /// 代替画面にはスクロールバックが無いので、`scroll_down` と同じ。
    pub fn unscroll(&mut self, n: usize) {
        let (pen, (t, b)) = (self.pen, self.scroll_region());
        self.buf_mut().unscroll(t, b, n, &pen);
    }

    /// スクロール範囲を `n` 行ぶん上へ送る。`scroll_up` と違い、押し出した行はスクロールバックに
    /// 残さない（SU。xterm.js と同じ）。
    pub fn scroll_up_discard(&mut self, n: usize) {
        let (pen, (t, b)) = (self.pen, self.scroll_region());
        self.buf_mut().scroll_up_discard(t, b, n, &pen);
    }

    /// スクロール範囲を `n` 列ぶん左へ送る（SL）。カーソルがスクロール範囲の外なら何もしない（xterm.js と同じ）。
    pub fn scroll_left(&mut self, n: usize) {
        let pen = self.pen;
        if self.cursor_in_region() {
            self.buf_mut().delete_columns(0, n, &pen);
        }
    }

    /// スクロール範囲を `n` 列ぶん右へ送る（SR）。カーソルがスクロール範囲の外なら何もしない（xterm.js と同じ）。
    pub fn scroll_right(&mut self, n: usize) {
        let pen = self.pen;
        if self.cursor_in_region() {
            self.buf_mut().insert_columns(0, n, &pen);
        }
    }

    /// カーソルの行がスクロール範囲の中か。
    fn cursor_in_region(&self) -> bool {
        let (top, bottom) = self.scroll_region();
        (top..=bottom).contains(&self.buf().cursor.y)
    }

    /// カーソルの行に空の行を `n` 行入れる（IL）。カーソルがスクロール範囲の外なら何もしない。
    /// 成功したらカーソルは左端へ。
    pub fn insert_lines(&mut self, n: usize) {
        let (pen, (t, b)) = (self.pen, self.scroll_region());
        let buf = self.buf_mut();
        let y = buf.cursor.y;
        if y < t || y > b {
            return;
        }
        buf.scroll_down(y, b, n, &pen);
        buf.cursor.x = 0;
        buf.cursor.pending_wrap = false;
    }

    /// カーソルの行から `n` 行を消す（DL）。カーソルがスクロール範囲の外なら何もしない。
    /// 成功したらカーソルは左端へ。消した行はスクロールバックに残さない。
    pub fn delete_lines(&mut self, n: usize) {
        let (pen, (t, b)) = (self.pen, self.scroll_region());
        let buf = self.buf_mut();
        let y = buf.cursor.y;
        if y < t || y > b {
            return;
        }
        buf.scroll_up_discard(y, b, n, &pen);
        buf.cursor.x = 0;
        buf.cursor.pending_wrap = false;
    }

    // ---- セルの挿入と削除 ----

    /// カーソルの位置に空のセルを `n` 個入れる（ICH）。右のセルは押し出される。カーソルは動かない。
    pub fn insert_cells(&mut self, n: usize) {
        let pen = self.pen;
        self.buf_mut().insert_cells(n, &pen);
    }

    /// カーソルの位置から `n` 個のセルを消して詰める（DCH）。カーソルは動かない。
    pub fn delete_cells(&mut self, n: usize) {
        let pen = self.pen;
        self.buf_mut().delete_cells(n, &pen);
    }

    /// カーソルの列に空の列を `n` 個入れる（DECIC）。スクロール範囲の全部の行で、右の列は押し出される。
    /// カーソルがスクロール範囲の外なら何もしない。カーソルは動かない。
    pub fn insert_columns(&mut self, n: usize) {
        let pen = self.pen;
        if self.cursor_in_region() {
            let b = self.buf_mut();
            b.insert_columns(b.cursor.x, n, &pen);
            b.cursor.pending_wrap = false;
        }
    }

    /// カーソルの列から `n` 列を消して詰める（DECDC）。範囲とカーソルは [`Screen::insert_columns`] と同じ。
    pub fn delete_columns(&mut self, n: usize) {
        let pen = self.pen;
        if self.cursor_in_region() {
            let b = self.buf_mut();
            b.delete_columns(b.cursor.x, n, &pen);
            b.cursor.pending_wrap = false;
        }
    }

    /// 全部のセルを `c` で埋め、スクロール範囲を戻してカーソルを左上へ置く（DECALN）。
    pub fn fill_with(&mut self, c: char) {
        self.reset_scroll_region();
        self.clear_visible_placements();
        let b = self.buf_mut();
        b.fill(c);
        b.cursor.x = 0;
        b.cursor.y = 0;
        b.cursor.pending_wrap = false;
    }

    /// 見えている画面の内容（字と画像）をスクロールバックへ移し、画面を `CSI 2 J` のあとと同じ空にする
    /// （kitty の `CSI 22 J`）。内容のある最後の行（画像の配置が覆う行を含む）までを移すので、
    /// 空の行をスクロールバックに積まない。字も画像も無い行（背景色だけの行を含む）は内容と数えないので、
    /// 画面の下にそういう行が続いていれば移さずに消す。代替画面にはスクロールバックが無いので、消すだけ。
    pub fn move_to_scrollback(&mut self) {
        let rows = self.rows();
        // 空の行を探して画面の全部のセルを見て、配置を探して全部の行を見る
        let lines = self.buf().lines.len();
        self.charge(work::cells(rows.saturating_mul(self.cols())) + work::cells(lines));
        let mut n = (0..rows)
            .rev()
            .find(|&y| !self.row(y).is_blank())
            .map_or(0, |y| y + 1);
        self.charge_relative_positions();
        let relatives = self.relative_positions(|_| None);
        let relatives = relatives
            .into_iter()
            .filter_map(|(at, r)| at.map(|(row, _)| (row, &r.placement)));
        for (row, p) in self.placements().into_iter().chain(relatives) {
            let end = row + i64::from(p.rows);
            if end > 0 {
                n = n.max(end.min(rows as i64) as usize);
            }
        }
        if n > 0 {
            let pen = self.pen;
            self.buf_mut().scroll_up(0, rows - 1, n, &pen);
        }
    }

    /// スクロールバックを捨てる（ED 3）。
    pub fn clear_scrollback(&mut self) {
        self.buf_mut().clear_scrollback();
    }

    /// スクロールバックを、行を解放せずに外して返す（ED 3 の実行が使う）。画面の状態は
    /// [`Screen::clear_scrollback`] のあとと同じになる。スクロールバックが無ければ（代替画面を含む）`None`。
    /// 外した行は [`Screen::release_step`] で少しずつ解放する。
    pub(crate) fn take_scrollback(&mut self) -> Option<Released> {
        self.buf_mut().take_scrollback()
    }

    /// 外した行を、今の画面のセルの数ほど（少なくとも 1 行）解放する。まだ残っていれば真。
    pub(crate) fn release_step(&mut self, released: &mut Released) -> bool {
        let cells = self.rows().saturating_mul(self.cols());
        let w = released.step(cells);
        self.charge(w);
        !released.is_empty()
    }

    /// 全部を初期の状態に戻す（RIS）。大きさとスクロールバックの上限・カーソルの点滅の既定は変えない。
    pub fn reset(&mut self) {
        let cols = self.buffers.main.cols;
        // 捨てる分（両方の画面とスクロールバックのセル）を足す。
        let dropped =
            (self.buffers.main.lines.len() + self.buffers.alt.lines.len()).saturating_mul(cols);
        drop(self.reset_released());
        self.charge(work::cells(dropped));
    }

    /// [`Screen::reset`] と同じに戻すが、前の行を解放せずに返す（RIS の実行が使う）。前の行は
    /// [`Screen::release_step`] で少しずつ解放する。
    pub(crate) fn reset_released(&mut self) -> Released {
        let (rows, cols, max) = (
            self.buffers.main.rows,
            self.buffers.main.cols,
            self.buffers.main.max_scrollback,
        );
        // 作り直しても、まだ回収していない仕事量は引き継ぐ。作り直す分（両方の画面のセル）を足す。
        let carried = self.take_work();
        let made = rows.saturating_mul(cols).saturating_mul(2);
        let cursors = self.extra_cursors.len();
        let blinking = self.default_cursor_blinking;
        let old = std::mem::replace(
            self,
            Screen::with_generation(rows, cols, max, self.next_generation),
        );
        self.set_default_cursor_blinking(blinking);
        self.work = carried;
        self.charge(work::cells(made) + cursors);
        let PerScreen { main, alt } = old.buffers;
        let mut released = Released::default();
        released.take_all(main);
        released.take_all(alt);
        released
    }

    /// 端末の設定のうち、画面が持つものを初期に戻す（DECSTR）: ペン・自動折り返し・挿入モード・カーソルの形と点滅と
    /// 表示・今の画面のスクロール範囲と保存したカーソル。字・カーソルの位置・タブ位置は変えない。
    pub(crate) fn soft_reset(&mut self) {
        self.pen = Attrs::default();
        self.wraparound = true;
        self.insert_mode = false;
        self.reset_cursor_style();
        self.cursor_visible = true;
        self.reset_scroll_region();
        self.buf_mut().saved = None;
    }

    // ---- タブ ----

    /// カーソルの列にタブ位置を置く（HTS）。
    pub fn set_tab_stop(&mut self) {
        let b = self.buf_mut();
        b.tabs[b.cursor.x] = true;
    }

    /// カーソルの列のタブ位置を消す。
    pub fn clear_tab_stop(&mut self) {
        let b = self.buf_mut();
        b.tabs[b.cursor.x] = false;
    }

    /// タブ位置をすべて消す。
    pub fn clear_all_tab_stops(&mut self) {
        let b = self.buf_mut();
        b.charge_cells(b.cols);
        b.tabs.fill(false);
    }

    /// 次のタブ位置へ（HT）。無ければ右端。折り返し待ちなら、もう右端にいるので動かず、折り返し待ちのまま
    /// （xterm と同じ）。
    pub fn tab(&mut self) {
        let b = self.buf_mut();
        let x = (b.cursor.x + 1..b.cols)
            .find(|&x| b.tabs[x])
            .unwrap_or(b.cols - 1);
        b.charge_cells(x - b.cursor.x);
        b.cursor.x = x;
    }

    /// 前のタブ位置へ（CBT）。無ければ左端。
    pub fn back_tab(&mut self) {
        let b = self.buf_mut();
        let x = (0..b.cursor.x).rev().find(|&x| b.tabs[x]).unwrap_or(0);
        b.charge_cells(b.cursor.x - x);
        b.cursor.x = x;
        b.cursor.pending_wrap = false;
    }

    // ---- 画面を読む ----

    /// `offset` 行（スクロールバックの行数まで）さかのぼった表示の範囲の行のセルと、その行（数え方は
    /// [`Screen::rows_with_index`] と同じ）。
    pub(crate) fn rows_in_view(&self, offset: usize) -> impl Iterator<Item = (i64, &[Cell])> {
        let b = self.buf();
        let back = offset.min(b.scrollback_len());
        let first = b.scrollback_len() - back;
        (0..b.rows).map(move |i| (i as i64 - back as i64, b.nth_line(first + i).cells()))
    }

    /// 今の画面の行のセルと、その行（見えている画面の一番上を 0 とし、スクロールバックの中は負）。
    pub(crate) fn rows_with_index(&self) -> impl Iterator<Item = (i64, &[Cell])> {
        let b = self.buf();
        let base = b.scrollback_len() as i64;
        // 空の行の並びには、画像の場所を示す字が無いので飛ばす
        let mut blanks = b.blank_counter();
        b.lines
            .iter()
            .enumerate()
            .map(move |(i, l)| ((i + blanks.before(i)) as i64 - base, l.cells()))
    }

    // ---- 代替画面 ----

    /// 代替画面へ切り替える。代替画面は空の状態から始まり、スクロールバックを持たない。
    pub fn enter_alt_screen(&mut self) {
        if self.alt_active {
            return;
        }
        self.renew_alt();
        self.alt_active = true;
        self.charge(self.extra_cursors.len());
        self.extra_cursors.clear();
    }

    /// 主画面へ戻る。代替画面の中身は捨てる。
    pub fn leave_alt_screen(&mut self) {
        if !self.alt_active {
            return;
        }
        self.alt_active = false;
        self.charge(self.extra_cursors.len());
        self.extra_cursors.clear();
        // 代替画面の配置は捨てる
        self.renew_alt();
        self.buffers.main.mark_all_dirty();
    }

    // ---- 大きさ ----

    /// 大きさを変える。主画面は、列の数が変わったら折り返した行を組み直す（スクロールバックも）。
    /// 代替画面は組み直さず、はみ出した列を切り詰める。
    /// 行が減るときは、カーソルより下の行を捨て、足りなければ上の行をスクロールバックへ送る。
    /// 増えるときは、カーソルが最下行ならスクロールバックから行を引き戻す。
    pub fn resize(&mut self, rows: usize, cols: usize) {
        assert!(rows >= 1 && cols >= 1, "rows and cols must be at least 1");
        self.buffers.main.resize(rows, cols);
        self.buffers.alt.resize(rows, cols);
        self.extra_cursors.retain_within(rows, cols);
    }
}
