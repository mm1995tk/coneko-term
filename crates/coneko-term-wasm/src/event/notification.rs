//! 通知（OSC 99）のイベントの中身の読み出し。

use coneko_term::notification::{Notification, When};
use wasm_bindgen::prelude::*;

use super::WasmEvent;

impl WasmEvent {
    fn with_notification<T: Default>(&self, f: impl FnOnce(&Notification) -> T) -> T {
        self.notification.as_ref().map(f).unwrap_or_default()
    }
}

#[wasm_bindgen]
impl WasmEvent {
    /// 通知の `i=`（無ければ空）。種類が 4 のとき。以降の `notification_*` も同じ。
    #[wasm_bindgen(getter)]
    pub fn notification_id(&self) -> String {
        self.with_notification(|n| n.id.clone())
    }
    /// 通知の題名。
    #[wasm_bindgen(getter)]
    pub fn notification_title(&self) -> String {
        self.with_notification(|n| n.title.clone())
    }
    /// 通知の本文。
    #[wasm_bindgen(getter)]
    pub fn notification_body(&self) -> String {
        self.with_notification(|n| n.body.clone())
    }
    /// 緊急度（`u`）。指定が無ければ -1。
    #[wasm_bindgen(getter)]
    pub fn notification_urgency(&self) -> i32 {
        self.with_notification(|n| n.urgency.map_or(-1, i32::from))
    }
    /// 押されたときの動き（`a`）。ビット 0 が focus、ビット 1 が report。
    #[wasm_bindgen(getter)]
    pub fn notification_actions(&self) -> u8 {
        self.with_notification(|n| n.actions.focus as u8 | (n.actions.report as u8) << 1)
    }
    /// いつ出すか（`o`）。0 always、1 unfocused、2 invisible。
    #[wasm_bindgen(getter)]
    pub fn notification_when(&self) -> u8 {
        self.with_notification(|n| match n.when {
            When::Unfocused => 1,
            When::Invisible => 2,
            _ => 0,
        })
    }
    /// 閉じられたときに知らせるか（`c=1`）。
    #[wasm_bindgen(getter)]
    pub fn notification_report_close(&self) -> bool {
        self.with_notification(|n| n.report_close)
    }
    /// 消えるまでの時間（`w`、ミリ秒）。指定が無ければ -2。
    #[wasm_bindgen(getter)]
    pub fn notification_timeout(&self) -> i32 {
        self.with_notification(|n| n.timeout.unwrap_or(-2))
    }
    /// アプリケーションの名前（`f`）。無ければ `undefined`。
    #[wasm_bindgen(getter)]
    pub fn notification_app_name(&self) -> Option<String> {
        self.notification.as_ref().and_then(|n| n.app_name.clone())
    }
    /// 音（`s`）。無ければ `undefined`。
    #[wasm_bindgen(getter)]
    pub fn notification_sound(&self) -> Option<String> {
        self.notification.as_ref().and_then(|n| n.sound.clone())
    }
    /// アイコンの画像の ID（`g`）。無ければ `undefined`。
    #[wasm_bindgen(getter)]
    pub fn notification_icon_cache_id(&self) -> Option<String> {
        self.notification
            .as_ref()
            .and_then(|n| n.icon_cache_id.clone())
    }
    /// 通知の種類（`t`）。
    #[wasm_bindgen(getter)]
    pub fn notification_types(&self) -> Vec<String> {
        self.with_notification(|n| n.types.clone())
    }
    /// アイコンの名前（`n`）。
    #[wasm_bindgen(getter)]
    pub fn notification_icon_names(&self) -> Vec<String> {
        self.with_notification(|n| n.icon_names.clone())
    }
    /// ボタンの文字（`p=buttons`）。
    #[wasm_bindgen(getter)]
    pub fn notification_buttons(&self) -> Vec<String> {
        self.with_notification(|n| n.buttons.clone())
    }
}
