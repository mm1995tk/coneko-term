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

#[cfg(test)]
mod tests {
    //! ドロップを受ける側（[`DropTarget`]）の単体テスト。
    //!
    //! `Terminal` を通さず、型を直に動かして、出したバイト列・イベント・状態を見る。パケットは仕様の形の
    //! 文字列からコーデックで読み、分けて送られないもの（`m=1` を含まないもの）だけを渡す。分けて送られる
    //! パケットの組み立てを通す検査は、共通側を通す結合テスト（`tests/dnd.rs`）に置く。

    use coneko_term_codec::command::transfer::dnd as codec;

    use super::super::target::{DropTarget, MAX_PENDING};
    use super::super::*;
    use crate::terminal::transfer::clipboard;

    /// 受ける側の型と、それが出したバイト列とイベント。
    #[derive(Default)]
    struct H {
        t: DropTarget,
        out: Vec<u8>,
        events: Vec<DndEvent>,
    }

    impl H {
        /// プログラムからのパケット 1 つ（分けて送られないもの）を渡す。
        fn send(&mut self, meta: &str, payload: &str) {
            let data = format!("72;{meta};{payload}");
            let packet = codec::from_osc(data.as_bytes(), false)
                .and_then(|c| c.packet())
                .expect("読めるパケット");
            assert!(
                !packet.meta.more,
                "分けて送られるパケットは結合テストで扱う"
            );
            self.t.process(
                &packet.meta,
                packet.payload,
                &mut self.out,
                &mut self.events,
            );
        }

        fn out(&mut self) -> String {
            String::from_utf8(std::mem::take(&mut self.out)).unwrap()
        }

        fn dnd(&mut self) -> Vec<DndEvent> {
            std::mem::take(&mut self.events)
        }

        fn accepting(&self) -> bool {
            self.t.accepting()
        }

        fn mimes(&self) -> &[String] {
            self.t.mimes()
        }

        fn machine_id(&self) -> Option<&str> {
            self.t.machine_id()
        }

        fn drop_move(
            &mut self,
            loc: DndLocation,
            mimes: &[String],
            allowed: DndOperations,
        ) -> bool {
            self.t.drop_move(&mut self.out, loc, mimes, allowed)
        }

        fn drop_leave(&mut self) -> bool {
            self.t.drop_leave(&mut self.out)
        }

        fn drop_drop(
            &mut self,
            loc: DndLocation,
            mimes: &[String],
            allowed: DndOperations,
            from_self: bool,
        ) -> bool {
            self.t
                .drop_drop(&mut self.out, loc, mimes, allowed, from_self)
        }

        fn drop_data_reply(&mut self, req: &DropRequest, form: DropForm, data: &[u8]) {
            self.t.drop_data_reply(&mut self.out, req, form, data);
        }

        fn drop_error_reply(&mut self, req: &DropRequest, e: DndError, description: &str) {
            self.t.drop_error_reply(&mut self.out, req, e, description);
        }

        fn reset(&mut self) {
            self.t.reset(&mut self.events);
        }
    }

    fn b64(s: &[u8]) -> String {
        clipboard::encode_base64(s)
    }

    fn loc(x: i32, y: i32) -> DndLocation {
        DndLocation {
            x,
            y,
            pixel_x: x * 10 + 3,
            pixel_y: y * 20 + 5,
        }
    }

    const BOTH: DndOperations = DndOperations {
        copy: true,
        r#move: true,
    };

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn accept_and_stop() {
        let mut t = H::default();
        assert!(!t.accepting());
        t.send("t=a", "text/plain application/x-private");
        assert!(t.accepting());
        assert_eq!(t.mimes(), ["text/plain", "application/x-private"]);
        t.send("t=A", "");
        assert!(!t.accepting());
        assert_eq!(
            t.dnd(),
            vec![
                DndEvent::DropEnabled {
                    mimes: s(&["text/plain", "application/x-private"])
                },
                DndEvent::DropDisabled
            ]
        );
        // 受け付けていない間は何も出ない。
        assert!(!t.drop_move(loc(1, 2), &s(&["text/plain"]), BOTH));
        assert_eq!(t.out(), "");
    }

    #[test]
    fn move_events_send_the_mime_list_only_when_it_changes() {
        let mut t = H::default();
        t.send("t=a", "");
        assert!(t.drop_move(loc(3, 4), &s(&["text/plain", "text/uri-list"]), BOTH));
        assert_eq!(
            t.out(),
            "\x1b]72;t=m:x=3:y=4:X=33:Y=85:o=3;text/plain text/uri-list\x1b\\"
        );
        t.drop_move(loc(4, 4), &s(&["text/plain", "text/uri-list"]), BOTH);
        assert_eq!(t.out(), "\x1b]72;t=m:x=4:y=4:X=43:Y=85:o=3\x1b\\");
        t.drop_move(
            loc(4, 4),
            &s(&["text/plain"]),
            DndOperations::from_bits(1).unwrap(),
        );
        assert_eq!(
            t.out(),
            "\x1b]72;t=m:x=4:y=4:X=43:Y=85:o=1;text/plain\x1b\\"
        );
    }

    #[test]
    fn leaving_sends_minus_one_and_the_list_is_sent_again_next_time() {
        let mut t = H::default();
        t.send("t=a", "");
        assert!(!t.drop_leave());
        t.drop_move(loc(0, 0), &s(&["text/plain"]), BOTH);
        t.out();
        assert!(t.drop_leave());
        assert_eq!(t.out(), "\x1b]72;t=m:x=-1:y=-1:X=0:Y=0:o=0\x1b\\");
        t.drop_move(loc(0, 0), &s(&["text/plain"]), BOTH);
        assert!(t.out().ends_with(";text/plain\x1b\\"));
        // 負の位置の移動は出さない。
        assert!(!t.drop_move(loc(-1, 0), &s(&[]), BOTH));
    }

    #[test]
    fn response_to_a_move_becomes_an_event() {
        let mut t = H::default();
        t.send("t=a", "");
        // ドラッグが無いうちの答えは捨てる。
        t.send("t=m:o=1", "text/plain");
        assert!(t.dnd().len() == 1);
        t.drop_move(loc(0, 0), &s(&["text/plain", "text/uri-list"]), BOTH);
        t.send("t=m:o=1", "text/uri-list text/plain");
        t.send("t=m:o=2", "");
        t.send("t=m:o=0", "");
        t.send("t=m:o=9", "");
        assert_eq!(
            t.dnd(),
            vec![
                DndEvent::DropResponse {
                    operation: Some(DndOperation::Copy),
                    mimes: Some(s(&["text/uri-list", "text/plain"]))
                },
                DndEvent::DropResponse {
                    operation: Some(DndOperation::Move),
                    mimes: None
                },
                DndEvent::DropResponse {
                    operation: None,
                    mimes: None
                },
            ]
        );
    }

    fn dropped(t: &mut H, mimes: &[&str], from_self: bool) {
        t.send("t=a", "");
        t.drop_move(loc(1, 1), &s(mimes), BOTH);
        assert!(t.drop_drop(loc(2, 3), &s(mimes), BOTH, from_self));
        t.dnd();
        t.out();
    }

    #[test]
    fn drop_sends_the_full_list_and_requests_become_events() {
        let mut t = H::default();
        t.send("t=a", "");
        t.drop_move(loc(1, 1), &s(&["text/plain"]), BOTH);
        t.dnd();
        t.out();
        // 空の一覧のドロップは出さない。
        assert!(!t.drop_drop(loc(2, 3), &[], BOTH, false));
        assert!(t.drop_drop(loc(2, 3), &s(&["text/plain", "text/uri-list"]), BOTH, false));
        assert_eq!(
            t.out(),
            "\x1b]72;t=M:x=2:y=3:X=23:Y=65:o=3;text/plain text/uri-list\x1b\\"
        );
        // ドロップのあとの移動は、新しいドラッグ。
        t.send("t=r:x=2", "");
        t.send("t=r:x=1", "");
        assert_eq!(
            t.dnd(),
            vec![
                DndEvent::DropRequest(DropRequest::Data { index: 2 }),
                DndEvent::DropRequest(DropRequest::Data { index: 1 })
            ]
        );
    }

    #[test]
    fn data_before_the_drop_is_refused_with_eperm() {
        let mut t = H::default();
        t.send("t=a", "");
        t.dnd();
        t.drop_move(loc(1, 1), &s(&["text/plain"]), BOTH);
        t.out();
        t.send("t=r:x=1", "");
        assert_eq!(t.out(), "\x1b]72;t=R:x=1;EPERM\x1b\\");
        assert!(t.dnd().is_empty());
        // ドロップのあとなら通る。
        t.drop_drop(loc(1, 1), &s(&["text/plain"]), BOTH, false);
        t.out();
        t.send("t=r:x=1", "");
        assert_eq!(t.dnd().len(), 1);
    }

    #[test]
    fn out_of_range_index_is_enoent() {
        let mut t = H::default();
        dropped(&mut t, &["text/plain"], false);
        t.send("t=r:x=2", "");
        assert_eq!(t.out(), "\x1b]72;t=R:x=2;ENOENT\x1b\\");
        t.send("t=r:x=0", "");
        assert_eq!(t.out(), "\x1b]72;t=R:x=0;ENOENT\x1b\\");
    }

    #[test]
    fn data_reply_is_chunked_and_ends_with_an_empty_packet() {
        let mut t = H::default();
        dropped(&mut t, &["text/plain"], false);
        t.send("t=r:x=1", "");
        let req = match t.dnd().remove(0) {
            DndEvent::DropRequest(r) => r,
            e => panic!("{e:?}"),
        };
        t.drop_data_reply(&req, DropForm::Mime { remote: false }, b"hello");
        assert_eq!(
            t.out(),
            format!(
                "\x1b]72;t=r:x=1:m=1;{}\x1b\\\x1b]72;t=r:x=1:m=0\x1b\\",
                b64(b"hello")
            )
        );
        // 4096 バイトを超えたら分ける。
        t.send("t=r:x=1", "");
        t.dnd();
        let big = vec![b'a'; 3072 + 10];
        t.drop_data_reply(&req, DropForm::Mime { remote: false }, &big);
        let o = t.out();
        let packets: Vec<&str> = o.split("\x1b\\").filter(|p| !p.is_empty()).collect();
        assert_eq!(packets.len(), 3);
        assert!(packets[0].starts_with("\x1b]72;t=r:x=1:m=1;"));
        assert_eq!(packets[0].split(';').next_back().unwrap().len(), 4096);
        assert!(packets[1].starts_with("\x1b]72;t=r:x=1:m=1;"));
        assert_eq!(packets[2], "\x1b]72;t=r:x=1:m=0");
    }

    #[test]
    fn error_reply_has_a_posix_name_and_a_description() {
        let mut t = H::default();
        dropped(&mut t, &["text/plain"], false);
        t.send("t=r:x=1", "");
        let DndEvent::DropRequest(req) = t.dnd().remove(0) else {
            panic!()
        };
        t.drop_error_reply(&req, DndError::Eio, "disk\x1b gone");
        assert_eq!(t.out(), "\x1b]72;t=R:x=1;EIO:disk gone\x1b\\");
    }

    #[test]
    fn finishing_the_drop_ends_it() {
        let mut t = H::default();
        dropped(&mut t, &["text/plain"], false);
        t.send("t=r:o=1", "");
        assert_eq!(
            t.dnd(),
            vec![DndEvent::DropFinished {
                operation: Some(DndOperation::Copy)
            }]
        );
        // 終わったあとの頼みは断る。
        t.send("t=r:x=1", "");
        assert_eq!(t.out(), "\x1b]72;t=R:x=1;EPERM\x1b\\");
        // `o` が無ければ取り消し。
        dropped(&mut t, &["text/plain"], false);
        t.send("t=r", "");
        assert_eq!(t.dnd(), vec![DndEvent::DropFinished { operation: None }]);
    }

    #[test]
    fn leaving_without_a_drop_discards_the_session() {
        let mut t = H::default();
        t.send("t=a", "");
        t.drop_move(loc(1, 1), &s(&["text/plain"]), BOTH);
        t.drop_leave();
        t.out();
        t.send("t=r:x=1", "");
        assert_eq!(t.out(), "\x1b]72;t=R:x=1;EPERM\x1b\\");
    }

    #[test]
    fn machine_id_is_kept() {
        let mut t = H::default();
        t.send("t=a", "");
        t.send("t=a:x=1", "1:abcdef0123");
        assert_eq!(t.machine_id(), Some("1:abcdef0123"));
        // 字が不正なら捨てる。
        t.send("t=a:x=1", "bad id");
        assert_eq!(t.machine_id(), Some("1:abcdef0123"));
    }

    #[test]
    fn remote_drop_of_files_and_directories() {
        let mut t = H::default();
        dropped(&mut t, &["text/plain", "text/uri-list"], false);
        // text/uri-list を先に頼まないと EINVAL。
        t.send("t=r:x=2:y=1", "");
        assert_eq!(t.out(), "\x1b]72;t=R:x=2:y=1;EINVAL\x1b\\");
        t.send("t=r:x=2", "");
        let DndEvent::DropRequest(list) = t.dnd().remove(0) else {
            panic!()
        };
        t.drop_data_reply(
            &list,
            DropForm::Mime { remote: true },
            b"file:///a\r\nfile:///d/\r\n",
        );
        assert!(t.out().starts_with("\x1b]72;t=r:x=2:X=1:m=1;"));
        // text/plain の項目は指せない。
        t.send("t=r:x=1:y=1", "");
        assert_eq!(t.out(), "\x1b]72;t=R:x=1:y=1;EINVAL\x1b\\");
        // ファイル、シンボリックリンク。
        t.send("t=r:x=2:y=1", "");
        t.send("t=r:x=2:y=2", "");
        let reqs: Vec<_> = t
            .dnd()
            .into_iter()
            .map(|e| match e {
                DndEvent::DropRequest(r) => r,
                e => panic!("{e:?}"),
            })
            .collect();
        assert_eq!(
            reqs,
            vec![
                DropRequest::Entry {
                    index: 2,
                    sub_index: 1
                },
                DropRequest::Entry {
                    index: 2,
                    sub_index: 2
                }
            ]
        );
        t.drop_data_reply(&reqs[0], DropForm::File, b"abc");
        assert_eq!(
            t.out(),
            format!(
                "\x1b]72;t=r:x=2:y=1:m=1;{}\x1b\\\x1b]72;t=r:x=2:y=1:m=0\x1b\\",
                b64(b"abc")
            )
        );
        // ディレクトリ: X=handle で、中の項目の一覧を返す。
        t.drop_data_reply(&reqs[1], DropForm::Directory(5), b"a.txt\0sub\0");
        assert!(t.out().starts_with("\x1b]72;t=r:x=2:y=2:X=5:m=1;"));
        t.send("t=r:Y=5:x=1", "");
        t.send("t=r:Y=5:x=2", "");
        let reqs: Vec<_> = t
            .dnd()
            .into_iter()
            .map(|e| match e {
                DndEvent::DropRequest(r) => r,
                e => panic!("{e:?}"),
            })
            .collect();
        assert_eq!(
            reqs,
            vec![
                DropRequest::DirEntry {
                    handle: 5,
                    index: 1
                },
                DropRequest::DirEntry {
                    handle: 5,
                    index: 2
                }
            ]
        );
        t.drop_data_reply(&reqs[0], DropForm::Symlink, b"../target");
        assert!(t.out().starts_with("\x1b]72;t=r:Y=5:x=1:X=1:m=1;"));
        t.drop_error_reply(&reqs[1], DndError::Enoent, "");
        assert_eq!(t.out(), "\x1b]72;t=R:Y=5:x=2;ENOENT\x1b\\");
        // ディレクトリを閉じると handle は無効になる。
        t.send("t=r:Y=5", "");
        assert_eq!(
            t.dnd(),
            vec![DndEvent::DropRequest(DropRequest::DirClose { handle: 5 })]
        );
        t.send("t=r:Y=5:x=1", "");
        assert_eq!(t.out(), "\x1b]72;t=R:Y=5:x=1;EINVAL\x1b\\");
        t.send("t=r:Y=9", "");
        assert_eq!(t.out(), "\x1b]72;t=R:Y=9;EINVAL\x1b\\");
    }

    #[test]
    fn files_cannot_be_read_when_the_drag_started_in_this_window() {
        let mut t = H::default();
        dropped(&mut t, &["text/uri-list"], true);
        t.send("t=r:x=1", "");
        t.dnd();
        t.send("t=r:x=1:y=1", "");
        assert_eq!(t.out(), "\x1b]72;t=R:x=1:y=1;EPERM\x1b\\");
    }

    #[test]
    fn too_many_requests_end_the_drop_with_emfile() {
        let mut t = H::default();
        dropped(&mut t, &["text/plain"], false);
        for _ in 0..MAX_PENDING {
            t.send("t=r:x=1", "");
        }
        assert_eq!(t.dnd().len(), MAX_PENDING);
        t.send("t=r:x=1", "");
        assert_eq!(t.out(), "\x1b]72;t=R:x=1;EMFILE\x1b\\");
        assert_eq!(t.dnd(), vec![DndEvent::DropFinished { operation: None }]);
    }

    #[test]
    fn disabling_during_a_drop_finishes_it() {
        let mut t = H::default();
        dropped(&mut t, &["text/plain"], false);
        t.send("t=A", "");
        assert_eq!(
            t.dnd(),
            vec![
                DndEvent::DropFinished { operation: None },
                DndEvent::DropDisabled
            ]
        );
    }

    #[test]
    fn a_new_move_during_a_drop_starts_a_new_drag() {
        let mut t = H::default();
        dropped(&mut t, &["text/plain"], false);
        // 前のドロップが終わらないまま新しいドラッグが入ってきたら、前のドロップは黙って捨てる。
        assert!(t.drop_move(loc(1, 1), &s(&["text/plain"]), BOTH));
        assert_eq!(
            t.out(),
            "\x1b]72;t=m:x=1:y=1:X=13:Y=25:o=3;text/plain\x1b\\"
        );
        assert!(t.dnd().is_empty());
        // 前のドロップへの頼みと終わりは、ドロップの前のものとして断る。
        t.send("t=r:x=1", "");
        t.send("t=r:o=1", "");
        assert_eq!(
            t.out(),
            "\x1b]72;t=R:x=1;EPERM\x1b\\\x1b]72;t=R;EPERM\x1b\\"
        );
        assert!(t.dnd().is_empty());
    }

    #[test]
    fn reset_during_a_drop_finishes_it_and_reports_disabled() {
        let mut t = H::default();
        dropped(&mut t, &["text/plain"], false);
        t.send("t=a:x=1", "1:abc");
        t.reset();
        assert_eq!(
            t.dnd(),
            vec![
                DndEvent::DropFinished { operation: None },
                DndEvent::DropDisabled
            ]
        );
        assert!(!t.accepting());
        assert_eq!(t.machine_id(), None);
        assert_eq!(t.out(), "");
        // 受け付けていなければ、何も知らせない。
        t.reset();
        assert!(t.dnd().is_empty());
    }
}
