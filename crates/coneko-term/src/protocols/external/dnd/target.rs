//! ドロップを受ける側（Accepting drops）の状態と遷移。
//!
//! プログラムからのパケット（`t=a`・`t=A`・`t=m` の答え・`t=r` の頼みと終わり）と、GUI からの
//! 移動・離脱・ドロップ・データとエラーの答えを受け持つ。分けて送られるパケットの組み立てと、
//! `t` ごとの振り分けは共通側（[`super::Dnd`]）がする。
//!
//! プログラムからのパケットは、返事とイベントを [`Output`] で返す。GUI からの答えは、PTY へ出すパケット
//! （[`Outgoing`]）を返す（何もしないときは `None`）。イベントは出さない。どちらも、出口には書かない。

use std::collections::HashSet;

use super::packet::{self, Meta};
use super::send;
use super::{
    clean_text, parse_machine_id, parse_mimes, valid_mime, DndError, DndEvent, DndLocation,
    DndOperations, DropForm, DropRequest, EventType, Outgoing, Output, RejectedRequest,
    RequestKeys, MAX_DESCRIPTION, MAX_MIMES,
};

/// 答え待ちのデータの頼みの数の上限。超えたら `EMFILE` でドロップを終わらせる（仕様）。
const MAX_PENDING: usize = 64;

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

/// 窓の上にある 1 つのドラッグと、そのドロップの状態。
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

/// ドロップを受ける側の状態。
#[derive(Debug, Default)]
pub(crate) struct DropTarget {
    /// プログラムがドロップを受け付けているか（`t=a` のあと、`t=A` の前）。
    accepting: bool,
    /// 受け付けると言った MIME の種類。
    mimes: Vec<String>,
    /// `t=a:x=1` で渡された機械の ID。
    machine_id: Option<String>,
    /// `t=a` の `i`（多重化装置のため、返事に入れる）。
    id: u32,
    session: Session,
}

fn mimes_text(mimes: &[String]) -> String {
    packet::join_mime_types(
        mimes
            .iter()
            .filter(|m| valid_mime(m))
            .take(MAX_MIMES)
            .map(String::as_str),
    )
}

impl DropTarget {
    /// 全部捨てる（リセット）。ドロップの途中なら取り消しを、受け付けていたならそれを知らせるイベントを返す
    /// （この順）。
    pub(super) fn reset(&mut self) -> impl Iterator<Item = DndEvent> {
        let dropped = self.session.phase == Phase::Dropped;
        let accepting = self.accepting;
        *self = DropTarget::default();
        let finished = dropped.then_some(DndEvent::DropFinished { operation: None });
        finished
            .into_iter()
            .chain(accepting.then_some(DndEvent::DropDisabled))
    }

    // ---- プログラムから ----

    /// そろったパケット 1 つ（受ける側の `t`）を処理する。ほかの `t` は無視する。
    pub(super) fn process(&mut self, meta: &Meta, payload: &[u8]) -> Output {
        match meta.event_type() {
            Some(EventType::AcceptDrops) => self.accept(meta, payload),
            Some(EventType::StopAcceptingDrops) => self.stop_accepting(),
            Some(EventType::DropMove) => self.drop_response(meta, payload),
            Some(EventType::RequestData) => self.drop_request(meta),
            _ => Output::default(),
        }
    }

    fn accept(&mut self, meta: &Meta, payload: &[u8]) -> Output {
        if meta.id != 0 {
            self.id = meta.id;
        }
        if meta.is_machine_id() {
            // 機械の ID だけを渡すパケット。
            if let Some(id) = parse_machine_id(payload) {
                self.machine_id = Some(id);
            }
            return Output::default();
        }
        let Ok(mimes) = parse_mimes(payload) else {
            return Output::default();
        };
        self.accepting = true;
        self.mimes = mimes.clone();
        Output::event(DndEvent::DropEnabled { mimes })
    }

    fn stop_accepting(&mut self) -> Output {
        let mut out = Output::default();
        // ドロップの途中なら、取り消しとして終わらせる（GUI が OS のドロップを閉じられるように）。
        if std::mem::take(&mut self.session).phase == Phase::Dropped {
            out.events.push(DndEvent::DropFinished { operation: None });
        }
        self.machine_id = None;
        if std::mem::take(&mut self.accepting) {
            self.mimes.clear();
            out.events.push(DndEvent::DropDisabled);
        }
        out
    }

    fn drop_response(&mut self, meta: &Meta, payload: &[u8]) -> Output {
        if !self.accepting || self.session.phase != Phase::Over {
            return Output::default();
        }
        let Some(operation) = meta.drop_operation() else {
            return Output::default();
        };
        let mimes = if payload.is_empty() {
            None
        } else {
            match parse_mimes(payload) {
                Ok(m) => Some(m),
                Err(_) => return Output::default(),
            }
        };
        Output::event(DndEvent::DropResponse { operation, mimes })
    }

    /// 受ける側の `t=R`。
    fn drop_error(&self, keys: RequestKeys, e: DndError, description: &str) -> Outgoing<'static> {
        send::drop_error(keys, self.id, e, clean_text(description, MAX_DESCRIPTION))
    }

    /// `t=r:o=operation`: プログラムがドロップを読み終えた。
    fn drop_finish(&mut self, meta: &Meta) -> Output {
        if self.session.phase != Phase::Dropped {
            return Output::reply(self.drop_error(RequestKeys::None, DndError::Eperm, ""));
        }
        let operation = meta.drop_operation().unwrap_or(None);
        self.session = Session::default();
        Output::event(DndEvent::DropFinished { operation })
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
                .is_some_and(|m| packet::is_uri_list(m))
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

    fn drop_request(&mut self, meta: &Meta) -> Output {
        let req = match DropRequest::from_meta(meta) {
            // 終わり: `t=r:o=operation`。
            None => return self.drop_finish(meta),
            Some(Ok(r)) => r,
            Some(Err(rejected)) => return Output::reply(self.reject_request(rejected)),
        };
        let keys = RequestKeys::Request(req);
        if let Err(e) = self.check_request(&req) {
            return Output::reply(self.drop_error(keys, e, ""));
        }
        if matches!(req, DropRequest::DirClose { .. }) {
            return Output::event(DndEvent::DropRequest(req));
        }
        if self.session.pending >= MAX_PENDING {
            // 頼みが多すぎる: 断ってドロップを終わらせる（仕様）。
            let reply = self.drop_error(keys, DndError::Emfile, "");
            self.session = Session::default();
            return Output::reply(reply).with_event(DndEvent::DropFinished { operation: None });
        }
        self.session.pending += 1;
        Output::event(DndEvent::DropRequest(req))
    }

    /// 組めなかった頼みを、届いたキーを付けて断る。
    fn reject_request(&self, rejected: RejectedRequest) -> Outgoing<'static> {
        self.drop_error(RequestKeys::Rejected(rejected), DndError::Enoent, "")
    }

    // ---- GUI から ----

    pub(crate) fn accepting(&self) -> bool {
        self.accepting
    }

    pub(crate) fn mimes(&self) -> &[String] {
        &self.mimes
    }

    pub(crate) fn machine_id(&self) -> Option<&str> {
        self.machine_id.as_deref()
    }

    /// ドラッグが窓の上を動いた（`t=m`）。受け付けていないとき・位置が負のときは `None`。
    pub(crate) fn drop_move(
        &mut self,
        loc: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
    ) -> Option<Outgoing<'static>> {
        if !self.accepting || loc.x < 0 || loc.y < 0 {
            return None;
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
        Some(send::drop_position(false, loc, allowed, self.id, text))
    }

    /// ドラッグが窓から出た（`t=m` の離脱）。窓の上に無かったときは `None`。
    pub(crate) fn drop_leave(&mut self) -> Option<Outgoing<'static>> {
        if !self.accepting || self.session.phase != Phase::Over {
            return None;
        }
        self.session = Session::default();
        Some(send::drop_position(
            false,
            DndLocation::LEFT_WINDOW,
            DndOperations::default(),
            self.id,
            String::new(),
        ))
    }

    /// ドロップされた（`t=M`）。受け付けていないとき・位置が負のとき・有効な MIME が無いときは `None`。
    pub(crate) fn drop_drop(
        &mut self,
        loc: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
        from_self: bool,
    ) -> Option<Outgoing<'static>> {
        let valid: Vec<String> = mimes.iter().filter(|m| valid_mime(m)).cloned().collect();
        if !self.accepting || loc.x < 0 || loc.y < 0 || valid.is_empty() {
            return None;
        }
        let text = mimes_text(&valid);
        self.session = Session {
            phase: Phase::Dropped,
            announced: valid.clone(),
            dropped: valid,
            from_self,
            ..Session::default()
        };
        Some(send::drop_position(true, loc, allowed, self.id, text))
    }

    /// データの答え。ドロップの途中でなければ出さない（`None`）。
    pub(crate) fn drop_data_reply<'a>(
        &mut self,
        req: &DropRequest,
        form: DropForm,
        data: &'a [u8],
    ) -> Option<Outgoing<'a>> {
        if self.session.phase != Phase::Dropped || matches!(req, DropRequest::DirClose { .. }) {
            return None;
        }
        if let DropForm::Directory(h) = form {
            if DropForm::is_reserved_handle(h) {
                return self.drop_error_reply(req, DndError::Eio, "bad directory handle");
            }
            self.session.handles.insert(h);
        }
        self.session.pending = self.session.pending.saturating_sub(1);
        Some(send::drop_data(*req, form, self.id, data))
    }

    /// エラーの答え（`t=R`）。ディレクトリを閉じる知らせには答えない（`None`）。
    pub(crate) fn drop_error_reply(
        &mut self,
        req: &DropRequest,
        e: DndError,
        description: &str,
    ) -> Option<Outgoing<'static>> {
        if matches!(req, DropRequest::DirClose { .. }) {
            return None;
        }
        self.session.pending = self.session.pending.saturating_sub(1);
        Some(self.drop_error(RequestKeys::Request(*req), e, description))
    }
}
