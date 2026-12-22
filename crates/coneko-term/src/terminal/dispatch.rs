//! 振り分け。命令の読み取り（`super::decode::Decoder`）が分けた命令を 1 つずつ受け取り、命令の
//! 種類ごとに、読み書きする状態の項目だけを借りて個別の操作を呼ぶ。命令はためず、その場で実行する。
//!
//! 腕は次の 3 種類にそろえる。
//!
//! 1. 字（`Print`）: シーケンス分の仕事量は足さない（字を書いた分は画面が数える）。
//! 2. 制御・ESC・CSI・DCS・APC の命令: [`work::DISPATCH`]（DCS・APC は中身の長さの分も）を足してから操作を呼ぶ。
//! 3. OSC の命令: `work::DISPATCH` と中身の長さの分を足し、呼ぶ側が番号を登録していれば
//!    [`super::Event::Osc`] にして終わり、登録していなければ操作を呼ぶ（[`State::osc_gate`]）。
//!
//! シーケンス 1 回分の仕事量は、ここでだけ足す。命令の中身に比例する仕事量（クリップボードの書き込みの
//! まとめ・画像の削除・追加のカーソルの数など）は、個別の操作の中で足す。予算を見るのは
//! [`super::Terminal`] の書き込みの繰り返しの 1 歩のあとだけなので、1 歩の中で足す順序は結果を変えない。
//!
//! 型の無いシーケンス（`Command::Raw`）は、仕事量を足すだけ。ただし型の無い OSC は、番号を
//! 命令の読み取り（`Raw::osc_ident`）で読み、登録した番号なら [`super::Event::Osc`] にする。端末は命令の
//! 中身のバイト列を読まない（読むのは長さだけ）。
//!
//! # 例 1: 通常の字 `A`
//!
//! [`super::Terminal::write`] → 書き込みの繰り返し（1 歩ごとに、持ち越しがあれば先に進める）→
//! 1 バイト読む（仕事量 1・返答の枠 1）→ `Decoder::advance_byte` → パーサーの `print` →
//! `Command::Print('A')` → [`Handler::command`] → `State::print` → [`print::print`]（文字集合 `charsets` を読んで
//! 置き換え、画面に書き、直前の字を覚える）→ シェルが入力を受けている間なら行に印を付ける。字を書いた仕事量は
//! 画面が持ち、書き込みの繰り返しが回収してから予算を見る。
//!
//! # 例 2: 行の消去 `CSI K`
//!
//! `ESC`・`[`・`K` の各バイトを読む（各 1）→ `K` でパーサーが CSI を終え、読み取りの
//! `erase::from_csi` が `Command::Erase`（行の消去・カーソルから行末）にする → [`Handler::command`] が
//! `work::DISPATCH` を足し、画面と仕事量だけを渡して [`erase::erase`] を呼ぶ → `erase_plan::in_line` が
//! 範囲と順序を決める → `erase_plan::apply` が画面を消す → 消したセルの分を画面が数え、書き込みの
//! 繰り返しが回収する。

use super::decode::{Command, Handler, Raw};
use super::desktop;
use super::pending::Pending;
use super::screen_ops::{cursor, erase, lines, multi_cursor, rect, tab};
use super::state::{self, forward_osc, push_program_status, sink, State};
use super::transfer;
use crate::protocols::color::{self, stack::Syntax};
use crate::protocols::keyboard;
use crate::protocols::modes::{self, Output as ModeOutput};
use crate::protocols::report;
use crate::protocols::shell::program_status::{self, Output as ProgramStatusOutput};
use crate::protocols::shell::prompt::{self, Command as Prompt};
use crate::protocols::text::text_sizing::{self, Parsed};
use crate::protocols::text::{print, sgr};
use crate::support::work;

/// OSC 133 の番号。
const PROMPT: u32 = Prompt::NUMBER;

/// 命令の読み取り（`Decoder`）が分けた命令を、1 つずつ実行する。型を割り当てた命令を足したときは、ここに腕を足し、
/// その命令を `Raw` の腕から外す。
impl Handler for State {
    // 呼ぶ所（パーサーの字・制御・各シーケンスの所）ごとに展開させ、`match` を消して各操作を直に呼ばせる。
    // `#[inline]` だけだと展開されず、通常の字の書き込みが数 % 遅くなった（4 MiB の ASCII で 3〜5 %）。
    #[inline(always)]
    fn command(&mut self, command: Command<'_>) {
        match command {
            // 1. 字
            Command::Print(c) => self.print(c),

            // 2. 制御・ESC・CSI・APC
            // 型を割り当てていない C0 の制御は、仕事量を数えるだけ。
            Command::Control(_) => self.charge(work::DISPATCH),
            Command::Charset(c) => {
                self.charge(work::DISPATCH);
                self.charsets.apply(c);
            }
            Command::Cursor(c) => {
                self.charge(work::DISPATCH);
                cursor::cursor(&mut self.screen, &mut self.charsets, &self.modes, c);
            }
            Command::Index(c) => {
                self.charge(work::DISPATCH);
                lines::index(&mut self.screen, &self.modes, c);
            }
            Command::Tab(c) => {
                self.charge(work::DISPATCH);
                tab::tab_stops(&mut self.screen, c);
            }
            Command::Edit(c) => {
                self.charge(work::DISPATCH);
                lines::edit(&mut self.screen, c);
            }
            Command::Scroll(c) => {
                self.charge(work::DISPATCH);
                lines::scroll(&mut self.screen, &self.modes, c);
            }
            Command::Erase(c) => {
                self.charge(work::DISPATCH);
                erase::erase(&mut self.screen, &mut self.work, c);
            }
            Command::Repeat(c) => {
                self.charge(work::DISPATCH);
                if let Some(r) = print::repeat(&self.last_char, c) {
                    self.pending = Some(Pending::Repeat {
                        ch: r.ch,
                        left: r.count,
                    });
                }
            }
            Command::Terminal(c) => {
                self.charge(work::DISPATCH);
                match c {
                    state::Command::Bell => lines::bell(&mut self.outbox),
                    // RIS は全部の項目を初期化するので、`State` 全体を渡す
                    state::Command::FullReset => self.full_reset(),
                    state::Command::AlignmentTest => lines::alignment_test(&mut self.screen),
                }
            }
            Command::Report(c) => {
                self.charge(work::DISPATCH);
                let reply = match report::apply(&self.screen, self.modes.origin, c) {
                    report::Output::Reply(reply) => reply,
                    report::Output::ModeAsked(query) => query.reply(self.mode_status(query)),
                };
                sink!(self).reply_with(|out| reply.write(out));
            }
            Command::Rendition(c) => {
                self.charge(work::DISPATCH);
                sgr::rendition(&mut self.screen, c);
            }
            Command::Rect(c) => {
                self.charge(work::DISPATCH);
                rect::RectArea {
                    screen: &mut self.screen,
                    rect_extent: &mut self.rect_extent,
                    modes: &self.modes,
                    work: &mut self.work,
                }
                .rect(c);
            }
            Command::Mode(c) => {
                self.charge(work::DISPATCH);
                self.switch_modes(c);
            }
            Command::MultiCursor(c) => {
                self.charge(work::DISPATCH);
                multi_cursor::multi_cursor(&mut self.screen, sink!(self), c);
            }
            Command::Keyboard(c) => {
                self.charge(work::DISPATCH);
                let stack = &mut self.keyboard_flags[usize::from(self.screen.is_alt_screen())];
                if let Some(reply) = keyboard::flags::apply(stack, c) {
                    sink!(self).reply_with(|out| reply.write(out));
                }
            }
            Command::Graphics(c) => {
                self.charge(work::DISPATCH + work::cells(c.body_len()));
                self.graphics_command(c);
            }
            // 色の積み上げは、1 つの命令が CSI の形と OSC の形を持つ。OSC の形（30001・30101）の中身は番号だけ
            // （`;` も先頭の `0` も無いときだけ、読み取り（`Decoder`）がこの命令にする）なので、中身の長さは番号の桁数。
            // 転送するのは `;` の後ろで、空。
            Command::ColourStack(c) => {
                let go = match c.syntax {
                    Syntax::Csi(_) => {
                        self.charge(work::DISPATCH);
                        true
                    }
                    Syntax::Osc { .. } => {
                        let number = c.function.osc_number().unwrap_or(0);
                        self.osc_gate(decimal_len(number), number, &[])
                    }
                };
                if go {
                    if let Some(reply) = color::stack::apply(&mut self.colours, c) {
                        sink!(self).reply_with(|out| reply.write(out));
                    }
                }
            }

            // 3. OSC
            // 133 は、呼ぶ側が拾うときも、シェルの入力の状態は見る（転送の前に印を記録する）。
            Command::Prompt(c) => {
                self.charge(work::DISPATCH + work::cells(c.data.len()));
                prompt::apply(&mut self.shell_input, &mut self.screen, c);
                if !forward_osc(&self.osc_handlers, &mut self.outbox, PROMPT, c.text()) {
                    let gone = prompt::drop_stale(&mut self.program_status, c);
                    push_program_status(&mut self.outbox, gone);
                }
            }
            Command::Colour(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    let mut sink = sink!(self);
                    // xterm の問い合わせは、返事 1 つずつ返答の残り枠を判定する
                    for reply in color::apply(&mut self.colours, c) {
                        sink.reply_with(|out| reply.write(out));
                    }
                }
            }
            Command::Clipboard(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    transfer::clipboard_osc(&mut self.clipboard, sink!(self), c);
                }
            }
            Command::Notification(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    desktop::notification_osc(&mut self.notifications, &mut self.outbox, c);
                }
            }
            Command::Title(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    desktop::title_osc(&mut self.outbox, c);
                }
            }
            Command::PointerShape(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    let alt = self.screen.is_alt_screen();
                    if let Some(reply) = self.pointer_shapes.apply(alt, c) {
                        sink!(self).reply_with(|out| reply.write(out));
                    }
                }
            }
            Command::TextSizing(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    match text_sizing::apply(&mut self.last_char, c) {
                        Some(Parsed::Plain(text)) => {
                            self.pending = Some(Pending::Plain { text, at: 0 })
                        }
                        Some(Parsed::Blocks(blocks)) => {
                            self.pending = Some(Pending::Blocks(blocks.into()))
                        }
                        None => {}
                    }
                }
            }
            Command::ProgramStatus(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    match program_status::apply(&mut self.program_status, c) {
                        Some(ProgramStatusOutput::Reply(reply)) => {
                            sink!(self).reply_with(|out| reply.write(out))
                        }
                        Some(ProgramStatusOutput::Changes(changes)) => {
                            push_program_status(&mut self.outbox, changes)
                        }
                        None => {}
                    }
                }
            }
            Command::DragAndDrop(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    transfer::dnd_osc(&mut self.dnd, sink!(self), c);
                }
            }
            Command::FileTransfer(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    transfer::file_transfer_osc(&mut self.file_transfer, &mut self.outbox, c);
                }
            }

            // 型の無いもの
            // 知らない ESC と CSI は、仕事量を数えるだけ。
            Command::Raw(Raw::Esc { .. } | Raw::Csi { .. }) => self.charge(work::DISPATCH),
            // 知らない OSC は、呼ぶ側が登録した番号へ転送するだけ（ほかは何もしない）。
            Command::Raw(raw @ Raw::Osc { data, .. }) => {
                self.charge(work::DISPATCH + work::cells(data.len()));
                if let Some((ident, text)) = raw.osc_ident() {
                    forward_osc(&self.osc_handlers, &mut self.outbox, ident, text);
                }
            }
            // DCS と、`G` 以外の APC は、仕事量を数えるだけ。
            Command::Raw(Raw::Dcs { data, .. } | Raw::Apc { data }) => {
                self.charge(work::DISPATCH + work::cells(data.len()))
            }
        }
    }
}

impl State {
    /// SM・RM・DECSET・DECRST・XTSAVE・XTRESTORE・DECKPAM・DECKPNM。モードの切り替えは、並べたモードの順に、
    /// モード（[`modes::Switch::step`]）が返したカーソルの操作と交互に進める（カーソルの保存は文字集合も保存する）。
    fn switch_modes(&mut self, command: modes::Command<'_>) {
        let mut switch = modes::apply(
            &mut self.modes,
            &mut self.saved_modes,
            &self.screen,
            command,
        );
        while let Some(out) = switch.step(&mut self.modes, &mut self.screen) {
            match out {
                ModeOutput::Home => cursor::home_cursor(&mut self.screen, &self.modes),
                ModeOutput::Save => cursor::save_cursor(&mut self.screen, &mut self.charsets),
                ModeOutput::Restore => {
                    cursor::restore_cursor(&mut self.screen, &mut self.charsets, &self.modes)
                }
            }
        }
    }

    /// DECRQM で問い合わせたモード（[`report::ModeQuery`]）の状態を、モードの表（[`modes::mode_status`]）で引く。
    /// 問い合わせ（report）はモードを使わないので、名前空間をここでモードの型に変える。
    fn mode_status(&self, query: report::ModeQuery) -> report::ModeStatus {
        let kind = match query.kind {
            report::ModeKind::Ansi => modes::Kind::Ansi,
            report::ModeKind::Private => modes::Kind::Private,
        };
        let mode = modes::Mode::from_number(kind, query.number);
        modes::mode_status(&self.screen, &self.modes, mode)
    }

    /// OSC の命令の入口。シーケンス 1 回分と中身の長さ `len` の分の仕事量を足し、呼ぶ側が番号 `number` を
    /// 登録していれば `text` を転送して偽を返す。偽なら、命令の操作は呼ばない。
    #[inline(always)]
    fn osc_gate(&mut self, len: usize, number: u32, text: &[u8]) -> bool {
        self.charge(work::DISPATCH + work::cells(len));
        !forward_osc(&self.osc_handlers, &mut self.outbox, number, text)
    }
}

/// 10 進で書いたときの桁数。
fn decimal_len(mut n: u32) -> usize {
    let mut len = 1;
    while n >= 10 {
        n /= 10;
        len += 1;
    }
    len
}
