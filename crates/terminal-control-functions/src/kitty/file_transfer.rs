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

/// `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b';';

/// キーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

/// 失敗の状態（`CODE:message`）で、誤りの符号と説明を分ける字。
pub const ERROR_SEPARATOR: u8 = b':';

name_enum! {
    /// キー（仕様の表の「serialized」の名前）。
    #[non_exhaustive]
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
    #[non_exhaustive]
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
    #[non_exhaustive]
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

/// `safe_string` に使える字か。英字・数字と `_`・`:`・`.`・`/`・`@`・`-`。
pub const fn is_safe_string_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'.' | b'/' | b'@' | b'-')
}

/// 整数のキー（`mod`・`prm`・`sz`）で「指定なし」を表す値。省略したときもこの値として読む。
pub const UNSPECIFIED: i64 = -1;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_names;
    use crate::test_support::check_numbers;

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
