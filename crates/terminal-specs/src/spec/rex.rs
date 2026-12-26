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

use crate::spec::xterm::{write_osc, OscTerminator};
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
}
