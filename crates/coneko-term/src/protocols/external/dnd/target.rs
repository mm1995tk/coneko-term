//! ドロップを受ける側（Accepting drops）の、やり取りの途中の状態と遷移。
//!
//! 受け付けているか・MIME の種類・機械の ID・`i` は、取り消すまで続く状態なので、端末の状態が持つ
//! （`crate::terminal::drag_and_drop::DropAcceptance`）。ここは、それを受け取って読み書きし、窓の上のドラッグと
//! ドロップの途中（[`DropTarget`]）と組み合わせる。
//!
//! プログラムからのパケット（`t=a`・`t=A`・`t=m` の答え・`t=r` の頼みと終わり）と、GUI からの
//! 移動・離脱・ドロップ・データとエラーの答えを受け持つ。分けて送られるパケットの組み立てと、
//! `t` ごとの振り分けは共通側（[`super::Dnd`]）がする。
//!
//! プログラムからのパケットは、返事とイベントを [`Output`] で返す。GUI からの働きかけは、PTY へ出すパケット
//! （[`Outgoing`]）を返す（何もしないときは `None`）。頼みへの答えは、ドロップが終わることがあるので、イベントも合わせて
//! [`Answered`] で返す。どちらも、出口には書かない。
//!
//! ドロップの途中に `t=R` を送ったら、ドロップはそこで終わる（仕様）。

use std::collections::HashSet;

use super::packet::{self, Meta};
use super::send;
use super::{
    clean_text, parse_machine_id, parse_mimes, valid_mime, Answered, DndError, DndEvent,
    DndLocation, DndOperations, DropForm, DropRequest, DropRequestKind, EventType, Outgoing,
    Output, RejectedRequest, RequestKeys, MAX_DESCRIPTION, MAX_MIMES,
};
use crate::terminal::drag_and_drop::DropAcceptance;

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

/// ドロップを受ける側の、やり取りの途中の状態: 窓の上にある 1 つのドラッグと、そのドロップ。受け付けているか・
/// MIME の種類・機械の ID・`i` は、続く状態として端末の状態が持つ（[`DropAcceptance`]）。
#[derive(Debug, Default)]
pub(crate) struct DropTarget {
    /// いまか、最後のドロップの番号（[`DropRequest::drop`]）。途中を捨てても、続きから数える。
    drop: u32,
    phase: Phase,
    /// いまの受け付けに最後に送った MIME の一覧。同じ一覧は送り直さない。
    announced: Vec<String>,
    /// ドロップされた MIME の一覧。プログラムに伝えた順で、呼ぶ側の一覧の中の番号（1 始まり）を付ける。
    dropped: Vec<(u32, String)>,
    /// ドラッグがこの窓から始まったか。
    from_self: bool,
    /// `text/uri-list` を頼まれたか。
    uri_list: bool,
    /// 答え待ちの頼みと、答えに付けるキー（プログラムの頼みのまま）。ここに無い頼みへの答えは、終わったドロップの
    /// ものなので出さない。
    pending: Vec<(DropRequest, DropRequestKind)>,
    /// 答えたディレクトリの handle。
    handles: HashSet<u32>,
}

/// 呼ぶ側の MIME の一覧のうち、プログラムに伝えるもの（番号は、呼ぶ側の一覧の中のもの。1 始まり）。
fn announced(mimes: &[String]) -> impl Iterator<Item = (u32, String)> + '_ {
    (1..)
        .zip(mimes)
        .filter(|(_, m)| valid_mime(m))
        .take(MAX_MIMES)
        .map(|(i, m)| (i, m.clone()))
}

/// 受ける側の `t=R`。
fn drop_error(id: u32, keys: RequestKeys, e: DndError, description: &str) -> Outgoing<'static> {
    send::drop_error(keys, id, e, clean_text(description, MAX_DESCRIPTION))
}

impl DropTarget {
    /// 窓の上のドラッグと、ドロップの途中を捨てる。
    fn clear(&mut self) {
        *self = DropTarget {
            drop: self.drop,
            ..DropTarget::default()
        };
    }

    /// 頼みを断る。ドロップの途中なら、ドロップを終わらせて、それを知らせる。
    fn refuse(&mut self, reply: Outgoing<'static>) -> Output {
        let output = Output::reply(reply);
        if self.phase != Phase::Dropped {
            return output;
        }
        self.clear();
        output.with_event(DndEvent::DropFinished { operation: None })
    }

    /// 途中を全部捨てる（リセット）。ドロップの途中なら取り消しを、受け付けていた（`acceptance`）ならそれを知らせる
    /// イベントを返す（この順）。受け付けの状態は読むだけ（RIS で初期に戻すのは端末の状態）。
    pub(super) fn reset(&mut self, acceptance: &DropAcceptance) -> impl Iterator<Item = DndEvent> {
        let dropped = self.phase == Phase::Dropped;
        let accepting = acceptance.accepting();
        self.clear();
        let finished = dropped.then_some(DndEvent::DropFinished { operation: None });
        finished
            .into_iter()
            .chain(accepting.then_some(DndEvent::DropDisabled))
    }

    // ---- プログラムから ----

    /// そろったパケット 1 つ（受ける側の `t`）を処理する。ほかの `t` は無視する。
    pub(super) fn process(
        &mut self,
        acceptance: &mut DropAcceptance,
        meta: &Meta,
        payload: &[u8],
    ) -> Output {
        match meta.event_type() {
            Some(EventType::AcceptDrops) => self.accept(acceptance, meta, payload),
            Some(EventType::StopAcceptingDrops) => self.stop_accepting(acceptance),
            Some(EventType::DropMove) => self.drop_response(acceptance, meta, payload),
            Some(EventType::RequestData) => self.drop_request(acceptance, meta),
            _ => Output::default(),
        }
    }

    /// `t=a`: 受け付けを始める（機械の ID だけを渡すパケットなら、それを覚えるだけ）。ドラッグが窓の上にあれば、
    /// 次の `t=m` で MIME の一覧を送り直す（前の受け付けに送った一覧を、受け付け直したプログラムは知らない）。
    fn accept(&mut self, acceptance: &mut DropAcceptance, meta: &Meta, payload: &[u8]) -> Output {
        if meta.is_machine_id() {
            // 機械の ID だけを渡すパケット。
            acceptance.note_id(meta.id);
            if let Some(id) = parse_machine_id(payload) {
                acceptance.set_machine_id(id);
            }
            return Output::default();
        }
        let Ok(mimes) = parse_mimes(payload) else {
            return Output::default();
        };
        self.announced.clear();
        acceptance.accept(mimes.clone(), meta.id);
        Output::event(DndEvent::DropEnabled { mimes })
    }

    fn stop_accepting(&mut self, acceptance: &mut DropAcceptance) -> Output {
        let mut out = Output::default();
        // ドロップの途中なら、取り消しとして終わらせる（GUI が OS のドロップを閉じられるように）。
        if self.phase == Phase::Dropped {
            out.events.push(DndEvent::DropFinished { operation: None });
        }
        self.clear();
        if acceptance.stop() {
            out.events.push(DndEvent::DropDisabled);
        }
        out
    }

    fn drop_response(&self, acceptance: &DropAcceptance, meta: &Meta, payload: &[u8]) -> Output {
        if !acceptance.accepting() || self.phase != Phase::Over {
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

    /// `t=r:o=operation`: プログラムがドロップを読み終えた。
    fn drop_finish(&mut self, acceptance: &DropAcceptance, meta: &Meta) -> Output {
        if self.phase != Phase::Dropped {
            return Output::reply(drop_error(
                meta.reply_id(acceptance.id()),
                RequestKeys::None,
                DndError::Eperm,
                "",
            ));
        }
        let operation = meta.drop_operation().unwrap_or(None);
        self.clear();
        Output::event(DndEvent::DropFinished { operation })
    }

    /// 頼みを検査する。通れば、必要な状態（`text/uri-list` を頼んだ、handle を閉じた）を更新する。
    fn check_request(&mut self, accepting: bool, kind: &DropRequestKind) -> Result<(), DndError> {
        // ドロップの前の頼みは断る。ドロップは終わらない。
        if !accepting || self.phase != Phase::Dropped {
            return Err(DndError::Eperm);
        }
        let dropped = &self.dropped;
        let is_list = |index: u32| {
            dropped
                .get(index as usize - 1)
                .is_some_and(|(_, m)| packet::is_uri_list(m))
        };
        match *kind {
            DropRequestKind::Data { index } => {
                if index as usize > dropped.len() {
                    return Err(DndError::Enoent);
                }
                if is_list(index) {
                    self.uri_list = true;
                }
            }
            DropRequestKind::Entry { index, .. } => {
                if !self.uri_list || !is_list(index) {
                    return Err(DndError::Einval);
                }
                if self.from_self {
                    return Err(DndError::Eperm);
                }
            }
            DropRequestKind::DirEntry { handle, .. } => {
                if !self.handles.contains(&handle) {
                    return Err(DndError::Einval);
                }
                if self.from_self {
                    return Err(DndError::Eperm);
                }
            }
            DropRequestKind::DirClose { handle } => {
                if !self.handles.remove(&handle) {
                    return Err(DndError::Einval);
                }
            }
        }
        Ok(())
    }

    /// 組めなかった頼みを断る誤り。ドロップの前なら `EPERM`、知らない handle なら `EINVAL`、ほかは番号が範囲の外なので
    /// `ENOENT`。
    fn reject(&self, accepting: bool, rejected: &RejectedRequest) -> DndError {
        let known = |handle| u32::try_from(handle).is_ok_and(|h| self.handles.contains(&h));
        if !accepting || self.phase != Phase::Dropped {
            DndError::Eperm
        } else if rejected.pixel_y.is_some_and(|handle| !known(handle)) {
            DndError::Einval
        } else {
            DndError::Enoent
        }
    }

    /// 検査を通った頼みの MIME の種類の番号を、呼ぶ側の一覧の中のものにする。
    fn for_host(&self, kind: DropRequestKind) -> DropRequestKind {
        let host_index = |index: u32| self.dropped[index as usize - 1].0;
        match kind {
            DropRequestKind::Data { index } => DropRequestKind::Data {
                index: host_index(index),
            },
            DropRequestKind::Entry { index, sub_index } => DropRequestKind::Entry {
                index: host_index(index),
                sub_index,
            },
            DropRequestKind::DirEntry { .. } | DropRequestKind::DirClose { .. } => kind,
        }
    }

    fn drop_request(&mut self, acceptance: &DropAcceptance, meta: &Meta) -> Output {
        let id = meta.reply_id(acceptance.id());
        let kind = match DropRequestKind::from_meta(meta) {
            // 終わり: `t=r:o=operation`。
            None => return self.drop_finish(acceptance, meta),
            Some(Ok(kind)) => kind,
            Some(Err(rejected)) => {
                let error = self.reject(acceptance.accepting(), &rejected);
                return self.refuse(drop_error(id, RequestKeys::Rejected(rejected), error, ""));
            }
        };
        let keys = RequestKeys::Request(kind);
        if let Err(e) = self.check_request(acceptance.accepting(), &kind) {
            return self.refuse(drop_error(id, keys, e, ""));
        }
        let req = DropRequest {
            drop: self.drop,
            kind: self.for_host(kind),
        };
        if matches!(kind, DropRequestKind::DirClose { .. }) {
            return Output::event(DndEvent::DropRequest(req));
        }
        if self.pending.len() >= MAX_PENDING {
            return self.refuse(drop_error(id, keys, DndError::Emfile, ""));
        }
        self.pending.push((req, kind));
        Output::event(DndEvent::DropRequest(req))
    }

    // ---- GUI から ----

    /// ドラッグが窓の上を動いた（`t=m`）。受け付けていないとき・位置が負のときは `None`。
    pub(crate) fn drop_move(
        &mut self,
        acceptance: &DropAcceptance,
        loc: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
    ) -> Option<Outgoing<'static>> {
        if !acceptance.accepting() || loc.x < 0 || loc.y < 0 {
            return None;
        }
        if self.phase == Phase::Dropped {
            // 前のドロップが終わらないまま、新しいドラッグが入ってきた。
            self.clear();
        }
        self.phase = Phase::Over;
        let valid: Vec<String> = announced(mimes).map(|(_, m)| m).collect();
        let text = if valid != self.announced {
            packet::join_mime_types(valid.iter().map(String::as_str))
        } else {
            String::new()
        };
        self.announced = valid;
        Some(send::drop_position(
            false,
            loc,
            allowed,
            acceptance.id(),
            text,
        ))
    }

    /// ドラッグが窓から出た（`t=m` の離脱）。窓の上に無かったときは `None`。
    pub(crate) fn drop_leave(&mut self, acceptance: &DropAcceptance) -> Option<Outgoing<'static>> {
        if !acceptance.accepting() || self.phase != Phase::Over {
            return None;
        }
        self.clear();
        Some(send::drop_position(
            false,
            DndLocation::LEFT_WINDOW,
            DndOperations::default(),
            acceptance.id(),
            String::new(),
        ))
    }

    /// ドロップされた（`t=M`）。受け付けていないとき・位置が負のとき・伝えられる MIME が無いときは `None`。
    pub(crate) fn drop_drop(
        &mut self,
        acceptance: &DropAcceptance,
        loc: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
        from_self: bool,
    ) -> Option<Outgoing<'static>> {
        let dropped: Vec<_> = announced(mimes).collect();
        if !acceptance.accepting() || loc.x < 0 || loc.y < 0 || dropped.is_empty() {
            return None;
        }
        let text = packet::join_mime_types(dropped.iter().map(|(_, m)| m.as_str()));
        *self = DropTarget {
            drop: self.drop.wrapping_add(1),
            phase: Phase::Dropped,
            announced: dropped.iter().map(|(_, m)| m.clone()).collect(),
            dropped,
            from_self,
            ..DropTarget::default()
        };
        Some(send::drop_position(
            true,
            loc,
            allowed,
            acceptance.id(),
            text,
        ))
    }

    /// 答え待ちの頼み `req` を 1 つ外し、答えに付けるキーを返す。待っていなければ `None`。
    fn take_pending(&mut self, req: &DropRequest) -> Option<DropRequestKind> {
        let i = self.pending.iter().position(|(p, _)| p == req)?;
        Some(self.pending.remove(i).1)
    }

    /// データの答え。いまのドロップで答えを待っている頼みでなければ、何もしない。
    pub(crate) fn drop_data_reply<'a>(
        &mut self,
        acceptance: &DropAcceptance,
        req: &DropRequest,
        form: DropForm,
        data: &'a [u8],
    ) -> Answered<'a> {
        if !self.pending.iter().any(|(p, _)| p == req) {
            return Answered::default();
        }
        if let DropForm::Directory(h) = form {
            if DropForm::is_reserved_handle(h) {
                return self.drop_error_reply(
                    acceptance,
                    req,
                    DndError::Eio,
                    "bad directory handle",
                );
            }
            self.handles.insert(h);
        }
        self.take_pending(req)
            .map(|keys| send::drop_data(keys, form, acceptance.id(), data))
            .into()
    }

    /// エラーの答え（`t=R`）。ドロップを終わらせる。いまのドロップで答えを待っている頼みでなければ、何もしない
    /// （ディレクトリを閉じる知らせも、答えを待たない）。
    pub(crate) fn drop_error_reply(
        &mut self,
        acceptance: &DropAcceptance,
        req: &DropRequest,
        e: DndError,
        description: &str,
    ) -> Answered<'static> {
        let Some(keys) = self.take_pending(req) else {
            return Answered::default();
        };
        self.clear();
        Answered {
            reply: Some(drop_error(
                acceptance.id(),
                RequestKeys::Request(keys),
                e,
                description,
            )),
            event: Some(DndEvent::DropFinished { operation: None }),
        }
    }
}
