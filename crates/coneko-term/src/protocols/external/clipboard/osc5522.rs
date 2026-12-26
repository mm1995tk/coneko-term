//! kitty の clipboard protocol（OSC 5522）: パケットの読み取りと返事の書き出し、書き込みの組み立てと
//! 読み取りの頼み。
//!
//! パケットを読むこと（[`packet`]）と、`id`・`mime`・MIME の種類の並びを読むこと（[`clean_id`]・[`mime`]・
//! [`mime_types`]）と、返事のバイト列を書くことは、バイト列と値だけを扱う関数でする。
//!
//! 書き込みは、`type=write` で始まり、MIME の種類ごとの `type=wdata` と別名の `type=walias` を溜め、
//! 終わりの `type=wdata` で 1 つの [`ClipboardWrite`] にする。組み立て中の書き込みは同時に 1 つ。
//! イベントにした書き込みと読み取りは、呼ぶ側が答えるまで `id` を覚えておく。
//! 不正・大きすぎる書き込みへの返事と、次の `type=write` までの読み捨ては、共通側（[`super`]）の
//! 説明を参照。

use std::borrow::Cow;

use terminal_specs::spec::kitty::clipboard::{
    is_identifier_byte, MetadataKey, Status, KEY_SEPARATOR, KEY_VALUE_SEPARATOR, LIST_MIME_TYPES,
    MAX_CHUNK_BYTES, METADATA_END,
};
use terminal_specs::spec::kitty::{metadata_pairs, OperatingSystemCommand as KittyOsc};

use super::{
    ClipboardItem, ClipboardLocation, ClipboardReadError, ClipboardReadRequest, ClipboardWrite,
    ClipboardWriteError, Output, Reply, MAX_WAITING, MAX_WRITE_BYTES,
};
use crate::support::base64::{self, Base64Decoder, Padding};
use crate::support::blocks::{Blocks, Joining};
use crate::support::work;
use crate::vt::osc;
use crate::vt::osc::Terminator;
use crate::vt::sequence::write_decimal;
/// OSC 5522 の `type` の値（[`Packet::kind`]）。
pub use terminal_specs::spec::kitty::clipboard::Type;

/// 1 つの書き込みの MIME の種類の数の上限（別名を広げたあとの数）。
pub(super) const MAX_ITEMS: usize = 256;
/// 組み立て中の書き込みが持つ大きさの上限（バイト）。データの上限に、`id` と MIME の種類・別名の名前の分を足したもの。
const MAX_PENDING_BYTES: usize = MAX_WRITE_BYTES + 1024 * 1024;
/// 1 つの読み取りの頼みに書ける MIME の種類の数の上限。超えた頼みは捨てる。
pub(super) const MAX_READ_MIMES: usize = 256;

/// OSC 5522 のパケット 1 つ（`メタデータ ; ペイロード`）。同じキーが何度もあれば、後のものを読む。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet<'a> {
    /// `type`。無い・知らない値なら `None`。
    pub kind: Option<Type>,
    /// `id`（無ければ空）。使えない字を取り除く前のもの。[`clean_id`] で取り除く。
    pub id: &'a str,
    /// `loc`。無いか空なら主のクリップボード、`primary` なら primary selection、知らない値なら `None`。
    pub location: Option<ClipboardLocation>,
    /// `mime`（base64 のまま。[`mime`] で戻す）。
    pub mime: Option<&'a str>,
    /// ペイロード（base64 のまま）。
    pub payload: &'a [u8],
}

pub(super) fn packet(rest: &[u8]) -> Option<Packet<'_>> {
    let (meta, payload) = osc::split(rest);
    let payload = payload.unwrap_or_default();
    let meta = std::str::from_utf8(meta).ok()?;
    let mut p = Packet {
        kind: None,
        id: "",
        location: Some(ClipboardLocation::Clipboard),
        mime: None,
        payload,
    };
    for (k, v) in metadata_pairs(meta) {
        let Some(v) = v else { continue };
        match MetadataKey::try_from(k.as_bytes()) {
            Ok(MetadataKey::Type) => p.kind = Type::try_from(v.as_bytes()).ok(),
            Ok(MetadataKey::Identifier) => p.id = v,
            Ok(MetadataKey::Location) => p.location = location(v),
            Ok(MetadataKey::Mime) => p.mime = Some(v),
            Ok(MetadataKey::Status | MetadataKey::Password | MetadataKey::Name) | Err(_) => {}
        }
    }
    Some(p)
}

fn location(loc: &str) -> Option<ClipboardLocation> {
    use terminal_specs::spec::kitty::clipboard::Location;
    if loc.is_empty() {
        return Some(ClipboardLocation::Clipboard);
    }
    match Location::try_from(loc.as_bytes()) {
        Ok(Location::Primary) => Some(ClipboardLocation::Primary),
        Err(_) => None,
    }
}

/// OSC 5522 の `id` から、使えない字（英字・数字と `_` `+` `.` `-` 以外）を取り除く。`id` は返答にそのまま
/// 入るので、制御文字などを通さないため（仕様）。
pub(super) fn clean_id(id: &str) -> String {
    id.chars()
        .filter(|&c| c.is_ascii() && is_identifier_byte(c as u8))
        .collect()
}

/// OSC 5522 の `mime` を base64 から戻したものを、MIME の種類として読む。UTF-8 で、空でなく、制御文字と
/// 空白を含まないものだけを受ける。
fn mime(decoded: &[u8]) -> Option<&str> {
    let mime = std::str::from_utf8(decoded).ok()?;
    (!mime.is_empty() && !mime.chars().any(|c| c.is_control() || c.is_whitespace())).then_some(mime)
}

/// OSC 5522 の `type=read`・`type=walias` のペイロードを base64 から戻したものを、MIME の種類の並びとして
/// 読む。UTF-8 でなければ `None`。
fn mime_types(decoded: &[u8]) -> Option<MimeTypes<'_>> {
    std::str::from_utf8(decoded)
        .ok()
        .map(|text| MimeTypes { text })
}

/// MIME の種類の並び（[`mime_types`]）。
///
/// 仕様の区切りは空白 1 字（`kitty::clipboard::MIME_SEPARATOR`）だが、変更の前の挙動を保つため、ほかの
/// ASCII の空白（タブ・改行など）も区切りとして受け、続いた区切りは 1 つとして読む。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MimeTypes<'a> {
    text: &'a str,
}

impl<'a> MimeTypes<'a> {
    /// MIME の種類を前から 1 つずつ。
    pub fn iter(self) -> std::str::SplitAsciiWhitespace<'a> {
        self.text.split_ascii_whitespace()
    }

    /// 種類の一覧の頼み（並びがちょうど `.` 1 つ）か。
    pub fn is_list_request(self) -> bool {
        let mut it = self.iter();
        it.next() == Some(LIST_MIME_TYPES) && it.next().is_none()
    }
}

/// OSC 5522 の状態: 組み立て中の書き込み（同時に 1 つ）と、呼ぶ側の答えを待つもの。エラーのあとは
/// 組み立て中の書き込みを空にして、次の `type=write` まで書き込みのパケットを読み捨てる。
#[derive(Debug, Default)]
pub(super) struct Osc5522 {
    pending: Option<Pending>,
    /// 答えを待つ書き込みの `id`（古い順）。
    writes: Vec<String>,
    /// 答えを待つ読み取りの `id`（古い順）。種類の一覧の頼みも、データの頼みも入る。
    reads: Vec<String>,
}

/// 答えを待つ `id` を 1 つ外す。無ければ偽。
fn take(waiting: &mut Vec<String>, id: &str) -> bool {
    let found = waiting.iter().position(|w| w == id);
    found.map(|i| waiting.remove(i)).is_some()
}

/// 組み立て中の書き込み。
#[derive(Debug)]
struct Pending {
    id: String,
    location: ClipboardLocation,
    /// MIME の種類ごとの、届くたびに戻したデータ（足した順）。
    items: Vec<(String, Base64Decoder<Blocks>)>,
    /// `items` の番号を、MIME の種類の順に並べたもの（二分探索で探す）。
    order: Vec<usize>,
    aliases: Vec<(String, Vec<String>)>,
    /// 溜めている base64 の長さの合計。
    total: usize,
    /// 溜めている名前（MIME の種類と別名）の長さの合計。
    names: usize,
}

/// 並べた番号 `order` の中で、MIME の種類 `mime` を探す。比べるのは `order` の数の対数の回数まで。
/// 見つかれば `Ok(何番目の項目か)`、無ければ `Err(order の中で入れる位置)`。
fn find<'a>(
    order: &[usize],
    mime_of: impl Fn(usize) -> &'a str,
    mime: &str,
) -> Result<usize, usize> {
    order
        .binary_search_by(|&i| mime_of(i).cmp(mime))
        .map(|k| order[k])
}

/// 名前 1 つを探す仕事量。比べる回数（項目の数の対数）× 名前の長さと、並べた番号を動かす数。
fn find_work(name: &str, items: usize) -> usize {
    let compares = (usize::BITS - items.leading_zeros()) as usize + 1;
    work::cells(name.len().saturating_mul(compares)) + work::cells(items)
}

impl Osc5522 {
    /// 組み立て中の書き込みと、答えを待つものを捨てる。
    pub(super) fn clear(&mut self) {
        *self = Osc5522::default();
    }

    /// `id` の書き込みが答えを待っていれば、待つのをやめて真を返す。
    pub(super) fn take_write(&mut self, id: &str) -> bool {
        take(&mut self.writes, id)
    }

    /// `id` の読み取りが答えを待っていれば、待つのをやめて真を返す。
    pub(super) fn take_read(&mut self, id: &str) -> bool {
        take(&mut self.reads, id)
    }

    /// パケットを 1 つ処理する。
    pub(super) fn packet(&mut self, p: &Packet<'_>) -> Option<Output> {
        match p.kind? {
            Type::Write => self.start_write(p),
            Type::WriteData => self.wdata(p),
            Type::WriteAlias => self.walias(p),
            Type::Read => self.read(p),
        }
    }

    fn start_write(&mut self, p: &Packet<'_>) -> Option<Output> {
        // 新しい書き込みは、途中のものを捨てて始める。
        self.pending = None;
        let id = clean_id(p.id);
        let Some(location) = p.location else {
            return Some(error(&id, ClipboardWriteError::Einval));
        };
        self.pending = Some(Pending {
            id,
            location,
            items: Vec::new(),
            order: Vec::new(),
            aliases: Vec::new(),
            total: 0,
            names: 0,
        });
        None
    }

    fn wdata(&mut self, packet: &Packet<'_>) -> Option<Output> {
        let mut p = self.pending.take()?;
        let id = clean_id(packet.id);
        if !id.is_empty() {
            p.id = id;
        }
        let Some(mime) = packet.mime else {
            // 終わり: `mime` もデータも無い。
            if !packet.payload.is_empty() {
                return Some(error(&p.id, ClipboardWriteError::Einval));
            }
            return Some(self.wait_for_answer(p.finish()));
        };
        let Some(mime) = decode_mime(mime) else {
            return Some(error(&p.id, ClipboardWriteError::Einval));
        };
        let items = &p.items;
        let at = find(&p.order, |i| items[i].0.as_str(), &mime);
        p.total += packet.payload.len();
        if at.is_err() {
            p.names += mime.len();
        }
        if p.too_big() || (at.is_err() && p.items.len() >= MAX_ITEMS) {
            return Some(error(&p.id, ClipboardWriteError::Efbig));
        }
        let i = match at {
            Ok(i) => i,
            Err(pos) => {
                p.order.insert(pos, p.items.len());
                p.items
                    .push((mime, Base64Decoder::with_padding(Padding::Required)));
                p.items.len() - 1
            }
        };
        // 分けて送られたパケットは、つなげてから戻したのと同じになる（個々の長さは 4 の倍数でなくてよい）。
        p.items[i].1.push(packet.payload);
        self.pending = Some(p);
        None
    }

    fn walias(&mut self, packet: &Packet<'_>) -> Option<Output> {
        let mut p = self.pending.take()?;
        let id = clean_id(packet.id);
        if !id.is_empty() {
            p.id = id;
        }
        let decoded = base64::decode(packet.payload);
        let names = decoded
            .as_deref()
            .and_then(mime_types)
            .map(|m| m.iter().map(str::to_string).collect::<Vec<_>>());
        let (Some(target), Some(names)) = (packet.mime.and_then(decode_mime), names) else {
            return Some(error(&p.id, ClipboardWriteError::Einval));
        };
        p.names += target.len() + names.iter().map(String::len).sum::<usize>();
        if p.too_big() || p.aliases.len() >= MAX_ITEMS || names.len() > MAX_ITEMS {
            return Some(error(&p.id, ClipboardWriteError::Efbig));
        }
        p.aliases.push((target, names));
        self.pending = Some(p);
        None
    }

    /// 組み立ての残り（`rest`）が `result` で終わったときの出力。
    pub(super) fn finished(
        &mut self,
        rest: Finishing,
        result: Result<(), ClipboardWriteError>,
    ) -> Output {
        self.wait_for_answer(rest.into_output(result))
    }

    /// `output` が書き込みなら、その `id` を、答えを待つものに入れる。多すぎれば、古いものを忘れる（その答えは
    /// 出さない）。書き込みは、答えない呼ぶ側にも届ける。
    fn wait_for_answer(&mut self, output: Output) -> Output {
        if let Output::Write { write } = &output {
            if self.writes.len() >= MAX_WAITING {
                self.writes.remove(0);
            }
            self.writes.push(write.id.clone());
        }
        output
    }

    /// 読み取りの頼み。答えを待つものが多すぎれば、イベントにせずその場で `EBUSY` を返す（頼んだプログラムが
    /// 答えを待ち続けないように）。
    fn read(&mut self, p: &Packet<'_>) -> Option<Output> {
        let location = p.location?;
        let decoded = base64::decode(p.payload)?;
        let types = mime_types(&decoded)?;
        let mimes: Vec<String> = types.iter().map(str::to_string).collect();
        if mimes.is_empty() || mimes.len() > MAX_READ_MIMES {
            return None;
        }
        let request = if types.is_list_request() {
            ClipboardReadRequest::Types
        } else {
            ClipboardReadRequest::Mimes(mimes)
        };
        let id = clean_id(p.id);
        if self.reads.len() >= MAX_WAITING {
            return Some(Output::Reply(Reply::ReadError {
                id: Cow::Owned(id),
                error: ClipboardReadError::Ebusy,
            }));
        }
        self.reads.push(id.clone());
        Some(Output::Read {
            id,
            location,
            request,
        })
    }
}

impl Pending {
    /// 溜めているデータの、戻したあとの大きさ。つなげた base64 の長さから見積もる。
    fn data_bytes(&self) -> usize {
        self.total / 4 * 3
    }

    /// データだけの大きさか、`id` と名前も入れた合計が、上限を超えたか。
    fn too_big(&self) -> bool {
        let data = self.data_bytes();
        data > MAX_WRITE_BYTES || data + self.names + self.id.len() > MAX_PENDING_BYTES
    }

    /// 終わりのパケット。base64 が読めなければ `EINVAL`。そうでなければ、組み立ての残り（データを 1 つにまとめる・
    /// 別名を広げる）を [`Finishing`] にする。残りが無ければ、その場で書き込みにする。
    fn finish(self) -> Output {
        let total = self.data_bytes();
        let mut items = Vec::with_capacity(self.items.len());
        let mut joins = Vec::new();
        for (i, (mime, data)) in self.items.into_iter().enumerate() {
            let Some(blocks) = data.finish() else {
                return error(&self.id, ClipboardWriteError::Einval);
            };
            let joining = blocks.join();
            if joining.is_done() {
                items.push(ClipboardItem {
                    mime,
                    data: joining.finish(),
                });
            } else {
                items.push(ClipboardItem {
                    mime,
                    data: Vec::new(),
                });
                joins.push((i, joining));
            }
        }
        let mut f = Finishing {
            write: ClipboardWrite {
                id: self.id,
                location: self.location,
                items,
            },
            order: self.order,
            joins,
            aliases: self.aliases,
            alias: 0,
            name: None,
            copy: None,
            total,
        };
        if f.joins.is_empty() && f.aliases.is_empty() {
            return f.done();
        }
        f.joins.reverse();
        Output::Finishing(Box::new(f))
    }
}

/// 終わりのパケットのあとの、組み立ての残り。[`Finishing::step`] で 1 歩ずつ進める。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Finishing {
    /// 組み立て中の書き込み。項目は足した順。
    write: ClipboardWrite,
    /// 項目の番号を、MIME の種類の順に並べたもの。
    order: Vec<usize>,
    /// 1 つにまとめている途中のデータ（後ろから進める）と、その項目の番号。
    joins: Vec<(usize, Joining)>,
    aliases: Vec<(String, Vec<String>)>,
    /// 今の別名の番号。
    alias: usize,
    /// 今の別名の、別名の先の項目の番号と、次に調べる名前の番号。まだ先を探していなければ `None`。
    name: Option<(usize, usize)>,
    /// 写している途中の、写し元の項目の番号（写し先は最後の項目）。
    copy: Option<usize>,
    /// 戻したあとの大きさの合計（別名の写しを足していく）。
    total: usize,
}

/// 別名の写しの 1 歩で写すバイト数。
const COPY_STEP: usize = 4096;

impl Finishing {
    fn done(self) -> Output {
        Output::Write {
            write: Box::new(self.write),
        }
    }

    /// 終わった組み立てを出力にする。
    fn into_output(self, result: Result<(), ClipboardWriteError>) -> Output {
        match result {
            Ok(()) => self.done(),
            Err(e) => error(&self.write.id, e),
        }
    }

    /// 組み立ての残りを 1 歩進める: 1 つにまとめる塊 1 つ、写す [`COPY_STEP`] バイト、別名の先を探す、名前 1 つを
    /// 調べる、のどれか 1 つ。使った仕事量と、終わったら結果（[`super::finish`] に渡す）を返す。
    pub(crate) fn step(&mut self) -> (usize, Option<Result<(), ClipboardWriteError>>) {
        if let Some(work) = self.join_step() {
            return (work, None);
        }
        if let Some(work) = self.copy_step() {
            return (work, None);
        }
        self.alias_step()
    }

    /// 分けて溜めたデータを 1 つにまとめる（塊 1 つ）。まとめるものが無ければ `None`。
    fn join_step(&mut self) -> Option<usize> {
        let (_, joining) = self.joins.last_mut()?;
        let n = joining.step();
        if joining.is_done() {
            let (i, joining) = self.joins.pop().expect("join");
            self.write.items[i].data = joining.finish();
        }
        Some(work::cells(n))
    }

    /// 別名の先のデータを、新しい名前の項目（いつも最後の項目）へ写す（[`COPY_STEP`] バイトまで）。写すものが
    /// 無ければ `None`。
    fn copy_step(&mut self) -> Option<usize> {
        let src = self.copy?;
        let last = self.write.items.len() - 1;
        let (before, last) = self.write.items.split_at_mut(last);
        let (from, to) = (&before[src].data, &mut last[0].data);
        let end = (to.len() + COPY_STEP).min(from.len());
        let n = end - to.len();
        to.extend_from_slice(&from[to.len()..end]);
        if end == from.len() {
            self.copy = None;
        }
        Some(work::cells(n))
    }

    /// 別名を、名前 1 つずつ広げる（別名の順、名前の順）。別名が尽きたら、結果を返す。
    fn alias_step(&mut self) -> (usize, Option<Result<(), ClipboardWriteError>>) {
        let Some((target, names)) = self.aliases.get(self.alias) else {
            return (1, Some(Ok(())));
        };
        let items = &self.write.items;
        let count = items.len();
        let Some((src, next)) = self.name else {
            let w = find_work(target, count);
            match find(&self.order, |i| items[i].mime.as_str(), target) {
                Ok(src) => self.name = Some((src, 0)),
                // 別名の先が無ければ、その別名ごと飛ばす
                Err(_) => self.alias += 1,
            }
            return (w, None);
        };
        let Some(name) = names.get(next) else {
            self.alias += 1;
            self.name = None;
            return (1, None);
        };
        let w = find_work(name, count);
        let found = find(&self.order, |i| items[i].mime.as_str(), name);
        self.name = Some((src, next + 1));
        let Err(pos) = found else {
            return (w, None);
        };
        let len = self.write.items[src].data.len();
        self.total += len;
        if self.total > MAX_WRITE_BYTES || count >= MAX_ITEMS {
            return (w, Some(Err(ClipboardWriteError::Efbig)));
        }
        let mime = name.clone();
        self.order.insert(pos, count);
        // 写し先の容量は、写し元の長さで先に取る
        self.write.items.push(ClipboardItem {
            mime,
            data: Vec::with_capacity(len),
        });
        if len > 0 {
            self.copy = Some(src);
        }
        (w, None)
    }
}

/// `mime` の値（base64）を戻して、MIME の種類として読む。
fn decode_mime(b64: &str) -> Option<String> {
    let decoded = base64::decode(b64.as_bytes())?;
    mime(&decoded).map(str::to_string)
}

fn error(id: &str, e: ClipboardWriteError) -> Output {
    Output::Reply(Reply::Write {
        id: Cow::Owned(id.to_string()),
        result: Err(e),
    })
}

// ---- PTY へ送る返事 ----

impl ClipboardWriteError {
    fn status(self) -> Status {
        match self {
            ClipboardWriteError::Eio => Status::Io,
            ClipboardWriteError::Einval => Status::Invalid,
            ClipboardWriteError::Enosys => Status::NotSupported,
            ClipboardWriteError::Eperm => Status::PermissionDenied,
            ClipboardWriteError::Ebusy => Status::Busy,
            ClipboardWriteError::Efbig => Status::TooBig,
        }
    }

    /// 返事の状態の名前（`EIO` など）に当たるエラー。知らない名前と、エラーでない名前（`DONE` など）なら `None`。
    pub fn from_code(code: &str) -> Option<ClipboardWriteError> {
        [
            ClipboardWriteError::Eio,
            ClipboardWriteError::Einval,
            ClipboardWriteError::Enosys,
            ClipboardWriteError::Eperm,
            ClipboardWriteError::Ebusy,
            ClipboardWriteError::Efbig,
        ]
        .into_iter()
        .find(|e| e.status().name() == code)
    }
}

impl ClipboardReadError {
    fn status(self) -> Status {
        match self {
            ClipboardReadError::Enosys => Status::NotSupported,
            ClipboardReadError::Eperm => Status::PermissionDenied,
            ClipboardReadError::Ebusy => Status::Busy,
        }
    }

    /// 返事の状態の名前（`EPERM` など）に当たるエラー。知らない名前と、読み取りの返事に使わない名前なら `None`。
    pub fn from_code(code: &str) -> Option<ClipboardReadError> {
        [
            ClipboardReadError::Enosys,
            ClipboardReadError::Eperm,
            ClipboardReadError::Ebusy,
        ]
        .into_iter()
        .find(|e| e.status().name() == code)
    }
}

/// `ESC ] 5522 ; 鍵 [: id=…] [; 中身] ESC \` を書く。`id` は取り除いてから書く。
fn write_packet(out: &mut impl Extend<u8>, meta: &[(MetadataKey, &str)], id: &str, payload: &[u8]) {
    osc::write_start(out);
    write_decimal(out, u32::from(KittyOsc::Clipboard).into());
    out.extend([METADATA_END]);
    for (i, (k, v)) in meta.iter().enumerate() {
        if i > 0 {
            out.extend([KEY_SEPARATOR]);
        }
        out.extend(k.name().bytes());
        out.extend([KEY_VALUE_SEPARATOR]);
        out.extend(v.bytes());
    }
    let id = clean_id(id);
    if !id.is_empty() {
        out.extend([KEY_SEPARATOR]);
        out.extend(MetadataKey::Identifier.name().bytes());
        out.extend([KEY_VALUE_SEPARATOR]);
        out.extend(id.bytes());
    }
    if !payload.is_empty() {
        out.extend([METADATA_END]);
        out.extend(payload.iter().copied());
    }
    out.extend(Terminator::St.bytes().iter().copied());
}

/// 書き込みの返事を書く。成功なら `status=DONE`、失敗ならそのエラー。
pub(super) fn write_write_reply(
    out: &mut impl Extend<u8>,
    id: &str,
    result: Result<(), ClipboardWriteError>,
) {
    let status = match result {
        Ok(()) => Status::Done,
        Err(e) => e.status(),
    };
    write_packet(
        out,
        &[
            (MetadataKey::Type, Type::Write.name()),
            (MetadataKey::Status, status.name()),
        ],
        id,
        b"",
    );
}

/// 読み取りの失敗の返事（`status=OK` の代わりに送る）を書く。
pub(super) fn write_read_error(out: &mut impl Extend<u8>, id: &str, e: ClipboardReadError) {
    read_status(out, id, e.status());
}

fn read_status(out: &mut impl Extend<u8>, id: &str, status: Status) {
    write_packet(
        out,
        &[
            (MetadataKey::Type, Type::Read.name()),
            (MetadataKey::Status, status.name()),
        ],
        id,
        b"",
    );
}

/// データを 4096 バイトごとのパケットにして、`status=DATA` で並べる。
fn data_packets(out: &mut impl Extend<u8>, id: &str, mime: &str, data: &[u8]) {
    let mime = base64::encode(mime.as_bytes());
    let meta = [
        (MetadataKey::Type, Type::Read.name()),
        (MetadataKey::Status, Status::Data.name()),
        (MetadataKey::Mime, mime.as_str()),
    ];
    if data.is_empty() {
        write_packet(out, &meta, id, b"");
    }
    for chunk in data.chunks(MAX_CHUNK_BYTES) {
        write_packet(out, &meta, id, base64::encode(chunk).as_bytes());
    }
}

/// 種類の一覧（`.`）への返事を書く。`mimes` が空なら、データの無い `OK` と `DONE` だけを書く。
///
/// 一覧は、`mime` が `.` の `status=DATA` に、空白で区切った MIME の種類を入れて送る。
pub(super) fn write_read_types_reply<S: AsRef<str>>(
    out: &mut impl Extend<u8>,
    id: &str,
    mimes: &[S],
) {
    read_status(out, id, Status::Ok);
    if !mimes.is_empty() {
        let mut list = Vec::new();
        for (i, m) in mimes.iter().enumerate() {
            if i > 0 {
                list.push(terminal_specs::spec::kitty::clipboard::MIME_SEPARATOR);
            }
            list.extend_from_slice(m.as_ref().as_bytes());
        }
        data_packets(out, id, LIST_MIME_TYPES, &list);
    }
    read_status(out, id, Status::Done);
}

/// データの読み取りへの返事を書く。`items`（MIME の種類とデータ）が空（頼まれた種類のデータが 1 つも無い）なら、
/// データの無い `OK` と `DONE` だけを書く。場所が無いときは [`write_read_error`] を使う。
pub(super) fn write_read_data_reply<'i>(
    out: &mut impl Extend<u8>,
    id: &str,
    items: impl IntoIterator<Item = (&'i str, &'i [u8])>,
) {
    read_status(out, id, Status::Ok);
    for (mime, data) in items {
        data_packets(out, id, mime, data);
    }
    read_status(out, id, Status::Done);
}

#[cfg(test)]
mod tests {
    //! OSC 5522 のパケットの読み取りと返事の書き出し、状態（[`Osc5522`]）の単体テスト。
    //!
    //! パケットの読み方と返事のバイト列は、期待値をバイトのリテラルで書き、テストする側のコードから作らない。
    //! 状態は `Terminal` を通さず、型を直に動かして、出したイベントと返事を見る。パケットは仕様の形の文字列
    //! から [`from_osc`](super::super::from_osc) で読む。ここでは組み立て・上限・どの返事を選ぶかを見る。
    //! `Terminal` の入力から呼ぶ側の答えまでの流れは結合テスト（`tests/clipboard.rs`）に置く。

    use super::super::osc5522::{
        clean_id, mime, mime_types, write_read_data_reply, write_read_error,
        write_read_types_reply, write_write_reply, Osc5522, Packet, Type, MAX_ITEMS,
        MAX_READ_MIMES,
    };
    use super::super::*;
    use crate::support::base64;

    /// 1 つのパケットのデータの上限（規格の値）。
    const CHUNK: usize = 4096;

    fn b64(s: &str) -> String {
        base64::encode(s.as_bytes())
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
        /// `5522;` に続く文字列を、終わりの字 `terminator` の 1 つのパケットとして渡す。
        fn send_with(&mut self, body: &str, terminator: Terminator) {
            let data = format!("5522;{body}");
            let Some(Request::Packet(p)) =
                from_osc(data.as_bytes(), terminator).and_then(|c| c.request())
            else {
                panic!("OSC 5522 のパケットとして読めない: {body:?}");
            };
            // 組み立ての残りは、終わるまで進める
            self.out.extend(self.c.packet(&p).map(|o| match o {
                Output::Finishing(mut f) => loop {
                    if let (_, Some(result)) = f.step() {
                        break f.into_output(result);
                    }
                },
                o => o,
            }));
        }

        fn send(&mut self, body: &str) {
            self.send_with(body, Terminator::St);
        }

        fn take(&mut self) -> Vec<Output> {
            std::mem::take(&mut self.out)
        }

        /// 出したものが、そろった書き込み 1 つだけであること。
        fn write(&mut self) -> ClipboardWrite {
            match self.take().as_slice() {
                [Output::Write { write, .. }] => (**write).clone(),
                other => panic!("expected one write, got {other:?}"),
            }
        }

        /// 出したものが、書き込みの返事 1 つだけであること。その返事が書くバイト列を返す。
        fn reply(&mut self) -> Vec<u8> {
            match self.take().as_slice() {
                [Output::Reply(r)] => out(|o| r.write(o)),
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
            base64::encode(&[0x89, b'P', b'N', b'G'])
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
        h.send_with("type=write:id=a-1", Terminator::Bel);
        h.send_with(
            &format!("type=wdata:mime={m};{}", b64("hel")),
            Terminator::Bel,
        );
        h.send_with(
            &format!("type=wdata:mime={m};{}", b64("lo")),
            Terminator::Bel,
        );
        h.send_with("type=wdata", Terminator::Bel);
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
        let chunk = base64::encode(&vec![0u8; CHUNK]);
        let packet = format!("type=wdata:mime={};{chunk}", b64("a/b"));
        for _ in 0..=(MAX_WRITE_BYTES / CHUNK) {
            h.send(&packet);
        }
        assert_eq!(h.reply(), b"\x1b]5522;type=write:status=EFBIG\x1b\\");
        // エラーのあとは読み捨てる。
        h.send("type=wdata");
        assert!(h.take().is_empty());
    }

    /// 大きさは、塊の分け方によらず、合計で数える。
    #[test]
    fn the_total_counts_every_chunk() {
        let mut h = H::default();
        h.send("type=write");
        let m = b64("a/b");
        for _ in 0..100 {
            h.send(&format!("type=wdata:mime={m};AAA"));
        }
        let p = h.c.pending.as_mut().unwrap();
        assert_eq!(p.total, 300);
        // 数えているのは base64 の長さ。別名を足すときも、戻したあとの大きさにして上限と比べる
        p.total = MAX_WRITE_BYTES;
        h.send(&format!("type=walias:mime={m};{}", b64("c/d")));
        h.send("type=wdata");
        assert!(
            matches!(h.take().as_slice(), [Output::Write { write, .. }] if write.items.len() == 2)
        );
    }

    /// 大きさの合計には、MIME の種類と別名の名前も入る。データが上限ちょうどでも、ふつうの長さの名前は足せる。
    #[test]
    fn the_total_counts_names() {
        for packet in [
            |name: &str| format!("type=wdata:mime={};", b64(name)),
            |name: &str| format!("type=walias:mime={};{}", b64("a/b"), b64(name)),
        ] {
            let mut h = H::default();
            h.send("type=write");
            h.c.pending.as_mut().unwrap().total = MAX_WRITE_BYTES.div_ceil(3) * 4 - 4;
            h.send(&packet("c/d"));
            assert!(h.take().is_empty());
            h.send(&packet(&"x".repeat(1 << 20)));
            assert_eq!(h.reply(), b"\x1b]5522;type=write:status=EFBIG\x1b\\");
        }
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
                Output::Read {
                    id: "r1".into(),
                    location: ClipboardLocation::Clipboard,
                    request: ClipboardReadRequest::Mimes(vec![
                        "text/plain".into(),
                        "image/png".into()
                    ]),
                },
                Output::Read {
                    id: "".into(),
                    location: ClipboardLocation::Primary,
                    request: ClipboardReadRequest::Types,
                },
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
            [Output::Read {
                request: ClipboardReadRequest::Mimes(m),
                ..
            }] => assert_eq!(m.len(), MAX_READ_MIMES),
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

    fn request(data: &[u8]) -> Option<Request<'_>> {
        from_osc(data, Terminator::St)
            .expect("52 か 5522")
            .request()
    }

    fn pkt(data: &[u8]) -> Packet<'_> {
        match request(data) {
            Some(Request::Packet(p)) => p,
            other => panic!("{other:?}"),
        }
    }

    fn out(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut v = Vec::new();
        f(&mut v);
        v
    }

    #[test]
    fn packet_keys() {
        let p = pkt(b"5522;type=wdata:id=a b:mime=dGV4dC9wbGFpbg==;aGk=");
        assert_eq!(p.kind, Some(Type::WriteData));
        assert_eq!(p.id, "a b");
        assert_eq!(p.location, Some(ClipboardLocation::Clipboard));
        assert_eq!(p.mime, Some("dGV4dC9wbGFpbg=="));
        assert_eq!(p.payload, b"aGk=");
        // 後のキーが勝つ。`=` の無いもの・知らないキーは読み飛ばす
        let p = pkt(b"5522;type=read:type=write:loc=primary:junk:pw=x:id=1:id=2");
        assert_eq!(p.kind, Some(Type::Write));
        assert_eq!(p.id, "2");
        assert_eq!(p.location, Some(ClipboardLocation::Primary));
        assert_eq!(p.payload, b"");
        assert_eq!(pkt(b"5522;type=walias").kind, Some(Type::WriteAlias));
        assert_eq!(pkt(b"5522;type=read").kind, Some(Type::Read));
        assert_eq!(pkt(b"5522;type=bogus").kind, None);
        assert_eq!(pkt(b"5522;").kind, None);
        assert_eq!(
            pkt(b"5522;loc=").location,
            Some(ClipboardLocation::Clipboard)
        );
        assert_eq!(pkt(b"5522;loc=secondary").location, None);
        // ペイロードの中の `;` はペイロードのまま
        assert_eq!(pkt(b"5522;type=wdata;a;b").payload, b"a;b");
        // メタデータが UTF-8 でなければ読まない
        assert_eq!(request(b"5522;type=read:id=\xff;"), None);
    }

    #[test]
    fn decoded_contents() {
        assert_eq!(clean_id("a b\x1b[c_+.-日"), "abc_+.-");
        assert_eq!(mime(b"text/plain"), Some("text/plain"));
        assert_eq!(mime(b""), None);
        assert_eq!(mime(b"text plain"), None);
        assert_eq!(mime(b"text\tplain"), None);
        assert_eq!(mime(b"text\x7f"), None);
        assert_eq!(mime(b"\xff"), None);

        let m = mime_types(b"text/plain  image/png\t\nx").unwrap();
        assert_eq!(
            m.iter().collect::<Vec<_>>(),
            ["text/plain", "image/png", "x"]
        );
        assert!(!m.is_list_request());
        // 規格の区切り（空白 1 字）でも分ける
        let sep = terminal_specs::spec::kitty::clipboard::MIME_SEPARATOR;
        let joined = [b"a".as_slice(), &[sep], b"b"].concat();
        assert_eq!(mime_types(&joined).unwrap().iter().count(), 2);
        assert!(mime_types(b".").unwrap().is_list_request());
        assert!(mime_types(b" . ").unwrap().is_list_request());
        assert!(!mime_types(b". .").unwrap().is_list_request());
        assert!(!mime_types(b".x").unwrap().is_list_request());
        assert_eq!(mime_types(b"").unwrap().iter().count(), 0);
        assert_eq!(mime_types(b"\xff"), None);
    }

    #[test]
    fn write_replies() {
        assert_eq!(
            out(|o| write_write_reply(o, "", Ok(()))),
            b"\x1b]5522;type=write:status=DONE\x1b\\"
        );
        assert_eq!(
            out(|o| write_write_reply(o, "a b", Err(ClipboardWriteError::Eperm))),
            b"\x1b]5522;type=write:status=EPERM:id=ab\x1b\\"
        );
        for (e, code) in [
            (ClipboardWriteError::Eio, &b"EIO"[..]),
            (ClipboardWriteError::Einval, b"EINVAL"),
            (ClipboardWriteError::Enosys, b"ENOSYS"),
            (ClipboardWriteError::Ebusy, b"EBUSY"),
            (ClipboardWriteError::Efbig, b"EFBIG"),
        ] {
            let want = [&b"\x1b]5522;type=write:status="[..], code, b"\x1b\\"].concat();
            assert_eq!(out(|o| write_write_reply(o, "", Err(e))), want);
        }
    }

    #[test]
    fn read_replies() {
        assert_eq!(
            out(|o| write_read_error(o, "i", ClipboardReadError::Enosys)),
            b"\x1b]5522;type=read:status=ENOSYS:id=i\x1b\\"
        );
        assert_eq!(
            out(|o| write_read_error(o, "", ClipboardReadError::Eperm)),
            b"\x1b]5522;type=read:status=EPERM\x1b\\"
        );
        assert_eq!(
            out(|o| write_read_error(o, "", ClipboardReadError::Ebusy)),
            b"\x1b]5522;type=read:status=EBUSY\x1b\\"
        );
        assert_eq!(
            out(|o| write_read_data_reply(o, "i", [("text/plain", &b"hi"[..])])),
            &b"\x1b]5522;type=read:status=OK:id=i\x1b\\\
               \x1b]5522;type=read:status=DATA:mime=dGV4dC9wbGFpbg==:id=i;aGk=\x1b\\\
               \x1b]5522;type=read:status=DONE:id=i\x1b\\"[..]
        );
        assert_eq!(
            out(|o| write_read_data_reply(o, "", [("a/b", &b""[..])])),
            &b"\x1b]5522;type=read:status=OK\x1b\\\
               \x1b]5522;type=read:status=DATA:mime=YS9i\x1b\\\
               \x1b]5522;type=read:status=DONE\x1b\\"[..]
        );
        assert_eq!(
            out(|o| write_read_data_reply(o, "", [])),
            &b"\x1b]5522;type=read:status=OK\x1b\\\x1b]5522;type=read:status=DONE\x1b\\"[..]
        );
        assert_eq!(
            out(|o| write_read_types_reply(o, "", &["text/plain", "image/png"])),
            &b"\x1b]5522;type=read:status=OK\x1b\\\
               \x1b]5522;type=read:status=DATA:mime=Lg==;dGV4dC9wbGFpbiBpbWFnZS9wbmc=\x1b\\\
               \x1b]5522;type=read:status=DONE\x1b\\"[..]
        );
        assert_eq!(
            out(|o| write_read_types_reply::<&str>(o, "", &[])),
            &b"\x1b]5522;type=read:status=OK\x1b\\\x1b]5522;type=read:status=DONE\x1b\\"[..]
        );
    }

    #[test]
    fn data_is_split_into_4096_byte_packets() {
        let data = vec![0u8; 4096 * 2 + 1];
        let o = out(|o| write_read_data_reply(o, "", [("a/b", &data[..])]));
        let text = String::from_utf8(o).unwrap();
        let sizes: Vec<usize> = text
            .split("\x1b\\")
            .filter(|p| p.contains("status=DATA"))
            .map(|p| {
                crate::support::base64::decode(p.rsplit(';').next().unwrap().as_bytes())
                    .unwrap()
                    .len()
            })
            .collect();
        assert_eq!(sizes, [4096, 4096, 1]);
    }

    #[test]
    fn error_codes() {
        assert_eq!(
            ClipboardWriteError::from_code("EFBIG"),
            Some(ClipboardWriteError::Efbig)
        );
        assert_eq!(ClipboardWriteError::from_code("DONE"), None);
        assert_eq!(
            ClipboardReadError::from_code("EBUSY"),
            Some(ClipboardReadError::Ebusy)
        );
        // 読み取りの返事には EIO を使わない
        assert_eq!(ClipboardReadError::from_code("EIO"), None);
    }
}
