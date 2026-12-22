//! クリップボード（OSC 5522）の書き込み・読み取りの頼みへの答え。

use coneko_term::clipboard::{ClipboardItem, ClipboardReadError, ClipboardWriteError};
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

#[wasm_bindgen]
impl WasmTerminal {
    /// クリップボードへの書き込み（種類が 8 のイベント）に答える。`status` は `DONE`（成功）か、
    /// `EIO`・`EINVAL`・`ENOSYS`・`EPERM`・`EBUSY`・`EFBIG`。知らない値は `EIO`。
    pub fn clipboard_write_reply(&mut self, id: &str, status: &str) {
        let result = match status {
            "DONE" => Ok(()),
            "EINVAL" => Err(ClipboardWriteError::Einval),
            "ENOSYS" => Err(ClipboardWriteError::Enosys),
            "EPERM" => Err(ClipboardWriteError::Eperm),
            "EBUSY" => Err(ClipboardWriteError::Ebusy),
            "EFBIG" => Err(ClipboardWriteError::Efbig),
            _ => Err(ClipboardWriteError::Eio),
        };
        self.term.clipboard_write_reply(id, result);
    }

    /// 読み取りの頼み（種類が 9 のイベント）の種類の一覧（`.`）に答える。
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
        let e = match error {
            "ENOSYS" => ClipboardReadError::Enosys,
            "EBUSY" => ClipboardReadError::Ebusy,
            _ => ClipboardReadError::Eperm,
        };
        self.term.clipboard_read_reply_error(id, e);
    }
}
