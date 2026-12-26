//! kitty のクリップボード（kitty の文書「Copying all data types to the clipboard」、
//! <https://sw.kovidgoyal.net/kitty/clipboard/>）の値。
//!
//! 列は `OSC 5522 ; メタデータ ; ペイロード ST`（[`super::OperatingSystemCommand::Clipboard`]）。メタデータは
//! `キー=値` を `:` で区切った並び、ペイロードは base64（標準の字、詰め物あり）。貼り付けをイベントとして受ける
//! モードは [`super::PrivateMode::ClipboardPasteEvents`]。
//!
//! 書き込みは `type=write`、MIME の種類ごとの `type=wdata`（と別名の `type=walias`）、中身の無い `type=wdata` で
//! 終わる。読み取りは `type=read` で、ペイロードは MIME の種類を空白で区切って並べたもの（を base64 にしたもの）。

use super::OperatingSystemCommand;
use crate::spec::rfc4648::write_base64;
use crate::spec::xterm::{write_osc, OscTerminator};
use crate::support::WriteSequence;

/// メタデータとペイロードの区切り。
pub const METADATA_END: u8 = b';';

/// メタデータの `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b':';

/// メタデータのキーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

/// 読み取りと別名のペイロードで、MIME の種類どうしの区切り。
pub const MIME_SEPARATOR: u8 = b' ';

name_enum! {
    /// メタデータのキー。
    pub enum MetadataKey {
        /// `type`。パケットの種類（[`Type`]）。
        Type = "type",
        /// `status`。端末の返答の状態（[`Status`]）。
        Status = "status",
        /// `mime`。MIME の種類（base64）。
        Mime = "mime",
        /// `loc`。読み書きする場所（[`Location`]）。省略はクリップボード。
        Location = "loc",
        /// `pw`。確認を省くためのパスワード（base64）。`name` と一緒に使う。
        Password = "pw",
        /// `name`。パスワードを見せるときの名前（base64 の UTF-8）。
        Name = "name",
        /// `id`。返答にそのまま書く識別子（字は [`is_identifier_byte`]）。
        Identifier = "id",
    }
    "キー"
}

name_enum! {
    /// `type` の値。
    pub enum Type {
        /// `read`。読み取る。
        Read = "read",
        /// `write`。書き込みを始める。
        Write = "write",
        /// `wdata`。書き込むデータ。中身が無ければ書き込みの終わり。
        WriteData = "wdata",
        /// `walias`。別の MIME の種類にも同じデータを書く。
        WriteAlias = "walias",
    }
    "パケットの種類"
}

name_enum! {
    /// `loc` の値。
    pub enum Location {
        /// `primary`。primary selection。
        Primary = "primary",
    }
    "場所"
}

name_enum! {
    /// `status` の値。
    pub enum Status {
        /// `OK`。読み取りを受けた。続けて `DATA` を送る。
        Ok = "OK",
        /// `DATA`。読み取ったデータの塊。
        Data = "DATA",
        /// `DONE`。読み取り・書き込みが終わった。
        Done = "DONE",
        /// `ENOSYS`。その場所や種類を扱えない。
        NotSupported = "ENOSYS",
        /// `EPERM`。許されなかった。
        PermissionDenied = "EPERM",
        /// `EBUSY`。ほかの読み書きの途中。
        Busy = "EBUSY",
        /// `EIO`。読み書きに失敗した（書き込みだけ）。
        Io = "EIO",
        /// `EINVAL`。パケットが不正（書き込みだけ）。
        Invalid = "EINVAL",
        /// `EFBIG`。データが端末の上限より大きい（書き込みだけ）。
        TooBig = "EFBIG",
    }
    "状態"
}

/// 読み取りのペイロードで、データの代わりに使える MIME の種類の一覧を頼む値（確認なしで答える）。
pub const LIST_MIME_TYPES: &str = ".";

/// 貼り付けのイベントで、端末が `name` に書く名前。
pub const PASTE_EVENT_NAME: &str = "Paste event";

/// 1 つのパケットのデータのバイト数の上限（base64 にする前）。
pub const MAX_CHUNK_BYTES: usize = 4096;

/// 書き込みで端末が受けなければならないデータの量の下限。これを超えるものは `EFBIG` にしてよい。
///
/// 仕様は「64MB」と書き、MB が 10 の 6 乗か 2 の 20 乗かを決めていない。ここでは大きい方の
/// 64 × 1024 × 1024 バイトにした（これだけ受ければ、どちらの読み方でも下限を満たす）。
pub const MIN_WRITE_CAPACITY: usize = 64 * 1024 * 1024;

/// `id` に使える字か。英字・数字と `-`・`_`・`+`・`.`。端末はほかの字を取り除いてから返答に書く。
pub const fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'+' | b'.')
}

/// 端末の返答 1 つ（`OSC 5522 ; type=… : status=… ST`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply<'a> {
    /// 頼みに書かれた `id`。無ければ `None`。使えない字は、書くときに取り除く。
    pub id: Option<&'a str>,

    /// 返答の中身。
    pub body: ReplyBody<'a>,
}

/// 端末の返答の中身。
///
/// 読み取りへの返答は、`Read(Status::Ok)`、種類ごとの `ReadData`、`Read(Status::Done)` の順に並べる。失敗なら、
/// `Read(Status::Ok)` の代わりに誤りの状態を 1 つ送る。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyBody<'a> {
    /// 書き込みの結果。`DONE` か、誤りの状態。
    Write(Status),

    /// 読み取りの状態。`OK`・`DONE` か、誤りの状態。
    Read(Status),

    /// 読み取ったデータの塊（`status=DATA`）。
    ReadData {
        /// MIME の種類。
        mime: &'a str,

        /// 塊のデータ（base64 にする前）。[`MAX_CHUNK_BYTES`] 以下に分ける。`None` ならペイロードを書かない。
        data: Option<&'a [u8]>,
    },
}

impl WriteSequence for Reply<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        let (kind, status, mime, data) = match self.body {
            ReplyBody::Write(status) => (Type::Write, status, None, None),
            ReplyBody::Read(status) => (Type::Read, status, None, None),
            ReplyBody::ReadData { mime, data } => (Type::Read, Status::Data, Some(mime), data),
        };
        write_osc(
            out,
            OperatingSystemCommand::Clipboard,
            OscTerminator::St,
            |out| {
                write_key(out, MetadataKey::Type);
                out.extend(kind.name().bytes());
                out.extend([KEY_SEPARATOR]);
                write_key(out, MetadataKey::Status);
                out.extend(status.name().bytes());
                if let Some(mime) = mime {
                    out.extend([KEY_SEPARATOR]);
                    write_key(out, MetadataKey::Mime);
                    write_base64(out, mime.as_bytes());
                }
                if let Some(id) = self.id {
                    out.extend([KEY_SEPARATOR]);
                    write_key(out, MetadataKey::Identifier);
                    out.extend(id.bytes().filter(|&byte| is_identifier_byte(byte)));
                }
                if let Some(data) = data {
                    out.extend([METADATA_END]);
                    write_base64(out, data);
                }
            },
        );
    }
}

fn write_key(out: &mut impl Extend<u8>, key: MetadataKey) {
    out.extend(key.name().bytes());
    out.extend([KEY_VALUE_SEPARATOR]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_names;

    #[test]
    fn names_match_the_fixed_lists() {
        check_names(
            &["type", "status", "mime", "loc", "pw", "name", "id"],
            &["location", "password", "identifier"],
            |b| MetadataKey::try_from(b).map(MetadataKey::name),
        );
        check_names(
            &["read", "write", "wdata", "walias"],
            &["data", "alias", "rdata"],
            |b| Type::try_from(b).map(Type::name),
        );
        check_names(
            &["primary"],
            &["clipboard", "secondary", "selection"],
            |b| Location::try_from(b).map(Location::name),
        );
        check_names(
            &[
                "OK", "DATA", "DONE", "ENOSYS", "EPERM", "EBUSY", "EIO", "EINVAL", "EFBIG",
            ],
            &["ok", "ERROR", "ENOENT"],
            |b| Status::try_from(b).map(Status::name),
        );
    }

    #[test]
    fn replies_are_written() {
        for (id, body, expected) in [
            (
                None,
                ReplyBody::Read(Status::Ok),
                &b"\x1b]5522;type=read:status=OK\x1b\\"[..],
            ),
            (
                Some("a b\x1b"),
                ReplyBody::Write(Status::PermissionDenied),
                b"\x1b]5522;type=write:status=EPERM:id=ab\x1b\\",
            ),
            (
                Some("i"),
                ReplyBody::ReadData {
                    mime: "text/plain",
                    data: Some(b"hi"),
                },
                b"\x1b]5522;type=read:status=DATA:mime=dGV4dC9wbGFpbg==:id=i;aGk=\x1b\\",
            ),
            (
                None,
                ReplyBody::ReadData {
                    mime: "a/b",
                    data: None,
                },
                b"\x1b]5522;type=read:status=DATA:mime=YS9i\x1b\\",
            ),
        ] {
            let reply = Reply { id, body };
            assert_eq!(
                crate::test_support::written(|out| reply.write(out)),
                expected,
                "{reply:?}"
            );
        }
    }

    #[test]
    fn spec_constants() {
        assert_eq!(METADATA_END, b';');
        assert_eq!(KEY_SEPARATOR, b':');
        assert_eq!(KEY_VALUE_SEPARATOR, b'=');
        assert_eq!(MIME_SEPARATOR, b' ');
        assert_eq!(LIST_MIME_TYPES, ".");
        assert_eq!(PASTE_EVENT_NAME, "Paste event");
        assert_eq!(MAX_CHUNK_BYTES, 4096);
        assert_eq!(MIN_WRITE_CAPACITY, 67108864);
    }

    #[test]
    fn byte_predicates_match_literal_sets() {
        for b in 0..=u8::MAX {
            assert_eq!(
                is_identifier_byte(b),
                b.is_ascii_alphanumeric() || b"_-+.".contains(&b),
                "{b}"
            );
        }
    }
}
