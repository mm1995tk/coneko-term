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

/// イベントの種類（[`WasmEvent::kind`]）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmEventKind {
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
    /// 種類。中身は種類ごとのメソッドで読む（[`WasmEventKind`] の説明を参照）。
    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> WasmEventKind {
        match &self.event {
            Event::Bell => WasmEventKind::Bell,
            Event::Title(_) => WasmEventKind::Title,
            Event::IconName(_) => WasmEventKind::IconName,
            Event::Osc { .. } => WasmEventKind::Osc,
            Event::Notification(_) => WasmEventKind::Notification,
            Event::NotificationClose { .. } => WasmEventKind::NotificationClose,
            Event::NotificationQuery { .. } => WasmEventKind::NotificationQuery,
            Event::NotificationAlive { .. } => WasmEventKind::NotificationAlive,
            Event::ClipboardWrite(_) => WasmEventKind::ClipboardWrite,
            Event::ClipboardRead { .. } => WasmEventKind::ClipboardRead,
            Event::Dnd(_) => WasmEventKind::Dnd,
            Event::FileTransfer(_) => WasmEventKind::FileTransfer,
            Event::ProgramStatus(_) => WasmEventKind::ProgramStatus,
            _ => WasmEventKind::Unknown,
        }
    }

    /// OSC の番号（種類が `Osc` のとき）。
    #[wasm_bindgen(getter)]
    pub fn ident(&self) -> u32 {
        match &self.event {
            Event::Osc { ident, .. } => *ident,
            _ => 0,
        }
    }

    /// 中身。種類が `Title`・`IconName` なら題名・アイコン名（UTF-8）、`Osc` なら OSC のバイト列。
    /// ほかの種類は空。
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
    /// まだ取り出していないイベントがあるか。
    pub fn has_event(&self) -> bool {
        !self.events.is_empty()
    }

    /// 次のイベントを取り出す。無ければ `undefined`。ホストの答えで起きたイベント（ドロップの頼みにエラーで答えたときの
    /// `DropFinished` など）も含む。
    pub fn next_event(&mut self) -> Option<WasmEvent> {
        self.events.extend(self.term.take_events());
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
