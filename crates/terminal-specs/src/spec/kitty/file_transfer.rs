//! kitty のファイルの転送（kitty の文書「File transfer over the TTY」、
//! <https://sw.kovidgoyal.net/kitty/file-transfer-protocol/>）の値。
//!
//! 列は `OSC 5113 ; キー=値 ; キー=値 … ST`（[`super::OperatingSystemCommand::FileTransfer`]）。ほかの kitty の
//! OSC と違い、`キー=値` どうしを `;` で区切り、メタデータとペイロードの分かれ目は無い（データも `d` の値）。
//! 知らないキーは無視する（仕様）。
//!
//! 値の型は仕様の 5 つ: 語の一覧（enum）、`safe_string`（字は [`is_safe_string_byte`]）、10 進の整数（前に `-`
//! を付けてよい）、base64 の UTF-8、base64 のバイト列。誤りの符号は `CODE:message` の形で、仕様は例
//! （`EPERM`・`EIO`・`ENOENT` など）を挙げるだけなので持たない。

use core::fmt;

use super::OperatingSystemCommand;
use crate::spec::ecma48::write_decimal;
use crate::spec::rfc4648::write_base64;
use crate::spec::xterm::{write_osc, OscTerminator};

/// `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b';';

/// キーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

/// 失敗の状態（`CODE:message`）で、誤りの符号と説明を分ける字。
pub const ERROR_SEPARATOR: u8 = b':';

name_enum! {
    /// キー（仕様の表の「serialized」の名前）。
    pub enum Key {
        /// `ac`（action）。命令（[`Action`]）。
        Action = "ac",
        /// `zip`（compression）。圧縮（[`Compression`]）。
        Compression = "zip",
        /// `ft`（file_type）。ファイルの種類（[`FileType`]）。
        FileType = "ft",
        /// `tt`（transmission_type）。送り方（[`TransmissionType`]）。
        TransmissionType = "tt",
        /// `id`。セッションの識別子（`safe_string`）。
        Id = "id",
        /// `fid`（file_id）。セッションの中のファイルの識別子（`safe_string`）。
        FileId = "fid",
        /// `pw`（bypass）。確認を省くための、パスワードとセッションの識別子のハッシュ（base64）。
        Bypass = "pw",
        /// `q`（quiet）。返答を抑える（[`Quiet`]）。
        Quiet = "q",
        /// `mod`（mtime）。最後に変えた時刻（UNIX 時刻のナノ秒）。省略は −1（不明）。
        ModificationTime = "mod",
        /// `prm`（permissions）。UNIX の許可のビット。省略は −1。
        Permissions = "prm",
        /// `sz`（size）。バイト数。省略は −1。
        Size = "sz",
        /// `n`（name）。パス（base64 の UTF-8）。
        Name = "n",
        /// `st`（status）。状態（[`Status`] か `CODE:message`。base64 の UTF-8）。
        Status = "st",
        /// `pr`（parent）。親のディレクトリのファイルの識別子（`safe_string`）。
        Parent = "pr",
        /// `d`（data）。データ（base64 のバイト列）。
        Data = "d",
    }
    "キー"
}

name_enum! {
    /// `ac` の値。
    pub enum Action {
        /// `send`。端末へファイルを送るセッションを始める。
        Send = "send",
        /// `file`。ファイル 1 つの情報。
        File = "file",
        /// `data`。データの塊。
        Data = "data",
        /// `end_data`。最後のデータの塊。
        EndData = "end_data",
        /// `receive`。端末からファイルを受けるセッションを始める。
        Receive = "receive",
        /// `cancel`。セッションをやめる。
        Cancel = "cancel",
        /// `status`。状態の返答。
        Status = "status",
        /// `finish`。セッションを終える。
        Finish = "finish",
    }
    "命令"
}

name_enum! {
    /// `zip` の値。
    pub enum Compression {
        /// `none`。圧縮しない。
        None = "none",
        /// `zlib`。zlib で圧縮する。
        Zlib = "zlib",
    }
    "圧縮"
}

name_enum! {
    /// `ft` の値。
    pub enum FileType {
        /// `regular`。ふつうのファイル。
        Regular = "regular",
        /// `directory`。ディレクトリ。
        Directory = "directory",
        /// `symlink`。シンボリックリンク。
        Symlink = "symlink",
        /// `link`。ハードリンク。
        Link = "link",
    }
    "ファイルの種類"
}

name_enum! {
    /// `tt` の値。
    pub enum TransmissionType {
        /// `simple`。全部を送る。
        Simple = "simple",
        /// `rsync`。rsync の署名と差分で送る。
        Rsync = "rsync",
    }
    "送り方"
}

number_enum! {
    /// `q` の値。
    pub enum Quiet {
        /// 0。全部答える。
        Verbose = 0,
        /// 1。成功の知らせを省く。
        Errors = 1,
        /// 2。誤りも省く。
        Silent = 2,
    }
}

name_enum! {
    /// `st` の値のうち、成功を表すもの。失敗は `CODE:message`。
    pub enum Status {
        /// `OK`。成功した・受け付けた。
        Ok = "OK",
        /// `STARTED`。ファイルの転送を始めた。
        Started = "STARTED",
        /// `PROGRESS`。塊を書いた（書いたバイト数を `sz` で添える）。
        Progress = "PROGRESS",
        /// `CANCELED`。セッションをやめた。
        Canceled = "CANCELED",
    }
    "状態"
}

/// `data`・`end_data` の 1 つの塊のバイト数の上限（base64 にする前）。
pub const MAX_CHUNK_BYTES: usize = 4096;

/// パスの部分（ディレクトリやファイルの名前）の UTF-8 のバイト数の上限。
pub const MAX_PATH_COMPONENT_BYTES: usize = 255;

/// パス全体の UTF-8 のバイト数の上限。
pub const MAX_PATH_BYTES: usize = 4096;

/// 命令（OSC の番号の後ろの `キー=値 ; キー=値 …`）を、キーと値に分けて、書かれた順に返す。知らないキーの項目は、仕様に
/// 従って飛ばす。`=` が無い項目の値は `None` になる。
pub fn fields(command: &str) -> impl Iterator<Item = (Key, Option<&str>)> {
    command.split(char::from(KEY_SEPARATOR)).filter_map(|item| {
        let (key, value) = match item.split_once(char::from(KEY_VALUE_SEPARATOR)) {
            Some((key, value)) => (key, Some(value)),
            None => (item, None),
        };
        Some((Key::try_from(key.as_bytes()).ok()?, value))
    })
}

/// `safe_string` の字（[`is_safe_string_byte`]）だけか。空は真。
pub fn is_safe_string(text: &str) -> bool {
    text.bytes().all(is_safe_string_byte)
}

/// `safe_string` に使える字か。英字・数字と `_`・`:`・`.`・`/`・`@`・`-`。
pub const fn is_safe_string_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'.' | b'/' | b'@' | b'-')
}

/// 整数のキー（`mod`・`prm`・`sz`）で「指定なし」を表す値。省略したときもこの値として読む。
pub const UNSPECIFIED: i64 = -1;

/// 整数のキー（`mod`・`prm`・`sz`）の値。[`UNSPECIFIED`] なら `None`。
pub fn specified(value: i64) -> Option<i64> {
    (value != UNSPECIFIED).then_some(value)
}

/// 端末が送る命令の、`ac` と `id` のほかのキーと値。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field<'a> {
    /// `fid`。ファイルの識別子。`safe_string` の字（[`is_safe_string_byte`]）だけにする。
    FileId(&'a str),

    /// `st`。状態（[`Status`] の名前か [`Failure`]）。ファイルの一覧（`ac=file`）では、そのファイル自身の識別子。
    Status(&'a str),

    /// `sz`。バイト数。
    Size(u64),

    /// `mod`。最後に変えた時刻。
    ModificationTime(i64),

    /// `prm`。UNIX の許可のビット。
    Permissions(u32),

    /// `ft`。ファイルの種類。
    FileType(FileType),

    /// `tt`。送り方。
    TransmissionType(TransmissionType),

    /// `n`。パス。
    Name(&'a str),

    /// `pr`。親のディレクトリの識別子。`safe_string` の字だけにする。
    Parent(&'a str),

    /// `d`。データ（base64 にする前）。[`MAX_CHUNK_BYTES`] 以下に分ける。
    Data(&'a [u8]),
}

/// 失敗の状態（`CODE:message`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure<'a> {
    /// 誤りの符号（`EPERM` など）。
    pub code: &'a str,

    /// 説明。無ければ `None` で、符号だけになる。
    pub message: Option<&'a str>,
}

impl fmt::Display for Failure<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code)?;
        match self.message {
            Some(message) => write!(f, "{}{message}", char::from(ERROR_SEPARATOR)),
            None => Ok(()),
        }
    }
}

/// 端末が送る命令 1 つ（`OSC 5113 ; ac=… ; id=… ; キー=値 … ST`）を書く。
///
/// `id` はセッションの識別子で、どの命令にも書く。`safe_string` の字（[`is_safe_string_byte`]）だけにする。
pub fn write_command<'a>(
    out: &mut impl Extend<u8>,
    action: Action,
    id: &str,
    fields: impl IntoIterator<Item = Field<'a>>,
) {
    write_osc(
        out,
        OperatingSystemCommand::FileTransfer,
        OscTerminator::St,
        |out| {
            write_key(out, Key::Action);
            out.extend(action.name().bytes());
            out.extend([KEY_SEPARATOR]);
            write_key(out, Key::Id);
            out.extend(id.bytes());
            for field in fields {
                out.extend([KEY_SEPARATOR]);
                write_field(out, field);
            }
        },
    );
}

fn write_field(out: &mut impl Extend<u8>, field: Field<'_>) {
    match field {
        Field::FileId(id) => {
            write_key(out, Key::FileId);
            out.extend(id.bytes());
        }
        Field::Status(status) => {
            write_key(out, Key::Status);
            write_base64(out, status.as_bytes());
        }
        Field::Size(size) => {
            write_key(out, Key::Size);
            write_decimal(out, size);
        }
        Field::ModificationTime(time) => {
            write_key(out, Key::ModificationTime);
            if time < 0 {
                out.extend(*b"-");
            }
            write_decimal(out, time.unsigned_abs());
        }
        Field::Permissions(permissions) => {
            write_key(out, Key::Permissions);
            write_decimal(out, permissions.into());
        }
        Field::FileType(file_type) => {
            write_key(out, Key::FileType);
            out.extend(file_type.name().bytes());
        }
        Field::TransmissionType(transmission_type) => {
            write_key(out, Key::TransmissionType);
            out.extend(transmission_type.name().bytes());
        }
        Field::Name(name) => {
            write_key(out, Key::Name);
            write_base64(out, name.as_bytes());
        }
        Field::Parent(id) => {
            write_key(out, Key::Parent);
            out.extend(id.bytes());
        }
        Field::Data(data) => {
            write_key(out, Key::Data);
            write_base64(out, data);
        }
    }
}

fn write_key(out: &mut impl Extend<u8>, key: Key) {
    out.extend(key.name().bytes());
    out.extend([KEY_VALUE_SEPARATOR]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_names;
    use crate::test_support::check_numbers;

    #[test]
    fn unknown_keys_are_ignored() {
        assert!(fields("ac=send;zz=1;;id;n=YQ==").eq([
            (Key::Action, Some("send")),
            (Key::Id, None),
            (Key::Name, Some("YQ==")),
        ]));
    }

    #[test]
    fn numbers_match_the_fixed_lists() {
        check_numbers::<Quiet>(&[0, 1, 2]);
    }

    #[test]
    fn names_match_the_fixed_lists() {
        check_names(
            &[
                "ac", "zip", "ft", "tt", "id", "fid", "pw", "q", "mod", "prm", "sz", "n", "st",
                "pr", "d",
            ],
            &["action", "size", "mtime"],
            |b| Key::try_from(b).map(Key::name),
        );
        check_names(
            &[
                "send", "file", "data", "end_data", "receive", "cancel", "status", "finish",
            ],
            &["end", "end-data", "recv"],
            |b| Action::try_from(b).map(Action::name),
        );
        check_names(&["none", "zlib"], &["gzip", "deflate", "raw"], |b| {
            Compression::try_from(b).map(Compression::name)
        });
        check_names(
            &["regular", "directory", "symlink", "link"],
            &["file", "dir", "hardlink"],
            |b| FileType::try_from(b).map(FileType::name),
        );
        check_names(&["simple", "rsync"], &["direct", "delta", "stream"], |b| {
            TransmissionType::try_from(b).map(TransmissionType::name)
        });
        check_names(
            &["OK", "STARTED", "PROGRESS", "CANCELED"],
            &["CANCELLED", "DONE", "ERROR"],
            |b| Status::try_from(b).map(Status::name),
        );
    }

    #[test]
    fn commands_are_written() {
        let cases: &[(Action, &[Field], &[u8])] = &[
            (
                Action::Status,
                &[
                    Field::FileId("f"),
                    Field::Status("PROGRESS"),
                    Field::Size(10),
                    Field::TransmissionType(TransmissionType::Rsync),
                ],
                b"\x1b]5113;ac=status;id=s;fid=f;st=UFJPR1JFU1M=;sz=10;tt=rsync\x1b\\",
            ),
            (
                Action::File,
                &[
                    Field::Name("/a"),
                    Field::FileType(FileType::Link),
                    Field::ModificationTime(-3),
                    Field::Permissions(7),
                    Field::Parent("p"),
                    Field::Data(b"x"),
                ],
                b"\x1b]5113;ac=file;id=s;n=L2E=;ft=link;mod=-3;prm=7;pr=p;d=eA==\x1b\\",
            ),
            (Action::EndData, &[], b"\x1b]5113;ac=end_data;id=s\x1b\\"),
        ];
        for &(action, fields, expected) in cases {
            assert_eq!(
                crate::test_support::written(|out| {
                    write_command(out, action, "s", fields.iter().copied());
                }),
                expected
            );
        }
    }

    #[test]
    fn spec_constants() {
        assert_eq!(KEY_SEPARATOR, b';');
        assert_eq!(KEY_VALUE_SEPARATOR, b'=');
        assert_eq!(ERROR_SEPARATOR, b':');
        assert_eq!(MAX_CHUNK_BYTES, 4096);
        assert_eq!(MAX_PATH_COMPONENT_BYTES, 255);
        assert_eq!(MAX_PATH_BYTES, 4096);
        assert_eq!(UNSPECIFIED, -1);
    }

    #[test]
    fn byte_predicates_match_literal_sets() {
        for b in 0..=u8::MAX {
            assert_eq!(
                is_safe_string_byte(b),
                b.is_ascii_alphanumeric() || b"_:./@-".contains(&b),
                "{b}"
            );
        }
    }
}
