//! OSC 5522 の状態（[`Osc5522`]）の単体テスト。
//!
//! `Terminal` を通さず、型を直に動かして、出したイベントと返事を見る。パケットは仕様の形の文字列から
//! コーデックで読む。返事のバイト列の書き方と base64 の読み方はコーデックのテストが確かめるので、
//! ここでは組み立て・上限・どの返事を選ぶかだけを見る。`Terminal` の入力から呼ぶ側の答えまでの流れは
//! 結合テスト（`tests/clipboard.rs`）に置く。

use coneko_term_codec::command::transfer::clipboard::{self as codec, Request};

use super::osc5522::{Osc5522, MAX_ITEMS, MAX_READ_MIMES};
use super::*;

/// 1 つのパケットのデータの上限（規格の値）。
const CHUNK: usize = 4096;

fn b64(s: &str) -> String {
    encode_base64(s.as_bytes())
}

fn item(mime: &str, data: &[u8]) -> ClipboardItem {
    ClipboardItem {
        mime: mime.into(),
        data: data.to_vec(),
    }
}

/// OSC 5522 の状態と、出したものの列。
#[derive(Default)]
struct H {
    c: Osc5522,
    out: Vec<Output>,
}

impl H {
    /// `5522;` に続く文字列を 1 つのパケットとして渡す。`bell` は BEL で終わったか。
    fn send_with(&mut self, body: &str, bell: bool) {
        let data = format!("5522;{body}");
        let Some(Request::Packet(p)) =
            codec::from_osc(data.as_bytes(), bell).and_then(|c| c.request())
        else {
            panic!("OSC 5522 のパケットとして読めない: {body:?}");
        };
        self.out.extend(self.c.packet(&p));
    }

    fn send(&mut self, body: &str) {
        self.send_with(body, false);
    }

    fn take(&mut self) -> Vec<Output> {
        std::mem::take(&mut self.out)
    }

    /// 出したものが、そろった書き込み 1 つだけであること。
    fn write(&mut self) -> ClipboardWrite {
        match self.take().as_slice() {
            [Output::Event(Event::ClipboardWrite(w))] => (**w).clone(),
            other => panic!("expected one write, got {other:?}"),
        }
    }

    /// 出したものが、書き込みの返事 1 つだけであること。
    fn reply(&mut self) -> Vec<u8> {
        match self.take().as_slice() {
            [Output::Reply(r)] => r.clone(),
            other => panic!("expected one reply, got {other:?}"),
        }
    }
}

#[test]
fn write_text_and_png() {
    // 仕様の流れ: type=write、MIME ごとの type=wdata、終わりの type=wdata。
    let mut h = H::default();
    h.send("type=write");
    h.send(&format!(
        "type=wdata:mime={};{}",
        b64("text/plain"),
        b64("hello")
    ));
    h.send(&format!(
        "type=wdata:mime={};{}",
        b64("image/png"),
        encode_base64(&[0x89, b'P', b'N', b'G'])
    ));
    assert!(h.take().is_empty());
    h.send("type=wdata");
    let w = h.write();
    assert_eq!(w.id, "");
    assert_eq!(w.location, ClipboardLocation::Clipboard);
    assert_eq!(
        w.items,
        vec![
            item("text/plain", b"hello"),
            item("image/png", &[0x89, b'P', b'N', b'G'])
        ]
    );
}

#[test]
fn chunks_of_one_mime_are_joined_and_bel_terminates() {
    let mut h = H::default();
    let m = b64("text/plain");
    h.send_with("type=write:id=a-1", true);
    h.send_with(&format!("type=wdata:mime={m};{}", b64("hel")), true);
    h.send_with(&format!("type=wdata:mime={m};{}", b64("lo")), true);
    h.send_with("type=wdata", true);
    let w = h.write();
    assert_eq!(w.id, "a-1");
    assert_eq!(w.items, vec![item("text/plain", b"hello")]);
}

#[test]
fn primary_selection_and_id_cleaning() {
    let mut h = H::default();
    h.send("type=write:loc=primary:id=x y/z");
    h.send("type=wdata");
    let w = h.write();
    assert_eq!(w.location, ClipboardLocation::Primary);
    assert_eq!(w.id, "xyz");
    assert!(w.items.is_empty());
}

#[test]
fn payloads_split_off_the_4_boundary_are_joined_before_decoding() {
    let m = b64("text/plain");
    let mut h = H::default();
    // "abc" = YWJj を YW と Jj に分ける。
    h.send("type=write");
    h.send(&format!("type=wdata:mime={m};YW"));
    h.send(&format!("type=wdata:mime={m};Jj"));
    h.send("type=wdata");
    assert_eq!(h.write().items, vec![item("text/plain", b"abc")]);
    // 途中の詰め物（YWI= + YWJj）は、つなげると不正。
    h.send("type=write");
    h.send(&format!("type=wdata:mime={m};YWI="));
    h.send(&format!("type=wdata:mime={m};YWJj"));
    h.send("type=wdata");
    assert_eq!(h.reply(), b"\x1b]5522;type=write:status=EINVAL\x1b\\");
}

#[test]
fn aliases_become_items() {
    let mut h = H::default();
    h.send("type=write");
    h.send(&format!(
        "type=walias:mime={};{}",
        b64("text/plain"),
        b64("text/plain;charset=utf-8 UTF8_STRING")
    ));
    h.send(&format!(
        "type=wdata:mime={};{}",
        b64("text/plain"),
        b64("hi")
    ));
    h.send("type=wdata");
    assert_eq!(
        h.write().items,
        vec![
            item("text/plain", b"hi"),
            item("text/plain;charset=utf-8", b"hi"),
            item("UTF8_STRING", b"hi"),
        ]
    );
}

#[test]
fn alias_of_an_existing_or_missing_mime_adds_nothing() {
    // 別名がすでにある種類と同じなら上書きせず、元の種類が無い別名は捨てる。
    let mut h = H::default();
    h.send("type=write");
    h.send(&format!(
        "type=walias:mime={};{}",
        b64("text/plain"),
        b64("text/html")
    ));
    h.send(&format!(
        "type=walias:mime={};{}",
        b64("image/png"),
        b64("image/x-png")
    ));
    h.send(&format!(
        "type=wdata:mime={};{}",
        b64("text/plain"),
        b64("a")
    ));
    h.send(&format!(
        "type=wdata:mime={};{}",
        b64("text/html"),
        b64("b")
    ));
    h.send("type=wdata");
    assert_eq!(
        h.write().items,
        vec![item("text/plain", b"a"), item("text/html", b"b")]
    );
}

#[test]
fn no_event_until_the_end_packet() {
    let mut h = H::default();
    h.send("type=write");
    h.send(&format!(
        "type=wdata:mime={};{}",
        b64("text/plain"),
        b64("hi")
    ));
    assert!(h.take().is_empty());
}

#[test]
fn packets_without_a_write_are_ignored() {
    let mut h = H::default();
    h.send(&format!(
        "type=wdata:mime={};{}",
        b64("text/plain"),
        b64("hi")
    ));
    h.send(&format!("type=walias:mime={};{}", b64("a/b"), b64("c/d")));
    h.send("type=wdata");
    assert!(h.take().is_empty());
}

#[test]
fn clear_drops_the_pending_write() {
    let mut h = H::default();
    h.send("type=write");
    h.c.clear();
    h.send("type=wdata");
    assert!(h.take().is_empty());
}

#[test]
fn invalid_base64_is_einval_and_later_packets_are_ignored() {
    let mut h = H::default();
    h.send("type=write:id=w");
    h.send(&format!("type=wdata:mime={};!!!!", b64("text/plain")));
    h.send(&format!(
        "type=wdata:mime={};{}",
        b64("text/plain"),
        b64("hi")
    ));
    h.send("type=wdata");
    assert_eq!(h.reply(), b"\x1b]5522;type=write:status=EINVAL:id=w\x1b\\");
    // 次の type=write からは、また受ける。
    h.send("type=write");
    h.send("type=wdata");
    h.write();
}

#[test]
fn missing_mime_with_data_and_unknown_loc_are_einval() {
    let mut h = H::default();
    h.send("type=write");
    h.send(&format!("type=wdata;{}", b64("x")));
    assert_eq!(h.reply(), b"\x1b]5522;type=write:status=EINVAL\x1b\\");
    h.send("type=write:loc=nowhere");
    assert_eq!(h.reply(), b"\x1b]5522;type=write:status=EINVAL\x1b\\");
    h.send("type=wdata");
    assert!(h.take().is_empty());
}

#[test]
fn bad_alias_is_einval() {
    let mut h = H::default();
    h.send("type=write:id=a");
    h.send(&format!("type=walias;{}", b64("c/d")));
    assert_eq!(h.reply(), b"\x1b]5522;type=write:status=EINVAL:id=a\x1b\\");
}

#[test]
fn too_big_is_efbig() {
    let mut h = H::default();
    h.send("type=write");
    let chunk = encode_base64(&vec![0u8; CHUNK]);
    let packet = format!("type=wdata:mime={};{chunk}", b64("a/b"));
    for _ in 0..=(MAX_WRITE_BYTES / CHUNK) {
        h.send(&packet);
    }
    assert_eq!(h.reply(), b"\x1b]5522;type=write:status=EFBIG\x1b\\");
    // エラーのあとは読み捨てる。
    h.send("type=wdata");
    assert!(h.take().is_empty());
}

#[test]
fn too_many_mimes_is_efbig() {
    let mut h = H::default();
    h.send("type=write");
    for i in 0..=MAX_ITEMS {
        h.send(&format!(
            "type=wdata:mime={};{}",
            b64(&format!("a/{i}")),
            b64("x")
        ));
    }
    assert_eq!(h.reply(), b"\x1b]5522;type=write:status=EFBIG\x1b\\");
}

#[test]
fn read_mimes_and_list() {
    let mut h = H::default();
    h.send(&format!("type=read:id=r1;{}", b64("text/plain image/png")));
    h.send(&format!("type=read:loc=primary;{}", b64(".")));
    assert_eq!(
        h.take(),
        vec![
            Output::Event(Event::ClipboardRead {
                id: "r1".into(),
                location: ClipboardLocation::Clipboard,
                request: ClipboardReadRequest::Mimes(vec!["text/plain".into(), "image/png".into()]),
            }),
            Output::Event(Event::ClipboardRead {
                id: "".into(),
                location: ClipboardLocation::Primary,
                request: ClipboardReadRequest::Types,
            }),
        ]
    );
}

#[test]
fn bad_reads_are_dropped_silently() {
    let too_many = vec!["a/b"; MAX_READ_MIMES + 1].join(" ");
    for body in [
        "type=read;!!!!".to_string(),
        "type=read".to_string(),
        format!("type=read;{}", b64("  ")),
        format!("type=read:loc=x;{}", b64("text/plain")),
        format!("type=read;{}", b64(&too_many)),
        "type=nope".to_string(),
    ] {
        let mut h = H::default();
        h.send(&body);
        assert!(h.take().is_empty(), "{body:?}");
    }
}

/// 読み取りの MIME の数は、上限ちょうどまで受け、1 つ超えると黙って捨てる。
#[test]
fn reads_up_to_the_mime_limit_are_accepted() {
    let mimes = |n: usize| (0..n).map(|i| format!("a/{i}")).collect::<Vec<_>>();
    let mut h = H::default();
    h.send(&format!(
        "type=read;{}",
        b64(&mimes(MAX_READ_MIMES).join(" "))
    ));
    match h.take().as_slice() {
        [Output::Event(Event::ClipboardRead {
            request: ClipboardReadRequest::Mimes(m),
            ..
        })] => assert_eq!(m.len(), MAX_READ_MIMES),
        other => panic!("{other:?}"),
    }
    h.send(&format!(
        "type=read;{}",
        b64(&mimes(MAX_READ_MIMES + 1).join(" "))
    ));
    assert!(h.take().is_empty(), "読み取りにはエラーの返事が無い");
}

/// 書き込みの MIME の数は、上限ちょうどまで受けて 1 つの書き込みにし、1 つ超えると EFBIG を返して、
/// 終わりのパケットが来ても書き込みにしない。
#[test]
fn writes_up_to_the_item_limit_are_accepted() {
    let write = |h: &mut H, n: usize| {
        h.send("type=write");
        for i in 0..n {
            h.send(&format!(
                "type=wdata:mime={};{}",
                b64(&format!("a/{i}")),
                b64("a")
            ));
        }
        h.send("type=wdata");
    };
    let mut h = H::default();
    write(&mut h, MAX_ITEMS);
    assert_eq!(h.write().items.len(), MAX_ITEMS);
    write(&mut h, MAX_ITEMS + 1);
    assert_eq!(h.reply(), b"\x1b]5522;type=write:status=EFBIG\x1b\\");
}
