//! 振り分け。PTY からの命令（命令の読み取り `super::decode::Decoder` が分けた `Command`）と、アプリからの入力の
//! 命令（[`Input`]、`input.rs`）を 1 つずつ受け取り、命令の種類ごとに、読み書きする状態の項目だけを借りて機能の
//! 実行（`apply` など）を呼ぶ。返った出力を出口に入れ、[`super::Event`] にし、ある機能の出力をほかの機能の呼び出しに
//! 変える（代替画面のホイールを矢印キーにするなど）。機能の決め事は機能が持ち、ここは当てて流すだけ。命令はためず、
//! その場で実行する。
//!
//! # PTY からの命令（[`Handler::command`]）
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
//! `editing::erase::from_csi` が `Command::Erase`（行の消去・カーソルから行末）にする → [`Handler::command`] が
//! `work::DISPATCH` を足し、画面とモードの値を渡して [`editing::apply`] を呼ぶ → 消去（`editing::erase`）が
//! 画面の型（`Erase::LineRight`）に読み替えて `Screen::erase` を呼ぶ → 画面が範囲と順序を決めて消す → 消したセルの
//! 分を画面が数え、書き込みの繰り返しが回収する。
//!
//! # アプリからの入力（`Terminal::input`）
//!
//! [`super::Terminal`] の公開のメソッドが作った [`Input`] を当てる。仕事量は足さない（書き込みの外なので、画面と
//! 画像の側が数えた分は次の書き込みで回収する）。PTY への出力は返答の残り枠を通さずに出口へ入れる
//! （[`super::outbox::Outbox::send`]）。公開のメソッドが返す値は [`Outcome`] で返す。字の書き込みの経路
//! （[`Handler::command`]）とは別の関数にしてあり、PTY からの命令はこちらを通らない。

use super::decode::{Command, Decoder, Handler, Raw};
use super::input::Input;
use super::outbox::{forward_osc, push_dnd_events, push_program_status, sink, Outbox, Sink};
use super::pending::Pending;
use super::state::{self, State};
use super::{Event, Terminal};
use crate::protocols::clipboard::{self, Clipboard};
use crate::protocols::color::{self, stack::Syntax};
use crate::protocols::dnd::{self, Dnd};
use crate::protocols::editing::{self, cursor};
use crate::protocols::file_transfer::{self, FileTransfer};
use crate::protocols::graphics::{self, protocol as graphics_protocol};
use crate::protocols::keyboard::{self, write_legacy, Key, KeyEncoding, KeyEvent, LegacyOptions};
use crate::protocols::modes::{self, Output as ModeOutput};
use crate::protocols::mouse::{self, AltScroll, ScrollDir, WheelAction};
use crate::protocols::multi_cursor;
use crate::protocols::notification::{self, Notifications};
use crate::protocols::paste;
use crate::protocols::report;
use crate::protocols::shell::program_status::{self, Output as ProgramStatusOutput};
use crate::protocols::shell::prompt::{self, Command as Prompt};
use crate::protocols::text::text_sizing::{self, Parsed};
use crate::protocols::text::{print, rect, sgr};
use crate::protocols::window::title;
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
                self.edit(editing::Command::Cursor(c));
            }
            Command::Index(c) => {
                self.charge(work::DISPATCH);
                self.edit(editing::Command::Index(c));
            }
            Command::Tab(c) => {
                self.charge(work::DISPATCH);
                self.edit(editing::Command::Tab(c));
            }
            Command::Edit(c) => {
                self.charge(work::DISPATCH);
                self.edit(editing::Command::Edit(c));
            }
            Command::Scroll(c) => {
                self.charge(work::DISPATCH);
                self.edit(editing::Command::Scroll(c));
            }
            Command::Erase(c) => {
                self.charge(work::DISPATCH);
                self.edit(editing::Command::Erase(c));
            }
            Command::AlignmentTest(c) => {
                self.charge(work::DISPATCH);
                self.edit(editing::Command::AlignmentTest(c));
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
                    state::Command::Bell => self.outbox.push_event(Event::Bell),
                    // RIS は全部の項目を初期化するので、`State` 全体を渡す
                    state::Command::FullReset => self.full_reset(),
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
                rect::apply(
                    &mut self.rect_extent,
                    &mut self.screen,
                    self.modes.origin,
                    c,
                );
            }
            Command::Mode(c) => {
                self.charge(work::DISPATCH);
                self.switch_modes(c);
            }
            Command::MultiCursor(c) => {
                self.charge(work::DISPATCH);
                if let Some(reply) = multi_cursor::apply(&mut self.screen, &mut self.work, c) {
                    sink!(self).reply_with(|out| reply.write(out));
                }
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
                    clipboard_osc(&mut self.clipboard, sink!(self), c);
                }
            }
            Command::Notification(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    notification_osc(&mut self.notifications, &mut self.outbox, c);
                }
            }
            Command::Title(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    title_osc(&mut self.outbox, c);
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
                    dnd_osc(&mut self.dnd, sink!(self), c);
                }
            }
            Command::FileTransfer(c) => {
                if self.osc_gate(c.data().len(), c.number(), c.text()) {
                    file_transfer_osc(&mut self.file_transfer, &mut self.outbox, c);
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
    /// 画面の編集の命令（[`editing::apply`]）。モードは値にして渡し、カーソルの保存と復元を伝えられたら、
    /// カーソルに付く文字集合も保存して戻す。
    ///
    /// 呼ぶ所ごとに展開させる。CR・LF・BS・HT と移動では出力が無いと決まるので、出力の `match` は消える。
    #[inline(always)]
    fn edit(&mut self, command: editing::Command<'_>) {
        let modes = editing::Modes {
            origin: self.modes.origin,
            reverse_wraparound: self.modes.reverse_wraparound,
            linefeed_newline: self.modes.linefeed_newline,
        };
        match editing::apply(&mut self.screen, modes, command) {
            None => {}
            Some(editing::Output::CursorSaved) => self.charsets.save(),
            Some(editing::Output::CursorRestored) => self.charsets.restore(),
        }
    }

    /// SM・RM・DECSET・DECRST・XTSAVE・XTRESTORE・DECKPAM・DECKPNM。モードの切り替えは、並べたモードの順に、
    /// モード（[`modes::Switch::step`]）が返したカーソルの操作と交互に進める。カーソルの保存と復元は、DECSC・DECRC と
    /// 同じに編集（[`editing`]）に当てる（文字集合も保存して戻す）。
    fn switch_modes(&mut self, command: modes::Command<'_>) {
        let mut switch = modes::apply(
            &mut self.modes,
            &mut self.saved_modes,
            &self.screen,
            command,
        );
        while let Some(out) = switch.step(&mut self.modes, &mut self.screen) {
            match out {
                ModeOutput::Home => cursor::home_cursor(&mut self.screen, self.modes.origin),
                ModeOutput::Save => self.edit(editing::Command::Cursor(cursor::Command::Save)),
                ModeOutput::Restore => {
                    self.edit(editing::Command::Cursor(cursor::Command::Restore))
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

    /// kitty graphics の命令（APC `G`）。画像の側に実行させ、仕事量を計器に足し、返事を出口に入れ、
    /// 残った行送りを持ち越す。
    fn graphics_command(&mut self, command: graphics_protocol::Command<'_>) {
        let graphics::Output { reply, feed, work } =
            self.graphics.execute(command, &mut self.screen);
        self.work.add(work);
        if !reply.is_empty() {
            sink!(self).reply_bytes(&reply);
        }
        if let Some(feed) = feed {
            debug_assert!(self.pending.is_none());
            self.pending = Some(Pending::Feed(feed));
        }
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

// ---- PTY からの命令の、機能ごとの出口 ----

/// OSC 52・5522。そろった書き込みと読み取りの頼みはイベントにし、ターミナル自身の返事は返答の残り枠を通す。
/// 分けて送られた 5522 の書き込みをまとめて戻した長さは、機能が仕事量に足す。
fn clipboard_osc(state: &mut Clipboard, mut sink: Sink<'_>, command: clipboard::Command<'_>) {
    match clipboard::apply(state, sink.work, command) {
        Some(clipboard::Output::Write(w)) => sink.push_event(Event::ClipboardWrite(w)),
        Some(clipboard::Output::Read {
            id,
            location,
            request,
        }) => sink.push_event(Event::ClipboardRead {
            id,
            location,
            request,
        }),
        Some(clipboard::Output::Reply(reply)) => sink.reply_with(|out| reply.write(out)),
        None => {}
    }
}

/// OSC 72。出たイベントをイベントの列へ入れ、PTY からの入力で出た返事（問い合わせの返事・断り）は、
/// 返答の残り枠を通す。
fn dnd_osc(state: &mut Dnd, mut sink: Sink<'_>, command: dnd::Command<'_>) {
    let dnd::Output { reply, events } = dnd::apply(state, command);
    push_dnd_events(sink.outbox, events);
    if let Some(reply) = reply {
        sink.reply_with(|out| reply.write(out));
    }
}

/// OSC 5113。クライアントの命令をイベントにする。PTY からの命令には返事を出さない（返事は
/// アプリからの入力 [`Input::FileTransfer`] から出る）。
fn file_transfer_osc(
    state: &mut FileTransfer,
    outbox: &mut Outbox,
    command: file_transfer::Command<'_>,
) {
    if let Some(ev) = state.apply(command) {
        outbox.push_event(Event::FileTransfer(Box::new(ev)));
    }
}

/// OSC 0・1・2。変わった名前を、アイコンの名前・窓の題名の順にイベントにする。
fn title_osc(outbox: &mut Outbox, command: title::Command<'_>) {
    let Some(changed) = title::apply(command) else {
        return;
    };
    if let Some(name) = changed.icon_name {
        outbox.push_event(Event::IconName(name));
    }
    if let Some(name) = changed.window_title {
        outbox.push_event(Event::Title(name));
    }
}

/// OSC 99。通知の組み立ての結果（そろった通知と、閉じる・問い合わせの頼み）をイベントにする。
fn notification_osc(
    notifications: &mut Notifications,
    outbox: &mut Outbox,
    command: notification::Command<'_>,
) {
    let ev = match notifications.apply(command) {
        Some(notification::Output::Notification(n)) => Event::Notification(n),
        Some(notification::Output::Close(id)) => Event::NotificationClose { id },
        Some(notification::Output::Query(id)) => Event::NotificationQuery { id },
        Some(notification::Output::Alive(id)) => Event::NotificationAlive { id },
        None => return,
    };
    outbox.push_event(ev);
}

// ---- アプリからの入力 ----

/// アプリからの入力を当てた結果のうち、公開のメソッドが返すもの。どの入力がどれを返すかは決まっていて、
/// 公開のメソッドは自分の入力が返すものを取り出す（[`Outcome::sent`] など）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// 返すものが無い。
    Nothing,
    /// 出口に何か入れたか（マウス・貼り付け・drag and drop）。
    Sent(bool),
    /// キー入力の書き方。
    Key(KeyEncoding),
    /// ホイールの扱い。
    Wheel(WheelAction),
    /// アニメーションが次のコマへ進んだか。
    Stepped(bool),
}

impl Outcome {
    /// 出口に何か入れたか。
    pub(super) fn sent(self) -> bool {
        matches!(self, Outcome::Sent(true))
    }

    /// キー入力の書き方。
    pub(super) fn key(self) -> KeyEncoding {
        match self {
            Outcome::Key(encoding) => encoding,
            _ => KeyEncoding::None,
        }
    }

    /// ホイールの扱い。
    pub(super) fn wheel(self) -> WheelAction {
        match self {
            Outcome::Wheel(action) => action,
            _ => WheelAction::None,
        }
    }

    /// アニメーションが進んだか。
    pub(super) fn stepped(self) -> bool {
        matches!(self, Outcome::Stepped(true))
    }
}

impl Terminal {
    /// アプリからの入力を 1 つ当てる。機能に渡し、返った出力を出口（返答の残り枠は通さない）とイベントに入れる。
    pub(super) fn input(&mut self, input: Input<'_>) -> Outcome {
        let state = &mut self.state;
        match input {
            Input::Key(event) => {
                let modes = state.key_modes();
                Outcome::Key(
                    state
                        .outbox
                        .send_with(|out| keyboard::encode(out, event, modes)),
                )
            }
            Input::Mouse(event) => {
                let m = &state.modes;
                let report = self
                    .mouse_reporter
                    .report(m.mouse_protocol, m.mouse_encoding, event);
                Outcome::Sent(send(&mut state.outbox, report, |r, out| r.write(out)))
            }
            Input::MouseLeave => {
                let m = &state.modes;
                let report = self
                    .mouse_reporter
                    .report_leave(m.mouse_protocol, m.mouse_encoding);
                Outcome::Sent(send(&mut state.outbox, report, |r, out| r.write(out)))
            }
            Input::Wheel { event, count } => {
                let m = &state.modes;
                let wheel = self.mouse_reporter.wheel(
                    m.mouse_protocol,
                    m.mouse_encoding,
                    state.screen.is_alt_screen(),
                    event,
                    count,
                );
                match wheel {
                    mouse::Wheel::Report(Some(report), count) => {
                        for _ in 0..count {
                            state.outbox.send_with(|out| report.write(out));
                        }
                    }
                    // 代替画面のホイールは、矢印キーとしてキー入力の形で書く
                    mouse::Wheel::AltScroll(scroll) => {
                        let application_cursor_keys = m.application_cursor_keys;
                        state.outbox.send_with(|out| {
                            write_alt_scroll(out, scroll, application_cursor_keys)
                        });
                    }
                    mouse::Wheel::Report(None, _) | mouse::Wheel::Ignored(_) => {}
                }
                Outcome::Wheel(wheel.action())
            }
            Input::Paste(text) => {
                let pasted = paste::apply(state.modes.bracketed_paste, text);
                Outcome::Sent(send(&mut state.outbox, pasted, |p, out| p.write(out)))
            }
            Input::Bytes(bytes) => {
                state.outbox.send(bytes);
                Outcome::Nothing
            }
            Input::Focus(focused) => {
                if focused {
                    state.drop_finished_program_status();
                }
                if state.modes.send_focus {
                    state
                        .outbox
                        .send(if focused { b"\x1b[I" } else { b"\x1b[O" });
                }
                Outcome::Nothing
            }
            Input::Resize { rows, cols } => {
                state.screen.resize(rows, cols);
                Outcome::Nothing
            }
            Input::Reset => {
                self.decoder = Decoder::new();
                state.full_reset();
                self.mouse_reporter = Default::default();
                Outcome::Nothing
            }
            Input::RegisterOsc(ident) => {
                if !state.osc_handlers.contains(&ident) {
                    state.osc_handlers.push(ident);
                }
                Outcome::Nothing
            }
            Input::UnregisterOsc(ident) => {
                state.osc_handlers.retain(|&i| i != ident);
                Outcome::Nothing
            }
            Input::Theme(theme) => {
                state.colours.set_theme(theme);
                Outcome::Nothing
            }
            Input::ProgramExited => {
                state.drop_running_program_status();
                Outcome::Nothing
            }
            Input::KeyPressed => {
                state.drop_finished_program_status();
                Outcome::Nothing
            }
            Input::ImageQuota(bytes) => {
                // 書き込みの外なので、画像の側の仕事量は、画面の分と同じく次の書き込みで数える
                let work = state.graphics.set_quota(bytes);
                state.work.carry(work);
                state.graphics.drop_removed(&mut state.screen);
                Outcome::Nothing
            }
            Input::CellSize { width, height } => {
                state.graphics.set_cell_size(width, height);
                Outcome::Nothing
            }
            Input::AnimationStep(id) => Outcome::Stepped(state.graphics.step_animation(id)),
            Input::Clipboard(answer) => {
                let reply = state.clipboard.answer(answer);
                send(&mut state.outbox, reply, |r, out| r.write(out));
                Outcome::Nothing
            }
            Input::Dnd(answer) => {
                let packet = state.dnd.answer(answer);
                Outcome::Sent(send(&mut state.outbox, packet, |p, out| p.write(out)))
            }
            Input::FileTransfer(reply) => {
                // quiet に従って省くかは、機能の状態が決める
                let reply = state.file_transfer.reply(reply);
                send(&mut state.outbox, reply, |r, out| r.write(out));
                Outcome::Nothing
            }
            Input::Notification(reply) => {
                state.outbox.send_with(|out| reply.write(out));
                Outcome::Nothing
            }
            // 既定の応答は、機能の答えの命令に変えて当てる
            Input::Decline(event) => {
                if let Some(reply) = event.unhandled_reply() {
                    self.input(reply.input());
                }
                Outcome::Nothing
            }
            Input::Unhandled(reply) => {
                self.input(reply.input());
                Outcome::Nothing
            }
        }
    }
}

/// 書き方を持つ値（あれば）を、返答の残り枠を通さずに出口へ入れる。入れたかを返す。
fn send<T>(outbox: &mut Outbox, value: Option<T>, write: impl FnOnce(&T, &mut Vec<u8>)) -> bool {
    let Some(value) = value else {
        return false;
    };
    outbox.send_with(|out| write(&value, out));
    true
}

/// 代替画面のホイール（[`AltScroll`]）を、上か下の矢印キーを数の分だけ続けて `out` の後ろに書く。
/// DECCKM（`application_cursor_keys`）に従い、従来の形式（`CSI A`・`SS3 A`）で書く。kitty keyboard protocol の
/// フラグは見ない（ホイールの出力は、フラグを積んでも変わらない）。キーを 1 つ書き、残りはその写しを並べる。
/// マウス（[`mouse`]）の出力を、キー入力（[`keyboard`]）の書き方で書く、機能をまたぐ変換。
fn write_alt_scroll(
    out: &mut Vec<u8>,
    AltScroll(dir, count): AltScroll,
    application_cursor_keys: bool,
) {
    let key = match dir {
        ScrollDir::Up => Key::Up,
        ScrollDir::Down => Key::Down,
    };
    let options = LegacyOptions {
        application_cursor_keys,
    };
    let start = out.len();
    write_legacy(out, &KeyEvent::press(key), options);
    let end = out.len();
    for _ in 1..count {
        out.extend_from_within(start..end);
    }
}

#[cfg(test)]
mod tests {
    //! kitty のキーボードのフラグの命令（積む・降ろす・置き換え・問い合わせ・画面ごとの持ち方・積める数の上限）を、
    //! 端末への書き込みから通すテスト。

    use crate::protocols::keyboard::flags::MAX_DEPTH as KEYBOARD_STACK_DEPTH;
    use crate::terminal::*;

    fn term() -> Terminal {
        Terminal::new(3, 10)
    }

    fn w(t: &mut Terminal, s: &str) {
        t.write(s.as_bytes());
    }

    fn out(t: &mut Terminal) -> String {
        String::from_utf8(t.take_output()).unwrap()
    }

    fn stack(t: &Terminal) -> Vec<u32> {
        t.state.active_keyboard_flags().entries().to_vec()
    }

    /// カーソルの位置（列, 行）。
    fn pos(t: &Terminal) -> (usize, usize) {
        let c = t.screen().cursor();
        (c.x, c.y)
    }

    // ---- kitty のキーボードのフラグ ----

    #[test]
    fn keyboard_push_reads_only_the_first_value() {
        let mut t = term();
        // 2 つ目より後の欄は見ない
        w(&mut t, "\x1b[>1;2u");
        assert_eq!(stack(&t), [1]);
        // サブパラメーターは先頭だけ
        w(&mut t, "\x1b[>3:5u");
        assert_eq!(stack(&t), [1, 3]);
        // 空の欄は 0
        w(&mut t, "\x1b[>;4u");
        assert_eq!(stack(&t), [1, 3, 0]);
        // 知らないビットは捨てる
        w(&mut t, "\x1b[>65535u");
        assert_eq!(stack(&t), [1, 3, 0, 31]);
        assert!(out(&mut t).is_empty());
    }

    #[test]
    fn keyboard_pop_counts() {
        let mut t = term();
        w(&mut t, "\x1b[>1u\x1b[>2u\x1b[>4u\x1b[>8u");
        // 0 は 1 つ
        w(&mut t, "\x1b[<0u");
        assert_eq!(stack(&t), [1, 2, 4]);
        // 2 つ目より後の欄は見ない
        w(&mut t, "\x1b[<2;9u");
        assert_eq!(stack(&t), [1]);
        w(&mut t, "\x1b[<4294967295u");
        assert!(stack(&t).is_empty());
    }

    #[test]
    fn keyboard_set_modes_at_the_edges() {
        let mut t = term();
        // mode 0 は置き換え
        w(&mut t, "\x1b[=5;0u");
        assert_eq!(stack(&t), [5]);
        // 知らない mode は何もしない
        w(&mut t, "\x1b[=1;4u");
        assert_eq!(stack(&t), [5]);
        // mode のサブパラメーターも先頭だけ
        w(&mut t, "\x1b[=2:3;2:3u");
        assert_eq!(stack(&t), [7]);
        // flags の省略は 0（置き換えで 0 になる）
        w(&mut t, "\x1b[=u");
        assert_eq!(stack(&t), [0]);
        assert!(out(&mut t).is_empty());
    }

    #[test]
    fn keyboard_query_ignores_parameters() {
        let mut t = term();
        w(&mut t, "\x1b[>9u\x1b[?5u\x1b[?1;2u");
        assert_eq!(out(&mut t), "\x1b[?9u\x1b[?9u");
    }

    #[test]
    fn keyboard_sequences_with_an_intermediate_do_nothing() {
        let mut t = term();
        w(&mut t, "\x1b[>1 u\x1b[>1$u\x1b[=1 u\x1b[? u");
        assert!(stack(&t).is_empty());
        assert!(out(&mut t).is_empty());
    }

    #[test]
    fn kitty_flags_query_push_pop() {
        let mut t = term();
        w(&mut t, "\x1b[?u");
        assert_eq!(out(&mut t), "\x1b[?0u");
        w(&mut t, "\x1b[>1u");
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[?u");
        assert_eq!(out(&mut t), "\x1b[?1u");
        // 空のパラメーターは 0 を積む
        w(&mut t, "\x1b[>u");
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[<u");
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[<u");
        assert_eq!(t.keyboard_flags(), 0);
        // 積んでいる数より多く降ろしても panic せず、0 になる
        w(&mut t, "\x1b[>1u\x1b[>1u\x1b[<99u");
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[<u");
        assert_eq!(t.keyboard_flags(), 0);
    }

    #[test]
    fn kitty_flags_set_modes() {
        let mut t = term();
        w(&mut t, "\x1b[=1u"); // mode 省略 = 置き換え
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[=1;3u"); // 引く
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[=1;2u"); // 足す
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[=0;1u"); // 置き換え
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[=1;9u"); // 知らない mode は捨てる
        assert_eq!(t.keyboard_flags(), 0);
        // 2・4・8・16 も立つ。ほかのビット（32 以上）は捨てる
        w(&mut t, "\x1b[=31u");
        assert_eq!(t.keyboard_flags(), 31);
        w(&mut t, "\x1b[>30u");
        assert_eq!(t.keyboard_flags(), 30);
        w(&mut t, "\x1b[?u");
        assert_eq!(out(&mut t), "\x1b[?30u");
        w(&mut t, "\x1b[=255;1u");
        assert_eq!(t.keyboard_flags(), 31);
        w(&mut t, "\x1b[=8;3u"); // 8 だけ引く
        assert_eq!(t.keyboard_flags(), 23);
        w(&mut t, "\x1b[=32u");
        assert_eq!(t.keyboard_flags(), 0);
    }

    #[test]
    fn kitty_flags_are_per_screen() {
        let mut t = term();
        w(&mut t, "\x1b[>1u");
        w(&mut t, "\x1b[?1049h");
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[?u");
        assert_eq!(out(&mut t), "\x1b[?0u");
        w(&mut t, "\x1b[>1u\x1b[>0u\x1b[<u");
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[?1049l");
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[<u");
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[?1049h");
        assert_eq!(t.keyboard_flags(), 1);
    }

    #[test]
    fn kitty_stack_drops_oldest_when_full() {
        let mut t = term();
        w(&mut t, "\x1b[>0u");
        for _ in 0..KEYBOARD_STACK_DEPTH {
            w(&mut t, "\x1b[>1u");
        }
        // 最初に積んだ 0 は捨てられている。全部降ろすと 0 になるが、深さは上限のまま
        w(&mut t, &"\x1b[<u".repeat(KEYBOARD_STACK_DEPTH - 1));
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[<u");
        assert_eq!(t.keyboard_flags(), 0);
    }

    #[test]
    fn kitty_flags_reset_and_csi_u_restore_cursor_unchanged() {
        let mut t = term();
        w(&mut t, "\x1b[>1u\x1bc");
        assert_eq!(t.keyboard_flags(), 0);
        // パラメーターの無い CSI u はカーソルの復元のまま
        w(&mut t, "\x1b[2;3H\x1b[s\x1b[1;1H\x1b[u");
        assert_eq!(pos(&t), (2, 1));
        assert!(out(&mut t).is_empty());
    }
}
