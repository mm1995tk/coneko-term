//! デスクトップ（呼ぶ側の窓と OS）への知らせのつなぎ: 題名とアイコンの名前（OSC 0・1・2）・マウスポインターの形
//! （OSC 22）・デスクトップの通知（OSC 99）。
//!
//! 読み方と実行は機能（[`crate::protocols::window`] の `title`・`pointer_shape`、[`crate::protocols::notification`]）が
//! 持つ。ここは、機能が返した結果をイベントにすること（[`title_osc`]・[`notification_osc`]）と、ポインターの今の形を
//! 読む公開 API、呼ぶ側の答え（押された・閉じた・問い合わせ）を出口に入れる公開 API を持つ。窓の題名を変える
//! こと、ポインターを描くこと、OS の通知を出すことは呼ぶ側がする。
//!
//! 状態は端末本体の [`State`](super::state::State) が持つ（`pointer_shapes`・`notifications`）。題名は
//! 状態を持たない。

use super::outbox::Outbox;
use super::{Event, Terminal};
use crate::protocols::notification::{self, NotificationSupport, Notifications, Output, Reply};
use crate::protocols::window::title;

/// OSC 0・1・2。変わった名前を、アイコンの名前・窓の題名の順にイベントにする。
pub(super) fn title_osc(outbox: &mut Outbox, command: title::Command<'_>) {
    let Some(changed) = title::apply(command) else {
        return;
    };
    if let Some(name) = changed.icon_name {
        outbox.push_event(Event::IconName(name));
    }
    if let Some(name) = changed.window_title {
        outbox.push_event(Event::Title(name));
    }
}

/// OSC 99。通知の組み立ての結果（そろった通知と、閉じる・問い合わせの頼み）をイベントにする。
pub(super) fn notification_osc(
    notifications: &mut Notifications,
    outbox: &mut Outbox,
    command: notification::Command<'_>,
) {
    let ev = match notifications.apply(command) {
        Some(Output::Notification(n)) => Event::Notification(n),
        Some(Output::Close(id)) => Event::NotificationClose { id },
        Some(Output::Query(id)) => Event::NotificationQuery { id },
        Some(Output::Alive(id)) => Event::NotificationAlive { id },
        None => return,
    };
    outbox.push_event(ev);
}

// ---- 呼ぶ側の API（ポインターの形・通知への答え）----

impl Terminal {
    /// OSC 22 で決まった、いまのポインターの形（CSS の `cursor` の値）。今の画面のもので、
    /// 決まっていなければ `None`（形は呼ぶ側の自由）。
    pub fn pointer_shape(&self) -> Option<&'static str> {
        self.state
            .pointer_shapes
            .current(self.state.screen.is_alt_screen())
    }

    /// 通知（OSC 99）が押されたことを、アプリケーションへ返す。`button` はボタンの番号（1 始まり）。
    /// 通知の `a` に `report` があるときだけ送ること。`i=` の無い通知には `i=0` で返す（仕様）。
    pub fn notification_activated(&mut self, id: &str, button: Option<u32>) {
        self.send_notification_reply(Reply::Activated { id, button });
    }

    /// 通知が閉じられたことを、アプリケーションへ返す。通知の `c=1` のときだけ送ること。
    pub fn notification_closed(&mut self, id: &str) {
        self.send_notification_reply(Reply::Closed { id });
    }

    /// `p=?` の問い合わせ（[`Event::NotificationQuery`]）に答える。
    pub fn notification_query_reply(&mut self, id: &str, support: &NotificationSupport) {
        self.send_notification_reply(Reply::Query { id, support });
    }

    /// `p=alive` の問い合わせ（[`Event::NotificationAlive`]）に答える。`ids` は生きている通知の `i=`。
    pub fn notification_alive_reply(&mut self, id: &str, ids: &[String]) {
        self.send_notification_reply(Reply::Alive { id, ids });
    }

    /// 呼ぶ側の答えを出口に入れる（返答の残り枠は見ない）。
    fn send_notification_reply(&mut self, reply: Reply<'_>) {
        self.state.outbox.send_with(|out| reply.write(out));
    }
}
