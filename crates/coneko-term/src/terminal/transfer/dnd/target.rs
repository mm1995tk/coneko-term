//! ドロップを受ける側（Accepting drops）の状態と遷移。
//!
//! プログラムからのパケット（`t=a`・`t=A`・`t=m` の答え・`t=r` の頼みと終わり）と、GUI からの
//! 移動・離脱・ドロップ・データとエラーの答えを受け持つ。分けて送られるパケットの組み立てと、
//! `t` ごとの振り分けは共通側（[`super::Dnd`]）がする。
//!
//! どのメソッドも、PTY へ出すバイト列は引数の `out` に、イベントは引数の `events` に足す。
//! イベントの列は共通側の 1 本なので、順序は共通側が呼ぶ順で決まる。

use std::collections::HashSet;

use coneko_term_codec::command::transfer::dnd::{
    self as codec, EventType, Meta, RejectedRequest, RequestKeys,
};

use super::{
    clean_text, parse_machine_id, parse_mimes, valid_mime, DndError, DndEvent, DndLocation,
    DndOperations, DropForm, DropRequest, MAX_DESCRIPTION, MAX_MIMES,
};

/// 答え待ちのデータの頼みの数の上限。超えたら `EMFILE` でドロップを終わらせる（仕様）。
pub(in crate::terminal) const MAX_PENDING: usize = 64;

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
pub(in crate::terminal) struct DropTarget {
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
    codec::join_mime_types(
        mimes
            .iter()
            .filter(|m| valid_mime(m))
            .take(MAX_MIMES)
            .map(String::as_str),
    )
}

impl DropTarget {
    /// 全部捨てる（リセット）。ドロップの途中なら取り消しを、受け付けていたならそれを知らせる。
    pub(super) fn reset(&mut self, events: &mut Vec<DndEvent>) {
        let dropped = self.session.phase == Phase::Dropped;
        let accepting = self.accepting;
        *self = DropTarget::default();
        if dropped {
            events.push(DndEvent::DropFinished { operation: None });
        }
        if accepting {
            events.push(DndEvent::DropDisabled);
        }
    }

    // ---- プログラムから ----

    /// そろったパケット 1 つ（受ける側の `t`）を処理する。ほかの `t` は無視する。
    pub(super) fn process(
        &mut self,
        meta: &Meta,
        payload: &[u8],
        out: &mut Vec<u8>,
        events: &mut Vec<DndEvent>,
    ) {
        match meta.event_type() {
            Some(EventType::AcceptDrops) => self.accept(meta, payload, events),
            Some(EventType::StopAcceptingDrops) => self.stop_accepting(events),
            Some(EventType::DropMove) => self.drop_response(meta, payload, events),
            Some(EventType::RequestData) => self.drop_request(meta, out, events),
            _ => {}
        }
    }

    fn accept(&mut self, meta: &Meta, payload: &[u8], events: &mut Vec<DndEvent>) {
        if meta.id != 0 {
            self.id = meta.id;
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
        self.mimes = mimes.clone();
        events.push(DndEvent::DropEnabled { mimes });
    }

    fn stop_accepting(&mut self, events: &mut Vec<DndEvent>) {
        // ドロップの途中なら、取り消しとして終わらせる（GUI が OS のドロップを閉じられるように）。
        if std::mem::take(&mut self.session).phase == Phase::Dropped {
            events.push(DndEvent::DropFinished { operation: None });
        }
        self.machine_id = None;
        if std::mem::take(&mut self.accepting) {
            self.mimes.clear();
            events.push(DndEvent::DropDisabled);
        }
    }

    fn drop_response(&mut self, meta: &Meta, payload: &[u8], events: &mut Vec<DndEvent>) {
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
        events.push(DndEvent::DropResponse { operation, mimes });
    }

    /// 受ける側の `t=R`。
    fn drop_error(&self, out: &mut Vec<u8>, keys: RequestKeys, e: DndError, description: &str) {
        codec::write_drop_error(
            out,
            keys,
            self.id,
            e,
            &clean_text(description, MAX_DESCRIPTION),
        );
    }

    /// `t=r:o=operation`: プログラムがドロップを読み終えた。
    fn drop_finish(&mut self, meta: &Meta, out: &mut Vec<u8>, events: &mut Vec<DndEvent>) {
        if self.session.phase != Phase::Dropped {
            self.drop_error(out, RequestKeys::None, DndError::Eperm, "");
            return;
        }
        let operation = meta.drop_operation().unwrap_or(None);
        self.session = Session::default();
        events.push(DndEvent::DropFinished { operation });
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

    fn drop_request(&mut self, meta: &Meta, out: &mut Vec<u8>, events: &mut Vec<DndEvent>) {
        let req = match DropRequest::from_meta(meta) {
            // 終わり: `t=r:o=operation`。
            None => {
                self.drop_finish(meta, out, events);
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
            events.push(DndEvent::DropRequest(req));
            return;
        }
        if self.session.pending >= MAX_PENDING {
            // 頼みが多すぎる: 断ってドロップを終わらせる（仕様）。
            self.drop_error(out, keys, DndError::Emfile, "");
            self.session = Session::default();
            events.push(DndEvent::DropFinished { operation: None });
            return;
        }
        self.session.pending += 1;
        events.push(DndEvent::DropRequest(req));
    }

    /// 組めなかった頼みを、届いたキーを付けて断る。
    fn reject_request(&self, out: &mut Vec<u8>, rejected: RejectedRequest) {
        self.drop_error(out, RequestKeys::Rejected(rejected), DndError::Enoent, "");
    }

    // ---- GUI から ----

    pub(super) fn accepting(&self) -> bool {
        self.accepting
    }

    pub(super) fn mimes(&self) -> &[String] {
        &self.mimes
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
        codec::write_drop_position(out, false, loc, allowed, self.id, &text);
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
            self.id,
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
        codec::write_drop_position(out, true, loc, allowed, self.id, &text);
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
        codec::write_drop_data(out, req, form, self.id, data);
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
}
