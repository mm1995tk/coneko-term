//! ドロップを受ける側の状態遷移の検査。端末にパケットを書き、`drop_*` のメソッドを呼んで、
//! 出たバイト列・イベント・`drop_accepting` などの状態を見る。パケットは分けて送らない（`m=1` を含まない）。

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use coneko_term::dnd::{
    DndError, DndEvent, DndLocation, DndOperation, DndOperations, DropForm, DropRequest,
    DropRequestKind,
};
use coneko_term::Event;
use coneko_term::Terminal;

/// 端末と、受ける側の操作。
struct H {
    t: Terminal,
}

impl Default for H {
    fn default() -> Self {
        H {
            t: Terminal::new(10, 40),
        }
    }
}

impl H {
    /// プログラムからのパケット 1 つ（分けて送られないもの）を端末に書く。ペイロードが空でも `;` を付ける。
    fn send(&mut self, meta: &str, payload: &str) {
        self.t
            .write(format!("\x1b]72;{meta};{payload}\x1b\\").as_bytes());
    }

    /// 端末が PTY へ出したバイト列。
    fn out(&mut self) -> String {
        String::from_utf8(self.t.take_output()).unwrap()
    }

    /// 端末が出した drag and drop のイベント。
    fn dnd(&mut self) -> Vec<DndEvent> {
        self.t
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Dnd(d) => Some(*d),
                _ => None,
            })
            .collect()
    }

    /// 端末が出したデータの頼み。ほかのイベントがあれば落ちる。
    fn requests(&mut self) -> impl Iterator<Item = DropRequest> {
        self.dnd().into_iter().map(|e| match e {
            DndEvent::DropRequest(r) => r,
            e => panic!("{e:?}"),
        })
    }

    fn accepting(&self) -> bool {
        self.t.drop_accepting()
    }

    fn mimes(&self) -> &[String] {
        self.t.drop_accepted_mimes()
    }

    fn machine_id(&self) -> Option<&str> {
        self.t.drop_machine_id()
    }

    fn drop_move(&mut self, loc: DndLocation, mimes: &[String], allowed: DndOperations) -> bool {
        self.t.drop_move(loc, mimes, allowed)
    }

    fn drop_leave(&mut self) -> bool {
        self.t.drop_leave()
    }

    fn drop_drop(
        &mut self,
        loc: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
        from_self: bool,
    ) -> bool {
        self.t.drop_drop(loc, mimes, allowed, from_self)
    }

    fn drop_data_reply(&mut self, req: &DropRequest, form: DropForm, data: &[u8]) {
        self.t.drop_data_reply(req, form, data);
    }

    fn drop_error_reply(&mut self, req: &DropRequest, e: DndError, description: &str) {
        self.t.drop_error_reply(req, e, description);
    }

    fn reset(&mut self) {
        self.t.reset();
    }
}

/// 答えていない頼みを持てる数の上限。超えるとドロップを `EMFILE` で終える。
const PENDING_LIMIT: usize = 64;

fn b64(s: &[u8]) -> String {
    BASE64.encode(s)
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

/// ドラッグが窓の上にあるまま受け付け直したら（`t=a`）、次の移動で一覧を送り直す。機械の ID だけのパケットでは
/// 送り直さない。
#[test]
fn accepting_again_sends_the_list_again() {
    let mut a = H::default();
    let mimes = s(&["text/plain"]);
    a.send("t=a", "text/plain");
    a.drop_move(loc(1, 1), &mimes, BOTH);
    a.out();
    for (meta, payload, list) in [
        ("t=a:x=1", "1:machine", ""),
        ("t=a", "text/uri-list", ";text/plain"),
        ("t=a:m=1", "text/", ""),
    ] {
        a.send(meta, payload);
        a.drop_move(loc(1, 1), &mimes, BOTH);
        assert_eq!(
            a.out(),
            format!("\x1b]72;t=m:x=1:y=1:X=13:Y=25:o=3{list}\x1b\\"),
            "{meta}"
        );
    }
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
    // 知らない値は、受けないものとして扱う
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
        t.requests().map(|r| r.kind).collect::<Vec<_>>(),
        [
            DropRequestKind::Data { index: 2 },
            DropRequestKind::Data { index: 1 }
        ]
    );
}

/// 空白か制御文字を含む種類は、プログラムに伝えない。頼みの番号は、呼ぶ側には `drop_drop` に渡した一覧の中の
/// もの、プログラムには伝えた一覧の中のものになる。
#[test]
fn requests_point_into_the_list_of_the_host() {
    let mut t = H::default();
    t.send("t=a", "");
    t.dnd();
    let list = ["a b/c", "x/y", "a\x07/b", "d/\u{3000}e", "text/uri-list"];
    assert!(t.drop_move(loc(0, 0), &s(&list), BOTH));
    assert!(t.out().ends_with(";x/y text/uri-list\x1b\\"));
    assert!(!t.drop_drop(loc(0, 0), &s(&["a b/c"]), BOTH, false));
    assert!(t.drop_drop(loc(0, 0), &s(&list), BOTH, false));
    assert!(t.out().ends_with(";x/y text/uri-list\x1b\\"));
    t.send("t=r:x=1", "");
    t.send("t=r:x=2", "");
    t.send("t=r:x=2:y=1", "");
    let reqs: Vec<_> = t.requests().collect();
    assert_eq!(
        reqs.iter().map(|r| r.kind).collect::<Vec<_>>(),
        [
            DropRequestKind::Data { index: 2 },
            DropRequestKind::Data { index: 5 },
            DropRequestKind::Entry {
                index: 5,
                sub_index: 1
            }
        ]
    );
    t.drop_data_reply(&reqs[0], DropForm::Mime { remote: false }, b"");
    t.drop_data_reply(&reqs[2], DropForm::File, b"");
    t.drop_error_reply(&reqs[1], DndError::Eio, "");
    assert_eq!(
        t.out(),
        "\x1b]72;t=r:x=1:m=0\x1b\\\x1b]72;t=r:x=2:y=1:m=0\x1b\\\x1b]72;t=R:x=2;EIO\x1b\\"
    );
    assert!(t.drop_drop(loc(0, 0), &s(&list), BOTH, false));
    t.out();
    t.send("t=r:x=3", "");
    assert_eq!(t.out(), "\x1b]72;t=R:x=3;ENOENT\x1b\\");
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

/// 頼みを断ると、ドロップはそこで終わる。
#[test]
fn refused_requests_end_the_drop() {
    for (request, error) in [
        ("x=2", "ENOENT"),
        ("x=0", "ENOENT"),
        ("Y=-1", "EINVAL"),
        ("x=0:Y=9", "EINVAL"),
        ("Y=9", "EINVAL"),
        // text/uri-list を先に頼んでいない
        ("x=1:y=1", "EINVAL"),
    ] {
        let mut t = H::default();
        dropped(&mut t, &["text/plain"], false);
        t.send(&format!("t=r:{request}"), "");
        assert_eq!(t.out(), format!("\x1b]72;t=R:{request};{error}\x1b\\"));
        assert_eq!(t.dnd(), vec![DndEvent::DropFinished { operation: None }]);
        t.send("t=r:x=1", "");
        assert_eq!(t.out(), "\x1b]72;t=R:x=1;EPERM\x1b\\");
        assert!(t.dnd().is_empty());
    }
}

#[test]
fn data_reply_is_chunked_and_ends_with_an_empty_packet() {
    let mut t = H::default();
    dropped(&mut t, &["text/plain"], false);
    t.send("t=r:x=1", "");
    let req = t.requests().next().unwrap();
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
fn error_reply_has_a_posix_name_and_ends_the_drop() {
    let mut t = H::default();
    dropped(&mut t, &["text/plain"], false);
    t.send("t=r:x=1", "");
    t.send("t=r:x=1", "");
    let reqs: Vec<_> = t.requests().collect();
    t.drop_error_reply(&reqs[0], DndError::Eio, "disk\x1b gone");
    assert_eq!(t.out(), "\x1b]72;t=R:x=1;EIO:disk gone\x1b\\");
    // ドロップが終わるので、残りの頼みには答えない。
    assert_eq!(t.dnd(), vec![DndEvent::DropFinished { operation: None }]);
    t.drop_data_reply(&reqs[1], DropForm::Mime { remote: false }, b"late");
    assert_eq!(t.out(), "");
}

/// 終わったドロップへの遅い答えは出さない。次のドロップが始まっていても、同じ番号のデータを頼んでいても、
/// 混ざらない。
#[test]
fn late_replies_of_a_finished_drop_are_not_sent() {
    let text = DropForm::Mime { remote: false };
    // ドロップの終わり方: 読み終えた、受け付けをやめた、初期状態に戻した、終わらないまま次のドラッグが来た
    for finish in ["\x1b]72;t=r:o=1\x1b\\", "\x1b]72;t=A\x1b\\", "\x1bc", ""] {
        let mut t = H::default();
        dropped(&mut t, &["text/plain"], false);
        t.send("t=r:x=1", "");
        let old = t.requests().next().unwrap();
        t.t.write(finish.as_bytes());
        t.out();
        if !finish.is_empty() {
            t.drop_error_reply(&old, DndError::Eio, "late");
            t.drop_data_reply(&old, text, b"late");
            assert_eq!(t.out(), "", "{finish:?}");
        }
        dropped(&mut t, &["text/plain"], false);
        t.dnd();
        t.send("t=r:x=1", "");
        let new = t.requests().next().unwrap();
        t.out();
        t.drop_data_reply(&old, text, b"late");
        t.drop_error_reply(&old, DndError::Eio, "late");
        assert_eq!(t.out(), "", "{finish:?}");
        // 答えは、1 つの頼みに 1 度だけ
        t.drop_data_reply(&new, text, b"new");
        assert!(t.out().starts_with("\x1b]72;t=r:x=1:m=1;"));
        t.drop_data_reply(&new, text, b"new");
        assert_eq!(t.out(), "");
    }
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
    t.send("t=r:x=2", "");
    let list = t.requests().next().unwrap();
    t.drop_data_reply(
        &list,
        DropForm::Mime { remote: true },
        b"file:///a\r\nfile:///d/\r\n",
    );
    assert!(t.out().starts_with("\x1b]72;t=r:x=2:X=1:m=1;"));
    // ファイル、シンボリックリンク。
    t.send("t=r:x=2:y=1", "");
    t.send("t=r:x=2:y=2", "");
    let reqs: Vec<_> = t.requests().collect();
    assert_eq!(
        reqs.iter().map(|r| r.kind).collect::<Vec<_>>(),
        [
            DropRequestKind::Entry {
                index: 2,
                sub_index: 1
            },
            DropRequestKind::Entry {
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
    let reqs: Vec<_> = t.requests().collect();
    assert_eq!(
        reqs.iter().map(|r| r.kind).collect::<Vec<_>>(),
        [
            DropRequestKind::DirEntry {
                handle: 5,
                index: 1
            },
            DropRequestKind::DirEntry {
                handle: 5,
                index: 2
            }
        ]
    );
    t.drop_data_reply(&reqs[0], DropForm::Symlink, b"../target");
    assert!(t.out().starts_with("\x1b]72;t=r:Y=5:x=1:X=1:m=1;"));
    // ディレクトリを閉じると handle は無効になる。
    t.send("t=r:Y=5", "");
    assert_eq!(
        t.requests().map(|r| r.kind).collect::<Vec<_>>(),
        [DropRequestKind::DirClose { handle: 5 }]
    );
    t.send("t=r:Y=5:x=1", "");
    assert_eq!(t.out(), "\x1b]72;t=R:Y=5:x=1;EINVAL\x1b\\");
}

/// 一覧を頼んだ後でも、`text/uri-list` でない種類の項目は指せない。
#[test]
fn entries_belong_to_the_uri_list() {
    let mut t = H::default();
    dropped(&mut t, &["text/plain", "text/uri-list"], false);
    t.send("t=r:x=2", "");
    t.send("t=r:x=1:y=1", "");
    assert_eq!(t.out(), "\x1b]72;t=R:x=1:y=1;EINVAL\x1b\\");
}

/// 送ったディレクトリの handle は、符号付きの 32 ビットに収まる。収まらない handle は、エラーで答える。
#[test]
fn directory_handles_fit_in_a_request() {
    let mut t = H::default();
    for (handle, accepted) in [(0x7fff_ffff, true), (0x8000_0000, false), (1, false)] {
        dropped(&mut t, &["text/uri-list"], false);
        t.send("t=r:x=1", "");
        let req = t.requests().last().unwrap();
        t.drop_data_reply(&req, DropForm::Directory(handle), b"a\0");
        let o = t.out();
        assert_eq!(o.contains(&format!(":X={handle}:")), accepted, "{o:?}");
        assert_eq!(o.contains(";EIO:"), !accepted, "{o:?}");
        t.send(&format!("t=r:Y={handle}:x=1"), "");
        let kind = DropRequestKind::DirEntry { handle, index: 1 };
        let requested = |e: &DndEvent| matches!(e, DndEvent::DropRequest(r) if r.kind == kind);
        assert_eq!(t.dnd().iter().any(requested), accepted);
        t.out();
    }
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
    for _ in 0..PENDING_LIMIT {
        t.send("t=r:x=1", "");
    }
    assert_eq!(t.dnd().len(), PENDING_LIMIT);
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
