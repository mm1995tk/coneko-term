//! 入力。貼り付け。キーとマウスは子モジュールが持つ。

mod key_report;
mod mouse_report;

use wasm_bindgen::prelude::*;

use super::WasmTerminal;

#[wasm_bindgen]
impl WasmTerminal {
    /// 貼り付ける。`text` は UTF-8（正しくない並びは U+FFFD にする）。改行を CR にそろえ、
    /// bracketed paste（2004）が有効なら囲んで、返事と同じ出口に入れる。出口に何か入れたら `true`。
    ///
    /// 文字列でなくバイト列で受けるのは、wasm-bindgen の文字列の受け渡しが ASCII を 1 字ずつ写し、
    /// 長い貼り付けで `TextEncoder` より遅いため。
    pub fn paste(&mut self, text: &[u8]) -> bool {
        self.term.paste(&String::from_utf8_lossy(text))
    }
}
