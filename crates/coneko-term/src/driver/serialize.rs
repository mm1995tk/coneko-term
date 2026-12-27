//! 画面の状態を、別の [`Terminal`] に書けば同じ画面になるバイト列として書き出す
//! （[`Terminal::serialize`]）。
//!
//! ここは、画面から何をどの順で書くか、書くか書かないか（テーマから変わった色だけ、など）、属性の差分、
//! 画像の選び方を決める。各命令のバイト列は、各機能のファイルの書き出し関数（`write_*`）が書く。
//!
//! 書き出すもの:
//!
//! - 主画面の scrollback（呼ぶ側が行数を決める）と見えている画面。文字と属性（SGR と DECSCA）、
//!   折り返した行のつながり（scrollback の最後の行と画面の一番上の行の間も）。
//! - 代替画面に切り替わっていれば、代替画面の中身。そのとき主画面も（戻ったときのために）書く。
//! - カーソルの位置（折り返し待ちを含む）と、DECSC で保存したカーソル、スクロール範囲、タブ位置。
//! - カーソルの形・点滅・表示、字を書くときの属性、REP で繰り返す直前の字。
//! - kitty keyboard protocol のフラグの積み重ね（主画面と代替画面で別々、積んだ段も）。
//! - モード: DECCKM・DECOM・自動折り返し・逆方向の折り返し・アプリケーションキーパッド・
//!   フォーカスの報告・bracketed paste・同期した出力・クリップボードの貼り付けイベント・
//!   マウス報告の種類と書き方・IRM・LNM。
//! - 文字・背景・カーソルの色とパレットのうち、[`Theme`](super::Theme) の色から変わっているもの。
//!   書く側と書かれる側のテーマが同じであることを前提にする。
//!
//! - シェルが入力を受けている行の印（OSC 133 の `B` と `D` にして書く。`C` は、一度でも出していたときだけ）と、
//!   プロンプトの始まりの印（`A`。行の途中から始まるものも、その列に付ける）。書かれる側がこの印を戻すので、
//!   書き直したあとも、コマンドの行は出力の行と見分けられ、幅を変えたときの組み直しも同じになる。
//!
//! - kitty graphics の画像と配置（下の「画像」の節）。
//!
//! 書き出さないもの: 文字集合（G0〜G3）、`CSI ? s` で保存した
//! モード、追加のカーソル、色の積み重ね、選択範囲の色など OSC 21 だけで変わる色、
//! 通知・クリップボード・drag and drop・file transfer の途中の状態、題名、プログラムの状態の記録。
//! 複数の行にまたがる文字（OSC 66 で `s` が 2 以上）は、scrollback の中では書かない。
//! 折り返し待ちのカーソルは、保存したカーソルと同じでなければ、右端の字を書き直して作るしかない。そのため、
//! 直前の字が右端の字と違えば直前の字を、左の字の末尾が ZWJ ならその ZWJ を、戻せない。右端が、全角の字が
//! 入りきらずに空いた余りなら、ふつうの空のセルになる。代替画面に、空のセルも同じ字も無いときも、直前の字を戻せない。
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
//!   両方付けて送る（[`crate::semantics::display::graphics`] はこの組み合わせを、ID がターミナルの決める範囲のときだけ
//!   受け入れる）。ID が 0 の画像は名指しできないので送らない。
//! - 配置は、その配置を持つ行を書いたあとに置く（折り返しでつながる行は、つながりを書き終えてから、
//!   カーソルを上に戻して置く）。行と一緒に scrollback へ押し出されるので、scrollback の中の配置も
//!   同じ行に戻る。カーソルは、そのあといつもどおり置き直す。
//! - 同じ画像の配置どうしの、置いた順番（`Q` を書かずに親を指すと、いちばん古い配置が選ばれる）も保つ。書き出す順と
//!   違うときは、先に古い順に仮の配置として置いてから、本物で置き換える。番号の無い配置には、使われていない番号を付ける。
//!   主画面と代替画面に同じ画像の同じ番号の配置があるときは、代替画面のほうの順番は戻せない。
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
//! この親は、書く順番（初期化・画像のデータ・主画面・代替画面・色・モード・カーソル）を持つ。
//!
//! - [`buffer`] は、1 枚の画面（scrollback・見えている行・タブ位置・スクロール範囲・保存したカーソル・カーソル）の書き方。
//! - [`images`] は、書き出す画像の選び方（容量の上限）と、画像のデータ・配置の書き方。
//! - [`lines`] は、行の並びと、折り返しのつながりの書き方。
//! - [`cells`] は、行のセル（ふつうの字・複数のセルにまたがる字・背景色だけのセル）の書き方。
//! - [`repeat`] は、REP で繰り返す直前の字の戻し方。
//! - [`attrs`] は、字の属性（SGR）の差分と、テーマから変わった色の書き方。

mod attrs;
mod buffer;
mod cells;
mod images;
mod lines;
mod repeat;

use std::collections::HashSet;

use super::Terminal;
use crate::semantics::device;
use crate::semantics::display::editing::cursor::{self, Appearance, RestoreMotion};
use crate::semantics::display::prompt::{self, PromptMark};
use crate::semantics::modes::{self, AnsiMode, Mode, PrivateMode};
use crate::terminal::last_char::LastChar;
use crate::terminal::screen::{Attrs, PerScreen, PlacementName, Screen};
use terminal_specs::spec::kitty::keyboard::PushFlags;
use terminal_specs::spec::xterm::{MouseEncoding, MouseProtocol};
use terminal_specs::WriteSequence;
use unicode_width::UnicodeWidthChar;

pub(super) use images::MAX_IMAGE_BASE64_LEN;

impl Terminal {
    /// [`Terminal::serialize`] の、画像のデータの上限（base64 にしたあとの字数）を決められるもの。
    pub(super) fn serialize_with_image_base64_limit(
        &self,
        max_scrollback: usize,
        image_base64_limit: usize,
    ) -> Vec<u8> {
        let st = &self.state.terminal;
        let screen = &st.screen;
        let PerScreen { main: primary, alt } = screen.buffers();
        let alt_active = screen.is_alt_screen();
        let chosen = images::select(screen, &st.images, max_scrollback, image_base64_limit);
        let mut out = Out {
            plan: images::plan(screen, &st.images, max_scrollback, &chosen),
            images: chosen,
            ..Out::default()
        };

        // 書かれる側を初期状態に戻す。
        device::write_reset(&mut out.buf);
        if st.shell_input.marks_output() {
            // 出力の始まりを出すシェルだと覚えさせる（A のプロンプトの印を、幅が変わったときの組み直しに使うため）
            prompt::write_prompt_mark(&mut out.buf, PromptMark::CommandExecuted);
        }

        // 画像のデータ（持っている順。書かれる側で、古いものから捨てる順が同じになる）と、仮の配置。
        // 画面の配置は、行を書くときに置く。
        for image in st.images.iter() {
            if out.images.contains(&image.id) {
                out.transmit(image);
            }
        }
        out.reserve_order();
        for v in st.images.virtuals() {
            if out.images.contains(&v.image_id) {
                out.place_virtual(v);
            }
        }

        if !alt_active && !st.keyboard_flags.alt.entries().is_empty() {
            // 代替画面のフラグは、主画面へ戻っても残る。
            out.mode(PrivateMode::AlternateScreenClear, true);
            out.keyboard_stack(st.keyboard_flags.alt.entries());
            out.mode(PrivateMode::AlternateScreenClear, false);
        }

        // 主画面。
        out.buffer(primary, max_scrollback, true);
        out.place_relatives(primary);
        out.keyboard_stack(st.keyboard_flags.main.entries());
        if alt_active {
            // 1047 は保存のカーソルを動かさず、主画面のカーソルを代替画面へ引き継ぐだけ。
            out.mode(PrivateMode::AlternateScreenClear, true);
            out.buffer(alt, 0, false);
            out.place_relatives(alt);
            out.keyboard_stack(st.keyboard_flags.alt.entries());
        }
        out.drop_unplaced();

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

        out.active_cursor(screen, m.origin, st.last_char);
        out.input_state(st.shell_input.is_taking_input());

        if screen.insert_mode {
            modes::write_mode(&mut out.buf, Mode::Ansi(AnsiMode::Insert), true);
        }
        if m.linefeed_newline {
            modes::write_mode(&mut out.buf, Mode::Ansi(AnsiMode::LinefeedNewline), true);
        }
        let appearance = Appearance {
            shape: screen.cursor_shape,
            blinking: screen.cursor_blinking,
        };
        cursor::write_cursor_style(&mut out.buf, appearance);
        out.set_pen(screen.pen);
        out.buf
    }
}

/// 出力と、いま書き手に効いている属性。命令のバイト列は各機能の書き出し関数（`write_*`）が書く。
#[derive(Default)]
struct Out {
    buf: Vec<u8>,
    pen: Attrs,
    /// 書き手が、シェルの入力を受けている間（OSC 133 の `B` のあと）にいるか。
    shell_input: bool,
    /// 書き手が最後に書いた字（REP が繰り返す字）。
    last_char: LastChar,
    /// 書き出す画像の ID。この画像の配置だけを置く。
    images: HashSet<u32>,
    /// 配置の順番と番号の決め事。
    plan: images::Plan,
    /// 置いた配置。
    placed: HashSet<PlacementName>,
}

/// 行を書く先。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    /// 見えている画面。つながっていない行の頭へは、位置を指して行く。
    Screen,
    /// 画面の外（scrollback）。改行でつないで画面の外へ送りながら書くので、`rows` 行の画面から出た行へは戻れない。
    Scrollback { rows: usize },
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

    /// カーソルの位置に、プロンプトの始まりの印を付けさせる。書かれる側は、入力を受けている間になる。
    fn prompt_start(&mut self) {
        self.shell_input = true;
        prompt::write_prompt_mark(&mut self.buf, PromptMark::PromptStart);
    }

    /// 動いている画面のカーソルを置き、原点モードを立てる。REP で繰り返す字も `last_char` と同じにする（折り返し待ちの
    /// カーソルは字を書いて置くので、一緒に決める）。
    fn active_cursor(&mut self, screen: &Screen, origin: bool, last_char: LastChar) {
        let on_alt = screen.is_alt_screen();
        let PerScreen { main, alt } = screen.buffers();
        let active = if on_alt { alt } else { main };
        let last_char = last_char.repeatable().filter(|c| c.width().is_some());
        if !active.cursor.pending_wrap || buffer::can_recall(active) && !origin {
            self.restore_last_char(on_alt.then_some(alt), last_char);
        }
        // 折り返し待ちにするとき、右端が空なら、REP で繰り返す字を書いて消す
        let filler = last_char.filter(|c| c.width() == Some(1)).unwrap_or(' ');
        // 原点モードは、立てるとカーソルが左上へ行く。立ててから、動いている画面のカーソルを置く。
        if origin {
            self.mode(PrivateMode::Origin, true);
        }
        let y = active.cursor.y;
        let region = active.scroll_top..=active.scroll_bottom;
        self.place_cursor(active, active.cursor, filler, origin, |out, x| {
            if !origin {
                out.cup(x, y);
            } else if region.contains(&y) || on_alt {
                out.cup(x, y.saturating_sub(active.scroll_top));
            } else {
                // 範囲の外へは動けないが、画面を切り替えると、カーソルの位置は引き継がれる
                out.on_alt_screen(|out| out.cup(x, y));
            }
        });
        self.forget_other_than(last_char);
    }

    fn mode(&mut self, mode: PrivateMode, on: bool) {
        modes::write_mode(&mut self.buf, Mode::Private(mode), on);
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

    /// 書き終えた、`up` 行上の行へ行って `f` をし、戻る。画面の上端より上の行には届かないので、何もしない。
    fn on_row_above(&mut self, up: usize, target: Target, f: impl FnOnce(&mut Out)) {
        if matches!(target, Target::Scrollback { rows } if up >= rows) {
            return;
        }
        if up > 0 {
            cursor::write_motion(&mut self.buf, RestoreMotion::Up(num(up)));
        }
        f(self);
        if up > 0 {
            cursor::write_motion(&mut self.buf, RestoreMotion::Down(num(up)));
        }
    }

    /// 主画面から代替画面へ移って `f` をし、戻る。代替画面の中身は消える。
    fn on_alt_screen(&mut self, f: impl FnOnce(&mut Out)) {
        self.mode(PrivateMode::AlternateScreenClear, true);
        f(self);
        self.mode(PrivateMode::AlternateScreenClear, false);
    }

    fn keyboard_stack(&mut self, entries: &[u32]) {
        for &f in entries {
            PushFlags(f).write(&mut self.buf);
        }
    }
}

#[cfg(test)]
mod tests {
    //! 画面の書き出し（[`Terminal::serialize`]）のテスト。
    //!
    //! 書き出したバイト列を新しい端末に書き戻し、画面・履歴・カーソル・モード・色・画像が元と同じになることを
    //! 確かめる。ここには書き出し全体（書く順番・代替画面・モード・シェルの印）の検査と、決まった場面の
    //! 書き出すバイト列のハッシュの固定（`serialized_bytes_are_unchanged`）を置く。属性・行・1 枚の画面・
    //! 画像の検査は、それぞれの実装（`attrs`・`lines`・`buffer`・`images`）の中のテストにあり、
    //! ここの書き戻しの道具（`replay` など）を使う。
    //! 公開 API だけで書き戻しを確かめる結合テストは `tests/public_api_compat.rs` にある。

    use crate::driver::*;
    use crate::terminal::screen::Buffer;
    use terminal_specs::spec::xterm::{MouseEncoding, MouseProtocol};

    pub(super) const ROWS: usize = 6;

    pub(super) const COLS: usize = 20;

    pub(super) fn term() -> Terminal {
        Terminal::new(ROWS, COLS)
    }

    pub(super) fn w(t: &mut Terminal, s: &str) {
        t.write(s.as_bytes());
        t.take_output();
    }

    pub(super) fn same_buffer(a: &Buffer, b: &Buffer, what: &str) {
        assert_eq!(a.lines.len(), b.lines.len(), "{what}: line count");
        for (i, (x, y)) in a.lines.iter().zip(b.lines.iter()).enumerate() {
            assert_eq!(x.cells(), y.cells(), "{what}: cells of line {i}");
            assert_eq!(
                x.is_wrapped(),
                y.is_wrapped(),
                "{what}: wrapped of line {i}"
            );
            assert_eq!(
                x.ends_with_leftover(),
                y.ends_with_leftover(),
                "{what}: leftover of line {i}"
            );
            assert_eq!(x.is_input(), y.is_input(), "{what}: input of line {i}");
            assert_eq!(x.prompt, y.prompt, "{what}: prompt start of line {i}");
        }
        assert_eq!(a.cursor, b.cursor, "{what}: cursor");
        assert_eq!(a.saved, b.saved, "{what}: saved cursor");
        assert_eq!(
            (a.scroll_top, a.scroll_bottom),
            (b.scroll_top, b.scroll_bottom),
            "{what}: scroll region"
        );
        assert_eq!(a.tabs, b.tabs, "{what}: tabs");
    }

    /// `a` を書き出して新しい端末に書き、同じ状態になったかを確かめる。書いた端末を返す。
    pub(super) fn replay(a: &Terminal, max: usize) -> Terminal {
        let bytes = a.serialize(max);
        let mut b = Terminal::new(a.screen().rows(), a.screen().cols());
        b.write(&bytes);
        assert!(
            b.take_output().is_empty(),
            "serialized bytes must not ask anything"
        );
        assert!(
            b.take_events().is_empty(),
            "serialized bytes must not raise events"
        );
        let (sa, sb) = (a.screen(), b.screen());
        let (ba, bb) = (sa.buffers(), sb.buffers());
        same_buffer(&ba.main, &bb.main, "primary");
        if sa.is_alt_screen() {
            same_buffer(&ba.alt, &bb.alt, "alt");
        }
        assert_eq!(sa.is_alt_screen(), sb.is_alt_screen());
        assert_eq!(sa.cursor(), sb.cursor());
        assert_eq!(sa.pen, sb.pen);
        assert_eq!(sa.wraparound, sb.wraparound);
        assert_eq!(sa.insert_mode, sb.insert_mode);
        assert_eq!(a.modes(), b.modes());
        assert_eq!(
            a.state.terminal.keyboard_flags,
            b.state.terminal.keyboard_flags
        );
        assert_eq!(
            a.state.terminal.colours.colors(),
            b.state.terminal.colours.colors()
        );
        // 書き出し直しても同じ。
        assert_eq!(bytes, b.serialize(max));
        b
    }

    // ---- 画像 ----

    /// 生の RGB の画像（`w` x `h`、画素はすべて `seed`）を送る。`keys` は送る命令のキー（`a=` など）。
    pub(super) fn rgb(t: &mut Terminal, keys: &str, w_: u32, h: u32, seed: u8) {
        let data = vec![seed; (w_ * h * 3) as usize];
        let b64 = crate::support::base64::encode(&data);
        w(
            t,
            &format!("\x1b_G{keys},f=24,s={w_},v={h},q=2;{b64}\x1b\\"),
        );
    }

    #[test]
    fn alternate_screen() {
        let mut t = term();
        for i in 0..15 {
            w(&mut t, &format!("primary {i}\r\n"));
        }
        w(&mut t, "\x1b[3;5H\x1b[1mprompt\x1b[0m");
        // 1049 は主画面のカーソルを保存して、代替画面へ。
        w(&mut t, "\x1b[?1049h\x1b[2J\x1b[H");
        w(
            &mut t,
            "\x1b[44malt top\x1b[0m\x1b[4;3H\x1b[4:3munder\x1b[0m\x1b[?25l",
        );
        w(&mut t, "\x1b[2;4r\x1b[6;10H");
        let b = replay(&t, 5000);
        assert!(b.screen().is_alt_screen());
        // 主画面へ戻ると、保存したカーソルと主画面の中身が元と同じ。
        let mut a = t;
        let mut b = b;
        w(&mut a, "\x1b[?1049l");
        w(&mut b, "\x1b[?1049l");
        same_buffer(
            &a.screen().buffers().main,
            &b.screen().buffers().main,
            "primary after leaving",
        );
        assert_eq!(a.screen().cursor(), b.screen().cursor());
    }

    #[test]
    fn cursor_shape_and_visibility() {
        for style in 1..=6 {
            let mut t = term();
            w(&mut t, &format!("hi\x1b[{style} q"));
            replay(&t, 5000);
        }
        let mut t = term();
        w(&mut t, "hi\x1b[?25l\x1b[?7l\x1b[4h\x1b[20h");
        let b = replay(&t, 5000);
        assert!(!b.screen().cursor_visible);
    }

    #[test]
    fn kitty_keyboard_flags_with_pushed_levels() {
        let mut t = term();
        w(&mut t, "\x1b[>1u\x1b[>5u\x1b[>0u\x1b[>9u");
        w(&mut t, "\x1b[?1049h\x1b[>3u\x1b[>16u");
        let b = replay(&t, 5000);
        assert_eq!(b.keyboard_flags(), 16);
        assert_eq!(b.state.terminal.keyboard_flags.main.entries(), [1, 5, 0, 9]);
        assert_eq!(b.state.terminal.keyboard_flags.alt.entries(), [3, 16]);
        // 降ろすと、積んだ段が出てくる。
        let mut b = b;
        w(&mut b, "\x1b[<1u");
        assert_eq!(b.keyboard_flags(), 3);
        w(&mut b, "\x1b[?1049l");
        assert_eq!(b.keyboard_flags(), 9);
        w(&mut b, "\x1b[<1u");
        assert_eq!(b.keyboard_flags(), 0);
        // 主画面に戻ったあとも、代替画面のフラグは残っている。
        w(&mut t, "\x1b[?1049l");
        let mut b = replay(&t, 5000);
        w(&mut b, "\x1b[?1049h");
        assert_eq!(b.keyboard_flags(), 16);
    }

    #[test]
    fn mouse_and_other_dec_modes() {
        let cases = [
            "\x1b[?9h",
            "\x1b[?1000h\x1b[?1005h",
            "\x1b[?1002h\x1b[?1006h",
            "\x1b[?1003h\x1b[?1015h",
            "\x1b[?1000h\x1b[?1016h",
            "\x1b[?2004h\x1b[?1004h\x1b[?1h\x1b[?45h\x1b[?66h\x1b[?5522h",
            "\x1b[?2026h",
        ];
        for c in cases {
            let mut t = term();
            w(&mut t, c);
            let b = replay(&t, 5000);
            assert_eq!(b.modes(), t.modes(), "{c:?}");
        }
        let mut t = term();
        w(&mut t, "\x1b[?1002h\x1b[?1006h\x1b[?2004h");
        let b = replay(&t, 5000);
        assert_eq!(b.modes().mouse_protocol, MouseProtocol::Drag);
        assert_eq!(b.modes().mouse_encoding, MouseEncoding::Sgr);
        assert!(b.modes().bracketed_paste);
    }

    #[test]
    fn no_queries_in_the_bytes() {
        let mut t = term();
        // 昔の問い合わせが入った出力を書いたあとの状態。
        t.write(
            b"\x1b[?2026$p\x1b[?2027$p\x1b[?u\x1b[c\x1b[>c\x1b[6n\x1b]11;?\x07\x1b[#R\x1b[?7501$p",
        );
        assert!(!t.take_output().is_empty());
        w(&mut t, "prompt$ ");
        let bytes = t.serialize(5000);
        let mut b = term();
        b.write(&bytes);
        assert!(b.take_output().is_empty());
        // 書き出した結果は、問い合わせを含む末尾の文字列を持たない。
        let s = String::from_utf8_lossy(&bytes);
        assert!(!s.contains("$p"));
        assert!(!s.contains("?u"));
        assert!(!s.contains("6n"));
    }

    #[test]
    fn replayed_terminal_keeps_working() {
        let mut t = term();
        for i in 0..10 {
            w(&mut t, &format!("l{i}\r\n"));
        }
        let mut b = replay(&t, 5000);
        let mut a = t;
        w(&mut a, "more\r\ntext");
        w(&mut b, "more\r\ntext");
        same_buffer(
            &a.screen().buffers().main,
            &b.screen().buffers().main,
            "after more writes",
        );
    }

    /// 書き戻したあとの REP も、元と同じ字を繰り返す。元が何も繰り返さなければ、書き戻したあとも繰り返さない。
    #[test]
    fn rep_repeats_the_same_character_after_a_write_back() {
        let full = "x".repeat(ROWS * COLS - 1);
        for output in [
            "ab\x1b[1;1Hc".to_string(),
            "ab\x1b[1;1Hc\x1b[K\x1b[44m\x1b[2J".into(),
            "ab\u{3042}\r\x1b[2K".into(),
            "a\x1b[1;1He\u{301}\x1b[2;1H".into(),
            "a\x1b]66;w=2;x\x07".into(),
            // 空いた所が無い画面
            format!("{full}\x1b[2;1Hy\x1b[1;1H\x1b#8"),
            // 折り返し待ちのまま消した右端
            format!("{}\x1b[K", "a".repeat(COLS)),
            // 折り返し待ちのカーソルに戻ったあと
            format!("{}\x1b7\r\nb\x1b8", "a".repeat(COLS)),
        ] {
            for alt in ["", "\x1b[?1049h"] {
                // 埋まった代替画面には、別の字を書いて直前の字にできる所が無い
                if !alt.is_empty() && output.ends_with("#8") {
                    continue;
                }
                let mut t = term();
                w(&mut t, &format!("{alt}{output}"));
                let mut b = replay(&t, 100);
                for t in [&mut t, &mut b] {
                    w(t, "\x1b[3b");
                }
                replay(&t, 100);
                same_buffer(
                    t.screen().buffers().get(!alt.is_empty()),
                    b.screen().buffers().get(!alt.is_empty()),
                    &format!("{alt:?} {output:?}"),
                );
            }
        }
    }

    #[test]
    fn shell_input_lines_survive_a_write_back() {
        let mut t = term();
        w(
            &mut t,
            "\x1b]133;A\x07$ \x1b]133;B\x07echo https://a.b/\r\n\x1b]133;C\x07https://a.b/\r\n\x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07ls",
        );
        assert!(t.screen().row(0).is_input());
        assert!(!t.screen().row(1).is_input());
        assert!(t.screen().row(2).is_input());
        let b = replay(&t, 100);
        assert!(b.screen().row(0).is_input());
        assert!(!b.screen().row(1).is_input());
        assert!(b.screen().row(2).is_input());
        // 書き戻したあとも、シェルの入力は続く
        let mut b = b;
        w(&mut b, "x\r\n");
        assert!(b.screen().row(2).is_input());
    }

    /// 書き戻したあとに幅を変えても、元の端末と同じく、プロンプトから下は組み直さない。
    #[test]
    fn the_prompt_start_survives_a_write_back() {
        let mut t = term();
        w(&mut t, "\x1b]133;C\x07out\r\n\x1b]133;D\x07");
        w(
            &mut t,
            "\x1b]133;A\x07~/dir\r\n$ \x1b]133;B\x07a long command that wraps",
        );
        let mut b = replay(&t, 100);
        t.resize(ROWS, COLS / 2);
        b.resize(ROWS, COLS / 2);
        same_buffer(
            &t.screen().buffers().main,
            &b.screen().buffers().main,
            "after resize",
        );
    }

    /// 改行の無い出力のあとの、行の途中や折り返した続きの行から始まるプロンプトも、始まりの列が戻る。
    #[test]
    fn a_prompt_start_after_output_without_a_newline_survives_a_write_back() {
        for len in [3, COLS - 1, COLS, COLS + 1, COLS * 2] {
            for prompt in ["\x1b]133;A\x07$ \x1b]133;B\x07", "\r\x1b]133;A\x07$ "] {
                let mut t = term();
                w(&mut t, "\x1b]133;C\x07");
                w(&mut t, &"o".repeat(len));
                w(&mut t, prompt);
                replay(&t, 100);
            }
        }
    }

    #[test]
    fn a_terminal_without_shell_marks_serializes_without_them() {
        let mut t = term();
        w(&mut t, "plain\r\ntext");
        assert!(!String::from_utf8_lossy(&t.serialize(10)).contains("133"));
    }

    #[test]
    fn shell_output_lines_stay_output_after_a_write_back() {
        let mut t = term();
        w(
            &mut t,
            "\x1b]133;A\x07$ \x1b]133;B\x07echo hi\r\n\x1b]133;C\x07hi\r\n",
        );
        let mut b = replay(&t, 100);
        assert!(b.screen().row(0).is_input());
        assert!(!b.screen().row(1).is_input());
        // 出力の途中で書き戻しても、続けて書いた行は出力の行のまま
        w(&mut b, "more\r\n");
        assert!(!b.screen().row(2).is_input());
    }

    // ---- 書き出しのバイト列を固定する ----

    /// 書き出しのバイト列の FNV-1a（Rust の版によらず同じ値）。
    fn fnv(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    /// 通常画面: 属性・色・全角・合成した字・タブ位置・スクロール範囲・保存したカーソル・折り返し待ち・
    /// OSC 66・変えた色・カーソルの形・モード・シェルの入力の印。
    fn fixed_primary() -> Terminal {
        let mut t = term();
        w(&mut t, "\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07");
        w(
            &mut t,
            "\x1b[1;4:3;38;2;1;2;3;48;5;100;58;5;9mstyled\x1b[0m \x1b[7;9;2;5;8;3mx\x1b[4:2;58;2;9;8;7my\x1b[m",
        );
        w(
            &mut t,
            "\r\n\u{3042}\u{3044}e\u{301} \u{1F468}\u{200D}\u{1F469}",
        );
        w(&mut t, "\x1b]133;D;0\x07");
        w(
            &mut t,
            "\r\n\x1b[41mab\x1b[0m\x1b[5Gcd\x1b[10G\x1b[42m\x1b[3X\x1b[0m",
        );
        w(
            &mut t,
            "\x1b[4;3H\x1b]66;s=2;ab\x07 \x1b]66;n=1:d=3:v=1:h=2;x\x07",
        );
        w(&mut t, "\x1b[3g\x1b[4G\x1bH\x1b[11G\x1bH");
        w(&mut t, "\x1b[2;3H\x1b[1;31m\x1b7\x1b[m");
        w(
            &mut t,
            "\x1b]4;1;rgb:12/34/56\x07\x1b]4;200;#abcdef\x07\x1b]10;#102030\x07\x1b]11;#405060\x07\x1b]12;#708090\x07",
        );
        w(
            &mut t,
            "\x1b[?1h\x1b[?45h\x1b=\x1b[?1004h\x1b[?2004h\x1b[?2026h\x1b[?5522h\x1b[?1002h\x1b[?1006h\x1b[?7l\x1b[?25l\x1b[4h\x1b[20h\x1b[5 q",
        );
        w(&mut t, "\x1b[2;5r\x1b[?6h\x1b[3;1H");
        w(&mut t, "\x1b[3;4m");
        t
    }

    /// 折り返し待ちのカーソル（右端の字と、空のセル）。
    fn fixed_pending_wrap() -> [Terminal; 2] {
        let mut a = term();
        w(&mut a, &"z".repeat(COLS));
        w(&mut a, &"w".repeat(COLS - 2));
        w(&mut a, "\u{3042}");
        let mut b = term();
        w(&mut b, &"q".repeat(COLS));
        w(&mut b, "\x1b[1X");
        [a, b]
    }

    /// 代替画面: 主画面と代替画面の中身、キーボードのフラグの積み重ね、マウスの別の書き方。
    fn fixed_alternate() -> Terminal {
        let mut t = term();
        w(&mut t, "main\r\nscreen\x1b[>1u\x1b[>5u\x1b[2;3H\x1b7");
        w(&mut t, "\x1b[?1049h\x1b[>3u\x1b[3;3Halt \x1b[44mbg\x1b[m");
        w(&mut t, "\x1b[3;4r\x1b[?9h\x1b[?1015h\x1b[1 q");
        t
    }

    /// 履歴: 折り返した行・全角の折り返し・背景だけのセル・背景つきの空行・高い字。
    fn fixed_scrollback() -> Terminal {
        let mut t = term();
        for i in 0..30 {
            w(&mut t, &format!("\x1b[3{}mline {i}\x1b[0m\r\n", i % 8));
            if i % 7 == 0 {
                w(&mut t, &"a".repeat(COLS * 2 + 5));
                w(&mut t, "\r\n");
                w(&mut t, &format!("{}\u{3042}tail\r\n", "b".repeat(COLS - 1)));
                w(&mut t, "\x1b[45m\x1b[2K\x1b[m\r\n");
                w(&mut t, "\x1b]66;s=2;T\x07\r\n\r\n");
            }
        }
        w(&mut t, "\x1b[?1000h\x1b[?1005h\x1b[3 q");
        t
    }

    /// 画像: 分割して送る大きな画像・番号つきの画像・画面と履歴の配置・仮の配置・代替画面の配置。
    fn fixed_images() -> Terminal {
        let mut t = term();
        // base64 で 4096 字を超える画像（分けて送る）。
        rgb(&mut t, "a=t,i=7", 60, 60, 9);
        w(
            &mut t,
            "\x1b[1;6H\x1b_Ga=p,i=7,p=1,c=2,r=2,z=-1,x=3,y=4,w=10,h=12,X=2,Y=3,C=1,q=2\x1b\\",
        );
        w(&mut t, "\x1b[2;4H\x1b_Ga=p,i=7,p=2,C=1,q=2\x1b\\");
        rgb(&mut t, "a=t,I=3", 2, 2, 4);
        w(
            &mut t,
            "\x1b[3;5H\x1b_Ga=p,I=3,p=5,c=3,r=1,z=4,C=1,q=2\x1b\\",
        );
        rgb(&mut t, "a=t,i=42", 2, 1, 5);
        w(&mut t, "\x1b_Ga=p,i=42,U=1,c=2,r=1,q=2\x1b\\");
        for i in 0..8 {
            w(&mut t, &format!("ls {i}\r\n"));
        }
        w(&mut t, &"y".repeat(COLS * 2 + 3));
        w(&mut t, "\x1b[2A\x1b_Ga=p,i=7,p=9,C=1,q=2\x1b\\");
        w(&mut t, &"\r\n".repeat(8));
        rgb(&mut t, "a=t,i=8", 3, 3, 6);
        w(
            &mut t,
            "\x1b[?1049h\x1b[3;3H\x1b_Ga=p,i=8,c=4,r=2,C=1,q=2\x1b\\",
        );
        t
    }

    /// 書き出しのバイト列が変わっていないか。
    #[test]
    fn serialized_bytes_are_unchanged() {
        let [wrap_a, wrap_b] = fixed_pending_wrap();
        let images = fixed_images();
        let got = [
            fnv(&fixed_primary().serialize(5000)),
            fnv(&wrap_a.serialize(5000)),
            fnv(&wrap_b.serialize(5000)),
            fnv(&fixed_alternate().serialize(5000)),
            fnv(&fixed_scrollback().serialize(5000)),
            fnv(&fixed_scrollback().serialize(10)),
            fnv(&images.serialize(5000)),
            fnv(&images.serialize(2)),
            fnv(&images.serialize_with_image_base64_limit(5000, 16)),
        ];
        let expected: [u64; 9] = [
            0x744e_9c8f_eb5f_09b6,
            0xa8e4_2fac_3958_c4b1,
            0x0c7b_c450_ea2d_d50d,
            0xb20d_9409_f39a_18d0,
            0xaf36_65c9_8e99_e800,
            0xe1ab_6d2c_ea3f_c232,
            0x8129_b508_8056_1977,
            0xf382_c846_0740_3e1d,
            0x1310_aca0_92fc_0b01,
        ];
        assert_eq!(got, expected, "{got:#x?}");
    }

    /// [`serialized_bytes_are_unchanged`] の場面が、書き出しの道を一通り通っているか。
    #[test]
    fn fixed_scenes_cover_every_sequence() {
        let s = |b: Vec<u8>| String::from_utf8(b).unwrap();
        let primary = s(fixed_primary().serialize(5000));
        for part in [
            "\x1b]133;C\x07",
            "\x1b]133;B\x07",
            "\x1b]133;D\x07",
            "4:3",
            "4:2",
            ";38;2;1;2;3",
            ";48;5;100",
            ";58;5;9",
            ";7;",
            "\x1b]66;s=2:w=",
            ":n=1:d=3:v=1:h=2;x",
            "\x1b[3g",
            "\x1bH",
            "\x1b[2;5r",
            "\x1b7",
            "\x1b]4;1;rgb:12/34/56\x1b\\",
            "\x1b]10;",
            "\x1b]11;",
            "\x1b]12;",
            "\x1b[?1002h",
            "\x1b[?1006h",
            "\x1b[?7l",
            "\x1b[?25l",
            "\x1b[?6h",
            "\x1b[4h",
            "\x1b[20h",
            "\x1b[5 q",
            "X",
        ] {
            assert!(primary.contains(part), "primary: {part:?}");
        }
        let [a, b] = fixed_pending_wrap();
        assert!(s(b.serialize(5000)).contains(" \x1b[1X"));
        assert!(s(a.serialize(5000)).contains("\x1b[2;19H\u{3042}"));
        let alt = s(fixed_alternate().serialize(5000));
        for part in [
            "\x1b[?1047h",
            "\x1b[>1u\x1b[>5u",
            "\x1b[>3u",
            "\x1b[?9h",
            "\x1b[?1015h",
            "\x1b[1 q",
        ] {
            assert!(alt.contains(part), "alternate: {part:?}");
        }
        let back = s(fixed_scrollback().serialize(5000));
        for part in [
            "\r\n",
            "\x1b[?1000h",
            "\x1b[?1005h",
            "\x1b[3 q",
            "\x1b]66;s=2",
        ] {
            assert!(back.contains(part), "scrollback: {part:?}");
        }
        let images = s(fixed_images().serialize(5000));
        for part in [
            ",m=1;",
            "\x1b_Gm=1;",
            "\x1b_Gm=0;",
            "a=t,i=7,f=24,s=60,v=60,q=2",
            ",I=3,",
            "U=1",
            "c=2,r=2,z=-1",
            "x=3,y=4,w=10,h=12,X=2,Y=3",
            "\x1b[?1047h",
            "\x1b[2A\x1b[4G\x1b_Ga=p,i=7,p=9,",
            "\x1b_Ga=p,i=7,p=2,w=60,h=60,C=1,q=2",
        ] {
            assert!(images.contains(part), "images: {part:?}");
        }
    }
}
