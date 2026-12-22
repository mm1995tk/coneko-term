//! データの受け渡しの、端末の側: クリップボード（[`crate::protocols::clipboard`]）・drag and drop（[`crate::protocols::dnd`]）・
//! ファイル転送（[`crate::protocols::file_transfer`]）の機能と、端末の出口（PTY へのバイト列とイベント）をつなぐ。
//!
//! 機能は、自分の状態と命令（またはホストの答え）を受け取り、自分の出力（PTY へのバイト列と、ホストへ知らせる
//! 値）を返すだけにしてある。ここが、その出力を出口に書き、[`Event`] にする。状態は端末本体の `State` が持つ
//! （`clipboard`・`dnd`・`file_transfer`）。
//!
//! - PTY からの命令（OSC 52・5522・72・5113）: 機能に渡し、返った値を [`Event::ClipboardWrite`]・
//!   [`Event::ClipboardRead`]・[`Event::Dnd`]・[`Event::FileTransfer`] にする。ターミナル自身の返事（OSC 5522 の
//!   断り・OSC 52 の中身の無い返事・OSC 72 の問い合わせの返事と断り）は、返答の残り枠を通して出す
//!   （`clipboard_osc`・`dnd_osc`・`file_transfer_osc`）。
//! - 呼ぶ側の API（[`Terminal`] の `clipboard_*`・`drop_*`・`drag_*`・`file_transfer_*`）: 機能の状態に答えを
//!   渡し、返ったバイト列か、書き方を持つ値（OSC 72 の `Outgoing`・OSC 5113 の `Reply`）を、返答の残り枠を
//!   通さずに出口へ入れる。
//! - ホストが処理しない要求への既定の応答（[`UnhandledReply`]、[`Terminal::decline`]）。
//!
//! # ホストが処理しない要求への既定の応答
//!
//! クリップボード（OSC 52・OSC 5522）・drag and drop（OSC 72）・ファイル転送（OSC 5113）の要求の
//! うち、答えを待つものに、ホストが「処理しない」と決めたときの答えを返す。ホストが聞き手を持たない
//! ときなどに、明示して呼ぶ。イベントを取り出すだけでは何も返さない（ホストが自分で答える場合や、
//! あとで答える場合に、二重に返さないため）。
//!
//! 返す答えは、既存の答えの関数（`clipboard_*_reply`・`drop_error_reply`・`drag_error`・
//! `file_transfer_*`）を通すので、返事の形・宛先（OSC 52 か 5522 か）・quiet の扱いはそれらと同じ。
//! OS のクリップボードやドラッグ、ファイルには触れない。
//!
//! | 要求 | 既定の答え |
//! | --- | --- |
//! | OSC 5522 の書き込み | `status=EPERM` |
//! | OSC 52 の書き込み | 無し（OSC 52 の書き込みには返事が無い） |
//! | OSC 5522 の読み取り | `status=EPERM` |
//! | OSC 52 の読み取り | 中身の無い返事（`OSC 52 ; Pc ;`） |
//! | ドロップのデータの頼み | `t=R`（`EPERM`）。ディレクトリを閉じる知らせ（`dirClose`）には答えない |
//! | ドラッグを始める求め | `t=E`（`EPERM`）。ドラッグの状態は捨てる |
//! | ファイル転送の `send`・`receive` | `status=EPERM`（quiet に従う） |
//! | ファイル転送の `cancel` | `status=CANCELED`（quiet に従う） |
//!
//! ほかのイベント（通知、題名、`ac=file`・`ac=data` など）には既定の答えが無い。

use super::outbox::Outbox;
use super::state::Sink;
use super::{Event, Terminal};
use crate::protocols::clipboard::{
    self, Clipboard, ClipboardItem, ClipboardReadError, ClipboardWriteError,
};
use crate::protocols::dnd::{
    self, Dnd, DndError, DndEvent, DndLocation, DndOperation, DndOperations, DropForm, DropRequest,
    Outgoing,
};
use crate::protocols::file_transfer::{
    self, FileTransfer, FileTransferError, FileTransferEvent, FileTransferListing, Reply,
    ReplyStatus, Status, StatusReply,
};

// ---- PTY からの命令 ----

/// OSC 52・5522。そろった書き込みと読み取りの頼みはイベントにし、ターミナル自身の返事は返答の残り枠を通す。
/// 分けて送られた 5522 の書き込みをまとめて戻した長さは、機能が仕事量に足す。
pub(super) fn clipboard_osc(
    state: &mut Clipboard,
    mut sink: Sink<'_>,
    command: clipboard::Command<'_>,
) {
    match clipboard::apply(state, sink.work, command) {
        Some(clipboard::Output::Write(w)) => sink.push_event(Event::ClipboardWrite(w)),
        Some(clipboard::Output::Read {
            id,
            location,
            request,
        }) => sink.push_event(Event::ClipboardRead {
            id,
            location,
            request,
        }),
        Some(clipboard::Output::Reply(reply)) => sink.reply_with(|out| reply.write(out)),
        None => {}
    }
}

/// OSC 72。出たイベントをイベントの列へ入れ、PTY からの入力で出た返事（問い合わせの返事・断り）は、
/// 返答の残り枠を通す。
pub(super) fn dnd_osc(state: &mut Dnd, mut sink: Sink<'_>, command: dnd::Command<'_>) {
    let dnd::Output { reply, events } = dnd::apply(state, command);
    push_dnd_events(sink.outbox, events);
    if let Some(reply) = reply {
        sink.reply_with(|out| reply.write(out));
    }
}

/// OSC 72 の状態が返したイベントを、イベントの列へ入れる。PTY からの入力のあとと、リセットのあとに呼ぶ。
pub(super) fn push_dnd_events(outbox: &mut Outbox, events: Vec<DndEvent>) {
    for ev in events {
        outbox.push_event(Event::Dnd(Box::new(ev)));
    }
}

/// OSC 5113。クライアントの命令をイベントにする。PTY からの命令には返事を出さない（返事は
/// `Terminal::file_transfer_*` から出る）。
pub(super) fn file_transfer_osc(
    state: &mut FileTransfer,
    outbox: &mut Outbox,
    command: file_transfer::Command<'_>,
) {
    if let Some(ev) = state.apply(command) {
        outbox.push_event(Event::FileTransfer(Box::new(ev)));
    }
}

// ---- 呼ぶ側の API: クリップボードの頼みへの答え ----

impl Terminal {
    /// クリップボードへの書き込み（[`Event::ClipboardWrite`]）に答える。成功なら `Ok(())`
    /// （`status=DONE`）、書き込みを許さない・できないときはそのエラー。OSC 52 の書き込み（`id` が
    /// `osc52:` で始まるもの）には返事が無いので、何も送らない。
    pub fn clipboard_write_reply(&mut self, id: &str, result: Result<(), ClipboardWriteError>) {
        let reply = self.state.clipboard.reply_write(id, result);
        self.send_clipboard_reply(reply);
    }

    /// 種類の一覧の頼み（[`ClipboardReadRequest::Types`](crate::protocols::clipboard::ClipboardReadRequest::Types)）に答える。`mimes` が空なら、データの無い `OK` と `DONE` だけを返す。
    /// OSC 52 の読み取りには、中身の無い OSC 52 の返事（`OSC 52 ; Pc ;`）を送る。
    pub fn clipboard_read_reply_types(&mut self, id: &str, mimes: &[String]) {
        let reply = self.state.clipboard.reply_read_types(id, mimes);
        self.send_clipboard_reply(reply);
    }

    /// データの頼み（[`ClipboardReadRequest::Mimes`](crate::protocols::clipboard::ClipboardReadRequest::Mimes)）に答える。`items` は、頼まれた種類のうち
    /// 渡せるもの。空なら、データの無い `OK` と `DONE` だけを返す。場所が無いときは `clipboard_read_reply_error` の `Enosys`。
    /// OSC 52 の読み取りには、`text/plain` の項目だけを OSC 52 の形（`OSC 52 ; Pc ; base64`）で送る。
    /// その項目が無ければ中身の無い返事。
    pub fn clipboard_read_reply_data(&mut self, id: &str, items: &[ClipboardItem]) {
        let reply = self.state.clipboard.reply_read_data(id, items);
        self.send_clipboard_reply(reply);
    }

    /// 読み取りの頼み（[`Event::ClipboardRead`]）を断る・失敗を知らせる。許さないなら `Eperm`。
    /// OSC 52 の読み取りには、どのエラーでも中身の無い OSC 52 の返事（`OSC 52 ; Pc ;`）を送る。
    pub fn clipboard_read_reply_error(&mut self, id: &str, error: ClipboardReadError) {
        let reply = self.state.clipboard.reply_read_error(id, error);
        self.send_clipboard_reply(reply);
    }

    /// クリップボードの頼みへの答え（あれば）を出口に入れる（返答の残り枠は見ない）。
    fn send_clipboard_reply(&mut self, reply: Option<clipboard::Reply<'_>>) {
        if let Some(reply) = reply {
            self.state.outbox.send_with(|out| reply.write(out));
        }
    }
}

// ---- 呼ぶ側の API: OS のドラッグとドロップの状況を渡す ----

impl Terminal {
    /// 呼ぶ側の働きかけを drag and drop の状態に渡す。`act` が返したパケットは、返答の残り枠を通さずに
    /// 出口へ入れる。パケットを送ったかを返す（答えでイベントは出ない）。
    fn dnd_send<'a>(&mut self, act: impl FnOnce(&mut Dnd) -> Option<Outgoing<'a>>) -> bool {
        let state = &mut self.state;
        let Some(packet) = act(&mut state.dnd) else {
            return false;
        };
        state.outbox.send_with(|out| packet.write(out));
        true
    }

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
        self.dnd_send(|dnd| dnd.target.drop_move(location, mimes, allowed))
    }

    /// ドラッグが窓から出た（`x`・`y` が -1 の `t=m`）。ドラッグの途中で持っていたデータは捨てる。
    /// 窓の上に無かったときは何もせず、偽を返す。
    pub fn drop_leave(&mut self) -> bool {
        self.dnd_send(|dnd| dnd.target.drop_leave())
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
        self.dnd_send(|dnd| {
            dnd.target
                .drop_drop(location, mimes, allowed, from_this_window)
        })
    }

    /// [`DndEvent::DropRequest`] に、データで答える。データは全部を一度に渡す
    /// （4096 バイトのパケットに分けて、終わりの空のパケットまで出す）。
    pub fn drop_data_reply(&mut self, request: &DropRequest, form: DropForm, data: &[u8]) {
        self.dnd_send(|dnd| dnd.target.drop_data_reply(request, form, data));
    }

    /// [`DndEvent::DropRequest`] に、エラーで答える（`t=R`）。`description` は省いてよい。
    pub fn drop_error_reply(&mut self, request: &DropRequest, error: DndError, description: &str) {
        self.dnd_send(|dnd| dnd.target.drop_error_reply(request, error, description));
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
        self.dnd_send(|dnd| dnd.source.drag_gesture(location))
    }

    /// [`DndEvent::DragStart`] に答える: OS のドラッグが始まった（`t=E ; OK`）。
    pub fn drag_started(&mut self) -> bool {
        self.dnd_send(|dnd| dnd.source.drag_started())
    }

    /// [`DndEvent::DragStart`] に失敗で答える、またはドラッグを止める（`t=E`）。すでにユーザーが
    /// 取り消していたら `Eperm`、画像が大きすぎれば `Efbig`。ドラッグの状態は捨てる。
    pub fn drag_error(&mut self, error: DndError, description: &str) -> bool {
        self.dnd_send(|dnd| dnd.source.drag_error(error, description))
    }

    /// ドラッグが受け入れられた（`t=e:x=1`）。`index` は、相手が欲しがりそうな MIME の種類（0 始まり）。
    pub fn drag_accepted(&mut self, index: u32) -> bool {
        self.dnd_send(|dnd| dnd.source.drag_accepted(index))
    }

    /// 相手が行いそうな操作が変わった（`t=e:x=2`）。`None` は受け付けない。
    pub fn drag_action(&mut self, operation: Option<DndOperation>) -> bool {
        self.dnd_send(|dnd| dnd.source.drag_action(operation))
    }

    /// ドラッグが相手に落とされた（`t=e:x=3`）。このあと [`DndEvent::DragData`] の頼みが来る。
    pub fn drag_dropped(&mut self) -> bool {
        self.dnd_send(|dnd| dnd.source.drag_dropped())
    }

    /// ドラッグが終わった（`t=e:x=4`）。`canceled` が真ならユーザーが取り消した。
    /// ドラッグの状態は捨てる。
    pub fn drag_finished(&mut self, canceled: bool) -> bool {
        self.dnd_send(|dnd| dnd.source.drag_finished(canceled))
    }

    /// MIME の種類 `index`（0 始まり）のデータをプログラムに頼む（`t=e:x=5`）。答えは
    /// [`DndEvent::DragData`] か [`DndEvent::DragDataError`]。
    pub fn drag_data_request(&mut self, index: u32) -> bool {
        self.dnd_send(|dnd| dnd.source.drag_data_request(index))
    }

    /// 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目をプログラムに
    /// 頼む（`t=k`）。答えは [`DndEvent::DragEntry`]。
    pub fn drag_entry_request(&mut self, index: u32) -> bool {
        self.dnd_send(|dnd| dnd.source.drag_entry_request(index))
    }
}

// ---- 呼ぶ側の API: ファイル転送の命令への答え ----

impl Terminal {
    /// ファイル転送のセッションの始まり（[`FileTransferEvent::Send`]・[`FileTransferEvent::Receive`]）を
    /// 許す（`status=OK`）。`file_id` が `Some` なら、そのファイル（ディレクトリ）の受け付け。
    /// `size` は書き終えたバイト数（`end_data` のあと）、`name` は受け取りの一覧の終わりに付ける
    /// ホームディレクトリ。`q` に従って、省くことがある。
    pub fn file_transfer_ok(
        &mut self,
        id: &str,
        file_id: Option<&str>,
        size: Option<u64>,
        name: Option<&str>,
    ) {
        self.file_transfer_status(StatusReply {
            id,
            file_id,
            status: ReplyStatus::Success(Status::Ok),
            size,
            rsync: false,
            name,
        });
    }

    /// ファイルを受け付けた（`status=STARTED`）。`rsync` は、署名を送れる（`tt=rsync`）とき。
    pub fn file_transfer_started(&mut self, id: &str, file_id: &str, rsync: bool) {
        self.file_transfer_status(StatusReply {
            id,
            file_id: Some(file_id),
            status: ReplyStatus::Success(Status::Started),
            size: None,
            rsync,
            name: None,
        });
    }

    /// データのパケットを書いた（`status=PROGRESS`）。`written` は、ここまでに書いたバイト数。
    pub fn file_transfer_progress(&mut self, id: &str, file_id: &str, written: u64) {
        self.file_transfer_status(StatusReply {
            id,
            file_id: Some(file_id),
            status: ReplyStatus::Success(Status::Progress),
            size: Some(written),
            rsync: false,
            name: None,
        });
    }

    /// エラーで答える。`file_id` が `None` ならセッション全体のエラー（`finish` のときなど）。
    /// `message` は省いてよい。
    pub fn file_transfer_error(
        &mut self,
        id: &str,
        file_id: Option<&str>,
        error: FileTransferError,
        message: &str,
    ) {
        self.file_transfer_status(StatusReply {
            id,
            file_id,
            status: ReplyStatus::Error(error, message),
            size: None,
            rsync: false,
            name: None,
        });
    }

    /// セッションの始まりを断る（`status=EPERM:User refused the transfer`）。
    pub fn file_transfer_refuse(&mut self, id: &str) {
        self.file_transfer_error(
            id,
            None,
            FileTransferError::Eperm,
            "User refused the transfer",
        );
    }

    /// 取り消し（[`FileTransferEvent::Cancel`]）に答える（`status=CANCELED`）。
    pub fn file_transfer_canceled(&mut self, id: &str) {
        self.file_transfer_status(StatusReply {
            id,
            file_id: None,
            status: ReplyStatus::Success(Status::Canceled),
            size: None,
            rsync: false,
            name: None,
        });
    }

    /// 受け取りの一覧に項目を 1 つ足す（`ac=file`）。全部並べたら、`file_transfer_ok` に `name`
    /// （ホームディレクトリ）を付けて終える。
    pub fn file_transfer_listing(&mut self, id: &str, entry: &FileTransferListing) {
        self.file_transfer_reply(Reply::Listing { id, entry });
    }

    /// 受け取るファイルのデータを送る（`ac=data`、4096 バイトごとのパケット）。`last` が真なら、
    /// 最後のパケットを `end_data` にする（`bytes` が空でも `end_data` を 1 つ送る）。圧縮と rsync の
    /// 差分は、呼ぶ側が作ったバイト列をそのまま渡す。
    pub fn file_transfer_data(&mut self, id: &str, file_id: &str, bytes: &[u8], last: bool) {
        self.file_transfer_reply(Reply::Data {
            id,
            file_id,
            bytes,
            last,
        });
    }

    /// 状態の返事を出口へ入れる。
    fn file_transfer_status(&mut self, reply: StatusReply) {
        self.file_transfer_reply(Reply::Status(reply));
    }

    /// 答えを、返答の残り枠を通さずに出口へ入れる。quiet に従って省くかは、機能の状態が決める。
    fn file_transfer_reply(&mut self, reply: Reply) {
        let state = &mut self.state;
        if let Some(reply) = state.file_transfer.reply(reply) {
            state.outbox.send_with(|out| reply.write(out));
        }
    }
}

// ---- ホストが処理しない要求への既定の応答 ----

/// ホストが処理しない要求に返す、既定の応答。[`Event::unhandled_reply`] で作り、
/// [`Terminal::send_unhandled_reply`] で返す。イベントの中身（書き込むデータなど）を持たないので、
/// イベントを手放したあとでも答えられる。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnhandledReply {
    /// クリップボードへの書き込みを `EPERM` で断る。OSC 52 の書き込みには何も返さない。
    ClipboardWrite {
        /// 書き込みの `id`。
        id: String,
    },
    /// クリップボードの読み取りを `EPERM` で断る。OSC 52 の読み取りには中身の無い返事をする。
    ClipboardRead {
        /// 読み取りの `id`。
        id: String,
    },
    /// ドロップのデータの頼みを `EPERM` で断る。`dirClose` は含まない（答えが要らない）。
    Drop(DropRequest),
    /// ドラッグを始める求めを `EPERM` で断る。
    DragStart,
    /// ファイル転送のセッションの始まり（`send`・`receive`）を `EPERM` で断る。
    FileTransferRefuse {
        /// セッションの `id`。
        id: String,
    },
    /// ファイル転送の取り消し（`cancel`）に `CANCELED` で答える。
    FileTransferCanceled {
        /// セッションの `id`。
        id: String,
    },
}

impl Event {
    /// ホストがこのイベントを処理しないときの既定の応答。答えを待たないイベントは `None`。
    pub fn unhandled_reply(&self) -> Option<UnhandledReply> {
        Some(match self {
            Event::ClipboardWrite(w) => UnhandledReply::ClipboardWrite { id: w.id.clone() },
            Event::ClipboardRead { id, .. } => UnhandledReply::ClipboardRead { id: id.clone() },
            Event::Dnd(e) => match e.as_ref() {
                DndEvent::DropRequest(DropRequest::DirClose { .. }) => return None,
                DndEvent::DropRequest(r) => UnhandledReply::Drop(*r),
                DndEvent::DragStart(_) => UnhandledReply::DragStart,
                _ => return None,
            },
            Event::FileTransfer(e) => match e.as_ref() {
                FileTransferEvent::Send(s) | FileTransferEvent::Receive(s) => {
                    UnhandledReply::FileTransferRefuse { id: s.id.clone() }
                }
                FileTransferEvent::Cancel { id } => {
                    UnhandledReply::FileTransferCanceled { id: id.clone() }
                }
                _ => return None,
            },
            _ => return None,
        })
    }
}

impl Terminal {
    /// ホストが処理しないと決めたイベントに、既定の応答を返す（[`Event::unhandled_reply`]）。
    /// 答えを待たないイベントには何もしない。ホストが自分で答えたイベントには呼ばないこと
    /// （呼ぶと二重に答える）。
    pub fn decline(&mut self, event: &Event) {
        if let Some(reply) = event.unhandled_reply() {
            self.send_unhandled_reply(&reply);
        }
    }

    /// 既定の応答を返す。PTY へ送るバイト列は [`Terminal::take_output`] で取り出す。
    pub fn send_unhandled_reply(&mut self, reply: &UnhandledReply) {
        match reply {
            UnhandledReply::ClipboardWrite { id } => {
                self.clipboard_write_reply(id, Err(ClipboardWriteError::Eperm))
            }
            UnhandledReply::ClipboardRead { id } => {
                self.clipboard_read_reply_error(id, ClipboardReadError::Eperm)
            }
            UnhandledReply::Drop(r) => self.drop_error_reply(r, DndError::Eperm, ""),
            UnhandledReply::DragStart => {
                self.drag_error(DndError::Eperm, "");
            }
            UnhandledReply::FileTransferRefuse { id } => self.file_transfer_refuse(id),
            UnhandledReply::FileTransferCanceled { id } => self.file_transfer_canceled(id),
        }
    }
}

#[cfg(test)]
mod tests {
    //! 端末の側のつなぎのテスト。ここ（直下）は、自動の返事が返答の残り枠を使い、呼ぶ側の出力は使わないことの
    //! 検査。枠を使い切る道具は公開しないため、ここで確かめる。`file_transfer` は、端末への入力からイベントと
    //! `Terminal::file_transfer_*` の答えまでを通す検査。OSC 72・5113 のほかの読み方は
    //! `tests/terminal/dnd_file_transfer.rs` にある。

    use crate::protocols::dnd::{DndLocation, DndOperations};
    use crate::terminal::*;

    const LOC: DndLocation = DndLocation {
        x: 1,
        y: 1,
        pixel_x: 13,
        pixel_y: 25,
    };

    #[test]
    fn automatic_replies_use_the_reply_budget_but_caller_output_does_not() {
        let mut t = Terminal::new(5, 20);
        t.write(b"\x1b]72;t=a;text/plain\x1b\\");
        t.take_events();
        // PTY からの問い合わせへの返事は、予算が無ければ出ない
        t.write(b"\x1b]72;t=q:i=123456789");
        t.exhaust_reply_budget();
        t.write(b"\x1b\\");
        assert!(t.take_output().is_empty());
        // 呼ぶ側の公開のメソッドの出力は、予算に関係なく出る
        assert!(t.drop_move(LOC, &["text/plain".to_string()], DndOperations::default()));
        assert_eq!(
            t.take_output(),
            b"\x1b]72;t=m:x=1:y=1:X=13:Y=25:o=0;text/plain\x1b\\"
        );
        t.file_transfer_canceled("f");
        assert_eq!(
            t.take_output(),
            b"\x1b]5113;ac=status;id=f;st=Q0FOQ0VMRUQ=\x1b\\"
        );
    }

    mod file_transfer {
        //! OSC 5113 の命令がイベントになることと、`Terminal::file_transfer_*` の答えのバイト列。期待値はバイトの
        //! リテラルで書き、テストする側のコードから作らない。命令の読み方と quiet の数の上限は
        //! `crate::protocols::file_transfer` のテストにある。

        use crate::protocols::file_transfer::{
            FileCompression, FileTransferData, FileTransferError, FileTransferEvent,
            FileTransferFile, FileTransferListing, FileTransferStart, FileTransmission, FileType,
        };
        use crate::support::vt::base64;
        use crate::terminal::*;

        fn b64(s: &str) -> String {
            base64::encode(s.as_bytes())
        }

        fn run(input: &str) -> (Terminal, Vec<FileTransferEvent>) {
            let mut t = Terminal::new(5, 20);
            t.write(input.as_bytes());
            let evs = t
                .take_events()
                .into_iter()
                .filter_map(|e| match e {
                    Event::FileTransfer(f) => Some(*f),
                    _ => None,
                })
                .collect();
            (t, evs)
        }

        fn osc(body: &str) -> String {
            format!("\x1b]5113;{body}\x1b\\")
        }

        fn out(t: &mut Terminal) -> String {
            String::from_utf8(t.take_output()).unwrap()
        }

        #[test]
        fn spec_example_serialization() {
            let (_, evs) = run(&osc("ac=send;id=test;n=c29tZWZpbGU=;sz=3;d=AQID"));
            assert_eq!(
                evs,
                vec![FileTransferEvent::Send(FileTransferStart {
                    id: "test".into(),
                    bypass: None,
                    quiet: 0,
                    paths: Some(3),
                })]
            );
        }

        #[test]
        fn send_session_runs_to_the_end() {
            let input = [
                osc("ac=send;id=s1"),
                osc(&format!(
                    "ac=file;id=s1;fid=f1;n={};mod=1700000000000000000;prm=420;zip=zlib;tt=rsync",
                    b64("/tmp/a.txt")
                )),
                osc(&format!(
                    "ac=file;id=s1;fid=f2;n={};ft=directory",
                    b64("~/d")
                )),
                osc("ac=data;id=s1;fid=f1;d=AQID"),
                osc("ac=end_data;id=s1;fid=f1;d=BAU="),
                osc("ac=finish;id=s1"),
            ]
            .concat();
            let (mut t, evs) = run(&input);
            assert_eq!(evs.len(), 6);
            assert!(matches!(&evs[0], FileTransferEvent::Send(s) if s.id == "s1"));
            assert_eq!(
                evs[1],
                FileTransferEvent::File(FileTransferFile {
                    id: "s1".into(),
                    file_id: "f1".into(),
                    name: "/tmp/a.txt".into(),
                    file_type: FileType::Regular,
                    compression: FileCompression::Zlib,
                    transmission: FileTransmission::Rsync,
                    mtime: Some(1_700_000_000_000_000_000),
                    permissions: Some(420),
                    size: None,
                    parent: None,
                })
            );
            assert!(matches!(
                &evs[2],
                FileTransferEvent::File(f) if f.file_type == FileType::Directory && f.name == "~/d"
            ));
            assert_eq!(
                evs[3],
                FileTransferEvent::Data(FileTransferData {
                    id: "s1".into(),
                    file_id: "f1".into(),
                    data: vec![1, 2, 3],
                    end: false,
                })
            );
            assert!(matches!(&evs[4], FileTransferEvent::Data(d) if d.end && d.data == [4, 5]));
            assert_eq!(evs[5], FileTransferEvent::Finish { id: "s1".into() });

            // 答え
            t.file_transfer_ok("s1", None, None, None);
            t.file_transfer_started("s1", "f1", true);
            t.file_transfer_ok("s1", Some("f2"), None, None);
            t.file_transfer_progress("s1", "f1", 3);
            t.file_transfer_ok("s1", Some("f1"), Some(5), None);
            t.file_transfer_error("s1", Some("f1"), FileTransferError::Eio, "Failed to write");
            assert_eq!(
                out(&mut t),
                [
                    osc(&format!("ac=status;id=s1;st={}", b64("OK"))),
                    osc(&format!(
                        "ac=status;id=s1;fid=f1;st={};tt=rsync",
                        b64("STARTED")
                    )),
                    osc(&format!("ac=status;id=s1;fid=f2;st={}", b64("OK"))),
                    osc(&format!(
                        "ac=status;id=s1;fid=f1;st={};sz=3",
                        b64("PROGRESS")
                    )),
                    osc(&format!("ac=status;id=s1;fid=f1;st={};sz=5", b64("OK"))),
                    osc(&format!(
                        "ac=status;id=s1;fid=f1;st={}",
                        b64("EIO:Failed to write")
                    )),
                ]
                .concat()
            );
        }

        #[test]
        fn receive_session_runs_to_the_end() {
            let input = [
                osc("ac=receive;id=r1;sz=1"),
                osc(&format!("ac=file;id=r1;fid=f1;n={}", b64("/some/dir"))),
            ]
            .concat();
            let (mut t, evs) = run(&input);
            assert!(matches!(&evs[0], FileTransferEvent::Receive(s) if s.paths == Some(1)));
            assert!(matches!(&evs[1], FileTransferEvent::File(f) if f.name == "/some/dir"));

            t.file_transfer_ok("r1", None, None, None);
            t.file_transfer_listing(
                "r1",
                &FileTransferListing {
                    request_id: "f1".into(),
                    entry_id: "e1".into(),
                    name: "/some/dir".into(),
                    file_type: FileType::Directory,
                    mtime: Some(5),
                    permissions: Some(493),
                    size: None,
                    parent: None,
                    data: None,
                },
            );
            t.file_transfer_listing(
                "r1",
                &FileTransferListing {
                    request_id: "f1".into(),
                    entry_id: "e2".into(),
                    name: "/some/dir/l".into(),
                    file_type: FileType::Symlink,
                    parent: Some("e1".into()),
                    data: Some(b"e1".to_vec()),
                    ..Default::default()
                },
            );
            t.file_transfer_ok("r1", None, None, Some("/home/u"));
            t.file_transfer_error(
                "r1",
                Some("f9"),
                FileTransferError::Enoent,
                "Does not exist",
            );
            t.file_transfer_data("r1", "e2", b"hello", true);
            assert_eq!(
                out(&mut t),
                [
                    osc(&format!("ac=status;id=r1;st={}", b64("OK"))),
                    osc(&format!(
                        "ac=file;id=r1;fid=f1;st={};n={};ft=directory;mod=5;prm=493",
                        b64("e1"),
                        b64("/some/dir")
                    )),
                    osc(&format!(
                        "ac=file;id=r1;fid=f1;st={};n={};ft=symlink;pr=e1;d={}",
                        b64("e2"),
                        b64("/some/dir/l"),
                        b64("e1")
                    )),
                    osc(&format!(
                        "ac=status;id=r1;st={};n={}",
                        b64("OK"),
                        b64("/home/u")
                    )),
                    osc(&format!(
                        "ac=status;id=r1;fid=f9;st={}",
                        b64("ENOENT:Does not exist")
                    )),
                    osc(&format!("ac=end_data;id=r1;fid=e2;d={}", b64("hello"))),
                ]
                .concat()
            );
        }

        #[test]
        fn cancel_is_answered_with_canceled() {
            let (mut t, evs) = run(&osc("ac=cancel;id=c1"));
            assert_eq!(evs, vec![FileTransferEvent::Cancel { id: "c1".into() }]);
            t.file_transfer_canceled("c1");
            assert_eq!(
                out(&mut t),
                osc(&format!("ac=status;id=c1;st={}", b64("CANCELED")))
            );
        }

        #[test]
        fn refuse_is_eperm() {
            let (mut t, _) = run(&osc("ac=send;id=x"));
            t.file_transfer_refuse("x");
            assert_eq!(
                out(&mut t),
                osc(&format!(
                    "ac=status;id=x;st={}",
                    b64("EPERM:User refused the transfer")
                ))
            );
        }

        #[test]
        fn bypass_password_is_decoded() {
            let pw = b64("sha256:abc");
            let (_, evs) = run(&osc(&format!("ac=send;id=b;pw={pw};q=2")));
            assert!(matches!(
                &evs[0],
                FileTransferEvent::Send(s) if s.bypass.as_deref() == Some("sha256:abc") && s.quiet == 2
            ));
        }

        #[test]
        fn quiet_levels_drop_replies() {
            let (mut t, _) = run(&[osc("ac=send;id=q1;q=1"), osc("ac=send;id=q2;q=2")].concat());
            t.file_transfer_ok("q1", None, None, None);
            t.file_transfer_progress("q1", "f", 1);
            t.file_transfer_canceled("q1");
            t.file_transfer_error("q1", None, FileTransferError::Eio, "");
            t.file_transfer_error("q2", None, FileTransferError::Eio, "");
            t.file_transfer_ok("q2", None, None, None);
            // 他のセッションと、データは省かない。
            t.file_transfer_ok("q3", None, None, None);
            t.file_transfer_data("q1", "f", b"x", false);
            assert_eq!(
                out(&mut t),
                [
                    osc(&format!("ac=status;id=q1;st={}", b64("EIO"))),
                    osc(&format!("ac=status;id=q3;st={}", b64("OK"))),
                    osc(&format!("ac=data;id=q1;fid=f;d={}", b64("x"))),
                ]
                .concat()
            );
        }

        #[test]
        fn data_is_chunked_at_4096_bytes() {
            let mut t = Terminal::new(2, 10);
            t.file_transfer_data("d", "f", &vec![7u8; 4096 * 2 + 1], true);
            let s = out(&mut t);
            let packets: Vec<_> = s.split("\x1b\\").filter(|p| !p.is_empty()).collect();
            assert_eq!(packets.len(), 3);
            assert!(packets[0].contains("ac=data;"));
            assert!(packets[1].contains("ac=data;"));
            assert!(packets[2].contains("ac=end_data;"));
            let len = |p: &str| {
                base64::decode(p.rsplit_once("d=").unwrap().1.as_bytes())
                    .unwrap()
                    .len()
            };
            assert_eq!(
                (len(packets[0]), len(packets[1]), len(packets[2])),
                (4096, 4096, 1)
            );

            // 空のデータは、データの無い end_data 1 つ。
            t.file_transfer_data("d", "f", b"", true);
            assert_eq!(out(&mut t), osc("ac=end_data;id=d;fid=f"));
            // last でない空のデータは何も出さない。
            t.file_transfer_data("d", "f", b"", false);
            assert!(out(&mut t).is_empty());
        }

        #[test]
        fn unknown_and_malformed_packets_are_dropped() {
            let cases = [
                "ac=status;id=a;st=T0s=",
                "ac=bogus;id=a",
                "id=a",
                "ac=send",
                "ac=send;id=a b",
                "ac=send;id=a;q=3",
                "ac=send;id=a;pw=!!!",
                "ac=send;id=a;sz=x",
                "ac=file;id=a;n=Zg==",
                "ac=file;id=a;fid=f",
                "ac=file;id=a;fid=f;n=%%%",
                "ac=file;id=a;fid=f;n=Zg==;ft=device",
                "ac=file;id=a;fid=f;n=Zg==;zip=gzip",
                "ac=file;id=a;fid=f;n=Zg==;tt=magic",
                "ac=file;id=a;fid=f;n=Zg==;mod=1.5",
                "ac=file;id=a;fid=f;n=/w==",
                "ac=data;id=a;d=AQID",
                "ac=data;id=a;fid=f;d=A",
                "ac=finish",
            ];
            for c in cases {
                let (mut t, evs) = run(&osc(c));
                assert!(evs.is_empty(), "{c}");
                assert!(out(&mut t).is_empty(), "{c}");
            }
        }

        #[test]
        fn unknown_keys_are_ignored_and_unspecified_is_none() {
            let (_, evs) = run(&osc(&format!(
                "ac=file;id=a;fid=f;n={};zzz=1;mod=-1;prm=-1;sz=-1;zip=none;tt=simple;ft=link",
                b64("/x")
            )));
            assert_eq!(
                evs,
                vec![FileTransferEvent::File(FileTransferFile {
                    id: "a".into(),
                    file_id: "f".into(),
                    name: "/x".into(),
                    file_type: FileType::Link,
                    ..Default::default()
                })]
            );
        }

        #[test]
        fn works_with_bel_terminator_and_split_writes() {
            let mut t = Terminal::new(2, 10);
            t.write(b"\x1b]5113;ac=fin");
            assert!(t.take_events().is_empty());
            t.write(b"ish;id=z\x07");
            assert_eq!(t.take_events().len(), 1);
        }

        #[test]
        fn reset_forgets_quiet() {
            let (mut t, _) = run(&osc("ac=send;id=q;q=2"));
            t.reset();
            t.file_transfer_ok("q", None, None, None);
            assert!(!out(&mut t).is_empty());
        }
    }
}
