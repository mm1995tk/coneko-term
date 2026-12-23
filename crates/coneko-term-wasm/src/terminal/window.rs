//! ウィンドウ。通知（OSC 99）への答えと、ポインターの形（OSC 22）。

use coneko_term::notification::NotificationSupport;
use wasm_bindgen::prelude::*;

use super::WasmTerminal;

#[wasm_bindgen]
impl WasmTerminal {
    /// 通知が押されたことを返す。`button` は 0 なら通知そのもの、1 以上ならボタンの番号。
    pub fn notification_activated(&mut self, id: &str, button: u32) {
        self.term
            .notification_activated(id, (button > 0).then_some(button));
    }

    /// 通知が閉じられたことを返す。
    pub fn notification_closed(&mut self, id: &str) {
        self.term.notification_closed(id);
    }

    /// `p=?` の問い合わせに答える。
    #[allow(clippy::too_many_arguments)] // JS から引数を並べて呼ぶ wasm-bindgen の境目なので、構造体にまとめない
    pub fn notification_query_reply(
        &mut self,
        id: &str,
        actions: Vec<String>,
        when: Vec<String>,
        payloads: Vec<String>,
        urgencies: Vec<u8>,
        close_report: bool,
        timeout: bool,
        sounds: Vec<String>,
        types: Vec<String>,
    ) {
        self.term.notification_query_reply(
            id,
            &NotificationSupport {
                actions,
                when,
                payloads,
                urgencies,
                close_report,
                timeout,
                sounds,
                types,
            },
        );
    }

    /// `p=alive` の問い合わせに答える。
    pub fn notification_alive_reply(&mut self, id: &str, ids: Vec<String>) {
        self.term.notification_alive_reply(id, &ids);
    }

    /// OSC 22 で決まった、いまのポインターの形（CSS の `cursor` の値）。決まっていなければ空。
    pub fn pointer_shape(&self) -> Option<String> {
        self.term.pointer_shape().map(str::to_owned)
    }
}
