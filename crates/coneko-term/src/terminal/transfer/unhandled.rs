//! ホストが処理しない要求への既定の応答。
//!
//! クリップボード（OSC 52・OSC 5522）・drag and drop（OSC 72）・ファイル転送（OSC 5113）の要求の
//! うち、答えを待つものに、ホストが「処理しない」と決めたときの答えを返す。ホストが聞き手を持たない
//! ときなどに、明示して呼ぶ。イベントを取り出すだけでは何も返さない（ホストが自分で答える場合や、
//! あとで答える場合に、二重に返さないため）。
//!
//! 返す答えは、既存の答えの関数（`clipboard_*_reply`・`drop_error_reply`・`drag_error`・
//! `file_transfer_*`）を通すので、返事の形・宛先（OSC 52 か 5522 か）・quiet の扱いはそれらと同じ。
//! OS のクリップボードやドラッグ、ファイルには触れない。
//!
//! | 要求 | 既定の答え |
//! | --- | --- |
//! | OSC 5522 の書き込み | `status=EPERM` |
//! | OSC 52 の書き込み | 無し（OSC 52 の書き込みには返事が無い） |
//! | OSC 5522 の読み取り | `status=EPERM` |
//! | OSC 52 の読み取り | 中身の無い返事（`OSC 52 ; Pc ;`） |
//! | ドロップのデータの頼み | `t=R`（`EPERM`）。ディレクトリを閉じる知らせ（`dirClose`）には答えない |
//! | ドラッグを始める求め | `t=E`（`EPERM`）。ドラッグの状態は捨てる |
//! | ファイル転送の `send`・`receive` | `status=EPERM`（quiet に従う） |
//! | ファイル転送の `cancel` | `status=CANCELED`（quiet に従う） |
//!
//! ほかのイベント（通知、題名、`ac=file`・`ac=data` など）には既定の答えが無い。

use super::clipboard::{ClipboardReadError, ClipboardWriteError};
use super::dnd::{DndError, DndEvent, DropRequest};
use super::file_transfer::FileTransferEvent;
use crate::terminal::{Event, Terminal};

/// ホストが処理しない要求に返す、既定の応答。[`Event::unhandled_reply`] で作り、
/// [`Terminal::send_unhandled_reply`] で返す。イベントの中身（書き込むデータなど）を持たないので、
/// イベントを手放したあとでも答えられる。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnhandledReply {
    /// クリップボードへの書き込みを `EPERM` で断る。OSC 52 の書き込みには何も返さない。
    ClipboardWrite {
        /// 書き込みの `id`。
        id: String,
    },
    /// クリップボードの読み取りを `EPERM` で断る。OSC 52 の読み取りには中身の無い返事をする。
    ClipboardRead {
        /// 読み取りの `id`。
        id: String,
    },
    /// ドロップのデータの頼みを `EPERM` で断る。`dirClose` は含まない（答えが要らない）。
    Drop(DropRequest),
    /// ドラッグを始める求めを `EPERM` で断る。
    DragStart,
    /// ファイル転送のセッションの始まり（`send`・`receive`）を `EPERM` で断る。
    FileTransferRefuse {
        /// セッションの `id`。
        id: String,
    },
    /// ファイル転送の取り消し（`cancel`）に `CANCELED` で答える。
    FileTransferCanceled {
        /// セッションの `id`。
        id: String,
    },
}

impl Event {
    /// ホストがこのイベントを処理しないときの既定の応答。答えを待たないイベントは `None`。
    pub fn unhandled_reply(&self) -> Option<UnhandledReply> {
        Some(match self {
            Event::ClipboardWrite(w) => UnhandledReply::ClipboardWrite { id: w.id.clone() },
            Event::ClipboardRead { id, .. } => UnhandledReply::ClipboardRead { id: id.clone() },
            Event::Dnd(e) => match e.as_ref() {
                DndEvent::DropRequest(DropRequest::DirClose { .. }) => return None,
                DndEvent::DropRequest(r) => UnhandledReply::Drop(*r),
                DndEvent::DragStart(_) => UnhandledReply::DragStart,
                _ => return None,
            },
            Event::FileTransfer(e) => match e.as_ref() {
                FileTransferEvent::Send(s) | FileTransferEvent::Receive(s) => {
                    UnhandledReply::FileTransferRefuse { id: s.id.clone() }
                }
                FileTransferEvent::Cancel { id } => {
                    UnhandledReply::FileTransferCanceled { id: id.clone() }
                }
                _ => return None,
            },
            _ => return None,
        })
    }
}

impl Terminal {
    /// ホストが処理しないと決めたイベントに、既定の応答を返す（[`Event::unhandled_reply`]）。
    /// 答えを待たないイベントには何もしない。ホストが自分で答えたイベントには呼ばないこと
    /// （呼ぶと二重に答える）。
    pub fn decline(&mut self, event: &Event) {
        if let Some(reply) = event.unhandled_reply() {
            self.send_unhandled_reply(&reply);
        }
    }

    /// 既定の応答を返す。PTY へ送るバイト列は [`Terminal::take_output`] で取り出す。
    pub fn send_unhandled_reply(&mut self, reply: &UnhandledReply) {
        match reply {
            UnhandledReply::ClipboardWrite { id } => {
                self.clipboard_write_reply(id, Err(ClipboardWriteError::Eperm))
            }
            UnhandledReply::ClipboardRead { id } => {
                self.clipboard_read_reply_error(id, ClipboardReadError::Eperm)
            }
            UnhandledReply::Drop(r) => self.drop_error_reply(r, DndError::Eperm, ""),
            UnhandledReply::DragStart => {
                self.drag_error(DndError::Eperm, "");
            }
            UnhandledReply::FileTransferRefuse { id } => self.file_transfer_refuse(id),
            UnhandledReply::FileTransferCanceled { id } => self.file_transfer_canceled(id),
        }
    }
}
