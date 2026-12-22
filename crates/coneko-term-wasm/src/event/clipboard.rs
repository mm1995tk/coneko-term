//! クリップボード（OSC 5522）のイベントの中身の読み出し。

use coneko_term::clipboard::ClipboardLocation;
use wasm_bindgen::prelude::*;

use super::WasmEvent;

pub(super) fn location_code(l: ClipboardLocation) -> u8 {
    match l {
        ClipboardLocation::Clipboard => 0,
        ClipboardLocation::Primary => 1,
    }
}

#[wasm_bindgen]
impl WasmEvent {
    /// クリップボードの場所（種類が 8 か 9 のとき）。0 が主のクリップボード、1 が primary selection。
    #[wasm_bindgen(getter)]
    pub fn clipboard_location(&self) -> u8 {
        self.clipboard_location
    }
    /// 読み取りの頼みが種類の一覧（`.`）か（種類が 9 のとき）。
    #[wasm_bindgen(getter)]
    pub fn clipboard_list(&self) -> bool {
        self.clipboard_list
    }
    /// 書き込みの MIME の種類（種類が 8 のとき）か、読み取りで頼まれた MIME の種類（種類が 9 のとき）。
    #[wasm_bindgen(getter)]
    pub fn clipboard_mimes(&self) -> Vec<String> {
        self.clipboard_mimes.clone()
    }
    /// 書き込みの `index` 番目の MIME の種類のデータ（種類が 8 のとき）。
    pub fn clipboard_item_data(&self, index: usize) -> Vec<u8> {
        self.clipboard_data.get(index).cloned().unwrap_or_default()
    }
}
