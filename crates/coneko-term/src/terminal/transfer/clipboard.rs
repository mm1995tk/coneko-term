//! kitty の clipboard protocol（OSC 5522）と xterm の OSC 52 の、組み立てとイベント。
//!
//! 仕様: <https://sw.kovidgoyal.net/kitty/clipboard/>
//!
//! 1 つの OSC を読むことと、PTY へ返す返事のバイト列を書くことは、コーデック
//! （`coneko_term_codec::command::transfer::clipboard`）がする。ここでは、読んだパケットを組み立ててイベント
//! （[`crate::Event::ClipboardWrite`]、[`crate::Event::ClipboardRead`]）にするところと、返事の形を選ぶところまでを
//! 行う。OS のクリップボードにつなぐことと、読み取りを許すかどうかの判断は呼ぶ側（GUI）がする。
//!
//! - 書き込み（`type=write`、`type=wdata`、`type=walias`）は、MIME の種類ごとのデータを溜めて、
//!   終わりの `type=wdata`（`mime` もデータも無い）が来たところで 1 つのイベントにする。別名
//!   （`walias`）は、別名ごとに同じデータを持つ項目に広げる。成功の返事（`status=DONE`）は
//!   呼ぶ側が [`crate::Terminal::clipboard_write_reply`] で出す。
//! - 書き込みのパケットが不正（base64 が読めない、`mime` が無い、`loc` が知らない値）なら `EINVAL`、
//!   大きすぎれば `EFBIG` を、ここですぐ返す。エラーのあとは、次の `type=write` まで書き込みの
//!   パケットを読み捨てる（仕様）。
//! - 読み取り（`type=read`）は、読み取れない形（base64 が読めない、MIME の種類が無い、`loc` が
//!   知らない値）なら黙って捨てる（仕様: 読み取りにはエラーの状態が無い）。
//! - `id` は返事にそのまま入るので、`[a-zA-Z0-9_+.-]` 以外の字は取り除く（仕様）。
//! - 知らない `type` やキーは捨てる。
//!
//! xterm の OSC 52（`OSC 52 ; Pc ; Pd`）も、同じイベントにする。OSC 52 で書くプログラム
//! （Claude Code など）は多く、OSC 5522 だけではその書き込みが届かないため。
//!
//! - 書き込み（`Pd` が base64）は、`text/plain` の項目を 1 つ持つ [`crate::Event::ClipboardWrite`]
//!   にする。OSC 52 には書き込みの返事が無いので、その答えは何も出さない。
//! - 読み取り（`Pd` が `?`）は、`text/plain` を頼む [`crate::Event::ClipboardRead`] にする。答えは
//!   OSC 52 の形（`OSC 52 ; Pc ; base64 ST`）で、頼みと同じ終わりの字（BEL か ST）で出す。
//!   断られた・失敗した・テキストが無いときは、中身の無い返事（`OSC 52 ; Pc ; ST`）にする。
//! - `Pc` は、`c` があるか空なら主のクリップボード、`c` が無くて `p` か `s` があれば primary
//!   selection。secondary selection（`q`）と cut buffer（`0`〜`7`）は扱わず、それだけのときは、
//!   書き込みは捨て、読み取りには中身の無い返事をする。`Pc` に知らない字があれば、シーケンスを
//!   捨てる。
//! - イベントの `id` は、ここで `osc52:` で始まる値を付ける（OSC 5522 の `id` には `:` が
//!   入らないので、混ざらない）。答えの関数は、この `id` を見て返事の形を選ぶ。

use coneko_term_codec::command::transfer::clipboard::{
    self as codec, Packet, Request, Selection, SelectionData, Terminator, Type,
};
use coneko_term_codec::support::base64;

pub use coneko_term_codec::command::transfer::clipboard::{
    ClipboardLocation, ClipboardReadError, ClipboardWriteError,
};

use crate::terminal::state::Sink;
use crate::terminal::Event;
use crate::terminal::Terminal;
use crate::work;

/// 1 つの書き込みの大きさの上限（バイト）。仕様は 64 MB 以上を受けることを求める。
const MAX_WRITE_BYTES: usize = 64 * 1024 * 1024;
/// 1 つの書き込みの MIME の種類の数の上限（別名を広げたあとの数）。
const MAX_ITEMS: usize = 256;
/// 1 つの読み取りの頼みに書ける MIME の種類の数の上限。超えた頼みは捨てる。
const MAX_READ_MIMES: usize = 256;

/// テストで使う、厳密な base64 の読み方。
#[cfg(test)]
pub(in crate::terminal) use base64::decode as decode_base64;
/// テストで使う base64 の書き方。
#[cfg(test)]
pub(in crate::terminal) use base64::encode as encode_base64;

/// 1 つの MIME の種類のデータ。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipboardItem {
    /// MIME の種類（`text/plain` など）。
    pub mime: String,
    /// データ（戻したあとのバイト列）。
    pub data: Vec<u8>,
}

/// そろった書き込み。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipboardWrite {
    /// `id`（無ければ空）。[`crate::Terminal::clipboard_write_reply`] に渡す。
    pub id: String,
    /// 書き込み先。
    pub location: ClipboardLocation,
    /// MIME の種類ごとのデータ。別名は広げてある。
    pub items: Vec<ClipboardItem>,
}

/// 読み取りの頼み。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardReadRequest {
    /// あるデータの種類の一覧がほしい（ペイロードが `.`）。許可は求めなくてよい（仕様）。
    Types,
    /// これらの MIME の種類のデータがほしい（先に書いたものほど優先）。
    Mimes(Vec<String>),
}

/// OSC 5522 のうち、外へ知らせるもの。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::terminal) enum Output {
    /// 書き込みがそろった。
    Event(Event),
    /// 不正な書き込みへの、ターミナル自身の返事。
    Reply(Vec<u8>),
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

/// 組み立て中の書き込みの置き場（同時に 1 つ）と、答えを待つ OSC 52 の読み取り。
#[derive(Debug, Default)]
pub(in crate::terminal) struct Clipboard {
    pending: Option<Pending>,
    /// 答えを待つ OSC 52 の読み取り（古い順）。
    osc52_reads: Vec<Osc52Read>,
    /// OSC 52 のイベントに付けた `id` の通し番号。
    osc52_seq: u64,
}

/// OSC 52 のイベントの `id` の頭。OSC 5522 の `id` には `:` が入らない（[`codec::clean_id`]）。
const OSC52_ID: &str = "osc52:";
/// 答えを待つ OSC 52 の読み取りの数の上限。超えたら古いものを忘れる（その答えは出さない）。
const MAX_OSC52_READS: usize = 64;
const TEXT_PLAIN: &str = "text/plain";

/// 答えを待つ OSC 52 の読み取り。
#[derive(Debug)]
struct Osc52Read {
    id: String,
    /// 返事に入れる `Pc`。
    selection: Vec<u8>,
    /// 頼みの終わりの字（返事も同じ字で終える）。
    terminator: Terminator,
}

impl Clipboard {
    /// 組み立て中のものを捨てる。
    pub(in crate::terminal) fn clear(&mut self) {
        self.pending = None;
        self.osc52_reads.clear();
    }

    /// クリップボードの OSC（52・5522）を 1 つ処理する。
    pub(in crate::terminal) fn command(&mut self, command: codec::Command<'_>) -> Option<Output> {
        match command.request()? {
            Request::Selection(s) => self.osc52(s, command.terminator()),
            Request::Packet(p) => self.osc(p),
        }
    }

    /// OSC 52 を処理する。`terminator` は頼みの終わりの字。
    fn osc52(&mut self, s: Selection<'_>, terminator: Terminator) -> Option<Output> {
        let data = match s.data {
            SelectionData::Query => {
                let selection = s.reply_selection().to_vec();
                let Some(location) = s.location else {
                    let mut out = Vec::new();
                    codec::write_selection_reply(&mut out, &selection, b"", terminator);
                    return Some(Output::Reply(out));
                };
                let id = self.next_osc52_id();
                if self.osc52_reads.len() >= MAX_OSC52_READS {
                    self.osc52_reads.remove(0);
                }
                self.osc52_reads.push(Osc52Read {
                    id: id.clone(),
                    selection,
                    terminator,
                });
                return Some(Output::Event(Event::ClipboardRead {
                    id,
                    location,
                    request: ClipboardReadRequest::Mimes(vec![TEXT_PLAIN.to_string()]),
                }));
            }
            SelectionData::Write(data) => data,
        };
        let location = s.location?;
        if data.len() / 4 * 3 > MAX_WRITE_BYTES {
            return None;
        }
        let data = base64::decode_unpadded(data)?;
        let id = self.next_osc52_id();
        Some(Output::Event(Event::ClipboardWrite(Box::new(
            ClipboardWrite {
                id,
                location,
                items: vec![ClipboardItem {
                    mime: TEXT_PLAIN.to_string(),
                    data,
                }],
            },
        ))))
    }

    fn next_osc52_id(&mut self) -> String {
        self.osc52_seq += 1;
        format!("{OSC52_ID}{}", self.osc52_seq)
    }

    /// 答えを待つ OSC 52 の読み取りを取り出し、`data` を入れた返事にする。待っていなければ空。
    fn answer_osc52(&mut self, id: &str, data: &[u8]) -> Vec<u8> {
        let Some(i) = self.osc52_reads.iter().position(|r| r.id == id) else {
            return Vec::new();
        };
        let r = self.osc52_reads.remove(i);
        let mut out = Vec::new();
        codec::write_selection_reply(&mut out, &r.selection, data, r.terminator);
        out
    }

    /// 書き込みへの返事。OSC 52 の書き込みには返事が無い。
    pub(in crate::terminal) fn reply_write(
        &mut self,
        id: &str,
        result: Result<(), ClipboardWriteError>,
    ) -> Vec<u8> {
        if id.starts_with(OSC52_ID) {
            return Vec::new();
        }
        write_reply(id, result)
    }

    /// 種類の一覧への返事。OSC 52 は一覧を頼まないので、来たら中身の無い返事にする。
    pub(in crate::terminal) fn reply_read_types(&mut self, id: &str, mimes: &[String]) -> Vec<u8> {
        if id.starts_with(OSC52_ID) {
            return self.answer_osc52(id, b"");
        }
        read_types_reply(id, mimes)
    }

    /// データの読み取りへの返事。OSC 52 には、`text/plain` の項目だけを入れる。
    pub(in crate::terminal) fn reply_read_data(
        &mut self,
        id: &str,
        items: &[ClipboardItem],
    ) -> Vec<u8> {
        if id.starts_with(OSC52_ID) {
            let text = items.iter().find(|i| {
                i.mime
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .eq_ignore_ascii_case(TEXT_PLAIN)
            });
            return self.answer_osc52(id, text.map_or(&[][..], |i| &i.data));
        }
        read_data_reply(id, items)
    }

    /// 読み取りの失敗の返事。OSC 52 では中身の無い返事にする。
    pub(in crate::terminal) fn reply_read_error(
        &mut self,
        id: &str,
        e: ClipboardReadError,
    ) -> Vec<u8> {
        if id.starts_with(OSC52_ID) {
            return self.answer_osc52(id, b"");
        }
        read_error_reply(id, e)
    }

    /// OSC 5522 のパケット 1 つを処理する。
    fn osc(&mut self, p: Packet<'_>) -> Option<Output> {
        match p.kind? {
            Type::Write => self.start_write(&p),
            Type::WriteData => self.wdata(&p),
            Type::WriteAlias => self.walias(&p),
            Type::Read => read(&p),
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
fn write_reply(id: &str, result: Result<(), ClipboardWriteError>) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_write_reply(&mut out, id, result);
    out
}

/// 読み取りの失敗の返事（`status=OK` の代わりに送る）。
fn read_error_reply(id: &str, e: ClipboardReadError) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_read_error(&mut out, id, e);
    out
}

/// 種類の一覧（`.`）への返事。`mimes` が空なら、データの無い `OK` と `DONE` だけを返す。
fn read_types_reply(id: &str, mimes: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_read_types_reply(&mut out, id, mimes);
    out
}

/// データの読み取りへの返事。`items` が空なら、データの無い `OK` と `DONE` だけを返す。
fn read_data_reply(id: &str, items: &[ClipboardItem]) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_read_data_reply(
        &mut out,
        id,
        items.iter().map(|i| (i.mime.as_str(), i.data.as_slice())),
    );
    out
}

/// OSC 52・5522。分けて送られた 5522 の書き込みは、最後のパケットで全部をまとめて戻すので、その長さを
/// 仕事量に足す。不正な書き込みへの返事は、返答の残り枠を通す。
pub(in crate::terminal) fn osc(
    clipboard: &mut Clipboard,
    mut sink: Sink<'_>,
    command: codec::Command<'_>,
) {
    match clipboard.command(command) {
        Some(Output::Event(ev)) => {
            if let (codec::Function::Kitty, Event::ClipboardWrite(w)) = (command.function(), &ev) {
                let bytes: usize = w.items.iter().map(|i| i.data.len()).sum();
                sink.charge(work::cells(bytes));
            }
            sink.push_event(ev)
        }
        Some(Output::Reply(bytes)) => sink.reply_bytes(&bytes),
        None => {}
    }
}

// ---- 呼ぶ側の API（クリップボードの頼みへの答え）----

impl Terminal {
    /// クリップボードへの書き込み（[`Event::ClipboardWrite`]）に答える。成功なら `Ok(())`
    /// （`status=DONE`）、書き込みを許さない・できないときはそのエラー。OSC 52 の書き込み（`id` が
    /// `osc52:` で始まるもの）には返事が無いので、何も送らない。
    pub fn clipboard_write_reply(&mut self, id: &str, result: Result<(), ClipboardWriteError>) {
        let out = self.state.clipboard.reply_write(id, result);
        self.queue_output(&out);
    }

    /// 種類の一覧の頼み（[`ClipboardReadRequest::Types`]）に答える。`mimes` が空なら、データの無い `OK` と `DONE` だけを返す。
    /// OSC 52 の読み取りには、中身の無い OSC 52 の返事（`OSC 52 ; Pc ;`）を送る。
    pub fn clipboard_read_reply_types(&mut self, id: &str, mimes: &[String]) {
        let out = self.state.clipboard.reply_read_types(id, mimes);
        self.queue_output(&out);
    }

    /// データの頼み（[`ClipboardReadRequest::Mimes`]）に答える。`items` は、頼まれた種類のうち
    /// 渡せるもの。空なら、データの無い `OK` と `DONE` だけを返す。場所が無いときは `clipboard_read_reply_error` の `Enosys`。
    /// OSC 52 の読み取りには、`text/plain` の項目だけを OSC 52 の形（`OSC 52 ; Pc ; base64`）で送る。
    /// その項目が無ければ中身の無い返事。
    pub fn clipboard_read_reply_data(&mut self, id: &str, items: &[ClipboardItem]) {
        let out = self.state.clipboard.reply_read_data(id, items);
        self.queue_output(&out);
    }

    /// 読み取りの頼み（[`Event::ClipboardRead`]）を断る・失敗を知らせる。許さないなら `Eperm`。
    /// OSC 52 の読み取りには、どのエラーでも中身の無い OSC 52 の返事（`OSC 52 ; Pc ;`）を送る。
    pub fn clipboard_read_reply_error(&mut self, id: &str, error: ClipboardReadError) {
        let out = self.state.clipboard.reply_read_error(id, error);
        self.queue_output(&out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::Terminal;

    /// 1 つのパケットのデータの上限（規格の値）。
    const CHUNK: usize = 4096;

    fn b64(s: &str) -> String {
        encode_base64(s.as_bytes())
    }

    fn run(input: &str) -> (Terminal, Vec<Event>) {
        let mut t = Terminal::new(5, 20);
        t.write(input.as_bytes());
        let ev = t.take_events();
        (t, ev)
    }

    fn write_of(input: &str) -> ClipboardWrite {
        match run(input).1.as_slice() {
            [Event::ClipboardWrite(w)] => (**w).clone(),
            other => panic!("expected one write, got {other:?}"),
        }
    }

    fn item(mime: &str, data: &[u8]) -> ClipboardItem {
        ClipboardItem {
            mime: mime.into(),
            data: data.to_vec(),
        }
    }

    #[test]
    fn base64_roundtrip_and_strictness() {
        for s in ["", "a", "ab", "abc", "abcd", "日本語"] {
            assert_eq!(
                decode_base64(encode_base64(s.as_bytes()).as_bytes()).unwrap(),
                s.as_bytes()
            );
        }
        assert_eq!(encode_base64(b"ab"), "YWI=");
        // 詰め物が無い・途中の詰め物・空白・不正な字・隠れたビットは断る。
        for bad in ["YWI", "YQ==YQ==", "YW I=", "YW*=", "YR==", "====", "Y==="] {
            assert_eq!(decode_base64(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn write_text_and_png() {
        // 仕様の流れ: type=write、MIME ごとの type=wdata、終わりの type=wdata。
        let input = format!(
            "\x1b]5522;type=write\x1b\\\
             \x1b]5522;type=wdata:mime={};{}\x1b\\\
             \x1b]5522;type=wdata:mime={};{}\x1b\\\
             \x1b]5522;type=wdata\x1b\\",
            b64("text/plain"),
            b64("hello"),
            b64("image/png"),
            encode_base64(&[0x89, b'P', b'N', b'G']),
        );
        let w = write_of(&input);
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
        let input = format!(
            "\x1b]5522;type=write:id=a-1\x07\
             \x1b]5522;type=wdata:mime={m};{}\x07\
             \x1b]5522;type=wdata:mime={m};{}\x07\
             \x1b]5522;type=wdata\x07",
            b64("hel"),
            b64("lo"),
            m = b64("text/plain"),
        );
        let w = write_of(&input);
        assert_eq!(w.id, "a-1");
        assert_eq!(w.items, vec![item("text/plain", b"hello")]);
    }

    #[test]
    fn primary_selection_and_id_cleaning() {
        let input = "\x1b]5522;type=write:loc=primary:id=x y/z\x1b\\\x1b]5522;type=wdata\x1b\\";
        let w = write_of(input);
        assert_eq!(w.location, ClipboardLocation::Primary);
        assert_eq!(w.id, "xyz");
        assert!(w.items.is_empty());
    }

    #[test]
    fn payloads_split_off_the_4_boundary_are_joined_before_decoding() {
        let m = b64("text/plain");
        // "abc" = YWJj を YW と Jj に分ける。
        let w = write_of(&format!(
            "\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime={m};YW\x1b\\\x1b]5522;type=wdata:mime={m};Jj\x1b\\\x1b]5522;type=wdata\x1b\\"
        ));
        assert_eq!(w.items, vec![item("text/plain", b"abc")]);
        // 途中の詰め物（YWI= + YWJj）は、つなげると不正。
        let (mut t, ev) = run(&format!(
            "\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime={m};YWI=\x1b\\\x1b]5522;type=wdata:mime={m};YWJj\x1b\\\x1b]5522;type=wdata\x1b\\"
        ));
        assert!(ev.is_empty());
        assert_eq!(t.take_output(), b"\x1b]5522;type=write:status=EINVAL\x1b\\");
    }

    #[test]
    fn aliases_become_items() {
        let input = format!(
            "\x1b]5522;type=write\x1b\\\
             \x1b]5522;type=walias:mime={};{}\x1b\\\
             \x1b]5522;type=wdata:mime={};{}\x1b\\\
             \x1b]5522;type=wdata\x1b\\",
            b64("text/plain"),
            b64("text/plain;charset=utf-8 UTF8_STRING"),
            b64("text/plain"),
            b64("hi"),
        );
        let w = write_of(&input);
        assert_eq!(
            w.items,
            vec![
                item("text/plain", b"hi"),
                item("text/plain;charset=utf-8", b"hi"),
                item("UTF8_STRING", b"hi"),
            ]
        );
    }

    #[test]
    fn no_event_until_the_end_packet() {
        let input = format!(
            "\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime={};{}\x1b\\",
            b64("text/plain"),
            b64("hi")
        );
        let (mut t, ev) = run(&input);
        assert!(ev.is_empty());
        assert!(t.take_output().is_empty());
    }

    #[test]
    fn invalid_base64_is_einval_and_later_packets_are_ignored() {
        let input = format!(
            "\x1b]5522;type=write:id=w\x1b\\\
             \x1b]5522;type=wdata:mime={};!!!!\x1b\\\
             \x1b]5522;type=wdata:mime={};{}\x1b\\\
             \x1b]5522;type=wdata\x1b\\",
            b64("text/plain"),
            b64("text/plain"),
            b64("hi"),
        );
        let (mut t, ev) = run(&input);
        assert!(ev.is_empty());
        assert_eq!(
            t.take_output(),
            b"\x1b]5522;type=write:status=EINVAL:id=w\x1b\\"
        );
        // 次の type=write からは、また受ける。
        t.write(b"\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata\x1b\\");
        assert_eq!(t.take_events().len(), 1);
    }

    #[test]
    fn missing_mime_with_data_and_unknown_loc_are_einval() {
        let (mut t, ev) = run(&format!(
            "\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata;{}\x1b\\",
            b64("x")
        ));
        assert!(ev.is_empty());
        assert_eq!(t.take_output(), b"\x1b]5522;type=write:status=EINVAL\x1b\\");
        let (mut t, ev) = run("\x1b]5522;type=write:loc=nowhere\x1b\\\x1b]5522;type=wdata\x1b\\");
        assert!(ev.is_empty());
        assert_eq!(t.take_output(), b"\x1b]5522;type=write:status=EINVAL\x1b\\");
    }

    #[test]
    fn too_big_is_efbig() {
        let mut t = Terminal::new(5, 20);
        t.write(b"\x1b]5522;type=write\x1b\\");
        let chunk = encode_base64(&vec![0u8; CHUNK]);
        let packet = format!("\x1b]5522;type=wdata:mime={};{chunk}\x1b\\", b64("a/b"));
        for _ in 0..=(MAX_WRITE_BYTES / CHUNK) {
            t.write(packet.as_bytes());
        }
        assert_eq!(t.take_output(), b"\x1b]5522;type=write:status=EFBIG\x1b\\");
        // エラーのあとは読み捨てる。
        t.write(b"\x1b]5522;type=wdata\x1b\\");
        assert!(t.take_events().is_empty());
    }

    #[test]
    fn read_mimes_and_list() {
        let input = format!(
            "\x1b]5522;type=read:id=r1;{}\x1b\\\x1b]5522;type=read:loc=primary;{}\x1b\\",
            b64("text/plain image/png"),
            b64("."),
        );
        let (_, ev) = run(&input);
        assert_eq!(
            ev,
            vec![
                Event::ClipboardRead {
                    id: "r1".into(),
                    location: ClipboardLocation::Clipboard,
                    request: ClipboardReadRequest::Mimes(vec![
                        "text/plain".into(),
                        "image/png".into()
                    ]),
                },
                Event::ClipboardRead {
                    id: "".into(),
                    location: ClipboardLocation::Primary,
                    request: ClipboardReadRequest::Types,
                },
            ]
        );
    }

    #[test]
    fn bad_reads_are_dropped_silently() {
        for input in [
            "\x1b]5522;type=read;!!!!\x1b\\".to_string(),
            "\x1b]5522;type=read\x1b\\".to_string(),
            format!("\x1b]5522;type=read;{}\x1b\\", b64("  ")),
            format!("\x1b]5522;type=read:loc=x;{}\x1b\\", b64("text/plain")),
            "\x1b]5522;type=nope\x1b\\".to_string(),
        ] {
            let (mut t, ev) = run(&input);
            assert!(ev.is_empty(), "{input:?}");
            assert!(t.take_output().is_empty(), "{input:?}");
        }
    }

    #[test]
    fn write_replies() {
        assert_eq!(
            write_reply("", Ok(())),
            b"\x1b]5522;type=write:status=DONE\x1b\\"
        );
        assert_eq!(
            write_reply("a b", Err(ClipboardWriteError::Eperm)),
            b"\x1b]5522;type=write:status=EPERM:id=ab\x1b\\"
        );
    }

    #[test]
    fn read_replies() {
        let text = b64("text/plain");
        assert_eq!(
            read_data_reply("i", &[item("text/plain", b"hi")]),
            format!(
                "\x1b]5522;type=read:status=OK:id=i\x1b\\\
                 \x1b]5522;type=read:status=DATA:mime={text}:id=i;aGk=\x1b\\\
                 \x1b]5522;type=read:status=DONE:id=i\x1b\\"
            )
            .into_bytes()
        );
        assert_eq!(
            read_types_reply("", &["text/plain".into(), "image/png".into()]),
            format!(
                "\x1b]5522;type=read:status=OK\x1b\\\
                 \x1b]5522;type=read:status=DATA:mime=Lg==;{}\x1b\\\
                 \x1b]5522;type=read:status=DONE\x1b\\",
                b64("text/plain image/png")
            )
            .into_bytes()
        );
        assert_eq!(
            read_data_reply("", &[]),
            b"\x1b]5522;type=read:status=OK\x1b\\\x1b]5522;type=read:status=DONE\x1b\\"
        );
        assert_eq!(
            read_error_reply("", ClipboardReadError::Eperm),
            b"\x1b]5522;type=read:status=EPERM\x1b\\"
        );
    }

    #[test]
    fn read_data_is_chunked_at_4096_bytes() {
        let data = vec![7u8; CHUNK * 2 + 1];
        let out = String::from_utf8(read_data_reply("", &[item("a/b", &data)])).unwrap();
        // OK + 3 つのデータ + DONE。
        assert_eq!(out.matches("\x1b]5522;").count(), 5);
        let payloads: Vec<&str> = out
            .split("\x1b\\")
            .filter(|p| p.contains("status=DATA"))
            .map(|p| p.rsplit(';').next().unwrap())
            .collect();
        let lens: Vec<usize> = payloads
            .iter()
            .map(|p| decode_base64(p.as_bytes()).unwrap().len())
            .collect();
        assert_eq!(lens, vec![CHUNK, CHUNK, 1]);
    }

    #[test]
    fn mode_5522_is_known_to_decrqm() {
        let mut t = Terminal::new(5, 20);
        t.write(b"\x1b[?5522$p");
        assert_eq!(t.take_output(), b"\x1b[?5522;2$y");
        t.write(b"\x1b[?5522h\x1b[?5522$p");
        assert!(t.modes().clipboard_paste_events);
        assert_eq!(t.take_output(), b"\x1b[?5522;1$y");
    }

    #[test]
    fn terminal_replies_reach_the_output() {
        let mut t = Terminal::new(5, 20);
        t.clipboard_write_reply("w", Ok(()));
        t.clipboard_read_reply_error("r", ClipboardReadError::Eperm);
        assert_eq!(
            t.take_output(),
            b"\x1b]5522;type=write:status=DONE:id=w\x1b\\\x1b]5522;type=read:status=EPERM:id=r\x1b\\"
        );
    }
}

#[cfg(test)]
mod osc52_tests {
    use super::*;
    use crate::terminal::Terminal;

    fn events(t: &mut Terminal, input: &str) -> Vec<Event> {
        t.write(input.as_bytes());
        t.take_events()
    }

    #[test]
    fn write_becomes_a_text_plain_clipboard_write() {
        let mut t = Terminal::new(5, 20);
        let ev = events(&mut t, "\x1b]52;c;aGVsbG8g5pel5pys\x07");
        let [Event::ClipboardWrite(w)] = ev.as_slice() else {
            panic!("expected one write, got {ev:?}");
        };
        assert_eq!(w.location, ClipboardLocation::Clipboard);
        assert_eq!(
            w.items,
            vec![ClipboardItem {
                mime: "text/plain".into(),
                data: "hello 日本".as_bytes().to_vec(),
            }]
        );
        // OSC 52 には書き込みの返事が無い。
        let id = w.id.clone();
        t.clipboard_write_reply(&id, Ok(()));
        t.clipboard_write_reply(&id, Err(ClipboardWriteError::Enosys));
        assert_eq!(t.take_output(), b"");
    }

    #[test]
    fn write_selection_and_padding() {
        let mut t = Terminal::new(5, 20);
        let loc = |t: &mut Terminal, s: &str| match events(t, s).as_slice() {
            [Event::ClipboardWrite(w)] => Some((w.location, w.items[0].data.clone())),
            [] => None,
            other => panic!("{other:?}"),
        };
        // ST で終わっても、`Pc` が空でも、主のクリップボード。
        assert_eq!(
            loc(&mut t, "\x1b]52;;YWI=\x1b\\"),
            Some((ClipboardLocation::Clipboard, b"ab".to_vec()))
        );
        assert_eq!(
            loc(&mut t, "\x1b]52;sc;YQ==\x07").map(|l| l.0),
            Some(ClipboardLocation::Clipboard)
        );
        assert_eq!(
            loc(&mut t, "\x1b]52;p;YQ==\x07").map(|l| l.0),
            Some(ClipboardLocation::Primary)
        );
        assert_eq!(
            loc(&mut t, "\x1b]52;s;YQ==\x07").map(|l| l.0),
            Some(ClipboardLocation::Primary)
        );
        // `q`（secondary selection）が混ざっても、`c` があれば主のクリップボード。
        assert_eq!(
            loc(&mut t, "\x1b]52;cq;YQ==\x07").map(|l| l.0),
            Some(ClipboardLocation::Clipboard)
        );
        // 詰め物を省いた base64 も受ける。
        assert_eq!(
            loc(&mut t, "\x1b]52;c;YWI\x07"),
            Some((ClipboardLocation::Clipboard, b"ab".to_vec()))
        );
        // secondary selection・cut buffer だけ・知らない字・読めない base64 は捨てる。
        assert_eq!(loc(&mut t, "\x1b]52;0;YQ==\x07"), None);
        assert_eq!(loc(&mut t, "\x1b]52;q;YQ==\x07"), None);
        assert_eq!(loc(&mut t, "\x1b]52;x;YQ==\x07"), None);
        assert_eq!(loc(&mut t, "\x1b]52;c;Y\x07"), None);
        assert_eq!(loc(&mut t, "\x1b]52;c;!!!!\x07"), None);
        assert_eq!(t.take_output(), b"");
    }

    #[test]
    fn read_is_answered_in_the_osc52_form() {
        let mut t = Terminal::new(5, 20);
        let ev = events(&mut t, "\x1b]52;c;?\x07");
        let [Event::ClipboardRead {
            id,
            location,
            request,
        }] = ev.as_slice()
        else {
            panic!("expected one read, got {ev:?}");
        };
        assert_eq!(*location, ClipboardLocation::Clipboard);
        assert_eq!(
            *request,
            ClipboardReadRequest::Mimes(vec!["text/plain".into()])
        );
        let id = id.clone();
        t.clipboard_read_reply_data(
            &id,
            &[
                ClipboardItem {
                    mime: "image/png".into(),
                    data: vec![1, 2],
                },
                ClipboardItem {
                    mime: "text/plain;charset=utf-8".into(),
                    data: b"ab".to_vec(),
                },
            ],
        );
        // 頼みと同じ BEL で終える。
        assert_eq!(t.take_output(), b"\x1b]52;c;YWI=\x07");
        // 2 度目の答えは出さない。
        t.clipboard_read_reply_data(
            &id,
            &[ClipboardItem {
                mime: "text/plain".into(),
                data: b"x".to_vec(),
            }],
        );
        assert_eq!(t.take_output(), b"");
    }

    #[test]
    fn refused_or_failed_reads_get_an_empty_reply() {
        let mut t = Terminal::new(5, 20);
        for e in [
            ClipboardReadError::Eperm,
            ClipboardReadError::Ebusy,
            ClipboardReadError::Enosys,
        ] {
            let ev = events(&mut t, "\x1b]52;p;?\x1b\\");
            let [Event::ClipboardRead { id, location, .. }] = ev.as_slice() else {
                panic!("{ev:?}");
            };
            assert_eq!(*location, ClipboardLocation::Primary);
            let id = id.clone();
            t.clipboard_read_reply_error(&id, e);
            assert_eq!(t.take_output(), b"\x1b]52;p;\x1b\\");
        }
        // テキストが無ければ、中身の無い返事。
        let ev = events(&mut t, "\x1b]52;;?\x07");
        let [Event::ClipboardRead { id, .. }] = ev.as_slice() else {
            panic!("{ev:?}");
        };
        let id = id.clone();
        t.clipboard_read_reply_data(&id, &[]);
        assert_eq!(t.take_output(), b"\x1b]52;c;\x07");
        // cut buffer だけの読み取りは、イベントにせず中身の無い返事。
        assert!(events(&mut t, "\x1b]52;0;?\x07").is_empty());
        assert_eq!(t.take_output(), b"\x1b]52;0;\x07");
    }

    #[test]
    fn osc5522_replies_are_unchanged() {
        let mut t = Terminal::new(5, 20);
        t.write(b"\x1b]52;c;?\x07");
        t.take_events();
        // OSC 52 の読み取りを待っていても、OSC 5522 の答えはいつもの形。
        t.clipboard_read_reply_error("r", ClipboardReadError::Eperm);
        assert_eq!(
            t.take_output(),
            b"\x1b]5522;type=read:status=EPERM:id=r\x1b\\"
        );
    }
}
