//! kitty の file transfer protocol（OSC 5113）: 命令の読み取りと返事の書き出し、セッションごとの返事の省き方。
//!
//! 仕様: <https://sw.kovidgoyal.net/kitty/file-transfer-protocol/>
//!
//! キー・値・区切りの定義と、キーと値に分けることは `terminal-specs` の `kitty::file_transfer` のものを使う。
//!
//! ここでは、クライアント（ssh 先のプログラム）が送る命令を読んでイベント（[`FileTransferEvent`]。端末が
//! [`crate::Event::FileTransfer`] にする）にするところと、その答え（`ac=status`・`ac=file`・`ac=data`・
//! `ac=end_data`）を PTY へ出すバイト列にするところまでを行う。許すかどうかの判断、ファイルの
//! 読み書き、パスの検査は呼ぶ側（GUI）がする。coneko-term はファイルを読まず、書かず、`zip=zlib`
//! の圧縮も読み解かない（バイト列のまま渡す）。rsync の署名と差分（`tt=rsync`）もバイト列のまま
//! 渡し、`tt` の値だけを伝える。
//!
//! - 読むのは `ac=send`・`receive`・`file`・`data`・`end_data`・`finish`・`cancel`。`ac=status` など
//!   クライアントから来ないものは捨てる。
//! - 鍵や値が知らないもの・読めないものは捨てる（`ac` が無い・知らない、`id` が無いか空、
//!   `file` に `fid` か `n` が無い、base64 や数が読めない、`ft`・`zip`・`tt` が知らない値）。
//!   知らない鍵は仕様どおり無視する。捨てたものに返事は出さない。
//! - 答え（`reply`）は、`send`・`receive` で開いたセッションのものだけを出す。開いていない `id`、RIS の前の `id`、
//!   取り消しに答え終わった `id` の答えは出さない。`finish` のあとと、エラーで終えたあとの答え（書き込みのエラー
//!   など）は出す。開いていない `id` の `cancel` にも、1 度は答えられる。
//! - セッションは 32 個まで覚える。超えたら、終わったものから忘れる。開いているものを忘れたあとは、覚えていない
//!   `id` の答えも、省かずに出す。
//! - `q`（quiet）は、`send`・`receive` で受けた値をセッションの `id` ごとに覚え、状態の返事から省く。`q=1` は成功の知らせ（`OK`・`STARTED`・`PROGRESS`・`CANCELED`）を、
//!   `q=2` はエラーも省く。データとファイルの一覧は省かない。
//!
//! 1 つの OSC を読んで値にすること（`Command::request`）と、返事のバイト列を書くこと（`write_status`・
//! `write_listing`・`write_data`）は、バイト列と命令の型だけを扱う関数にしてある。状態（`FileTransfer`）は、
//! セッションの段階と `q` を覚えて、返事を出すかを決めることだけをする。
//! PTY からの命令には返事を出さない（返事は全部、呼ぶ側の公開のメソッドから出る）。命令は
//! `apply` がイベントを値で返し、答えは `reply` が、書き方を持つ値（`Reply`）
//! を省かなければそのまま返す。どちらも出口には書かない。状態は端末の状態の
//! `crate::terminal::file_transfer` が持つ。呼ぶ側の答え（[`crate::Terminal`] の `file_transfer_*`）は、入出力の係が
//! `Reply`（状態の返事は `Reply::ok` などで作る）にして渡す（`driver/dispatch.rs`）。
//!
//! # 数と語の読み方
//!
//! 仕様に無い書き方も、kitty に合わせて受ける。
//!
//! - 整数（`mod`・`prm`・`sz`・`q`）: 先頭の `+` か `-` を 1 つと、前後の空白を受ける。先頭の `0` も受ける。`i64` に
//!   収まらなければ命令を読まない。`-1` は指定なし。`sz` は負なら指定なし、`prm` は `u32` に収まらなければ指定なし。
//!   `q` は、負なら `0`、2 より大きければ `2` と同じ。
//! - base64（`pw`・`n`・`d`）: 詰め物は省いてよい。
//! - `ac`・`ft`・`zip`・`tt`: 字の並びで規格の名前と比べる。知らない名前なら命令を読まない。`ac=status` は
//!   規格にあるが、端末からプログラムへ送るものなので、端末に来たら読まない。
//! - `id`・`fid`・`pr`: `safe_string` に使えない字を取り除く。残りが空なら、書いていないものとして扱う。
//! - 同じキーが何度もあれば後のものを読み、`=` の無い項目と知らないキーは読み飛ばす。

use terminal_specs::spec::kitty::file_transfer::{
    fields, is_safe_string, is_safe_string_byte, specified, write_command, Action, Compression,
    Failure, Field, FileType as SpecFileType, Key, TransmissionType, MAX_CHUNK_BYTES,
};
use terminal_specs::spec::kitty::OperatingSystemCommand as KittyOsc;
use terminal_specs::WriteSequence;

use crate::support::{base64, decimal};
use crate::terminal::file_transfer::FileTransfer;
use crate::vt::osc;
use crate::vt::osc::Terminator;
use std::borrow::Cow;
/// `st` の値のうち成功を表すもの（[`ReplyStatus::Success`]）と、`q` の値（[`Start::quiet`]）。
pub(crate) use terminal_specs::spec::kitty::file_transfer::{Quiet, Status};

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

    fn spec(self) -> SpecFileType {
        match self {
            FileType::Regular => SpecFileType::Regular,
            FileType::Directory => SpecFileType::Directory,
            FileType::Symlink => SpecFileType::Symlink,
            FileType::Link => SpecFileType::Link,
        }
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
    /// 誤りの名前（`EPERM` など）。
    pub fn code(self) -> &'static str {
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

    /// 名前（[`FileTransferError::code`] の値）に当たるエラー。知らない名前なら `None`。
    pub fn from_code(code: &str) -> Option<FileTransferError> {
        [
            FileTransferError::Eperm,
            FileTransferError::Enoent,
            FileTransferError::Eexist,
            FileTransferError::Eisdir,
            FileTransferError::Enotdir,
            FileTransferError::Eacces,
            FileTransferError::Einval,
            FileTransferError::Eio,
            FileTransferError::Efbig,
            FileTransferError::Enospc,
        ]
        .into_iter()
        .find(|e| e.code() == code)
    }
}

/// 受け取りの一覧（`ac=file`）の 1 つの項目。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTransferListing {
    /// クライアントの頼み（`ac=file`）の `fid`。ディレクトリを広げた項目は、頼みと同じ値。
    /// `[0-9A-Za-z_:./@-]` の字だけであること（空か、使えない字を含むと、この項目を送らない）。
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
pub(crate) struct Command<'a> {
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
        osc::split(self.data).1.unwrap_or_default()
    }

    /// OSC の終わり。
    #[cfg(test)]
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// 中身を読む。Ps の後に `;` が無い、UTF-8 でない、`ac` が無い・知らない・`status`、`id` が不正、値が
    /// 読めないものは `None`（モジュールの説明の「数と語の読み方」）。
    pub fn request(self) -> Option<Request<'a>> {
        let f = Fields::parse(std::str::from_utf8(osc::split(self.data).1?).ok()?);
        let id = received_id(f.id)?;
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Request<'a> {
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
        id: Cow<'a, str>,
    },
    /// `ac=cancel`。
    Cancel {
        /// セッションの `id`。
        id: Cow<'a, str>,
    },
}

/// `ac=send`・`ac=receive` の中身。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Start<'a> {
    /// セッションの `id`。
    pub id: Cow<'a, str>,
    /// `pw`（base64 のまま）。
    pub bypass: Option<&'a str>,
    /// `q`（省略は全部答える）。
    pub quiet: Quiet,
    /// `sz`。
    pub paths: Option<u64>,
}

/// `ac=file` の中身。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct File<'a> {
    /// セッションの `id`。
    pub id: Cow<'a, str>,
    /// `fid`。
    pub file_id: Cow<'a, str>,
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
    pub parent: Option<Cow<'a, str>>,
}

/// `ac=data`・`ac=end_data` の中身。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Data<'a> {
    /// セッションの `id`。
    pub id: Cow<'a, str>,
    /// `fid`。
    pub file_id: Cow<'a, str>,
    /// `d`（base64 のまま）。
    pub data: Option<&'a str>,
    /// `end_data` か。
    pub end: bool,
}

/// `pw`・`n`・`d` の base64 を戻す。詰め物は省いてよい。読めなければ `None`。
fn decode(value: &str) -> Option<Vec<u8>> {
    base64::decode_unpadded(value.as_bytes())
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

/// 省かれたとき、または `-1`（指定なし）のとき `Some(None)`。読めなければ `None`。
fn opt_int(s: Option<&str>) -> Option<Option<i64>> {
    match s {
        None => Some(None),
        Some(s) => decimal::lenient(s).map(specified),
    }
}

fn opt_unsigned(s: Option<&str>) -> Option<Option<u64>> {
    Some(opt_int(s)?.and_then(|n| u64::try_from(n).ok()))
}

/// 命令に書かれた識別子から、使えない字を取り除く。残りが空なら `None`。
fn received_id(id: Option<&str>) -> Option<Cow<'_, str>> {
    let id = id?;
    let id = if is_safe_string(id) {
        Cow::Borrowed(id)
    } else {
        id.bytes()
            .filter(|&b| is_safe_string_byte(b))
            .map(char::from)
            .collect()
    };
    (!id.is_empty()).then_some(id)
}

impl<'a> Fields<'a> {
    fn parse(text: &'a str) -> Fields<'a> {
        let mut f = Fields::default();
        for (key, value) in fields(text) {
            let Some(value) = value else { continue };
            let slot = match key {
                Key::Action => &mut f.ac,
                Key::Compression => &mut f.zip,
                Key::FileType => &mut f.ft,
                Key::TransmissionType => &mut f.tt,
                Key::Id => &mut f.id,
                Key::FileId => &mut f.fid,
                Key::Bypass => &mut f.pw,
                Key::Quiet => &mut f.q,
                Key::ModificationTime => &mut f.mtime,
                Key::Permissions => &mut f.prm,
                Key::Size => &mut f.sz,
                Key::Name => &mut f.n,
                Key::Parent => &mut f.pr,
                Key::Data => &mut f.d,
                Key::Status => continue,
            };
            *slot = Some(value);
        }
        f
    }

    fn start(&self, id: Cow<'a, str>) -> Option<Start<'a>> {
        let quiet = match self.q {
            None => Quiet::Verbose,
            Some(q) => match decimal::lenient(q)? {
                ..=0 => Quiet::Verbose,
                1 => Quiet::Errors,
                2.. => Quiet::Silent,
            },
        };
        Some(Start {
            id,
            bypass: self.pw,
            quiet,
            paths: opt_unsigned(self.sz)?,
        })
    }

    fn file(&self, id: Cow<'a, str>) -> Option<File<'a>> {
        Some(File {
            id,
            file_id: received_id(self.fid)?,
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
            parent: received_id(self.pr),
        })
    }

    fn data(&self, id: Cow<'a, str>, end: bool) -> Option<Data<'a>> {
        Some(Data {
            id,
            file_id: received_id(self.fid)?,
            data: self.d,
            end,
        })
    }
}

// ---- PTY へ出す返事 ----

/// base64 で書くキーの値。空なら `None`（キーごと書かない）。
fn non_empty(value: &str) -> Option<&str> {
    (!value.is_empty()).then_some(value)
}

/// 状態の返事の `st`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReplyStatus<'a> {
    /// 成功（`OK`・`STARTED`・`PROGRESS`・`CANCELED`）。
    Success(Status),
    /// 失敗（`CODE[:message]`）。
    Error(FileTransferError, &'a str),
}

/// 状態の返事（`ac=status`）の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StatusReply<'a> {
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

/// PTY へ送る答え 1 つ。書き方を持つ値で、入出力の係が [`Reply::write`] で出口に書く。`q` で省くかは
/// [`reply`] が決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reply<'a> {
    /// 状態の返事（`ac=status`）。`q` に従って省くことがある。
    Status(StatusReply<'a>),
    /// 受け取りの一覧の 1 項目（`ac=file`）。省かない。
    Listing {
        /// セッションの `id`。
        id: &'a str,
        /// 項目。
        entry: &'a FileTransferListing,
    },
    /// 受け取るファイルのデータ（`ac=data`・`ac=end_data`、4096 バイトごとのパケット）。省かない。
    Data {
        /// セッションの `id`。
        id: &'a str,
        /// `fid`。
        file_id: &'a str,
        /// データ。
        bytes: &'a [u8],
        /// 最後のパケットを `end_data` にするか。
        last: bool,
    },
}

impl<'a> Reply<'a> {
    /// セッションの始まりか、ファイル（`file_id`）の受け付けを許す（`status=OK`）。`size` は書き終えたバイト数、
    /// `name` は受け取りの一覧の終わりに付けるホームディレクトリ。
    pub(crate) fn ok(
        id: &'a str,
        file_id: Option<&'a str>,
        size: Option<u64>,
        name: Option<&'a str>,
    ) -> Reply<'a> {
        Reply::Status(StatusReply {
            id,
            file_id,
            status: ReplyStatus::Success(Status::Ok),
            size,
            rsync: false,
            name,
        })
    }

    /// ファイルを受け付けた（`status=STARTED`）。`rsync` は、署名を送れる（`tt=rsync`）とき。
    pub(crate) fn started(id: &'a str, file_id: &'a str, rsync: bool) -> Reply<'a> {
        Reply::Status(StatusReply {
            id,
            file_id: Some(file_id),
            status: ReplyStatus::Success(Status::Started),
            size: None,
            rsync,
            name: None,
        })
    }

    /// データのパケットを書いた（`status=PROGRESS`）。`written` は、ここまでに書いたバイト数。
    pub(crate) fn progress(id: &'a str, file_id: &'a str, written: u64) -> Reply<'a> {
        Reply::Status(StatusReply {
            id,
            file_id: Some(file_id),
            status: ReplyStatus::Success(Status::Progress),
            size: Some(written),
            rsync: false,
            name: None,
        })
    }

    /// エラー。`file_id` が `None` ならセッション全体のエラー。
    pub(crate) fn error(
        id: &'a str,
        file_id: Option<&'a str>,
        error: FileTransferError,
        message: &'a str,
    ) -> Reply<'a> {
        Reply::Status(StatusReply {
            id,
            file_id,
            status: ReplyStatus::Error(error, message),
            size: None,
            rsync: false,
            name: None,
        })
    }

    /// セッションの始まりを断る（`status=EPERM:User refused the transfer`）。
    pub(crate) fn refuse(id: &'a str) -> Reply<'a> {
        Reply::error(
            id,
            None,
            FileTransferError::Eperm,
            "User refused the transfer",
        )
    }

    /// 取り消しに答える（`status=CANCELED`）。
    pub(crate) fn canceled(id: &'a str) -> Reply<'a> {
        Reply::Status(StatusReply {
            id,
            file_id: None,
            status: ReplyStatus::Success(Status::Canceled),
            size: None,
            rsync: false,
            name: None,
        })
    }

    /// 答えるセッションの `id`。
    fn id(&self) -> &'a str {
        match *self {
            Reply::Status(StatusReply { id, .. })
            | Reply::Listing { id, .. }
            | Reply::Data { id, .. } => id,
        }
    }

    /// 答えるファイルの `fid`。セッション全体への答えなら `None`。
    fn file_id(&self) -> Option<&'a str> {
        match *self {
            Reply::Status(StatusReply { file_id, .. }) => file_id,
            Reply::Listing { entry, .. } => Some(&entry.request_id),
            Reply::Data { file_id, .. } => Some(file_id),
        }
    }
}

impl WriteSequence for Reply<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        match *self {
            Reply::Status(ref reply) => write_status(out, reply),
            Reply::Listing { id, entry } => write_listing(out, id, entry),
            Reply::Data {
                id,
                file_id,
                bytes,
                last,
            } => write_data(out, id, file_id, bytes, last),
        }
    }
}

/// 状態の返事（`ac=status`）を書く。`q` で省くかどうかは呼ぶ側が決める。
fn write_status(out: &mut impl Extend<u8>, reply: &StatusReply<'_>) {
    let status = match reply.status {
        ReplyStatus::Success(status) => status.name().to_string(),
        ReplyStatus::Error(error, message) => Failure {
            code: error.code(),
            message: non_empty(message),
        }
        .to_string(),
    };
    let fields = [
        reply.file_id.map(Field::FileId),
        Some(Field::Status(&status)),
        reply.size.map(Field::Size),
        reply
            .rsync
            .then_some(Field::TransmissionType(TransmissionType::Rsync)),
        reply.name.and_then(non_empty).map(Field::Name),
    ];
    write_command(out, Action::Status, reply.id, fields.into_iter().flatten());
}

/// 受け取りの一覧の 1 項目（`ac=file`）を書く。
fn write_listing(out: &mut impl Extend<u8>, id: &str, l: &FileTransferListing) {
    let data = l.data.as_deref().filter(|data| !data.is_empty());
    let fields = [
        Some(Field::FileId(&l.request_id)),
        // 一覧の `st` には、この項目自身の `fid` が入る。
        non_empty(&l.entry_id).map(Field::Status),
        non_empty(&l.name).map(Field::Name),
        Some(Field::FileType(l.file_type.spec())),
        l.mtime.map(Field::ModificationTime),
        l.permissions.map(Field::Permissions),
        l.size.map(Field::Size),
        // 使えない字を含む `pr` は、キーごと書かない。
        l.parent
            .as_deref()
            .filter(|id| is_safe_string(id))
            .map(Field::Parent),
        data.map(Field::Data),
    ];
    write_command(out, Action::File, id, fields.into_iter().flatten());
}

/// データを、上限の大きさごとのパケットにして書く。`last` なら、最後のパケットを `end_data` にする
/// （データが空なら、データの無い `end_data` 1 つ）。
fn write_data(out: &mut impl Extend<u8>, id: &str, file_id: &str, bytes: &[u8], last: bool) {
    let mut packet = |action, data: Option<&[u8]>| {
        let fields = [Some(Field::FileId(file_id)), data.map(Field::Data)];
        write_command(out, action, id, fields.into_iter().flatten());
    };
    let mut chunks = bytes.chunks(MAX_CHUNK_BYTES);
    let end = if last { chunks.next_back() } else { None };
    for chunk in chunks {
        packet(Action::Data, Some(chunk));
    }
    if last {
        packet(Action::EndData, end);
    }
}

/// OSC の中身をファイルの転送の命令にする。Ps（最初の `;` の前）が 5113 でなければ `None`。
/// 中身が読めない形でも `Some` を返す（[`Command::request`] が `None`）。
#[inline]
pub(crate) fn from_osc(data: &[u8], terminator: Terminator) -> Option<Command<'_>> {
    let number = osc::number(osc::split(data).0)?;
    (KittyOsc::try_from(number) == Ok(KittyOsc::FileTransfer))
        .then_some(Command { data, terminator })
}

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

/// 呼ぶ側の答えを、送るなら返す。答えを送ってよいセッションが無いとき（`transfer`）と、状態の返事を quiet に
/// 従って省くとき `None`。一覧とデータは、quiet では省かない。`id` か `fid` が空か、使えない字を含むときも
/// `None`（どのセッションやファイルへの返事か伝えられないので、送らない）。
pub(crate) fn reply<'a>(transfer: &mut FileTransfer, reply: Reply<'a>) -> Option<Reply<'a>> {
    let writable = |id: &str| !id.is_empty() && is_safe_string(id);
    if !writable(reply.id()) || !reply.file_id().is_none_or(writable) {
        return None;
    }
    let quiet = transfer.quiet_of(reply.id())?;
    let Reply::Status(status) = &reply else {
        return Some(reply);
    };
    let is_error = matches!(status.status, ReplyStatus::Error(..));
    match status.status {
        ReplyStatus::Error(..) if status.file_id.is_none() => transfer.end(status.id),
        ReplyStatus::Success(Status::Canceled) => transfer.close(status.id),
        _ => {}
    }
    match quiet {
        Quiet::Silent => None,
        Quiet::Errors if !is_error => None,
        Quiet::Verbose | Quiet::Errors => Some(reply),
    }
}

/// 命令を読んで、呼ぶ側に知らせるもの（入出力の係が [`crate::Event::FileTransfer`] にする）にする。読めないもの・
/// base64 が戻せないものは `None`（返事は出さない。PTY からの命令には返事を出さない）。
pub(crate) fn apply(
    transfer: &mut FileTransfer,
    command: Command<'_>,
) -> Option<FileTransferEvent> {
    let ev = event(command.request()?)?;
    match &ev {
        FileTransferEvent::Send(s) | FileTransferEvent::Receive(s) => {
            let quiet = Quiet::try_from(u32::from(s.quiet)).unwrap_or(Quiet::Verbose);
            transfer.open(&s.id, quiet);
        }
        FileTransferEvent::Finish { id } => transfer.end(id),
        FileTransferEvent::Cancel { id } => transfer.cancel(id),
        FileTransferEvent::File(_) | FileTransferEvent::Data(_) => {}
    }
    Some(ev)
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
        id: s.id.into_owned(),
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
            id: f.id.into_owned(),
            file_id: f.file_id.into_owned(),
            name: text(f.name)?,
            file_type: f.file_type,
            compression: f.compression,
            transmission: f.transmission,
            mtime: f.mtime,
            permissions: f.permissions,
            size: f.size,
            parent: f.parent.map(Cow::into_owned),
        }),
        Request::Data(d) => FileTransferEvent::Data(FileTransferData {
            id: d.id.into_owned(),
            file_id: d.file_id.into_owned(),
            data: match d.data {
                None => Vec::new(),
                Some(d) => decode(d)?,
            },
            end: d.end,
        }),
        Request::Finish { id } => FileTransferEvent::Finish {
            id: id.into_owned(),
        },
        Request::Cancel { id } => FileTransferEvent::Cancel {
            id: id.into_owned(),
        },
    })
}

#[cfg(test)]
mod tests {
    //! ファイルの転送の命令のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

    use super::*;
    use crate::vt::parser::read_osc;

    fn request_of(data: &[u8]) -> Option<Request<'_>> {
        from_osc(data, Terminator::St).expect("5113").request()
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
        let c = from_osc(b"5113;ac=finish;id=a", Terminator::Bel).unwrap();
        assert_eq!(c.number(), 5113);
        assert_eq!(c.text(), b"ac=finish;id=a");
        assert_eq!(c.data(), b"5113;ac=finish;id=a");
        assert_eq!(c.terminator(), Terminator::Bel);
        for other in [&b"5112;"[..], b"", b"511"] {
            assert_eq!(from_osc(other, Terminator::St), None, "{other:?}");
        }
        assert_eq!(request_of(b"5113"), None);
        assert_eq!(request_of(b"5113;"), None);
    }

    #[test]
    fn actions() {
        assert_eq!(
            request_of(b"5113;ac=finish;id=a"),
            Some(Request::Finish { id: "a".into() })
        );
        assert_eq!(
            request_of(b"5113;ac=cancel;id=a"),
            Some(Request::Cancel { id: "a".into() })
        );
        assert_eq!(
            request_of(b"5113;ac=data;id=a;fid=f;d=AQID"),
            Some(Request::Data(Data {
                id: "a".into(),
                file_id: "f".into(),
                data: Some("AQID"),
                end: false
            }))
        );
        assert_eq!(
            request_of(b"5113;ac=end_data;id=a;fid=f"),
            Some(Request::Data(Data {
                id: "a".into(),
                file_id: "f".into(),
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
            b"5113;ac=send;id= ~",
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
                id: "s".into(),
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
        assert_eq!(
            start(b"5113;ac=send;id=s;q=01").unwrap().quiet,
            Quiet::Errors
        );
        for (data, quiet) in [
            (&b"5113;ac=send;id=s;q=+1"[..], Quiet::Errors),
            (b"5113;ac=send;id=s;q=-1", Quiet::Verbose),
            (b"5113;ac=send;id=s;q=3", Quiet::Silent),
        ] {
            assert_eq!(start(data).unwrap().quiet, quiet, "{data:?}");
        }
        for bad in [&b"5113;ac=send;id=s;q="[..], b"5113;ac=send;id=s;q=x"] {
            assert_eq!(start(bad), None, "{bad:?}");
        }
        assert!(matches!(
            request_of(b"5113;ac=receive;id=r;sz=2"),
            Some(Request::Receive(Start { paths: Some(2), .. }))
        ));
    }

    #[test]
    fn integers() {
        let sz = |data: &[u8]| start(data).map(|s| s.paths);
        assert_eq!(sz(b"5113;ac=send;id=s;sz=03"), Some(Some(3)));
        assert_eq!(sz(b"5113;ac=send;id=s;sz=-1"), Some(None));
        assert_eq!(sz(b"5113;ac=send;id=s;sz=-2"), Some(None));
        assert_eq!(sz(b"5113;ac=send;id=s;sz= +3 "), Some(Some(3)));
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
                id: "s".into(),
                file_id: "f1".into(),
                name: "YQ==",
                file_type: FileType::Symlink,
                compression: FileCompression::Zlib,
                transmission: FileTransmission::Rsync,
                mtime: Some(5),
                permissions: Some(420),
                size: Some(3),
                parent: Some("d".into()),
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
            b"5113;ac=file;id=s;fid= ;n=YQ==",
        ] {
            assert_eq!(file(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn unusable_characters_are_removed_from_ids() {
        let f = file(b"5113;ac=file;id=a b;fid=\x1bf~;n=YQ;pr=p q").unwrap();
        assert_eq!((&*f.id, &*f.file_id), ("ab", "f"));
        assert_eq!(f.parent.as_deref(), Some("pq"));
        let f = file(b"5113;ac=file;id=a;fid=f;n=YQ;pr=").unwrap();
        assert_eq!(f.parent, None);
    }

    #[test]
    fn unknown_keys_and_repeats() {
        assert_eq!(
            request_of(b"5113;zz=1;ac=send;nokey;ac=finish;id=x;id=y"),
            Some(Request::Finish { id: "y".into() })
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
                Some("f"),
                None,
                false,
                None
            ),
            "\x1b]5113;ac=status;id=s;fid=f;st=RVBFUk06bm8=\x1b\\"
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
        assert_eq!(decode("YQ").unwrap(), b"a");
        assert_eq!(decode("Y"), None);
    }

    /// OSC 5113 を振り分ける。番号だけのもの（本文の無いもの）も、この機能の命令になる。
    #[test]
    fn file_transfer_osc_is_typed() {
        let kinds = read_osc(
            b"\x1b]5113;ac=finish;id=a\x07\x1b]5113\x1b\\",
            |d, terminator| {
                from_osc(d, terminator).map(|c| {
                    let value = format!("{:?}", c.request());
                    (c.data().to_vec(), c.terminator() == Terminator::Bel, value)
                })
            },
        );
        assert_eq!(kinds.len(), 2);
        assert_eq!(
            kinds[0].as_ref().map(|k| k.2.as_str()),
            Some(r#"Some(Finish { id: "a" })"#)
        );
        assert_eq!(
            kinds[1],
            Some((b"5113".to_vec(), false, "None".to_string()))
        );
    }

    /// 開いているセッションは新しい `MAX_SESSIONS` 個まで覚える。古いものの quiet は忘れ、既定（省かない）に戻る。
    #[test]
    fn old_sessions_are_forgotten_past_the_cap() {
        let mut ft = FileTransfer::default();
        for i in 0..=crate::terminal::file_transfer::MAX_SESSIONS {
            let data = format!("5113;ac=send;id=s{i};q=2");
            apply(&mut ft, from_osc(data.as_bytes(), Terminator::St).unwrap()).expect("send");
        }
        let ok = |ft: &mut FileTransfer, id: &str| {
            reply(
                ft,
                Reply::Status(StatusReply {
                    id,
                    file_id: None,
                    status: ReplyStatus::Success(Status::Ok),
                    size: None,
                    rsync: false,
                    name: None,
                }),
            )
            .is_some()
        };
        assert!(ok(&mut ft, "s0"));
        assert!(!ok(&mut ft, "s1"));
        // 覚えていない `id` でも、`id` に書けないものには答えない
        assert!(!ok(&mut ft, "a b"));
        assert!(!ok(&mut ft, ""));
    }

    /// `fid` に書けない値のときは、返事ごと送らない。
    #[test]
    fn replies_with_unwritable_file_ids_are_not_sent() {
        let mut ft = FileTransfer::default();
        apply(
            &mut ft,
            from_osc(b"5113;ac=receive;id=s", Terminator::St).unwrap(),
        )
        .expect("receive");
        for (file_id, sent) in [("f", true), ("a b", false), ("", false)] {
            let listing = FileTransferListing {
                request_id: file_id.into(),
                ..FileTransferListing::default()
            };
            for answer in [
                Reply::started("s", file_id, false),
                Reply::Listing {
                    id: "s",
                    entry: &listing,
                },
                Reply::Data {
                    id: "s",
                    file_id,
                    bytes: b"x",
                    last: true,
                },
            ] {
                assert_eq!(reply(&mut ft, answer).is_some(), sent, "{answer:?}");
            }
        }
    }

    #[test]
    fn error_codes() {
        assert_eq!(FileTransferError::Enospc.code(), "ENOSPC");
        assert_eq!(
            FileTransferError::from_code("ENOSPC"),
            Some(FileTransferError::Enospc)
        );
        assert_eq!(
            FileTransferError::from_code("EISDIR"),
            Some(FileTransferError::Eisdir)
        );
        assert_eq!(FileTransferError::from_code("EBUSY"), None);
    }
}
