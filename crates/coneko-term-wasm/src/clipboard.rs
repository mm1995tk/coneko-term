//! クリップボード（OSC 5522）。書き込み・読み取りの頼みのイベントの中身の読み出しと、その答え。

use coneko_term::clipboard::{
    ClipboardItem, ClipboardLocation, ClipboardReadError, ClipboardReadRequest, ClipboardWriteError,
};
use coneko_term::Event;
use wasm_bindgen::prelude::*;

use crate::{WasmEvent, WasmTerminal};

/// クリップボードの場所（[`WasmEvent::clipboard_location`]）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmClipboardLocation {
    /// 主のクリップボード。
    Clipboard = 0,
    /// primary selection。
    Primary = 1,
}

#[wasm_bindgen]
impl WasmEvent {
    /// 頼みの `id`（無ければ空）。種類が `ClipboardWrite` か `ClipboardRead` のとき。
    #[wasm_bindgen(getter)]
    pub fn clipboard_id(&self) -> String {
        match &self.event {
            Event::ClipboardWrite(w) => w.id.clone(),
            Event::ClipboardRead { id, .. } => id.clone(),
            _ => String::new(),
        }
    }
    /// クリップボードの場所（種類が `ClipboardWrite` か `ClipboardRead` のとき。ほかの種類では `Clipboard`）。
    #[wasm_bindgen(getter)]
    pub fn clipboard_location(&self) -> WasmClipboardLocation {
        let location = match &self.event {
            Event::ClipboardWrite(w) => w.location,
            Event::ClipboardRead { location, .. } => *location,
            _ => return WasmClipboardLocation::Clipboard,
        };
        match location {
            ClipboardLocation::Clipboard => WasmClipboardLocation::Clipboard,
            ClipboardLocation::Primary => WasmClipboardLocation::Primary,
        }
    }
    /// 読み取りの頼みが種類の一覧（`.`）か（種類が `ClipboardRead` のとき）。
    #[wasm_bindgen(getter)]
    pub fn clipboard_list(&self) -> bool {
        matches!(
            &self.event,
            Event::ClipboardRead {
                request: ClipboardReadRequest::Types,
                ..
            }
        )
    }
    /// 書き込みの MIME の種類（種類が `ClipboardWrite` のとき）か、読み取りで頼まれた MIME の種類（種類が `ClipboardRead` のとき）。
    #[wasm_bindgen(getter)]
    pub fn clipboard_mimes(&self) -> Vec<String> {
        match &self.event {
            Event::ClipboardWrite(w) => w.items.iter().map(|i| i.mime.clone()).collect(),
            Event::ClipboardRead {
                request: ClipboardReadRequest::Mimes(m),
                ..
            } => m.clone(),
            _ => Vec::new(),
        }
    }
    /// 書き込みの `index` 番目の MIME の種類のデータ（種類が `ClipboardWrite` のとき）。
    pub fn clipboard_item_data(&self, index: usize) -> Vec<u8> {
        match &self.event {
            Event::ClipboardWrite(w) => w
                .items
                .get(index)
                .map(|i| i.data.clone())
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }
}

#[wasm_bindgen]
impl WasmTerminal {
    /// クリップボードへの書き込み（種類が `ClipboardWrite` のイベント）に答える。`status` は `DONE`（成功）か、
    /// `EIO`・`EINVAL`・`ENOSYS`・`EPERM`・`EBUSY`・`EFBIG`。知らない値は `EIO`。
    pub fn clipboard_write_reply(&mut self, id: &str, status: &str) {
        let result = match status {
            "DONE" => Ok(()),
            _ => Err(ClipboardWriteError::from_code(status).unwrap_or(ClipboardWriteError::Eio)),
        };
        self.term.clipboard_write_reply(id, result);
    }

    /// 読み取りの頼み（種類が `ClipboardRead` のイベント）の種類の一覧（`.`）に答える。
    pub fn clipboard_read_reply_types(&mut self, id: &str, mimes: Vec<String>) {
        self.term.clipboard_read_reply_types(id, &mimes);
    }

    /// 読み取りの答えに入れるデータを 1 つ足す。`clipboard_read_reply_data` が送って空にする。
    pub fn clipboard_reply_item(&mut self, mime: String, data: Vec<u8>) {
        self.clipboard_reply_items
            .push(ClipboardItem { mime, data });
    }

    /// 読み取りの頼みのデータに、`clipboard_reply_item` で足したものを答える。足していなければ、データの無い `OK` と `DONE` だけを返す。
    pub fn clipboard_read_reply_data(&mut self, id: &str) {
        let items = std::mem::take(&mut self.clipboard_reply_items);
        self.term.clipboard_read_reply_data(id, &items);
    }

    /// 読み取りの頼みを断る。`error` は `ENOSYS`・`EPERM`・`EBUSY`。知らない値は `EPERM`。
    pub fn clipboard_read_reply_error(&mut self, id: &str, error: &str) {
        self.clipboard_reply_items.clear();
        let e = ClipboardReadError::from_code(error).unwrap_or(ClipboardReadError::Eperm);
        self.term.clipboard_read_reply_error(id, e);
    }
}
