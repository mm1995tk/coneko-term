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
