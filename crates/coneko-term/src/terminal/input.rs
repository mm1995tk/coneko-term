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
//! 既定の応答は、3 つの機能にまたがるので端末が持ち、各機能の答えの命令（`clipboard_*_reply`・`drop_error_reply`・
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
use crate::protocols::clipboard::{self, ClipboardReadError, ClipboardWriteError};
use crate::protocols::color::Theme;
use crate::protocols::dnd::{self, DndError, DndEvent, DropRequest};
use crate::protocols::file_transfer::{self, FileTransferEvent};
use crate::protocols::keyboard::KeyEvent;
use crate::protocols::mouse::MouseEvent;
use crate::protocols::notification;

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
            UnhandledReply::DragStart => Input::Dnd(dnd::Answer::DragError {
                error: DndError::Eperm,
                description: "",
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
    //! アプリからの入力を、[`Terminal`] の公開のメソッドから通すテスト。マウスの報告（境目の入力・窓から出たことの
    //! 報告）、ホイール、貼り付け、自動の返事は返答の残り枠を使い呼ぶ側の出力は使わないこと（枠を使い切る道具は
    //! 公開しないため、ここで確かめる）、ファイル転送（端末への入力からイベントと `Terminal::file_transfer_*` の
    //! 答えまで）。OSC 72・5113 のほかの読み方は `tests/terminal/dnd_file_transfer.rs` にある。貼り付けの書き出しは
    //! `crate::protocols::paste` のテストにある。

    use crate::protocols::dnd::{DndLocation, DndOperations};
    use crate::protocols::mouse::{
        encode, MouseAction, MouseButton, MouseEncoding, MouseEvent, MouseProtocol,
    };
    use crate::terminal::*;

    fn term() -> Terminal {
        Terminal::new(3, 10)
    }

    fn w(t: &mut Terminal, s: &str) {
        t.write(s.as_bytes());
    }

    fn out(t: &mut Terminal) -> String {
        String::from_utf8(t.take_output()).unwrap()
    }

    // ---- マウスの報告 ----

    fn ev(button: MouseButton, action: MouseAction, col: usize, row: usize) -> MouseEvent {
        MouseEvent::new(button, action, col, row)
    }

    fn enc(p: MouseProtocol, e: MouseEncoding, event: MouseEvent) -> Option<Vec<u8>> {
        encode(p, e, &event)
    }

    #[test]
    fn back_and_forward_release_keep_bit_128_in_the_default_encoding() {
        use MouseAction::*;
        use MouseButton::*;
        let (p, e) = (MouseProtocol::Vt200, MouseEncoding::Default);
        // 下位の 2 ビットを 3 にし、128 は残す（Cb は 131、送るバイトは 163）
        assert_eq!(
            enc(p, e, ev(Back, Release, 0, 0)).unwrap(),
            [0x1b, b'[', b'M', 163, 33, 33]
        );
        assert_eq!(
            enc(p, e, ev(Forward, Release, 0, 0)).unwrap(),
            [0x1b, b'[', b'M', 163, 33, 33]
        );
        assert_eq!(
            enc(p, e, ev(Back, Press, 0, 0)).unwrap(),
            [0x1b, b'[', b'M', 160, 33, 33]
        );
        assert_eq!(
            enc(p, e, ev(Forward, Press, 0, 0)).unwrap(),
            [0x1b, b'[', b'M', 161, 33, 33]
        );
        // SGR では離してもボタンを残す
        assert_eq!(
            enc(p, MouseEncoding::Sgr, ev(Forward, Release, 0, 0)).unwrap(),
            b"\x1b[<129;1;1m"
        );
    }

    #[test]
    fn wheel_ignores_the_action() {
        use MouseAction::*;
        use MouseButton::*;
        let p = MouseProtocol::Any;
        // 離しても、動かしても、押したときと同じ報告
        assert_eq!(
            enc(p, MouseEncoding::Sgr, ev(WheelUp, Release, 0, 0)).unwrap(),
            b"\x1b[<64;1;1M"
        );
        assert_eq!(
            enc(p, MouseEncoding::Sgr, ev(WheelLeft, Move, 0, 0)).unwrap(),
            b"\x1b[<66;1;1M"
        );
        assert_eq!(
            enc(p, MouseEncoding::Default, ev(WheelRight, Release, 0, 0)).unwrap(),
            b"\x1b[Mc!!"
        );
    }

    #[test]
    fn motion_with_modifiers_and_extra_buttons() {
        use MouseAction::*;
        use MouseButton::*;
        let mut e = ev(Back, Move, 2, 1);
        e.shift = true;
        e.alt = true;
        e.ctrl = true;
        // 128 + 32 + 16 + 8 + 4
        assert_eq!(
            enc(MouseProtocol::Drag, MouseEncoding::Sgr, e).unwrap(),
            b"\x1b[<188;3;2M"
        );
        assert_eq!(
            enc(MouseProtocol::Drag, MouseEncoding::Default, e).unwrap(),
            [0x1b, b'[', b'M', 220, 35, 34]
        );
    }

    #[test]
    fn default_encoding_limits_and_sgr_pixels_coordinates() {
        use MouseAction::*;
        use MouseButton::*;
        let p = MouseProtocol::Vt200;
        assert_eq!(enc(p, MouseEncoding::Utf8, ev(Left, Press, 0, 223)), None);
        assert_eq!(enc(p, MouseEncoding::Urxvt, ev(Left, Press, 223, 0)), None);
        assert_eq!(
            enc(p, MouseEncoding::Sgr, ev(Left, Press, 4_294_967_295, 0)).unwrap(),
            b"\x1b[<0;4294967296;1M"
        );
        // ピクセル単位の SGR は、セルの位置を見ずにピクセルを書く（0 から数える）
        let mut e = ev(Left, Press, 7, 9);
        e.x = 0;
        e.y = u32::MAX;
        assert_eq!(
            enc(p, MouseEncoding::SgrPixels, e).unwrap(),
            b"\x1b[<0;0;4294967295M"
        );
    }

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

    // ---- ホイール ----

    mod wheel {
        use crate::protocols::mouse::{MouseAction, MouseButton, MouseEvent, WheelAction};
        use crate::Terminal;

        fn wheel(button: MouseButton) -> MouseEvent {
            MouseEvent::new(button, MouseAction::Press, 0, 0)
        }

        fn out(t: &mut Terminal) -> String {
            String::from_utf8(t.take_output()).unwrap()
        }

        #[test]
        fn non_wheel_buttons_are_not_handled() {
            let mut t = Terminal::new(3, 10);
            t.write(b"\x1b[?1000h");
            let e = wheel(MouseButton::Left);
            assert_eq!(t.report_wheel(&e, 1), WheelAction::None);
            assert_eq!(out(&mut t), "");
        }

        #[test]
        fn copies_one_encoded_arrow_count_times() {
            let mut t = Terminal::new(3, 10);
            t.write(b"\x1b[?1049h\x1b[?1h");
            assert_eq!(
                t.report_wheel(&wheel(MouseButton::WheelDown), 3),
                WheelAction::CursorKeys
            );
            assert_eq!(out(&mut t), "\x1bOB\x1bOB\x1bOB");
        }
    }

    // ---- 貼り付け ----

    mod paste {
        use crate::terminal::*;

        fn w(t: &mut Terminal, s: &str) {
            t.write(s.as_bytes());
        }

        #[test]
        fn paste_follows_mode_2004() {
            let mut t = Terminal::new(3, 10);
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
            let mut t = Terminal::new(3, 10);
            w(&mut t, "\x1b[?2004h");
            t.queue_output(b"a\n\x1b[201~");
            assert_eq!(t.take_output(), b"a\n\x1b[201~");
        }
    }

    // ---- 自動の返事と、呼ぶ側の出力 ----

    const LOC: DndLocation = DndLocation {
        x: 1,
        y: 1,
        pixel_x: 13,
        pixel_y: 25,
    };

    #[test]
    fn automatic_replies_use_the_reply_budget_but_caller_output_does_not() {
        let mut t = Terminal::new(5, 20);
        t.write(b"\x1b]72;t=a;text/plain\x1b\\");
        t.take_events();
        // PTY からの問い合わせへの返事は、予算が無ければ出ない
        t.write(b"\x1b]72;t=q:i=123456789");
        t.exhaust_reply_budget();
        t.write(b"\x1b\\");
        assert!(t.take_output().is_empty());
        // 呼ぶ側の公開のメソッドの出力は、予算に関係なく出る
        assert!(t.drop_move(LOC, &["text/plain".to_string()], DndOperations::default()));
        assert_eq!(
            t.take_output(),
            b"\x1b]72;t=m:x=1:y=1:X=13:Y=25:o=0;text/plain\x1b\\"
        );
        t.file_transfer_canceled("f");
        assert_eq!(
            t.take_output(),
            b"\x1b]5113;ac=status;id=f;st=Q0FOQ0VMRUQ=\x1b\\"
        );
    }

    mod file_transfer {
        //! OSC 5113 の命令がイベントになることと、`Terminal::file_transfer_*` の答えのバイト列。期待値はバイトの
        //! リテラルで書き、テストする側のコードから作らない。命令の読み方と quiet の数の上限は
        //! `crate::protocols::file_transfer` のテストにある。

        use crate::protocols::file_transfer::{
            FileCompression, FileTransferData, FileTransferError, FileTransferEvent,
            FileTransferFile, FileTransferListing, FileTransferStart, FileTransmission, FileType,
        };
        use crate::support::vt::base64;
        use crate::terminal::*;

        fn b64(s: &str) -> String {
            base64::encode(s.as_bytes())
        }

        fn run(input: &str) -> (Terminal, Vec<FileTransferEvent>) {
            let mut t = Terminal::new(5, 20);
            t.write(input.as_bytes());
            let evs = t
                .take_events()
                .into_iter()
                .filter_map(|e| match e {
                    Event::FileTransfer(f) => Some(*f),
                    _ => None,
                })
                .collect();
            (t, evs)
        }

        fn osc(body: &str) -> String {
            format!("\x1b]5113;{body}\x1b\\")
        }

        fn out(t: &mut Terminal) -> String {
            String::from_utf8(t.take_output()).unwrap()
        }

        #[test]
        fn spec_example_serialization() {
            let (_, evs) = run(&osc("ac=send;id=test;n=c29tZWZpbGU=;sz=3;d=AQID"));
            assert_eq!(
                evs,
                vec![FileTransferEvent::Send(FileTransferStart {
                    id: "test".into(),
                    bypass: None,
                    quiet: 0,
                    paths: Some(3),
                })]
            );
        }

        #[test]
        fn send_session_runs_to_the_end() {
            let input = [
                osc("ac=send;id=s1"),
                osc(&format!(
                    "ac=file;id=s1;fid=f1;n={};mod=1700000000000000000;prm=420;zip=zlib;tt=rsync",
                    b64("/tmp/a.txt")
                )),
                osc(&format!(
                    "ac=file;id=s1;fid=f2;n={};ft=directory",
                    b64("~/d")
                )),
                osc("ac=data;id=s1;fid=f1;d=AQID"),
                osc("ac=end_data;id=s1;fid=f1;d=BAU="),
                osc("ac=finish;id=s1"),
            ]
            .concat();
            let (mut t, evs) = run(&input);
            assert_eq!(evs.len(), 6);
            assert!(matches!(&evs[0], FileTransferEvent::Send(s) if s.id == "s1"));
            assert_eq!(
                evs[1],
                FileTransferEvent::File(FileTransferFile {
                    id: "s1".into(),
                    file_id: "f1".into(),
                    name: "/tmp/a.txt".into(),
                    file_type: FileType::Regular,
                    compression: FileCompression::Zlib,
                    transmission: FileTransmission::Rsync,
                    mtime: Some(1_700_000_000_000_000_000),
                    permissions: Some(420),
                    size: None,
                    parent: None,
                })
            );
            assert!(matches!(
                &evs[2],
                FileTransferEvent::File(f) if f.file_type == FileType::Directory && f.name == "~/d"
            ));
            assert_eq!(
                evs[3],
                FileTransferEvent::Data(FileTransferData {
                    id: "s1".into(),
                    file_id: "f1".into(),
                    data: vec![1, 2, 3],
                    end: false,
                })
            );
            assert!(matches!(&evs[4], FileTransferEvent::Data(d) if d.end && d.data == [4, 5]));
            assert_eq!(evs[5], FileTransferEvent::Finish { id: "s1".into() });

            // 答え
            t.file_transfer_ok("s1", None, None, None);
            t.file_transfer_started("s1", "f1", true);
            t.file_transfer_ok("s1", Some("f2"), None, None);
            t.file_transfer_progress("s1", "f1", 3);
            t.file_transfer_ok("s1", Some("f1"), Some(5), None);
            t.file_transfer_error("s1", Some("f1"), FileTransferError::Eio, "Failed to write");
            assert_eq!(
                out(&mut t),
                [
                    osc(&format!("ac=status;id=s1;st={}", b64("OK"))),
                    osc(&format!(
                        "ac=status;id=s1;fid=f1;st={};tt=rsync",
                        b64("STARTED")
                    )),
                    osc(&format!("ac=status;id=s1;fid=f2;st={}", b64("OK"))),
                    osc(&format!(
                        "ac=status;id=s1;fid=f1;st={};sz=3",
                        b64("PROGRESS")
                    )),
                    osc(&format!("ac=status;id=s1;fid=f1;st={};sz=5", b64("OK"))),
                    osc(&format!(
                        "ac=status;id=s1;fid=f1;st={}",
                        b64("EIO:Failed to write")
                    )),
                ]
                .concat()
            );
        }

        #[test]
        fn receive_session_runs_to_the_end() {
            let input = [
                osc("ac=receive;id=r1;sz=1"),
                osc(&format!("ac=file;id=r1;fid=f1;n={}", b64("/some/dir"))),
            ]
            .concat();
            let (mut t, evs) = run(&input);
            assert!(matches!(&evs[0], FileTransferEvent::Receive(s) if s.paths == Some(1)));
            assert!(matches!(&evs[1], FileTransferEvent::File(f) if f.name == "/some/dir"));

            t.file_transfer_ok("r1", None, None, None);
            t.file_transfer_listing(
                "r1",
                &FileTransferListing {
                    request_id: "f1".into(),
                    entry_id: "e1".into(),
                    name: "/some/dir".into(),
                    file_type: FileType::Directory,
                    mtime: Some(5),
                    permissions: Some(493),
                    size: None,
                    parent: None,
                    data: None,
                },
            );
            t.file_transfer_listing(
                "r1",
                &FileTransferListing {
                    request_id: "f1".into(),
                    entry_id: "e2".into(),
                    name: "/some/dir/l".into(),
                    file_type: FileType::Symlink,
                    parent: Some("e1".into()),
                    data: Some(b"e1".to_vec()),
                    ..Default::default()
                },
            );
            t.file_transfer_ok("r1", None, None, Some("/home/u"));
            t.file_transfer_error(
                "r1",
                Some("f9"),
                FileTransferError::Enoent,
                "Does not exist",
            );
            t.file_transfer_data("r1", "e2", b"hello", true);
            assert_eq!(
                out(&mut t),
                [
                    osc(&format!("ac=status;id=r1;st={}", b64("OK"))),
                    osc(&format!(
                        "ac=file;id=r1;fid=f1;st={};n={};ft=directory;mod=5;prm=493",
                        b64("e1"),
                        b64("/some/dir")
                    )),
                    osc(&format!(
                        "ac=file;id=r1;fid=f1;st={};n={};ft=symlink;pr=e1;d={}",
                        b64("e2"),
                        b64("/some/dir/l"),
                        b64("e1")
                    )),
                    osc(&format!(
                        "ac=status;id=r1;st={};n={}",
                        b64("OK"),
                        b64("/home/u")
                    )),
                    osc(&format!(
                        "ac=status;id=r1;fid=f9;st={}",
                        b64("ENOENT:Does not exist")
                    )),
                    osc(&format!("ac=end_data;id=r1;fid=e2;d={}", b64("hello"))),
                ]
                .concat()
            );
        }

        #[test]
        fn cancel_is_answered_with_canceled() {
            let (mut t, evs) = run(&osc("ac=cancel;id=c1"));
            assert_eq!(evs, vec![FileTransferEvent::Cancel { id: "c1".into() }]);
            t.file_transfer_canceled("c1");
            assert_eq!(
                out(&mut t),
                osc(&format!("ac=status;id=c1;st={}", b64("CANCELED")))
            );
        }

        #[test]
        fn refuse_is_eperm() {
            let (mut t, _) = run(&osc("ac=send;id=x"));
            t.file_transfer_refuse("x");
            assert_eq!(
                out(&mut t),
                osc(&format!(
                    "ac=status;id=x;st={}",
                    b64("EPERM:User refused the transfer")
                ))
            );
        }

        #[test]
        fn bypass_password_is_decoded() {
            let pw = b64("sha256:abc");
            let (_, evs) = run(&osc(&format!("ac=send;id=b;pw={pw};q=2")));
            assert!(matches!(
                &evs[0],
                FileTransferEvent::Send(s) if s.bypass.as_deref() == Some("sha256:abc") && s.quiet == 2
            ));
        }

        #[test]
        fn quiet_levels_drop_replies() {
            let (mut t, _) = run(&[osc("ac=send;id=q1;q=1"), osc("ac=send;id=q2;q=2")].concat());
            t.file_transfer_ok("q1", None, None, None);
            t.file_transfer_progress("q1", "f", 1);
            t.file_transfer_canceled("q1");
            t.file_transfer_error("q1", None, FileTransferError::Eio, "");
            t.file_transfer_error("q2", None, FileTransferError::Eio, "");
            t.file_transfer_ok("q2", None, None, None);
            // 他のセッションと、データは省かない。
            t.file_transfer_ok("q3", None, None, None);
            t.file_transfer_data("q1", "f", b"x", false);
            assert_eq!(
                out(&mut t),
                [
                    osc(&format!("ac=status;id=q1;st={}", b64("EIO"))),
                    osc(&format!("ac=status;id=q3;st={}", b64("OK"))),
                    osc(&format!("ac=data;id=q1;fid=f;d={}", b64("x"))),
                ]
                .concat()
            );
        }

        #[test]
        fn data_is_chunked_at_4096_bytes() {
            let mut t = Terminal::new(2, 10);
            t.file_transfer_data("d", "f", &vec![7u8; 4096 * 2 + 1], true);
            let s = out(&mut t);
            let packets: Vec<_> = s.split("\x1b\\").filter(|p| !p.is_empty()).collect();
            assert_eq!(packets.len(), 3);
            assert!(packets[0].contains("ac=data;"));
            assert!(packets[1].contains("ac=data;"));
            assert!(packets[2].contains("ac=end_data;"));
            let len = |p: &str| {
                base64::decode(p.rsplit_once("d=").unwrap().1.as_bytes())
                    .unwrap()
                    .len()
            };
            assert_eq!(
                (len(packets[0]), len(packets[1]), len(packets[2])),
                (4096, 4096, 1)
            );

            // 空のデータは、データの無い end_data 1 つ。
            t.file_transfer_data("d", "f", b"", true);
            assert_eq!(out(&mut t), osc("ac=end_data;id=d;fid=f"));
            // last でない空のデータは何も出さない。
            t.file_transfer_data("d", "f", b"", false);
            assert!(out(&mut t).is_empty());
        }

        #[test]
        fn unknown_and_malformed_packets_are_dropped() {
            let cases = [
                "ac=status;id=a;st=T0s=",
                "ac=bogus;id=a",
                "id=a",
                "ac=send",
                "ac=send;id=a b",
                "ac=send;id=a;q=3",
                "ac=send;id=a;pw=!!!",
                "ac=send;id=a;sz=x",
                "ac=file;id=a;n=Zg==",
                "ac=file;id=a;fid=f",
                "ac=file;id=a;fid=f;n=%%%",
                "ac=file;id=a;fid=f;n=Zg==;ft=device",
                "ac=file;id=a;fid=f;n=Zg==;zip=gzip",
                "ac=file;id=a;fid=f;n=Zg==;tt=magic",
                "ac=file;id=a;fid=f;n=Zg==;mod=1.5",
                "ac=file;id=a;fid=f;n=/w==",
                "ac=data;id=a;d=AQID",
                "ac=data;id=a;fid=f;d=A",
                "ac=finish",
            ];
            for c in cases {
                let (mut t, evs) = run(&osc(c));
                assert!(evs.is_empty(), "{c}");
                assert!(out(&mut t).is_empty(), "{c}");
            }
        }

        #[test]
        fn unknown_keys_are_ignored_and_unspecified_is_none() {
            let (_, evs) = run(&osc(&format!(
                "ac=file;id=a;fid=f;n={};zzz=1;mod=-1;prm=-1;sz=-1;zip=none;tt=simple;ft=link",
                b64("/x")
            )));
            assert_eq!(
                evs,
                vec![FileTransferEvent::File(FileTransferFile {
                    id: "a".into(),
                    file_id: "f".into(),
                    name: "/x".into(),
                    file_type: FileType::Link,
                    ..Default::default()
                })]
            );
        }

        #[test]
        fn works_with_bel_terminator_and_split_writes() {
            let mut t = Terminal::new(2, 10);
            t.write(b"\x1b]5113;ac=fin");
            assert!(t.take_events().is_empty());
            t.write(b"ish;id=z\x07");
            assert_eq!(t.take_events().len(), 1);
        }

        #[test]
        fn reset_forgets_quiet() {
            let (mut t, _) = run(&osc("ac=send;id=q;q=2"));
            t.reset();
            t.file_transfer_ok("q", None, None, None);
            assert!(!out(&mut t).is_empty());
        }
    }
}
