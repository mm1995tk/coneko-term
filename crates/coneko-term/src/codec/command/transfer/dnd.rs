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
//! 変更の前の読み方を保つ。OSC 5113（[`crate::codec::command::transfer::file_transfer`]）とは読み方が違う。
//!
//! - `i`・`o`・`x`・`y`・`X`・`Y`: `str::parse::<i64>` と同じ（先頭の `+` か `-` を 1 つ、先頭の `0` を受ける）。
//!   `i32` に収まらなければパケットを読まない。`i` は負でも読まない。
//! - `m`: 字の並びがちょうど `1` のときだけ続きあり。ほかは全部続きなし。
//! - `t`: ちょうど 1 字。0 字か 2 字以上ならパケットを読まない。知らない字もそのまま持つ。
//! - 同じキーが何度もあれば後のものを読み、`=` の無い項目と知らないキーは読み飛ばす。

mod parse;
mod payload;
mod write;

use terminal_control_functions::kitty::dnd::{
    DropOperation, ImageFormat, OfferedOperations, ENTRY_FILE, ENTRY_SYMLINK, ERROR_UNKNOWN,
    LEFT_WINDOW, OPACITY_SCALE,
};

pub use crate::codec::support::osc::Terminator;
pub use parse::{from_osc, Command, Meta, Packet};
pub use payload::{decode, error_payload, is_uri_list, join_mime_types, mime_types};
/// `t` の値（[`Meta::event_type`]）と、`t=o` の `x` の値（[`Meta::offer_switch`]）。
pub use terminal_control_functions::kitty::dnd::{EventType, OfferSwitch};
pub use write::{
    write_drag_error, write_drag_gesture, write_drag_notice, write_drag_started, write_drop_data,
    write_drop_error, write_drop_position, write_query_reply, write_remote_request,
};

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
            DndOperation::Copy => u32::from(DropOperation::Copy),
            DndOperation::Move => u32::from(DropOperation::Move),
        }
    }

    /// `o` の値から。0（断った・決めていない）は `Some(None)`、知らない値は `None`。
    pub fn from_code(code: i32) -> Option<Option<DndOperation>> {
        match DropOperation::try_from(u32::try_from(code).ok()?).ok()? {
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
        Some(match OfferedOperations::try_from(u32::from(bits)).ok()? {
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
            u32::from(OfferedOperations::Copy)
        } else {
            0
        };
        let r#move = if self.r#move {
            u32::from(OfferedOperations::Move)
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
            match ImageFormat::try_from(u32::try_from(code.unwrap_or(0)).ok()?).ok()? {
                ImageFormat::Text => DragImageFormat::Text,
                ImageFormat::Rgb => DragImageFormat::Rgb,
                ImageFormat::Rgba => DragImageFormat::Rgba,
                ImageFormat::Png => DragImageFormat::Png,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_image_format_and_opacity() {
        assert_eq!(
            DragImageFormat::from_code(None),
            Some(DragImageFormat::Text)
        );
        assert_eq!(
            DragImageFormat::from_code(Some(24)),
            Some(DragImageFormat::Rgb)
        );
        assert_eq!(
            DragImageFormat::from_code(Some(32)),
            Some(DragImageFormat::Rgba)
        );
        assert_eq!(
            DragImageFormat::from_code(Some(100)),
            Some(DragImageFormat::Png)
        );
        assert_eq!(DragImageFormat::from_code(Some(1)), None);
        assert_eq!(DragImageFormat::from_code(Some(-24)), None);
        assert_eq!(opacity(None), Some(0));
        assert_eq!(opacity(Some(1024)), Some(1024));
        assert_eq!(opacity(Some(1025)), None);
        assert_eq!(opacity(Some(-1)), None);
    }

    #[test]
    fn entry_forms_and_reserved_handles() {
        assert_eq!(DragEntryForm::from_code(None), Some(DragEntryForm::File));
        assert_eq!(
            DragEntryForm::from_code(Some(1)),
            Some(DragEntryForm::Symlink)
        );
        assert_eq!(
            DragEntryForm::from_code(Some(9)),
            Some(DragEntryForm::Directory(9))
        );
        assert_eq!(DragEntryForm::from_code(Some(-1)), None);
        assert!(DropForm::is_reserved_handle(0));
        assert!(DropForm::is_reserved_handle(1));
        assert!(!DropForm::is_reserved_handle(2));
    }

    #[test]
    fn operation_bits() {
        assert_eq!(DndOperations::from_bits(0), None);
        assert_eq!(DndOperations::from_bits(4), None);
        for bits in 1..=3 {
            assert_eq!(DndOperations::from_bits(bits).unwrap().bits(), bits);
        }
        assert_eq!(DndOperations::default().bits(), 0);
    }

    #[test]
    fn error_codes() {
        assert_eq!(DndError::Eunknown.code(), "EUNKNOWN");
        assert_eq!(DndError::Emfile.code(), "EMFILE");
    }
}
