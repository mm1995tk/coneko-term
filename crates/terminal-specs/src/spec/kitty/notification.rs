//! kitty のデスクトップの通知（kitty の文書「Desktop notifications」、
//! <https://sw.kovidgoyal.net/kitty/desktop-notifications/>）の値。
//!
//! 列は `OSC 99 ; メタデータ ; ペイロード ST`（[`super::OperatingSystemCommand::Notification`]）。メタデータは
//! `キー=値` を `:` で区切った並びで、2 つの `;` はメタデータが空でも省けない。返答も同じ形で、ボタンを
//! 押したとき・閉じたとき・問い合わせ（`p=?`・`p=alive`）に端末が送る。
//!
//! 省略時の値は doc コメントに書くだけで、値としては持たない。音の名前とアイコンの名前は、仕様が標準の名前を
//! 挙げるだけで、ほかの名前の扱いを端末に任せているので持たない。

use super::OperatingSystemCommand;
use crate::spec::ecma48::write_decimal;
use crate::spec::xterm::{write_osc, OscTerminator};

/// メタデータとペイロードの区切り。
pub const METADATA_END: u8 = b';';

/// メタデータの `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b':';

/// メタデータのキーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

/// 1 つの値に並べる語どうしの区切り（`a=report,focus`、問い合わせへの返答、`p=alive` への返答の ID の並び）。
pub const LIST_SEPARATOR: u8 = b',';

/// `p=buttons` のペイロードで、ボタンの名前どうしの区切り（U+2028 LINE SEPARATOR）。
pub const BUTTON_SEPARATOR: char = '\u{2028}';

byte_enum! {
    /// メタデータのキー。
    pub enum MetadataKey {
        /// `a`。押されたときの動き（[`Action`] を `,` で並べる）。省略は `focus`。
        Actions = b'a',
        /// `c`。閉じたことを知らせるか（[`CloseReport`]）。省略は 0。
        CloseReport = b'c',
        /// `d`。分けて送った通知の最後の塊か（[`Done`]）。省略は 1。
        Done = b'd',
        /// `e`。ペイロードの書き方（[`Encoding`]）。省略は 0。
        Encoding = b'e',
        /// `f`。送ったアプリの名前（base64 の UTF-8）。
        ApplicationName = b'f',
        /// `g`。アイコンのデータを使い回すための識別子。
        IconCacheId = b'g',
        /// `i`。通知の識別子（字は [`is_identifier_byte`]）。
        Identifier = b'i',
        /// `n`。アイコンの名前（base64 の UTF-8）。何度でも書ける。
        IconName = b'n',
        /// `o`。いつ見せるか（[`Occasion`]）。省略は `always`。
        Occasion = b'o',
        /// `p`。ペイロードの種類（[`PayloadType`]）。省略は `title`。
        PayloadType = b'p',
        /// `s`。音の名前（base64）。省略は `system`。
        Sound = b's',
        /// `t`。通知の種類（base64 の UTF-8）。何度でも書ける。
        Type = b't',
        /// `u`。急ぎ具合（[`Urgency`]）。省略は 1。
        Urgency = b'u',
        /// `w`。自動で閉じるまでのミリ秒（[`MIN_TIMEOUT`] 以上）。省略は [`TIMEOUT_SYSTEM`]。
        Timeout = b'w',
    }
}

name_enum! {
    /// `p` の値。ペイロードの種類。仕様で、知らない種類は無視する。
    pub enum PayloadType {
        /// `title`。題名。
        Title = "title",
        /// `body`。本文。
        Body = "body",
        /// `close`。通知を閉じる。閉じたことの返答にも使う。
        Close = "close",
        /// `icon`。アイコンの画像。
        Icon = "icon",
        /// `?`。対応を問い合わせる。
        Query = "?",
        /// `alive`。まだ開いている通知を問い合わせる。
        Alive = "alive",
        /// `buttons`。ボタンの名前（[`BUTTON_SEPARATOR`] で区切る）。
        Buttons = "buttons",
    }
    "ペイロードの種類"
}

name_enum! {
    /// `a` に並べる動き。前に [`ACTION_DISABLE`] を付けると、その動きをしない。
    pub enum Action {
        /// `report`。押されたことをアプリへ返す。
        Report = "report",
        /// `focus`。通知を出した窓にフォーカスを移す。
        Focus = "focus",
    }
    "動き"
}

/// `a` の動きの前に付けて、その動きをしないことを表す字。
pub const ACTION_DISABLE: u8 = b'-';

name_enum! {
    /// `o` の値。いつ見せるか。
    pub enum Occasion {
        /// `always`。いつでも。
        Always = "always",
        /// `unfocused`。窓がキーボードのフォーカスを持たないときだけ。
        Unfocused = "unfocused",
        /// `invisible`。窓がフォーカスを持たず、見えてもいないときだけ。
        Invisible = "invisible",
    }
    "見せる時"
}

number_enum! {
    /// `u` の値。急ぎ具合。
    pub enum Urgency {
        /// 0。低い。
        Low = 0,
        /// 1。ふつう。
        Normal = 1,
        /// 2。重大。
        Critical = 2,
    }
}

number_enum! {
    /// `e` の値。ペイロードの書き方。
    pub enum Encoding {
        /// 0。そのまま（制御文字を含まない UTF-8）。
        Plain = 0,
        /// 1。base64 の UTF-8。
        Base64 = 1,
    }
}

number_enum! {
    /// `d` の値。分けて送った通知の最後の塊か。
    pub enum Done {
        /// 0。続きの塊がある。
        Incomplete = 0,
        /// 1。これで終わり。
        Complete = 1,
    }
}

number_enum! {
    /// `c` の値。閉じたことをアプリへ知らせるか。
    pub enum CloseReport {
        /// 0。知らせない。
        Off = 0,
        /// 1。知らせる。
        On = 1,
    }
}

/// `w` の最小。
pub const MIN_TIMEOUT: i32 = -1;

/// `w` の値で、閉じるまでの時間を OS に任せることを表すもの。
pub const TIMEOUT_SYSTEM: i32 = -1;

/// `w` の値で、自動で閉じないことを表すもの（できる範囲で）。
pub const TIMEOUT_NEVER: i32 = 0;

/// 使ってはいけない識別子。`i` の無い通知が押されたときの返答に、端末が使う。
pub const RESERVED_IDENTIFIER: &str = "0";

/// 閉じたことを OS が知らせない環境で、`p=close` の返答のペイロードに書く語。
pub const UNTRACKED: &str = "untracked";

/// 1 つの列のペイロードのバイト数の上限（base64 にする前）。
pub const MAX_PAYLOAD_DECODED_BYTES: usize = 2048;

/// 1 つの列のペイロードのバイト数の上限（base64 にした後）。
pub const MAX_PAYLOAD_ENCODED_BYTES: usize = 4096;

impl<'a> TryFrom<&'a str> for MetadataKey {
    type Error = &'a str;

    /// メタデータに書かれたキーを読む。定義にないキーなら元の文字列を返す。仕様で、知らないキーは無視する。
    fn try_from(key: &'a str) -> Result<Self, Self::Error> {
        match key.as_bytes() {
            &[byte] => Self::try_from(byte).map_err(|_| key),
            _ => Err(key),
        }
    }
}

/// メタデータの項目 1 つを、キーに合わせて読んだもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metadata<'a> {
    /// `a`。書かれたままの値で、[`actions`] で読む。
    Actions(&'a str),

    /// `c`。
    CloseReport(CloseReport),

    /// `d`。
    Done(Done),

    /// `e`。
    Encoding(Encoding),

    /// `f`。base64 のまま。
    ApplicationName(&'a str),

    /// `g`。
    IconCacheId(&'a str),

    /// `i`。
    Identifier(&'a str),

    /// `n`。base64 のまま。
    IconName(&'a str),

    /// `o`。
    Occasion(Occasion),

    /// `p`。
    PayloadType(PayloadType),

    /// `s`。base64 のまま。
    Sound(&'a str),

    /// `t`。base64 のまま。
    Type(&'a str),

    /// `u`。
    Urgency(Urgency),

    /// `w`。書かれたままの値。数にするのは使う側で、使える数かは [`is_valid_timeout`] で分かる。
    Timeout(&'a str),
}

impl<'a> Metadata<'a> {
    /// 値をキーに合わせて読む。仕様に無い値なら `None`。
    ///
    /// 仕様に無い値があるときに、列ごと捨てるか、分かる所だけを使うかは、仕様が端末に任せている。使えない字のある
    /// 識別子も `None` にする。base64 の値と、`a` に並ぶ動きと、`w` の数は確かめない。
    pub fn new(key: MetadataKey, value: &'a str) -> Option<Self> {
        Some(match key {
            MetadataKey::Actions => Self::Actions(value),
            MetadataKey::CloseReport => {
                Self::CloseReport(CloseReport::try_from(digit(value)?).ok()?)
            }
            MetadataKey::Done => Self::Done(Done::try_from(digit(value)?).ok()?),
            MetadataKey::Encoding => Self::Encoding(Encoding::try_from(digit(value)?).ok()?),
            MetadataKey::ApplicationName => Self::ApplicationName(value),
            MetadataKey::IconCacheId => Self::IconCacheId(identifier(value)?),
            MetadataKey::Identifier => Self::Identifier(identifier(value)?),
            MetadataKey::IconName => Self::IconName(value),
            MetadataKey::Occasion => Self::Occasion(Occasion::try_from(value.as_bytes()).ok()?),
            MetadataKey::PayloadType => {
                Self::PayloadType(PayloadType::try_from(value.as_bytes()).ok()?)
            }
            MetadataKey::Sound => Self::Sound(value),
            MetadataKey::Type => Self::Type(value),
            MetadataKey::Urgency => Self::Urgency(Urgency::try_from(digit(value)?).ok()?),
            MetadataKey::Timeout => Self::Timeout(value),
        })
    }
}

/// 数字 1 つの値。
fn digit(value: &str) -> Option<u32> {
    let mut chars = value.chars();
    let digit = chars.next()?.to_digit(10)?;
    chars.next().is_none().then_some(digit)
}

fn identifier(value: &str) -> Option<&str> {
    is_identifier(value).then_some(value)
}

/// `a` の値に並ぶ動きを、書かれた順に読む。値の 2 つ目は、その動きをするか（[`ACTION_DISABLE`] が付いていなければ真）。
/// 仕様に無い動きは `None` になる。
pub fn actions(value: &str) -> impl Iterator<Item = Option<(Action, bool)>> + '_ {
    value.split(char::from(LIST_SEPARATOR)).map(|item| {
        let (name, enabled) = match item.strip_prefix(char::from(ACTION_DISABLE)) {
            Some(name) => (name, false),
            None => (item, true),
        };
        let action = Action::try_from(name.as_bytes()).ok()?;
        Some((action, enabled))
    })
}

/// `w` に書ける数（ミリ秒）か。
pub const fn is_valid_timeout(milliseconds: i64) -> bool {
    milliseconds >= MIN_TIMEOUT as i64
}

/// 識別子（`i`・`g`）に使える字（[`is_identifier_byte`]）だけか。空は真。
pub fn is_identifier(text: &str) -> bool {
    text.bytes().all(is_identifier_byte)
}

/// 識別子（`i`・`g`）に使える字か。英字・数字と `_`・`-`・`+`・`.`。端末は返答に書く前に、
/// これ以外の字を含む識別子を捨てるか、その字を取り除く。
pub const fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'+' | b'.')
}

/// 通知が押されたことの返答（`OSC 99 ; i=… ; ボタンの番号 ST`）を書く。
///
/// `id` は通知の識別子で、無ければ `None`（[`RESERVED_IDENTIFIER`] を書く）。`button` は押したボタンの番号
/// （1 始まり）で、通知そのものを押したなら `None`。
pub fn write_activated(
    out: &mut impl Extend<u8>,
    id: Option<&str>,
    button: Option<u32>,
    terminator: OscTerminator,
) {
    let id = id.unwrap_or(RESERVED_IDENTIFIER);
    write_reply(out, Some(id), None, terminator, |out| {
        if let Some(button) = button {
            write_decimal(out, button.into());
        }
    });
}

/// 閉じたことの返答（[`write_closed`]）で知らせること。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// 閉じられた。
    Reported,

    /// 閉じたことを OS が知らせないので、いつ閉じるか分からない（[`UNTRACKED`]）。
    Untracked,
}

/// 通知が閉じられたことの返答（`OSC 99 ; i=… : p=close ; ST`）を書く。
///
/// `id` は通知の識別子で、無ければ `None`（[`RESERVED_IDENTIFIER`] を書く）。
pub fn write_closed(
    out: &mut impl Extend<u8>,
    id: Option<&str>,
    closed: Closed,
    terminator: OscTerminator,
) {
    let id = id.unwrap_or(RESERVED_IDENTIFIER);
    write_reply(
        out,
        Some(id),
        Some(PayloadType::Close),
        terminator,
        |out| match closed {
            Closed::Reported => {}
            Closed::Untracked => out.extend(UNTRACKED.bytes()),
        },
    );
}

/// まだ開いている通知の問い合わせ（`p=alive`）への返答を書く。
///
/// `id` は問い合わせの識別子で、`None` なら `i` を書かない。`alive` は、まだ開いている通知の識別子。
pub fn write_alive_reply<'a>(
    out: &mut impl Extend<u8>,
    id: Option<&str>,
    alive: impl IntoIterator<Item = &'a str>,
    terminator: OscTerminator,
) {
    write_reply(out, id, Some(PayloadType::Alive), terminator, |out| {
        write_list(out, alive, |out, id| out.extend(id.bytes()));
    });
}

/// 対応の問い合わせ（`p=?`）への返答に書く、端末が対応していること。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Support<'a, S> {
    /// `a`。対応する動き。空なら書かない。
    pub actions: &'a [S],

    /// `c`。閉じたことを知らせられるか。
    pub close_report: bool,

    /// `o`。対応する、見せる時。空なら `always` を書く。
    pub occasions: &'a [S],

    /// `p`。対応するペイロードの種類。仕様で、少なくとも `title` を含めるので、無ければ先頭に足して書く。
    pub payload_types: &'a [S],

    /// `s`。対応する音の名前。空なら書かない。
    pub sounds: &'a [S],

    /// `u`。対応する急ぎ具合。空なら書かない。
    pub urgencies: &'a [u8],

    /// `w`。自動で閉じられるか。
    pub timeout: bool,

    /// 仕様がこの返答に定めていないキーと、その値の並び。値が空のキーは書かない。
    pub others: &'a [(MetadataKey, &'a [S])],
}

/// 対応の問い合わせ（`p=?`）への返答を書く。`id` は問い合わせの識別子で、`None` なら `i` を書かない。
pub fn write_support_reply<S: AsRef<str>>(
    out: &mut impl Extend<u8>,
    id: Option<&str>,
    support: &Support<'_, S>,
    terminator: OscTerminator,
) {
    write_reply(out, id, Some(PayloadType::Query), terminator, |out| {
        let keys = [
            (MetadataKey::Actions, Value::Names(support.actions)),
            (
                MetadataKey::CloseReport,
                Value::Supported(support.close_report),
            ),
            (MetadataKey::Occasion, Value::Occasions(support.occasions)),
            (
                MetadataKey::PayloadType,
                Value::PayloadTypes(support.payload_types),
            ),
            (MetadataKey::Sound, Value::Names(support.sounds)),
            (MetadataKey::Urgency, Value::Numbers(support.urgencies)),
            (MetadataKey::Timeout, Value::Supported(support.timeout)),
        ];
        let others = support
            .others
            .iter()
            .map(|&(key, names)| (key, Value::Names(names)));
        let written = keys
            .into_iter()
            .chain(others)
            .filter(|(_, value)| !value.is_omitted());
        for (i, (key, value)) in written.enumerate() {
            if i > 0 {
                out.extend([KEY_SEPARATOR]);
            }
            write_key(out, key);
            value.write(out);
        }
    });
}

/// 対応の問い合わせへの返答の、キー 1 つの値。
enum Value<'a, S> {
    /// 名前の並び。空ならキーごと書かない。
    Names(&'a [S]),

    /// 見せる時の並び。空なら `always`。
    Occasions(&'a [S]),

    /// ペイロードの種類の並び。`title` が無ければ足す。
    PayloadTypes(&'a [S]),

    /// 番号の並び。空ならキーごと書かない。
    Numbers(&'a [u8]),

    /// 対応していれば 1。いなければキーごと書かない。
    Supported(bool),
}

impl<S: AsRef<str>> Value<'_, S> {
    fn is_omitted(&self) -> bool {
        match self {
            Self::Names(names) => names.is_empty(),
            Self::Occasions(_) | Self::PayloadTypes(_) => false,
            Self::Numbers(numbers) => numbers.is_empty(),
            Self::Supported(supported) => !supported,
        }
    }

    fn write(&self, out: &mut impl Extend<u8>) {
        match self {
            Self::Occasions([]) => out.extend(Occasion::Always.name().bytes()),
            Self::Names(names) | Self::Occasions(names) => {
                write_list(out, *names, |out, name| out.extend(name.as_ref().bytes()));
            }
            Self::PayloadTypes(names) => {
                let title = PayloadType::Title.name();
                let names = names.iter().map(AsRef::as_ref);
                let missing = !names.clone().any(|name| name == title);
                write_list(
                    out,
                    missing.then_some(title).into_iter().chain(names),
                    |out, name| {
                        out.extend(name.bytes());
                    },
                );
            }
            Self::Numbers(numbers) => {
                write_list(out, *numbers, |out, &n| write_decimal(out, n.into()));
            }
            Self::Supported(supported) => out.extend([b'0' + u8::from(*supported)]),
        }
    }
}

/// 返答 1 つ（`OSC 99 ; i=… : p=… ; ペイロード ST`）を書く。
fn write_reply<O: Extend<u8>>(
    out: &mut O,
    id: Option<&str>,
    payload_type: Option<PayloadType>,
    terminator: OscTerminator,
    payload: impl FnOnce(&mut O),
) {
    write_osc(
        out,
        OperatingSystemCommand::Notification,
        terminator,
        |out| {
            if let Some(id) = id {
                write_key(out, MetadataKey::Identifier);
                out.extend(id.bytes());
            }
            if let Some(payload_type) = payload_type {
                if id.is_some() {
                    out.extend([KEY_SEPARATOR]);
                }
                write_key(out, MetadataKey::PayloadType);
                out.extend(payload_type.name().bytes());
            }
            out.extend([METADATA_END]);
            payload(out);
        },
    );
}

fn write_key(out: &mut impl Extend<u8>, key: MetadataKey) {
    out.extend([u8::from(key), KEY_VALUE_SEPARATOR]);
}

/// `items` を `,` で区切って書く。
fn write_list<O: Extend<u8>, T>(
    out: &mut O,
    items: impl IntoIterator<Item = T>,
    mut write: impl FnMut(&mut O, T),
) {
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            out.extend([LIST_SEPARATOR]);
        }
        write(out, item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_bytes;
    use crate::test_support::check_names;
    use crate::test_support::check_numbers;
    use crate::test_support::written;

    #[test]
    fn bytes_match_the_fixed_lists() {
        check_bytes::<MetadataKey>(b"acdefginopstuw");
    }

    #[test]
    fn numbers_match_the_fixed_lists() {
        check_numbers::<Urgency>(&[0, 1, 2]);
        check_numbers::<Encoding>(&[0, 1]);
        check_numbers::<Done>(&[0, 1]);
        check_numbers::<CloseReport>(&[0, 1]);
    }

    #[test]
    fn names_match_the_fixed_lists() {
        check_names(
            &["title", "body", "close", "icon", "?", "alive", "buttons"],
            &["query", "button", "message"],
            |b| PayloadType::try_from(b).map(PayloadType::name),
        );
        check_names(
            &["report", "focus"],
            &["activate", "none", "dismiss"],
            |b| Action::try_from(b).map(Action::name),
        );
        check_names(
            &["always", "unfocused", "invisible"],
            &["never", "focused", "visible"],
            |b| Occasion::try_from(b).map(Occasion::name),
        );
    }

    #[test]
    fn metadata_is_read_by_key() {
        let read = |key, value| Metadata::new(MetadataKey::try_from(key).unwrap(), value);
        for (key, value, expected) in [
            ("c", "1", Some(Metadata::CloseReport(CloseReport::On))),
            ("d", "0", Some(Metadata::Done(Done::Incomplete))),
            ("d", "2", None),
            ("e", "01", None),
            ("g", "a-b_c+d.9", Some(Metadata::IconCacheId("a-b_c+d.9"))),
            ("i", "a b", None),
            ("o", "never", None),
            ("p", "?", Some(Metadata::PayloadType(PayloadType::Query))),
            ("u", "2", Some(Metadata::Urgency(Urgency::Critical))),
            ("u", "3", None),
            ("u", "", None),
        ] {
            assert_eq!(read(key, value), expected, "{key}={value}");
        }
        assert_eq!(MetadataKey::try_from("ii"), Err("ii"));
        assert_eq!(MetadataKey::try_from("z"), Err("z"));
    }

    #[test]
    fn actions_can_be_disabled() {
        assert!(actions("report,-focus,zzz,").eq([
            Some((Action::Report, true)),
            Some((Action::Focus, false)),
            None,
            None,
        ]));
    }

    #[test]
    fn event_replies_are_written() {
        const ST: OscTerminator = OscTerminator::St;
        for (written, expected) in [
            (
                written(|out| write_activated(out, Some("a"), None, ST)),
                &b"\x1b]99;i=a;\x1b\\"[..],
            ),
            (
                written(|out| write_activated(out, None, Some(2), ST)),
                b"\x1b]99;i=0;2\x1b\\",
            ),
            (
                written(|out| write_closed(out, Some("a"), Closed::Reported, ST)),
                b"\x1b]99;i=a:p=close;\x1b\\",
            ),
            (
                written(|out| write_closed(out, None, Closed::Untracked, ST)),
                b"\x1b]99;i=0:p=close;untracked\x1b\\",
            ),
            (
                written(|out| write_alive_reply(out, Some("a"), ["b", "c"], ST)),
                b"\x1b]99;i=a:p=alive;b,c\x1b\\",
            ),
            (
                written(|out| write_alive_reply(out, None, [], ST)),
                b"\x1b]99;p=alive;\x1b\\",
            ),
        ] {
            assert_eq!(written, expected);
        }
    }

    #[test]
    fn support_replies_are_written() {
        let none = Support::<&str> {
            actions: &[],
            close_report: false,
            occasions: &[],
            payload_types: &[],
            sounds: &[],
            urgencies: &[],
            timeout: false,
            others: &[],
        };
        let all = Support {
            actions: &["report", "focus"],
            close_report: true,
            occasions: &["always", "unfocused"],
            payload_types: &["title", "?"],
            sounds: &["system"],
            urgencies: &[0, 2],
            timeout: true,
            others: &[(MetadataKey::Type, &["im"]), (MetadataKey::IconName, &[])],
        };
        for (id, support, expected) in [
            (None, none, &b"\x1b]99;p=?;o=always:p=title\x1b\\"[..]),
            (
                None,
                Support { payload_types: &["body"], ..none },
                b"\x1b]99;p=?;o=always:p=title,body\x1b\\",
            ),
            (
                Some("q"),
                all,
                b"\x1b]99;i=q:p=?;a=report,focus:c=1:o=always,unfocused:p=title,?:s=system:u=0,2:w=1:t=im\x1b\\",
            ),
        ] {
            assert_eq!(
                written(|out| write_support_reply(out, id, &support, OscTerminator::St)),
                expected
            );
        }
    }

    #[test]
    fn spec_constants() {
        assert_eq!(METADATA_END, b';');
        assert_eq!(KEY_SEPARATOR, b':');
        assert_eq!(KEY_VALUE_SEPARATOR, b'=');
        assert_eq!(LIST_SEPARATOR, b',');
        assert_eq!(BUTTON_SEPARATOR, '\u{2028}');
        assert_eq!(ACTION_DISABLE, b'-');
        assert_eq!(MIN_TIMEOUT, -1);
        assert_eq!(TIMEOUT_SYSTEM, -1);
        assert_eq!(TIMEOUT_NEVER, 0);
        assert_eq!(RESERVED_IDENTIFIER, "0");
        assert_eq!(UNTRACKED, "untracked");
        assert_eq!(MAX_PAYLOAD_DECODED_BYTES, 2048);
        assert_eq!(MAX_PAYLOAD_ENCODED_BYTES, 4096);
    }

    #[test]
    fn byte_predicates_match_literal_sets() {
        for b in 0..=u8::MAX {
            assert_eq!(
                is_identifier_byte(b),
                b.is_ascii_alphanumeric() || b"_-+.".contains(&b),
                "{b}"
            );
        }
    }
}
