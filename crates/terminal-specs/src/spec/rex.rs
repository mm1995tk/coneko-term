//! Rex の文書「Program Status Protocol」（改訂 0.4、
//! <https://www.superlogical.com/rex/docs/build/program-status>）の識別子と値。
//!
//! プログラムが「いま何をしているか」を端末へ伝える。kitty も対応しているが、kitty の文書
//! 「Miscellaneous protocol extensions」はこの文書を参照しているだけなので、[`crate::spec::kitty`] には置かない。
//!
//! 報告は `OSC 7501 ; キー=値 : キー=値 … ST`。問い合わせは `OSC 7501 ; ? ST` で、端末は
//! `OSC 7501 ; ? : states=… : kinds=… ST` と答える（`states`・`kinds` は省いてよい）。
//!
//! 上限は仕様が決めたもので、上限を超えた報告は全体を捨てる。端末はこれより低い上限を選んでよいが、
//! 記録の数は [`MIN_RECORDS`] 以上を持つ。

use crate::spec::xterm::{split_osc, write_osc, OscTerminator};
use crate::support::WriteSequence;

number_enum! {
    /// OSC の番号。
    pub enum OperatingSystemCommand {
        /// 7501。プログラムの状態を報告する・問い合わせる。
        ProgramStatus = 7501,
    }
}

/// `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b':';

/// キーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

/// `id` の部分どうしの区切り。親の記録の id に部分を足すと子の記録になる。
pub const ID_SEGMENT_SEPARATOR: u8 = b'/';

/// 問い合わせへの返答の `states`・`kinds` で、語どうしの区切り。
pub const LIST_SEPARATOR: u8 = b',';

/// 本文の代わりに書くと問い合わせになる字。返答の本文もこの字で始まる。
pub const QUERY: u8 = b'?';

name_enum! {
    /// 報告のキー。仕様で、キーは英小文字だけ（[`MAX_KEY_BYTES`] まで）で、知らないキーは無視する。
    pub enum Key {
        /// `state`。状態（[`State`]）。無くてはならない。
        State = "state",
        /// `id`。記録の id（部分を `/` で区切る）。無ければ根の記録。
        Id = "id",
        /// `kind`。待っている理由（[`Kind`]）。`state=blocked` のときだけ使う。
        Kind = "kind",
        /// `progress`。進み具合（0〜[`MAX_PROGRESS`]）。`working`・`blocked` のときだけ使う。無ければ不明。
        Progress = "progress",
        /// `app`。プログラムの識別子（1〜[`MAX_APP_BYTES`] 字、字は [`is_segment_byte`]）。無ければ祖先から継ぐ。
        App = "app",
        /// `title`。短い名前（base64 の UTF-8）。
        Title = "title",
        /// `msg`。1 行の説明（base64 の UTF-8）。
        Message = "msg",
    }
    "キー"
}

name_enum! {
    /// 問い合わせへの返答のキー。
    pub enum ReplyKey {
        /// `states`。対応する状態（[`State`] のうち `clear` 以外）を `,` で並べる。
        States = "states",
        /// `kinds`。対応する待っている理由（[`Kind`]）を `,` で並べる。
        Kinds = "kinds",
    }
    "キー"
}

name_enum! {
    /// `state` の値。仕様で、知らない値の報告は全体を捨てる。
    pub enum State {
        /// `idle`。次の指示を待っている。
        Idle = "idle",
        /// `working`。動いている。
        Working = "working",
        /// `done`。終わった。
        Done = "done",
        /// `blocked`。人の答えを待っている（[`Kind`]）。
        Blocked = "blocked",
        /// `error`。失敗した。
        Error = "error",
        /// `clear`。その記録と子の記録を消す。`id` が無ければすべて。
        Clear = "clear",
    }
    "状態"
}

name_enum! {
    /// `kind` の値。仕様で、知らない値は無いものとして扱う。
    pub enum Kind {
        /// `permission`。許可を待っている。
        Permission = "permission",
        /// `question`。質問への答えを待っている。
        Question = "question",
        /// `auth`。認証を待っている。
        Auth = "auth",
    }
    "待っている理由"
}

impl State {
    /// 新しいシェルのプロンプト（OSC 133 の `A`）が始まったときと、端末につながるプロセスが終わったときに、この状態の
    /// 記録を消すか。
    ///
    /// 仕様は [`State::Idle`] の記録を消すかを端末に任せるので、`drop_idle` で受け取る。[`State::Clear`] は記録の
    /// 状態ではないので、いつも偽。
    pub const fn is_dropped_at_prompt(self, drop_idle: bool) -> bool {
        match self {
            Self::Working | Self::Blocked => true,
            Self::Idle => drop_idle,
            Self::Done | Self::Error | Self::Clear => false,
        }
    }
}

/// 記録 `id` の祖先の id を、近いものから順に返す。最後は根の記録（空の id）で、根の記録に祖先は無い。
///
/// 記録があるとは限らない（仕様で、親の記録は無くてもよい）。
pub fn ancestors(id: &str) -> impl Iterator<Item = &str> {
    let parent = |id: &str| match id.rsplit_once(char::from(ID_SEGMENT_SEPARATOR)) {
        Some((parent, _)) => Some(parent.len()),
        None => (!id.is_empty()).then_some(0),
    };
    core::iter::successors(Some(id), move |id| id.get(..parent(id)?)).skip(1)
}

/// プログラムが端末に送るもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a, T> {
    /// 問い合わせ（`OSC 7501 ; ? ST`）。
    Query,

    /// 報告。
    Report(Report<'a, T>),
}

/// 報告 1 つ。`T` は、base64 を戻した字の型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report<'a, T> {
    /// 記録の id。`None` は、[`State::Clear`] ではすべての記録、ほかの状態では根の記録を指す。
    pub id: Option<&'a str>,

    /// 状態。
    pub state: State,

    /// 待っている理由。[`State::Blocked`] のときだけ。
    pub kind: Option<Kind>,

    /// 進み具合（0〜[`MAX_PROGRESS`]）。[`State::Working`] と [`State::Blocked`] のときだけ。
    pub progress: Option<u8>,

    /// プログラムの識別子。
    pub app: Option<&'a str>,

    /// 短い名前。
    pub title: Option<T>,

    /// 1 行の説明。
    pub message: Option<T>,
}

impl<'a, T: AsRef<str>> Request<'a, T> {
    /// OSC の中身（番号の `7501` から終わりの前まで）を読む。番号は確かめない。`;` が無いものと、仕様が捨てると決めて
    /// いる報告は `None`。
    ///
    /// 仕様の形でない項目（`=` が無い・キーが英小文字でない・値に使えない字がある）と、知らないキーは読み飛ばす。
    /// 同じキーは最後のものを使う。次の報告は、全体を捨てる。
    ///
    /// - 列全体が [`MAX_SEQUENCE_BYTES`] を超える。
    /// - 使わないもの（同じキーが後にもう 1 つあるもの）も含めて、上限を超える項目か、読めない `title`・`msg`
    ///   （base64 の UTF-8 でない・制御文字を含む）がある。
    /// - 使う `id` が仕様の形でない。根の記録として扱うと、根の記録を書き換えてしまう。
    /// - `state` が無いか、知らない値。
    ///
    /// `read_integer` は 10 進の整数を読み、`decode` は base64（詰め物は省いてよい）の UTF-8 を戻す。どちらも、
    /// 読めなければ `None` を返す。`decode` には、base64 のままの長さを確かめた値だけを渡す。
    pub fn read(
        data: &'a [u8],
        terminator: OscTerminator,
        read_integer: impl Fn(&str) -> Option<u32>,
        decode: impl Fn(&str) -> Option<T>,
    ) -> Option<Self> {
        if INTRODUCER_BYTES + data.len() + terminator.bytes().len() > MAX_SEQUENCE_BYTES {
            return None;
        }
        let body = split_osc(data).1?;
        if body == [QUERY] {
            return Some(Self::Query);
        }
        let text = |value: &str, max_encoded: usize, max_decoded: usize| {
            let text = (value.len() <= max_encoded).then(|| decode(value))??;
            let decoded = text.as_ref();
            (decoded.len() <= max_decoded && !decoded.chars().any(char::is_control)).then_some(text)
        };
        let mut state = None;
        let mut id = None;
        let mut kind = None;
        let mut progress = None;
        let mut app = None;
        let mut title = None;
        let mut message = None;
        for item in body.split(|&byte| byte == KEY_SEPARATOR) {
            let mut parts = item.splitn(2, |&byte| byte == KEY_VALUE_SEPARATOR);
            let (Some(key), Some(value)) = (parts.next(), parts.next()) else {
                continue;
            };
            let (key, value) = (key.trim_ascii(), value.trim_ascii());
            if key.is_empty() || !key.iter().all(u8::is_ascii_lowercase) {
                continue;
            }
            let value = value
                .iter()
                .copied()
                .all(is_value_byte)
                .then(|| core::str::from_utf8(value).ok())
                .flatten();
            let Some(value) = value else {
                if key == Key::Id.name().as_bytes() {
                    id = Some(Err(()));
                }
                continue;
            };
            if key.len() > MAX_KEY_BYTES {
                return None;
            }
            match Key::try_from(key) {
                Ok(Key::State) => state = State::try_from(value.as_bytes()).ok(),
                Ok(Key::Id) => {
                    if !id_fits(value) {
                        return None;
                    }
                    id = Some(is_id(value).then_some(value).ok_or(()));
                }
                Ok(Key::Kind) => kind = Kind::try_from(value.as_bytes()).ok(),
                Ok(Key::Progress) => {
                    progress = read_integer(value)
                        .filter(|&progress| progress <= MAX_PROGRESS)
                        .and_then(|progress| u8::try_from(progress).ok());
                }
                Ok(Key::App) => {
                    if value.len() > MAX_APP_BYTES {
                        return None;
                    }
                    app = is_segment(value).then_some(value);
                }
                Ok(Key::Title) => {
                    title = Some(text(
                        value,
                        MAX_TITLE_ENCODED_BYTES,
                        MAX_TITLE_DECODED_BYTES,
                    )?);
                }
                Ok(Key::Message) => {
                    message = Some(text(
                        value,
                        MAX_MESSAGE_ENCODED_BYTES,
                        MAX_MESSAGE_DECODED_BYTES,
                    )?);
                }
                Err(_) => {}
            }
        }
        let state = state?;
        let blocked = state == State::Blocked;
        let running = blocked || state == State::Working;
        Some(Self::Report(Report {
            id: id.transpose().ok()?,
            state,
            kind: kind.filter(|_| blocked),
            progress: progress.filter(|_| running),
            app,
            title,
            message,
        }))
    }
}

/// OSC の始まり（`ESC ]`）の長さ。
const INTRODUCER_BYTES: usize = 2;

fn id_fits(id: &str) -> bool {
    let segments = || id.split(char::from(ID_SEGMENT_SEPARATOR));
    id.len() <= MAX_ID_BYTES
        && segments().count() <= MAX_ID_DEPTH
        && segments().all(|segment| segment.len() <= MAX_ID_SEGMENT_BYTES)
}

fn is_id(id: &str) -> bool {
    id.split(char::from(ID_SEGMENT_SEPARATOR)).all(is_segment)
}

fn is_segment(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(is_segment_byte)
}

/// 問い合わせへの返答（`OSC 7501 ; ? : states=… : kinds=… ST`）。`states` と `kinds` は省いてよい。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryReply<'a> {
    /// 受け付ける状態。[`State::Clear`] は入れない。省くと、[`State::Clear`] を除く改訂 0.4 の状態すべてを表す。
    pub states: Option<&'a [State]>,

    /// 受け付ける、待っている理由。省くと、改訂 0.4 の [`Kind`] すべてを表す。
    pub kinds: Option<&'a [Kind]>,

    /// OSC の終わり。
    pub terminator: OscTerminator,
}

impl WriteSequence for QueryReply<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        write_osc(
            out,
            OperatingSystemCommand::ProgramStatus,
            self.terminator,
            |out| {
                out.extend([QUERY]);
                if let Some(states) = self.states {
                    write_list(out, ReplyKey::States, states.iter().map(|s| s.name()));
                }
                if let Some(kinds) = self.kinds {
                    write_list(out, ReplyKey::Kinds, kinds.iter().map(|k| k.name()));
                }
            },
        );
    }
}

/// 返答の `: キー=語,語,…` を書く。
fn write_list(out: &mut impl Extend<u8>, key: ReplyKey, names: impl Iterator<Item = &'static str>) {
    out.extend([KEY_SEPARATOR]);
    out.extend(key.name().bytes());
    out.extend([KEY_VALUE_SEPARATOR]);
    for (i, name) in names.enumerate() {
        if i > 0 {
            out.extend([LIST_SEPARATOR]);
        }
        out.extend(name.bytes());
    }
}

/// `progress` の最大。
pub const MAX_PROGRESS: u32 = 100;

/// 列全体（`OSC` から ST まで）のバイト数の上限。
pub const MAX_SEQUENCE_BYTES: usize = 4096;
/// キーのバイト数の上限。
pub const MAX_KEY_BYTES: usize = 16;
/// `msg` のバイト数の上限（base64 にした後）。
pub const MAX_MESSAGE_ENCODED_BYTES: usize = 2732;
/// `msg` のバイト数の上限（base64 を戻した後）。
pub const MAX_MESSAGE_DECODED_BYTES: usize = 2048;
/// `title` のバイト数の上限（base64 にした後）。
pub const MAX_TITLE_ENCODED_BYTES: usize = 256;
/// `title` のバイト数の上限（base64 を戻した後）。
pub const MAX_TITLE_DECODED_BYTES: usize = 192;
/// `app` のバイト数の上限。
pub const MAX_APP_BYTES: usize = 32;
/// `id` 全体のバイト数の上限。
pub const MAX_ID_BYTES: usize = 128;
/// `id` の部分 1 つのバイト数の上限（部分は 1 字以上）。
pub const MAX_ID_SEGMENT_BYTES: usize = 32;
/// `id` の部分の数（深さ）の上限。
pub const MAX_ID_DEPTH: usize = 8;
/// 端末ごとの記録の数の上限。あふれたら、最後に変わったのが一番古い記録を消す。
pub const MAX_RECORDS: usize = 256;
/// 端末が持たなければならない記録の数の下限。
pub const MIN_RECORDS: usize = 64;

/// 値に使える字か。英字・数字と `_`・`.`・`,`・`+`・`/`・`=`・`-`（`:` と `;` を含まない）。
pub const fn is_value_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b',' | b'+' | b'/' | b'=' | b'-')
}

/// `id` の部分と `app` に使える字か。英字・数字と `_`・`.`・`+`・`-`。
pub const fn is_segment_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'+' | b'-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_names;
    use crate::test_support::check_numbers;

    #[test]
    fn osc_numbers() {
        let numbers = [7501];
        check_numbers::<OperatingSystemCommand>(&numbers);
    }

    #[test]
    fn names_match_the_fixed_lists() {
        check_names(
            &["state", "id", "kind", "progress", "app", "title", "msg"],
            &["status", "message", "application"],
            |b| Key::try_from(b).map(Key::name),
        );
        check_names(&["states", "kinds"], &["state", "kind", "apps"], |b| {
            ReplyKey::try_from(b).map(ReplyKey::name)
        });
        check_names(
            &["idle", "working", "done", "blocked", "error", "clear"],
            &["running", "finished", "waiting"],
            |b| State::try_from(b).map(State::name),
        );
        check_names(
            &["permission", "question", "auth"],
            &["authentication", "approval", "prompt"],
            |b| Kind::try_from(b).map(Kind::name),
        );
    }

    /// base64 の代わりに、テストで使う値だけを戻す。
    fn decode(value: &str) -> Option<&'static str> {
        match value {
            "dA" => Some("t"),
            "bQ" => Some("m"),
            "Cg" => Some("\n"),
            _ => None,
        }
    }

    fn read(body: &str) -> Option<Request<'static, &'static str>> {
        let data = std::format!("7501;{body}").leak();
        Request::read(
            data.as_bytes(),
            OscTerminator::Bel,
            |n| n.parse().ok(),
            decode,
        )
    }

    fn report(state: State) -> Report<'static, &'static str> {
        Report {
            id: None,
            state,
            kind: None,
            progress: None,
            app: None,
            title: None,
            message: None,
        }
    }

    #[test]
    fn requests_are_read() {
        let idle = report(State::Idle);
        let done = report(State::Done);
        for (body, expected) in [
            ("?", Request::Query),
            ("state=idle", Request::Report(idle)),
            (
                "id=a/b:state=blocked:kind=auth:progress=100:app=x.y:title=dA:msg=bQ",
                Request::Report(Report {
                    id: Some("a/b"),
                    state: State::Blocked,
                    kind: Some(Kind::Auth),
                    progress: Some(100),
                    app: Some("x.y"),
                    title: Some("t"),
                    message: Some("m"),
                }),
            ),
            // kind は blocked のときだけ、progress は working・blocked のときだけ使う
            (
                "state=working:kind=auth:progress=5",
                Request::Report(Report {
                    progress: Some(5),
                    ..report(State::Working)
                }),
            ),
            ("state=done:kind=auth:progress=5", Request::Report(done)),
            // 使えない kind・progress・app は無いものとして扱う
            (
                "state=blocked:kind=nope:progress=101:app=a,b",
                Request::Report(report(State::Blocked)),
            ),
            // 仕様の形でない項目と知らないキーは読み飛ばす。同じキーは最後が勝ち、前後の空白は除く
            (
                "state=done: state = idle :x:Kind=auth:=1",
                Request::Report(idle),
            ),
            (
                "state=idle:title=!:abcdefghijklmnop=1",
                Request::Report(idle),
            ),
            ("state=idle:abcdefghijklmnopq=!", Request::Report(idle)),
            // 使うのは最後の id だけ
            (
                "id=a!b:id=a//b:id=c:state=clear",
                Request::Report(Report {
                    id: Some("c"),
                    ..report(State::Clear)
                }),
            ),
        ] {
            assert_eq!(read(body), Some(expected), "{body}");
        }
        // UTF-8 でないバイトがあっても、読み飛ばすのはその項目だけ
        assert_eq!(
            Request::read(
                b"7501;state=idle:x=\xff",
                OscTerminator::Bel,
                |_| None,
                decode
            ),
            Some(Request::Report(idle))
        );
    }

    #[test]
    fn reports_outside_the_rules_are_discarded() {
        for body in [
            "",
            "??",
            " ? ",
            "id=a",
            "state=nope",
            "state=Idle",
            "state=idle:state=nope",
            "state=idle:id=",
            "state=idle:id=a//b",
            "state=idle:id=/a",
            "state=idle:id=a/",
            "id=c:id=a!b:state=idle",
            "state=idle:title=zz",
            "state=idle:msg=Cg",
            "state=clear:msg=Cg",
            "state=idle:abcdefghijklmnopq=1",
            // 使わない方の値も確かめる
            "state=idle:title=Cg:title=dA",
            "state=idle:app=abcdefghijklmnopqrstuvwxyzabcdefg:app=a",
            "state=idle:id=a/b/c/d/e/f/g/h/i:id=a",
        ] {
            assert_eq!(read(body), None, "{body}");
        }
    }

    #[test]
    fn limits() {
        use std::{format, string::String};
        let accepted = |body: String, decoded_len: usize| {
            let data = format!("7501;{body}");
            Request::read(
                data.as_bytes(),
                OscTerminator::Bel,
                |_| None,
                |_| Some("a".repeat(decoded_len)),
            )
            .is_some()
        };
        for (key, encoded, decoded) in [("title", 256, 192), ("msg", 2732, 2048)] {
            let body = |n: usize| format!("state=done:{key}={}", "a".repeat(n));
            assert!(accepted(body(encoded), decoded), "{key}");
            assert!(!accepted(body(encoded + 1), decoded), "{key}");
            assert!(!accepted(body(encoded), decoded + 1), "{key}");
        }
        // id は 128 バイト・部分 32 バイト・深さ 8 まで
        let long = "a".repeat(32);
        let id = |id: String| accepted(format!("state=done:id={id}"), 0);
        assert!(id(format!("{long}/{long}/{long}/{}", "a".repeat(29))));
        assert!(!id(format!("{long}/{long}/{long}/{}", "a".repeat(30))));
        assert!(!id(format!("{long}a")));
        assert!(id("a/b/c/d/e/f/g/h".into()));
        // 列全体は、始まり（`ESC ] 7501 ;`）と終わりを含めて 4096 バイトまで
        for (terminator, framing) in [(OscTerminator::Bel, 8), (OscTerminator::St, 9)] {
            let accepted = |len: usize| {
                let data = format!("7501;state=done:{}", "x".repeat(len - 11));
                Request::read(data.as_bytes(), terminator, |_| None, decode).is_some()
            };
            assert!(accepted(4096 - framing));
            assert!(!accepted(4096 - framing + 1));
        }
    }

    #[test]
    fn query_replies_are_written() {
        let reply = |states, kinds, terminator| {
            crate::test_support::written(|out| {
                QueryReply {
                    states,
                    kinds,
                    terminator,
                }
                .write(out)
            })
        };
        assert_eq!(
            reply(
                Some(&[State::Idle, State::Blocked]),
                Some(&[Kind::Permission, Kind::Question, Kind::Auth]),
                OscTerminator::Bel,
            ),
            b"\x1b]7501;?:states=idle,blocked:kinds=permission,question,auth\x07"
        );
        assert_eq!(
            reply(None, Some(&[Kind::Auth]), OscTerminator::St),
            b"\x1b]7501;?:kinds=auth\x1b\\"
        );
        assert_eq!(reply(None, None, OscTerminator::Bel), b"\x1b]7501;?\x07");
    }

    #[test]
    fn spec_constants() {
        assert_eq!(KEY_SEPARATOR, b':');
        assert_eq!(KEY_VALUE_SEPARATOR, b'=');
        assert_eq!(ID_SEGMENT_SEPARATOR, b'/');
        assert_eq!(LIST_SEPARATOR, b',');
        assert_eq!(QUERY, b'?');
        assert_eq!(MAX_PROGRESS, 100);
        assert_eq!(MAX_SEQUENCE_BYTES, 4096);
        assert_eq!(MAX_KEY_BYTES, 16);
        assert_eq!(MAX_MESSAGE_ENCODED_BYTES, 2732);
        assert_eq!(MAX_MESSAGE_DECODED_BYTES, 2048);
        assert_eq!(MAX_TITLE_ENCODED_BYTES, 256);
        assert_eq!(MAX_TITLE_DECODED_BYTES, 192);
        assert_eq!(MAX_APP_BYTES, 32);
        assert_eq!(MAX_ID_BYTES, 128);
        assert_eq!(MAX_ID_SEGMENT_BYTES, 32);
        assert_eq!(MAX_ID_DEPTH, 8);
        assert_eq!(MAX_RECORDS, 256);
        assert_eq!(MIN_RECORDS, 64);
    }

    #[test]
    fn byte_predicates_match_literal_sets() {
        for b in 0..=u8::MAX {
            assert_eq!(
                is_value_byte(b),
                b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b),
                "{b}"
            );
            assert_eq!(
                is_segment_byte(b),
                b.is_ascii_alphanumeric() || b"_.+-".contains(&b),
                "{b}"
            );
        }
    }

    #[test]
    fn ancestors_end_at_the_root_record() {
        assert!(ancestors("a/bc/d").eq(["a/bc", "a", ""]));
        assert!(ancestors("a").eq([""]));
        assert_eq!(ancestors("").next(), None);
    }

    #[test]
    fn prompt_drops_unfinished_records() {
        for (state, dropped) in [
            (State::Working, true),
            (State::Blocked, true),
            (State::Done, false),
            (State::Error, false),
        ] {
            assert_eq!(state.is_dropped_at_prompt(true), dropped, "{state:?}");
            assert_eq!(state.is_dropped_at_prompt(false), dropped, "{state:?}");
        }
        assert!(State::Idle.is_dropped_at_prompt(true));
        assert!(!State::Idle.is_dropped_at_prompt(false));
    }
}
