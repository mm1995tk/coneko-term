//! 画面の状態を、別の [`Terminal`] に書けば同じ画面になるバイト列として書き出す
//! （[`Terminal::serialize`]）。
//!
//! ここは、画面から何をどの順で書くか、書くか書かないか（テーマから変わった色だけ、など）、属性の差分、
//! 画像の選び方を決める。各命令のバイト列は [`coneko_term_codec::command`] の各機能が書き出す。
//!
//! 書き出すもの:
//!
//! - 主画面の scrollback（呼ぶ側が行数を決める）と見えている画面。文字と属性（SGR）、
//!   折り返した行のつながり。
//! - 代替画面に切り替わっていれば、代替画面の中身。そのとき主画面も（戻ったときのために）書く。
//! - カーソルの位置（折り返し待ちを含む）と、DECSC で保存したカーソル、スクロール範囲、タブ位置。
//! - カーソルの形・点滅・表示、字を書くときの属性。
//! - kitty keyboard protocol のフラグの積み重ね（主画面と代替画面で別々、積んだ段も）。
//! - モード: DECCKM・DECOM・自動折り返し・逆方向の折り返し・アプリケーションキーパッド・
//!   フォーカスの報告・bracketed paste・同期した出力・クリップボードの貼り付けイベント・
//!   マウス報告の種類と書き方・IRM・LNM。
//! - 文字・背景・カーソルの色とパレットのうち、[`Theme`](super::Theme) の色から変わっているもの。
//!   書く側と書かれる側のテーマが同じであることを前提にする。
//!
//! - シェルが入力を受けている行の印（OSC 133 の `B` と `D` にして書く。`C` は、一度でも出していたときだけ）。
//!   書かれる側がこの印を戻すので、書き直したあとも、コマンドの行は出力の行と見分けられる。
//!
//! - kitty graphics の画像と配置（下の「画像」の節）。
//!
//! 書き出さないもの: 文字集合（G0〜G3）、`CSI ? s` で保存した
//! モード、追加のカーソル、色の積み重ね、選択範囲の色など OSC 21 だけで変わる色、
//! 通知・クリップボード・drag and drop・file transfer の途中の状態、題名、プログラムの状態の記録。
//! 複数の行にまたがる文字（OSC 66 で `s` が 2 以上）は、scrollback の中では書かない。
//!
//! # 画像
//!
//! kitty graphics の画像を `a=t`（`i=` で ID を名指し、`I=` の番号があれば番号も、`q=2` で返事なし）
//! で送り直し、配置を `a=p`（`C=1` でカーソルを動かさない）で置き直す。画像が 1 つも無ければ何も
//! 書かない（バイト列は画像を扱う前と同じ）。
//!
//! - 送る画像は、書き出す配置（見えている画面、書き出す範囲の scrollback、代替画面、`U=1` の仮の
//!   配置）が使っているものだけ。配置の無い画像は送らない（見えないうえ、上限まで溜まると数百 MB に
//!   なるため）。そのため、送っただけで置いていない画像を、書き戻したあとに `a=p` で置くことはできない。
//! - 送る画像のデータの合計は、base64 にしたあとの字数で [`MAX_IMAGE_BASE64_LEN`] まで。超えるときは、
//!   代替画面（出ていれば）の配置を下の行から上へ、主画面の見えている画面の配置を下の行から上へ、
//!   `U=1` の仮の配置、主画面の scrollback の配置を新しい行から古い行へ、の順に選び、入らない画像
//!   （とその配置）は書かない。
//! - ID と番号は保つ（書き戻したあとに、シェルの側のプログラムが同じ ID・番号で置き直したり
//!   消したりできるように）。`I=` で送った画像の ID はターミナルが決めた ID なので、`i=` と `I=` を
//!   両方付けて送る（[`crate::graphics`] はこの組み合わせを、ID がターミナルの決める範囲のときだけ
//!   受け入れる）。ID が 0 の画像は名指しできないので送らない。
//! - 配置は、その配置を持つ行を書いたあとに置く（折り返しでつながる行は、つながりを書き終えてから、
//!   カーソルを上に戻して置く）。行と一緒に scrollback へ押し出されるので、scrollback の中の配置も
//!   同じ行に戻る。カーソルは、そのあといつもどおり置き直す。
//! - `c`・`r` を決めずに（画素のまま）置いた配置は、`c`・`r` を書かない。書かれる側のセルの大きさで
//!   セルの数を決め直す。
//! - アニメーションは送らない。根のコマ（1 コマ目）だけの止まった画像になる。コマの操作は数も
//!   大きさもあり、再生の状態も書かれる側では時計がずれるため。
//! - 書き出す範囲より古い scrollback の行に付いた配置は、下の行まで画像が伸びていても書かない。
//!   scrollback の中で、画面の行数より長く折り返してつながった行の、上のほう（カーソルを戻して
//!   届かない行）に付いた配置も書かない。
//!
//! 問い合わせ（DA・DSR・DECRQM・`CSI ? u` など、返事を求めるシーケンス）は入れない。
//! 書き出したバイト列は、先頭の RIS で書かれる側を初期状態に戻してから状態を作るので、
//! 新しい `Terminal` に書いても [`Terminal::take_output`] は空のまま。
//!
//! # 担当
//!
//! この親は、書く順番（初期化・画像のデータ・主画面・代替画面・色・モード・カーソル）と、1 枚の画面の
//! 書き方（scrollback・見えている行・タブ位置・スクロール範囲・保存したカーソル・カーソル）を持つ。
//!
//! - [`images`] は、書き出す画像の選び方（容量の上限）と、画像のデータ・配置の書き方。
//! - [`lines`] は、行のセルと折り返しのつながり・複数のセルにまたがる字の書き方。
//! - [`attrs`] は、字の属性（SGR）の差分と、テーマから変わった色の書き方。

mod attrs;
mod images;
mod lines;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

use super::{MouseEncoding, MouseProtocol, Terminal};
use crate::screen::cell::{Attrs, Content};
use crate::screen::{Buffer, CursorShape, Line};
use coneko_term_codec::command::input::keyboard;
use coneko_term_codec::command::mode::{self, AnsiMode, Mode, PrivateMode};
use coneko_term_codec::command::screen::cursor::{self, Appearance, RestoreMotion, Shape};
use coneko_term_codec::command::screen::{erase, index, scroll, tab};
use coneko_term_codec::command::shell::prompt::{self, PromptMark};
use coneko_term_codec::command::terminal;

pub(super) use images::MAX_IMAGE_BASE64_LEN;

impl Terminal {
    /// [`Terminal::serialize`] の、画像のデータの上限（base64 にしたあとの字数）を決められるもの。
    pub(super) fn serialize_with_image_base64_limit(
        &self,
        max_scrollback: usize,
        image_base64_limit: usize,
    ) -> Vec<u8> {
        let st = &self.state;
        let screen = &st.screen;
        let (primary, alt) = screen.buffers();
        let alt_active = screen.is_alt_screen();
        let mut out = Out {
            images: images::select(screen, &st.graphics, max_scrollback, image_base64_limit),
            ..Out::default()
        };

        // 書かれる側を初期状態に戻す。
        terminal::write_reset(&mut out.buf);
        if st.shell_input.marks_output() {
            // 出力の始まりを出すシェルだと覚えさせる（A のプロンプトの印を、幅が変わったときの組み直しに使うため）
            prompt::write_prompt_mark(&mut out.buf, PromptMark::CommandExecuted);
        }

        // 画像のデータ（持っている順。書かれる側で、古いものから捨てる順が同じになる）と、仮の配置。
        // 画面の配置は、行を書くときに置く。
        for image in st.graphics.iter() {
            if out.images.contains(&image.id) {
                out.transmit(image);
            }
        }
        for v in st.graphics.virtuals() {
            if out.images.contains(&v.image_id) {
                out.place(v, true);
            }
        }

        // 主画面。
        out.buffer(primary, max_scrollback, true);
        out.keyboard_stack(st.keyboard_flags[0].entries());
        if alt_active {
            // 1047 は保存のカーソルを動かさず、主画面のカーソルを代替画面へ引き継ぐだけ。
            out.mode(PrivateMode::AlternateScreenClear, true);
            out.buffer(alt, 0, false);
            out.keyboard_stack(st.keyboard_flags[1].entries());
        }

        out.input_state(st.shell_input.is_taking_input());
        out.colors(st.colours.colors(), st.colours.theme());

        // モード。字を書き終えてから立てる（自動折り返しや挿入モードが書き出しを邪魔しない）。
        let m = &st.modes;
        out.mode(PrivateMode::CursorKeys, m.application_cursor_keys);
        out.mode(PrivateMode::ReverseWraparound, m.reverse_wraparound);
        out.mode(PrivateMode::Keypad, m.application_keypad);
        out.mode(PrivateMode::FocusEvent, m.send_focus);
        out.mode(PrivateMode::BracketedPaste, m.bracketed_paste);
        out.mode(PrivateMode::SynchronizedOutput, m.synchronized_output);
        out.mode(PrivateMode::ClipboardPasteEvents, m.clipboard_paste_events);
        match m.mouse_protocol {
            MouseProtocol::X10 => out.mode(PrivateMode::X10Mouse, true),
            MouseProtocol::Vt200 => out.mode(PrivateMode::NormalMouse, true),
            MouseProtocol::Drag => out.mode(PrivateMode::ButtonEventMouse, true),
            MouseProtocol::Any => out.mode(PrivateMode::AnyEventMouse, true),
            _ => {}
        }
        match m.mouse_encoding {
            MouseEncoding::Utf8 => out.mode(PrivateMode::Utf8Mouse, true),
            MouseEncoding::Sgr => out.mode(PrivateMode::SgrMouse, true),
            MouseEncoding::Urxvt => out.mode(PrivateMode::UrxvtMouse, true),
            MouseEncoding::SgrPixels => out.mode(PrivateMode::SgrPixelsMouse, true),
            _ => {}
        }
        if !screen.wraparound {
            out.mode(PrivateMode::AutoWrap, false);
        }
        if !screen.cursor_visible {
            out.mode(PrivateMode::CursorVisible, false);
        }

        // 原点モードは、立てるとカーソルが左上へ行く。立ててから、動いている画面のカーソルを置く。
        let active = if alt_active { alt } else { primary };
        if m.origin {
            out.mode(PrivateMode::Origin, true);
        }
        out.place_cursor(
            active,
            active.cursor.x,
            active.cursor.y,
            active.cursor.pending_wrap,
            m.origin,
        );

        if screen.insert_mode {
            mode::write_mode(&mut out.buf, Mode::Ansi(AnsiMode::Insert), true);
        }
        if m.linefeed_newline {
            mode::write_mode(&mut out.buf, Mode::Ansi(AnsiMode::LinefeedNewline), true);
        }
        let shape = match screen.cursor_shape {
            CursorShape::Block => Shape::Block,
            CursorShape::Underline => Shape::Underline,
            CursorShape::Bar => Shape::Bar,
        };
        let appearance = Appearance {
            shape,
            blinking: screen.cursor_blinking,
        };
        cursor::write_cursor_style(&mut out.buf, appearance);
        out.set_pen(screen.pen);
        out.buf
    }
}

/// 出力と、いま書き手に効いている属性。命令のバイト列は [`coneko_term_codec::command`] の各機能が書き出す。
#[derive(Default)]
struct Out {
    buf: Vec<u8>,
    pen: Attrs,
    /// 書き手が、シェルの入力を受けている間（OSC 133 の `B` のあと）にいるか。
    shell_input: bool,
    /// 書き出す画像の ID。この画像の配置だけを置く。
    images: HashSet<u32>,
}

/// 画面の数（行・列・数）を、命令に書く数にする。`u32` に収まらなければ `u32::MAX`。
fn num(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
impl Out {
    /// 次に書く字が、シェルの入力の行になるかどうかを、書かれる側に伝える。
    fn input_state(&mut self, on: bool) {
        if self.shell_input != on {
            self.shell_input = on;
            let mark = if on {
                PromptMark::CommandStart
            } else {
                PromptMark::CommandFinished
            };
            prompt::write_prompt_mark(&mut self.buf, mark);
        }
    }

    fn mode(&mut self, mode: PrivateMode, on: bool) {
        mode::write_mode(&mut self.buf, Mode::Private(mode), on);
    }

    fn cup(&mut self, x: usize, y: usize) {
        cursor::write_motion(
            &mut self.buf,
            RestoreMotion::Position {
                row: num(y + 1),
                column: num(x + 1),
            },
        );
    }

    fn cha(&mut self, x: usize) {
        cursor::write_motion(&mut self.buf, RestoreMotion::Column(num(x + 1)));
    }

    fn keyboard_stack(&mut self, entries: &[u32]) {
        for &f in entries {
            keyboard::write_keyboard_push(&mut self.buf, f);
        }
    }

    /// 1 枚分の画面を書く。`scrollback` が真なら、新しいほうから `max_scrollback` 行の scrollback も。
    fn buffer(&mut self, buf: &Buffer, max_scrollback: usize, scrollback: bool) {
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
    fn place_cursor(&mut self, buf: &Buffer, x: usize, y: usize, pending: bool, origin: bool) {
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
