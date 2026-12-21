//! kitty の desktop notifications（OSC 99）の、組み立てとイベント。
//!
//! 仕様: <https://sw.kovidgoyal.net/kitty/desktop-notifications/>
//!
//! 1 つの OSC（塊）を読むことと、PTY へ返す返事のバイト列を書くことは、コーデック
//! （`coneko_term_codec::command::window::notification`）がする。ここでは、読んだ塊を組み立ててイベント
//! （[`crate::Event::Notification`] など）にするところまでを行う。OS の通知を出すことと、アイコンの画像
//! （`p=icon`）の読み込みはしない。
//!
//! - `d=0` で分けて送られた通知は、`d=1`（既定）の塊が来たところで 1 つにそろえる。題名（`p=title`）
//!   と本文（`p=body`）とボタン（`p=buttons`）は別々に溜める。`i` が同じ塊は同じ通知。`i` が無い塊は
//!   すべて同じ 1 つの通知として扱う。`i` 以外の鍵は、後の塊に書いてあれば上書きする。
//! - `e=1`（base64）は、そろった後で戻す。
//! - 題名も本文も空の通知は捨てる。
//! - `i` に使えるのは `[a-zA-Z0-9_+.-]` だけ。それ以外を含む塊は捨てる（`i` は PTY への返事に
//!   そのまま入るので、制御文字を通さないため。コーデックが確かめる）。
//! - 知らない `p`、読めない値、大きすぎる通知は捨てる。

use crate::terminal::outbox::Outbox;
use crate::terminal::Event;
use coneko_term_codec::command::window::notification::{self as codec, Chunk, PayloadType};
use coneko_term_codec::support::base64;

use crate::terminal::Terminal;
pub use coneko_term_codec::command::window::notification::{Actions, NotificationSupport, When};

/// 1 つの通知の中身の大きさの上限（バイト）。超えた通知は捨てる。
const MAX_PAYLOAD: usize = 256 * 1024;
/// 1 つの通知の種類（`t`）とアイコンの名前（`n`）の、数の合計の上限。超えた通知は捨てる。
const MAX_META_ITEMS: usize = 64;
/// 1 つの通知の種類とアイコンの名前の、大きさの合計の上限（バイト）。超えた通知は捨てる。
const MAX_META_BYTES: usize = 4096;
/// 同時に組み立て中にできる通知の数。超えたら古いものから捨てる。
const MAX_PENDING: usize = 16;

/// 組み立て終わった通知。仕様のキーを読んだ形で持つ。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notification {
    /// `i`。無ければ空。
    pub id: String,
    /// 題名（`p=title`）。
    pub title: String,
    /// 本文（`p=body`）。
    pub body: String,
    /// 緊急度（`u`）。0 低、1 普通、2 高。指定が無ければ `None`。
    pub urgency: Option<u8>,
    /// 押されたときの動き（`a`）。
    pub actions: Actions,
    /// いつ出すか（`o`）。
    pub when: When,
    /// 閉じられたときに知らせるか（`c=1`）。
    pub report_close: bool,
    /// アプリケーションの名前（`f`）。
    pub app_name: Option<String>,
    /// 通知の種類（`t`。複数）。
    pub types: Vec<String>,
    /// 消えるまでの時間（ミリ秒、`w`）。`-1` は OS の既定、`0` は消えない。指定が無ければ `None`。
    pub timeout: Option<i32>,
    /// 音（`s`）。
    pub sound: Option<String>,
    /// アイコンの名前（`n`。複数）。
    pub icon_names: Vec<String>,
    /// アイコンの画像を指す ID（`g`）。画像そのものは読まない。
    pub icon_cache_id: Option<String>,
    /// ボタンの文字（`p=buttons`。U+2028 で区切る）。
    pub buttons: Vec<String>,
}

/// OSC 99 のうち、外へ知らせるもの。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::terminal) enum Output {
    Notification(Box<Notification>),
    Close(String),
    Query(String),
    Alive(String),
}

/// 題名・本文・ボタンのどれに溜めるか。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Title,
    Body,
    Buttons,
}

/// 組み立て中の通知。
#[derive(Debug, Default)]
struct Pending {
    id: String,
    title: Vec<u8>,
    title_b64: bool,
    body: Vec<u8>,
    body_b64: bool,
    buttons: Vec<u8>,
    buttons_b64: bool,
    n: Notification,
    too_big: bool,
}

/// 組み立て中の通知の置き場。
#[derive(Debug, Default)]
pub(in crate::terminal) struct Notifications {
    pending: Vec<Pending>,
}

impl Notifications {
    /// 組み立て中のものを捨てる。
    pub(in crate::terminal) fn clear(&mut self) {
        self.pending.clear();
    }

    /// OSC 99 を 1 つ処理する。
    pub(in crate::terminal) fn command(&mut self, command: codec::Command<'_>) -> Option<Output> {
        let chunk = command.chunk()?;
        let part = match chunk.payload_type {
            PayloadType::Title => Part::Title,
            PayloadType::Body => Part::Body,
            PayloadType::Buttons => Part::Buttons,
            // `i` の無い `p=close` は何もしない（仕様）。
            PayloadType::Close => {
                return (!chunk.id.is_empty()).then(|| Output::Close(chunk.id.to_string()))
            }
            PayloadType::Query => return Some(Output::Query(chunk.id.to_string())),
            PayloadType::Alive => return Some(Output::Alive(chunk.id.to_string())),
            // アイコンの画像は読まない。
            PayloadType::Icon => return None,
        };
        let idx = self.pending_for(chunk.id);
        let p = &mut self.pending[idx];
        p.append(part, chunk.base64, chunk.payload);
        p.merge_meta(&chunk);
        if !chunk.done {
            return None;
        }
        self.pending.remove(idx).finish()
    }

    /// `id` の組み立て中の通知の位置。無ければ作る（上限を超えるときは古いものを捨てる）。
    fn pending_for(&mut self, id: &str) -> usize {
        if let Some(i) = self.pending.iter().position(|p| p.id == id) {
            return i;
        }
        if self.pending.len() >= MAX_PENDING {
            self.pending.remove(0);
        }
        self.pending.push(Pending {
            id: id.to_string(),
            ..Default::default()
        });
        self.pending.len() - 1
    }
}

/// メタデータの値（base64）を戻して字にする。戻せなければ `None`。
fn decode_text(b64: &str) -> Option<String> {
    base64::decode_chunked(b64.as_bytes()).map(|b| String::from_utf8_lossy(&b).into_owned())
}

impl Pending {
    /// 題名・本文・ボタンのどれかに中身を足す。大きさの上限を超えたら捨てる印をつける。
    fn append(&mut self, part: Part, base64: Option<bool>, payload: &[u8]) {
        let (buf, flag) = match part {
            Part::Title => (&mut self.title, &mut self.title_b64),
            Part::Body => (&mut self.body, &mut self.body_b64),
            Part::Buttons => (&mut self.buttons, &mut self.buttons_b64),
        };
        if let Some(b) = base64 {
            *flag = b;
        }
        buf.extend_from_slice(payload);
        if self.title.len() + self.body.len() + self.buttons.len() > MAX_PAYLOAD {
            self.too_big = true;
            self.title.clear();
            self.body.clear();
            self.buttons.clear();
        }
    }

    /// 塊の鍵を通知に反映する（後の塊の鍵が上書き）。
    fn merge_meta(&mut self, chunk: &Chunk<'_>) {
        let n = &mut self.n;
        if let Some(a) = chunk.actions {
            n.actions = a;
        }
        if let Some(w) = chunk.when {
            n.when = w;
        }
        if chunk.urgency.is_some() {
            n.urgency = chunk.urgency;
        }
        if let Some(c) = chunk.report_close {
            n.report_close = c;
        }
        if chunk.timeout.is_some() {
            n.timeout = chunk.timeout;
        }
        // 戻せない値は、無いものとして扱う（前の塊の値を残す）
        if let Some(f) = chunk.app_name.and_then(decode_text) {
            n.app_name = Some(f);
        }
        if let Some(s) = chunk.sound.and_then(decode_text) {
            n.sound = Some(s);
        }
        if let Some(g) = chunk.icon_cache_id {
            n.icon_cache_id = Some(g.to_string());
        }
        n.types.extend(chunk.types().filter_map(decode_text));
        n.icon_names
            .extend(chunk.icon_names().filter_map(decode_text));
        let items = n.types.len() + n.icon_names.len();
        let bytes: usize = n.types.iter().chain(&n.icon_names).map(String::len).sum();
        if items > MAX_META_ITEMS || bytes > MAX_META_BYTES {
            self.too_big = true;
            self.n.types.clear();
            self.n.icon_names.clear();
        }
    }

    fn finish(self) -> Option<Output> {
        if self.too_big {
            return None;
        }
        let text = |raw: Vec<u8>, b64: bool| -> Option<String> {
            let bytes = if b64 {
                base64::decode_chunked(&raw)?
            } else {
                raw
            };
            Some(String::from_utf8_lossy(&bytes).into_owned())
        };
        let mut n = self.n;
        n.id = self.id;
        n.title = text(self.title, self.title_b64)?;
        n.body = text(self.body, self.body_b64)?;
        let buttons = text(self.buttons, self.buttons_b64)?;
        n.buttons = codec::buttons(&buttons).map(str::to_string).collect();
        if n.title.is_empty() && n.body.is_empty() {
            return None;
        }
        Some(Output::Notification(Box::new(n)))
    }
}

// ---- PTY へ送る返事（バイト列はコーデックが書く） ----

/// 通知が押された。`button` はボタンを押したときの番号（1 始まり）。
/// `i=` の無い通知には、仕様どおり `i=0` で返す。
pub(in crate::terminal) fn activated(id: &str, button: Option<u32>) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_activated(&mut out, id, button);
    out
}

/// 通知が閉じられた（`c=1` の通知にだけ送る）。
pub(in crate::terminal) fn closed(id: &str) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_closed(&mut out, id);
    out
}

/// `p=?` への返事。
pub(in crate::terminal) fn query_reply(id: &str, s: &NotificationSupport) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_query_reply(&mut out, id, s);
    out
}

/// `p=alive` への返事。`ids` はまだ生きている通知の `i`。
pub(in crate::terminal) fn alive_reply(id: &str, ids: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    codec::write_alive_reply(&mut out, id, ids);
    out
}

/// OSC 99。そろった通知と、閉じる・問い合わせの頼みをイベントにする。
pub(in crate::terminal) fn osc(
    notifications: &mut Notifications,
    outbox: &mut Outbox,
    command: codec::Command<'_>,
) {
    let ev = match notifications.command(command) {
        Some(Output::Notification(n)) => Event::Notification(n),
        Some(Output::Close(id)) => Event::NotificationClose { id },
        Some(Output::Query(id)) => Event::NotificationQuery { id },
        Some(Output::Alive(id)) => Event::NotificationAlive { id },
        None => return,
    };
    outbox.push_event(ev);
}

// ---- 呼ぶ側の API（通知への答え）----

impl Terminal {
    /// 通知（OSC 99）が押されたことを、アプリケーションへ返す。`button` はボタンの番号（1 始まり）。
    /// 通知の `a` に `report` があるときだけ送ること。`i=` の無い通知には `i=0` で返す（仕様）。
    pub fn notification_activated(&mut self, id: &str, button: Option<u32>) {
        self.queue_output(&activated(id, button));
    }

    /// 通知が閉じられたことを、アプリケーションへ返す。通知の `c=1` のときだけ送ること。
    pub fn notification_closed(&mut self, id: &str) {
        self.queue_output(&closed(id));
    }

    /// `p=?` の問い合わせ（[`Event::NotificationQuery`]）に答える。
    pub fn notification_query_reply(&mut self, id: &str, support: &NotificationSupport) {
        self.queue_output(&query_reply(id, support));
    }

    /// `p=alive` の問い合わせ（[`Event::NotificationAlive`]）に答える。`ids` は生きている通知の `i=`。
    pub fn notification_alive_reply(&mut self, id: &str, ids: &[String]) {
        self.queue_output(&alive_reply(id, ids));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::{Event, Terminal};

    fn events(input: &str) -> (Terminal, Vec<Event>) {
        let mut t = Terminal::new(5, 20);
        t.write(input.as_bytes());
        let ev = t.take_events();
        (t, ev)
    }

    fn one(input: &str) -> Notification {
        match events(input).1.as_slice() {
            [Event::Notification(n)] => (**n).clone(),
            other => panic!("expected one notification, got {other:?}"),
        }
    }

    #[test]
    fn simple_title() {
        let n = one("\x1b]99;;Hello world\x1b\\");
        assert_eq!(n.title, "Hello world");
        assert_eq!(n.body, "");
        assert_eq!(n.id, "");
        assert_eq!(n.actions, Actions::default());
        assert_eq!(n.when, When::Always);
        assert_eq!(n.urgency, None);
    }

    #[test]
    fn title_may_contain_semicolon_and_bel_terminates() {
        assert_eq!(one("\x1b]99;;a;b\x07").title, "a;b");
    }

    #[test]
    fn chunked_title_and_body_make_one_event() {
        // 仕様の例: 題名を d=0 で送り、本文で終わる。
        let (_, ev) = events("\x1b]99;i=1:d=0;Hello\x1b\\\x1b]99;i=1:p=body;This is a body\x1b\\");
        assert_eq!(ev.len(), 1);
        let Event::Notification(n) = &ev[0] else {
            panic!()
        };
        assert_eq!((n.id.as_str(), n.title.as_str()), ("1", "Hello"));
        assert_eq!(n.body, "This is a body");
    }

    #[test]
    fn no_event_until_done() {
        assert!(events("\x1b]99;i=1:d=0;Hel\x1b\\").1.is_empty());
    }

    #[test]
    fn title_chunks_are_concatenated() {
        let n = one("\x1b]99;i=a:d=0;Hel\x1b\\\x1b]99;i=a:d=0;lo \x1b\\\x1b]99;i=a;world\x1b\\");
        assert_eq!(n.title, "Hello world");
    }

    #[test]
    fn chunks_without_id_are_one_notification() {
        let n = one("\x1b]99;d=0;Hel\x1b\\\x1b]99;;lo\x1b\\");
        assert_eq!(n.title, "Hello");
    }

    #[test]
    fn interleaved_ids_stay_separate() {
        let (_, ev) = events("\x1b]99;i=a:d=0;A\x1b\\\x1b]99;i=b;B\x1b\\\x1b]99;i=a;1\x1b\\");
        let titles: Vec<_> = ev
            .iter()
            .map(|e| match e {
                Event::Notification(n) => n.title.clone(),
                _ => panic!(),
            })
            .collect();
        assert_eq!(titles, ["B", "A1"]);
    }

    #[test]
    fn keys_are_read() {
        let n = one(
            "\x1b]99;i=x:u=2:a=-focus,report:o=unfocused:c=1:w=500:s=aW5mbw==:g=ic1:f=a2l0dHk=:t=aW0=:n=Zm9v;hi\x1b\\",
        );
        assert_eq!(n.id, "x");
        assert_eq!(n.urgency, Some(2));
        assert_eq!(
            n.actions,
            Actions {
                focus: false,
                report: true
            }
        );
        assert_eq!(n.when, When::Unfocused);
        assert!(n.report_close);
        assert_eq!(n.timeout, Some(500));
        assert_eq!(n.sound.as_deref(), Some("info"));
        assert_eq!(n.icon_cache_id.as_deref(), Some("ic1"));
        assert_eq!(n.app_name.as_deref(), Some("kitty"));
        assert_eq!(n.types, ["im"]);
        assert_eq!(n.icon_names, ["foo"]);
    }

    #[test]
    fn base64_payload() {
        // "Hello, 世界" in base64.
        let n = one("\x1b]99;e=1;SGVsbG8sIOS4lueVjA==\x1b\\");
        assert_eq!(n.title, "Hello, 世界");
        // 分けて送り、後の塊に e=1 が無くても、そろってから戻す。
        let n = one("\x1b]99;i=q:e=1:d=0;SGVsbG8s\x1b\\\x1b]99;i=q;IOS4lueVjA==\x1b\\");
        assert_eq!(n.title, "Hello, 世界");
    }

    #[test]
    fn padded_chunks_are_decoded() {
        // エンコードしてから分割: 塊ごとに詰め物が付く。
        let n = one("\x1b]99;i=p:e=1:d=0;SGVsbG8=\x1b\\\x1b]99;i=p:e=1;IHdvcmxk\x1b\\");
        assert_eq!(n.title, "Hello world");
        let n = one("\x1b]99;i=p:e=1:d=0;SGVsbG8=\x1b\\\x1b]99;i=p:e=1:d=0;IHdvcmxk\x1b\\\x1b]99;i=p;\x1b\\");
        assert_eq!(n.title, "Hello world");
    }

    #[test]
    fn close_without_id_is_noop() {
        assert!(events("\x1b]99;p=close;\x1b\\").1.is_empty());
    }

    #[test]
    fn query_reply_defaults_when() {
        let mut t = Terminal::new(5, 20);
        t.notification_query_reply("", &NotificationSupport::default());
        assert_eq!(
            String::from_utf8(t.take_output()).unwrap(),
            "\x1b]99;p=?;o=always\x1b\\"
        );
    }

    #[test]
    fn bad_base64_is_dropped() {
        assert!(events("\x1b]99;e=1;!!!\x1b\\").1.is_empty());
    }

    #[test]
    fn buttons() {
        let n = one("\x1b]99;i=b:d=0;T\x1b\\\x1b]99;i=b:p=buttons;Yes\u{2028}No\x1b\\");
        assert_eq!(n.title, "T");
        assert_eq!(n.buttons, ["Yes", "No"]);
    }

    #[test]
    fn empty_and_invalid_are_dropped() {
        assert!(events("\x1b]99;;\x1b\\").1.is_empty());
        assert!(events("\x1b]99;i=a b;x\x1b\\").1.is_empty());
        assert!(events("\x1b]99;i=\x1b;x\x1b\\").1.is_empty());
        assert!(events("\x1b]99;p=bogus;x\x1b\\").1.is_empty());
        assert!(events("\x1b]99\x1b\\").1.is_empty());
        // 読めない値は無視して通知は出す。
        let n = one("\x1b]99;u=9:o=never:w=-5;x\x1b\\");
        assert_eq!((n.urgency, n.when, n.timeout), (None, When::Always, None));
    }

    #[test]
    fn icon_payload_is_ignored() {
        assert!(events("\x1b]99;p=icon:i=1;AAAA\x1b\\").1.is_empty());
    }

    #[test]
    fn too_many_types_and_icon_names_are_dropped() {
        // d=0 の塊で、種類とアイコンの名前が足され続ける
        let mut input = String::new();
        for _ in 0..MAX_META_ITEMS {
            input.push_str("\x1b]99;i=a:d=0:t=eHl6:n=eHl6;\x1b\\");
        }
        input.push_str("\x1b]99;i=a;hi\x1b\\");
        assert!(events(&input).1.is_empty());
        // 上限までなら通知になる
        assert_eq!(
            events("\x1b]99;i=b:d=0:t=eHl6;\x1b\\\x1b]99;i=b:t=eHl6:n=eHl6;hi\x1b\\")
                .1
                .len(),
            1
        );
        // base64 で 4 文字が 3 バイト
        let long = "cXFx".repeat(MAX_META_BYTES / 3 + 1);
        assert!(events(&format!("\x1b]99;t={long};hi\x1b\\")).1.is_empty());
    }

    #[test]
    fn too_big_is_dropped() {
        let big = "x".repeat(MAX_PAYLOAD + 1);
        assert!(events(&format!("\x1b]99;;{big}\x1b\\")).1.is_empty());
    }

    #[test]
    fn close_query_alive_become_events() {
        let (_, ev) =
            events("\x1b]99;i=7:p=close;\x1b\\\x1b]99;i=8:p=?;\x1b\\\x1b]99;p=alive;\x1b\\");
        assert_eq!(
            ev,
            [
                Event::NotificationClose { id: "7".into() },
                Event::NotificationQuery { id: "8".into() },
                Event::NotificationAlive { id: String::new() },
            ]
        );
    }

    #[test]
    fn registered_osc_99_goes_to_handler() {
        let mut t = Terminal::new(5, 20);
        t.register_osc(99);
        t.write(b"\x1b]99;;hi\x1b\\");
        assert!(matches!(
            t.take_events().as_slice(),
            [Event::Osc { ident: 99, .. }]
        ));
    }

    #[test]
    fn replies() {
        let mut t = Terminal::new(5, 20);
        t.notification_activated("1", None);
        t.notification_activated("1", Some(2));
        t.notification_closed("1");
        t.notification_alive_reply("9", &["a".into(), "b c".into(), "d".into()]);
        t.notification_activated("bad\x1b", None);
        t.notification_activated("", None);
        t.notification_closed("");
        assert_eq!(
            String::from_utf8(t.take_output()).unwrap(),
            "\x1b]99;i=1;\x1b\\\x1b]99;i=1;2\x1b\\\x1b]99;i=1:p=close;\x1b\\\x1b]99;i=9:p=alive;a,d\x1b\\\x1b]99;i=0;\x1b\\\x1b]99;i=0:p=close;\x1b\\"
        );
    }

    #[test]
    fn query_reply_shape() {
        let mut t = Terminal::new(5, 20);
        let s = NotificationSupport {
            actions: vec!["focus".into(), "report".into()],
            when: vec!["always".into(), "unfocused".into(), "invisible".into()],
            payloads: vec!["title".into(), "body".into(), "?".into(), "close".into()],
            urgencies: vec![0, 1, 2],
            close_report: true,
            timeout: false,
            sounds: vec![],
            types: vec![],
        };
        t.notification_query_reply("q", &s);
        assert_eq!(
            String::from_utf8(t.take_output()).unwrap(),
            "\x1b]99;i=q:p=?;a=focus,report:c=1:o=always,unfocused,invisible:p=title,body,?,close:u=0,1,2\x1b\\"
        );
    }

    #[test]
    fn reset_drops_pending() {
        let mut t = Terminal::new(5, 20);
        t.write(b"\x1b]99;i=1:d=0;a\x1b\\\x1bc\x1b]99;i=1;b\x1b\\");
        let ev = t.take_events();
        let [Event::Notification(n)] = ev.as_slice() else {
            panic!()
        };
        assert_eq!(n.title, "b");
    }

    /// 同じ端末に書き足して、そのぶんのイベントを取り出す。
    fn write_events(t: &mut Terminal, input: &str) -> Vec<Event> {
        t.write(input.as_bytes());
        t.take_events()
    }

    // ---- 分けて送る通知の組み立てと、端末が持つ上限 ----

    #[test]
    fn notifications_wait_for_the_last_chunk_and_registration_suppresses_them() {
        let mut t = Terminal::new(5, 20);
        assert!(write_events(&mut t, "\x1b]99;i=1:d=0;a\x1b\\").is_empty());
        assert!(
            write_events(&mut t, "\x1b]99;;\x1b\\").is_empty(),
            "題名も本文も空"
        );
        assert_eq!(write_events(&mut t, "\x1b]99;i=1;b\x1b\\").len(), 1);
        t.register_osc(99);
        assert_eq!(
            write_events(&mut t, "\x1b]99;i=2;c\x1b\\"),
            vec![Event::Osc {
                ident: 99,
                data: b"i=2;c".to_vec()
            }]
        );
    }

    #[test]
    fn notifications_being_assembled_are_capped_at_16() {
        let mut t = Terminal::new(5, 20);
        let mut input = String::new();
        for i in 0..17 {
            input += &format!("\x1b]99;i=n{i}:d=0;t{i}\x1b\\");
        }
        assert!(write_events(&mut t, &input).is_empty());
        let title = |t: &mut Terminal, i: usize| match write_events(
            t,
            &format!("\x1b]99;i=n{i}:p=body;b\x1b\\"),
        )
        .as_slice()
        {
            [Event::Notification(n)] => n.title.clone(),
            other => panic!("{other:?}"),
        };
        // 新しいものは残り、いちばん古いもの（n0）は捨てた
        assert_eq!(title(&mut t, 16), "t16");
        assert_eq!(title(&mut t, 0), "");
    }

    #[test]
    fn notification_payload_is_capped_at_256_kib() {
        let mut t = Terminal::new(5, 20);
        let half = "x".repeat(128 * 1024);
        let ev = write_events(
            &mut t,
            &format!("\x1b]99;i=a:d=0;{half}\x1b\\\x1b]99;i=a:p=body;{half}\x1b\\"),
        );
        assert_eq!(ev.len(), 1, "ちょうど 256 KiB は受ける");
        let ev = write_events(
            &mut t,
            &format!("\x1b]99;i=a:d=0;{half}\x1b\\\x1b]99;i=a:p=body;{half}x\x1b\\"),
        );
        assert!(ev.is_empty(), "1 バイト超えは捨てる");
    }
}
