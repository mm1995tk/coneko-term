//! 通知（OSC 99）。通知のイベントの中身の読み出しと、ホストからの答え。

use coneko_term::notification::{Notification, NotificationSupport, When};
use coneko_term::Event;
use wasm_bindgen::prelude::*;

use crate::{WasmEvent, WasmTerminal};

/// いつ通知を出すか（[`WasmEvent::notification_when`]）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmNotificationWhen {
    /// いつでも（`always`）。
    Always = 0,
    /// ウィンドウがフォーカスされていないとき（`unfocused`）。
    Unfocused = 1,
    /// ウィンドウが見えていないとき（`invisible`）。
    Invisible = 2,
}

impl WasmEvent {
    fn with_notification<T: Default>(&self, f: impl FnOnce(&Notification) -> T) -> T {
        match &self.event {
            Event::Notification(n) => f(n),
            _ => T::default(),
        }
    }
}

#[wasm_bindgen]
impl WasmEvent {
    /// 通知の `i=`（無ければ空）。種類が `Notification`・`NotificationClose`・`NotificationQuery`・`NotificationAlive` のとき。
    #[wasm_bindgen(getter)]
    pub fn notification_id(&self) -> String {
        match &self.event {
            Event::Notification(n) => n.id.clone(),
            Event::NotificationClose { id }
            | Event::NotificationQuery { id }
            | Event::NotificationAlive { id } => id.clone(),
            _ => String::new(),
        }
    }
    /// 通知の題名。種類が `Notification` のとき。以降の `notification_*` も同じ。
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
    /// いつ出すか（`o`）。種類が `Notification` でなければ `Always`。
    #[wasm_bindgen(getter)]
    pub fn notification_when(&self) -> WasmNotificationWhen {
        match &self.event {
            Event::Notification(n) => match n.when {
                When::Always => WasmNotificationWhen::Always,
                When::Unfocused => WasmNotificationWhen::Unfocused,
                When::Invisible => WasmNotificationWhen::Invisible,
            },
            _ => WasmNotificationWhen::Always,
        }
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
        self.with_notification(|n| n.app_name.clone())
    }
    /// 音（`s`）。無ければ `undefined`。
    #[wasm_bindgen(getter)]
    pub fn notification_sound(&self) -> Option<String> {
        self.with_notification(|n| n.sound.clone())
    }
    /// アイコンの画像の ID（`g`）。無ければ `undefined`。
    #[wasm_bindgen(getter)]
    pub fn notification_icon_cache_id(&self) -> Option<String> {
        self.with_notification(|n| n.icon_cache_id.clone())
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

    /// `p=?` の問い合わせ（種類が `NotificationQuery` のイベント）に答える。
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

    /// `p=alive` の問い合わせ（種類が `NotificationAlive` のイベント）に答える。
    pub fn notification_alive_reply(&mut self, id: &str, ids: Vec<String>) {
        self.term.notification_alive_reply(id, &ids);
    }
}
