//! kitty の drag and drop protocol（OSC 72）。
//!
//! 仕様: <https://sw.kovidgoyal.net/kitty/dnd-protocol/>
//!
//! ここでは、PTY から来るパケットを読んでイベント（[`DndEvent`]。端末が [`crate::Event::Dnd`] にする）にする
//! ところと、呼ぶ側（GUI）がドロップやドラッグの状況を渡す API からパケットを組んで PTY へ出すバイト列にする
//! ところまでを行う。OS のドラッグとドロップにつなぐこと、ファイルを読む・書くことは呼ぶ側の仕事。
//!
//! # ドロップを受ける（Accepting drops）
//!
//! - プログラムが `t=a` で受け付けると言うと [`DndEvent::DropEnabled`]、`t=A` で
//!   [`DndEvent::DropDisabled`] になる。受け付けている間だけ、`drop_*` のメソッドは働く。
//! - GUI は OS のドラッグの動きを `Terminal::drop_move`・`Terminal::drop_leave`・
//!   `Terminal::drop_drop` で渡す（位置、MIME の種類、許す操作）。`t=m` / `t=M` の
//!   バイト列はここで仕様の形に組む。MIME の種類の一覧は、最初の移動と、変わったときと、`t=a` で受け付け直した
//!   あとだけ付ける。空白（一覧の
//!   区切り）・制御文字を含む種類、長すぎる種類、数の上限を超えた分は、一覧に入れない。
//! - プログラムの答え（`t=m:o=O`）は [`DndEvent::DropResponse`]、データの頼み（`t=r`）は
//!   [`DndEvent::DropRequest`]（番号は、GUI が `Terminal::drop_drop` に渡した一覧の中のもの）、終わり（`t=r:o=O`）は [`DndEvent::DropFinished`] になる。
//!   データの頼みのうち、ドロップの前・範囲外・`text/uri-list` を先に頼んでいない・頼みが多すぎる、
//!   はここですぐ `t=R` で断る。ドロップの途中に `t=R` を送ったら、ドロップはそこで終わり、
//!   [`DndEvent::DropFinished`]（取り消し）になる（仕様）。答えは `Terminal::drop_data_reply` と `Terminal::drop_error_reply`。
//!
//! # ドラッグを始める（Starting drags）
//!
//! - `t=o:x=1` が [`DndEvent::DragEnabled`]、`t=o:x=2` が [`DndEvent::DragDisabled`]。
//!   GUI がドラッグの身振りを見つけたら `Terminal::drag_gesture` で `t=o` をプログラムへ送る。
//! - プログラムの申し出（`t=o:o=flags`）、先に送るデータ（`t=p`）、画像、`t=P:x=-1` を溜め、
//!   そろったところで [`DndEvent::DragStart`] にする。GUI は OS のドラッグを始め、
//!   `Terminal::drag_started` か `Terminal::drag_error` で答える。答えと進み具合の知らせには、どのドラッグのものか
//!   （[`DragOffer::drag`]）を付け、いまのドラッグのものだけを受ける。
//! - 始まったあとの `t=e`（データ）・`t=E`（エラー・取り消し）・`t=k`（遠くの機械へのドラッグ）は
//!   それぞれイベントになる。OS 側の進み具合は `Terminal::drag_accepted` などで `t=e` にする。
//!
//! # そのほか
//!
//! - 対応の問い合わせ（`t=q`）には、その場で `t=q` を返す。
//! - `i` は、`t=a` と `t=o` で渡されたものを、そのあとの送信にそのまま入れる（多重化装置のため）。受け付けと
//!   有効化（`t=o:x=1`）は、`i` が無ければ 0（付けない）にし、やめる（`t=A`・`t=o:x=2`）と忘れる。パケットへの
//!   返事には、そのパケットに `i` があれば、それを入れる。
//! - 分けて送られたペイロード（`m=1`）は、そろってから 1 つとして扱う。最初のパケットの
//!   鍵だけを使う。別の `t` のパケットが割り込む・読めないパケットが来る・上限を超えると、途中のものを捨てて、
//!   残りの続き（`t` の無いパケット）を終わりまで読み飛ばす。`t` を省いた `t=a` として読まないため。
//! - 知らない `t`・不正な鍵・不正な数は捨てる。
//!
//! キー・値・区切り・決まった値の定義は `terminal-specs` の `kitty::dnd` のものを使う。パケット 1 つの
//! 読み方（キー・数・`t` の読み方）とバイト列の書き方は、バイト列と命令の型だけを扱う関数（`packet`・`send`）
//! にしてある。それ以外の、パケットをまたぐ状態・上限・どの誤りを返すかの判断・イベントは、ここと 2 つの側が持つ。
//!
//! どこも出口には書かず、起きたことを値で返す。PTY へ送るものは、書き方を持つ値（`Outgoing`）にする。
//! PTY からの入力は `apply` が、返事（問い合わせの返事・断り）とイベントを `Output` で返し、入出力の係が返事を
//! 返答の残り枠を通して出し、イベントを [`crate::Event::Dnd`] にする。呼ぶ側の働きかけは、
//! `Dnd::answer` が `Answered` で返し、入出力の係がパケットを枠を通さずに出し、イベントを同じ列に入れる。リセット（`Dnd::reset`）は、知らせるイベントを返す。
//!
//! # 作り
//!
//! - ここ（共通側）: 両側と読み書きで使う型（位置・操作・誤り・データの頼みと答えの形・ドラッグの項目など）、
//!   イベントの型、2 つの側をまとめる `Dnd`、分けて送られるパケットの組み立て、問い合わせの返事、`t` ごとの
//!   振り分け、命令 1 つの処理の結果（`Output`）、リセット、命令 1 つの処理（`apply`）。
//! - `packet`: 受け取ったパケット 1 つの読み取り（`packet::Command`・`packet::Meta`・データの頼み）と、
//!   ペイロード（MIME の種類の並び・誤り・base64）の読み方。
//! - `send`: PTY へ出すパケット（`Outgoing`）とその書き出し、上限を超えるデータの分け方。
//! - `target`: ドロップを受ける側のやり取りの途中の状態と遷移（`target::DropTarget`）。
//! - `source`: ドラッグを始める側のやり取りの途中の状態と遷移（`source::DragSource`）。
//!
//! 取り消すまで続く状態（ドロップを受け付けているか・ドラッグを始められるか・機械の ID・`i`）は、端末の状態の
//! `crate::terminal::drag_and_drop` が持つ。ここ（`apply` と `Dnd::answer`）は、それを引数で受け取り、2 つの側に
//! それぞれの分を渡して、途中の状態と組み合わせる。途中の状態（`Dnd`）は入出力の係が持つ。
//!
//! 2 つの側は互いの状態を読まない。両側に関わる処理（分けて送られるデータが上限を超えたときのドラッグの
//! 失敗と、リセット）は、ここが呼ぶ順を決める。呼ぶ側の働きかけ（[`crate::Terminal`] の
//! `drop_*`・`drag_*`）は、入出力の係が `Answer` にして `Dnd::answer` に渡し、返ったパケットを出口に入れる
//! （`driver/dispatch.rs`）。

mod packet;
mod send;
mod source;
mod target;

use terminal_specs::spec::kitty::dnd::{
    split_mime_types, DropOperation, EntryForm, ImageFormat, OfferedOperations, ENTRY_FILE,
    ENTRY_SYMLINK, ERROR_UNKNOWN, LEFT_WINDOW, OPACITY_SCALE,
};

pub(crate) use packet::{from_osc, Command};
use packet::{Decoded, Meta, Packet, Payload, Unreadable};
pub(crate) use send::Outgoing;
pub use source::{DragImage, DragOffer};
// `t` の値（`Meta::event_type`）と、`t=o` の `x` の値（`Meta::offer_switch`）。
use terminal_specs::spec::kitty::dnd::{EventType, OfferSwitch};

use crate::support::base64::Base64Decoder;
use crate::support::utf8::Utf8Check;
use crate::terminal::drag_and_drop::DragAndDrop;
use source::DragSource;
use source::MAX_PRESENT_BYTES;
use target::DropTarget;

/// 分けて送られるデータ 1 つの上限（base64 のまま、バイト）。
const MAX_DATA_CHAIN: usize = MAX_PRESENT_BYTES / 3 * 4 + 1024;
/// 分けて送られるテキスト（MIME の一覧など）1 つの上限（バイト）。
const MAX_TEXT_CHAIN: usize = 1024 * 1024;
/// MIME の種類の数の上限。
const MAX_MIMES: usize = 256;
/// MIME の種類 1 つの長さの上限（字）。
const MAX_MIME_LEN: usize = 255;
/// 機械の ID の長さの上限。
const MAX_MACHINE_ID: usize = 256;
/// エラーの説明の長さの上限（字）。
const MAX_DESCRIPTION: usize = 256;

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
    /// 仕様の値。
    fn spec(self) -> DropOperation {
        match self {
            DndOperation::Copy => DropOperation::Copy,
            DndOperation::Move => DropOperation::Move,
        }
    }

    /// `o` の値から。0（断った・決めていない）は `Some(None)`、知らない値は `None`。
    pub fn from_code(code: i64) -> Option<Option<DndOperation>> {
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

    /// 名前（[`DndError::code`] の値）に当たるエラー。知らない名前なら `None`。
    pub fn from_code(code: &str) -> Option<DndError> {
        [
            DndError::Enoent,
            DndError::Einval,
            DndError::Eunknown,
            DndError::Eperm,
            DndError::Eio,
            DndError::Emfile,
            DndError::Enomem,
            DndError::Efbig,
        ]
        .into_iter()
        .find(|e| e.code() == code)
    }
}

/// ドロップされたデータの頼み。答え（`Terminal::drop_data_reply`・`Terminal::drop_error_reply`）には、
/// 受け取った頼みをそのまま渡す。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropRequest {
    /// どのドロップの頼みか。ドロップのたびに変わる番号で、終わったドロップへの遅れた答えを、次のドロップの
    /// 同じ頼みへの答えと取り違えないために使う。プログラムには送らない。
    pub drop: u32,
    /// 頼まれたもの。
    pub kind: DropRequestKind,
}

/// ドロップの頼みの種類。鍵は仕様の `x`・`y`・`Y`。MIME の種類の番号は、`Terminal::drop_drop` に渡した一覧の中の
/// もの（プログラムに伝えなかった種類も数える）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropRequestKind {
    /// `t=r:x=idx`: 落とされた一覧の `index` 番目（1 始まり）の MIME の種類のデータ。
    Data {
        /// MIME の種類の番号（1 始まり）。
        index: u32,
    },
    /// `t=r:x=idx:y=subidx`: `text/uri-list`（`index` 番目の種類）の `sub_index` 番目の項目
    /// （遠くの機械からのドロップ）。
    Entry {
        /// `text/uri-list` の、MIME の種類の番号（1 始まり）。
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

/// 組めなかった頼み（[`DropRequestKind::from_meta`]）。断りの `t=R` に、届いたキーをそのまま付けて返すため。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RejectedRequest {
    /// `x`。
    pub x: Option<i64>,

    /// `y`。
    pub y: Option<i64>,

    /// `Y`。
    pub pixel_y: Option<i64>,
}

/// データの答えの形（`X` 鍵）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropForm {
    /// MIME の種類のデータ（[`DropRequestKind::Data`] への答え）。`remote` が真なら、送り元が別の
    /// 機械（`X=1`、`text/uri-list` の答えにだけ付ける）。
    Mime {
        /// 送り元が、プログラムとは別の機械か。
        remote: bool,
    },
    /// 普通のファイルの中身。
    File,
    /// シンボリックリンク。データはリンク先。
    Symlink,
    /// ディレクトリ。データは、中の項目を NUL で区切った一覧。`u32` は handle（2 から `i32::MAX` まで。
    /// [`DropForm::is_reserved_handle`]）。
    Directory(u32),
}

impl DropForm {
    /// ディレクトリの handle に使えない値か。ふつうのファイルとシンボリックリンクを表す値と、`i32` に収まらない値
    /// （仕様の整数は符号付きでも符号無しでもよい 32 ビットなので、符号付きで読むプログラムにも読める値だけを使う）。
    pub fn is_reserved_handle(handle: u32) -> bool {
        i32::try_from(handle).map_or(true, |h| h == ENTRY_FILE || h == ENTRY_SYMLINK)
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
    pub fn from_code(code: Option<i64>) -> Option<DragImageFormat> {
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
fn opacity(code: Option<i64>) -> Option<u32> {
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
    /// ディレクトリ。データは、中の項目を NUL で区切った一覧。中の値は handle（プログラムが決める、0 と 1 のほかの
    /// 32 ビットの整数。負のこともある）。
    Directory(i64),
}

impl DragEntryForm {
    /// `X` の値から（省略は 0、ふつうのファイル）。
    pub fn from_code(code: Option<i64>) -> DragEntryForm {
        match EntryForm::from(code.unwrap_or(0)) {
            EntryForm::File => DragEntryForm::File,
            EntryForm::Symlink => DragEntryForm::Symlink,
            EntryForm::Directory(handle) => DragEntryForm::Directory(handle),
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
    pub parent: i64,
}

/// 断りの `t=R` に付けるキー。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RequestKeys {
    /// キーを付けない（ドロップの前の終わりの知らせなど）。
    None,
    /// 組めた頼みのキー。
    Request(DropRequestKind),
    /// 組めなかった頼みの、届いたキー（`x`・`y`・`Y` の順）。
    Rejected(RejectedRequest),
}

/// OSC 72 から出るイベント。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DndEvent {
    /// プログラムがドロップを受け付けると言った（`t=a`）。`mimes` は、受け付ける MIME の種類
    /// （空でもよい）。
    DropEnabled {
        /// 受け付ける MIME の種類。
        mimes: Vec<String>,
    },
    /// プログラムがドロップを受け付けないと言った（`t=A`）、またはリセットされた。ドロップの途中なら、
    /// 先に [`DndEvent::DropFinished`]（取り消し）が出る。
    DropDisabled,
    /// ドラッグが窓の上にある間の、プログラムの答え（`t=m:o=O`）。GUI は OS に、ドロップを
    /// 受けるか・どの操作かを伝える。
    DropResponse {
        /// 行う操作。`None` は受け付けない。
        operation: Option<DndOperation>,
        /// 受けたい MIME の種類（好む順）。`None` は、一覧を変えない。
        mimes: Option<Vec<String>>,
    },
    /// ドロップされたデータの頼み。GUI が読み、`Terminal::drop_data_reply` か
    /// `Terminal::drop_error_reply` で答える。
    DropRequest(DropRequest),
    /// プログラムがドロップを読み終えた（`t=r:o=O`）。GUI は OS にドロップの完了を伝える。
    /// `operation` が `None` なら取り消し。ターミナルか GUI が頼みをエラーで断って、ドロップが終わったときも、これが出る。
    DropFinished {
        /// 最後に行った操作。
        operation: Option<DndOperation>,
    },
    /// プログラムがドラッグを始められると言った（`t=o:x=1`）。
    DragEnabled {
        /// プログラムの機械の ID（無ければ `None`）。
        machine_id: Option<String>,
    },
    /// プログラムがドラッグを始めないと言った（`t=o:x=2`）、またはリセットされた。
    DragDisabled,
    /// ドラッグを始める求め（`t=P:x=-1`）。GUI は OS のドラッグを始め、`Terminal::drag_started`
    /// か `Terminal::drag_error` で答える。
    DragStart(Box<DragOffer>),
    /// ドラッグの画像を変える（`t=P:x=idx`）。`None` は、画像を外す。
    DragImage {
        /// 画像の番号（0 始まり）。
        index: Option<u32>,
    },
    /// 頼まれた MIME の種類のデータ（`t=e:y=idx`）。`index` は 0 始まり。
    DragData {
        /// MIME の種類の番号（0 始まり）。
        index: u32,
        /// データ。
        data: Vec<u8>,
    },
    /// 頼まれた MIME の種類のデータが渡せない（`t=E:y=idx`）。
    DragDataError {
        /// MIME の種類の番号（0 始まり）。
        index: u32,
        /// POSIX の記号名（`ENOENT` など）。
        error: String,
        /// 説明（無ければ空）。
        description: String,
    },
    /// 遠くの機械へのドラッグの項目のデータ（`t=k`）。
    DragEntry {
        /// 項目を指す鍵。
        key: DragEntryKey,
        /// 形。
        form: DragEntryForm,
        /// データ。
        data: Vec<u8>,
    },
    /// プログラムがドラッグ全体を取り消した（`t=E:y=-1`）。
    DragCanceled,
    /// プログラムがエラーでドラッグを止めた（`y` の無い `t=E`）。
    DragAborted {
        /// POSIX の記号名。
        error: String,
        /// 説明（無ければ空）。
        description: String,
    },
}

/// 分けて送られるパケット（`m=1`）の、つなぎの途中。
#[derive(Debug, Default)]
enum Chain {
    /// 分けて送られている途中ではない。
    #[default]
    None,
    /// つないでいる途中。鍵は最初のパケットのもの。
    Joining { meta: Meta, body: ChainBody },
    /// 途中のものを捨てた。続きを終わりまで読み飛ばす。
    Skipping,
}

/// つないでいる途中の中身。データの種類（`t=p`・`t=e`・`t=k`）は届くたびに base64 を戻して溜め、
/// ほかの種類は文字のまま溜める。
#[derive(Debug)]
enum ChainBody {
    /// 文字（MIME の一覧など）。
    Text(Vec<u8>),
    /// 戻しながら溜めるデータ（字のドラッグ画像なら、UTF-8 の確かめも進める）。
    Data(Base64Decoder<Decoded>),
}

impl ChainBody {
    /// `meta` で始まるパケットの中身。`text`: 字のドラッグ画像なら、その画像の UTF-8 の確かめの続き。
    fn new(meta: &Meta, payload: &[u8], text: Option<Utf8Check>) -> ChainBody {
        let mut body = if meta.carries_data() {
            ChainBody::Data(packet::decoder(text))
        } else {
            ChainBody::Text(Vec::new())
        };
        body.push(payload);
        body
    }

    /// 溜めた長さ（データは base64 の長さ）。
    fn len(&self) -> usize {
        match self {
            ChainBody::Text(t) => t.len(),
            ChainBody::Data(d) => d.len(),
        }
    }

    fn push(&mut self, payload: &[u8]) {
        match self {
            ChainBody::Text(t) => t.extend_from_slice(payload),
            ChainBody::Data(d) => d.push(payload),
        }
    }
}

/// OSC 72 を 1 つ処理して起きたこと（[`apply`]）。
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Output {
    /// プログラムへの返事（問い合わせの返事・断り）。1 つの命令で出る返事は多くて 1 つ。入出力の係が返答の残り枠を
    /// 通して出す。
    pub(crate) reply: Option<Outgoing<'static>>,
    /// 呼ぶ側へ知らせること（起きた順）。入出力の係が [`crate::Event::Dnd`] にする。
    pub(crate) events: Vec<DndEvent>,
}

impl Output {
    fn reply(reply: Outgoing<'static>) -> Output {
        Output {
            reply: Some(reply),
            events: Vec::new(),
        }
    }

    fn event(event: DndEvent) -> Output {
        Output {
            reply: None,
            events: vec![event],
        }
    }

    fn with_event(self, event: DndEvent) -> Output {
        self.with_events(Some(event))
    }

    fn with_events(mut self, events: impl IntoIterator<Item = DndEvent>) -> Output {
        self.events.extend(events);
        self
    }
}

/// OSC 72 のやり取りの途中の状態。受け付け・申し出の続く状態は端末の状態が持ち（[`DragAndDrop`]）、
/// 命令の処理（[`apply`]）と呼ぶ側の答え（[`Dnd::answer`]）に渡す。読むだけの API（`Terminal::drop_accepting`・
/// `Terminal::drag_offers_enabled` など）は、端末の状態を直に読む。
#[derive(Debug, Default)]
pub(crate) struct Dnd {
    chain: Chain,
    /// ドロップを受ける側（窓の上のドラッグとドロップの途中）。
    target: DropTarget,
    /// ドラッグを始める側（身振り・溜めている申し出・始まったドラッグ）。
    source: DragSource,
}

// ---- 文字列（両側で使う）----

fn clean_text(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

/// 端末からプログラムへ、そのままの字で送れる MIME の種類か。
fn valid_mime(m: &str) -> bool {
    !m.is_empty()
        && m.chars().count() <= MAX_MIME_LEN
        && !m.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// 空白で区切った MIME の一覧。仕様の区切りは空白 1 字だが、kitty に合わせて、続けて書いた空白と前後の空白も
/// 受ける。多すぎれば `Efbig`、UTF-8 でないか、長すぎる種類があれば `Einval`。空白のほかの字は、kitty と同じく
/// 確かめない。
fn parse_mimes(payload: &[u8]) -> Result<Vec<String>, DndError> {
    let text = std::str::from_utf8(payload).map_err(|_| DndError::Einval)?;
    let mimes: Vec<String> = split_mime_types(text)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect();
    if mimes.len() > MAX_MIMES {
        return Err(DndError::Efbig);
    }
    if mimes.iter().any(|m| m.chars().count() > MAX_MIME_LEN) {
        return Err(DndError::Einval);
    }
    Ok(mimes)
}

fn parse_machine_id(payload: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(payload).ok()?;
    (!s.is_empty() && s.len() <= MAX_MACHINE_ID && s.bytes().all(|b| b.is_ascii_graphic()))
        .then(|| s.to_string())
}

/// 分けて送られるペイロード 1 つの上限。
fn chain_cap(meta: &Meta) -> usize {
    if meta.carries_data() {
        MAX_DATA_CHAIN
    } else {
        MAX_TEXT_CHAIN
    }
}

impl Chain {
    /// 途中のものを捨てたあとの状態。`more` が真なら、続きが来るので読み飛ばす。
    fn skip(more: bool) -> Chain {
        if more {
            Chain::Skipping
        } else {
            Chain::None
        }
    }
}

impl Dnd {
    /// やり取りの途中を全部捨てる（リセット）。受け付けていた・申し出ていた（`lasting`）なら、それを知らせる
    /// イベントを返す。イベントの順は、ドロップの途中なら `DropFinished`、受け付けていたら `DropDisabled`、
    /// 申し出ていたら `DragDisabled`。続く状態は読むだけ（RIS で初期に戻すのは端末の状態。この後に戻すこと）。
    pub(crate) fn reset(&mut self, lasting: &DragAndDrop) -> Vec<DndEvent> {
        self.chain = Chain::None;
        let mut events: Vec<DndEvent> = self.target.reset(&lasting.drops).collect();
        events.extend(self.source.reset(&lasting.drags));
        events
    }

    /// パケット 1 つを処理する。
    fn packet(&mut self, lasting: &mut DragAndDrop, packet: Packet<'_>) -> Output {
        let Packet { meta, payload } = packet;
        if meta.event_type() == Some(EventType::Query) {
            // 問い合わせは、分けて送られている途中でもよい。
            return Output::reply(send::query_reply(meta.id));
        }
        match std::mem::take(&mut self.chain) {
            Chain::Joining {
                meta: first,
                mut body,
            } if !meta.kind_given || meta.kind == first.kind => {
                if body.len() + payload.len() > chain_cap(&first) {
                    return self.too_long(lasting, &first, meta.more);
                }
                body.push(payload);
                if meta.more {
                    self.chain = Chain::Joining { meta: first, body };
                    return Output::default();
                }
                // 最後のパケットが空なら、データの終わりの印。
                let ended = payload.is_empty();
                return match body {
                    ChainBody::Text(text) => {
                        self.process(lasting, &first, Payload::Raw(&text), ended)
                    }
                    ChainBody::Data(data) => {
                        self.process(lasting, &first, Payload::Decoded(data.finish()), ended)
                    }
                };
            }
            Chain::Skipping if !meta.kind_given => {
                self.chain = Chain::skip(meta.more);
                return Output::default();
            }
            Chain::None => {}
            // 分けて送っている途中に別のパケットが来た: 仕様の違反。途中のものを捨てる。
            Chain::Joining { .. } | Chain::Skipping => self.chain = Chain::Skipping,
        }
        if meta.more {
            if payload.len() > chain_cap(&meta) {
                return self.too_long(lasting, &meta, true);
            }
            let text = self.source.image_text_check(&meta);
            let body = ChainBody::new(&meta, payload, text);
            self.chain = Chain::Joining { meta, body };
            return Output::default();
        }
        self.process(lasting, &meta, Payload::Raw(payload), payload.is_empty())
    }

    /// 上限を超えたものを捨てる。`meta` は最初のパケットの鍵、`more` は続きが来るか。
    fn too_long(&mut self, lasting: &DragAndDrop, meta: &Meta, more: bool) -> Output {
        self.chain = Chain::skip(more);
        if meta.carries_data() {
            // データを運ぶ種類（`t=p`・`t=e`・`t=k`）はすべてドラッグ側。
            let id = meta.reply_id(lasting.drags.id());
            return self.source.fail(id, DndError::Efbig);
        }
        Output::default()
    }

    /// 読めないパケットが来た。途中のものは欠けるので捨てる。
    fn unreadable(&mut self, packet: Unreadable) {
        // 途中に割り込んだもの（`t` がある）なら、捨てたものの続きがまだ来る。
        let interrupted = packet.kind_given && !matches!(self.chain, Chain::None);
        self.chain = Chain::skip(packet.more || interrupted);
    }

    /// そろったパケットを、`t` の種類で受ける側か始める側の 1 つだけに渡す。
    /// `ended`: 最後のパケットのペイロードが空だった（データの終わりの印）。
    fn process(
        &mut self,
        lasting: &mut DragAndDrop,
        meta: &Meta,
        payload: Payload<'_>,
        ended: bool,
    ) -> Output {
        match meta.event_type() {
            Some(
                EventType::AcceptDrops
                | EventType::StopAcceptingDrops
                | EventType::DropMove
                | EventType::RequestData,
            ) => self
                .target
                .process(&mut lasting.drops, meta, payload.text()),
            Some(
                EventType::Offer
                | EventType::PresentData
                | EventType::DragImage
                | EventType::OfferEvent
                | EventType::OfferError
                | EventType::RemoteData,
            ) => self
                .source
                .process(&mut lasting.drags, meta, payload, ended),
            Some(EventType::Dropped | EventType::RequestError | EventType::Query) | None => {
                Output::default()
            }
        }
    }
}

/// 呼ぶ側の働きかけ（[`crate::Terminal`] の `drop_*`・`drag_*`）。[`Dnd::answer`] が、PTY へ送るパケットにする。
/// 各項目の意味は、同じ名前の `Terminal` のメソッドを見ること。
#[derive(Clone, Copy, Debug)]
pub(crate) enum Answer<'a> {
    /// ドラッグが窓の上を動いた（`t=m`）。
    DropMove {
        /// 位置。
        location: DndLocation,
        /// ドラッグされているものの MIME の種類。
        mimes: &'a [String],
        /// 許す操作。
        allowed: DndOperations,
    },
    /// ドラッグが窓から出た。
    DropLeave,
    /// ドロップされた（`t=M`）。
    DropDrop {
        /// 位置。
        location: DndLocation,
        /// 落とされたものの MIME の種類。
        mimes: &'a [String],
        /// 許す操作。
        allowed: DndOperations,
        /// ドラッグがこの窓から始まったか。
        from_this_window: bool,
    },
    /// ドロップのデータの頼みに、データで答える。
    DropData {
        /// 頼み。
        request: &'a DropRequest,
        /// データの形。
        form: DropForm,
        /// データ。
        data: &'a [u8],
    },
    /// ドロップのデータの頼みに、エラーで答える（`t=R`）。
    DropError {
        /// 頼み。
        request: &'a DropRequest,
        /// エラー。
        error: DndError,
        /// 説明。
        description: &'a str,
    },
    /// ドラッグの身振りを見つけた（`t=o`）。
    DragGesture(DndLocation),
    /// いまのドラッグ（[`DragOffer`]）の知らせ。
    Drag {
        /// どのドラッグの知らせか（[`DragOffer::drag`]）。いまのドラッグでなければ何もしない。
        drag: u32,
        /// 知らせること。
        report: DragReport<'a>,
    },
}

/// 始めたドラッグの、答えと進み具合の知らせ（[`Answer::Drag`]）。
#[derive(Clone, Copy, Debug)]
pub(crate) enum DragReport<'a> {
    /// OS のドラッグが始まった（`t=E ; OK`）。
    Started,
    /// ドラッグを始められなかった、または止める（`t=E`）。
    Error {
        /// エラー。
        error: DndError,
        /// 説明。
        description: &'a str,
    },
    /// ドラッグが受け入れられた（`t=e:x=1`）。MIME の種類の番号（0 始まり）。
    Accepted(u32),
    /// 相手が行いそうな操作が変わった（`t=e:x=2`）。
    Action(Option<DndOperation>),
    /// ドラッグが相手に落とされた（`t=e:x=3`）。
    Dropped,
    /// ドラッグが終わった（`t=e:x=4`）。真ならユーザーが取り消した。
    Finished(bool),
    /// MIME の種類の番号（0 始まり）のデータを頼む（`t=e:x=5`）。
    DataRequest(u32),
    /// `text/uri-list` の項目の番号（1 始まり）を頼む（`t=k`）。
    EntryRequest(u32),
}

/// 呼ぶ側の働きかけを処理して起きたこと（[`Dnd::answer`]）。
#[derive(Debug, Default)]
pub(crate) struct Answered<'a> {
    /// PTY へ送るパケット。送らないとき（受け付けていない・申し出ていないなど）は `None`。
    pub(crate) reply: Option<Outgoing<'a>>,

    /// 呼ぶ側へ知らせること（エラーの答えで、ドロップが終わった）。
    pub(crate) event: Option<DndEvent>,
}

impl<'a> From<Option<Outgoing<'a>>> for Answered<'a> {
    fn from(reply: Option<Outgoing<'a>>) -> Self {
        Answered { reply, event: None }
    }
}

impl Dnd {
    /// いまのドラッグの番号（[`DragOffer::drag`]）。ドラッグの途中でなければ `None`。
    pub(crate) fn current_drag(&self) -> Option<u32> {
        self.source.current()
    }

    /// 呼ぶ側の働きかけを、ドロップを受ける側かドラッグを始める側に渡し、起きたことを返す。
    pub(crate) fn answer<'a>(&mut self, lasting: &DragAndDrop, answer: Answer<'a>) -> Answered<'a> {
        let (target, source) = (&mut self.target, &mut self.source);
        let (drops, drags) = (&lasting.drops, &lasting.drags);
        let reply = match answer {
            Answer::DropMove {
                location,
                mimes,
                allowed,
            } => target.drop_move(drops, location, mimes, allowed),
            Answer::DropLeave => target.drop_leave(drops),
            Answer::DropDrop {
                location,
                mimes,
                allowed,
                from_this_window,
            } => target.drop_drop(drops, location, mimes, allowed, from_this_window),
            Answer::DropData {
                request,
                form,
                data,
            } => return target.drop_data_reply(drops, request, form, data),
            Answer::DropError {
                request,
                error,
                description,
            } => return target.drop_error_reply(drops, request, error, description),
            Answer::DragGesture(location) => source.drag_gesture(drags, location),
            // 終わったドラッグの知らせは、次のドラッグに当てない
            Answer::Drag { drag, .. } if source.current() != Some(drag) => None,
            Answer::Drag { report, .. } => match report {
                DragReport::Started => source.drag_started(drags),
                DragReport::Error { error, description } => {
                    source.drag_error(drags, error, description)
                }
                DragReport::Accepted(index) => source.drag_accepted(drags, index),
                DragReport::Action(operation) => source.drag_action(drags, operation),
                DragReport::Dropped => source.drag_dropped(drags),
                DragReport::Finished(canceled) => source.drag_finished(drags, canceled),
                DragReport::DataRequest(index) => source.drag_data_request(drags, index),
                DragReport::EntryRequest(index) => source.drag_entry_request(drags, index),
            },
        };
        reply.into()
    }
}

/// OSC 72 を 1 つ処理し、PTY からの入力で出た返事（問い合わせの返事・断り）とイベントを返す。`dnd` はやり取りの
/// 途中（入出力の係が持つ）、`lasting` は受け付け・申し出の続く状態（端末の状態が持つ）。
pub(crate) fn apply(dnd: &mut Dnd, lasting: &mut DragAndDrop, command: Command<'_>) -> Output {
    match command.packet() {
        Some(packet) => dnd.packet(lasting, packet),
        None => {
            if let Some(packet) = command.unreadable() {
                dnd.unreadable(packet);
            }
            Output::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::osc::Terminator;
    use terminal_specs::WriteSequence;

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
    fn mime_types_are_separated_by_spaces() {
        let mimes = |payload| parse_mimes(payload);
        assert_eq!(
            mimes(b"text/plain image/png"),
            Ok(vec!["text/plain".to_string(), "image/png".to_string()])
        );
        assert_eq!(
            mimes(b" a/b  c/d "),
            Ok(vec!["a/b".to_string(), "c/d".to_string()])
        );
        assert_eq!(mimes(b""), Ok(Vec::new()));
        assert_eq!(mimes(b"a/b\tc/d"), Ok(vec!["a/b\tc/d".to_string()]));
        let long = "a".repeat(MAX_MIME_LEN + 1);
        for bad in [&b"\xff"[..], long.as_bytes()] {
            assert_eq!(mimes(bad), Err(DndError::Einval), "{bad:?}");
        }
    }

    #[test]
    fn entry_forms_and_reserved_handles() {
        assert_eq!(DragEntryForm::from_code(None), DragEntryForm::File);
        assert_eq!(DragEntryForm::from_code(Some(1)), DragEntryForm::Symlink);
        assert_eq!(
            DragEntryForm::from_code(Some(9)),
            DragEntryForm::Directory(9)
        );
        assert_eq!(
            DragEntryForm::from_code(Some(-1)),
            DragEntryForm::Directory(-1)
        );
        assert!(DropForm::is_reserved_handle(0));
        assert!(DropForm::is_reserved_handle(1));
        assert!(!DropForm::is_reserved_handle(2));
        assert!(!DropForm::is_reserved_handle(0x7fff_ffff));
        assert!(DropForm::is_reserved_handle(0x8000_0000));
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

    /// 命令 1 つの結果は、返事とイベントを値で返す（出口には書かない）。返事はその場で書いて確かめる。
    #[test]
    fn apply_returns_the_reply_and_the_events() {
        let mut dnd = Dnd::default();
        let mut lasting = DragAndDrop::default();
        let run = |dnd: &mut Dnd, lasting: &mut DragAndDrop, data: &[u8]| {
            apply(dnd, lasting, from_osc(data, Terminator::St).expect("72"))
        };
        let written = |reply: &Outgoing<'_>| {
            let mut out = Vec::new();
            reply.write(&mut out);
            String::from_utf8(out).unwrap()
        };

        let out = run(&mut dnd, &mut lasting, b"72;t=a;text/plain");
        assert_eq!(out.reply, None);
        assert_eq!(
            out.events,
            vec![DndEvent::DropEnabled {
                mimes: vec!["text/plain".to_string()]
            }]
        );

        let out = run(&mut dnd, &mut lasting, b"72;t=q:i=5");
        assert_eq!(
            out.reply.as_ref().map(written).as_deref(),
            Some("\x1b]72;t=q:i=5\x1b\\")
        );
        assert!(out.events.is_empty());

        // ドロップの前のデータの頼みは、断りだけ。
        let out = run(&mut dnd, &mut lasting, b"72;t=r:x=1");
        assert_eq!(
            out.reply.as_ref().map(written).as_deref(),
            Some("\x1b]72;t=R:x=1;EPERM\x1b\\")
        );
        assert!(out.events.is_empty());

        // ドロップの途中に受け付けをやめると、取り消しと受け付けの終わりが、この順に出る。
        let loc = DndLocation::default();
        let mimes = ["text/plain".to_string()];
        assert!(dnd
            .target
            .drop_drop(&lasting.drops, loc, &mimes, DndOperations::default(), false)
            .is_some());
        let out = run(&mut dnd, &mut lasting, b"72;t=A");
        assert_eq!(out.reply, None);
        assert_eq!(
            out.events,
            vec![
                DndEvent::DropFinished { operation: None },
                DndEvent::DropDisabled
            ]
        );
        assert!(dnd.reset(&lasting).is_empty());
    }

    #[test]
    fn error_codes() {
        assert_eq!(DndError::Eunknown.code(), "EUNKNOWN");
        assert_eq!(DndError::Emfile.code(), "EMFILE");
        assert_eq!(DndError::from_code("EUNKNOWN"), Some(DndError::Eunknown));
        assert_eq!(DndError::from_code("EMFILE"), Some(DndError::Emfile));
        assert_eq!(DndError::from_code("emfile"), None);
    }
}
