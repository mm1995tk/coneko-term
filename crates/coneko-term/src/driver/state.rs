//! 入出力の係の状態（[`State`]）の定義・初期化・リセット（RIS）。
//!
//! 端末の状態（[`terminal::State`]、画面と各プロトコルの状態）を 1 つの項目に持ち、その横に入出力の項目
//! （出口・呼ぶ側が拾う OSC の番号・仕事量・書きかけの持ち越し）と、プロトコルが自分の型のまま持つやり取りの途中
//! （画像の分割送信・通知・クリップボード・drag and drop）を持つ。命令ごとの操作は、読み書きする項目だけを
//! 借りる（振り分けは [`super::dispatch`]）。

use super::outbox::{push_dnd_events, push_program_status, Outbox};
use super::pending::Pending;
use crate::protocols::display::graphics;
use crate::protocols::external::{clipboard, dnd, notification};
use crate::support::work::WorkMeter;
use crate::terminal;
use crate::terminal::screen::Screen;

#[derive(Debug)]
pub(super) struct State {
    /// 端末の状態（画面と各プロトコルの状態）。
    pub(super) terminal: terminal::State,
    /// 出口（PTY へ送るバイト列・イベント・返答の残り枠）。RIS と [`super::Terminal::reset`] では、
    /// 入れるだけで、消さず、枠も変えない。
    pub(super) outbox: Outbox,
    /// 呼ぶ側が拾う OSC の番号。
    pub(super) osc_handlers: Vec<u32>,
    /// 今の書き込み（[`super::Terminal::write_budgeted`] か [`super::Terminal::write`] の 1 回）で使った仕事量
    /// （[`crate::support::work`]）。返答の残り枠とは別の量（そちらは [`Outbox`] が持つ）。
    pub(super) work: WorkMeter,
    /// 書く字の残り。RIS と [`super::Terminal::reset`] で空にする。
    pub(super) pending: Option<Pending>,
    // ここから下は、プロトコルが自分の型のまま持つ、やり取りの途中（いくつかのシーケンスに分けて送られる命令の
    // 続きと、呼ぶ側やプログラムの答え待ち）。命令の読み書きと切り離せないので、端末の状態（terminal）には入れない。
    // RIS と [`super::Terminal::reset`] で捨てる。
    /// kitty graphics の分割送信の途中（APC `G` の `m=1`）。
    pub(super) graphics_upload: graphics::Upload,
    /// 組み立て中の通知（OSC 99）。
    pub(super) notifications: notification::Notifications,
    /// クリップボード（OSC 52・5522）: 組み立て中の書き込みと、答えを待つ読み取り。
    pub(super) clipboard: clipboard::Clipboard,
    /// kitty の drag and drop protocol（OSC 72）: ドロップを受ける側とドラッグを始める側のやり取りの途中
    /// （受け付け・申し出の続く状態は terminal が持つ）。
    pub(super) dnd: dnd::Dnd,
}

impl State {
    /// 画面 `screen` の、初めの状態。
    pub(super) fn new(screen: Screen) -> State {
        State {
            terminal: terminal::State::new(screen),
            outbox: Outbox::default(),
            osc_handlers: Vec::new(),
            work: WorkMeter::default(),
            pending: None,
            graphics_upload: Default::default(),
            notifications: Default::default(),
            clipboard: Default::default(),
            dnd: Default::default(),
        }
    }

    /// 仕事量を足す。あふれず、上限で止まる。
    pub(super) fn charge(&mut self, n: usize) {
        self.work.charge(n);
    }

    /// 画面が溜めた仕事量と、書き込みの外で使って取っておいた量を回収して、今の書き込みで使った量に足す。
    pub(super) fn collect_work(&mut self) {
        self.work.add(self.terminal.screen.take_work());
        self.work.collect_carried();
    }

    /// RIS と [`super::Terminal::reset`]。書きかけを捨て、端末の状態を初期へ戻し（[`terminal::State::full_reset`]）、
    /// 起きたことをイベントにする。前の画面の行の解放は、書きかけ（[`Pending::Release`]）に残す。出口（溜まった出力とイベント・返答の残り枠）、登録した OSC の番号、テーマ、仕事量は残す。
    ///
    /// 項目を分解してから書くので、`State` に項目を足したときに、ここで扱うかを決め忘れるとコンパイルが通らない。
    pub(super) fn full_reset(&mut self) {
        let State {
            terminal,
            outbox,
            osc_handlers: _,
            work: _,
            pending,
            graphics_upload,
            notifications,
            clipboard,
            dnd,
        } = self;
        *pending = None;
        *graphics_upload = Default::default();
        notifications.clear();
        clipboard.clear();
        // drag and drop の知らせは、続く状態（端末の状態）を戻す前に読む。
        let dnd = dnd.reset(&terminal.drag_and_drop);
        let (program_status, released) = terminal.full_reset();
        // 前の画面の行は、書きかけにして少しずつ解放する（呼ぶ側の [`super::Terminal::reset`] は、その場で捨てる）。
        if !released.is_empty() {
            *pending = Some(Pending::Release(released));
        }
        // リセットで出るのはイベントだけ（PTY へ出すものは無い）。プログラムの状態の記録の変化、drag and drop の順。
        push_program_status(outbox, program_status);
        push_dnd_events(outbox, dnd);
    }

    /// 動いている・待っている状態の記録を消し、消えた記録をイベントにする（公開のメソッドが呼ぶ）。
    pub(super) fn drop_running_program_status(&mut self) {
        let gone = self.terminal.program_status.drop_running();
        push_program_status(&mut self.outbox, gone);
    }

    /// 終わった状態の記録を消し、消えた記録をイベントにする（公開のメソッドが呼ぶ）。
    pub(super) fn drop_finished_program_status(&mut self) {
        let gone = self.terminal.program_status.drop_finished();
        push_program_status(&mut self.outbox, gone);
    }
}
