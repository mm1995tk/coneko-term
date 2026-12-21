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
//!
//! # 作り
//!
//! - ここ（共通側）: イベントの型、2 つの側をまとめる [`Dnd`]、分けて送られるパケットの組み立て、
//!   問い合わせの返事、`t` ごとの振り分け、イベントの列、リセット、呼ぶ側の API（`impl Terminal`）。
//! - `target`: ドロップを受ける側の状態と遷移（[`target::DropTarget`]）。
//! - `source`: ドラッグを始める側の状態と遷移（[`source::DragSource`]）。
//!
//! 2 つの側は互いの状態を読まない。両側に関わる処理（分けて送られるデータが上限を超えたときのドラッグの
//! 失敗と、リセット）は、ここが呼ぶ順を決める。

pub(in crate::terminal) mod source;
#[cfg(test)]
mod source_tests;
pub(in crate::terminal) mod target;
#[cfg(test)]
mod target_tests;

use crate::terminal::outbox::Outbox;
use crate::terminal::state::Sink;
use crate::terminal::Event;

use crate::terminal::Terminal;
use coneko_term_codec::command::transfer::dnd::{self as codec, EventType, Meta, Packet};
pub use coneko_term_codec::command::transfer::dnd::{
    DndError, DndLocation, DndOperation, DndOperations, DragEntryForm, DragEntryKey,
    DragImageFormat, DropForm, DropRequest,
};
pub use source::{DragImage, DragOffer};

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
            codec::write_query_reply(replies, meta.id);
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
pub(in crate::terminal) fn osc(dnd: &mut Dnd, mut sink: Sink<'_>, command: codec::Command<'_>) {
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
