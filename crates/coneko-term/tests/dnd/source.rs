//! ドラッグを始める側の状態遷移の検査。端末にパケットを書き、`drag_*` のメソッドを呼んで、
//! 出たバイト列・イベント・`drag_offers_enabled` などの状態を見る。パケットは分けて送らない（`m=1` を含まない）。

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use coneko_term::dnd::{DndError, DndEvent, DndLocation, DragImage, DragImageFormat, DragOffer};
use coneko_term::{Event, Terminal};

/// 端末と、始める側の操作。
struct H {
    t: Terminal,
    /// 最後の `DragStart` の番号。答えと進み具合の知らせに付ける。
    drag: u32,
}

impl Default for H {
    fn default() -> Self {
        H {
            t: Terminal::new(10, 40),
            drag: 0,
        }
    }
}

impl H {
    /// プログラムからのパケット 1 つ（分けて送られないもの）を端末に書く。ペイロードが空でも `;` を付ける。
    fn send(&mut self, meta: &str, payload: &str) {
        self.t
            .write(format!("\x1b]72;{meta};{payload}\x1b\\").as_bytes());
    }

    /// 端末が PTY へ出したバイト列。
    fn out(&mut self) -> String {
        String::from_utf8(self.t.take_output()).unwrap()
    }

    /// 端末が出した drag and drop のイベント。
    fn dnd(&mut self) -> Vec<DndEvent> {
        let events: Vec<_> = self
            .t
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Dnd(d) => Some(*d),
                _ => None,
            })
            .collect();
        for e in &events {
            if let DndEvent::DragStart(o) = e {
                self.drag = o.drag;
            }
        }
        events
    }

    fn enabled(&self) -> bool {
        self.t.drag_offers_enabled()
    }

    fn machine_id(&self) -> Option<&str> {
        self.t.drag_machine_id()
    }

    fn drag_gesture(&mut self, loc: DndLocation) -> bool {
        self.t.drag_gesture(loc)
    }

    fn drag_started(&mut self) -> bool {
        self.t.drag_started(self.drag)
    }

    fn drag_error(&mut self, e: DndError, description: &str) -> bool {
        self.t.drag_error(self.drag, e, description)
    }

    fn drag_dropped(&mut self) -> bool {
        self.t.drag_dropped(self.drag)
    }

    fn drag_finished(&mut self, canceled: bool) -> bool {
        self.t.drag_finished(self.drag, canceled)
    }

    fn reset(&mut self) {
        self.t.reset();
    }
}

fn b64(s: &[u8]) -> String {
    BASE64.encode(s)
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

/// 終わったドラッグへの遅れた答えと知らせは、次のドラッグに当てない。
#[test]
fn late_reports_of_an_ended_drag_are_ignored() {
    let reports: [fn(&mut Terminal, u32) -> bool; 8] = [
        |t, d| t.drag_started(d),
        |t, d| t.drag_error(d, DndError::Eio, "late"),
        |t, d| t.drag_accepted(d, 0),
        |t, d| t.drag_action(d, None),
        |t, d| t.drag_dropped(d),
        |t, d| t.drag_data_request(d, 0),
        |t, d| t.drag_entry_request(d, 1),
        |t, d| t.drag_finished(d, false),
    ];
    // ドラッグの終わり方: 取り消し、エラー、始めないようにした、初期状態に戻した
    for end in [
        "\x1b]72;t=E:y=-1\x1b\\",
        "\x1b]72;t=E;EIO\x1b\\",
        "\x1b]72;t=o:x=2\x1b\\",
        "\x1bc",
    ] {
        for started in [false, true] {
            let mut t = H::default();
            let old = start_drag(&mut t).drag;
            assert_eq!(t.t.current_drag(), Some(old));
            if started {
                t.drag_started();
            }
            t.t.write(end.as_bytes());
            assert_eq!(t.t.current_drag(), None, "{end:?}");
            t.dnd();
            t.out();
            let new = start_drag(&mut t).drag;
            // 始まる前も、始まった後も
            for _ in 0..2 {
                for report in reports {
                    assert!(!report(&mut t.t, old), "{end:?}");
                }
                assert_eq!(t.out(), "", "{end:?}");
                t.t.drag_started(new);
                t.out();
            }
            for report in &reports[2..] {
                assert!(report(&mut t.t, new));
            }
            assert!(!t.drag_finished(false));
        }
    }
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

/// 申し出た種類の数の外の番号には、エラーを返してドラッグを捨てる。端末の `t=E` には番号を付けられず、
/// プログラムはドラッグ全体の失敗と読むため。
#[test]
fn a_bad_index_ends_the_drag() {
    for (meta, payload) in [
        ("t=e:y=5:m=0", b64(b"x")),
        ("t=E:y=5", "ENOENT".to_string()),
    ] {
        let mut t = H::default();
        start_drag(&mut t);
        t.drag_started();
        t.out();
        t.send(meta, &payload);
        assert_eq!(t.out(), "\x1b]72;t=E;EINVAL\x1b\\", "{meta}");
        assert_eq!(t.dnd(), [DndEvent::DragCanceled], "{meta}");
    }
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

/// 字の画像（`y=0`）を始めるところまで進めた端末。
fn building() -> H {
    let mut t = H::default();
    enable_offers(&mut t);
    t.drag_gesture(loc(0, 0));
    t.out();
    t.send("t=o:o=1", "text/plain");
    t
}

/// 字の画像の UTF-8 は、パケットに分けて届いても、全部をつなげたもので確かめる。字の途中で切れたままの画像と、
/// UTF-8 でないバイトを含む画像は `EINVAL`。字でない形式は確かめない。
#[test]
fn text_images_split_across_packets_are_checked_as_a_whole() {
    let first = "t=p:x=-1:y=0:X=1:Y=1";
    // 「あ」は e3 81 82
    // パケット（メタデータ、ペイロード）の並び
    type Packets<'a> = &'a [(&'a str, &'a [u8])];
    let cases: [(&str, Packets, bool); 8] = [
        (
            "the rest of a character in the next packet",
            &[
                (first, b"\xe3\x81"),
                ("t=p:x=-1", b"\x82"),
                ("t=P:x=-1", b""),
            ],
            true,
        ),
        (
            "cut, then the end mark",
            &[(first, b"\xe3\x81"), ("t=p:x=-1", b""), ("t=P:x=-1", b"")],
            false,
        ),
        (
            "cut, then the next image",
            &[(first, b"\xe3\x81"), ("t=p:x=-2:y=100:X=1:Y=1", b"\x89PNG")],
            false,
        ),
        (
            "cut, then the start",
            &[(first, b"\xe3\x81"), ("t=P:x=-1", b"")],
            false,
        ),
        (
            "a broken byte in the first packet",
            &[(first, b"\xff"), ("t=p:x=-1", b"a"), ("t=P:x=-1", b"")],
            false,
        ),
        (
            "a broken byte in a later packet",
            &[
                (first, b"a"),
                ("t=p:x=-1", b"\xff"),
                ("t=p:x=-1", b"b"),
                ("t=P:x=-1", b""),
            ],
            false,
        ),
        (
            "the second image is cut",
            &[
                (first, b"a"),
                ("t=p:x=-2:y=0:X=1:Y=1", b"\xe3"),
                ("t=P:x=-1", b""),
            ],
            false,
        ),
        (
            "a PNG image is not checked",
            &[("t=p:x=-1:y=100:X=1:Y=1", b"\xff\xfe"), ("t=P:x=-1", b"")],
            true,
        ),
    ];
    for (name, packets, valid) in cases {
        let mut t = building();
        let mut out = String::new();
        for (meta, payload) in packets {
            t.send(meta, &b64(payload));
            out.push_str(&t.out());
        }
        let started = t.dnd().iter().any(|e| matches!(e, DndEvent::DragStart(_)));
        if valid {
            assert_eq!(out, "", "{name}");
            assert!(started, "{name}");
        } else {
            // 失敗のあとのパケットは、捨てたドラッグへのものなので断る
            assert!(
                out.starts_with("\x1b]72;t=E;EINVAL\x1b\\"),
                "{name}: {out:?}"
            );
            assert!(!started, "{name}");
        }
    }
}
