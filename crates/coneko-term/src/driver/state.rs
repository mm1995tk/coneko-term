//! 入出力の係の状態（[`State`]）の定義・初期化・リセット（RIS）。
//!
//! 端末の状態（[`terminal::State`]、画面と各プロトコルの状態）を 1 つの項目に持ち、その横に入出力の項目
//! （出口・呼ぶ側が拾う OSC の番号・仕事量・書きかけの持ち越し）を持つ。命令ごとの操作は、読み書きする項目だけを
//! 借りる（振り分けは [`super::dispatch`]）。

use super::outbox::{push_dnd_events, push_program_status, Outbox};
use super::pending::Pending;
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
    /// 起きたことをイベントにする。出口（溜まった出力とイベント・返答の残り枠）、登録した OSC の番号、テーマ、仕事量は残す。
    ///
    /// 項目を分解してから書くので、`State` に項目を足したときに、ここで扱うかを決め忘れるとコンパイルが通らない。
    pub(super) fn full_reset(&mut self) {
        let State {
            terminal,
            outbox,
            osc_handlers: _,
            work: _,
            pending,
        } = self;
        *pending = None;
        let reset = terminal.full_reset();
        // リセットで出るのはイベントだけ（PTY へ出すものは無い）。プログラムの状態の記録の変化、drag and drop の順。
        push_program_status(outbox, reset.program_status);
        push_dnd_events(outbox, reset.dnd);
    }

    /// 動いている・待っている状態の記録を消し、消えた記録をイベントにする（公開のメソッドが呼ぶ）。
    pub(super) fn drop_running_program_status(&mut self) {
        let gone = self.terminal.drop_running_program_status();
        push_program_status(&mut self.outbox, gone);
    }

    /// 終わった状態の記録を消し、消えた記録をイベントにする（公開のメソッドが呼ぶ）。
    pub(super) fn drop_finished_program_status(&mut self) {
        let gone = self.terminal.drop_finished_program_status();
        push_program_status(&mut self.outbox, gone);
    }
}
