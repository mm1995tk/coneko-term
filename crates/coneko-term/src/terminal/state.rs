//! 端末の状態（[`State`]）の定義・初期化・リセット（RIS）と、どの操作も使う出口と仕事量（[`Sink`]）。
//! 端末そのものへの命令（BEL・RIS・DECALN、[`Command`]）の読み取りと、RIS の書き出しもここに置く。
//!
//! 命令ごとの操作は `State` 全体を受け取らず、読み書きする項目だけを引数で受け取る（振り分けは
//! [`super::dispatch`]）。`State` 全体を受け取るのは、全部の項目を初期化する RIS（[`State::full_reset`]）と、
//! 書き込みの繰り返し（[`super::Terminal`] の `run`）だけ。何が初期化されるか（画面・文字集合・モード・画像・
//! 通知など）は [`State::full_reset`] が、BEL をどう知らせるかは振り分けが決める。

use super::outbox::Outbox;
use super::pending::Pending;
use super::{Event, Modes};
use crate::protocols::clipboard;
use crate::protocols::color::ColorState;
use crate::protocols::dnd::{self, DndEvent};
use crate::protocols::file_transfer;
use crate::protocols::graphics::Graphics;
use crate::protocols::keyboard::flags::KeyboardFlagStack;
use crate::protocols::keyboard::KeyModes;
use crate::protocols::notification;
use crate::protocols::shell::program_status::{self, ProgramStatusChange};
use crate::protocols::shell::ShellInput;
use crate::protocols::text::charsets::Charsets;
use crate::protocols::text::print::{self, LastChar};
use crate::protocols::window::pointer_shape;
use crate::screen::{Extent, Screen};
use crate::support::work::WorkMeter;
use terminal_control_functions::dec::HashFinal;
use terminal_control_functions::ecma48::{IndependentControl, C0};

#[derive(Debug)]
pub(super) struct State {
    pub(super) screen: Screen,
    /// 出口（PTY へ送るバイト列・イベント・返答の残り枠）。RIS と [`super::Terminal::reset`] では、
    /// 入れるだけで、消さず、枠も変えない。
    pub(super) outbox: Outbox,
    /// 文字集合（G0〜G3 と GL）と、DECSC で保存した組。
    pub(super) charsets: Charsets,
    /// 直前に書いた字（REP で繰り返す）。
    pub(super) last_char: LastChar,
    /// シェルの入力の状態（OSC 133）。
    pub(super) shell_input: ShellInput,
    /// DECSACE で選んだ、矩形の領域への属性（DECCARA・DECRARA）の範囲の形。既定は行の流れに沿った範囲。
    pub(super) rect_extent: Extent,
    pub(super) modes: Modes,
    /// kitty keyboard protocol のフラグの積み重ね。主画面（0）と代替画面（1）で別々。
    pub(super) keyboard_flags: [KeyboardFlagStack; 2],
    /// テーマ・いまの色・色の積み重ね・変更の印。
    pub(super) colours: ColorState,
    /// 呼ぶ側が拾う OSC の番号。
    pub(super) osc_handlers: Vec<u32>,
    /// kitty graphics で受け取った画像。
    pub(super) graphics: Graphics,
    /// 組み立て中の通知（OSC 99）。
    pub(super) notifications: notification::Notifications,
    /// 組み立て中のクリップボードへの書き込み（OSC 5522）。
    pub(super) clipboard: clipboard::Clipboard,
    /// kitty の drag and drop protocol（OSC 72）の状態。
    pub(super) dnd: dnd::Dnd,
    /// kitty の file transfer protocol（OSC 5113）の、セッションごとの quiet。
    pub(super) file_transfer: file_transfer::FileTransfer,
    /// kitty の mouse pointer shapes（OSC 22）の、主画面と代替画面の形の積み重ね。
    pub(super) pointer_shapes: pointer_shape::PointerShapes,
    /// プログラムの状態の記録（OSC 7501）。
    pub(super) program_status: program_status::Records,
    /// `CSI ? s` で保存したモード（番号と、設定中か）。
    pub(super) saved_modes: std::collections::BTreeMap<u32, bool>,
    /// 今の書き込み（[`super::Terminal::write_budgeted`] か [`super::Terminal::write`] の 1 回）で使った仕事量
    /// （[`crate::support::work`]）。返答の残り枠とは別の量（そちらは [`Outbox`] が持つ）。
    pub(super) work: WorkMeter,
    /// 書く字の残り。RIS と [`super::Terminal::reset`] で空にする。
    pub(super) pending: Option<Pending>,
}

/// 出口と仕事量を借りたもの。返事を出す操作が受け取る。返事は、捨てるときも作った長さを仕事量に数える
/// ので、2 つを一緒に借りる。
pub(super) struct Sink<'a> {
    pub(super) outbox: &'a mut Outbox,
    pub(super) work: &'a mut WorkMeter,
}

/// `State` の出口と仕事量だけを借りて [`Sink`] にする。マクロなのは、ほかの項目と同時に借りるため
/// （メソッドにすると `State` 全体を借りてしまう）。
macro_rules! sink {
    ($state:expr) => {
        $crate::terminal::state::Sink {
            outbox: &mut $state.outbox,
            work: &mut $state.work,
        }
    };
}
pub(super) use sink;

impl Sink<'_> {
    /// 入力への返事（自動応答）を出口に入れる（[`Outbox::reply`]）。返答の残り枠に足りなければ、
    /// その返事は丸ごと捨てる。捨てる返事も、作った長さを仕事量に数える。呼ぶ側が起こした出力
    /// （キー・マウス・フォーカス・アプリケーションが答えるデータ）は、[`Outbox::send`] で入れる。
    pub(super) fn reply_bytes(&mut self, bytes: &[u8]) {
        let len = self.outbox.reply(bytes);
        self.work.charge(len);
    }

    /// 入力への返事（自動応答）を、出口の末尾へ `write` に直接書かせて入れる
    /// （[`Outbox::reply_with`]）。各機能の書き出し関数（`write_*`。`&mut Vec<u8>` に書くもの）をそのまま
    /// 渡せる。枠に足りなければ書いた分を捨て、捨てても書いた長さを仕事量に数える。
    pub(super) fn reply_with(&mut self, write: impl FnOnce(&mut Vec<u8>)) {
        let len = self.outbox.reply_with(write);
        self.work.charge(len);
    }

    /// イベントを入れる。
    pub(super) fn push_event(&mut self, event: Event) {
        self.outbox.push_event(event);
    }
}

/// プログラムの状態の記録の変化（[`crate::protocols::shell::program_status`] が返したもの）を、イベントにして出口に入れる。
pub(super) fn push_program_status(outbox: &mut Outbox, changes: Vec<ProgramStatusChange>) {
    for c in changes {
        outbox.push_event(Event::ProgramStatus(Box::new(c)));
    }
}

/// drag and drop（OSC 72）の状態が返したイベントを、イベントの列へ入れる。PTY からの入力のあとと、リセットのあとに呼ぶ。
pub(super) fn push_dnd_events(outbox: &mut Outbox, events: Vec<DndEvent>) {
    for ev in events {
        outbox.push_event(Event::Dnd(Box::new(ev)));
    }
}

/// 呼ぶ側が OSC の番号 `ident` を登録していれば（`register_osc`）、`text`（最初の `;` の後ろ）を
/// [`Event::Osc`] にして出し、真を返す。
pub(super) fn forward_osc(handlers: &[u32], outbox: &mut Outbox, ident: u32, text: &[u8]) -> bool {
    if !handlers.contains(&ident) {
        return false;
    }
    outbox.push_event(Event::Osc {
        ident,
        data: text.to_vec(),
    });
    true
}

impl State {
    /// 画面 `screen` の、初めの状態。
    pub(super) fn new(screen: Screen) -> State {
        State {
            screen,
            outbox: Outbox::default(),
            charsets: Charsets::default(),
            last_char: LastChar::default(),
            shell_input: ShellInput::default(),
            rect_extent: Extent::Stream,
            modes: Modes::default(),
            keyboard_flags: Default::default(),
            colours: ColorState::default(),
            osc_handlers: Vec::new(),
            graphics: Graphics::default(),
            notifications: Default::default(),
            clipboard: Default::default(),
            dnd: Default::default(),
            file_transfer: Default::default(),
            pointer_shapes: Default::default(),
            program_status: Default::default(),
            saved_modes: Default::default(),
            work: WorkMeter::default(),
            pending: None,
        }
    }

    /// 仕事量を足す。あふれず、上限で止まる。
    pub(super) fn charge(&mut self, n: usize) {
        self.work.charge(n);
    }

    /// 画面が溜めた仕事量と、書き込みの外で使って取っておいた量を回収して、今の書き込みで使った量に足す。
    pub(super) fn collect_work(&mut self) {
        self.work.add(self.screen.take_work());
        self.work.collect_carried();
    }

    /// 字（`Print`）を 1 つ書く: 文字集合で置き換えて書き（[`print::print`]）、シェルが入力を受けている間なら
    /// 行に印を付ける。字の書き込みは最も熱い経路なので、呼ぶ所に展開させる。
    #[inline(always)]
    pub(super) fn print(&mut self, c: char) {
        print::print(&self.charsets, &mut self.last_char, &mut self.screen, c);
        self.mark_text_line();
    }

    /// 文字集合で置き換え済みの字を 1 つ書き（[`print::put`]。OSC 66 のふつうの字）、シェルが入力を受けている
    /// 間なら行に印を付ける。
    #[inline]
    pub(super) fn put(&mut self, c: char) {
        print::put(&mut self.last_char, &mut self.screen, c);
        self.mark_text_line();
    }

    /// シェルが入力を受けている間（OSC 133）なら、字を書いたカーソルの行に印を付ける。
    #[inline]
    fn mark_text_line(&mut self) {
        if let Some(mark) = self.shell_input.line_mark_for_text() {
            mark.apply(&mut self.screen);
        }
    }

    /// RIS と [`super::Terminal::reset`]。初期状態へ戻す。出口（溜まった出力とイベント・返答の残り枠）、
    /// 登録した OSC の番号、テーマ、仕事量は残す。
    ///
    /// 項目を分解してから書くので、`State` に項目を足したときに、ここで扱うかを決め忘れるとコンパイルが通らない。
    pub(super) fn full_reset(&mut self) {
        let State {
            screen,
            outbox,
            charsets,
            last_char,
            shell_input,
            rect_extent,
            modes,
            keyboard_flags,
            colours,
            osc_handlers: _,
            graphics,
            notifications,
            clipboard,
            dnd,
            file_transfer,
            pointer_shapes,
            program_status,
            saved_modes,
            work: _,
            pending,
        } = self;
        *pending = None;
        screen.reset();
        charsets.reset();
        shell_input.reset();
        last_char.forget();
        *rect_extent = Extent::Stream;
        *modes = Modes::default();
        *keyboard_flags = Default::default();
        graphics.clear();
        notifications.clear();
        clipboard.clear();
        let dnd_events = dnd.reset();
        file_transfer.clear();
        pointer_shapes.clear();
        saved_modes.clear();
        let gone = program_status.clear(None);
        push_program_status(outbox, gone);
        colours.reset();
        // リセットで出るのはイベントだけ（PTY へ出すものは無い）。プログラムの状態の記録の変化のあとに入れる。
        push_dnd_events(outbox, dnd_events);
    }

    /// 動いている・待っている状態の記録を消す（公開のメソッドが呼ぶ）。
    pub(super) fn drop_running_program_status(&mut self) {
        let gone = program_status::drop_running(&mut self.program_status);
        push_program_status(&mut self.outbox, gone);
    }

    /// 終わった状態の記録を消す（公開のメソッドが呼ぶ）。
    pub(super) fn drop_finished_program_status(&mut self) {
        let gone = program_status::drop_finished(&mut self.program_status);
        push_program_status(&mut self.outbox, gone);
    }

    /// 今の画面（主画面か代替画面か）の、kitty keyboard protocol のフラグの積み重ね。
    pub(super) fn active_keyboard_flags(&self) -> &KeyboardFlagStack {
        &self.keyboard_flags[usize::from(self.screen.is_alt_screen())]
    }

    /// キー入力の書き方を決めるモード（DECCKM と、今の画面の kitty のフラグ）。
    pub(super) fn key_modes(&self) -> KeyModes {
        KeyModes {
            application_cursor_keys: self.modes.application_cursor_keys,
            kitty_flags: self.active_keyboard_flags().flags(),
        }
    }
}

/// 端末そのものへの命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// BEL（0x07）。呼び出し元に知らせる。
    Bell,
    /// RIS（RESET TO INITIAL STATE、`ESC c`）。端末を初期の状態に戻す。
    FullReset,
    /// DECALN（`ESC # 8`）。画面を `E` で埋める（画面の位置合わせの試験）。
    AlignmentTest,
}

/// ESC シーケンスを端末そのものへの命令にする。そうでなければ `None`。
#[inline]
pub(in crate::terminal) fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command> {
    match intermediates {
        [] => match IndependentControl::try_from(final_byte).ok()? {
            IndependentControl::Ris => Some(Command::FullReset),
            _ => None,
        },
        &[HashFinal::INTERMEDIATE] => match HashFinal::try_from(final_byte).ok()? {
            HashFinal::Decaln => Some(Command::AlignmentTest),
        },
        _ => None,
    }
}

/// C0 の制御を端末そのものへの命令にする（BEL）。ほかの制御なら `None`。
#[inline]
pub(in crate::terminal) fn from_control(byte: u8) -> Option<Command> {
    match C0::try_from(byte).ok()? {
        C0::Bel => Some(Command::Bell),
        _ => None,
    }
}

/// RIS（`ESC c`）。
pub(in crate::terminal) fn write_reset(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), u8::from(IndependentControl::Ris)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::{read_each, Sequence};
    use crate::vt::sequence::bytes;

    /// ESC 命令と制御文字を混ぜ、リセット、画面調整、ベルが入力順に届くかを見る。
    #[test]
    fn terminal_commands() {
        let got = read_each(b"\x1bc\x1b#8\x07", |s| match s {
            Sequence::Esc {
                intermediates,
                final_byte,
            } => from_esc(intermediates, final_byte),
            Sequence::Execute(byte) => from_control(byte),
            other => panic!("{other:?}"),
        });
        assert_eq!(
            got,
            [
                Some(Command::FullReset),
                Some(Command::AlignmentTest),
                Some(Command::Bell),
            ]
        );
    }

    /// RIS の書き出し。
    #[test]
    fn reset_is_written() {
        assert_eq!(bytes(write_reset), b"\x1bc");
    }

    /// 仕事量の足し算は、あふれずに上限で止まる。`write` は、仕事量がどれだけ大きくても 1 回で書き切る。
    #[test]
    fn write_finishes_in_one_call_even_when_the_work_counter_is_full() {
        let mut term = crate::terminal::Terminal::new(3, 10);
        term.state.work.add(u64::MAX - 1);
        term.state.charge(10);
        assert_eq!(term.work_spent(), u64::MAX);
        term.write(b"a\x1b[2000b\r\nZ");
        assert!(!term.write_pending());
        let text: String = term
            .screen()
            .row(2)
            .cells()
            .iter()
            .map(|c| c.text())
            .collect();
        assert_eq!(text.trim_end(), "Z");
    }
}
