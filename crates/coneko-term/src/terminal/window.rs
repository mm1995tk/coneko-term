//! 窓に関わる知らせ: 題名とアイコンの名前（OSC 0・1・2）・マウスポインターの形（OSC 22）・
//! デスクトップの通知（OSC 99）。
//!
//! 題名とポインターの形は、各機能のファイルが、1 つの OSC の読み方と返答のバイト列、実行をまとめて持つ。題名を
//! イベントにすること、ポインターの形を積み重ねて今の形を決めることをする。通知は、読み方と組み立ては機能
//! （[`crate::protocols::notification`]）が持ち、ここは、組み立てた結果をイベントにすること（[`notification_osc`]）と、呼ぶ側の
//! 答え（押された・閉じた・問い合わせ）を出口に入れる公開 API を持つ。窓の題名を変えること、ポインターを描くこと、
//! OS の通知を出すことは呼ぶ側がする。
//!
//! 状態は端末本体の [`State`](super::state::State) が持つ（`pointer_shapes`・`notifications`）。題名は
//! 状態を持たない。
//!
//! - [`title`] は、OSC 0・1・2 の読み取りと実行。
//! - [`pointer_shape`] は、OSC 22 の読み書き、主画面と代替画面の形の積み重ねと、その公開 API。

pub(super) mod pointer_shape;
pub(super) mod title;

use super::outbox::Outbox;
use super::{Event, Terminal};
use crate::protocols::notification::{self, NotificationSupport, Notifications, Output, Reply};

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

// ---- 呼ぶ側の API（通知への答え）----

impl Terminal {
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
