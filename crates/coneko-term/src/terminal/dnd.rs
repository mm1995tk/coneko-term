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
//! パケットの読み方（キー・数・`t` の読み方）とバイト列の書き方は、コーデック（`coneko_term_codec::command::transfer::dnd`）が
//! 受け持つ。ここは、パケットをまたぐ状態・上限・どの誤りを返すかの判断・イベントだけを持つ。
//!
//! 書き出すバイト列は、どのメソッドも引数の `out` に書く。PTY からの入力で出たもの（問い合わせの返事・断り）
//! と、呼ぶ側の公開のメソッドで出たものは、渡す `out` で分ける（前者は返事の予算を通す。`State` を参照）。

use std::collections::{HashMap, HashSet};

use super::outbox::Outbox;
use super::state::Sink;
use super::Event;

use coneko_term_codec::command::transfer::dnd::{
    self as codec, DragNotice, EventType, Meta, OfferSwitch, Packet, RejectedRequest, RequestKeys,
};
pub use coneko_term_codec::command::transfer::dnd::{
    DndError, DndLocation, DndOperation, DndOperations, DragEntryForm, DragEntryKey,
    DragImageFormat, DropForm, DropRequest,
};

/// 先に送るデータの合計の上限（バイト）。仕様は 64 MB 以上を受けることを求める。
pub(super) const MAX_PRESENT_BYTES: usize = 64 * 1024 * 1024;
/// ドラッグの画像の合計の上限（バイト）。
const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
/// 分けて送られるデータ 1 つの上限（base64 のまま、バイト）。
const MAX_DATA_CHAIN: usize = MAX_PRESENT_BYTES / 3 * 4 + 1024;
/// 分けて送られるテキスト（MIME の一覧など）1 つの上限（バイト）。
const MAX_TEXT_CHAIN: usize = 1024 * 1024;
/// MIME の種類の数の上限。
const MAX_MIMES: usize = 256;
/// MIME の種類 1 つの長さの上限（字）。
const MAX_MIME_LEN: usize = 255;
/// 画像の数の上限。
const MAX_IMAGES: usize = 16;
/// 答え待ちのデータの頼みの数の上限。超えたら `EMFILE` でドロップを終わらせる（仕様）。
pub(super) const MAX_PENDING: usize = 64;
/// 機械の ID の長さの上限。
const MAX_MACHINE_ID: usize = 256;
/// エラーの説明の長さの上限（字）。
const MAX_DESCRIPTION: usize = 256;

/// ドラッグの画像（サムネイル）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragImage {
    /// 形式。
    pub format: DragImageFormat,
    /// 幅（画素）。[`DragImageFormat::Text`] では、文字の大きさの割合の分子（`base_font_size * width / height`）。
    pub width: u32,
    /// 高さ（画素）。[`DragImageFormat::Text`] では、同じ割合の分母。
    pub height: u32,
    /// 背景の不透明度（0 から 1024、`o` 鍵）。[`DragImageFormat::Text`] のときだけ意味がある。
    pub opacity: u32,
    /// 画像のデータ（base64 を戻したあと）。
    pub data: Vec<u8>,
}

/// プログラムが申し出たドラッグ（`t=P:x=-1` でそろったもの）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragOffer {
    /// プログラムが許す操作。
    pub operations: DndOperations,
    /// 申し出た MIME の種類（順番が番号になる）。
    pub mimes: Vec<String>,
    /// 先に送られたデータ。`mimes` と同じ並びで、送られていないものは `None`。
    pub data: Vec<Option<Vec<u8>>>,
    /// 画像（先に送られた順）。
    pub images: Vec<DragImage>,
    /// 始めるときに使う画像の番号（0 始まり）。無ければ `None`。
    pub image: Option<u32>,
    /// `t=o:x=1` で渡された、プログラムの機械の ID。
    pub machine_id: Option<String>,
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

// ---- 受ける側の状態 ----

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    /// ドラッグが窓の上に無い。
    #[default]
    Idle,
    /// ドラッグが窓の上にある（`t=m` を送っている）。
    Over,
    /// ドロップされた（`t=M` を送った）。
    Dropped,
}

#[derive(Debug, Default)]
struct Session {
    phase: Phase,
    /// 最後に送った MIME の一覧。
    announced: Vec<String>,
    /// ドロップされた MIME の一覧。
    dropped: Vec<String>,
    /// ドラッグがこの窓から始まったか。
    from_self: bool,
    /// `text/uri-list` を頼まれたか。
    uri_list: bool,
    /// 答え待ちの頼みの数。
    pending: usize,
    /// 答えたディレクトリの handle。
    handles: HashSet<u32>,
}

// ---- 始める側の状態 ----

#[derive(Debug)]
struct Builder {
    operations: DndOperations,
    mimes: Vec<String>,
    data: Vec<Option<Vec<u8>>>,
    images: Vec<DragImage>,
    image: Option<u32>,
    data_total: usize,
    image_total: usize,
}

#[derive(Debug, Default)]
enum Drag {
    #[default]
    Idle,
    /// 申し出を受けて、データと画像を溜めている。
    Building(Builder),
    /// `DragStart` を出して、GUI の答えを待っている。
    Starting { mimes: usize, images: usize },
    /// ドラッグが始まっている。
    Active(ActiveDrag),
}

/// 始まっているドラッグ。プログラムから分けて届くデータを、そろうまで溜める。
#[derive(Debug, Default)]
struct ActiveDrag {
    mimes: usize,
    images: usize,
    /// 溜めている途中の `t=e` のデータ（MIME の番号ごと）。
    data: HashMap<u32, Vec<u8>>,
    /// 溜めている途中の `t=k` の項目（`x`・`y`・`Y` ごと）。
    entries: HashMap<(u32, u32, u32), (DragEntryForm, Vec<u8>)>,
    /// 溜めているバイト数の合計。
    buffered: usize,
}

/// OSC 72 の状態。
#[derive(Debug, Default)]
pub(super) struct Dnd {
    chain: Option<Chain>,
    events: Vec<DndEvent>,
    // 受ける側
    accepting: bool,
    accept_mimes: Vec<String>,
    machine_id: Option<String>,
    accept_id: u32,
    session: Session,
    // 始める側
    offers: bool,
    offer_machine_id: Option<String>,
    offer_id: u32,
    gesture: bool,
    drag: Drag,
}

// ---- 文字列 ----

fn clean_text(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

fn valid_mime(m: &str) -> bool {
    !m.is_empty() && m.chars().count() <= MAX_MIME_LEN && !m.chars().any(|c| c.is_control())
}

/// 空白で区切った MIME の一覧。多すぎれば `Efbig`、UTF-8 でない・不正な種類があれば `Einval`。
fn parse_mimes(payload: &[u8]) -> Result<Vec<String>, DndError> {
    let mimes: Vec<String> = codec::mime_types(payload)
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

/// `POSIX の記号名[:説明]`。
fn parse_error(payload: &[u8]) -> (String, String) {
    let (name, description) = codec::error_payload(payload);
    (name, clean_text(&description, MAX_DESCRIPTION))
}

fn parse_machine_id(payload: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(payload).ok()?;
    (!s.is_empty() && s.len() <= MAX_MACHINE_ID && s.bytes().all(|b| b.is_ascii_graphic()))
        .then(|| s.to_string())
}

fn mimes_text(mimes: &[String]) -> String {
    codec::join_mime_types(
        mimes
            .iter()
            .filter(|m| valid_mime(m))
            .take(MAX_MIMES)
            .map(String::as_str),
    )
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
    pub(super) fn take_events(&mut self) -> Vec<DndEvent> {
        std::mem::take(&mut self.events)
    }

    /// 全部捨てる（リセット）。受け付けていた・申し出ていたなら、それを知らせる。
    pub(super) fn reset(&mut self) {
        let accepting = self.accepting;
        let offers = self.offers;
        let dropped = self.session.phase == Phase::Dropped;
        let events = std::mem::take(&mut self.events);
        *self = Dnd::default();
        self.events = events;
        if dropped {
            self.events.push(DndEvent::DropFinished { operation: None });
        }
        if accepting {
            self.events.push(DndEvent::DropDisabled);
        }
        if offers {
            self.events.push(DndEvent::DragDisabled);
        }
    }

    // ---- PTY から ----

    /// パケット 1 つを処理する。PTY への返事は `replies` に書く。
    pub(super) fn packet(&mut self, packet: Packet<'_>, replies: &mut Vec<u8>) {
        let Packet { meta, payload } = packet;
        if meta.event_type() == Some(EventType::Query) {
            // 問い合わせは、分けて送られている途中でもよい。
            codec::write_query_reply(replies, meta.id);
            return;
        }
        if let Some(chain) = &mut self.chain {
            if !meta.kind_given || meta.kind == chain.meta.kind {
                if chain.payload.len() + payload.len() > chain_cap(&chain.meta) {
                    let carries_data = chain.meta.carries_data();
                    self.chain = None;
                    if carries_data {
                        self.fail_drag(replies, DndError::Efbig);
                    }
                    return;
                }
                chain.payload.extend_from_slice(payload);
                if !meta.more {
                    let chain = self.chain.take().expect("chain");
                    // 最後のパケットが空なら、データの終わりの印。
                    self.process(chain.meta, &chain.payload, payload.is_empty(), replies);
                }
                return;
            }
            // 分けて送っている途中に別のパケットが来た: 仕様の違反。途中のものを捨てる。
            self.chain = None;
        }
        if meta.more {
            if payload.len() > chain_cap(&meta) {
                if meta.carries_data() {
                    self.fail_drag(replies, DndError::Efbig);
                }
                return;
            }
            self.chain = Some(Chain {
                meta,
                payload: payload.to_vec(),
            });
            return;
        }
        self.process(meta, payload, payload.is_empty(), replies);
    }

    /// `ended`: 最後のパケットのペイロードが空だった（データの終わりの印）。
    fn process(&mut self, meta: Meta, payload: &[u8], ended: bool, out: &mut Vec<u8>) {
        match meta.event_type() {
            Some(EventType::AcceptDrops) => self.accept(&meta, payload),
            Some(EventType::StopAcceptingDrops) => self.stop_accepting(),
            Some(EventType::DropMove) => self.drop_response(&meta, payload),
            Some(EventType::RequestData) => self.drop_request(&meta, out),
            Some(EventType::Offer) => self.offer(&meta, payload, out),
            Some(EventType::PresentData) => self.present(&meta, payload, ended, out),
            Some(EventType::DragImage) => self.drag_command(&meta, out),
            Some(EventType::OfferEvent) => self.drag_data(&meta, payload, ended, out),
            Some(EventType::OfferError) => self.drag_error_from_client(&meta, payload, out),
            Some(EventType::RemoteData) => self.drag_entry(&meta, payload, ended, out),
            Some(EventType::Dropped | EventType::RequestError | EventType::Query) | None => {}
        }
    }

    // ---- 受ける側: プログラムから ----

    fn accept(&mut self, meta: &Meta, payload: &[u8]) {
        if meta.id != 0 {
            self.accept_id = meta.id;
        }
        if meta.is_machine_id() {
            // 機械の ID だけを渡すパケット。
            if let Some(id) = parse_machine_id(payload) {
                self.machine_id = Some(id);
            }
            return;
        }
        let Ok(mimes) = parse_mimes(payload) else {
            return;
        };
        self.accepting = true;
        self.accept_mimes = mimes.clone();
        self.events.push(DndEvent::DropEnabled { mimes });
    }

    fn stop_accepting(&mut self) {
        // ドロップの途中なら、取り消しとして終わらせる（GUI が OS のドロップを閉じられるように）。
        if std::mem::take(&mut self.session).phase == Phase::Dropped {
            self.events.push(DndEvent::DropFinished { operation: None });
        }
        self.machine_id = None;
        if std::mem::take(&mut self.accepting) {
            self.accept_mimes.clear();
            self.events.push(DndEvent::DropDisabled);
        }
    }

    fn drop_response(&mut self, meta: &Meta, payload: &[u8]) {
        if !self.accepting || self.session.phase != Phase::Over {
            return;
        }
        let Some(operation) = meta.drop_operation() else {
            return;
        };
        let mimes = if payload.is_empty() {
            None
        } else {
            match parse_mimes(payload) {
                Ok(m) => Some(m),
                Err(_) => return,
            }
        };
        self.events
            .push(DndEvent::DropResponse { operation, mimes });
    }

    /// 受ける側の `t=R`。
    fn drop_error(&self, out: &mut Vec<u8>, keys: RequestKeys, e: DndError, description: &str) {
        codec::write_drop_error(
            out,
            keys,
            self.accept_id,
            e,
            &clean_text(description, MAX_DESCRIPTION),
        );
    }

    /// `t=r:o=operation`: プログラムがドロップを読み終えた。
    fn drop_finish(&mut self, meta: &Meta, out: &mut Vec<u8>) {
        if self.session.phase != Phase::Dropped {
            self.drop_error(out, RequestKeys::None, DndError::Eperm, "");
            return;
        }
        let operation = meta.drop_operation().unwrap_or(None);
        self.session = Session::default();
        self.events.push(DndEvent::DropFinished { operation });
    }

    /// 頼みを検査する。通れば、必要な状態（`text/uri-list` を頼んだ、handle を閉じた）を更新する。
    fn check_request(&mut self, req: &DropRequest) -> Result<(), DndError> {
        // ドロップの前の頼みは断る。ドロップは終わらない。
        if !self.accepting || self.session.phase != Phase::Dropped {
            return Err(DndError::Eperm);
        }
        let s = &mut self.session;
        let is_list = |index: u32| {
            s.dropped
                .get(index as usize - 1)
                .is_some_and(|m| codec::is_uri_list(m))
        };
        match *req {
            DropRequest::Data { index } => {
                if index as usize > s.dropped.len() {
                    return Err(DndError::Enoent);
                }
                if is_list(index) {
                    s.uri_list = true;
                }
            }
            DropRequest::Entry { index, .. } => {
                if !s.uri_list || !is_list(index) {
                    return Err(DndError::Einval);
                }
                if s.from_self {
                    return Err(DndError::Eperm);
                }
            }
            DropRequest::DirEntry { handle, .. } => {
                if !s.handles.contains(&handle) {
                    return Err(DndError::Einval);
                }
                if s.from_self {
                    return Err(DndError::Eperm);
                }
            }
            DropRequest::DirClose { handle } => {
                if !s.handles.remove(&handle) {
                    return Err(DndError::Einval);
                }
            }
        }
        Ok(())
    }

    fn drop_request(&mut self, meta: &Meta, out: &mut Vec<u8>) {
        let req = match DropRequest::from_meta(meta) {
            // 終わり: `t=r:o=operation`。
            None => {
                self.drop_finish(meta, out);
                return;
            }
            Some(Ok(r)) => r,
            Some(Err(rejected)) => {
                self.reject_request(out, rejected);
                return;
            }
        };
        let keys = RequestKeys::Request(req);
        if let Err(e) = self.check_request(&req) {
            self.drop_error(out, keys, e, "");
            return;
        }
        if matches!(req, DropRequest::DirClose { .. }) {
            self.events.push(DndEvent::DropRequest(req));
            return;
        }
        if self.session.pending >= MAX_PENDING {
            // 頼みが多すぎる: 断ってドロップを終わらせる（仕様）。
            self.drop_error(out, keys, DndError::Emfile, "");
            self.session = Session::default();
            self.events.push(DndEvent::DropFinished { operation: None });
            return;
        }
        self.session.pending += 1;
        self.events.push(DndEvent::DropRequest(req));
    }

    /// 組めなかった頼みを、届いたキーを付けて断る。
    fn reject_request(&self, out: &mut Vec<u8>, rejected: RejectedRequest) {
        self.drop_error(out, RequestKeys::Rejected(rejected), DndError::Enoent, "");
    }

    // ---- 受ける側: GUI から ----

    pub(super) fn accepting(&self) -> bool {
        self.accepting
    }

    pub(super) fn accept_mimes(&self) -> &[String] {
        &self.accept_mimes
    }

    pub(super) fn machine_id(&self) -> Option<&str> {
        self.machine_id.as_deref()
    }

    pub(super) fn drop_move(
        &mut self,
        out: &mut Vec<u8>,
        loc: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
    ) -> bool {
        if !self.accepting || loc.x < 0 || loc.y < 0 {
            return false;
        }
        if self.session.phase == Phase::Dropped {
            // 前のドロップが終わらないまま、新しいドラッグが入ってきた。
            self.session = Session::default();
        }
        self.session.phase = Phase::Over;
        let valid: Vec<String> = mimes.iter().filter(|m| valid_mime(m)).cloned().collect();
        let text = if valid != self.session.announced {
            mimes_text(&valid)
        } else {
            String::new()
        };
        self.session.announced = valid;
        codec::write_drop_position(out, false, loc, allowed, self.accept_id, &text);
        true
    }

    pub(super) fn drop_leave(&mut self, out: &mut Vec<u8>) -> bool {
        if !self.accepting || self.session.phase != Phase::Over {
            return false;
        }
        self.session = Session::default();
        codec::write_drop_position(
            out,
            false,
            DndLocation::LEFT_WINDOW,
            DndOperations::default(),
            self.accept_id,
            "",
        );
        true
    }

    pub(super) fn drop_drop(
        &mut self,
        out: &mut Vec<u8>,
        loc: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
        from_self: bool,
    ) -> bool {
        let valid: Vec<String> = mimes.iter().filter(|m| valid_mime(m)).cloned().collect();
        if !self.accepting || loc.x < 0 || loc.y < 0 || valid.is_empty() {
            return false;
        }
        let text = mimes_text(&valid);
        self.session = Session {
            phase: Phase::Dropped,
            announced: valid.clone(),
            dropped: valid,
            from_self,
            ..Session::default()
        };
        codec::write_drop_position(out, true, loc, allowed, self.accept_id, &text);
        true
    }

    /// データの答え。ドロップの途中でなければ出さない。
    pub(super) fn drop_data_reply(
        &mut self,
        out: &mut Vec<u8>,
        req: &DropRequest,
        form: DropForm,
        data: &[u8],
    ) {
        if self.session.phase != Phase::Dropped || matches!(req, DropRequest::DirClose { .. }) {
            return;
        }
        if let DropForm::Directory(h) = form {
            if DropForm::is_reserved_handle(h) {
                self.drop_error_reply(out, req, DndError::Eio, "bad directory handle");
                return;
            }
            self.session.handles.insert(h);
        }
        self.session.pending = self.session.pending.saturating_sub(1);
        codec::write_drop_data(out, req, form, self.accept_id, data);
    }

    pub(super) fn drop_error_reply(
        &mut self,
        out: &mut Vec<u8>,
        req: &DropRequest,
        e: DndError,
        description: &str,
    ) {
        if matches!(req, DropRequest::DirClose { .. }) {
            return;
        }
        self.session.pending = self.session.pending.saturating_sub(1);
        self.drop_error(out, RequestKeys::Request(*req), e, description);
    }

    // ---- 始める側: プログラムから ----

    /// 始める側の `t=E`（説明なし）。
    fn drag_error_packet(&self, out: &mut Vec<u8>, y: Option<i32>, e: DndError) {
        codec::write_drag_error(out, y, self.offer_id, e, "");
    }

    /// エラーを返して、ドラッグを捨てる。
    fn fail_drag(&mut self, out: &mut Vec<u8>, e: DndError) {
        self.drag_error_packet(out, None, e);
        self.cancel_drag();
    }

    /// ドラッグを捨てる。始まっていたら、取り消しを知らせる。
    fn cancel_drag(&mut self) {
        if matches!(
            std::mem::take(&mut self.drag),
            Drag::Starting { .. } | Drag::Active { .. }
        ) {
            self.events.push(DndEvent::DragCanceled);
        }
    }

    fn offer(&mut self, meta: &Meta, payload: &[u8], out: &mut Vec<u8>) {
        if meta.id != 0 {
            self.offer_id = meta.id;
        }
        match meta.offer_switch() {
            Some(OfferSwitch::Enable) => {
                self.offers = true;
                self.gesture = false;
                self.drag = Drag::Idle;
                self.offer_machine_id = parse_machine_id(payload);
                self.events.push(DndEvent::DragEnabled {
                    machine_id: self.offer_machine_id.clone(),
                });
                return;
            }
            Some(OfferSwitch::Disable) => {
                self.gesture = false;
                self.drag = Drag::Idle;
                self.offer_machine_id = None;
                if std::mem::take(&mut self.offers) {
                    self.events.push(DndEvent::DragDisabled);
                }
                return;
            }
            None => {}
        }
        // 申し出。身振りの知らせ（`drag_gesture`）のあとの 1 回だけ受ける。
        if !self.offers || !std::mem::take(&mut self.gesture) || !matches!(self.drag, Drag::Idle) {
            self.drag_error_packet(out, None, DndError::Eperm);
            return;
        }
        let Some(operations) = meta.offered_operations() else {
            self.drag_error_packet(out, None, DndError::Einval);
            return;
        };
        let mimes = match parse_mimes(payload) {
            Ok(m) => m,
            Err(e) => {
                self.drag_error_packet(out, None, e);
                return;
            }
        };
        if mimes.is_empty() {
            self.drag_error_packet(out, None, DndError::Einval);
            return;
        }
        self.drag = Drag::Building(Builder {
            operations,
            data: vec![None; mimes.len()],
            mimes,
            images: Vec::new(),
            image: None,
            data_total: 0,
            image_total: 0,
        });
    }

    /// 画像が形式どおりか。生のデータは大きさが幅 × 高さ × 1 画素の大きさに合うこと。
    fn image_valid(img: &DragImage) -> bool {
        match img.format.bytes_per_pixel() {
            Some(n) => u64::from(img.width) * u64::from(img.height) * n == img.data.len() as u64,
            None => img.format != DragImageFormat::Text || std::str::from_utf8(&img.data).is_ok(),
        }
    }

    /// `t=p`: 先に送るデータと画像。データは何度かに分けて来てよく、空のパケットが終わりの印
    /// （kitty の dnd kitten は、データのあとに空のパケットを別に送る）。送られた順につなげる。
    fn present(&mut self, meta: &Meta, payload: &[u8], ended: bool, out: &mut Vec<u8>) {
        let Drag::Building(b) = &mut self.drag else {
            self.drag_error_packet(out, None, DndError::Eperm);
            return;
        };
        let Some(bytes) = codec::decode(payload) else {
            self.fail_drag(out, DndError::Einval);
            return;
        };
        let idx = meta.x.unwrap_or(0);
        if idx >= 0 {
            let Some(slot) = b.data.get_mut(idx as usize) else {
                self.fail_drag(out, DndError::Einval);
                return;
            };
            // 空のパケットだけでも、空のデータとして枠を作る。
            slot.get_or_insert_with(Vec::new).extend_from_slice(&bytes);
            b.data_total += bytes.len();
            if b.data_total > MAX_PRESENT_BYTES {
                self.fail_drag(out, DndError::Efbig);
            }
            return;
        }
        // 画像: -1 から順に。溜めている途中の画像の続きか、次の画像。
        let n = idx.unsigned_abs() as usize;
        b.image_total += bytes.len();
        if b.image_total > MAX_IMAGE_BYTES {
            self.fail_drag(out, DndError::Efbig);
            return;
        }
        if n != 0 && n == b.images.len() {
            let img = &mut b.images[n - 1];
            img.data.extend_from_slice(&bytes);
            if ended && !Self::image_valid(img) {
                self.fail_drag(out, DndError::Einval);
            }
            return;
        }
        if n != b.images.len() + 1 || b.images.last().is_some_and(|i| !Self::image_valid(i)) {
            self.fail_drag(out, DndError::Einval);
            return;
        }
        if b.images.len() >= MAX_IMAGES {
            self.fail_drag(out, DndError::Efbig);
            return;
        }
        let (Some(width), Some(height)) = (
            meta.pixel_x.and_then(|v| u32::try_from(v).ok()),
            meta.pixel_y.and_then(|v| u32::try_from(v).ok()),
        ) else {
            self.fail_drag(out, DndError::Einval);
            return;
        };
        let Some(format) = DragImageFormat::from_code(meta.y) else {
            self.fail_drag(out, DndError::Einval);
            return;
        };
        let Some(opacity) = codec::opacity(meta.operation) else {
            self.fail_drag(out, DndError::Einval);
            return;
        };
        let img = DragImage {
            format,
            width,
            height,
            opacity,
            data: bytes,
        };
        if ended && !Self::image_valid(&img) {
            self.fail_drag(out, DndError::Einval);
            return;
        }
        b.images.push(img);
    }

    fn drag_command(&mut self, meta: &Meta, out: &mut Vec<u8>) {
        let idx = meta.x.unwrap_or(0);
        match &mut self.drag {
            Drag::Building(b) if meta.starts_drag() => {
                if !b.images.iter().all(Self::image_valid) {
                    self.fail_drag(out, DndError::Einval);
                    return;
                }
                let image = b.image.or(if b.images.is_empty() { None } else { Some(0) });
                let offer = DragOffer {
                    operations: b.operations,
                    mimes: std::mem::take(&mut b.mimes),
                    data: std::mem::take(&mut b.data),
                    images: std::mem::take(&mut b.images),
                    image,
                    machine_id: self.offer_machine_id.clone(),
                };
                self.drag = Drag::Starting {
                    mimes: offer.mimes.len(),
                    images: offer.images.len(),
                };
                self.events.push(DndEvent::DragStart(Box::new(offer)));
            }
            Drag::Building(b) => {
                b.image = u32::try_from(idx)
                    .ok()
                    .filter(|&i| (i as usize) < b.images.len());
            }
            Drag::Active(a) if !meta.starts_drag() => {
                // 範囲外の番号は、画像を外す。
                let index = u32::try_from(idx).ok().filter(|&i| (i as usize) < a.images);
                self.events.push(DndEvent::DragImage { index });
            }
            Drag::Idle => self.drag_error_packet(out, None, DndError::Eperm),
            // 始まったあとの `t=P:x=-1`、答えを待つ間の画像の変更: 黙って捨てる。
            _ => {}
        }
    }

    /// `t=e:y=idx`: 頼んだデータ。何度かに分けて来てよく、空のパケットが終わりの印。
    /// そろってから 1 つの [`DndEvent::DragData`] にする。`y` が無ければ 0。
    fn drag_data(&mut self, meta: &Meta, payload: &[u8], ended: bool, out: &mut Vec<u8>) {
        let Drag::Active(a) = &mut self.drag else {
            // 始まる前の `t=e` は不正（仕様）。
            self.fail_drag(out, DndError::Einval);
            return;
        };
        let y = meta.y.unwrap_or(0);
        let Some(index) = u32::try_from(y).ok().filter(|&i| (i as usize) < a.mimes) else {
            self.drag_error_packet(out, Some(y), DndError::Einval);
            return;
        };
        let Some(bytes) = codec::decode(payload) else {
            a.data.remove(&index);
            self.events.push(DndEvent::DragDataError {
                index,
                error: DndError::Einval.code().to_string(),
                description: "invalid base64".to_string(),
            });
            return;
        };
        a.buffered += bytes.len();
        if a.buffered > MAX_PRESENT_BYTES {
            self.fail_drag(out, DndError::Efbig);
            return;
        }
        a.data.entry(index).or_default().extend_from_slice(&bytes);
        if ended {
            let data = a.data.remove(&index).unwrap_or_default();
            a.buffered -= data.len();
            self.events.push(DndEvent::DragData { index, data });
        }
    }

    fn drag_error_from_client(&mut self, meta: &Meta, payload: &[u8], out: &mut Vec<u8>) {
        let (error, description) = parse_error(payload);
        match (&mut self.drag, meta.y) {
            (Drag::Idle, _) => {}
            (Drag::Active(a), Some(y)) if y >= 0 => {
                if (y as usize) < a.mimes {
                    if let Some(d) = a.data.remove(&(y as u32)) {
                        a.buffered -= d.len();
                    }
                    self.events.push(DndEvent::DragDataError {
                        index: y as u32,
                        error,
                        description,
                    });
                } else {
                    self.drag_error_packet(out, Some(y), DndError::Einval);
                }
            }
            (Drag::Building(_), _) => self.drag = Drag::Idle,
            (Drag::Starting { .. } | Drag::Active(_), Some(_)) if meta.cancels_drag() => {
                self.drag = Drag::Idle;
                self.events.push(DndEvent::DragCanceled);
            }
            (Drag::Starting { .. } | Drag::Active(_), None) => {
                self.drag = Drag::Idle;
                self.events
                    .push(DndEvent::DragAborted { error, description });
            }
            (Drag::Starting { .. } | Drag::Active(_), Some(_)) => {
                self.fail_drag(out, DndError::Einval);
            }
        }
    }

    /// `t=k`: 遠くの機械へのドラッグの項目。`t=e` と同じく、空のパケットが終わりの印。
    fn drag_entry(&mut self, meta: &Meta, payload: &[u8], ended: bool, out: &mut Vec<u8>) {
        let Drag::Active(a) = &mut self.drag else {
            self.fail_drag(out, DndError::Einval);
            return;
        };
        let u = |n: Option<i32>| n.and_then(|n| u32::try_from(n).ok());
        let Some(index) = u(meta.x).filter(|&i| i >= 1) else {
            return;
        };
        let Some(form) = DragEntryForm::from_code(meta.pixel_x) else {
            return;
        };
        let key = DragEntryKey {
            index,
            sub_index: u(meta.y).unwrap_or(0),
            parent: u(meta.pixel_y).unwrap_or(0),
        };
        let Some(bytes) = codec::decode(payload) else {
            self.fail_drag(out, DndError::Einval);
            return;
        };
        a.buffered += bytes.len();
        if a.buffered > MAX_PRESENT_BYTES {
            self.fail_drag(out, DndError::Efbig);
            return;
        }
        let slot = a
            .entries
            .entry((key.index, key.sub_index, key.parent))
            .or_insert((form, Vec::new()));
        slot.1.extend_from_slice(&bytes);
        if ended {
            let (form, data) = a
                .entries
                .remove(&(key.index, key.sub_index, key.parent))
                .unwrap_or((form, Vec::new()));
            a.buffered -= data.len();
            self.events.push(DndEvent::DragEntry { key, form, data });
        }
    }

    // ---- 始める側: GUI から ----

    pub(super) fn offers_enabled(&self) -> bool {
        self.offers
    }

    pub(super) fn offer_machine_id(&self) -> Option<&str> {
        self.offer_machine_id.as_deref()
    }

    pub(super) fn drag_gesture(&mut self, out: &mut Vec<u8>, loc: DndLocation) -> bool {
        if !self.offers || !matches!(self.drag, Drag::Idle) || loc.x < 0 || loc.y < 0 {
            return false;
        }
        self.gesture = true;
        codec::write_drag_gesture(out, loc, self.offer_id);
        true
    }

    /// `DragStart` への答え（成功）。
    pub(super) fn drag_started(&mut self, out: &mut Vec<u8>) -> bool {
        let Drag::Starting { mimes, images } = self.drag else {
            return false;
        };
        self.drag = Drag::Active(ActiveDrag {
            mimes,
            images,
            ..ActiveDrag::default()
        });
        codec::write_drag_started(out, self.offer_id);
        true
    }

    /// `DragStart` への答え（失敗）、またはドラッグを止める。`t=E` を出して、ドラッグを捨てる。
    pub(super) fn drag_error(&mut self, out: &mut Vec<u8>, e: DndError, description: &str) -> bool {
        if matches!(self.drag, Drag::Idle) {
            return false;
        }
        self.drag = Drag::Idle;
        codec::write_drag_error(
            out,
            None,
            self.offer_id,
            e,
            &clean_text(description, MAX_DESCRIPTION),
        );
        true
    }

    fn drag_active(&self) -> bool {
        matches!(self.drag, Drag::Active(_))
    }

    pub(super) fn drag_accepted(&mut self, out: &mut Vec<u8>, index: u32) -> bool {
        self.drag_notice(out, DragNotice::Accepted(index))
    }

    pub(super) fn drag_action(&mut self, out: &mut Vec<u8>, op: Option<DndOperation>) -> bool {
        self.drag_notice(out, DragNotice::ActionChanged(op))
    }

    pub(super) fn drag_dropped(&mut self, out: &mut Vec<u8>) -> bool {
        self.drag_notice(out, DragNotice::Dropped)
    }

    pub(super) fn drag_finished(&mut self, out: &mut Vec<u8>, canceled: bool) -> bool {
        if !self.drag_notice(out, DragNotice::Finished { canceled }) {
            return false;
        }
        self.drag = Drag::Idle;
        true
    }

    pub(super) fn drag_data_request(&mut self, out: &mut Vec<u8>, index: u32) -> bool {
        let Drag::Active(a) = &self.drag else {
            return false;
        };
        let mimes = a.mimes;
        (index as usize) < mimes && self.drag_notice(out, DragNotice::DataRequest(index))
    }

    fn drag_notice(&mut self, out: &mut Vec<u8>, notice: DragNotice) -> bool {
        if !self.drag_active() {
            return false;
        }
        codec::write_drag_notice(out, notice, self.offer_id);
        true
    }

    /// 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目を頼む。
    pub(super) fn drag_entry_request(&mut self, out: &mut Vec<u8>, index: u32) -> bool {
        if !self.drag_active() || index == 0 {
            return false;
        }
        codec::write_remote_request(out, index, self.offer_id);
        true
    }
}

/// OSC 72 の状態が溜めたイベントを、イベントの列へ移す。PTY へ出すバイト列は、`Dnd` のメソッドが
/// 引数の領域に直に書く（呼ぶ側の公開のメソッドなら出力、PTY からの入力なら返事。[`osc`]）。
pub(super) fn flush_events(dnd: &mut Dnd, outbox: &mut Outbox) {
    for ev in dnd.take_events() {
        outbox.push_event(Event::Dnd(Box::new(ev)));
    }
}

/// OSC 72。PTY からの入力で出た返事（問い合わせの返事・断り）は、ここで渡す領域に書かせ、返答の残り枠を通す。
/// 1 回の入力で出た返事（パケットの並び）は、まとめて 1 つの返事として扱う。
pub(super) fn osc(dnd: &mut Dnd, mut sink: Sink<'_>, command: codec::Command<'_>) {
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
