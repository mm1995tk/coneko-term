//! kitty のドラッグとドロップの命令（OSC 72）と、PTY へ出すパケットの書き出し。
//!
//! キー・値・区切り・決まった値の定義は `terminal-control-functions` の `kitty::dnd` のものを使う。
//!
//! ここは、1 つの OSC を読んで値にすること（[`Command::packet`]）と、ペイロードを読むこと（[`mime_types`]・
//! [`error_payload`]）と、パケットのバイト列を書くことだけをする。分けて送られたペイロード（`m=1`）の組み立て、
//! ドロップの段階・答え待ちの頼み・ドラッグの申し出などの状態、端末の上限、どの誤りを返すかの判断、イベントは、
//! 端末本体が持つ。OS のドラッグとドロップにつなぐこと、ファイルを読み書きすることは呼ぶ側の仕事。
//!
//! # 数と語の読み方
//!
//! 変更の前の読み方を保つ。OSC 5113（[`crate::file_transfer`]）とは読み方が違う。
//!
//! - `i`・`o`・`x`・`y`・`X`・`Y`: `str::parse::<i64>` と同じ（先頭の `+` か `-` を 1 つ、先頭の `0` を受ける）。
//!   `i32` に収まらなければパケットを読まない。`i` は負でも読まない。
//! - `m`: 字の並びがちょうど `1` のときだけ続きあり。ほかは全部続きなし。
//! - `t`: ちょうど 1 字。0 字か 2 字以上ならパケットを読まない。知らない字もそのまま持つ。
//! - 同じキーが何度もあれば後のものを読み、`=` の無い項目と知らないキーは読み飛ばす。

use std::io::Write as _;

use terminal_control_functions::kitty::dnd::{
    DropOperation, FinishOutcome, ImageFormat, MetadataKey, More, OfferEvent, OfferedOperations,
    ACCEPT_MACHINE_ID_X, CANCEL_DRAG_Y, ENTRY_FILE, ENTRY_SYMLINK, ERROR_SEPARATOR, ERROR_UNKNOWN,
    KEY_SEPARATOR, KEY_VALUE_SEPARATOR, LEFT_WINDOW, MAX_CHUNK_ENCODED_BYTES, METADATA_END,
    MIME_SEPARATOR, OPACITY_SCALE, REMOTE_SOURCE_X, START_DRAG_X, STATUS_OK, URI_LIST_MIME,
};
use terminal_control_functions::kitty::OperatingSystemCommand as KittyOsc;

pub use crate::osc::Terminator;
use crate::{base64, osc};
/// `t` の値（[`Meta::event_type`]）と、`t=o` の `x` の値（[`Meta::offer_switch`]）。
pub use terminal_control_functions::kitty::dnd::{EventType, OfferSwitch};

/// 分けて送る生のデータの大きさ（base64 にすると、1 パケットの上限ちょうどになる）。
const RAW_CHUNK: usize = MAX_CHUNK_ENCODED_BYTES / 4 * 3;

/// ドラッグの位置。セルは左上が (0, 0)。画素は左上からのずれ。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DndLocation {
    /// セルの x。
    pub x: i32,
    /// セルの y。
    pub y: i32,
    /// 画素の x。
    pub pixel_x: i32,
    /// 画素の y。
    pub pixel_y: i32,
}

impl DndLocation {
    /// ドラッグが窓から出たことを表す位置（`x`・`y` が [`LEFT_WINDOW`]、画素は 0）。
    pub const LEFT_WINDOW: DndLocation = DndLocation {
        x: LEFT_WINDOW,
        y: LEFT_WINDOW,
        pixel_x: 0,
        pixel_y: 0,
    };
}

/// ドロップやドラッグの操作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DndOperation {
    /// コピー（1）。
    Copy,
    /// 移動（2）。
    Move,
}

impl DndOperation {
    fn number(self) -> u32 {
        match self {
            DndOperation::Copy => DropOperation::Copy.number(),
            DndOperation::Move => DropOperation::Move.number(),
        }
    }

    /// `o` の値から。0（断った・決めていない）は `Some(None)`、知らない値は `None`。
    pub fn from_code(code: i32) -> Option<Option<DndOperation>> {
        match DropOperation::from_number(u32::try_from(code).ok()?)? {
            DropOperation::None => Some(None),
            DropOperation::Copy => Some(Some(DndOperation::Copy)),
            DropOperation::Move => Some(Some(DndOperation::Move)),
        }
    }
}

/// 許す操作の組（1 が copy、2 が move、3 が両方）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DndOperations {
    /// コピーを許す。
    pub copy: bool,
    /// 移動を許す。
    pub r#move: bool,
}

impl DndOperations {
    /// 仕様の数（1・2・3）から。0 や知らない値は `None`。
    pub fn from_bits(bits: u8) -> Option<DndOperations> {
        Some(match OfferedOperations::from_number(u32::from(bits))? {
            OfferedOperations::Copy => DndOperations {
                copy: true,
                r#move: false,
            },
            OfferedOperations::Move => DndOperations {
                copy: false,
                r#move: true,
            },
            OfferedOperations::Either => DndOperations {
                copy: true,
                r#move: true,
            },
        })
    }

    /// 仕様の数（1・2・3、どちらも許さないなら 0）。
    pub fn bits(self) -> u8 {
        let copy = if self.copy {
            OfferedOperations::Copy.number()
        } else {
            0
        };
        let r#move = if self.r#move {
            OfferedOperations::Move.number()
        } else {
            0
        };
        (copy | r#move) as u8
    }
}

/// ターミナルが答えるエラー（POSIX の記号名）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DndError {
    /// 無い。
    Enoent,
    /// 不正。
    Einval,
    /// 知らないエラー。
    Eunknown,
    /// 許されない。
    Eperm,
    /// 入出力のエラー。
    Eio,
    /// 頼みが多すぎる。
    Emfile,
    /// 資源が足りない。
    Enomem,
    /// 大きすぎる。
    Efbig,
}

impl DndError {
    /// 誤りの名前（`ENOENT` など）。
    pub fn code(self) -> &'static str {
        match self {
            DndError::Enoent => "ENOENT",
            DndError::Einval => "EINVAL",
            DndError::Eunknown => ERROR_UNKNOWN,
            DndError::Eperm => "EPERM",
            DndError::Eio => "EIO",
            DndError::Emfile => "EMFILE",
            DndError::Enomem => "ENOMEM",
            DndError::Efbig => "EFBIG",
        }
    }
}

/// ドロップされたデータの頼み。鍵は仕様の `x`・`y`・`Y`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropRequest {
    /// `t=r:x=idx`: 落とされた一覧の `index` 番目（1 始まり）の MIME の種類のデータ。
    Data {
        /// 1 始まりの番号。
        index: u32,
    },
    /// `t=r:x=idx:y=subidx`: `text/uri-list`（`index` 番目の種類）の `sub_index` 番目の項目
    /// （遠くの機械からのドロップ）。
    Entry {
        /// `text/uri-list` の、MIME の種類の中の番号（1 始まり）。
        index: u32,
        /// 一覧の中の項目の番号（1 始まり）。
        sub_index: u32,
    },
    /// `t=r:Y=handle:x=num`: ディレクトリ（`handle`）の `index` 番目（1 始まり）の項目。
    DirEntry {
        /// ディレクトリの handle。
        handle: u32,
        /// ディレクトリの中の番号（1 始まり）。
        index: u32,
    },
    /// `t=r:Y=handle`: ディレクトリを読み終えた。handle を捨ててよい。
    DirClose {
        /// ディレクトリの handle。
        handle: u32,
    },
}

/// 組めなかった頼み（[`DropRequest::from_meta`]）。断りの `t=R` に、届いたキーをそのまま付けて返すため。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RejectedRequest {
    /// `x`。
    pub x: Option<i32>,
    /// `y`。
    pub y: Option<i32>,
    /// `Y`。
    pub pixel_y: Option<i32>,
}

impl DropRequest {
    /// `t=r` のメタデータから頼みを組む。データの頼みでなく、ドロップの終わり（`x` も `Y` も無い）なら
    /// `None`。頼みとして組めなければ `Some(Err(…))`。
    pub fn from_meta(meta: &Meta) -> Option<Result<DropRequest, RejectedRequest>> {
        if meta.x.is_none() && meta.pixel_y.is_none() {
            return None;
        }
        let positive = |n: Option<i32>| n.and_then(|n| u32::try_from(n).ok()).filter(|&n| n >= 1);
        let handle = meta.pixel_y.map(|h| u32::try_from(h).unwrap_or(u32::MAX));
        let req = match (handle, meta.x, meta.y) {
            (Some(handle), None, _) => Some(DropRequest::DirClose { handle }),
            (Some(handle), Some(_), _) => {
                positive(meta.x).map(|index| DropRequest::DirEntry { handle, index })
            }
            (None, Some(_), Some(_)) => positive(meta.x)
                .zip(positive(meta.y))
                .map(|(index, sub_index)| DropRequest::Entry { index, sub_index }),
            (None, Some(_), None) => positive(meta.x).map(|index| DropRequest::Data { index }),
            (None, None, _) => None,
        };
        Some(req.ok_or(RejectedRequest {
            x: meta.x,
            y: meta.y,
            pixel_y: meta.pixel_y,
        }))
    }

    fn write_keys(&self, out: &mut Vec<u8>) {
        match *self {
            DropRequest::Data { index } => key(out, MetadataKey::X, index.into()),
            DropRequest::Entry { index, sub_index } => {
                key(out, MetadataKey::X, index.into());
                key(out, MetadataKey::Y, sub_index.into());
            }
            DropRequest::DirEntry { handle, index } => {
                key(out, MetadataKey::PixelY, handle.into());
                key(out, MetadataKey::X, index.into());
            }
            DropRequest::DirClose { handle } => key(out, MetadataKey::PixelY, handle.into()),
        }
    }
}

/// データの答えの形（`X` 鍵）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropForm {
    /// MIME の種類のデータ（[`DropRequest::Data`] への答え）。`remote` が真なら、送り元が別の
    /// 機械（`X=1`、`text/uri-list` の答えにだけ付ける）。
    Mime {
        /// 送り元が、プログラムとは別の機械か。
        remote: bool,
    },
    /// 普通のファイルの中身。
    File,
    /// シンボリックリンク。データはリンク先。
    Symlink,
    /// ディレクトリ。データは、中の項目を NUL で区切った一覧。`u32` は handle（0 と 1 以外）。
    Directory(u32),
}

impl DropForm {
    /// ディレクトリの handle に使えない値（ふつうのファイルとシンボリックリンクを表す値）か。
    pub fn is_reserved_handle(handle: u32) -> bool {
        [ENTRY_FILE, ENTRY_SYMLINK]
            .into_iter()
            .any(|v| u32::try_from(v) == Ok(handle))
    }
}

/// 画像の形式（`y` 鍵）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragImageFormat {
    /// 24 ビットの RGB（sRGB）。
    Rgb,
    /// 32 ビットの RGBA（sRGB）。
    Rgba,
    /// PNG。
    Png,
    /// UTF-8 のテキスト。ターミナルが描く。
    Text,
}

impl DragImageFormat {
    /// `y` の値から（省略は 0、字）。知らない値は `None`。
    pub fn from_code(code: Option<i32>) -> Option<DragImageFormat> {
        Some(
            match ImageFormat::from_number(u32::try_from(code.unwrap_or(0)).ok()?)? {
                ImageFormat::Text => DragImageFormat::Text,
                ImageFormat::Rgb => DragImageFormat::Rgb,
                ImageFormat::Rgba => DragImageFormat::Rgba,
                ImageFormat::Png => DragImageFormat::Png,
                _ => return None,
            },
        )
    }

    /// 1 画素のバイト数（生の画素の形式だけ）。
    pub fn bytes_per_pixel(self) -> Option<u64> {
        match self {
            DragImageFormat::Rgb => Some(3),
            DragImageFormat::Rgba => Some(4),
            DragImageFormat::Png | DragImageFormat::Text => None,
        }
    }
}

/// 字の画像の不透明度（`o`、省略は 0）。0 から [`OPACITY_SCALE`] の外なら `None`。
pub fn opacity(code: Option<i32>) -> Option<u32> {
    u32::try_from(code.unwrap_or(0))
        .ok()
        .filter(|&o| o <= OPACITY_SCALE)
}

/// 遠くの機械へのドラッグで、プログラムが返した項目の形（`X` 鍵）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragEntryForm {
    /// 普通のファイルの中身。
    File,
    /// シンボリックリンク。データはリンク先。
    Symlink,
    /// ディレクトリ。データは、中の項目を NUL で区切った一覧。`u32` は handle。
    Directory(u32),
}

impl DragEntryForm {
    /// `X` の値から（省略は 0、ふつうのファイル）。負なら `None`。
    pub fn from_code(code: Option<i32>) -> Option<DragEntryForm> {
        match code.unwrap_or(ENTRY_FILE) {
            ENTRY_FILE => Some(DragEntryForm::File),
            ENTRY_SYMLINK => Some(DragEntryForm::Symlink),
            h if h > ENTRY_SYMLINK => Some(DragEntryForm::Directory(h as u32)),
            _ => None,
        }
    }
}

/// 遠くの機械へのドラッグで、項目を指す鍵（仕様の `x`・`y`・`Y`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragEntryKey {
    /// `text/uri-list` の中の番号（1 始まり）。
    pub index: u32,
    /// ディレクトリの中の項目の番号（1 始まり）。トップの項目なら 0。
    pub sub_index: u32,
    /// 親のディレクトリの handle。トップの項目なら 0。
    pub parent: u32,
}

/// ドラッグとドロップの OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        KittyOsc::DragAndDrop.number()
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
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// 中身を読む。Ps の後に `;` が無い、メタデータが UTF-8 でない、数が読めない（`i32` に収まらない・`i` が
    /// 負）、`t` が 1 字でないものは `None`。
    pub fn packet(self) -> Option<Packet<'a>> {
        let sep = self.data.iter().position(|&b| b == METADATA_END)?;
        let (meta, payload) = osc::split(&self.data[sep + 1..]);
        Some(Packet {
            meta: Meta::parse(std::str::from_utf8(meta).ok()?)?,
            payload,
        })
    }
}

/// 1 つのパケットのメタデータ。`o`・`x`・`y`・`X`・`Y` の意味は `t` ごとに違うので、数のまま持つ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meta {
    /// `t` の 1 字（省略は `a`）。知らない字もそのまま持つ（分けて送っている途中に別の `t` が来たかを見るため）。
    pub kind: char,
    /// `t` が書いてあったか（分けて送る続きのパケットは `t` を省いてよい）。
    pub kind_given: bool,
    /// `m` がちょうど `1`（続きの塊がある）。
    pub more: bool,
    /// `i`（省略は 0）。
    pub id: u32,
    /// `o`。
    pub operation: Option<i32>,
    /// `x`。
    pub x: Option<i32>,
    /// `y`。
    pub y: Option<i32>,
    /// `X`。
    pub pixel_x: Option<i32>,
    /// `Y`。
    pub pixel_y: Option<i32>,
}

impl Meta {
    fn parse(meta: &str) -> Option<Meta> {
        let mut m = Meta {
            kind: EventType::AcceptDrops.byte() as char,
            kind_given: false,
            more: false,
            id: 0,
            operation: None,
            x: None,
            y: None,
            pixel_x: None,
            pixel_y: None,
        };
        for kv in meta.split(KEY_SEPARATOR as char) {
            let Some((k, v)) = kv.split_once(KEY_VALUE_SEPARATOR as char) else {
                continue;
            };
            let key = match k.as_bytes() {
                [b] => MetadataKey::from_byte(*b),
                _ => None,
            };
            let int = || v.parse::<i64>().ok().and_then(|n| i32::try_from(n).ok());
            match key {
                Some(MetadataKey::EventType) => {
                    let mut cs = v.chars();
                    m.kind = cs.next().filter(|_| cs.next().is_none())?;
                    m.kind_given = true;
                }
                Some(MetadataKey::More) => {
                    m.more = osc::number(v.as_bytes()).and_then(More::from_number)
                        == Some(More::Remaining)
                }
                Some(MetadataKey::Id) => m.id = u32::try_from(int()?).ok()?,
                Some(MetadataKey::Operation) => m.operation = Some(int()?),
                Some(MetadataKey::X) => m.x = Some(int()?),
                Some(MetadataKey::Y) => m.y = Some(int()?),
                Some(MetadataKey::PixelX) => m.pixel_x = Some(int()?),
                Some(MetadataKey::PixelY) => m.pixel_y = Some(int()?),
                _ => {}
            }
        }
        Some(m)
    }

    /// `t` を規格の値として読む。知らない字なら `None`。
    pub fn event_type(&self) -> Option<EventType> {
        u8::try_from(self.kind).ok().and_then(EventType::from_byte)
    }

    /// データを運ぶ出来事（`t=p`・`t=e`・`t=k`）か。分けて送る上限と、上限を超えたときにドラッグを止めるかが違う。
    pub fn carries_data(&self) -> bool {
        matches!(
            self.event_type(),
            Some(EventType::PresentData | EventType::OfferEvent | EventType::RemoteData)
        )
    }

    /// `t=a` で、ペイロードが機械の ID だけのパケットか（`x` が [`ACCEPT_MACHINE_ID_X`]）。
    pub fn is_machine_id(&self) -> bool {
        self.x == Some(ACCEPT_MACHINE_ID_X)
    }

    /// `t=o` の `x`。申し出の切り替えでなければ `None`。
    pub fn offer_switch(&self) -> Option<OfferSwitch> {
        OfferSwitch::from_number(u32::try_from(self.x?).ok()?)
    }

    /// `o` をドロップの操作として読む（省略は 0）。知らない値なら `None`。
    pub fn drop_operation(&self) -> Option<Option<DndOperation>> {
        DndOperation::from_code(self.operation.unwrap_or(0))
    }

    /// `t=o` の `o` を申し出る操作として読む（省略は 0、読めない）。
    pub fn offered_operations(&self) -> Option<DndOperations> {
        u8::try_from(self.operation.unwrap_or(0))
            .ok()
            .and_then(DndOperations::from_bits)
    }

    /// `t=P` の `x` がドラッグを始める値（[`START_DRAG_X`]、省略は 0）か。
    pub fn starts_drag(&self) -> bool {
        self.x.unwrap_or(0) == START_DRAG_X
    }

    /// `t=E` の `y` がドラッグ全体をやめる値（[`CANCEL_DRAG_Y`]）か。
    pub fn cancels_drag(&self) -> bool {
        self.y == Some(CANCEL_DRAG_Y)
    }
}

/// OSC 72 のパケット 1 つ（`メタデータ ; ペイロード`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet<'a> {
    /// メタデータ。
    pub meta: Meta,
    /// ペイロード（base64 かテキストのまま）。
    pub payload: &'a [u8],
}

/// ペイロードの MIME の種類の並び（空白で区切る）。UTF-8 でなければ `None`。
///
/// 仕様の区切りは空白 1 字（[`MIME_SEPARATOR`]）だが、変更の前の挙動を保つため、ほかの ASCII の空白
/// （タブ・改行など）も区切りとして受け、続いた区切りは 1 つとして読む。
pub fn mime_types(payload: &[u8]) -> Option<std::str::SplitAsciiWhitespace<'_>> {
    std::str::from_utf8(payload)
        .ok()
        .map(str::split_ascii_whitespace)
}

/// MIME の種類を、区切り（[`MIME_SEPARATOR`]）でつないだテキストにする。
pub fn join_mime_types<'m>(mimes: impl IntoIterator<Item = &'m str>) -> String {
    let mut text = String::new();
    for (i, m) in mimes.into_iter().enumerate() {
        if i > 0 {
            text.push(MIME_SEPARATOR as char);
        }
        text.push_str(m);
    }
    text
}

/// `text/uri-list`（[`URI_LIST_MIME`]）か。
pub fn is_uri_list(mime: &str) -> bool {
    mime == URI_LIST_MIME
}

/// 誤りのペイロード（`名前[:説明]`）を読む。名前は英大文字・数字・`_` だけを 32 字まで残し、空なら
/// [`ERROR_UNKNOWN`]。説明はそのまま返す（字の制限は呼ぶ側がする）。
pub fn error_payload(payload: &[u8]) -> (String, String) {
    let text = String::from_utf8_lossy(payload);
    let (name, description) = text
        .split_once(ERROR_SEPARATOR as char)
        .unwrap_or((&text, ""));
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
        .take(32)
        .collect();
    let name = if name.is_empty() {
        ERROR_UNKNOWN.to_string()
    } else {
        name
    };
    (name, description.to_string())
}

/// ペイロードの base64（詰め物は省いてよい）を戻す。読めなければ `None`。
pub fn decode(payload: &[u8]) -> Option<Vec<u8>> {
    base64::decode_trailing_padding(payload)
}

// ---- PTY へ出すパケット ----

fn key(out: &mut Vec<u8>, key: MetadataKey, value: i64) {
    out.push(KEY_SEPARATOR);
    out.push(key.byte());
    out.push(KEY_VALUE_SEPARATOR);
    let _ = write!(out, "{value}");
}

/// `ESC ] 72 ; t=K <keys> [:m=…] [:i=…] [; 中身] ESC \`。`keys` は、`:` から始まるキーの並びを書く。
fn packet(
    out: &mut Vec<u8>,
    kind: EventType,
    keys: impl FnOnce(&mut Vec<u8>),
    more: Option<More>,
    id: u32,
    payload: &[u8],
) {
    osc::write_start(out);
    let _ = write!(out, "{}", KittyOsc::DragAndDrop.number());
    out.push(METADATA_END);
    out.push(MetadataKey::EventType.byte());
    out.push(KEY_VALUE_SEPARATOR);
    out.push(kind.byte());
    keys(out);
    if let Some(more) = more {
        key(out, MetadataKey::More, more.number().into());
    }
    if id != 0 {
        key(out, MetadataKey::Id, id.into());
    }
    if !payload.is_empty() {
        out.push(METADATA_END);
        out.extend_from_slice(payload);
    }
    Terminator::St.write(out);
}

/// テキストを、1 パケットの上限を超えるなら `m=1` で分けて書く（字の途中では分けない）。
fn text_packets(
    out: &mut Vec<u8>,
    kind: EventType,
    keys: impl Fn(&mut Vec<u8>),
    id: u32,
    text: &str,
) {
    if text.len() <= MAX_CHUNK_ENCODED_BYTES {
        packet(out, kind, keys, None, id, text.as_bytes());
        return;
    }
    let mut rest = text;
    while !rest.is_empty() {
        let mut n = rest.len().min(MAX_CHUNK_ENCODED_BYTES);
        while !rest.is_char_boundary(n) {
            n -= 1;
        }
        let (head, tail) = rest.split_at(n);
        let more = if tail.is_empty() {
            More::Last
        } else {
            More::Remaining
        };
        packet(out, kind, &keys, Some(more), id, head.as_bytes());
        rest = tail;
    }
}

/// データを base64 にして `m=1` で分けて書き、終わりに空の `m=0` を書く。
fn data_packets(
    out: &mut Vec<u8>,
    kind: EventType,
    keys: impl Fn(&mut Vec<u8>),
    id: u32,
    data: &[u8],
) {
    for chunk in data.chunks(RAW_CHUNK) {
        packet(
            out,
            kind,
            &keys,
            Some(More::Remaining),
            id,
            base64::encode(chunk).as_bytes(),
        );
    }
    packet(out, kind, &keys, Some(More::Last), id, b"");
}

fn error_text(error: &str, description: &str) -> Vec<u8> {
    let mut p = error.as_bytes().to_vec();
    if !description.is_empty() {
        p.push(ERROR_SEPARATOR);
        p.extend_from_slice(description.as_bytes());
    }
    p
}

fn location(out: &mut Vec<u8>, loc: DndLocation) {
    key(out, MetadataKey::X, loc.x.into());
    key(out, MetadataKey::Y, loc.y.into());
    key(out, MetadataKey::PixelX, loc.pixel_x.into());
    key(out, MetadataKey::PixelY, loc.pixel_y.into());
}

/// 対応の問い合わせ（`t=q`）への返事を書く。
pub fn write_query_reply(out: &mut Vec<u8>, id: u32) {
    packet(out, EventType::Query, |_| {}, None, id, b"");
}

/// ドラッグが窓の上で動いた（`t=m`）か、ドロップされた（`dropped` が真なら `t=M`）ことを書く。
/// `mimes` は空白で区切った MIME の種類（[`join_mime_types`]）。空なら書かない。
pub fn write_drop_position(
    out: &mut Vec<u8>,
    dropped: bool,
    loc: DndLocation,
    allowed: DndOperations,
    id: u32,
    mimes: &str,
) {
    let kind = if dropped {
        EventType::Dropped
    } else {
        EventType::DropMove
    };
    let keys = |out: &mut Vec<u8>| {
        location(out, loc);
        key(out, MetadataKey::Operation, allowed.bits().into());
    };
    text_packets(out, kind, keys, id, mimes);
}

/// ドロップされたデータの頼みへの答え（`t=r`）を書く。データは base64 にして分ける。
pub fn write_drop_data(
    out: &mut Vec<u8>,
    request: &DropRequest,
    form: DropForm,
    id: u32,
    data: &[u8],
) {
    let x = match form {
        DropForm::Mime { remote: true } => Some(i64::from(REMOTE_SOURCE_X)),
        DropForm::Symlink => Some(i64::from(ENTRY_SYMLINK)),
        DropForm::Mime { remote: false } | DropForm::File => None,
        DropForm::Directory(h) => Some(i64::from(h)),
    };
    let keys = |out: &mut Vec<u8>| {
        request.write_keys(out);
        if let Some(x) = x {
            key(out, MetadataKey::PixelX, x);
        }
    };
    data_packets(out, EventType::RequestData, keys, id, data);
}

/// 断りの `t=R` に付けるキー。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestKeys {
    /// キーを付けない（ドロップの前の終わりの知らせなど）。
    None,
    /// 組めた頼みのキー。
    Request(DropRequest),
    /// 組めなかった頼みの、届いたキー（`x`・`y`・`Y` の順）。
    Rejected(RejectedRequest),
}

/// ドロップの頼みへの誤り（`t=R`、ペイロードは `名前[:説明]`）を書く。
pub fn write_drop_error(
    out: &mut Vec<u8>,
    keys: RequestKeys,
    id: u32,
    error: DndError,
    description: &str,
) {
    let write_keys = |out: &mut Vec<u8>| match keys {
        RequestKeys::None => {}
        RequestKeys::Request(r) => r.write_keys(out),
        RequestKeys::Rejected(r) => {
            for (k, v) in [
                (MetadataKey::X, r.x),
                (MetadataKey::Y, r.y),
                (MetadataKey::PixelY, r.pixel_y),
            ] {
                if let Some(v) = v {
                    key(out, k, v.into());
                }
            }
        }
    };
    packet(
        out,
        EventType::RequestError,
        write_keys,
        None,
        id,
        &error_text(error.code(), description),
    );
}

/// ドラッグの誤り（`t=E`、`y` があれば MIME の種類の番号）を書く。ペイロードは `名前[:説明]`。
pub fn write_drag_error(
    out: &mut Vec<u8>,
    y: Option<i32>,
    id: u32,
    error: DndError,
    description: &str,
) {
    let keys = |out: &mut Vec<u8>| {
        if let Some(y) = y {
            key(out, MetadataKey::Y, y.into());
        }
    };
    packet(
        out,
        EventType::OfferError,
        keys,
        None,
        id,
        &error_text(error.code(), description),
    );
}

/// ドラッグを始められた（`t=E ; OK`）ことを書く。
pub fn write_drag_started(out: &mut Vec<u8>, id: u32) {
    packet(
        out,
        EventType::OfferError,
        |_| {},
        None,
        id,
        STATUS_OK.as_bytes(),
    );
}

/// ドラッグの身振り（`t=o` と位置）を書く。
pub fn write_drag_gesture(out: &mut Vec<u8>, loc: DndLocation, id: u32) {
    packet(
        out,
        EventType::Offer,
        |out| location(out, loc),
        None,
        id,
        b"",
    );
}

/// ドラッグの申し出の出来事（`t=e`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragNotice {
    /// 受け取られた。`u32` は、相手が欲しがっていそうな MIME の種類の番号（0 始まり）。
    Accepted(u32),
    /// しそうな操作が変わった。
    ActionChanged(Option<DndOperation>),
    /// ドロップされた。
    Dropped,
    /// 終わった。`canceled` が真なら、使う人がやめた。
    Finished {
        /// 使う人がやめたか。
        canceled: bool,
    },
    /// データの頼み。`u32` は MIME の種類の番号（0 始まり）。
    DataRequest(u32),
}

/// ドラッグの申し出の出来事（`t=e`）を書く。
pub fn write_drag_notice(out: &mut Vec<u8>, notice: DragNotice, id: u32) {
    let keys = |out: &mut Vec<u8>| {
        let (event, rest) = match notice {
            DragNotice::Accepted(i) => (OfferEvent::Accepted, Some((MetadataKey::Y, i64::from(i)))),
            DragNotice::ActionChanged(op) => (
                OfferEvent::ActionChanged,
                Some((
                    MetadataKey::Operation,
                    i64::from(op.map_or(DropOperation::None.number(), DndOperation::number)),
                )),
            ),
            DragNotice::Dropped => (OfferEvent::Dropped, None),
            DragNotice::Finished { canceled } => {
                let outcome = if canceled {
                    FinishOutcome::Canceled
                } else {
                    FinishOutcome::Completed
                };
                (
                    OfferEvent::Finished,
                    Some((MetadataKey::Y, i64::from(outcome.number()))),
                )
            }
            DragNotice::DataRequest(i) => (
                OfferEvent::DataRequest,
                Some((MetadataKey::Y, i64::from(i))),
            ),
        };
        key(out, MetadataKey::X, event.number().into());
        if let Some((k, v)) = rest {
            key(out, k, v);
        }
    };
    packet(out, EventType::OfferEvent, keys, None, id, b"");
}

/// 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目を頼む（`t=k`）ことを書く。
pub fn write_remote_request(out: &mut Vec<u8>, index: u32, id: u32) {
    packet(
        out,
        EventType::RemoteData,
        |out| key(out, MetadataKey::X, index.into()),
        None,
        id,
        b"",
    );
}

/// OSC の中身をドラッグとドロップの命令にする。Ps（最初の `;` の前）がちょうど `72` でなければ `None`
/// （`072` などは扱わない）。中身が読めない形でも `Some` を返す（[`Command::packet`] が `None`）。
#[inline]
pub fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    let number = osc::number(osc::split(data).0)?;
    (KittyOsc::from_number(number) == Some(KittyOsc::DragAndDrop)).then_some(Command {
        data,
        terminator: Terminator::from_bell(bell_terminated),
    })
}

#[cfg(test)]
mod tests;
