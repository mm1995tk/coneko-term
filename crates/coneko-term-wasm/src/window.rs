//! ウィンドウ。ポインターの形（OSC 22）。題名とアイコン名は `crate::event` のイベントで渡す。

use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

#[wasm_bindgen]
impl WasmTerminal {
    /// OSC 22 で決まった、いまのポインターの形（CSS の `cursor` の値）。決まっていなければ空。
    pub fn pointer_shape(&self) -> Option<String> {
        self.term.pointer_shape().map(str::to_owned)
    }
}
