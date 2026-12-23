//! 端末の状態（[`State`]）。画面と、各プロトコルの状態を同じ並びに持つ。公開しない（子の [`screen`] だけは、crate の根が公開する）。
//!
//! プロトコルの命令は、どれもこの状態のどこかを書き換える。だから端末の状態を真ん中に置く。子のモジュールは、
//! それぞれ 1 つの状態と、その状態への純粋な操作を持つ（画面 [`screen`]、文字集合 [`charsets`]、直前の字
//! [`last_char`]、シェルの入力 [`shell_input`]、モード [`modes`]、キーボードのフラグ [`keyboard_flags`]、
//! ポインターの形 [`pointer_shapes`]、ファイル転送のセッション [`file_transfer`]、プログラムの状態の記録
//! [`program_status`]）。子は `support` と自分だけを使い、ほかの子も親も使わない。まだ状態の型がプロトコルの
//! ファイル（`crate::protocols` の下）にあるもの（色・画像・通知・クリップボード・drag and drop）は、ここで
//! プロトコルから組み合わせる。プロトコルはこの状態全体を見ない（要る子の状態だけを受け取る）。
//!
//! ここに置くのは、副作用の無いことだけ。PTY へ送るバイト列・[`crate::Terminal`] のイベントの列・返事の予算・
//! 仕事量・書きかけの持ち越し・呼ぶ側が拾う OSC の番号は、入出力の係（`crate::driver`）が持つ。いくつかの
//! プロトコルの状態を一緒に読み書きすること（字を書いて行に印を付ける、カーソルの保存で文字集合も保存する、モードの
//! 切り替えと保存・復元、DECRQM の引き当て、RIS）は、副作用が無いのでここでする。何が起きたかは値で返し
//! （RIS なら [`Reset`]）、それをイベントにして出口に入れるのは入出力の係。
//!
//! 端末そのものへの命令（BEL・RIS、[`Command`]）の読み取りと、RIS の書き出しもここに置く。
//!
//! 依存の向きは `support` ← `vt`・`terminal::screen` ← `protocols` ← `terminal`（親） ← `driver`。

// 画面（セル・カーソル・スクロールバック・代替画面）。公開する（crate の根が `coneko_term::screen` として出す）。
pub mod screen;

// 各プロトコルの状態と、その状態への純粋な操作。子どうしは使い合わない。
pub(crate) mod charsets;
pub(crate) mod file_transfer;
pub(crate) mod keyboard_flags;
pub(crate) mod last_char;
pub(crate) mod modes;
pub(crate) mod pointer_shapes;
pub(crate) mod program_status;
pub(crate) mod shell_input;

use crate::protocols::display::editing::{self, cursor};
use crate::protocols::display::graphics::Graphics;
use crate::protocols::display::prompt;
use crate::protocols::display::text::print;
use crate::protocols::external::clipboard;
use crate::protocols::external::color::ColorState;
use crate::protocols::external::dnd::{self, DndEvent};
use crate::protocols::external::notification;
use crate::protocols::external::report;
use crate::protocols::input::keyboard::KeyModes;
use crate::protocols::modes::{self as mode_protocol, Output as ModeOutput};
use charsets::Charsets;
use keyboard_flags::KeyboardFlagStack;
use last_char::LastChar;
use modes::{Modes, SavedModes};
use pointer_shapes::PointerShapeStack;
use program_status::{ProgramStatusChange, Records};
use screen::{Extent, PerScreen, Screen};
use shell_input::ShellInput;
use terminal_control_functions::ecma48::{IndependentControl, C0};

/// 端末の状態。画面と各プロトコルの状態を、同じ並びに持つ。
#[derive(Debug)]
pub(crate) struct State {
    /// 画面（セル・カーソル・スクロールバック・代替画面）。
    pub(crate) screen: Screen,
    /// 文字集合（G0〜G3 と GL）と、DECSC で保存した組。
    pub(crate) charsets: Charsets,
    /// 直前に書いた字（REP で繰り返す）。
    pub(crate) last_char: LastChar,
    /// シェルの入力の状態（OSC 133）。
    pub(crate) shell_input: ShellInput,
    /// DECSACE で選んだ、矩形の領域への属性（DECCARA・DECRARA）の範囲の形。既定は行の流れに沿った範囲。
    pub(crate) rect_extent: Extent,
    /// 画面の外に出ないモード（DECSET・DECRST と SM・RM）。
    pub(crate) modes: Modes,
    /// `CSI ? s` で保存したモード（番号と、設定中か）。
    pub(crate) saved_modes: SavedModes,
    /// kitty keyboard protocol のフラグの積み重ね。主画面と代替画面で別々。
    pub(crate) keyboard_flags: PerScreen<KeyboardFlagStack>,
    /// テーマ・いまの色・色の積み重ね・変更の印。
    pub(crate) colours: ColorState,
    /// kitty graphics で受け取った画像。
    pub(crate) graphics: Graphics,
    /// 組み立て中の通知（OSC 99）。
    pub(crate) notifications: notification::Notifications,
    /// 組み立て中のクリップボードへの書き込み（OSC 5522）。
    pub(crate) clipboard: clipboard::Clipboard,
    /// kitty の drag and drop protocol（OSC 72）の状態。
    pub(crate) dnd: dnd::Dnd,
    /// kitty の file transfer protocol（OSC 5113）の、セッションごとの quiet。
    pub(crate) file_transfer: file_transfer::FileTransfer,
    /// kitty の mouse pointer shapes（OSC 22）の形の積み重ね。主画面と代替画面で別々。
    pub(crate) pointer_shapes: PerScreen<PointerShapeStack>,
    /// プログラムの状態の記録（OSC 7501）。
    pub(crate) program_status: Records,
}

/// RIS（[`State::full_reset`]）で起きたこと。入出力の係が、この順にイベントにする。
#[must_use]
#[derive(Debug)]
pub(crate) struct Reset {
    /// 消えたプログラムの状態の記録（OSC 7501）。
    pub(crate) program_status: Vec<ProgramStatusChange>,
    /// drag and drop（OSC 72）を終わらせたことの知らせ。
    pub(crate) dnd: Vec<DndEvent>,
}

impl State {
    /// 画面 `screen` の、初めの状態。
    pub(crate) fn new(screen: Screen) -> State {
        State {
            screen,
            charsets: Charsets::default(),
            last_char: LastChar::default(),
            shell_input: ShellInput::default(),
            rect_extent: Extent::Stream,
            modes: Modes::default(),
            saved_modes: Default::default(),
            keyboard_flags: Default::default(),
            colours: ColorState::default(),
            graphics: Graphics::default(),
            notifications: Default::default(),
            clipboard: Default::default(),
            dnd: Default::default(),
            file_transfer: Default::default(),
            pointer_shapes: Default::default(),
            program_status: Default::default(),
        }
    }

    /// 字（`Print`）を 1 つ書く: 文字集合で置き換えて書き（[`print::print`]）、シェルが入力を受けている間なら
    /// 行に印を付ける。字の書き込みは最も熱い経路なので、呼ぶ所に展開させる。
    #[inline(always)]
    pub(crate) fn print(&mut self, c: char) {
        print::print(&self.charsets, &mut self.last_char, &mut self.screen, c);
        self.mark_text_line();
    }

    /// 文字集合で置き換え済みの字を 1 つ書き（[`print::put`]。OSC 66 のふつうの字）、シェルが入力を受けている
    /// 間なら行に印を付ける。
    #[inline]
    pub(crate) fn put(&mut self, c: char) {
        print::put(&mut self.last_char, &mut self.screen, c);
        self.mark_text_line();
    }

    /// シェルが入力を受けている間（OSC 133）なら、字を書いたカーソルの行に印を付ける。
    #[inline]
    fn mark_text_line(&mut self) {
        if let Some(mark) = self.shell_input.line_mark_for_text() {
            prompt::mark_line(&mut self.screen, mark);
        }
    }

    /// 画面の編集の命令（[`editing::apply`]）。モードは値にして渡し、カーソルの保存と復元を伝えられたら、
    /// カーソルに付く文字集合も保存して戻す。
    ///
    /// 呼ぶ所ごとに展開させる。CR・LF・BS・HT と移動では出力が無いと決まるので、出力の `match` は消える。
    #[inline(always)]
    pub(crate) fn edit(&mut self, command: editing::Command<'_>) {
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
    /// モード（[`mode_protocol::Switch::step`]）が返したカーソルの操作と交互に進める。カーソルの保存と復元は、DECSC・DECRC と
    /// 同じに編集（[`editing`]）に当てる（文字集合も保存して戻す）。
    pub(crate) fn switch_modes(&mut self, command: mode_protocol::Command<'_>) {
        let mut switch = mode_protocol::apply(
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

    /// DECRQM で問い合わせたモード（[`report::ModeQuery`]）の状態を、モードの表（[`mode_protocol::mode_status`]）で引く。
    /// 問い合わせ（report）はモードを使わないので、名前空間をここでモードの型に変える。
    pub(crate) fn mode_status(&self, query: report::ModeQuery) -> report::ModeStatus {
        let kind = match query.kind {
            report::ModeKind::Ansi => mode_protocol::Kind::Ansi,
            report::ModeKind::Private => mode_protocol::Kind::Private,
        };
        let mode = mode_protocol::Mode::from_number(kind, query.number);
        mode_protocol::mode_status(&self.screen, &self.modes, mode)
    }

    /// RIS と [`crate::Terminal::reset`]。初期状態へ戻し、起きたこと（消えたプログラムの状態の記録と、
    /// drag and drop を終わらせた知らせ）を返す。テーマは残す。
    ///
    /// 項目を分解してから書くので、`State` に項目を足したときに、ここで扱うかを決め忘れるとコンパイルが通らない。
    pub(crate) fn full_reset(&mut self) -> Reset {
        let State {
            screen,
            charsets,
            last_char,
            shell_input,
            rect_extent,
            modes,
            saved_modes,
            keyboard_flags,
            colours,
            graphics,
            notifications,
            clipboard,
            dnd,
            file_transfer,
            pointer_shapes,
            program_status,
        } = self;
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
        let dnd = dnd.reset();
        file_transfer.clear();
        *pointer_shapes = Default::default();
        saved_modes.clear();
        let program_status = program_status.clear(None);
        colours.reset();
        Reset {
            program_status,
            dnd,
        }
    }

    /// 動いている・待っている状態の記録を消し、消えた記録を返す。
    pub(crate) fn drop_running_program_status(&mut self) -> Vec<ProgramStatusChange> {
        self.program_status.drop_running()
    }

    /// 終わった状態の記録を消し、消えた記録を返す。
    pub(crate) fn drop_finished_program_status(&mut self) -> Vec<ProgramStatusChange> {
        self.program_status.drop_finished()
    }

    /// 今の画面（主画面か代替画面か）の、kitty keyboard protocol のフラグの積み重ね。
    pub(crate) fn active_keyboard_flags(&self) -> &KeyboardFlagStack {
        self.keyboard_flags.get(self.screen.is_alt_screen())
    }

    /// キー入力の書き方を決めるモード（DECCKM と、今の画面の kitty のフラグ）。
    pub(crate) fn key_modes(&self) -> KeyModes {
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
}

/// ESC シーケンスを端末そのものへの命令にする（RIS）。そうでなければ `None`。
#[inline]
pub(crate) fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command> {
    if !intermediates.is_empty() {
        return None;
    }
    match IndependentControl::try_from(final_byte).ok()? {
        IndependentControl::Ris => Some(Command::FullReset),
        _ => None,
    }
}

/// C0 の制御を端末そのものへの命令にする（BEL）。ほかの制御なら `None`。
#[inline]
pub(crate) fn from_control(byte: u8) -> Option<Command> {
    match C0::try_from(byte).ok()? {
        C0::Bel => Some(Command::Bell),
        _ => None,
    }
}

/// RIS（`ESC c`）。
pub(crate) fn write_reset(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), u8::from(IndependentControl::Ris)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::{read_each, Sequence};
    use crate::vt::sequence::bytes;

    /// ESC 命令と制御文字を混ぜ、リセットとベルが入力順に届き、ほかの ESC（DECALN）は受けないかを見る。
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
        assert_eq!(got, [Some(Command::FullReset), None, Some(Command::Bell)]);
    }

    /// RIS の書き出し。
    #[test]
    fn reset_is_written() {
        assert_eq!(bytes(write_reset), b"\x1bc");
    }
}
