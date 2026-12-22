//! kitty の clipboard protocol（OSC 5522）の、書き込みの組み立てと読み取りの頼み、その返事。
//!
//! 書き込みは、`type=write` で始まり、MIME の種類ごとの `type=wdata` と別名の `type=walias` を溜め、
//! 終わりの `type=wdata` で 1 つの [`ClipboardWrite`] にする。組み立て中の書き込みは同時に 1 つ。
//! 不正・大きすぎる書き込みへの返事と、次の `type=write` までの読み捨ては、共通側（[`super`]）の
//! 説明を参照。

use coneko_term_codec::command::transfer::clipboard::{
    self as codec, ClipboardLocation, ClipboardReadError, ClipboardWriteError, Packet, Type,
};
use coneko_term_codec::support::base64;

use super::{ClipboardItem, ClipboardReadRequest, ClipboardWrite, Output, MAX_WRITE_BYTES};
use crate::terminal::Event;

/// 1 つの書き込みの MIME の種類の数の上限（別名を広げたあとの数）。
pub(super) const MAX_ITEMS: usize = 256;
/// 1 つの読み取りの頼みに書ける MIME の種類の数の上限。超えた頼みは捨てる。
pub(super) const MAX_READ_MIMES: usize = 256;

/// OSC 5522 の状態: 組み立て中の書き込み（同時に 1 つ）。エラーのあとは空にして、次の `type=write`
/// まで書き込みのパケットを読み捨てる。
#[derive(Debug, Default)]
pub(in crate::terminal) struct Osc5522 {
    pending: Option<Pending>,
}

/// 組み立て中の書き込み。
#[derive(Debug)]
struct Pending {
    id: String,
    location: ClipboardLocation,
    /// MIME の種類ごとの、戻す前の base64（パケットをつなげたもの）。
    items: Vec<(String, Vec<u8>)>,
    aliases: Vec<(String, Vec<String>)>,
    total: usize,
}

impl Osc5522 {
    /// 組み立て中の書き込みを捨てる。
    pub(super) fn clear(&mut self) {
        self.pending = None;
    }

    /// パケットを 1 つ処理する。
    pub(super) fn packet(&mut self, p: &Packet<'_>) -> Option<Output> {
        match p.kind? {
            Type::Write => self.start_write(p),
            Type::WriteData => self.wdata(p),
            Type::WriteAlias => self.walias(p),
            Type::Read => read(p),
        }
    }

    fn start_write(&mut self, p: &Packet<'_>) -> Option<Output> {
        // 新しい書き込みは、途中のものを捨てて始める。
        self.pending = None;
        let id = codec::clean_id(p.id);
        let Some(location) = p.location else {
            return Some(error(&id, ClipboardWriteError::Einval));
        };
        self.pending = Some(Pending {
            id,
            location,
            items: Vec::new(),
            aliases: Vec::new(),
            total: 0,
        });
        None
    }

    fn wdata(&mut self, packet: &Packet<'_>) -> Option<Output> {
        let mut p = self.pending.take()?;
        let id = codec::clean_id(packet.id);
        if !id.is_empty() {
            p.id = id;
        }
        let Some(mime) = packet.mime else {
            // 終わり: `mime` もデータも無い。
            if !packet.payload.is_empty() {
                return Some(error(&p.id, ClipboardWriteError::Einval));
            }
            return Some(match p.finish() {
                Ok(w) => Output::Event(Event::ClipboardWrite(Box::new(w))),
                Err((id, e)) => error(&id, e),
            });
        };
        let Some(mime) = decode_mime(mime) else {
            return Some(error(&p.id, ClipboardWriteError::Einval));
        };
        // 大きさは、戻したあとの大きさを base64 の長さから見積もる。
        p.total += packet.payload.len() / 4 * 3;
        if p.total > MAX_WRITE_BYTES {
            return Some(error(&p.id, ClipboardWriteError::Efbig));
        }
        match p.items.iter_mut().find(|i| i.0 == mime) {
            Some(item) => item.1.extend_from_slice(packet.payload),
            None => {
                if p.items.len() >= MAX_ITEMS {
                    return Some(error(&p.id, ClipboardWriteError::Efbig));
                }
                p.items.push((mime, packet.payload.to_vec()));
            }
        }
        self.pending = Some(p);
        None
    }

    fn walias(&mut self, packet: &Packet<'_>) -> Option<Output> {
        let mut p = self.pending.take()?;
        let id = codec::clean_id(packet.id);
        if !id.is_empty() {
            p.id = id;
        }
        let decoded = base64::decode(packet.payload);
        let names = decoded
            .as_deref()
            .and_then(codec::mime_types)
            .map(|m| m.iter().map(str::to_string).collect::<Vec<_>>());
        let (Some(target), Some(names)) = (packet.mime.and_then(decode_mime), names) else {
            return Some(error(&p.id, ClipboardWriteError::Einval));
        };
        if p.aliases.len() >= MAX_ITEMS || names.len() > MAX_ITEMS {
            return Some(error(&p.id, ClipboardWriteError::Efbig));
        }
        p.aliases.push((target, names));
        self.pending = Some(p);
        None
    }
}

impl Pending {
    /// 別名を広げて書き込みにする。大きすぎれば `EFBIG`。
    fn finish(mut self) -> Result<ClipboardWrite, (String, ClipboardWriteError)> {
        // 分けて送られたパケットは、つなげてから戻す（個々の長さは 4 の倍数でなくてよい）。
        let mut items = Vec::new();
        for (mime, b64) in std::mem::take(&mut self.items) {
            let Some(data) = base64::decode(&b64) else {
                return Err((self.id, ClipboardWriteError::Einval));
            };
            items.push(ClipboardItem { mime, data });
        }
        let mut total = self.total;
        for (target, names) in &self.aliases {
            let Some(data) = items
                .iter()
                .find(|i| &i.mime == target)
                .map(|i| i.data.clone())
            else {
                continue;
            };
            for name in names {
                if items.iter().any(|i| &i.mime == name) {
                    continue;
                }
                total += data.len();
                if total > MAX_WRITE_BYTES || items.len() >= MAX_ITEMS {
                    return Err((self.id, ClipboardWriteError::Efbig));
                }
                items.push(ClipboardItem {
                    mime: name.clone(),
                    data: data.clone(),
                });
            }
        }
        Ok(ClipboardWrite {
            id: self.id,
            location: self.location,
            items,
        })
    }
}

fn read(p: &Packet<'_>) -> Option<Output> {
    let location = p.location?;
    let decoded = base64::decode(p.payload)?;
    let types = codec::mime_types(&decoded)?;
    let mimes: Vec<String> = types.iter().map(str::to_string).collect();
    if mimes.is_empty() || mimes.len() > MAX_READ_MIMES {
        return None;
    }
    let request = if types.is_list_request() {
        ClipboardReadRequest::Types
    } else {
        ClipboardReadRequest::Mimes(mimes)
    };
    Some(Output::Event(Event::ClipboardRead {
        id: codec::clean_id(p.id),
        location,
        request,
    }))
}

/// `mime` の値（base64）を戻して、MIME の種類として読む。
fn decode_mime(b64: &str) -> Option<String> {
    let decoded = base64::decode(b64.as_bytes())?;
    codec::mime(&decoded).map(str::to_string)
}

fn error(id: &str, e: ClipboardWriteError) -> Output {
    Output::Reply(write_reply(id, Err(e)))
}

// ---- PTY へ送る返事（バイト列はコーデックが書く） ----

/// 書き込みの返事。成功なら `status=DONE`、失敗ならそのエラー。
pub(super) fn write_reply(id: &str, result: Result<(), ClipboardWriteError>) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_write_reply(&mut out, id, result);
    out
}

/// 読み取りの失敗の返事（`status=OK` の代わりに送る）。
pub(super) fn read_error_reply(id: &str, e: ClipboardReadError) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_read_error(&mut out, id, e);
    out
}

/// 種類の一覧（`.`）への返事。`mimes` が空なら、データの無い `OK` と `DONE` だけを返す。
pub(super) fn read_types_reply(id: &str, mimes: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_read_types_reply(&mut out, id, mimes);
    out
}

/// データの読み取りへの返事。`items` が空なら、データの無い `OK` と `DONE` だけを返す。
pub(super) fn read_data_reply(id: &str, items: &[ClipboardItem]) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_read_data_reply(
        &mut out,
        id,
        items.iter().map(|i| (i.mime.as_str(), i.data.as_slice())),
    );
    out
}

#[cfg(test)]
mod tests {
    //! OSC 5522 の状態（[`Osc5522`]）の単体テスト。
    //!
    //! `Terminal` を通さず、型を直に動かして、出したイベントと返事を見る。パケットは仕様の形の文字列から
    //! コーデックで読む。返事のバイト列の書き方と base64 の読み方はコーデックのテストが確かめるので、
    //! ここでは組み立て・上限・どの返事を選ぶかだけを見る。`Terminal` の入力から呼ぶ側の答えまでの流れは
    //! 結合テスト（`tests/clipboard.rs`）に置く。

    use coneko_term_codec::command::transfer::clipboard::{self as codec, Request};

    use super::super::osc5522::{Osc5522, MAX_ITEMS, MAX_READ_MIMES};
    use super::super::*;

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
                    request: ClipboardReadRequest::Mimes(vec![
                        "text/plain".into(),
                        "image/png".into()
                    ]),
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
}
