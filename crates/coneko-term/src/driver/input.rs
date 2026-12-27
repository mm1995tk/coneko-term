//! アプリからの入力（キー・マウス・ホイール・貼り付け・フォーカス・大きさ・ホストの答えなど）を、命令（[`Input`]）に
//! する所。PTY からの入力を命令（`decode.rs` の `Command`）にするのと同じ形で、[`Terminal`](super::Terminal) の
//! 公開のメソッドは、命令を作って `Terminal::input`（`dispatch.rs`）に渡すだけにしてある。命令を機能に当てて、
//! 出力を出口に入れるのは振り分け（`dispatch.rs`）がする。ここは実行しない。
//!
//! 命令の項目は中身で名前を付け、機能が自分の入力・答えの型を持つものはそれを包む（クリップボードの
//! [`clipboard::Answer`]、drag and drop の [`dnd::Answer`]、ファイル転送の [`file_transfer::Reply`]、通知の
//! [`notification::Reply`]）。
//!
//! # ホストが処理しない要求への既定の応答
//!
//! クリップボード（OSC 52・OSC 5522）・drag and drop（OSC 72）・ファイル転送（OSC 5113）の要求の
//! うち、答えを待つものに、ホストが「処理しない」と決めたときの答えを返す（[`UnhandledReply`]、
//! [`Terminal::decline`](super::Terminal::decline)）。ホストが聞き手を持たないときなどに、明示して呼ぶ。
//! イベントを取り出すだけでは何も返さない（ホストが自分で答える場合や、あとで答える場合に、二重に返さないため）。
//!
//! 既定の応答は、3 つの機能にまたがるので入出力の係（ここ）が持ち、各機能の答えの命令（`clipboard_*_reply`・`drop_error_reply`・
//! `drag_error`・`file_transfer_*` と同じもの）に変えて当てる（[`UnhandledReply::input`]）。そのため返事の形・
//! 宛先（OSC 52 か 5522 か）・quiet の扱いはそれらと同じ。OS のクリップボードやドラッグ、ファイルには触れない。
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

use super::Event;
use crate::semantics::external::clipboard::{self, ClipboardReadError, ClipboardWriteError};
use crate::semantics::external::color::Theme;
use crate::semantics::external::dnd::{self, DndError, DndEvent, DropRequest, DropRequestKind};
use crate::semantics::external::file_transfer::{self, FileTransferEvent};
use crate::semantics::external::notification;
use crate::semantics::input::keyboard::KeyEvent;
use crate::semantics::input::mouse::MouseEvent;

/// アプリからの入力 1 つ。どれも `Terminal` の公開のメソッド 1 つに当たる（項目の説明に、そのメソッドを書く）。
pub(super) enum Input<'a> {
    /// キー入力（`report_key`）。
    Key(&'a KeyEvent<'a>),
    /// マウスのイベント（`report_mouse`）。
    Mouse(&'a MouseEvent),
    /// マウスが窓から出た（`report_mouse_leave`）。
    MouseLeave,
    /// ホイールの操作を `count` 回分（`report_wheel`）。
    Wheel {
        /// ホイールのボタン（`action` は見ない）。
        event: &'a MouseEvent,
        /// 回数（行か列の数）。
        count: usize,
    },
    /// 貼り付け（`paste`）。
    Paste(&'a str),
    /// アプリが作ったバイト列（`queue_output`）。
    Bytes(&'a [u8]),
    /// 窓がフォーカスを得た（真）・失った（偽）（`set_focus`）。
    Focus(bool),
    /// 大きさ（`resize`）。
    Resize {
        /// 行数。
        rows: usize,
        /// 列数。
        cols: usize,
    },
    /// 初期状態へ戻す（`reset`）。
    Reset,
    /// OSC の番号を呼ぶ側で拾う（`register_osc`）。
    RegisterOsc(u32),
    /// OSC の番号の登録を外す（`unregister_osc`）。
    UnregisterOsc(u32),
    /// 色の既定になるテーマ（`set_theme`）。
    Theme(Theme),
    /// カーソルが点滅するかの既定（`set_default_cursor_blinking`）。
    CursorBlinking(bool),
    /// プロセスが終わった（`program_status_drop_running`）。
    ProgramExited,
    /// キーを押した（`program_status_key_pressed`）。
    KeyPressed,
    /// 画像の合計の大きさの上限（`set_image_quota`）。
    ImageQuota(usize),
    /// セルの大きさ（`set_cell_size`）。
    CellSize {
        /// 幅（画素）。
        width: u32,
        /// 高さ（画素）。
        height: u32,
    },
    /// 画像のアニメーションを次のコマへ（`animation_step`）。画像の ID。
    AnimationStep(u32),
    /// クリップボードの頼みへの答え（`clipboard_*`）。
    Clipboard(clipboard::Answer<'a>),
    /// drag and drop の働きかけ（`drop_*`・`drag_*`）。
    Dnd(dnd::Answer<'a>),
    /// ファイル転送の命令への答え（`file_transfer_*`）。
    FileTransfer(file_transfer::Reply<'a>),
    /// 通知への答え（`notification_*`）。
    Notification(notification::Reply<'a>),
    /// ホストが処理しないと決めたイベント（`decline`）。
    Decline(&'a Event),
    /// 既定の応答（`send_unhandled_reply`）。
    Unhandled(&'a UnhandledReply),
}

// ---- ホストが処理しない要求への既定の応答 ----

/// ホストが処理しない要求に返す、既定の応答。[`Event::unhandled_reply`] で作り、
/// [`Terminal::send_unhandled_reply`](crate::Terminal::send_unhandled_reply) で返す。イベントの中身（書き込むデータなど）を持たないので、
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
    DragStart {
        /// どのドラッグか（[`DragOffer::drag`](dnd::DragOffer::drag)）。
        drag: u32,
    },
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
    /// 呼ぶ側が PTY へ答えを返しうる要求か。登録した OSC は、中身を呼ぶ側しか読めないので、要求とみなす。
    pub(super) fn awaits_answer(&self) -> bool {
        match self {
            Event::NotificationQuery { .. }
            | Event::NotificationAlive { .. }
            | Event::ClipboardWrite(_)
            | Event::ClipboardRead { .. }
            | Event::Osc { .. } => true,
            Event::Dnd(e) => {
                matches!(
                    e.as_ref(),
                    DndEvent::DropRequest(_) | DndEvent::DragStart(_)
                )
            }
            Event::FileTransfer(e) => !matches!(e.as_ref(), FileTransferEvent::Finish { .. }),
            Event::Bell
            | Event::Title(_)
            | Event::IconName(_)
            | Event::Notification(_)
            | Event::NotificationClose { .. }
            | Event::ProgramStatus(_) => false,
        }
    }

    /// ホストがこのイベントを処理しないときの既定の応答。答えを待たないイベントは `None`。
    pub fn unhandled_reply(&self) -> Option<UnhandledReply> {
        Some(match self {
            Event::ClipboardWrite(w) => UnhandledReply::ClipboardWrite { id: w.id.clone() },
            Event::ClipboardRead { id, .. } => UnhandledReply::ClipboardRead { id: id.clone() },
            Event::Dnd(e) => match e.as_ref() {
                DndEvent::DropRequest(DropRequest {
                    kind: DropRequestKind::DirClose { .. },
                    ..
                }) => return None,
                DndEvent::DropRequest(r) => UnhandledReply::Drop(*r),
                DndEvent::DragStart(o) => UnhandledReply::DragStart { drag: o.drag },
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

impl UnhandledReply {
    /// 既定の応答を、機能の答えの命令にする。
    pub(super) fn input(&self) -> Input<'_> {
        match self {
            UnhandledReply::ClipboardWrite { id } => Input::Clipboard(clipboard::Answer::Write {
                id,
                result: Err(ClipboardWriteError::Eperm),
            }),
            UnhandledReply::ClipboardRead { id } => {
                Input::Clipboard(clipboard::Answer::ReadError {
                    id,
                    error: ClipboardReadError::Eperm,
                })
            }
            UnhandledReply::Drop(request) => Input::Dnd(dnd::Answer::DropError {
                request,
                error: DndError::Eperm,
                description: "",
            }),
            UnhandledReply::DragStart { drag } => Input::Dnd(dnd::Answer::Drag {
                drag: *drag,
                report: dnd::DragReport::Error {
                    error: DndError::Eperm,
                    description: "",
                },
            }),
            UnhandledReply::FileTransferRefuse { id } => {
                Input::FileTransfer(file_transfer::Reply::refuse(id))
            }
            UnhandledReply::FileTransferCanceled { id } => {
                Input::FileTransfer(file_transfer::Reply::canceled(id))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! アプリからの入力を、[`Terminal`] の公開のメソッドから通すテスト。マウスが窓から出たことの報告と、
    //! 貼り付け。ほかの置き場所: マウスの報告の書き方は `crate::semantics::input::mouse`、ホイールは
    //! `tests/wheel_report.rs`、貼り付けの書き出しは `crate::semantics::input::paste`、ファイル転送の答えは
    //! `tests/terminal/dnd_file_transfer.rs`、自動の返事と呼ぶ側の出力の区別は `src/driver/outbox.rs` のテスト。

    use crate::driver::*;
    use crate::semantics::input::mouse::{MouseAction, MouseButton, MouseEvent};

    fn term() -> Terminal {
        Terminal::new(3, 10)
    }

    fn w(t: &mut Terminal, s: &str) {
        t.write(s.as_bytes());
    }

    fn out(t: &mut Terminal) -> String {
        String::from_utf8(t.take_output()).unwrap()
    }

    // ---- マウスが窓から出たことの報告 ----

    #[test]
    fn mouse_leave_needs_both_any_motion_and_sgr_pixels() {
        let mut t = term();
        w(&mut t, "\x1b[?1016h\x1b[?1002h");
        assert!(!t.report_mouse_leave());
        w(&mut t, "\x1b[?1003h");
        assert!(t.report_mouse_leave());
        assert!(t.report_mouse_leave());
        assert_eq!(out(&mut t), "\x1b[<163;0;0M\x1b[<163;0;0M");
    }

    #[test]
    fn mouse_leave_is_not_reported_in_other_modes() {
        let mut t = term();
        assert!(!t.report_mouse_leave());
        w(&mut t, "\x1b[?1003h");
        assert!(!t.report_mouse_leave());
        w(&mut t, "\x1b[?1006h");
        assert!(!t.report_mouse_leave());
        w(&mut t, "\x1b[?1000h\x1b[?1016h");
        assert!(!t.report_mouse_leave());
        assert_eq!(out(&mut t), "");
    }

    #[test]
    fn mouse_move_is_reported_again_after_leaving() {
        let mut t = term();
        w(&mut t, "\x1b[?1003h\x1b[?1016h");
        let mut e = MouseEvent::new(MouseButton::NoButton, MouseAction::Move, 1, 1);
        e.x = 12;
        e.y = 20;
        assert!(t.report_mouse(&e));
        assert!(!t.report_mouse(&e));
        assert!(t.report_mouse_leave());
        assert!(t.report_mouse(&e));
    }

    // ---- 貼り付け ----

    #[test]
    fn paste_follows_mode_2004() {
        let mut t = term();
        assert!(t.paste("a\nb"));
        assert_eq!(t.take_output(), b"a\rb");
        w(&mut t, "\x1b[?2004h");
        assert!(t.paste("one\r\ntwo\nthree\x1b[201~"));
        assert_eq!(t.take_output(), b"\x1b[200~one\rtwo\rthree\x1b[201~");
        assert!(t.paste(""));
        assert_eq!(t.take_output(), b"\x1b[200~\x1b[201~");
        w(&mut t, "\x1b[?2004l");
        assert!(!t.paste(""));
        assert!(t.take_output().is_empty());
        assert!(t.paste("x\x1b[201~\ny"));
        assert_eq!(t.take_output(), b"x\x1b[201~\ry");
    }

    #[test]
    fn queue_output_is_not_pasted() {
        let mut t = term();
        w(&mut t, "\x1b[?2004h");
        t.queue_output(b"a\n\x1b[201~");
        assert_eq!(t.take_output(), b"a\n\x1b[201~");
    }
}
