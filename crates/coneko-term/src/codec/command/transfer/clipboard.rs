//! クリップボードの命令（xterm の OSC 52 と kitty の OSC 5522）と、その返答の書き出し。
//!
//! 番号・キー・値・区切りの定義は `terminal-control-functions` の `xterm` と `kitty::clipboard` のものを使う。
//!
//! ここは、1 つの OSC を読んで値にすること（[`Command::request`]）と、base64 を戻した後の中身を読むこと
//! （[`clean_id`]・[`mime`]・[`mime_types`]）と、返答のバイト列を書くことだけをする。分けて送られた書き込みの
//! 組み立て・端末の上限・イベント・OSC 52 の読み取りの返事待ち、OS のクリップボードとの連携と、読み取りを
//! 許すかどうかの判断は、端末本体と呼ぶ側が持つ。

use std::io::Write as _;

use terminal_control_functions::kitty::clipboard::{
    is_identifier_byte, MetadataKey, Status, KEY_SEPARATOR, KEY_VALUE_SEPARATOR, LIST_MIME_TYPES,
    MAX_CHUNK_BYTES, METADATA_END,
};
use terminal_control_functions::kitty::OperatingSystemCommand as KittyOsc;
use terminal_control_functions::xterm::{self, OperatingSystemCommand as XtermOsc};

pub use crate::vt::osc::Terminator;
use crate::vt::{base64, osc};
/// OSC 5522 の `type` の値（[`Packet::kind`]）。
pub use terminal_control_functions::kitty::clipboard::Type;

/// どちらのクリップボードか。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClipboardLocation {
    /// OS の主のクリップボード（`loc` が無いとき）。
    #[default]
    Clipboard,
    /// primary selection（`loc=primary`）。
    Primary,
}

/// 書き込みの返事のエラー。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClipboardWriteError {
    /// 入出力のエラー。
    Eio,
    /// パケットが不正。
    Einval,
    /// 書き込み先（primary selection）が無い。
    Enosys,
    /// 許されない。
    Eperm,
    /// 一時的に使えない。
    Ebusy,
    /// 大きすぎる。
    Efbig,
}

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
}

/// 読み取りの返事のエラー。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClipboardReadError {
    /// 頼まれた場所が無い（`loc=primary` に対応していないなど）。
    Enosys,
    /// 許されない。
    Eperm,
    /// 一時的に使えない。
    Ebusy,
}

impl ClipboardReadError {
    fn status(self) -> Status {
        match self {
            ClipboardReadError::Enosys => Status::NotSupported,
            ClipboardReadError::Eperm => Status::PermissionDenied,
            ClipboardReadError::Ebusy => Status::Busy,
        }
    }
}

/// クリップボードの OSC の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// xterm の OSC 52（`52 ; Pc ; Pd`）。
    Selection,
    /// kitty の OSC 5522（`5522 ; メタデータ ; ペイロード`）。
    Kitty,
}

/// クリップボードの OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    function: Function,
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// OSC の種類。
    pub fn function(self) -> Function {
        self.function
    }

    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        match self.function {
            Function::Selection => u32::from(XtermOsc::ManipulateSelectionData),
            Function::Kitty => u32::from(KittyOsc::Clipboard),
        }
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`52;c;?` など）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        osc::split(self.data).1
    }

    /// OSC の終わり。
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// 中身を読む。Ps の後に `;` が無いもの、読めない形のものは `None`。
    ///
    /// - OSC 52: `Pc ; Pd` の `;` が無い、`Pc` に知らない字がある（`c` `p` `q` `s` `0`〜`7` 以外）。
    /// - OSC 5522: メタデータが UTF-8 でない。
    pub fn request(self) -> Option<Request<'a>> {
        let sep = self.data.iter().position(|&b| b == METADATA_END)?;
        let rest = &self.data[sep + 1..];
        match self.function {
            Function::Selection => selection(rest).map(Request::Selection),
            Function::Kitty => packet(rest).map(Request::Packet),
        }
    }
}

/// クリップボードの OSC の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request<'a> {
    /// OSC 52。
    Selection(Selection<'a>),
    /// OSC 5522 のパケット 1 つ。
    Packet(Packet<'a>),
}

/// OSC 52 の中身（`Pc ; Pd`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection<'a> {
    /// `Pc`。字は `c` `p` `q` `s` `0`〜`7` だけと確かめてある。
    pub selection: &'a [u8],
    /// 読み書きする場所。`c` があるか `Pc` が空なら主のクリップボード、`c` が無くて `p` か `s` があれば
    /// primary selection。secondary selection（`q`）と cut buffer（`0`〜`7`）だけのときは `None`
    /// （扱わない）。
    pub location: Option<ClipboardLocation>,
    /// `Pd`。
    pub data: SelectionData<'a>,
}

impl<'a> Selection<'a> {
    /// 読み取りの返答に書く `Pc`。`Pc` が空なら `c`（主のクリップボードを読んだので）。
    pub fn reply_selection(&self) -> &'a [u8] {
        const CLIPBOARD: &[u8] = &[xterm::Selection::Clipboard as u8];
        if self.selection.is_empty() {
            CLIPBOARD
        } else {
            self.selection
        }
    }
}

/// OSC 52 の `Pd`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionData<'a> {
    /// `?`。読み取りの頼み。
    Query,
    /// 書き込むデータ（base64 のまま。[`crate::vt::base64::decode_unpadded`] で戻す）。
    Write(&'a [u8]),
}

fn selection(rest: &[u8]) -> Option<Selection<'_>> {
    let sep = rest.iter().position(|&b| b == METADATA_END)?;
    let (pc, pd) = (&rest[..sep], &rest[sep + 1..]);
    if !pc.iter().all(|&b| xterm::Selection::try_from(b).is_ok()) {
        return None;
    }
    let has = |s: xterm::Selection| pc.contains(&u8::from(s));
    let location = if pc.is_empty() || has(xterm::Selection::Clipboard) {
        Some(ClipboardLocation::Clipboard)
    } else if has(xterm::Selection::Primary) || has(xterm::Selection::Select) {
        Some(ClipboardLocation::Primary)
    } else {
        None
    };
    let data = if pd == [xterm::QUERY] {
        SelectionData::Query
    } else {
        SelectionData::Write(pd)
    };
    Some(Selection {
        selection: pc,
        location,
        data,
    })
}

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

fn packet(rest: &[u8]) -> Option<Packet<'_>> {
    let (meta, payload) = osc::split(rest);
    let meta = std::str::from_utf8(meta).ok()?;
    let mut p = Packet {
        kind: None,
        id: "",
        location: Some(ClipboardLocation::Clipboard),
        mime: None,
        payload,
    };
    for kv in meta.split(KEY_SEPARATOR as char) {
        let Some((k, v)) = kv.split_once(KEY_VALUE_SEPARATOR as char) else {
            continue;
        };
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
    use terminal_control_functions::kitty::clipboard::Location;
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
pub fn clean_id(id: &str) -> String {
    id.chars()
        .filter(|&c| c.is_ascii() && is_identifier_byte(c as u8))
        .collect()
}

/// OSC 5522 の `mime` を base64 から戻したものを、MIME の種類として読む。UTF-8 で、空でなく、制御文字と
/// 空白を含まないものだけを受ける。
pub fn mime(decoded: &[u8]) -> Option<&str> {
    let mime = std::str::from_utf8(decoded).ok()?;
    (!mime.is_empty() && !mime.chars().any(|c| c.is_control() || c.is_whitespace())).then_some(mime)
}

/// OSC 5522 の `type=read`・`type=walias` のペイロードを base64 から戻したものを、MIME の種類の並びとして
/// 読む。UTF-8 でなければ `None`。
pub fn mime_types(decoded: &[u8]) -> Option<MimeTypes<'_>> {
    std::str::from_utf8(decoded)
        .ok()
        .map(|text| MimeTypes { text })
}

/// MIME の種類の並び（[`mime_types`]）。
///
/// 仕様の区切りは空白 1 字（`kitty::clipboard::MIME_SEPARATOR`）だが、変更の前の挙動を保つため、ほかの
/// ASCII の空白（タブ・改行など）も区切りとして受け、続いた区切りは 1 つとして読む。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MimeTypes<'a> {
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

// ---- PTY へ送る返答 ----

/// `ESC ] 5522 ; 鍵 [: id=…] [; 中身] ESC \` を書く。`id` は取り除いてから書く。
fn write_packet(out: &mut Vec<u8>, meta: &[(MetadataKey, &str)], id: &str, payload: &[u8]) {
    osc::write_start(out);
    let _ = write!(out, "{}", u32::from(KittyOsc::Clipboard));
    out.push(METADATA_END);
    for (i, (k, v)) in meta.iter().enumerate() {
        if i > 0 {
            out.push(KEY_SEPARATOR);
        }
        out.extend_from_slice(k.name().as_bytes());
        out.push(KEY_VALUE_SEPARATOR);
        out.extend_from_slice(v.as_bytes());
    }
    let id = clean_id(id);
    if !id.is_empty() {
        out.push(KEY_SEPARATOR);
        out.extend_from_slice(MetadataKey::Identifier.name().as_bytes());
        out.push(KEY_VALUE_SEPARATOR);
        out.extend_from_slice(id.as_bytes());
    }
    if !payload.is_empty() {
        out.push(METADATA_END);
        out.extend_from_slice(payload);
    }
    Terminator::St.write(out);
}

/// 書き込みの返事を書く。成功なら `status=DONE`、失敗ならそのエラー。
pub fn write_write_reply(out: &mut Vec<u8>, id: &str, result: Result<(), ClipboardWriteError>) {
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
pub fn write_read_error(out: &mut Vec<u8>, id: &str, e: ClipboardReadError) {
    read_status(out, id, e.status());
}

fn read_status(out: &mut Vec<u8>, id: &str, status: Status) {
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
fn data_packets(out: &mut Vec<u8>, id: &str, mime: &str, data: &[u8]) {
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
pub fn write_read_types_reply<S: AsRef<str>>(out: &mut Vec<u8>, id: &str, mimes: &[S]) {
    read_status(out, id, Status::Ok);
    if !mimes.is_empty() {
        let mut list = Vec::new();
        for (i, m) in mimes.iter().enumerate() {
            if i > 0 {
                list.push(terminal_control_functions::kitty::clipboard::MIME_SEPARATOR);
            }
            list.extend_from_slice(m.as_ref().as_bytes());
        }
        data_packets(out, id, LIST_MIME_TYPES, &list);
    }
    read_status(out, id, Status::Done);
}

/// データの読み取りへの返事を書く。`items`（MIME の種類とデータ）が空（頼まれた種類のデータが 1 つも無い）なら、
/// データの無い `OK` と `DONE` だけを書く。場所が無いときは [`write_read_error`] を使う。
pub fn write_read_data_reply<'i>(
    out: &mut Vec<u8>,
    id: &str,
    items: impl IntoIterator<Item = (&'i str, &'i [u8])>,
) {
    read_status(out, id, Status::Ok);
    for (mime, data) in items {
        data_packets(out, id, mime, data);
    }
    read_status(out, id, Status::Done);
}

/// OSC 52 の読み取りへの返事（`ESC ] 52 ; Pc ; base64`）を、`terminator` で終えて書く。
pub fn write_selection_reply(
    out: &mut Vec<u8>,
    selection: &[u8],
    data: &[u8],
    terminator: Terminator,
) {
    osc::write_start(out);
    let _ = write!(out, "{}", u32::from(XtermOsc::ManipulateSelectionData));
    out.push(METADATA_END);
    out.extend_from_slice(selection);
    out.push(METADATA_END);
    out.extend_from_slice(base64::encode(data).as_bytes());
    terminator.write(out);
}

/// OSC の中身をクリップボードの命令にする。Ps（最初の `;` の前）がちょうど `52` か `5522` でなければ `None`
/// （`0052` などは扱わない）。中身が読めない形でも `Some` を返す（[`Command::request`] が `None`）。
#[inline]
pub fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    let number = osc::number(osc::split(data).0)?;
    let function = match XtermOsc::try_from(number) {
        Ok(XtermOsc::ManipulateSelectionData) => Function::Selection,
        _ => match KittyOsc::try_from(number) {
            Ok(KittyOsc::Clipboard) => Function::Kitty,
            _ => return None,
        },
    };
    Some(Command {
        function,
        data,
        terminator: Terminator::from_bell(bell_terminated),
    })
}

#[cfg(test)]
mod tests {
    //! クリップボードの命令のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

    use super::*;
    use crate::terminal::decode::testing::{decode_all_splits, Ev};

    fn request(data: &[u8]) -> Option<Request<'_>> {
        from_osc(data, false).expect("52 か 5522").request()
    }

    fn sel(data: &[u8]) -> Selection<'_> {
        match request(data) {
            Some(Request::Selection(s)) => s,
            other => panic!("{other:?}"),
        }
    }

    fn pkt(data: &[u8]) -> Packet<'_> {
        match request(data) {
            Some(Request::Packet(p)) => p,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn numbers() {
        let c = from_osc(b"52;c;?", true).unwrap();
        assert_eq!(c.function(), Function::Selection);
        assert_eq!(c.number(), 52);
        assert_eq!(c.text(), b"c;?");
        assert_eq!(c.data(), b"52;c;?");
        assert_eq!(c.terminator(), Terminator::Bel);
        let c = from_osc(b"5522;type=read", false).unwrap();
        assert_eq!(c.function(), Function::Kitty);
        assert_eq!(c.number(), 5522);
        assert_eq!(c.terminator(), Terminator::St);
        for other in [
            &b"052;c;?"[..],
            b"05522;type=read",
            b"53;c;?",
            b"5523;",
            b"",
            b"x",
        ] {
            assert_eq!(from_osc(other, false), None, "{other:?}");
        }
        // `;` が無ければ、命令ではあるが中身は読まない
        assert_eq!(from_osc(b"52", false).unwrap().request(), None);
        assert_eq!(from_osc(b"5522", false).unwrap().request(), None);
    }

    #[test]
    fn selection_locations() {
        let s = sel(b"52;c;?");
        assert_eq!(s.selection, b"c");
        assert_eq!(s.location, Some(ClipboardLocation::Clipboard));
        assert_eq!(s.data, SelectionData::Query);
        assert_eq!(s.reply_selection(), b"c");
        let s = sel(b"52;;aGk=");
        assert_eq!(s.location, Some(ClipboardLocation::Clipboard));
        assert_eq!(s.data, SelectionData::Write(b"aGk="));
        assert_eq!(s.reply_selection(), b"c");
        assert_eq!(sel(b"52;pc;?").location, Some(ClipboardLocation::Clipboard));
        assert_eq!(sel(b"52;p;?").location, Some(ClipboardLocation::Primary));
        assert_eq!(sel(b"52;s0;?").location, Some(ClipboardLocation::Primary));
        assert_eq!(sel(b"52;s0;?").reply_selection(), b"s0");
        assert_eq!(sel(b"52;q;?").location, None);
        assert_eq!(sel(b"52;01234567;?").location, None);
        // `?` のほかに字があれば書き込み
        assert_eq!(sel(b"52;c;??").data, SelectionData::Write(b"??"));
        assert_eq!(sel(b"52;c;").data, SelectionData::Write(b""));
    }

    #[test]
    fn selection_rejections() {
        assert_eq!(request(b"52;c"), None);
        assert_eq!(request(b"52;"), None);
        assert_eq!(request(b"52;x;?"), None);
        assert_eq!(request(b"52;c8;?"), None);
        assert_eq!(request(b"52;C;?"), None);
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
        let sep = terminal_control_functions::kitty::clipboard::MIME_SEPARATOR;
        let joined = [b"a".as_slice(), &[sep], b"b"].concat();
        assert_eq!(mime_types(&joined).unwrap().iter().count(), 2);
        assert!(mime_types(b".").unwrap().is_list_request());
        assert!(mime_types(b" . ").unwrap().is_list_request());
        assert!(!mime_types(b". .").unwrap().is_list_request());
        assert!(!mime_types(b".x").unwrap().is_list_request());
        assert_eq!(mime_types(b"").unwrap().iter().count(), 0);
        assert_eq!(mime_types(b"\xff"), None);
    }

    fn out(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut v = Vec::new();
        f(&mut v);
        v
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
                crate::vt::base64::decode(p.rsplit(';').next().unwrap().as_bytes())
                    .unwrap()
                    .len()
            })
            .collect();
        assert_eq!(sizes, [4096, 4096, 1]);
    }

    #[test]
    fn selection_reply() {
        assert_eq!(
            out(|o| write_selection_reply(o, b"c", b"hi", Terminator::Bel)),
            b"\x1b]52;c;aGk=\x07"
        );
        assert_eq!(
            out(|o| write_selection_reply(o, b"p", b"", Terminator::St)),
            b"\x1b]52;p;\x1b\\"
        );
    }

    /// クリップボードの命令を続けて送る。
    /// 番号、本文、終端が隣の命令と混ざらず、先頭にゼロのある番号は未解釈のまま届く。
    #[test]
    fn clipboard_osc_is_typed() {
        let events = decode_all_splits(
            b"\x1b]52;c;?\x07\x1b]5522;type=read;Lg==\x1b\\\x1b]052;c;?\x07\x1b]5522\x07",
        );
        let kinds: Vec<(&str, Vec<u8>, bool)> = events
            .iter()
            .map(|e| match e {
                Ev::Clipboard { data, bell, .. } => ("clipboard", data.clone(), *bell),
                Ev::Osc(data, bell) => ("raw", data.clone(), *bell),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("clipboard", b"52;c;?".to_vec(), true),
                ("clipboard", b"5522;type=read;Lg==".to_vec(), false),
                // 先頭が `0` の Ps は型を割り当てない
                ("raw", b"052;c;?".to_vec(), true),
                ("clipboard", b"5522".to_vec(), true),
            ]
        );
    }
}
