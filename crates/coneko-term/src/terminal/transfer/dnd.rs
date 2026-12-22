//! kitty の drag and drop protocol（OSC 72）。
//!
//! 仕様: <https://sw.kovidgoyal.net/kitty/dnd-protocol/>
//!
//! ここでは、PTY から来るパケットを読んでイベント（[`crate::Event::Dnd`]）にするところと、
//! 呼ぶ側（GUI）がドロップやドラッグの状況を渡す API からパケットを組んで PTY へ出すところまでを
//! 行う。OS のドラッグとドロップにつなぐこと、ファイルを読む・書くことは呼ぶ側の仕事。
//!
//! # ドロップを受ける（Accepting drops）
//!
//! - プログラムが `t=a` で受け付けると言うと [`DndEvent::DropEnabled`]、`t=A` で
//!   [`DndEvent::DropDisabled`] になる。受け付けている間だけ、`drop_*` のメソッドは働く。
//! - GUI は OS のドラッグの動きを `Terminal::drop_move`・`Terminal::drop_leave`・
//!   `Terminal::drop_drop` で渡す（位置、MIME の種類、許す操作）。`t=m` / `t=M` の
//!   バイト列はここで仕様の形に組む。MIME の種類の一覧は、最初の移動と変わったときだけ付ける。
//! - プログラムの答え（`t=m:o=O`）は [`DndEvent::DropResponse`]、データの頼み（`t=r`）は
//!   [`DndEvent::DropRequest`]、終わり（`t=r:o=O`）は [`DndEvent::DropFinished`] になる。
//!   データの頼みのうち、ドロップの前・範囲外・`text/uri-list` を先に頼んでいない・頼みが多すぎる、
//!   はここですぐ `t=R` で断る。答えは `Terminal::drop_data_reply` と `Terminal::drop_error_reply`。
//!
//! # ドラッグを始める（Starting drags）
//!
//! - `t=o:x=1` が [`DndEvent::DragEnabled`]、`t=o:x=2` が [`DndEvent::DragDisabled`]。
//!   GUI がドラッグの身振りを見つけたら `Terminal::drag_gesture` で `t=o` をプログラムへ送る。
//! - プログラムの申し出（`t=o:o=flags`）、先に送るデータ（`t=p`）、画像、`t=P:x=-1` を溜め、
//!   そろったところで [`DndEvent::DragStart`] にする。GUI は OS のドラッグを始め、
//!   `Terminal::drag_started` か `Terminal::drag_error` で答える。
//! - 始まったあとの `t=e`（データ）・`t=E`（エラー・取り消し）・`t=k`（遠くの機械へのドラッグ）は
//!   それぞれイベントになる。OS 側の進み具合は `Terminal::drag_accepted` などで `t=e` にする。
//!
//! # そのほか
//!
//! - 対応の問い合わせ（`t=q`）には、その場で `t=q` を返す。
//! - `i` は、`t=a` と `t=o` で渡されたものを、そのあとの送信にそのまま入れる（多重化装置のため）。
//! - 分けて送られたペイロード（`m=1`）は、そろってから 1 つとして扱う。最初のパケットの
//!   鍵だけを使う。別の `t` のパケットが割り込んだら、途中のものを捨てる。
//! - 知らない `t`・不正な鍵・不正な数は捨てる。
//!
//! キー・値・区切り・決まった値の定義は `terminal-control-functions` の `kitty::dnd` のものを使う。パケット 1 つの
//! 読み方（キー・数・`t` の読み方）とバイト列の書き方は、バイト列と命令の型だけを扱う関数（`packet`・`send`）
//! にしてある。それ以外の、パケットをまたぐ状態・上限・どの誤りを返すかの判断・イベントは、ここと 2 つの側が持つ。
//!
//! 書き出すバイト列は、どのメソッドも引数の `out` に書く。PTY からの入力で出たもの（問い合わせの返事・断り）
//! と、呼ぶ側の公開のメソッドで出たものは、渡す `out` で分ける（前者は返事の予算を通す。`State` を参照）。
//!
//! # 作り
//!
//! - ここ（共通側）: 両側と読み書きで使う型（位置・操作・誤り・データの頼みと答えの形・ドラッグの項目など）、
//!   イベントの型、2 つの側をまとめる [`Dnd`]、分けて送られるパケットの組み立て、問い合わせの返事、`t` ごとの
//!   振り分け、イベントの列、リセット、呼ぶ側の API（`impl Terminal`）。
//! - `packet`: 受け取ったパケット 1 つの読み取り（[`packet::Command`]・[`packet::Meta`]・データの頼み）と、
//!   ペイロード（MIME の種類の並び・誤り・base64）の読み方。
//! - `send`: PTY へ出すパケットの書き出しと、上限を超えるデータの分け方。
//! - `target`: ドロップを受ける側の状態と遷移（[`target::DropTarget`]）。
//! - `source`: ドラッグを始める側の状態と遷移（[`source::DragSource`]）。
//!
//! 2 つの側は互いの状態を読まない。両側に関わる処理（分けて送られるデータが上限を超えたときのドラッグの
//! 失敗と、リセット）は、ここが呼ぶ順を決める。

mod packet;
mod send;
pub(in crate::terminal) mod source;
pub(in crate::terminal) mod target;

use terminal_control_functions::kitty::dnd::{
    DropOperation, ImageFormat, OfferedOperations, ENTRY_FILE, ENTRY_SYMLINK, ERROR_UNKNOWN,
    LEFT_WINDOW, OPACITY_SCALE,
};

use crate::terminal::outbox::Outbox;
use crate::terminal::state::Sink;
use crate::terminal::Event;
use crate::terminal::Terminal;
pub(in crate::terminal) use packet::{from_osc, Command};
use packet::{Meta, Packet};
pub use source::{DragImage, DragOffer};
/// `t` の値（[`Meta::event_type`]）と、`t=o` の `x` の値（[`Meta::offer_switch`]）。
pub use terminal_control_functions::kitty::dnd::{EventType, OfferSwitch};

use source::{DragSource, MAX_PRESENT_BYTES};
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
fn opacity(code: Option<i32>) -> Option<u32> {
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
enum RequestKeys {
    /// キーを付けない（ドロップの前の終わりの知らせなど）。
    None,
    /// 組めた頼みのキー。
    Request(DropRequest),
    /// 組めなかった頼みの、届いたキー（`x`・`y`・`Y` の順）。
    Rejected(RejectedRequest),
}

/// ドラッグの申し出の出来事（`t=e`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragNotice {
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
    /// `operation` が `None` なら取り消し。頼みが多すぎてターミナルが終わらせたときも、これが出る。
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

/// 分けて送られている途中のパケット。
#[derive(Debug)]
struct Chain {
    meta: Meta,
    payload: Vec<u8>,
}

/// OSC 72 の状態。
#[derive(Debug, Default)]
pub(in crate::terminal) struct Dnd {
    chain: Option<Chain>,
    /// 両側が出すイベントの列。順序はここだけで決まる。
    events: Vec<DndEvent>,
    target: DropTarget,
    source: DragSource,
}

// ---- 文字列（両側で使う）----

fn clean_text(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

fn valid_mime(m: &str) -> bool {
    !m.is_empty() && m.chars().count() <= MAX_MIME_LEN && !m.chars().any(|c| c.is_control())
}

/// 空白で区切った MIME の一覧。多すぎれば `Efbig`、UTF-8 でない・不正な種類があれば `Einval`。
fn parse_mimes(payload: &[u8]) -> Result<Vec<String>, DndError> {
    let mimes: Vec<String> = packet::mime_types(payload)
        .ok_or(DndError::Einval)?
        .map(str::to_string)
        .collect();
    if mimes.len() > MAX_MIMES {
        return Err(DndError::Efbig);
    }
    if !mimes.iter().all(|m| valid_mime(m)) {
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

impl Dnd {
    /// 溜まったイベントを渡す。
    pub(in crate::terminal) fn take_events(&mut self) -> Vec<DndEvent> {
        std::mem::take(&mut self.events)
    }

    /// 全部捨てる（リセット）。受け付けていた・申し出ていたなら、それを知らせる。
    /// イベントの順は、ドロップの途中なら `DropFinished`、受け付けていたら `DropDisabled`、
    /// 申し出ていたら `DragDisabled`。
    pub(in crate::terminal) fn reset(&mut self) {
        self.chain = None;
        self.target.reset(&mut self.events);
        self.source.reset(&mut self.events);
    }

    /// パケット 1 つを処理する。PTY への返事は `replies` に書く。
    pub(in crate::terminal) fn packet(&mut self, packet: Packet<'_>, replies: &mut Vec<u8>) {
        let Packet { meta, payload } = packet;
        if meta.event_type() == Some(EventType::Query) {
            // 問い合わせは、分けて送られている途中でもよい。
            send::write_query_reply(replies, meta.id);
            return;
        }
        if let Some(chain) = &mut self.chain {
            if !meta.kind_given || meta.kind == chain.meta.kind {
                if chain.payload.len() + payload.len() > chain_cap(&chain.meta) {
                    let carries_data = chain.meta.carries_data();
                    self.chain = None;
                    if carries_data {
                        // データを運ぶ種類（`t=p`・`t=e`・`t=k`）はすべてドラッグ側。
                        self.source.fail(replies, &mut self.events, DndError::Efbig);
                    }
                    return;
                }
                chain.payload.extend_from_slice(payload);
                if !meta.more {
                    let chain = self.chain.take().expect("chain");
                    // 最後のパケットが空なら、データの終わりの印。
                    self.process(&chain.meta, &chain.payload, payload.is_empty(), replies);
                }
                return;
            }
            // 分けて送っている途中に別のパケットが来た: 仕様の違反。途中のものを捨てる。
            self.chain = None;
        }
        if meta.more {
            if payload.len() > chain_cap(&meta) {
                if meta.carries_data() {
                    self.source.fail(replies, &mut self.events, DndError::Efbig);
                }
                return;
            }
            self.chain = Some(Chain {
                meta,
                payload: payload.to_vec(),
            });
            return;
        }
        self.process(&meta, payload, payload.is_empty(), replies);
    }

    /// そろったパケットを、`t` の種類で受ける側か始める側の 1 つだけに渡す。
    /// `ended`: 最後のパケットのペイロードが空だった（データの終わりの印）。
    fn process(&mut self, meta: &Meta, payload: &[u8], ended: bool, out: &mut Vec<u8>) {
        match meta.event_type() {
            Some(
                EventType::AcceptDrops
                | EventType::StopAcceptingDrops
                | EventType::DropMove
                | EventType::RequestData,
            ) => self.target.process(meta, payload, out, &mut self.events),
            Some(
                EventType::Offer
                | EventType::PresentData
                | EventType::DragImage
                | EventType::OfferEvent
                | EventType::OfferError
                | EventType::RemoteData,
            ) => self
                .source
                .process(meta, payload, ended, out, &mut self.events),
            Some(EventType::Dropped | EventType::RequestError | EventType::Query) | None => {}
        }
    }
}
/// OSC 72 の状態が溜めたイベントを、イベントの列へ移す。PTY へ出すバイト列は、`Dnd` のメソッドが
/// 引数の領域に直に書く（呼ぶ側の公開のメソッドなら出力、PTY からの入力なら返事。[`osc`]）。
pub(in crate::terminal) fn flush_events(dnd: &mut Dnd, outbox: &mut Outbox) {
    for ev in dnd.take_events() {
        outbox.push_event(Event::Dnd(Box::new(ev)));
    }
}

/// OSC 72。PTY からの入力で出た返事（問い合わせの返事・断り）は、ここで渡す領域に書かせ、返答の残り枠を通す。
/// 1 回の入力で出た返事（パケットの並び）は、まとめて 1 つの返事として扱う。
pub(in crate::terminal) fn osc(dnd: &mut Dnd, mut sink: Sink<'_>, command: Command<'_>) {
    let Some(packet) = command.packet() else {
        return;
    };
    let mut replies = Vec::new();
    dnd.packet(packet, &mut replies);
    flush_events(dnd, sink.outbox);
    if !replies.is_empty() {
        sink.reply_bytes(&replies);
    }
}

// ---- 呼ぶ側の API（OS のドラッグとドロップの状況を渡す）----

impl Terminal {
    /// プログラムがドロップを受け付けると言っているか（`t=a` のあと、`t=A` の前）。
    /// 偽の間、`drop_*` は何もしない。
    pub fn drop_accepting(&self) -> bool {
        self.state.dnd.target.accepting()
    }

    /// プログラムが受け付けると言った MIME の種類（`t=a` のペイロード。空でもよい）。
    pub fn drop_accepted_mimes(&self) -> &[String] {
        self.state.dnd.target.mimes()
    }

    /// プログラムが `t=a:x=1` で渡した機械の ID。GUI は、自分の機械の ID と比べて、別の機械なら
    /// [`DropForm::Mime`] の `remote` を真にする（知らない版の ID は別の機械として扱う）。
    pub fn drop_machine_id(&self) -> Option<&str> {
        self.state.dnd.target.machine_id()
    }

    /// ドラッグが窓の上を動いた。`mimes` はドラッグされているものの MIME の種類、`allowed` は
    /// 許す操作。MIME の一覧は、最初の移動と変わったときだけ PTY へ付ける。受け付けていないとき・
    /// 位置が負のときは何もせず、偽を返す。
    pub fn drop_move(
        &mut self,
        location: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
    ) -> bool {
        let ok = self.state.outbox.send_with(|out| {
            self.state
                .dnd
                .target
                .drop_move(out, location, mimes, allowed)
        });
        self.state.flush_dnd_events();
        ok
    }

    /// ドラッグが窓から出た（`x`・`y` が -1 の `t=m`）。ドラッグの途中で持っていたデータは捨てる。
    /// 窓の上に無かったときは何もせず、偽を返す。
    pub fn drop_leave(&mut self) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.target.drop_leave(out));
        self.state.flush_dnd_events();
        ok
    }

    /// ドロップされた（`t=M`）。`mimes` は落とされたものの MIME の種類で、空ではいけない。
    /// `from_this_window` は、ドラッグがこの窓から始まったか（真なら、遠くの機械向けの
    /// ファイルの読み取りを `EPERM` で断る。仕様）。
    pub fn drop_drop(
        &mut self,
        location: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
        from_this_window: bool,
    ) -> bool {
        let ok = self.state.outbox.send_with(|out| {
            self.state
                .dnd
                .target
                .drop_drop(out, location, mimes, allowed, from_this_window)
        });
        self.state.flush_dnd_events();
        ok
    }

    /// [`DndEvent::DropRequest`] に、データで答える。データは全部を一度に渡す
    /// （4096 バイトのパケットに分けて、終わりの空のパケットまで出す）。
    pub fn drop_data_reply(&mut self, request: &DropRequest, form: DropForm, data: &[u8]) {
        self.state.outbox.send_with(|out| {
            self.state
                .dnd
                .target
                .drop_data_reply(out, request, form, data)
        });
        self.state.flush_dnd_events();
    }

    /// [`DndEvent::DropRequest`] に、エラーで答える（`t=R`）。`description` は省いてよい。
    pub fn drop_error_reply(&mut self, request: &DropRequest, error: DndError, description: &str) {
        self.state.outbox.send_with(|out| {
            self.state
                .dnd
                .target
                .drop_error_reply(out, request, error, description)
        });
        self.state.flush_dnd_events();
    }

    /// プログラムがドラッグを始められると言っているか（`t=o:x=1` のあと、`t=o:x=2` の前）。
    pub fn drag_offers_enabled(&self) -> bool {
        self.state.dnd.source.enabled()
    }

    /// プログラムが `t=o:x=1` で渡した機械の ID。
    pub fn drag_machine_id(&self) -> Option<&str> {
        self.state.dnd.source.machine_id()
    }

    /// ドラッグの身振りを見つけた。プログラムへ `t=o`（位置つき）を送り、続く申し出を 1 回だけ
    /// 受ける。申し出ていないとき・ドラッグの途中のときは何もせず、偽を返す。
    pub fn drag_gesture(&mut self, location: DndLocation) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.source.drag_gesture(out, location));
        self.state.flush_dnd_events();
        ok
    }

    /// [`DndEvent::DragStart`] に答える: OS のドラッグが始まった（`t=E ; OK`）。
    pub fn drag_started(&mut self) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.source.drag_started(out));
        self.state.flush_dnd_events();
        ok
    }

    /// [`DndEvent::DragStart`] に失敗で答える、またはドラッグを止める（`t=E`）。すでにユーザーが
    /// 取り消していたら `Eperm`、画像が大きすぎれば `Efbig`。ドラッグの状態は捨てる。
    pub fn drag_error(&mut self, error: DndError, description: &str) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.source.drag_error(out, error, description));
        self.state.flush_dnd_events();
        ok
    }

    /// ドラッグが受け入れられた（`t=e:x=1`）。`index` は、相手が欲しがりそうな MIME の種類（0 始まり）。
    pub fn drag_accepted(&mut self, index: u32) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.source.drag_accepted(out, index));
        self.state.flush_dnd_events();
        ok
    }

    /// 相手が行いそうな操作が変わった（`t=e:x=2`）。`None` は受け付けない。
    pub fn drag_action(&mut self, operation: Option<DndOperation>) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.source.drag_action(out, operation));
        self.state.flush_dnd_events();
        ok
    }

    /// ドラッグが相手に落とされた（`t=e:x=3`）。このあと [`DndEvent::DragData`] の頼みが来る。
    pub fn drag_dropped(&mut self) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.source.drag_dropped(out));
        self.state.flush_dnd_events();
        ok
    }

    /// ドラッグが終わった（`t=e:x=4`）。`canceled` が真ならユーザーが取り消した。
    /// ドラッグの状態は捨てる。
    pub fn drag_finished(&mut self, canceled: bool) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.source.drag_finished(out, canceled));
        self.state.flush_dnd_events();
        ok
    }

    /// MIME の種類 `index`（0 始まり）のデータをプログラムに頼む（`t=e:x=5`）。答えは
    /// [`DndEvent::DragData`] か [`DndEvent::DragDataError`]。
    pub fn drag_data_request(&mut self, index: u32) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.source.drag_data_request(out, index));
        self.state.flush_dnd_events();
        ok
    }

    /// 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目をプログラムに
    /// 頼む（`t=k`）。答えは [`DndEvent::DragEntry`]。
    pub fn drag_entry_request(&mut self, index: u32) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.source.drag_entry_request(out, index));
        self.state.flush_dnd_events();
        ok
    }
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
