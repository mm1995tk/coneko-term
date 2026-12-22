//! kitty の file transfer protocol（OSC 5113）: 命令の読み取りと返事の書き出し、セッションごとの quiet。
//!
//! 仕様: <https://sw.kovidgoyal.net/kitty/file-transfer-protocol/>
//!
//! キー・値・区切りの定義は `terminal-control-functions` の `kitty::file_transfer` のものを使う。
//!
//! ここでは、クライアント（ssh 先のプログラム）が送る命令を読んでイベント
//! （[`crate::Event::FileTransfer`]）にするところと、その答え（`ac=status`・`ac=file`・`ac=data`・
//! `ac=end_data`）を PTY へ出すバイト列にするところまでを行う。許すかどうかの判断、ファイルの
//! 読み書き、パスの検査は呼ぶ側（GUI）がする。coneko-term はファイルを読まず、書かず、`zip=zlib`
//! の圧縮も読み解かない（バイト列のまま渡す）。rsync の署名と差分（`tt=rsync`）もバイト列のまま
//! 渡し、`tt` の値だけを伝える。
//!
//! - 読むのは `ac=send`・`receive`・`file`・`data`・`end_data`・`finish`・`cancel`。`ac=status` など
//!   クライアントから来ないものは捨てる。
//! - 鍵や値が知らないもの・読めないものは捨てる（`ac` が無い・知らない、`id` が空か `safe_string`
//!   でない、`file` に `fid` か `n` が無い、base64 や数が読めない、`ft`・`zip`・`tt`・`q` が知らない値）。
//!   知らない鍵は仕様どおり無視する。捨てたものに返事は出さない。
//! - `q`（quiet）は、`send`・`receive` で受けた値をセッションの `id` ごとに覚え（新しい 32 個まで）、
//!   [`FileTransfer::status`] の返事から省く。`q=1` は成功の知らせ（`OK`・`STARTED`・`PROGRESS`・`CANCELED`）を、
//!   `q=2` はエラーも省く。データとファイルの一覧は省かない。
//!
//! 1 つの OSC を読んで値にすること（[`Command::request`]）と、返事のバイト列を書くこと（[`write_status`]・
//! [`write_listing`]・[`write_data`]）は、バイト列と命令の型だけを扱う関数にしてある。状態（[`FileTransfer`]）は、
//! セッションごとの `q` を覚えて返事を省くかを決めることと、base64 を戻してイベントにすることだけをする。
//! PTY からの命令には返事を出さない（返事は全部、呼ぶ側の公開のメソッドから出る）。
//!
//! # 数と語の読み方
//!
//! 変更の前の読み方を保つ。OSC 72（[`super::dnd`]）とは読み方が違う。
//!
//! - 整数（`mod`・`prm`・`sz`）: 先頭の `-` を 1 つだけ受け、`+` は受けない。先頭の `0` は受ける。`i64` に
//!   収まらなければ命令を読まない。`-1` は指定なし。`sz` は負なら指定なし、`prm` は `u32` に収まらなければ指定なし。
//! - `q`: 字の並びがちょうど `0`・`1`・`2` のときだけ受ける。ほかは命令を読まない。
//! - `ac`・`ft`・`zip`・`tt`: 字の並びで規格の名前と比べる。知らない名前なら命令を読まない。`ac=status` は
//!   規格にあるが、端末からプログラムへ送るものなので、端末に来たら読まない。
//! - `id`・`fid`・`pr`: 空でなく、`safe_string` の字だけ。
//! - 同じキーが何度もあれば後のものを読み、`=` の無い項目と知らないキーは読み飛ばす。

use std::collections::VecDeque;
use std::io::Write as _;

use terminal_control_functions::kitty::file_transfer::{
    is_safe_string_byte, Action, Compression, FileType as SpecFileType, Key, TransmissionType,
    ERROR_SEPARATOR, KEY_SEPARATOR, KEY_VALUE_SEPARATOR, MAX_CHUNK_BYTES, UNSPECIFIED,
};
use terminal_control_functions::kitty::OperatingSystemCommand as KittyOsc;

use crate::support::vt::osc::Terminator;
use crate::support::vt::{base64, osc};
use crate::terminal::outbox::Outbox;
use crate::terminal::Event;
use crate::terminal::Terminal;
/// `st` の値のうち成功を表すもの（[`ReplyStatus::Success`]）と、`q` の値（[`Start::quiet`]）。
pub use terminal_control_functions::kitty::file_transfer::{Quiet, Status};

/// ファイルの種類（`ft`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileType {
    /// 普通のファイル（`regular`。`ft` が無いとき）。
    #[default]
    Regular,
    /// ディレクトリ。
    Directory,
    /// シンボリックリンク。
    Symlink,
    /// ハードリンク（`link`）。
    Link,
}

impl FileType {
    fn parse(s: &str) -> Option<FileType> {
        Some(match SpecFileType::try_from(s.as_bytes()).ok()? {
            SpecFileType::Regular => FileType::Regular,
            SpecFileType::Directory => FileType::Directory,
            SpecFileType::Symlink => FileType::Symlink,
            SpecFileType::Link => FileType::Link,
        })
    }

    fn name(self) -> &'static str {
        match self {
            FileType::Regular => SpecFileType::Regular,
            FileType::Directory => SpecFileType::Directory,
            FileType::Symlink => SpecFileType::Symlink,
            FileType::Link => SpecFileType::Link,
        }
        .name()
    }
}

/// データの圧縮の印（`zip`）。coneko-term は圧縮を読み解かない。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileCompression {
    /// 圧縮しない（`none`。`zip` が無いとき）。
    #[default]
    None,
    /// zlib（RFC 1950）。
    Zlib,
}

/// 送り方（`tt`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileTransmission {
    /// ファイルのデータをそのまま送る（`simple`。`tt` が無いとき）。
    #[default]
    Simple,
    /// rsync の署名と差分を送る。
    Rsync,
}

/// 状態の返事のエラー（POSIX の記号名）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileTransferError {
    /// 許されない（利用者が断った、など）。
    Eperm,
    /// 無い。
    Enoent,
    /// すでにある。
    Eexist,
    /// ディレクトリだった。
    Eisdir,
    /// ディレクトリではなかった。
    Enotdir,
    /// 権限が無い。
    Eacces,
    /// 不正。
    Einval,
    /// 入出力のエラー。
    Eio,
    /// 大きすぎる。
    Efbig,
    /// 空きが無い。
    Enospc,
}

impl FileTransferError {
    fn code(self) -> &'static str {
        match self {
            FileTransferError::Eperm => "EPERM",
            FileTransferError::Enoent => "ENOENT",
            FileTransferError::Eexist => "EEXIST",
            FileTransferError::Eisdir => "EISDIR",
            FileTransferError::Enotdir => "ENOTDIR",
            FileTransferError::Eacces => "EACCES",
            FileTransferError::Einval => "EINVAL",
            FileTransferError::Eio => "EIO",
            FileTransferError::Efbig => "EFBIG",
            FileTransferError::Enospc => "ENOSPC",
        }
    }
}

/// 受け取りの一覧（`ac=file`）の 1 つの項目。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTransferListing {
    /// クライアントの頼み（`ac=file`）の `fid`。ディレクトリを広げた項目は、頼みと同じ値。
    /// `[0-9A-Za-z_:./@-]` の字だけであること（使えない字を含むと、答えの `fid` を出さない）。
    pub request_id: String,
    /// この項目自身の `fid`（`st` に入る）。`[0-9A-Za-z_:./@-]` の字だけであること。
    pub entry_id: String,
    /// 絶対パス。
    pub name: String,
    /// 種類。
    pub file_type: FileType,
    /// 更新時刻（ナノ秒）。
    pub mtime: Option<i64>,
    /// 権限のビット。
    pub permissions: Option<u32>,
    /// 大きさ（バイト）。
    pub size: Option<u64>,
    /// 入っているディレクトリの `entry_id`。
    pub parent: Option<String>,
    /// リンクの先（ハードリンクとシンボリックリンクだけ。一覧にある先なら、その `entry_id`。
    /// シンボリックリンクで一覧に無ければ、リンクの先のパス）。
    pub data: Option<Vec<u8>>,
}

/// ファイルの転送の OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        u32::from(KittyOsc::FileTransfer)
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        osc::split(self.data).1
    }

    /// OSC の終わり。
    #[cfg(test)]
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// 中身を読む。Ps の後に `;` が無い、UTF-8 でない、`ac` が無い・知らない・`status`、`id` が不正、値が
    /// 読めないものは `None`（モジュールの説明の「数と語の読み方」）。
    pub fn request(self) -> Option<Request<'a>> {
        let sep = self.data.iter().position(|&b| b == KEY_SEPARATOR)?;
        let f = Fields::parse(std::str::from_utf8(&self.data[sep + 1..]).ok()?);
        let id = safe_id(f.id)?;
        Some(match Action::try_from(f.ac?.as_bytes()).ok()? {
            Action::Send => Request::Send(f.start(id)?),
            Action::Receive => Request::Receive(f.start(id)?),
            Action::File => Request::File(f.file(id)?),
            Action::Data => Request::Data(f.data(id, false)?),
            Action::EndData => Request::Data(f.data(id, true)?),
            Action::Finish => Request::Finish { id },
            Action::Cancel => Request::Cancel { id },
            // `ac=status` は端末から送るもの
            Action::Status => return None,
        })
    }
}

/// ファイルの転送の命令の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request<'a> {
    /// `ac=send`。
    Send(Start<'a>),
    /// `ac=receive`。
    Receive(Start<'a>),
    /// `ac=file`。
    File(File<'a>),
    /// `ac=data`・`ac=end_data`。
    Data(Data<'a>),
    /// `ac=finish`。
    Finish {
        /// セッションの `id`。
        id: &'a str,
    },
    /// `ac=cancel`。
    Cancel {
        /// セッションの `id`。
        id: &'a str,
    },
}

/// `ac=send`・`ac=receive` の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Start<'a> {
    /// セッションの `id`。
    pub id: &'a str,
    /// `pw`（base64 のまま）。
    pub bypass: Option<&'a str>,
    /// `q`（省略は全部答える）。
    pub quiet: Quiet,
    /// `sz`。
    pub paths: Option<u64>,
}

/// `ac=file` の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct File<'a> {
    /// セッションの `id`。
    pub id: &'a str,
    /// `fid`。
    pub file_id: &'a str,
    /// `n`（base64 のまま）。
    pub name: &'a str,
    /// `ft`。
    pub file_type: FileType,
    /// `zip`。
    pub compression: FileCompression,
    /// `tt`。
    pub transmission: FileTransmission,
    /// `mod`。
    pub mtime: Option<i64>,
    /// `prm`。
    pub permissions: Option<u32>,
    /// `sz`。
    pub size: Option<u64>,
    /// `pr`。
    pub parent: Option<&'a str>,
}

/// `ac=data`・`ac=end_data` の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Data<'a> {
    /// セッションの `id`。
    pub id: &'a str,
    /// `fid`。
    pub file_id: &'a str,
    /// `d`（base64 のまま）。
    pub data: Option<&'a str>,
    /// `end_data` か。
    pub end: bool,
}

/// `pw`・`n`・`d` の base64 を戻す（厳密な読み方）。読めなければ `None`。
fn decode(value: &str) -> Option<Vec<u8>> {
    base64::decode(value.as_bytes())
}

#[derive(Default)]
struct Fields<'a> {
    ac: Option<&'a str>,
    zip: Option<&'a str>,
    ft: Option<&'a str>,
    tt: Option<&'a str>,
    id: Option<&'a str>,
    fid: Option<&'a str>,
    pw: Option<&'a str>,
    q: Option<&'a str>,
    mtime: Option<&'a str>,
    prm: Option<&'a str>,
    sz: Option<&'a str>,
    n: Option<&'a str>,
    pr: Option<&'a str>,
    d: Option<&'a str>,
}

/// 10 進の整数（先頭の `-` は 1 つ。`+` は受けない）。
fn int(s: &str) -> Option<i64> {
    let digits = s.strip_prefix('-').unwrap_or(s);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// 省かれたとき、または `-1`（指定なし）のとき `Some(None)`。読めなければ `None`。
fn opt_int(s: Option<&str>) -> Option<Option<i64>> {
    match s {
        None => Some(None),
        Some(s) => int(s).map(|n| (n != UNSPECIFIED).then_some(n)),
    }
}

fn opt_unsigned(s: Option<&str>) -> Option<Option<u64>> {
    Some(opt_int(s)?.and_then(|n| u64::try_from(n).ok()))
}

fn is_safe(s: &str) -> bool {
    s.bytes().all(is_safe_string_byte)
}

fn safe_id(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty() && is_safe(s))
}

impl<'a> Fields<'a> {
    fn parse(text: &'a str) -> Fields<'a> {
        let mut f = Fields::default();
        for kv in text.split(KEY_SEPARATOR as char) {
            let Some((k, v)) = kv.split_once(KEY_VALUE_SEPARATOR as char) else {
                continue;
            };
            let slot = match Key::try_from(k.as_bytes()) {
                Ok(Key::Action) => &mut f.ac,
                Ok(Key::Compression) => &mut f.zip,
                Ok(Key::FileType) => &mut f.ft,
                Ok(Key::TransmissionType) => &mut f.tt,
                Ok(Key::Id) => &mut f.id,
                Ok(Key::FileId) => &mut f.fid,
                Ok(Key::Bypass) => &mut f.pw,
                Ok(Key::Quiet) => &mut f.q,
                Ok(Key::ModificationTime) => &mut f.mtime,
                Ok(Key::Permissions) => &mut f.prm,
                Ok(Key::Size) => &mut f.sz,
                Ok(Key::Name) => &mut f.n,
                Ok(Key::Parent) => &mut f.pr,
                Ok(Key::Data) => &mut f.d,
                Ok(Key::Status) | Err(_) => continue,
            };
            *slot = Some(v);
        }
        f
    }

    fn start(&self, id: &'a str) -> Option<Start<'a>> {
        let quiet = match self.q {
            None => Quiet::Verbose,
            Some(q) => Quiet::try_from(osc::number(q.as_bytes())?).ok()?,
        };
        Some(Start {
            id,
            bypass: self.pw,
            quiet,
            paths: opt_unsigned(self.sz)?,
        })
    }

    fn file(&self, id: &'a str) -> Option<File<'a>> {
        let parent = match self.pr {
            None => None,
            Some(p) => Some(safe_id(Some(p))?),
        };
        Some(File {
            id,
            file_id: safe_id(self.fid)?,
            name: self.n?,
            file_type: match self.ft {
                None => FileType::Regular,
                Some(s) => FileType::parse(s)?,
            },
            compression: match self.zip {
                None => FileCompression::None,
                Some(s) => match Compression::try_from(s.as_bytes()).ok()? {
                    Compression::None => FileCompression::None,
                    Compression::Zlib => FileCompression::Zlib,
                },
            },
            transmission: match self.tt {
                None => FileTransmission::Simple,
                Some(s) => match TransmissionType::try_from(s.as_bytes()).ok()? {
                    TransmissionType::Simple => FileTransmission::Simple,
                    TransmissionType::Rsync => FileTransmission::Rsync,
                },
            },
            mtime: opt_int(self.mtime)?,
            permissions: opt_int(self.prm)?.and_then(|n| u32::try_from(n).ok()),
            size: opt_unsigned(self.sz)?,
            parent,
        })
    }

    fn data(&self, id: &'a str, end: bool) -> Option<Data<'a>> {
        Some(Data {
            id,
            file_id: safe_id(self.fid)?,
            data: self.d,
            end,
        })
    }
}

// ---- PTY へ出す返事 ----

/// 組み立て中の `ESC ] 5113 ; ac=… ; id=… ; … ESC \`。
struct Packet<'o> {
    out: &'o mut Vec<u8>,
}

impl<'o> Packet<'o> {
    fn new(out: &'o mut Vec<u8>, action: Action, id: &str) -> Packet<'o> {
        osc::write_start(out);
        let _ = write!(out, "{}", u32::from(KittyOsc::FileTransfer));
        let mut p = Packet { out };
        p.raw(Key::Action, action.name().as_bytes());
        p.safe(Key::Id, Some(id));
        p
    }

    fn raw(&mut self, key: Key, value: &[u8]) {
        self.out.push(KEY_SEPARATOR);
        self.out.extend_from_slice(key.name().as_bytes());
        self.out.push(KEY_VALUE_SEPARATOR);
        self.out.extend_from_slice(value);
    }

    fn number(&mut self, key: Key, value: impl std::fmt::Display) {
        self.raw(key, value.to_string().as_bytes());
    }

    /// `safe_string` の鍵。使えない字を含む値は出さない。
    fn safe(&mut self, key: Key, value: Option<&str>) {
        if let Some(v) = value.filter(|v| is_safe(v)) {
            self.raw(key, v.as_bytes());
        }
    }

    fn b64(&mut self, key: Key, value: &[u8]) {
        if !value.is_empty() {
            self.raw(key, base64::encode(value).as_bytes());
        }
    }

    fn finish(self) {
        Terminator::St.write(self.out);
    }
}

/// 状態の返事の `st`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::terminal) enum ReplyStatus<'a> {
    /// 成功（`OK`・`STARTED`・`PROGRESS`・`CANCELED`）。
    Success(Status),
    /// 失敗（`CODE[:message]`）。
    Error(FileTransferError, &'a str),
}

/// 状態の返事（`ac=status`）の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::terminal) struct StatusReply<'a> {
    /// セッションの `id`。
    pub id: &'a str,
    /// `fid`。
    pub file_id: Option<&'a str>,
    /// `st`。
    pub status: ReplyStatus<'a>,
    /// `sz`。
    pub size: Option<u64>,
    /// `tt=rsync` を付けるか。
    pub rsync: bool,
    /// `n`。
    pub name: Option<&'a str>,
}

/// 状態の返事（`ac=status`）を書く。`q` で省くかどうかは呼ぶ側が決める。
fn write_status(out: &mut Vec<u8>, reply: &StatusReply<'_>) {
    let mut p = Packet::new(out, Action::Status, reply.id);
    p.safe(Key::FileId, reply.file_id);
    let st = match reply.status {
        ReplyStatus::Success(s) => s.name().as_bytes().to_vec(),
        ReplyStatus::Error(e, msg) => {
            let mut st = e.code().as_bytes().to_vec();
            if !msg.is_empty() {
                st.push(ERROR_SEPARATOR);
                st.extend_from_slice(msg.as_bytes());
            }
            st
        }
    };
    p.b64(Key::Status, &st);
    if let Some(n) = reply.size {
        p.number(Key::Size, n);
    }
    if reply.rsync {
        p.raw(
            Key::TransmissionType,
            TransmissionType::Rsync.name().as_bytes(),
        );
    }
    if let Some(name) = reply.name {
        p.b64(Key::Name, name.as_bytes());
    }
    p.finish();
}

/// 受け取りの一覧の 1 項目（`ac=file`）を書く。
fn write_listing(out: &mut Vec<u8>, id: &str, l: &FileTransferListing) {
    let mut p = Packet::new(out, Action::File, id);
    p.safe(Key::FileId, Some(&l.request_id));
    // `st` は base64_string。一覧では、この項目自身の `fid` が入る。
    p.b64(Key::Status, l.entry_id.as_bytes());
    p.b64(Key::Name, l.name.as_bytes());
    p.raw(Key::FileType, l.file_type.name().as_bytes());
    if let Some(m) = l.mtime {
        p.number(Key::ModificationTime, m);
    }
    if let Some(m) = l.permissions {
        p.number(Key::Permissions, m);
    }
    if let Some(s) = l.size {
        p.number(Key::Size, s);
    }
    p.safe(Key::Parent, l.parent.as_deref());
    if let Some(d) = &l.data {
        p.b64(Key::Data, d);
    }
    p.finish();
}

/// データを 4096 バイトごとのパケットにして書く。`last` なら、最後のパケットを `end_data` にする
/// （データが空なら、データの無い `end_data` 1 つ）。
fn write_data(out: &mut Vec<u8>, id: &str, file_id: &str, bytes: &[u8], last: bool) {
    let mut chunks: Vec<&[u8]> = bytes.chunks(MAX_CHUNK_BYTES).collect();
    if last && chunks.is_empty() {
        chunks.push(&[]);
    }
    let n = chunks.len();
    for (i, c) in chunks.into_iter().enumerate() {
        let action = if last && i + 1 == n {
            Action::EndData
        } else {
            Action::Data
        };
        let mut p = Packet::new(out, action, id);
        p.safe(Key::FileId, Some(file_id));
        p.b64(Key::Data, c);
        p.finish();
    }
}

/// OSC の中身をファイルの転送の命令にする。Ps（最初の `;` の前）がちょうど `5113` でなければ `None`
/// （`05113` などは扱わない）。中身が読めない形でも `Some` を返す（[`Command::request`] が `None`）。
#[inline]
pub(in crate::terminal) fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    let number = osc::number(osc::split(data).0)?;
    (KittyOsc::try_from(number) == Ok(KittyOsc::FileTransfer)).then_some(Command {
        data,
        terminator: Terminator::from_bell(bell_terminated),
    })
}

/// quiet を覚えるセッションの数の上限。
const MAX_SESSIONS: usize = 32;

/// `ac=send`・`ac=receive` が運ぶ、セッションの始まり。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTransferStart {
    /// セッションの `id`。
    pub id: String,
    /// `pw` を戻した文字列（仕様では `sha256:<hash>`）。無ければ `None`。比べるのは呼ぶ側。
    pub bypass: Option<String>,
    /// `q`（0 が全部返す、1 がエラーだけ、2 が何も返さない）。返事から省くのは coneko-term がする。
    pub quiet: u8,
    /// `sz`。`receive` が頼むパスの数。
    pub paths: Option<u64>,
}

/// `ac=file`: 送る側が決めたファイルの情報、または受け取る側が頼むパス。向きはセッションの種類で決まる。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTransferFile {
    /// セッションの `id`。
    pub id: String,
    /// `fid`。
    pub file_id: String,
    /// `n`（戻したパス。UTF-8）。
    pub name: String,
    /// `ft`。
    pub file_type: FileType,
    /// `zip`。
    pub compression: FileCompression,
    /// `tt`。
    pub transmission: FileTransmission,
    /// `mod`（ナノ秒。無ければ `None`）。
    pub mtime: Option<i64>,
    /// `prm`（無ければ `None`）。
    pub permissions: Option<u32>,
    /// `sz`（無ければ `None`）。
    pub size: Option<u64>,
    /// `pr`。
    pub parent: Option<String>,
}

/// `ac=data`・`ac=end_data`: ファイルのデータの 1 つのパケット。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTransferData {
    /// セッションの `id`。
    pub id: String,
    /// `fid`。
    pub file_id: String,
    /// `d` を戻したバイト列（無ければ空）。圧縮や rsync の印があっても、そのまま。
    pub data: Vec<u8>,
    /// `end_data` か（そのファイルのデータの終わり）。
    pub end: bool,
}

/// クライアントが送った命令。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileTransferEvent {
    /// `ac=send`: クライアントがファイルを送りたい。許すなら [`crate::Terminal::file_transfer_ok`]、
    /// 断るなら [`crate::Terminal::file_transfer_refuse`] で答える。答えが来るまで、クライアントは
    /// 次の命令を送らない。
    Send(FileTransferStart),
    /// `ac=receive`: クライアントがファイルを受け取りたい。答え方は `Send` と同じ。
    Receive(FileTransferStart),
    /// `ac=file`。
    File(FileTransferFile),
    /// `ac=data`・`ac=end_data`。
    Data(FileTransferData),
    /// `ac=finish`: クライアントがセッションを閉じた。
    Finish {
        /// セッションの `id`。
        id: String,
    },
    /// `ac=cancel`: クライアントが取り消した。[`crate::Terminal::file_transfer_canceled`] で答える。
    Cancel {
        /// セッションの `id`。
        id: String,
    },
}

/// 覚えているセッションの quiet。
#[derive(Debug, Default)]
pub(in crate::terminal) struct FileTransfer {
    quiet: VecDeque<(String, Quiet)>,
}

impl FileTransfer {
    pub(in crate::terminal) fn clear(&mut self) {
        self.quiet.clear();
    }

    fn remember(&mut self, id: &str, quiet: Quiet) {
        self.quiet.retain(|(i, _)| i != id);
        if self.quiet.len() >= MAX_SESSIONS {
            self.quiet.pop_front();
        }
        self.quiet.push_back((id.to_string(), quiet));
    }

    fn quiet_of(&self, id: &str) -> Quiet {
        self.quiet
            .iter()
            .find(|(i, _)| i == id)
            .map_or(Quiet::Verbose, |&(_, q)| q)
    }

    /// 命令を読んでイベントにする。読めないもの・base64 が戻せないものは `None`（返事は出さない）。
    pub(in crate::terminal) fn command(&mut self, command: Command<'_>) -> Option<Event> {
        let ev = event(command.request()?)?;
        if let FileTransferEvent::Send(s) | FileTransferEvent::Receive(s) = &ev {
            let quiet = Quiet::try_from(u32::from(s.quiet)).unwrap_or(Quiet::Verbose);
            self.remember(&s.id, quiet);
        }
        Some(Event::FileTransfer(Box::new(ev)))
    }

    /// 状態の返事を `out` に書く。quiet に従って省くときは書かない。
    pub(in crate::terminal) fn status(&self, out: &mut Vec<u8>, reply: &StatusReply<'_>) {
        let is_error = matches!(reply.status, ReplyStatus::Error(..));
        match self.quiet_of(reply.id) {
            Quiet::Silent => return,
            Quiet::Errors if !is_error => return,
            Quiet::Verbose | Quiet::Errors => {}
        }
        write_status(out, reply);
    }
}

/// base64 の UTF-8 を戻す。
fn text(value: &str) -> Option<String> {
    String::from_utf8(decode(value)?).ok()
}

fn start(s: Start<'_>) -> Option<FileTransferStart> {
    let bypass = match s.bypass {
        None => None,
        Some(pw) => Some(text(pw)?),
    };
    Some(FileTransferStart {
        id: s.id.to_string(),
        bypass,
        quiet: u32::from(s.quiet) as u8,
        paths: s.paths,
    })
}

fn event(request: Request<'_>) -> Option<FileTransferEvent> {
    Some(match request {
        Request::Send(s) => FileTransferEvent::Send(start(s)?),
        Request::Receive(s) => FileTransferEvent::Receive(start(s)?),
        Request::File(f) => FileTransferEvent::File(FileTransferFile {
            id: f.id.to_string(),
            file_id: f.file_id.to_string(),
            name: text(f.name)?,
            file_type: f.file_type,
            compression: f.compression,
            transmission: f.transmission,
            mtime: f.mtime,
            permissions: f.permissions,
            size: f.size,
            parent: f.parent.map(str::to_string),
        }),
        Request::Data(d) => FileTransferEvent::Data(FileTransferData {
            id: d.id.to_string(),
            file_id: d.file_id.to_string(),
            data: match d.data {
                None => Vec::new(),
                Some(d) => decode(d)?,
            },
            end: d.end,
        }),
        Request::Finish { id } => FileTransferEvent::Finish { id: id.to_string() },
        Request::Cancel { id } => FileTransferEvent::Cancel { id: id.to_string() },
    })
}

/// OSC 5113。PTY からの命令には返事を出さない（返事は `Terminal::file_transfer_*` から出る）。
pub(in crate::terminal) fn osc(
    file_transfer: &mut FileTransfer,
    outbox: &mut Outbox,
    command: Command<'_>,
) {
    if let Some(ev) = file_transfer.command(command) {
        outbox.push_event(ev);
    }
}

// ---- 呼ぶ側の API（ファイル転送の命令への答え）----

impl Terminal {
    /// ファイル転送のセッションの始まり（[`FileTransferEvent::Send`]・[`FileTransferEvent::Receive`]）を
    /// 許す（`status=OK`）。`file_id` が `Some` なら、そのファイル（ディレクトリ）の受け付け。
    /// `size` は書き終えたバイト数（`end_data` のあと）、`name` は受け取りの一覧の終わりに付ける
    /// ホームディレクトリ。`q` に従って、省くことがある。
    pub fn file_transfer_ok(
        &mut self,
        id: &str,
        file_id: Option<&str>,
        size: Option<u64>,
        name: Option<&str>,
    ) {
        self.file_transfer_status(StatusReply {
            id,
            file_id,
            status: ReplyStatus::Success(Status::Ok),
            size,
            rsync: false,
            name,
        });
    }

    /// ファイルを受け付けた（`status=STARTED`）。`rsync` は、署名を送れる（`tt=rsync`）とき。
    pub fn file_transfer_started(&mut self, id: &str, file_id: &str, rsync: bool) {
        self.file_transfer_status(StatusReply {
            id,
            file_id: Some(file_id),
            status: ReplyStatus::Success(Status::Started),
            size: None,
            rsync,
            name: None,
        });
    }

    /// データのパケットを書いた（`status=PROGRESS`）。`written` は、ここまでに書いたバイト数。
    pub fn file_transfer_progress(&mut self, id: &str, file_id: &str, written: u64) {
        self.file_transfer_status(StatusReply {
            id,
            file_id: Some(file_id),
            status: ReplyStatus::Success(Status::Progress),
            size: Some(written),
            rsync: false,
            name: None,
        });
    }

    /// エラーで答える。`file_id` が `None` ならセッション全体のエラー（`finish` のときなど）。
    /// `message` は省いてよい。
    pub fn file_transfer_error(
        &mut self,
        id: &str,
        file_id: Option<&str>,
        error: FileTransferError,
        message: &str,
    ) {
        self.file_transfer_status(StatusReply {
            id,
            file_id,
            status: ReplyStatus::Error(error, message),
            size: None,
            rsync: false,
            name: None,
        });
    }

    /// セッションの始まりを断る（`status=EPERM:User refused the transfer`）。
    pub fn file_transfer_refuse(&mut self, id: &str) {
        self.file_transfer_error(
            id,
            None,
            FileTransferError::Eperm,
            "User refused the transfer",
        );
    }

    /// 取り消し（[`FileTransferEvent::Cancel`]）に答える（`status=CANCELED`）。
    pub fn file_transfer_canceled(&mut self, id: &str) {
        self.file_transfer_status(StatusReply {
            id,
            file_id: None,
            status: ReplyStatus::Success(Status::Canceled),
            size: None,
            rsync: false,
            name: None,
        });
    }

    /// 受け取りの一覧に項目を 1 つ足す（`ac=file`）。全部並べたら、`file_transfer_ok` に `name`
    /// （ホームディレクトリ）を付けて終える。
    pub fn file_transfer_listing(&mut self, id: &str, entry: &FileTransferListing) {
        self.state
            .outbox
            .send_with(|out| write_listing(out, id, entry));
    }

    /// 受け取るファイルのデータを送る（`ac=data`、4096 バイトごとのパケット）。`last` が真なら、
    /// 最後のパケットを `end_data` にする（`bytes` が空でも `end_data` を 1 つ送る）。圧縮と rsync の
    /// 差分は、呼ぶ側が作ったバイト列をそのまま渡す。
    pub fn file_transfer_data(&mut self, id: &str, file_id: &str, bytes: &[u8], last: bool) {
        self.state
            .outbox
            .send_with(|out| write_data(out, id, file_id, bytes, last));
    }

    fn file_transfer_status(&mut self, reply: StatusReply) {
        self.state
            .outbox
            .send_with(|out| self.state.file_transfer.status(out, &reply));
    }
}

#[cfg(test)]
mod tests {
    //! ファイルの転送の命令のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

    use super::*;
    use crate::terminal::decode::testing::{decode_all_splits, Ev};
    use crate::terminal::transfer::clipboard::{decode_base64, encode_base64};
    use crate::terminal::Terminal;

    fn request_of(data: &[u8]) -> Option<Request<'_>> {
        from_osc(data, false).expect("5113").request()
    }

    fn written(f: impl FnOnce(&mut Vec<u8>)) -> String {
        let mut out = Vec::new();
        f(&mut out);
        String::from_utf8(out).unwrap()
    }

    fn start(data: &[u8]) -> Option<Start<'_>> {
        match request_of(data)? {
            Request::Send(s) => Some(s),
            other => panic!("{other:?}"),
        }
    }

    fn file(data: &[u8]) -> Option<File<'_>> {
        match request_of(data)? {
            Request::File(f) => Some(f),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn numbers_and_semicolon() {
        let c = from_osc(b"5113;ac=finish;id=a", true).unwrap();
        assert_eq!(c.number(), 5113);
        assert_eq!(c.text(), b"ac=finish;id=a");
        assert_eq!(c.data(), b"5113;ac=finish;id=a");
        assert_eq!(c.terminator(), Terminator::Bel);
        for other in [&b"05113;ac=finish;id=a"[..], b"5112;", b"", b"511"] {
            assert_eq!(from_osc(other, false), None, "{other:?}");
        }
        assert_eq!(request_of(b"5113"), None);
        assert_eq!(request_of(b"5113;"), None);
    }

    #[test]
    fn actions() {
        assert_eq!(
            request_of(b"5113;ac=finish;id=a"),
            Some(Request::Finish { id: "a" })
        );
        assert_eq!(
            request_of(b"5113;ac=cancel;id=a"),
            Some(Request::Cancel { id: "a" })
        );
        assert_eq!(
            request_of(b"5113;ac=data;id=a;fid=f;d=AQID"),
            Some(Request::Data(Data {
                id: "a",
                file_id: "f",
                data: Some("AQID"),
                end: false
            }))
        );
        assert_eq!(
            request_of(b"5113;ac=end_data;id=a;fid=f"),
            Some(Request::Data(Data {
                id: "a",
                file_id: "f",
                data: None,
                end: true
            }))
        );
        // 端末から送るもの・知らないもの・無いもの
        for bad in [
            &b"5113;ac=status;id=a"[..],
            b"5113;ac=Send;id=a",
            b"5113;id=a",
            b"5113;ac=send",
            b"5113;ac=send;id=",
            b"5113;ac=send;id=a b",
            b"5113;ac=send;id=\xff",
            b"5113;ac=data;id=a",
        ] {
            assert_eq!(request_of(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn start_values() {
        assert_eq!(
            start(b"5113;ac=send;id=s;pw=c2hhMjU2Ong=;q=1;sz=3"),
            Some(Start {
                id: "s",
                bypass: Some("c2hhMjU2Ong="),
                quiet: Quiet::Errors,
                paths: Some(3),
            })
        );
        let s = start(b"5113;ac=send;id=s").unwrap();
        assert_eq!((s.quiet, s.paths, s.bypass), (Quiet::Verbose, None, None));
        assert_eq!(
            start(b"5113;ac=send;id=s;q=2").unwrap().quiet,
            Quiet::Silent
        );
        // `q` は字の並びで比べる
        for bad in [
            &b"5113;ac=send;id=s;q=01"[..],
            b"5113;ac=send;id=s;q=+1",
            b"5113;ac=send;id=s;q=3",
            b"5113;ac=send;id=s;q=",
        ] {
            assert_eq!(start(bad), None, "{bad:?}");
        }
        assert!(matches!(
            request_of(b"5113;ac=receive;id=r;sz=2"),
            Some(Request::Receive(Start { paths: Some(2), .. }))
        ));
    }

    #[test]
    fn integers_take_minus_but_not_plus() {
        let sz = |data: &[u8]| start(data).map(|s| s.paths);
        assert_eq!(sz(b"5113;ac=send;id=s;sz=03"), Some(Some(3)));
        assert_eq!(sz(b"5113;ac=send;id=s;sz=-1"), Some(None));
        assert_eq!(sz(b"5113;ac=send;id=s;sz=-2"), Some(None));
        assert_eq!(sz(b"5113;ac=send;id=s;sz=+3"), None);
        assert_eq!(sz(b"5113;ac=send;id=s;sz=--3"), None);
        assert_eq!(sz(b"5113;ac=send;id=s;sz=-"), None);
        assert_eq!(sz(b"5113;ac=send;id=s;sz=9223372036854775808"), None);
        let f = file(b"5113;ac=file;id=s;fid=f;n=YQ==;mod=-5;prm=4294967296").unwrap();
        assert_eq!(f.mtime, Some(-5));
        assert_eq!(f.permissions, None);
        let f = file(b"5113;ac=file;id=s;fid=f;n=YQ==;mod=-1;prm=420").unwrap();
        assert_eq!(f.mtime, None);
        assert_eq!(f.permissions, Some(420));
    }

    #[test]
    fn file_values() {
        assert_eq!(
            file(
                b"5113;ac=file;id=s;fid=f1;n=YQ==;ft=symlink;zip=zlib;tt=rsync;mod=5;prm=420;sz=3;pr=d"
            ),
            Some(File {
                id: "s",
                file_id: "f1",
                name: "YQ==",
                file_type: FileType::Symlink,
                compression: FileCompression::Zlib,
                transmission: FileTransmission::Rsync,
                mtime: Some(5),
                permissions: Some(420),
                size: Some(3),
                parent: Some("d"),
            })
        );
        let f = file(b"5113;ac=file;id=s;fid=f;n=YQ==;zip=none;tt=simple;ft=directory").unwrap();
        assert_eq!(f.compression, FileCompression::None);
        assert_eq!(f.transmission, FileTransmission::Simple);
        assert_eq!(f.file_type, FileType::Directory);
        for bad in [
            &b"5113;ac=file;id=s;fid=f"[..],
            b"5113;ac=file;id=s;n=YQ==",
            b"5113;ac=file;id=s;fid=f;n=YQ==;ft=Regular",
            b"5113;ac=file;id=s;fid=f;n=YQ==;zip=gzip",
            b"5113;ac=file;id=s;fid=f;n=YQ==;tt=x",
            b"5113;ac=file;id=s;fid=f;n=YQ==;pr=a b",
        ] {
            assert_eq!(file(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn unknown_keys_and_repeats() {
        assert_eq!(
            request_of(b"5113;zz=1;ac=send;nokey;ac=finish;id=x;id=y"),
            Some(Request::Finish { id: "y" })
        );
    }

    #[test]
    fn status_replies() {
        let reply = |status, file_id, size, rsync, name| {
            written(|o| {
                write_status(
                    o,
                    &StatusReply {
                        id: "s",
                        file_id,
                        status,
                        size,
                        rsync,
                        name,
                    },
                )
            })
        };
        assert_eq!(
            reply(ReplyStatus::Success(Status::Ok), None, None, false, None),
            "\x1b]5113;ac=status;id=s;st=T0s=\x1b\\"
        );
        assert_eq!(
            reply(
                ReplyStatus::Success(Status::Progress),
                Some("f"),
                Some(10),
                true,
                Some("/h")
            ),
            "\x1b]5113;ac=status;id=s;fid=f;st=UFJPR1JFU1M=;sz=10;tt=rsync;n=L2g=\x1b\\"
        );
        assert_eq!(
            reply(
                ReplyStatus::Error(FileTransferError::Eperm, "no"),
                Some("a b"),
                None,
                false,
                None
            ),
            "\x1b]5113;ac=status;id=s;st=RVBFUk06bm8=\x1b\\"
        );
        assert_eq!(
            reply(
                ReplyStatus::Error(FileTransferError::Enospc, ""),
                None,
                None,
                false,
                None
            ),
            "\x1b]5113;ac=status;id=s;st=RU5PU1BD\x1b\\"
        );
    }

    #[test]
    fn listing_and_data() {
        let l = FileTransferListing {
            request_id: "r".into(),
            entry_id: "e".into(),
            name: "/a".into(),
            file_type: FileType::Link,
            mtime: Some(-3),
            permissions: Some(7),
            size: Some(0),
            parent: Some("p".into()),
            data: Some(b"x".to_vec()),
        };
        assert_eq!(
            written(|o| write_listing(o, "s", &l)),
            "\x1b]5113;ac=file;id=s;fid=r;st=ZQ==;n=L2E=;ft=link;mod=-3;prm=7;sz=0;pr=p;d=eA==\x1b\\"
        );
        assert_eq!(
            written(|o| write_data(o, "s", "f", b"", true)),
            "\x1b]5113;ac=end_data;id=s;fid=f\x1b\\"
        );
        assert_eq!(written(|o| write_data(o, "s", "f", b"", false)), "");
        assert_eq!(
            written(|o| write_data(o, "s", "f", b"ab", false)),
            "\x1b]5113;ac=data;id=s;fid=f;d=YWI=\x1b\\"
        );
        let s = written(|o| write_data(o, "s", "f", &[0; 4097], true));
        assert_eq!(s.matches("ac=data;").count(), 1);
        assert_eq!(s.matches("ac=end_data;").count(), 1);
        assert!(s.ends_with("ac=end_data;id=s;fid=f;d=AA==\x1b\\"));
    }

    #[test]
    fn decoding_values() {
        assert_eq!(decode("YQ==").unwrap(), b"a");
        assert_eq!(decode("YQ"), None);
    }

    /// OSC 5113 を振り分ける。番号だけのもの（本文の無いもの）も、この機能の命令になる。
    #[test]
    fn file_transfer_osc_is_typed() {
        let events = decode_all_splits(b"\x1b]5113;ac=finish;id=a\x07\x1b]5113\x1b\\");
        let kinds: Vec<(Vec<u8>, bool, String)> = events
            .iter()
            .map(|e| match e {
                Ev::TypedOsc {
                    data, bell, value, ..
                } => (data.clone(), *bell, value.clone()),
                Ev::Osc(data, bell) => (data.clone(), *bell, "raw".into()),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(kinds.len(), 2);
        assert_eq!(kinds[0].2, r#"Some(Finish { id: "a" })"#);
        assert_eq!(kinds[1], (b"5113".to_vec(), false, "None".to_string()));
    }

    fn b64(s: &str) -> String {
        encode_base64(s.as_bytes())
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
            decode_base64(p.rsplit_once("d=").unwrap().1.as_bytes())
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
    fn old_sessions_are_forgotten_past_the_cap() {
        let mut t = Terminal::new(2, 10);
        let mut input = String::new();
        for i in 0..=MAX_SESSIONS {
            input.push_str(&osc(&format!("ac=send;id=s{i};q=2")));
        }
        t.write(input.as_bytes());
        t.file_transfer_ok("s0", None, None, None);
        assert!(!out(&mut t).is_empty());
        t.file_transfer_ok("s1", None, None, None);
        assert!(out(&mut t).is_empty());
    }

    #[test]
    fn reset_forgets_quiet() {
        let (mut t, _) = run(&osc("ac=send;id=q;q=2"));
        t.reset();
        t.file_transfer_ok("q", None, None, None);
        assert!(!out(&mut t).is_empty());
    }
}
