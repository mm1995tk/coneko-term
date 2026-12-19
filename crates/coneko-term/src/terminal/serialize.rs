//! 画面の状態を、別の [`Terminal`] に書けば同じ画面になるバイト列として書き出す
//! （[`Terminal::serialize`]）。
//!
//! ここは、画面から何をどの順で書くか、書くか書かないか（テーマから変わった色だけ、など）、属性の差分、
//! 画像の選び方を決める。命令 1 つずつのバイト列は、コーデックの `coneko_term_codec::restore` で書く。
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

use std::collections::HashSet;

use super::{MouseEncoding, MouseProtocol, Terminal};
use crate::graphics::{Image, ImageFormat, Placement};
use crate::screen::cell::{AttrFlags, Attrs, Cell, Color, Content, SizedBlock, UnderlineStyle};
use crate::screen::{Align, Buffer, CursorShape, Line};
use coneko_term_codec::colour::{Dynamic, XtermTarget};
use coneko_term_codec::cursor::{Appearance, Shape};
use coneko_term_codec::graphics::Format;
use coneko_term_codec::mode::{AnsiMode, Mode, PrivateMode};
use coneko_term_codec::prompt::PromptMark;
use coneko_term_codec::rendition::{self, Attribute};
use coneko_term_codec::restore::{self, Motion};
use coneko_term_codec::text_sizing::{HorizontalAlignment, SizedText, VerticalAlignment};

/// 書き出す画像のデータの合計の上限（字）。base64 にしたあとの字数（書き出しに入る大きさ。元のデータの
/// 約 4/3 倍）で数える。
///
/// 32 MiB にするのは、kisui-terminal がこの書き出しをさらに base64 にして JSON で窓へ送るため。
/// つなぎ直すたびに窓へ流れる量を 50 MiB 前後に抑える。kisui-terminal がターミナルに出す画像は
/// 1 枚 16 MiB まで（base64 で約 21 MiB）なので、その 1 枚は必ず入る。
pub const MAX_IMAGE_BASE64_LEN: usize = 32 * 1024 * 1024;

impl Terminal {
    /// 画面の状態を、新しい `Terminal`（同じ大きさ）に書けば同じ画面になるバイト列にして返す。
    ///
    /// `max_scrollback` は、主画面の scrollback を新しいほうから何行まで書くか。
    /// 何を書き何を書かないかは、このモジュールの説明を見ること。
    /// 返すバイト列に問い合わせは入っていない。書いても `take_output` は空のまま。
    pub fn serialize(&self, max_scrollback: usize) -> Vec<u8> {
        self.serialize_with_image_base64_limit(max_scrollback, MAX_IMAGE_BASE64_LEN)
    }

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
            images: self.images_to_write(max_scrollback, image_base64_limit),
            ..Out::default()
        };

        // 書かれる側を初期状態に戻す。
        restore::write_reset(&mut out.buf);
        if st.shell_input.marks_output() {
            // 出力の始まりを出すシェルだと覚えさせる（A のプロンプトの印を、幅が変わったときの組み直しに使うため）
            restore::write_prompt_mark(&mut out.buf, PromptMark::CommandExecuted);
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
            restore::write_mode(&mut out.buf, Mode::Ansi(AnsiMode::Insert), true);
        }
        if m.linefeed_newline {
            restore::write_mode(&mut out.buf, Mode::Ansi(AnsiMode::LinefeedNewline), true);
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
        restore::write_cursor_style(&mut out.buf, appearance);
        out.set_pen(screen.pen);
        out.buf
    }
}

impl Terminal {
    /// 書き出す画像の ID。書き出す配置が使う画像を、代替画面と主画面の見えている画面の下から上へ、
    /// 仮の配置、主画面の scrollback の新しい行から古い行へ、の順に選び、データの合計（base64 にしたあとの
    /// 字数）が `base64_limit` を超える画像は飛ばす。
    fn images_to_write(&self, max_scrollback: usize, base64_limit: usize) -> HashSet<u32> {
        let st = &self.state;
        let (primary, alt) = st.screen.buffers();
        let ids = |lines: &[&Line]| -> Vec<u32> {
            lines
                .iter()
                .rev()
                .flat_map(|l| l.placements.iter().map(|p| p.image_id))
                .collect()
        };
        let total = primary.scrollback_len();
        let scrollback: Vec<&Line> = primary
            .all_lines()
            .skip(total - total.min(max_scrollback))
            .take(total.min(max_scrollback))
            .collect();
        let visible: Vec<&Line> = primary.all_lines().skip(total).collect();
        let mut wanted: Vec<u32> = Vec::new();
        if st.screen.is_alt_screen() {
            wanted.extend(ids(&alt.lines.iter().collect::<Vec<_>>()));
        }
        wanted.extend(ids(&visible));
        wanted.extend(st.graphics.virtuals().iter().map(|v| v.image_id));
        wanted.extend(ids(&scrollback));

        let mut chosen = HashSet::new();
        let mut base64_len = 0usize;
        for id in wanted {
            if id == 0 || chosen.contains(&id) {
                continue;
            }
            let Some(image) = st.graphics.get(id) else {
                continue;
            };
            // base64 にしたあとの字数。
            let n = image.data.len().div_ceil(3) * 4;
            if base64_len + n > base64_limit {
                continue;
            }
            base64_len += n;
            chosen.insert(id);
        }
        chosen
    }
}

/// 出力と、いま書き手に効いている属性。命令のバイト列はコーデックの [`restore`] で書く。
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
    /// 画像のデータを送る（`a=t`。返事はさせない）。
    fn transmit(&mut self, image: &Image) {
        let format = match image.format {
            ImageFormat::Rgb => Format::Rgb,
            ImageFormat::Rgba => Format::Rgba,
            ImageFormat::Png => Format::Png,
        };
        restore::write_image(
            &mut self.buf,
            &restore::Image {
                id: image.id,
                number: image.number,
                format,
                compressed: image.compressed,
                width: image.width,
                height: image.height,
                data: &image.data,
            },
        );
    }

    /// 配置を、いまのカーソルの位置に置く（`a=p`。カーソルは動かさず、返事はさせない）。
    /// `virtual_placement` なら、`U=1` の仮の配置にする。
    fn place(&mut self, p: &Placement, virtual_placement: bool) {
        // 画素のままの配置は、書かれる側のセルの大きさでセルの数を決め直す。
        let cells = (virtual_placement || !p.native_size).then_some((p.cols, p.rows));
        restore::write_placement(
            &mut self.buf,
            &restore::Placement {
                image_id: p.image_id,
                placement_id: p.placement_id,
                source: [p.src_x, p.src_y, p.src_w, p.src_h],
                offset: [p.offset_x, p.offset_y],
                cells,
                z: p.z,
                virtual_placement,
            },
        );
    }

    /// 行 `lines` に付いた配置を置く。`absolute` なら行 `j` は画面の `j` 行目。そうでなければ、
    /// カーソルは最後の行（`last`）にいて、行 `j` はその `last - j` 行上（`rows` 行より上は届かない）。
    fn line_placements(
        &mut self,
        lines: &[&Line],
        from: usize,
        last: usize,
        absolute: bool,
        rows: usize,
    ) {
        for (j, line) in lines.iter().enumerate().take(last + 1).skip(from) {
            let ps: Vec<&Placement> = line
                .placements
                .iter()
                .filter(|p| self.images.contains(&p.image_id))
                .collect();
            if ps.is_empty() {
                continue;
            }
            let up = last - j;
            if !absolute && up >= rows {
                continue;
            }
            if !absolute && up > 0 {
                restore::write_motion(&mut self.buf, Motion::Up(num(up)));
            }
            for p in ps {
                if absolute {
                    self.cup(p.col, j);
                } else {
                    self.cha(p.col);
                }
                self.place(p, false);
            }
            if !absolute && up > 0 {
                restore::write_motion(&mut self.buf, Motion::Down(num(up)));
            }
        }
    }

    /// 次に書く字が、シェルの入力の行になるかどうかを、書かれる側に伝える。
    fn input_state(&mut self, on: bool) {
        if self.shell_input != on {
            self.shell_input = on;
            let mark = if on {
                PromptMark::CommandStart
            } else {
                PromptMark::CommandFinished
            };
            restore::write_prompt_mark(&mut self.buf, mark);
        }
    }

    fn mode(&mut self, mode: PrivateMode, on: bool) {
        restore::write_mode(&mut self.buf, Mode::Private(mode), on);
    }

    fn cup(&mut self, x: usize, y: usize) {
        restore::write_motion(
            &mut self.buf,
            Motion::Position {
                row: num(y + 1),
                column: num(x + 1),
            },
        );
    }

    fn cha(&mut self, x: usize) {
        restore::write_motion(&mut self.buf, Motion::Column(num(x + 1)));
    }

    fn keyboard_stack(&mut self, entries: &[u32]) {
        for &f in entries {
            restore::write_keyboard_push(&mut self.buf, f);
        }
    }

    /// 属性を `a` にする。いまと同じなら何も書かない。既定に戻してから、既定でない属性を並べる。
    fn set_pen(&mut self, a: Attrs) {
        if a == self.pen {
            return;
        }
        self.pen = a;
        let f = a.flags;
        let flag = |flag: AttrFlags, attribute: Attribute| f.contains(flag).then_some(attribute);
        let underline = match a.underline.style {
            UnderlineStyle::None => None,
            UnderlineStyle::Single => Some(rendition::UnderlineStyle::Single),
            UnderlineStyle::Double => Some(rendition::UnderlineStyle::Double),
            UnderlineStyle::Curly => Some(rendition::UnderlineStyle::Curly),
            UnderlineStyle::Dotted => Some(rendition::UnderlineStyle::Dotted),
            UnderlineStyle::Dashed => Some(rendition::UnderlineStyle::Dashed),
        };
        let attributes = [
            Some(Attribute::Reset),
            flag(AttrFlags::BOLD, Attribute::Bold),
            flag(AttrFlags::DIM, Attribute::Faint),
            flag(AttrFlags::ITALIC, Attribute::Italic),
            flag(AttrFlags::BLINK, Attribute::SlowBlink),
            flag(AttrFlags::INVERSE, Attribute::Inverse),
            flag(AttrFlags::INVISIBLE, Attribute::Conceal),
            flag(AttrFlags::STRIKETHROUGH, Attribute::CrossedOut),
            underline.map(Attribute::Underline),
            colour(a.fg).map(Attribute::Foreground),
            colour(a.bg).map(Attribute::Background),
            colour(a.underline.color).map(Attribute::UnderlineColour),
        ];
        restore::write_rendition(&mut self.buf, attributes.into_iter().flatten());
    }

    /// 文字・背景・カーソルの色とパレットのうち、テーマから変わっているもの。
    fn colors(&mut self, cur: &super::Colors, theme: &super::Theme) {
        let base = super::Colors::from_theme(theme);
        for (d, a, b) in [
            (Dynamic::Foreground, cur.foreground, base.foreground),
            (Dynamic::Background, cur.background, base.background),
            (Dynamic::Cursor, cur.cursor, base.cursor),
        ] {
            if a != b {
                restore::write_colour(&mut self.buf, XtermTarget::Dynamic(d), a);
            }
        }
        for ((i, a), b) in (0..=u8::MAX).zip(&cur.palette).zip(&base.palette) {
            if a != b {
                restore::write_colour(&mut self.buf, XtermTarget::Palette(i), *a);
            }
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
                    restore::write_line_feed(&mut self.buf);
                }
            }
        }
        let lines: Vec<&Line> = (0..rows).map(|y| buf.line(y)).collect();
        self.rows(&lines, cols, rows, true);
        self.set_pen(Attrs::default());

        // タブ位置が初めのままでなければ、置き直す。
        let default_tabs: Vec<bool> = (0..cols).map(|x| x % 8 == 0 && x != 0).collect();
        if buf.tabs != default_tabs {
            restore::write_clear_all_tabs(&mut self.buf);
            for (x, _) in buf.tabs.iter().enumerate().filter(|(_, &t)| t) {
                self.cha(x);
                restore::write_tab_set(&mut self.buf);
            }
        }
        // スクロール範囲（決めるとカーソルが左上へ行く）。
        if (buf.scroll_top, buf.scroll_bottom) != (0, rows - 1) {
            restore::write_scroll_region(
                &mut self.buf,
                num(buf.scroll_top + 1),
                num(buf.scroll_bottom + 1),
            );
        }
        if let Some(s) = buf.saved {
            self.place_cursor(buf, s.x, s.y, s.pending_wrap, false);
            self.set_pen(s.attrs);
            restore::write_save_cursor(&mut self.buf);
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
            restore::write_erase_characters(&mut self.buf, 1);
        }
    }

    fn text(&mut self, cell: &Cell) {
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
    fn rows(&mut self, lines: &[&Line], cols: usize, rows: usize, absolute: bool) {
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
                    restore::write_line_break(&mut self.buf);
                }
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
                        restore::write_erase_characters(&mut self.buf, num(e - x + 1));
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
        restore::write_sized_text(&mut self.buf, &text);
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

/// セルの色を、SGR の色にする。既定の色は `None`（既定に戻した後なので書かない）。
fn colour(c: Color) -> Option<rendition::Colour> {
    match c {
        Color::Default => None,
        Color::Palette(n) => Some(rendition::Colour::Indexed(n)),
        Color::Rgb(r, g, b) => Some(rendition::Colour::Rgb(r, g, b)),
    }
}
