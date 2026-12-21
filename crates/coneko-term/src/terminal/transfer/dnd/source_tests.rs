//! ドラッグを始める側（[`DragSource`]）の単体テスト。
//!
//! `Terminal` を通さず、型を直に動かして、出したバイト列・イベント・状態を見る。パケットは仕様の形の
//! 文字列からコーデックで読み、分けて送られないもの（`m=1` を含まないもの）だけを渡す。分けて送られる
//! パケットの組み立てを通す検査（データの終わりの印・上限を超えたときの `EFBIG` など）は、共通側を通す
//! 結合テスト（`tests/dnd.rs`）に置く。

use coneko_term_codec::command::transfer::dnd as codec;

use super::source::DragSource;
use super::*;
use crate::terminal::transfer::clipboard;

/// 始める側の型と、それが出したバイト列とイベント。
#[derive(Default)]
struct H {
    t: DragSource,
    out: Vec<u8>,
    events: Vec<DndEvent>,
}

impl H {
    /// プログラムからのパケット 1 つ（分けて送られないもの）を渡す。ペイロードが空なら、
    /// 共通側と同じくデータの終わりの印として渡す。
    fn send(&mut self, meta: &str, payload: &str) {
        let data = format!("72;{meta};{payload}");
        let packet = codec::from_osc(data.as_bytes(), false)
            .and_then(|c| c.packet())
            .expect("読めるパケット");
        assert!(
            !packet.meta.more,
            "分けて送られるパケットは結合テストで扱う"
        );
        self.t.process(
            &packet.meta,
            packet.payload,
            packet.payload.is_empty(),
            &mut self.out,
            &mut self.events,
        );
    }

    fn out(&mut self) -> String {
        String::from_utf8(std::mem::take(&mut self.out)).unwrap()
    }

    fn dnd(&mut self) -> Vec<DndEvent> {
        std::mem::take(&mut self.events)
    }

    fn enabled(&self) -> bool {
        self.t.enabled()
    }

    fn machine_id(&self) -> Option<&str> {
        self.t.machine_id()
    }

    fn drag_gesture(&mut self, loc: DndLocation) -> bool {
        self.t.drag_gesture(&mut self.out, loc)
    }

    fn drag_started(&mut self) -> bool {
        self.t.drag_started(&mut self.out)
    }

    fn drag_error(&mut self, e: DndError, description: &str) -> bool {
        self.t.drag_error(&mut self.out, e, description)
    }

    fn drag_dropped(&mut self) -> bool {
        self.t.drag_dropped(&mut self.out)
    }

    fn drag_finished(&mut self, canceled: bool) -> bool {
        self.t.drag_finished(&mut self.out, canceled)
    }

    fn reset(&mut self) {
        self.t.reset(&mut self.events);
    }
}

fn b64(s: &[u8]) -> String {
    clipboard::encode_base64(s)
}

fn loc(x: i32, y: i32) -> DndLocation {
    DndLocation {
        x,
        y,
        pixel_x: x * 10 + 3,
        pixel_y: y * 20 + 5,
    }
}

fn enable_offers(t: &mut H) {
    t.send("t=o:x=1", "1:machine");
    assert_eq!(t.machine_id(), Some("1:machine"));
    t.dnd();
}

/// 身振りから `t=P:x=-1` まで。
fn start_drag(t: &mut H) -> Box<DragOffer> {
    enable_offers(t);
    assert!(t.drag_gesture(loc(5, 6)));
    assert_eq!(t.out(), "\x1b]72;t=o:x=5:y=6:X=53:Y=125\x1b\\");
    t.send("t=o:o=3", "text/plain text/uri-list");
    t.send("t=p:x=0", &b64(b"hello"));
    t.send("t=P:x=-1", "");
    match t.dnd().remove(0) {
        DndEvent::DragStart(o) => o,
        e => panic!("{e:?}"),
    }
}

#[test]
fn enabling_and_disabling_offers() {
    let mut t = H::default();
    t.send("t=o:x=1", "");
    assert!(t.enabled());
    t.send("t=o:x=2", "");
    assert!(!t.enabled());
    assert_eq!(
        t.dnd(),
        vec![
            DndEvent::DragEnabled { machine_id: None },
            DndEvent::DragDisabled
        ]
    );
    assert!(!t.drag_gesture(loc(0, 0)));
}

#[test]
fn drag_finished_canceled() {
    let mut t = H::default();
    start_drag(&mut t);
    t.drag_started();
    t.out();
    assert!(t.drag_finished(true));
    assert_eq!(t.out(), "\x1b]72;t=e:x=4:y=1\x1b\\");
}

#[test]
fn offer_without_a_gesture_is_refused() {
    let mut t = H::default();
    enable_offers(&mut t);
    t.send("t=o:o=1", "text/plain");
    assert_eq!(t.out(), "\x1b]72;t=E;EPERM\x1b\\");
    // 身振りは 1 回だけ。
    t.drag_gesture(loc(0, 0));
    t.out();
    t.send("t=o:o=1", "text/plain");
    t.send("t=P:x=-1", "");
    assert!(matches!(t.dnd().as_slice(), [DndEvent::DragStart(_)]));
    t.drag_error(DndError::Eperm, "");
    t.out();
    t.send("t=o:o=1", "text/plain");
    assert_eq!(t.out(), "\x1b]72;t=E;EPERM\x1b\\");
}

#[test]
fn start_without_an_offer_is_refused() {
    let mut t = H::default();
    enable_offers(&mut t);
    t.send("t=P:x=-1", "");
    assert_eq!(t.out(), "\x1b]72;t=E;EPERM\x1b\\");
    assert!(t.dnd().is_empty());
}

#[test]
fn start_failure_reply() {
    let mut t = H::default();
    start_drag(&mut t);
    assert!(t.drag_error(DndError::Efbig, "image too large"));
    assert_eq!(t.out(), "\x1b]72;t=E;EFBIG:image too large\x1b\\");
    assert!(!t.drag_started());
}

#[test]
fn presented_data_errors() {
    let mut t = H::default();
    enable_offers(&mut t);
    t.drag_gesture(loc(0, 0));
    t.out();
    t.send("t=o:o=1", "text/plain");
    // 範囲外の番号。
    t.send("t=p:x=1", &b64(b"x"));
    assert_eq!(t.out(), "\x1b]72;t=E;EINVAL\x1b\\");
    // 取り消されたので、始められない。
    t.send("t=P:x=-1", "");
    assert_eq!(t.out(), "\x1b]72;t=E;EPERM\x1b\\");
}

#[test]
fn images() {
    let mut t = H::default();
    enable_offers(&mut t);
    t.drag_gesture(loc(0, 0));
    t.out();
    t.send("t=o:o=1", "text/plain");
    // 1 つめ: RGB 2x1。
    t.send("t=p:x=-1:y=24:X=2:Y=1", &b64(&[1, 2, 3, 4, 5, 6]));
    // 2 つめ: 絵文字のテキスト。背景は不透明。
    t.send("t=p:x=-2:y=0:X=2:Y=1:o=1024", &b64("🐱".as_bytes()));
    // 3 つめ: PNG。
    t.send("t=p:x=-3:y=100:X=1:Y=1", &b64(b"\x89PNG"));
    t.send("t=P:x=1", "");
    t.send("t=P:x=-1", "");
    let DndEvent::DragStart(o) = t.dnd().remove(0) else {
        panic!()
    };
    assert_eq!(t.out(), "");
    assert_eq!(o.image, Some(1));
    assert_eq!(
        o.images,
        vec![
            DragImage {
                format: DragImageFormat::Rgb,
                width: 2,
                height: 1,
                opacity: 0,
                data: vec![1, 2, 3, 4, 5, 6]
            },
            DragImage {
                format: DragImageFormat::Text,
                width: 2,
                height: 1,
                opacity: 1024,
                data: "🐱".as_bytes().to_vec()
            },
            DragImage {
                format: DragImageFormat::Png,
                width: 1,
                height: 1,
                opacity: 0,
                data: b"\x89PNG".to_vec()
            },
        ]
    );
    // 始まったあとに画像を変える。範囲外は外す。
    t.drag_started();
    t.out();
    t.send("t=P:x=0", "");
    t.send("t=P:x=9", "");
    assert_eq!(
        t.dnd(),
        vec![
            DndEvent::DragImage { index: Some(0) },
            DndEvent::DragImage { index: None }
        ]
    );
}

#[test]
fn first_image_is_the_default() {
    let mut t = H::default();
    enable_offers(&mut t);
    t.drag_gesture(loc(0, 0));
    t.send("t=o:o=1", "text/plain");
    t.send("t=p:x=-1:y=32:X=1:Y=1", &b64(&[1, 2, 3, 4]));
    t.send("t=P:x=-1", "");
    let DndEvent::DragStart(o) = t.dnd().remove(0) else {
        panic!()
    };
    assert_eq!(o.image, Some(0));
}

#[test]
fn image_errors() {
    for (meta, payload) in [
        // 大きさが合わない。
        ("t=p:x=-1:y=24:X=2:Y=2", b64(&[0; 6])),
        ("t=p:x=-1:y=32:X=1:Y=2", b64(&[0; 4])),
        // 最初が -1 でない。
        ("t=p:x=-2:y=32:X=1:Y=1", b64(&[0; 4])),
        // 知らない形式。
        ("t=p:x=-1:y=7:X=1:Y=1", b64(&[0; 4])),
        // 不透明度が範囲外。
        ("t=p:x=-1:y=0:X=1:Y=1:o=2000", b64(b"a")),
    ] {
        let mut t = H::default();
        enable_offers(&mut t);
        t.drag_gesture(loc(0, 0));
        t.out();
        t.send("t=o:o=1", "text/plain");
        t.send(meta, &payload);
        let first = t.out();
        let mut got = first.clone();
        if first.is_empty() {
            t.send(meta, "");
            got = t.out();
        }
        assert_eq!(got, "\x1b]72;t=E;EINVAL\x1b\\", "{meta}");
    }
}

#[test]
fn too_many_mime_types_is_efbig() {
    let mut t = H::default();
    enable_offers(&mut t);
    t.drag_gesture(loc(0, 0));
    t.out();
    let mimes: Vec<String> = (0..300).map(|i| format!("x/{i}")).collect();
    t.send("t=o:o=1", &mimes.join(" "));
    assert_eq!(t.out(), "\x1b]72;t=E;EFBIG\x1b\\");
}

#[test]
fn client_can_cancel_or_abort() {
    let mut t = H::default();
    start_drag(&mut t);
    t.drag_started();
    t.out();
    t.send("t=E:y=-1", "");
    assert_eq!(t.dnd(), vec![DndEvent::DragCanceled]);
    assert!(!t.drag_dropped());

    start_drag(&mut t);
    t.drag_started();
    t.out();
    t.send("t=E", "EIO:read failed");
    assert_eq!(
        t.dnd(),
        vec![DndEvent::DragAborted {
            error: "EIO".to_string(),
            description: "read failed".to_string()
        }]
    );
}

#[test]
fn data_before_the_drag_started_is_einval_and_aborts() {
    let mut t = H::default();
    start_drag(&mut t);
    // GUI の答えの前。
    t.send("t=e:y=0:m=0", &b64(b"x"));
    assert_eq!(t.out(), "\x1b]72;t=E;EINVAL\x1b\\");
    assert_eq!(t.dnd(), vec![DndEvent::DragCanceled]);
    assert!(!t.drag_started());
}

#[test]
fn data_with_a_bad_index_is_refused() {
    let mut t = H::default();
    start_drag(&mut t);
    t.drag_started();
    t.out();
    t.send("t=e:y=5:m=0", &b64(b"x"));
    assert_eq!(t.out(), "\x1b]72;t=E:y=5;EINVAL\x1b\\");
    assert!(t.dnd().is_empty());
}

#[test]
fn image_index_out_of_range_removes_the_image() {
    let mut t = H::default();
    enable_offers(&mut t);
    t.drag_gesture(loc(0, 0));
    t.send("t=o:o=1", "text/plain");
    t.send("t=p:x=-1:y=32:X=1:Y=1", &b64(&[1, 2, 3, 4]));
    t.send("t=P:x=-1", "");
    t.dnd();
    t.drag_started();
    t.out();
    t.send("t=P:x=1", "");
    t.send("t=P:x=-1", "");
    assert_eq!(t.dnd(), vec![DndEvent::DragImage { index: None }]);
    assert_eq!(t.out(), "");
}

#[test]
fn offer_errors_tell_too_many_from_invalid() {
    let mut t = H::default();
    enable_offers(&mut t);
    t.drag_gesture(loc(0, 0));
    t.out();
    t.send("t=o:o=1", &format!("text/plain {}", "x".repeat(300)));
    assert_eq!(t.out(), "\x1b]72;t=E;EINVAL\x1b\\");
}

#[test]
fn error_while_building_discards_the_offer() {
    let mut t = H::default();
    enable_offers(&mut t);
    t.drag_gesture(loc(0, 0));
    t.out();
    t.send("t=o:o=1", "text/plain");
    // 始める前の `t=E` は、溜めている申し出を黙って捨てる。
    t.send("t=E", "EIO");
    assert_eq!(t.out(), "");
    assert!(t.dnd().is_empty());
    t.send("t=P:x=-1", "");
    assert_eq!(t.out(), "\x1b]72;t=E;EPERM\x1b\\");
    assert!(t.dnd().is_empty());
}

#[test]
fn data_error_before_the_drag_started_is_einval_and_aborts() {
    let mut t = H::default();
    start_drag(&mut t);
    // GUI の答えの前に、MIME の番号つきの `t=E` が来た。
    t.send("t=E:y=0", "ENOENT");
    assert_eq!(t.out(), "\x1b]72;t=E;EINVAL\x1b\\");
    assert_eq!(t.dnd(), vec![DndEvent::DragCanceled]);
    assert!(!t.drag_started());
}

#[test]
fn reset_during_a_drag_reports_disabled() {
    let mut t = H::default();
    start_drag(&mut t);
    t.drag_started();
    t.out();
    t.reset();
    assert_eq!(t.dnd(), vec![DndEvent::DragDisabled]);
    assert!(!t.enabled());
    assert_eq!(t.machine_id(), None);
    assert!(!t.drag_dropped());
    assert_eq!(t.out(), "");
    // 申し出ていなければ、何も知らせない。
    t.reset();
    assert!(t.dnd().is_empty());
}
