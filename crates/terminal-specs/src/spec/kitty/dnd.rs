//! kitty のドラッグとドロップ（kitty の文書「Drag and drop protocol」、
//! <https://sw.kovidgoyal.net/kitty/dnd-protocol/>）の値。
//!
//! 列は `OSC 72 ; メタデータ ; ペイロード ST`（[`super::OperatingSystemCommand::DragAndDrop`]）。メタデータは
//! `キー=値` を `:` で区切った並び。数は 10 進の 32 ビットの整数。バイナリのデータは base64（詰め物は省いて
//! よい）、MIME の種類の並びは空白で区切る。
//!
//! 同じキーが出来事（`t`）ごとに違う意味を持つ（`o` は操作・申し出る操作・不透明度、`x`・`y`・`X`・`Y` は
//! 位置・番号・大きさなど）。どれをどう読むかは端末の側が決め、ここではキーの字と、仕様が数や語を決めた値を持つ。
//! 集合で決まる値は型（[`OfferEvent`] など）、1 つだけの値は定数（[`START_DRAG_X`]・[`CANCEL_DRAG_Y`] など）にする。
//!
//! 誤りは `名前:説明` の形（区切りは [`ERROR_SEPARATOR`]）。名前のうち POSIX の名前（`EPERM`・`EINVAL` など）は、
//! 仕様が例として挙げるだけなので持たない。この仕様が決めた [`ERROR_UNKNOWN`] だけを持つ。
//!
//! 機械の ID は、OS の機械の識別子を HMAC-SHA-256（鍵は [`MACHINE_ID_HMAC_KEY`]）にかけて 16 進で書き、前に版
//! （[`MACHINE_ID_VERSION`] と [`MACHINE_ID_VERSION_SEPARATOR`]）を付けたもの。知らない版なら別の機械として扱う。

use super::OperatingSystemCommand;
use crate::spec::ecma48::write_decimal;
use crate::spec::rfc4648::{write_base64, write_base64_unpadded};
use crate::spec::xterm::{write_osc, OscTerminator};

/// メタデータに書ける整数か。符号付きの 32 ビットか、符号の無い 32 ビットの整数に収まるもの。
pub const fn is_integer(value: i64) -> bool {
    value >= i32::MIN as i64 && value <= u32::MAX as i64
}

/// メタデータとペイロードの区切り。
pub const METADATA_END: u8 = b';';

/// メタデータの `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b':';

/// メタデータのキーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

/// MIME の種類どうしの区切り。
pub const MIME_SEPARATOR: u8 = b' ';

byte_enum! {
    /// メタデータのキー。
    pub enum MetadataKey {
        /// `t`。出来事（[`EventType`]）。省略は `a`。
        EventType = b't',
        /// `m`。続きの塊があるか（[`More`]）。省略は 0。
        More = b'm',
        /// `i`。多重化装置のための識別子（正の整数）。端末はすべての返答に書く。省略は 0。
        Id = b'i',
        /// `o`。ドロップの操作（[`DropOperation`]）、申し出る操作（[`OfferedOperations`]）、字の画像の不透明度
        /// （[`OPACITY_SCALE`] 分の値）。省略は 0。
        Operation = b'o',
        /// `x`。セルの横の位置（左上が原点）。出来事によっては番号。省略は 0。
        X = b'x',
        /// `y`。セルの縦の位置。出来事によっては番号や画像の形式（[`ImageFormat`]）。省略は 0。
        Y = b'y',
        /// `X`。ピクセルの横の位置。出来事によってはディレクトリの番号・画像の幅・字の大きさ。省略は 0。
        PixelX = b'X',
        /// `Y`。ピクセルの縦の位置。出来事によっては親のディレクトリの番号・画像の高さ。省略は 0。
        PixelY = b'Y',
    }
}

byte_enum! {
    /// `t` の値。
    pub enum EventType {
        /// `a`。ドロップを受け付け始める。
        AcceptDrops = b'a',
        /// `A`。ドロップの受け付けをやめる。
        StopAcceptingDrops = b'A',
        /// `m`。ドロップしようとしている位置が動いた（端末からアプリへ）。アプリの答えにも使う。
        DropMove = b'm',
        /// `M`。ドロップした（端末からアプリへ）。
        Dropped = b'M',
        /// `r`。ドロップしたデータを頼む。終わりの知らせにも使う。
        RequestData = b'r',
        /// `R`。データの頼みへの誤り。
        RequestError = b'R',
        /// `o`。ドラッグを申し出られるようにする、またはドラッグする MIME の種類を申し出る。
        Offer = b'o',
        /// `p`。先に送るドラッグのデータ。
        PresentData = b'p',
        /// `P`。ドラッグの画像を変える。`x` が [`START_DRAG_X`] ならドラッグを始める。
        DragImage = b'P',
        /// `e`。ドラッグの申し出の出来事。
        OfferEvent = b'e',
        /// `E`。ドラッグのデータの誤り、またはドラッグの状態の返答。
        OfferError = b'E',
        /// `k`。遠くの機械へのドラッグで、URI の一覧の項目のデータ。
        RemoteData = b'k',
        /// `q`。対応を問い合わせる。
        Query = b'q',
    }
}

number_enum! {
    /// `m` の値。
    pub enum More {
        /// 0。最後の塊。
        Last = 0,
        /// 1。続きの塊がある。
        Remaining = 1,
    }
}

number_enum! {
    /// ドロップの操作（`o`）。
    pub enum DropOperation {
        /// 0。断った・決めていない・やめた。
        None = 0,
        /// 1。写す。
        Copy = 1,
        /// 2。動かす。
        Move = 2,
    }
}

number_enum! {
    /// ドラッグで申し出る操作（`t=o` の `o`）。
    pub enum OfferedOperations {
        /// 1。写す。
        Copy = 1,
        /// 2。動かす。
        Move = 2,
        /// 3。どちらでも。
        Either = 3,
    }
}

number_enum! {
    /// ドラッグの画像の形式（`y`）。
    pub enum ImageFormat {
        /// 0。端末が描く字（base64 の UTF-8）。大きさは `X`/`Y` の比、不透明度は `o`。
        Text = 0,
        /// 24。24 ビットの RGB。
        Rgb = 24,
        /// 32。32 ビットの RGBA（sRGB）。
        Rgba = 32,
        /// 100。PNG。
        Png = 100,
    }
}

/// 字の画像の不透明度の分母。不透明度は `o` ÷ 1024 で、0 が透明、1024 が不透明。
pub const OPACITY_SCALE: u32 = 1024;

/// `t=P` の `x` に書くと、ドラッグを始めることになる値。
pub const START_DRAG_X: i32 = -1;

/// 1 つの塊のペイロードのバイト数の上限（base64 にした後）。
pub const MAX_CHUNK_ENCODED_BYTES: usize = 4096;

/// 先に送るドラッグのデータ（`t=p`）で、端末が受けなければならない量の下限。
///
/// 仕様は「64MB」と書き、MB が 10 の 6 乗か 2 の 20 乗かを決めていない。ここでは大きい方の
/// 64 × 1024 × 1024 バイトにした（これだけ受ければ、どちらの読み方でも下限を満たす）。
pub const MIN_PRESENT_CAPACITY: usize = 64 * 1024 * 1024;

/// 誤りの名前と説明の区切り（`名前:説明`。説明は省いてよい）。
pub const ERROR_SEPARATOR: u8 = b':';

/// 分からない誤りの名前。POSIX の名前ではなく、この仕様が決めた語。URI の一覧の項目が扱えない種類のときにも使う。
pub const ERROR_UNKNOWN: &str = "EUNKNOWN";

/// ドラッグを始められたときに、端末が `t=E` のペイロードに書く語。
pub const STATUS_OK: &str = "OK";

/// `t=E` の `y` に書くと、ドラッグ全体をいつでもやめることになる値。
pub const CANCEL_DRAG_Y: i32 = -1;

/// ドロップの位置の `x`・`y` に書くと、ドラッグが窓から出たことになる値（MIME の種類の並びは空にする）。
pub const LEFT_WINDOW: i32 = -1;

/// `t=a` の `x` に書くと、ペイロードが機械の ID だけのパケットになる値。
pub const ACCEPT_MACHINE_ID_X: i32 = 1;

/// ディレクトリの項目と、遠くの機械へのドラッグの項目の `X` で、ふつうのファイルを表す値。
/// 0 と [`ENTRY_SYMLINK`] のほかの値はディレクトリのハンドル（どの値にするかは端末が決める）。
pub const ENTRY_FILE: i32 = 0;

/// 項目の `X` で、シンボリックリンクを表す値。
pub const ENTRY_SYMLINK: i32 = 1;

/// ディレクトリの中身の一覧のペイロードで、項目どうしの区切り（NUL）。
pub const ENTRY_SEPARATOR: u8 = 0;

/// 機械の ID の版。
pub const MACHINE_ID_VERSION: &str = "1";

/// 機械の ID の版と本体の区切り。
pub const MACHINE_ID_VERSION_SEPARATOR: u8 = b':';

/// 機械の ID を作る HMAC-SHA-256 の鍵（ASCII）。
pub const MACHINE_ID_HMAC_KEY: &[u8] = b"tty-dnd-protocol-machine-id";

number_enum! {
    /// ドラッグの申し出の出来事（`t=e`）の `x`。端末からプログラムへ送る。
    pub enum OfferEvent {
        /// 1。ドラッグが受け取られた。`y` は、受け取った側が欲しがっていそうな MIME の種類の番号（0 始まり）。
        Accepted = 1,
        /// 2。しそうな操作が変わった。新しい操作は `o`（[`DropOperation`]）。
        ActionChanged = 2,
        /// 3。ドロップされた。データの頼みが続く。
        Dropped = 3,
        /// 4。ドラッグが終わった。`y` は [`FinishOutcome`]。
        Finished = 4,
        /// 5。データの頼み。`y` は MIME の種類の番号（0 始まり）。
        DataRequest = 5,
    }
}

number_enum! {
    /// `t=e:x=4`（ドラッグが終わった）の `y`。
    pub enum FinishOutcome {
        /// 0。ふつうに終わった。
        Completed = 0,
        /// 1。使う人がやめた。
        Canceled = 1,
    }
}

number_enum! {
    /// `t=o` の `x`。ドラッグを申し出られるようにするか。
    pub enum OfferSwitch {
        /// 1。ドラッグを申し出られるようにする（ペイロードは機械の ID）。
        Enable = 1,
        /// 2。申し出るのをやめる（終わるときにも送る）。
        Disable = 2,
    }
}

/// 端末が `t=r` で返すデータの `X` に書くと、送り元がプログラムとは別の機械であることを表す値
/// （`text/uri-list` のデータに付ける）。
pub const REMOTE_SOURCE_X: i32 = 1;

/// ファイルの一覧の MIME の種類。遠くの機械からのドロップで、項目を 1 つずつ頼める（`t=r` の `y`）のはこの種類だけ。
pub const URI_LIST_MIME: &str = "text/uri-list";

impl<'a> TryFrom<&'a str> for MetadataKey {
    type Error = &'a str;

    /// メタデータに書かれたキーを読む。定義にないキーなら元の文字列を返す。
    fn try_from(key: &'a str) -> Result<Self, Self::Error> {
        match key.as_bytes() {
            &[byte] => Self::try_from(byte).map_err(|_| key),
            _ => Err(key),
        }
    }
}

/// プログラムが送る `t=r` の意味。どのキーが書いてあるかで決まる。番号はどれも 1 始まり。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropRequest {
    /// `x` も `Y` も無い。ドロップを読み終えた。行った操作は `o`（[`DropOperation`]）。
    Finish,

    /// `x` だけ。MIME の種類のデータの頼み。
    Data {
        /// MIME の種類の番号。
        index: u32,
    },

    /// `x` と `y`。[`URI_LIST_MIME`] の項目のデータの頼み。
    UriListEntry {
        /// [`URI_LIST_MIME`] の、MIME の種類の番号。
        index: u32,

        /// 一覧の中の、項目の番号。
        sub_index: u32,
    },

    /// `Y` と `x`。ディレクトリの中の項目のデータの頼み。
    DirectoryEntry {
        /// ディレクトリのハンドル。
        handle: i64,

        /// ディレクトリの中の、項目の番号。
        index: u32,
    },

    /// `Y` だけ。ディレクトリを読み終えた。
    CloseDirectory {
        /// ディレクトリのハンドル。
        handle: i64,
    },
}

impl DropRequest {
    /// `x`・`y`・`Y` から読む。書いていないキーは `None` で渡す。番号が 1 より小さいか、32 ビットに収まらなければ `None`。
    /// ハンドルが端末の渡したものかは確かめない。
    pub fn new(x: Option<i64>, y: Option<i64>, pixel_y: Option<i64>) -> Option<Self> {
        let index = |value: i64| u32::try_from(value).ok().filter(|&index| index >= 1);
        Some(match (pixel_y, x, y) {
            (None, None, _) => Self::Finish,
            (None, Some(x), None) => Self::Data { index: index(x)? },
            (None, Some(x), Some(y)) => Self::UriListEntry {
                index: index(x)?,
                sub_index: index(y)?,
            },
            (Some(handle), Some(x), _) => Self::DirectoryEntry {
                handle,
                index: index(x)?,
            },
            (Some(handle), None, _) => Self::CloseDirectory { handle },
        })
    }
}

/// ディレクトリの項目と、遠くの機械へのドラッグの項目の種類（`X`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryForm {
    /// ふつうのファイル。
    File,

    /// シンボリックリンク。データはリンクの先。
    Symlink,

    /// ディレクトリ。中の値はハンドル。
    Directory(i64),
}

impl From<i64> for EntryForm {
    /// `X` の値から読む。省略は 0。
    fn from(value: i64) -> Self {
        match i32::try_from(value) {
            Ok(ENTRY_FILE) => Self::File,
            Ok(ENTRY_SYMLINK) => Self::Symlink,
            Ok(_) | Err(_) => Self::Directory(value),
        }
    }
}

/// ペイロードを MIME の種類に分ける。空なら種類は無い。種類として正しい字かは確かめない。
pub fn split_mime_types(payload: &str) -> impl Iterator<Item = &str> {
    (!payload.is_empty())
        .then(|| payload.split(char::from(MIME_SEPARATOR)))
        .into_iter()
        .flatten()
}

/// 誤りのペイロードを、名前と説明に分ける。名前が仕様にあるものかは確かめない。
pub fn split_error(payload: &str) -> (&str, Option<&str>) {
    match payload.split_once(char::from(ERROR_SEPARATOR)) {
        Some((name, description)) => (name, Some(description)),
        None => (payload, None),
    }
}

/// 端末がプログラムに知らせる、ドラッグの申し出の出来事（`t=e`）と、その値。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferNotice {
    /// ドラッグが受け取られた。
    Accepted {
        /// 受け取った側が欲しがっていそうな MIME の種類の番号（0 始まり）。
        mime_index: u32,
    },

    /// しそうな操作が変わった。
    ActionChanged(DropOperation),

    /// ドロップされた。
    Dropped,

    /// ドラッグが終わった。
    Finished(FinishOutcome),

    /// データの頼み。
    DataRequest {
        /// MIME の種類の番号（0 始まり）。
        mime_index: u32,
    },
}

impl OfferNotice {
    /// 出来事を表すキーと値（[`write_packet`] に渡す）。
    pub fn keys(self) -> impl Iterator<Item = (MetadataKey, i64)> {
        let (event, value) = match self {
            OfferNotice::Accepted { mime_index } => {
                (OfferEvent::Accepted, Some((MetadataKey::Y, mime_index)))
            }
            OfferNotice::ActionChanged(operation) => (
                OfferEvent::ActionChanged,
                Some((MetadataKey::Operation, operation.into())),
            ),
            OfferNotice::Dropped => (OfferEvent::Dropped, None),
            OfferNotice::Finished(outcome) => {
                (OfferEvent::Finished, Some((MetadataKey::Y, outcome.into())))
            }
            OfferNotice::DataRequest { mime_index } => {
                (OfferEvent::DataRequest, Some((MetadataKey::Y, mime_index)))
            }
        };
        [Some((MetadataKey::X, event.into())), value]
            .into_iter()
            .flatten()
            .map(|(key, value)| (key, value.into()))
    }
}

/// パケット 1 つのペイロード。書いた後の大きさは [`MAX_CHUNK_ENCODED_BYTES`] 以下にする。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Payload<'a> {
    /// テキスト（MIME の種類の並びや [`STATUS_OK`]）。空なら、区切りごと書かない。
    Text(&'a str),

    /// base64 にして書くデータ。空なら、区切りごと書かない。
    Data {
        /// base64 にする前のデータ。
        bytes: &'a [u8],

        /// 詰め物を付けるか。仕様は、付けても付けなくてもよいとしている。
        padded: bool,
    },

    /// 誤り（`名前[:説明]`）。
    Error {
        /// 誤りの名前（POSIX の名前か [`ERROR_UNKNOWN`]）。
        name: &'a str,

        /// 説明。制御文字を含まないものにする。
        description: Option<&'a str>,
    },
}

/// パケット 1 つ（`OSC 72 ; t=… : キー=値 … ; ペイロード ST`）を書く。
///
/// `keys` は、`t`・`m`・`i` のほかのキーと値で、渡した順に書く（仕様は順番を決めていない）。値は、符号のある 32 ビットの
/// 整数か、符号の無い 32 ビットの整数に収める。`more` が `None` なら `m` を書かない。`id` は、プログラムが `i` に
/// 書いた値。0 なら `i` を書かない（省略と同じ）。
pub fn write_packet(
    out: &mut impl Extend<u8>,
    event: EventType,
    keys: impl IntoIterator<Item = (MetadataKey, i64)>,
    more: Option<More>,
    id: u32,
    payload: Payload<'_>,
) {
    write_osc(
        out,
        OperatingSystemCommand::DragAndDrop,
        OscTerminator::St,
        |out| {
            out.extend([
                MetadataKey::EventType.into(),
                KEY_VALUE_SEPARATOR,
                event.into(),
            ]);
            let more = more.map(|more| (MetadataKey::More, u32::from(more).into()));
            let id = (id != 0).then_some((MetadataKey::Id, id.into()));
            for (key, value) in keys.into_iter().chain(more).chain(id) {
                out.extend([KEY_SEPARATOR, key.into(), KEY_VALUE_SEPARATOR]);
                if value < 0 {
                    out.extend(*b"-");
                }
                write_decimal(out, value.unsigned_abs());
            }
            match payload {
                Payload::Text("") | Payload::Data { bytes: [], .. } => {}
                Payload::Text(text) => {
                    out.extend([METADATA_END]);
                    out.extend(text.bytes());
                }
                Payload::Data { bytes, padded } => {
                    out.extend([METADATA_END]);
                    if padded {
                        write_base64(out, bytes);
                    } else {
                        write_base64_unpadded(out, bytes);
                    }
                }
                Payload::Error { name, description } => {
                    out.extend([METADATA_END]);
                    out.extend(name.bytes());
                    if let Some(description) = description {
                        out.extend([ERROR_SEPARATOR]);
                        out.extend(description.bytes());
                    }
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::written;

    #[test]
    fn drop_requests_are_told_apart_by_their_keys() {
        for (x, y, pixel_y, expected) in [
            (None, None, None, Some(DropRequest::Finish)),
            (Some(2), None, None, Some(DropRequest::Data { index: 2 })),
            (
                Some(2),
                Some(3),
                None,
                Some(DropRequest::UriListEntry {
                    index: 2,
                    sub_index: 3,
                }),
            ),
            (
                Some(1),
                None,
                Some(5),
                Some(DropRequest::DirectoryEntry {
                    handle: 5,
                    index: 1,
                }),
            ),
            (
                None,
                None,
                Some(5),
                Some(DropRequest::CloseDirectory { handle: 5 }),
            ),
            (Some(0), None, None, None),
            (Some(1), Some(-1), None, None),
            (Some(0), None, Some(5), None),
        ] {
            assert_eq!(DropRequest::new(x, y, pixel_y), expected);
        }
    }

    #[test]
    fn payloads_are_split() {
        assert!(split_mime_types("a/b c/d").eq(["a/b", "c/d"]));
        assert_eq!(split_mime_types("").next(), None);
        assert_eq!(split_error("EIO:a:b"), ("EIO", Some("a:b")));
        assert_eq!(split_error("EIO"), ("EIO", None));
    }

    #[test]
    fn packets_are_written() {
        let data = |padded| Payload::Data {
            bytes: b"a",
            padded,
        };
        let error = |description| Payload::Error {
            name: "EIO",
            description,
        };
        for (event, keys, more, id, payload, expected) in [
            (
                EventType::Query,
                &[][..],
                None,
                0,
                Payload::Text(""),
                &b"\x1b]72;t=q\x1b\\"[..],
            ),
            (
                EventType::DropMove,
                &[(MetadataKey::X, -1), (MetadataKey::Y, 2)],
                Some(More::Remaining),
                u32::MAX,
                Payload::Text("a/b c/d"),
                b"\x1b]72;t=m:x=-1:y=2:m=1:i=4294967295;a/b c/d\x1b\\",
            ),
            (
                EventType::RequestData,
                &[(MetadataKey::X, 1)],
                None,
                0,
                data(true),
                b"\x1b]72;t=r:x=1;YQ==\x1b\\",
            ),
            (
                EventType::RequestData,
                &[(MetadataKey::X, 1)],
                None,
                0,
                data(false),
                b"\x1b]72;t=r:x=1;YQ\x1b\\",
            ),
            (
                EventType::RequestData,
                &[],
                Some(More::Last),
                0,
                Payload::Data {
                    bytes: b"",
                    padded: true,
                },
                b"\x1b]72;t=r:m=0\x1b\\",
            ),
            (
                EventType::OfferError,
                &[],
                None,
                0,
                error(None),
                b"\x1b]72;t=E;EIO\x1b\\",
            ),
            (
                EventType::OfferError,
                &[],
                None,
                0,
                error(Some("bad")),
                b"\x1b]72;t=E;EIO:bad\x1b\\",
            ),
        ] {
            assert_eq!(
                written(|out| write_packet(out, event, keys.iter().copied(), more, id, payload)),
                expected,
                "{event:?} {keys:?} {payload:?}"
            );
        }
    }

    #[test]
    fn offer_notices_are_written() {
        for (notice, expected) in [
            (
                OfferNotice::Accepted { mime_index: 2 },
                &b"\x1b]72;t=e:x=1:y=2\x1b\\"[..],
            ),
            (
                OfferNotice::ActionChanged(DropOperation::Move),
                b"\x1b]72;t=e:x=2:o=2\x1b\\",
            ),
            (OfferNotice::Dropped, b"\x1b]72;t=e:x=3\x1b\\"),
            (
                OfferNotice::Finished(FinishOutcome::Canceled),
                b"\x1b]72;t=e:x=4:y=1\x1b\\",
            ),
            (
                OfferNotice::DataRequest { mime_index: 5 },
                b"\x1b]72;t=e:x=5:y=5\x1b\\",
            ),
        ] {
            assert_eq!(
                written(|out| write_packet(
                    out,
                    EventType::OfferEvent,
                    notice.keys(),
                    None,
                    0,
                    Payload::Text("")
                )),
                expected,
                "{notice:?}"
            );
        }
    }
    use crate::test_support::check_bytes;
    use crate::test_support::check_numbers;

    #[test]
    fn bytes_match_the_fixed_lists() {
        check_bytes::<MetadataKey>(b"tmioxyXY");
        check_bytes::<EventType>(b"aAmMrRopPeEkq");
    }

    #[test]
    fn numbers_match_the_fixed_lists() {
        check_numbers::<More>(&[0, 1]);
        check_numbers::<DropOperation>(&[0, 1, 2]);
        check_numbers::<OfferedOperations>(&[1, 2, 3]);
        check_numbers::<ImageFormat>(&[0, 24, 32, 100]);
        check_numbers::<OfferEvent>(&[1, 2, 3, 4, 5]);
        check_numbers::<FinishOutcome>(&[0, 1]);
        check_numbers::<OfferSwitch>(&[1, 2]);
    }

    #[test]
    fn spec_constants() {
        assert_eq!(METADATA_END, b';');
        assert_eq!(KEY_SEPARATOR, b':');
        assert_eq!(KEY_VALUE_SEPARATOR, b'=');
        assert_eq!(MIME_SEPARATOR, b' ');
        assert_eq!(OPACITY_SCALE, 1024);
        assert_eq!(START_DRAG_X, -1);
        assert_eq!(MAX_CHUNK_ENCODED_BYTES, 4096);
        assert_eq!(MIN_PRESENT_CAPACITY, 67108864);
        assert_eq!(ERROR_SEPARATOR, b':');
        assert_eq!(ERROR_UNKNOWN, "EUNKNOWN");
        assert_eq!(STATUS_OK, "OK");
        assert_eq!(CANCEL_DRAG_Y, -1);
        assert_eq!(LEFT_WINDOW, -1);
        assert_eq!(ACCEPT_MACHINE_ID_X, 1);
        assert_eq!(ENTRY_FILE, 0);
        assert_eq!(ENTRY_SYMLINK, 1);
        assert_eq!(ENTRY_SEPARATOR, 0x00);
        assert_eq!(REMOTE_SOURCE_X, 1);
        assert_eq!(URI_LIST_MIME, "text/uri-list");
        assert_eq!(MACHINE_ID_VERSION, "1");
        assert_eq!(MACHINE_ID_VERSION_SEPARATOR, b':');
        assert_eq!(MACHINE_ID_HMAC_KEY, b"tty-dnd-protocol-machine-id");
    }
}
