//! kitty の file transfer protocol（OSC 5113）。
//!
//! 仕様: <https://sw.kovidgoyal.net/kitty/file-transfer-protocol/>
//!
//! ここでは、クライアント（ssh 先のプログラム）が送る命令を読んでイベント
//! （[`crate::Event::FileTransfer`]）にするところと、その答え（`ac=status`・`ac=file`・`ac=data`・
//! `ac=end_data`）を PTY へ出すバイト列にするところまでを行う。許すかどうかの判断、ファイルの
//! 読み書き、パスの検査は呼ぶ側（GUI）がする。coneko-term はファイルを読まず、書かず、`zip=zlib`
//! の圧縮も読み解かない（バイト列のまま渡す）。rsync の署名と差分（`tt=rsync`）もバイト列のまま
//! 渡し、`tt` の値だけを伝える。
//!
//! - 読むのは `ac=send`・`receive`・`file`・`data`・`end_data`・`finish`・`cancel`。`ac=status` など
//!   クライアントから来ないものは捨てる。
//! - 鍵や値が知らないもの・読めないものは捨てる（`ac` が無い・知らない、`id` が空か `safe_string`
//!   でない、`file` に `fid` か `n` が無い、base64 や数が読めない、`ft`・`zip`・`tt`・`q` が知らない値）。
//!   知らない鍵は仕様どおり無視する。捨てたものに返事は出さない。
//! - `q`（quiet）は、`send`・`receive` で受けた値をセッションの `id` ごとに覚え（新しい 32 個まで）、
//!   [`status`] の返事から省く。`q=1` は成功の知らせ（`OK`・`STARTED`・`PROGRESS`・`CANCELED`）を、
//!   `q=2` はエラーも省く。データとファイルの一覧は省かない。
//!
//! 命令の読み方（キー・数・語の読み方）と返事のバイト列の書き方は、コーデック
//! （`coneko_term_codec::command::transfer::file_transfer`）が受け持つ。ここは、セッションごとの `q` を覚えて返事を省くかを決めることと、
//! base64 を戻してイベントにすることだけをする。PTY からの命令には返事を出さない（返事は全部、呼ぶ側の公開の
//! メソッドから出る）。

use std::collections::VecDeque;

use coneko_term_codec::command::transfer::file_transfer::{
    self as codec, Command, Quiet, ReplyStatus, Request, StatusReply,
};
pub use coneko_term_codec::command::transfer::file_transfer::{
    FileCompression, FileTransferError, FileTransferListing, FileTransmission, FileType,
};

use crate::terminal::outbox::Outbox;
use crate::terminal::Event;
use crate::terminal::Terminal;

/// quiet を覚えるセッションの数の上限。
const MAX_SESSIONS: usize = 32;

/// `ac=send`・`ac=receive` が運ぶ、セッションの始まり。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTransferStart {
    /// セッションの `id`。
    pub id: String,
    /// `pw` を戻した文字列（仕様では `sha256:<hash>`）。無ければ `None`。比べるのは呼ぶ側。
    pub bypass: Option<String>,
    /// `q`（0 が全部返す、1 がエラーだけ、2 が何も返さない）。返事から省くのは coneko-term がする。
    pub quiet: u8,
    /// `sz`。`receive` が頼むパスの数。
    pub paths: Option<u64>,
}

/// `ac=file`: 送る側が決めたファイルの情報、または受け取る側が頼むパス。向きはセッションの種類で決まる。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTransferFile {
    /// セッションの `id`。
    pub id: String,
    /// `fid`。
    pub file_id: String,
    /// `n`（戻したパス。UTF-8）。
    pub name: String,
    /// `ft`。
    pub file_type: FileType,
    /// `zip`。
    pub compression: FileCompression,
    /// `tt`。
    pub transmission: FileTransmission,
    /// `mod`（ナノ秒。無ければ `None`）。
    pub mtime: Option<i64>,
    /// `prm`（無ければ `None`）。
    pub permissions: Option<u32>,
    /// `sz`（無ければ `None`）。
    pub size: Option<u64>,
    /// `pr`。
    pub parent: Option<String>,
}

/// `ac=data`・`ac=end_data`: ファイルのデータの 1 つのパケット。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTransferData {
    /// セッションの `id`。
    pub id: String,
    /// `fid`。
    pub file_id: String,
    /// `d` を戻したバイト列（無ければ空）。圧縮や rsync の印があっても、そのまま。
    pub data: Vec<u8>,
    /// `end_data` か（そのファイルのデータの終わり）。
    pub end: bool,
}

/// クライアントが送った命令。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileTransferEvent {
    /// `ac=send`: クライアントがファイルを送りたい。許すなら [`crate::Terminal::file_transfer_ok`]、
    /// 断るなら [`crate::Terminal::file_transfer_refuse`] で答える。答えが来るまで、クライアントは
    /// 次の命令を送らない。
    Send(FileTransferStart),
    /// `ac=receive`: クライアントがファイルを受け取りたい。答え方は `Send` と同じ。
    Receive(FileTransferStart),
    /// `ac=file`。
    File(FileTransferFile),
    /// `ac=data`・`ac=end_data`。
    Data(FileTransferData),
    /// `ac=finish`: クライアントがセッションを閉じた。
    Finish {
        /// セッションの `id`。
        id: String,
    },
    /// `ac=cancel`: クライアントが取り消した。[`crate::Terminal::file_transfer_canceled`] で答える。
    Cancel {
        /// セッションの `id`。
        id: String,
    },
}

/// 覚えているセッションの quiet。
#[derive(Debug, Default)]
pub(in crate::terminal) struct FileTransfer {
    quiet: VecDeque<(String, Quiet)>,
}

impl FileTransfer {
    pub(in crate::terminal) fn clear(&mut self) {
        self.quiet.clear();
    }

    fn remember(&mut self, id: &str, quiet: Quiet) {
        self.quiet.retain(|(i, _)| i != id);
        if self.quiet.len() >= MAX_SESSIONS {
            self.quiet.pop_front();
        }
        self.quiet.push_back((id.to_string(), quiet));
    }

    fn quiet_of(&self, id: &str) -> Quiet {
        self.quiet
            .iter()
            .find(|(i, _)| i == id)
            .map_or(Quiet::Verbose, |&(_, q)| q)
    }

    /// 命令を読んでイベントにする。読めないもの・base64 が戻せないものは `None`（返事は出さない）。
    pub(in crate::terminal) fn command(&mut self, command: Command<'_>) -> Option<Event> {
        let ev = event(command.request()?)?;
        if let FileTransferEvent::Send(s) | FileTransferEvent::Receive(s) = &ev {
            let quiet = Quiet::try_from(u32::from(s.quiet)).unwrap_or(Quiet::Verbose);
            self.remember(&s.id, quiet);
        }
        Some(Event::FileTransfer(Box::new(ev)))
    }

    /// 状態の返事を `out` に書く。quiet に従って省くときは書かない。
    pub(in crate::terminal) fn status(&self, out: &mut Vec<u8>, reply: &StatusReply<'_>) {
        let is_error = matches!(reply.status, ReplyStatus::Error(..));
        match self.quiet_of(reply.id) {
            Quiet::Silent => return,
            Quiet::Errors if !is_error => return,
            Quiet::Verbose | Quiet::Errors => {}
        }
        codec::write_status(out, reply);
    }
}

/// base64 の UTF-8 を戻す。
fn text(value: &str) -> Option<String> {
    String::from_utf8(codec::decode(value)?).ok()
}

fn start(s: codec::Start<'_>) -> Option<FileTransferStart> {
    let bypass = match s.bypass {
        None => None,
        Some(pw) => Some(text(pw)?),
    };
    Some(FileTransferStart {
        id: s.id.to_string(),
        bypass,
        quiet: u32::from(s.quiet) as u8,
        paths: s.paths,
    })
}

fn event(request: Request<'_>) -> Option<FileTransferEvent> {
    Some(match request {
        Request::Send(s) => FileTransferEvent::Send(start(s)?),
        Request::Receive(s) => FileTransferEvent::Receive(start(s)?),
        Request::File(f) => FileTransferEvent::File(FileTransferFile {
            id: f.id.to_string(),
            file_id: f.file_id.to_string(),
            name: text(f.name)?,
            file_type: f.file_type,
            compression: f.compression,
            transmission: f.transmission,
            mtime: f.mtime,
            permissions: f.permissions,
            size: f.size,
            parent: f.parent.map(str::to_string),
        }),
        Request::Data(d) => FileTransferEvent::Data(FileTransferData {
            id: d.id.to_string(),
            file_id: d.file_id.to_string(),
            data: match d.data {
                None => Vec::new(),
                Some(d) => codec::decode(d)?,
            },
            end: d.end,
        }),
        Request::Finish { id } => FileTransferEvent::Finish { id: id.to_string() },
        Request::Cancel { id } => FileTransferEvent::Cancel { id: id.to_string() },
    })
}

/// OSC 5113。PTY からの命令には返事を出さない（返事は `Terminal::file_transfer_*` から出る）。
pub(in crate::terminal) fn osc(
    file_transfer: &mut FileTransfer,
    outbox: &mut Outbox,
    command: Command<'_>,
) {
    if let Some(ev) = file_transfer.command(command) {
        outbox.push_event(ev);
    }
}

// ---- 呼ぶ側の API（ファイル転送の命令への答え）----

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
        self.file_transfer_status(codec::StatusReply {
            id,
            file_id,
            status: codec::ReplyStatus::Success(codec::Status::Ok),
            size,
            rsync: false,
            name,
        });
    }

    /// ファイルを受け付けた（`status=STARTED`）。`rsync` は、署名を送れる（`tt=rsync`）とき。
    pub fn file_transfer_started(&mut self, id: &str, file_id: &str, rsync: bool) {
        self.file_transfer_status(codec::StatusReply {
            id,
            file_id: Some(file_id),
            status: codec::ReplyStatus::Success(codec::Status::Started),
            size: None,
            rsync,
            name: None,
        });
    }

    /// データのパケットを書いた（`status=PROGRESS`）。`written` は、ここまでに書いたバイト数。
    pub fn file_transfer_progress(&mut self, id: &str, file_id: &str, written: u64) {
        self.file_transfer_status(codec::StatusReply {
            id,
            file_id: Some(file_id),
            status: codec::ReplyStatus::Success(codec::Status::Progress),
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
        self.file_transfer_status(codec::StatusReply {
            id,
            file_id,
            status: codec::ReplyStatus::Error(error, message),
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
        self.file_transfer_status(codec::StatusReply {
            id,
            file_id: None,
            status: codec::ReplyStatus::Success(codec::Status::Canceled),
            size: None,
            rsync: false,
            name: None,
        });
    }

    /// 受け取りの一覧に項目を 1 つ足す（`ac=file`）。全部並べたら、`file_transfer_ok` に `name`
    /// （ホームディレクトリ）を付けて終える。
    pub fn file_transfer_listing(&mut self, id: &str, entry: &FileTransferListing) {
        self.state
            .outbox
            .send_with(|out| codec::write_listing(out, id, entry));
    }

    /// 受け取るファイルのデータを送る（`ac=data`、4096 バイトごとのパケット）。`last` が真なら、
    /// 最後のパケットを `end_data` にする（`bytes` が空でも `end_data` を 1 つ送る）。圧縮と rsync の
    /// 差分は、呼ぶ側が作ったバイト列をそのまま渡す。
    pub fn file_transfer_data(&mut self, id: &str, file_id: &str, bytes: &[u8], last: bool) {
        self.state
            .outbox
            .send_with(|out| codec::write_data(out, id, file_id, bytes, last));
    }

    fn file_transfer_status(&mut self, reply: codec::StatusReply) {
        self.state
            .outbox
            .send_with(|out| self.state.file_transfer.status(out, &reply));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::transfer::clipboard::{decode_base64, encode_base64};
    use crate::terminal::Terminal;

    fn b64(s: &str) -> String {
        encode_base64(s.as_bytes())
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
            decode_base64(p.rsplit_once("d=").unwrap().1.as_bytes())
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
    fn old_sessions_are_forgotten_past_the_cap() {
        let mut t = Terminal::new(2, 10);
        let mut input = String::new();
        for i in 0..=MAX_SESSIONS {
            input.push_str(&osc(&format!("ac=send;id=s{i};q=2")));
        }
        t.write(input.as_bytes());
        t.file_transfer_ok("s0", None, None, None);
        assert!(!out(&mut t).is_empty());
        t.file_transfer_ok("s1", None, None, None);
        assert!(out(&mut t).is_empty());
    }

    #[test]
    fn reset_forgets_quiet() {
        let (mut t, _) = run(&osc("ac=send;id=q;q=2"));
        t.reset();
        t.file_transfer_ok("q", None, None, None);
        assert!(!out(&mut t).is_empty());
    }
}
