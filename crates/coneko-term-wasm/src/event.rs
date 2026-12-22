//! ホストへ渡すイベント（[`WasmEvent`]）。本体の [`Event`] を、種類の番号と、種類ごとの中身にする。
//! 中身の読み出しは、機能ごとの子モジュールが持つ。

mod clipboard;
mod dnd;
mod file_transfer;
mod notification;

use coneko_term::{Event, UnhandledReply};

use coneko_term::clipboard::ClipboardReadRequest;

use coneko_term::notification::Notification;
use wasm_bindgen::prelude::*;

use crate::terminal::shell::program_status_fields;
use clipboard::location_code;
use dnd::{dnd_payload, DndPayload};
use file_transfer::{ft_payload, FtPayload};

/// ターミナルが外へ知らせること 1 つ。`kind` は 0 が BEL、1 が題名、2 がアイコン名、3 が OSC、
/// 4 が通知（OSC 99）、5 が通知を閉じる求め、6 が通知の対応の問い合わせ（`p=?`）、
/// 7 が生きている通知の問い合わせ（`p=alive`）、8 がクリップボードへの書き込み（OSC 5522）、
/// 9 がクリップボードの読み取りの頼み、12 がプログラムの状態の記録の変化（OSC 7501）。5 から 7 は
/// `data` が `i=`（UTF-8、無ければ空）。8 と 9 は
/// `data` が `id`（UTF-8、無ければ空）。
#[wasm_bindgen]
pub struct WasmEvent {
    kind: u8,
    ident: u32,
    data: Vec<u8>,
    notification: Option<Notification>,
    clipboard_location: u8,
    clipboard_list: bool,
    clipboard_mimes: Vec<String>,
    clipboard_data: Vec<Vec<u8>>,
    dnd: DndPayload,
    ft: FtPayload,
    /// ホストが処理しないときの既定の応答（[`WasmTerminal::decline`](crate::WasmTerminal::decline)）。答えを待たないイベントは `None`。
    pub(crate) unhandled: Option<UnhandledReply>,
}

impl WasmEvent {
    fn new(kind: u8, ident: u32, data: Vec<u8>) -> WasmEvent {
        WasmEvent {
            kind,
            ident,
            data,
            notification: None,
            clipboard_location: 0,
            clipboard_list: false,
            clipboard_mimes: Vec::new(),
            clipboard_data: Vec::new(),
            dnd: DndPayload::default(),
            ft: FtPayload::default(),
            unhandled: None,
        }
    }
}

impl From<Event> for WasmEvent {
    fn from(e: Event) -> WasmEvent {
        let unhandled = e.unhandled_reply();
        let mut ev = match e {
            Event::Bell => WasmEvent::new(0, 0, Vec::new()),
            Event::Title(s) => WasmEvent::new(1, 0, s.into_bytes()),
            Event::IconName(s) => WasmEvent::new(2, 0, s.into_bytes()),
            Event::Osc { ident, data } => WasmEvent::new(3, ident, data),
            Event::Notification(n) => {
                let mut ev = WasmEvent::new(4, 0, Vec::new());
                ev.notification = Some(*n);
                ev
            }
            Event::NotificationClose { id } => WasmEvent::new(5, 0, id.into_bytes()),
            Event::NotificationQuery { id } => WasmEvent::new(6, 0, id.into_bytes()),
            Event::NotificationAlive { id } => WasmEvent::new(7, 0, id.into_bytes()),
            Event::ClipboardWrite(w) => {
                let w = *w;
                let mut ev = WasmEvent::new(8, 0, w.id.into_bytes());
                ev.clipboard_location = location_code(w.location);
                for item in w.items {
                    ev.clipboard_mimes.push(item.mime);
                    ev.clipboard_data.push(item.data);
                }
                ev
            }
            Event::ClipboardRead {
                id,
                location,
                request,
            } => {
                let mut ev = WasmEvent::new(9, 0, id.into_bytes());
                ev.clipboard_location = location_code(location);
                match request {
                    ClipboardReadRequest::Types => ev.clipboard_list = true,
                    ClipboardReadRequest::Mimes(m) => ev.clipboard_mimes = m,
                }
                ev
            }
            Event::FileTransfer(e) => match ft_payload(*e) {
                Some(ft) => {
                    let mut ev = WasmEvent::new(11, 0, Vec::new());
                    ev.ft = ft;
                    ev
                }
                None => WasmEvent::new(255, 0, Vec::new()),
            },
            Event::ProgramStatus(c) => {
                let c = *c;
                WasmEvent::new(
                    12,
                    0,
                    program_status_fields(&c.id, c.status.as_ref()).into_bytes(),
                )
            }
            Event::Dnd(d) => {
                let dnd = dnd_payload(*d);
                let mut ev = WasmEvent::new(if dnd.kind == 255 { 255 } else { 10 }, 0, Vec::new());
                ev.dnd = dnd;
                ev
            }
            _ => WasmEvent::new(255, 0, Vec::new()),
        };
        ev.unhandled = unhandled;
        ev
    }
}

#[wasm_bindgen]
impl WasmEvent {
    /// 種類（0 が BEL、1 が題名、2 がアイコン名、3 が登録した OSC、4 から 7 が通知）。
    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> u8 {
        self.kind
    }
    /// OSC の番号（種類が 3 のとき）。
    #[wasm_bindgen(getter)]
    pub fn ident(&self) -> u32 {
        self.ident
    }
    /// 中身（題名・アイコン名・OSC のバイト列。題名とアイコン名は UTF-8）。
    #[wasm_bindgen(getter)]
    pub fn data(&self) -> Vec<u8> {
        self.data.clone()
    }
}
