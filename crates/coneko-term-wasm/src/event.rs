//! ホストへ渡すイベント（[`WasmEvent`]）と、その受け渡し（[`WasmTerminal::next_event`]・
//! [`WasmTerminal::decline`]）。
//!
//! [`WasmEvent`] は本体の [`Event`] をそのまま持つ。ここは種類（[`WasmEvent::kind`]）と、どの機能にも
//! 属さない中身（題名・アイコン名・登録した OSC）を読む。機能のイベントの中身は、その機能のファイル
//! （`crate::notification`・`crate::clipboard`・`crate::dnd`・`crate::file_transfer`・`crate::shell`）が
//! `impl WasmEvent` で読む。

use coneko_term::Event;
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

/// [`WasmEvent::kind`] の番号。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum EventKind {
    /// BEL。
    Bell = 0,
    /// 題名（OSC 0・2）。`data` が題名（UTF-8）。
    Title = 1,
    /// アイコン名（OSC 0・1）。`data` がアイコン名（UTF-8）。
    IconName = 2,
    /// 登録した OSC（`register_osc`）。`ident` が番号、`data` が中身。
    Osc = 3,
    /// 通知（OSC 99）。中身は `notification_*`。
    Notification = 4,
    /// 通知を閉じる求め。`notification_id` が `i=`。
    NotificationClose = 5,
    /// 通知の対応の問い合わせ（`p=?`）。`notification_id` が `i=`。
    NotificationQuery = 6,
    /// 生きている通知の問い合わせ（`p=alive`）。`notification_id` が `i=`。
    NotificationAlive = 7,
    /// クリップボードへの書き込み（OSC 5522）。中身は `clipboard_*`。
    ClipboardWrite = 8,
    /// クリップボードの読み取りの頼み（OSC 5522）。中身は `clipboard_*`。
    ClipboardRead = 9,
    /// ドラッグとドロップ（OSC 72）。中身は `dnd_*`。
    Dnd = 10,
    /// ファイル転送（OSC 5113）。中身は `ft_*`。
    FileTransfer = 11,
    /// プログラムの状態の記録の変化（OSC 7501）。中身は `program_status`。
    ProgramStatus = 12,
    /// この版の WASM が知らない、本体の新しいイベント。
    Unknown = 255,
}

/// ターミナルが外へ知らせること 1 つ。種類は [`WasmEvent::kind`]、中身は種類ごとのメソッドで読む。
#[wasm_bindgen]
pub struct WasmEvent {
    pub(crate) event: Event,
}

#[wasm_bindgen]
impl WasmEvent {
    /// 種類。0 BEL、1 題名、2 アイコン名、3 登録した OSC、4 通知（OSC 99）、5 通知を閉じる求め、
    /// 6 通知の対応の問い合わせ（`p=?`）、7 生きている通知の問い合わせ（`p=alive`）、
    /// 8 クリップボードへの書き込み（OSC 5522）、9 クリップボードの読み取りの頼み、
    /// 10 ドラッグとドロップ（OSC 72）、11 ファイル転送（OSC 5113）、
    /// 12 プログラムの状態の記録の変化（OSC 7501）、255 この版の WASM が知らないイベント。
    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> u8 {
        let kind = match &self.event {
            Event::Bell => EventKind::Bell,
            Event::Title(_) => EventKind::Title,
            Event::IconName(_) => EventKind::IconName,
            Event::Osc { .. } => EventKind::Osc,
            Event::Notification(_) => EventKind::Notification,
            Event::NotificationClose { .. } => EventKind::NotificationClose,
            Event::NotificationQuery { .. } => EventKind::NotificationQuery,
            Event::NotificationAlive { .. } => EventKind::NotificationAlive,
            Event::ClipboardWrite(_) => EventKind::ClipboardWrite,
            Event::ClipboardRead { .. } => EventKind::ClipboardRead,
            Event::Dnd(_) => EventKind::Dnd,
            Event::FileTransfer(_) => EventKind::FileTransfer,
            Event::ProgramStatus(_) => EventKind::ProgramStatus,
            _ => EventKind::Unknown,
        };
        kind as u8
    }

    /// OSC の番号（種類が 3 のとき）。
    #[wasm_bindgen(getter)]
    pub fn ident(&self) -> u32 {
        match &self.event {
            Event::Osc { ident, .. } => *ident,
            _ => 0,
        }
    }

    /// 中身。種類が 1 か 2 なら題名・アイコン名（UTF-8）、3 なら OSC のバイト列。ほかの種類は空。
    #[wasm_bindgen(getter)]
    pub fn data(&self) -> Vec<u8> {
        match &self.event {
            Event::Title(s) | Event::IconName(s) => s.as_bytes().to_vec(),
            Event::Osc { data, .. } => data.clone(),
            _ => Vec::new(),
        }
    }
}

#[wasm_bindgen]
impl WasmTerminal {
    /// 次のイベントを取り出す。無ければ `undefined`。
    pub fn next_event(&mut self) -> Option<WasmEvent> {
        self.events.pop_front().map(|event| WasmEvent { event })
    }

    /// ホストが処理しないと決めたイベントに、既定の応答を返す（`Terminal::decline` と同じ）。
    /// クリップボードの書き込み・読み取り、ドロップのデータの頼み、ドラッグを始める求めは `EPERM`
    /// （OSC 52 の書き込みは返事無し、OSC 52 の読み取りは中身の無い返事）、ファイル転送の
    /// `send`・`receive` は `EPERM`、`cancel` は `CANCELED`。ほかのイベントには何もしない。
    /// イベントを取り出すだけでは答えないので、聞き手がいないときなどに明示して呼ぶ。
    pub fn decline(&mut self, event: &WasmEvent) {
        if let Some(reply) = event.event.unhandled_reply() {
            self.term.send_unhandled_reply(&reply);
        }
    }
}
