//! OSC 72 の受け取ったパケット 1 つの読み取り（メタデータ・ドロップの頼み）と、ペイロード（MIME の種類の並び・
//! 誤り・base64）の読み方。
//!
//! ここは、1 つの OSC を読んで値にすること（[`Command::packet`]）と、ペイロードを読むこと（[`mime_types`]・
//! [`error_payload`]）だけをする。分けて送られたペイロード（`m=1`）の組み立ては共通側（[`super`]）がする。
//!
//! # 数と語の読み方
//!
//! - `i`・`o`・`x`・`y`・`X`・`Y`: 10 進の整数（先頭の `-` を 1 つ受ける。`+` は受けない）。
//!   符号付きと符号無しのどちらの 32 ビットにも収まらなければパケットを読まない。`i` は負でも読まない。
//! - `m`: 1 なら続きあり。ほかの値と読めない値は、全部続きなし。
//! - `t`: ちょうど 1 字。0 字か 2 字以上ならパケットを読まない。知らない字もそのまま持つ。
//! - 同じキーが何度もあれば後のものを読み、`=` の無い項目と知らないキーは読み飛ばす。

use terminal_specs::spec::kitty::dnd::{
    is_integer, MetadataKey, More, ACCEPT_MACHINE_ID_X, CANCEL_DRAG_Y, ERROR_SEPARATOR,
    ERROR_UNKNOWN, KEY_SEPARATOR, KEY_VALUE_SEPARATOR, MIME_SEPARATOR, START_DRAG_X, URI_LIST_MIME,
};
use terminal_specs::spec::kitty::{metadata_pairs, OperatingSystemCommand as KittyOsc};

use super::{
    DndOperation, DndOperations, DropRequestKind, EventType, OfferSwitch, RejectedRequest,
};
use crate::support::base64::{self, Base64Decoder, ByteSink, Padding};
use crate::support::decimal;
use crate::support::utf8::Utf8Check;
use crate::vt::osc;
use crate::vt::osc::Terminator;

/// ドラッグとドロップの OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        u32::from(KittyOsc::DragAndDrop)
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        osc::split(self.data).1.unwrap_or_default()
    }

    /// OSC の終わり。
    #[cfg(test)]
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// 中身を読む。Ps の後に `;` が無い、メタデータが UTF-8 でない、数が読めない（32 ビットに収まらない・`i` が
    /// 負）、`t` が 1 字でないものは `None`。
    pub fn packet(self) -> Option<Packet<'a>> {
        let (meta, payload) = osc::split(osc::split(self.data).1?);
        Some(Packet {
            meta: Meta::parse(std::str::from_utf8(meta).ok()?)?,
            payload: payload.unwrap_or_default(),
        })
    }

    /// 読めないパケット（[`Command::packet`] が `None`）の、分けて送られるパケットのつなぎに要るところだけを読む。
    /// Ps の後に `;` が無ければ `None`。
    pub fn unreadable(self) -> Option<Unreadable> {
        let (meta, _) = osc::split(osc::split(self.data).1?);
        let mut packet = Unreadable::default();
        for kv in meta.split(|&b| b == KEY_SEPARATOR) {
            let [key, KEY_VALUE_SEPARATOR, value @ ..] = kv else {
                continue;
            };
            match MetadataKey::try_from(*key) {
                Ok(MetadataKey::EventType) => packet.kind_given = true,
                Ok(MetadataKey::More) => {
                    packet.more = std::str::from_utf8(value).is_ok_and(remaining);
                }
                _ => {}
            }
        }
        Some(packet)
    }
}

/// 読めないパケットについて、分けて送られるパケットのつなぎに要ること（[`Command::unreadable`]）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unreadable {
    /// `t` が書いてあったか。
    pub kind_given: bool,
    /// `m` が 1（続きの塊がある）。
    pub more: bool,
}

/// `m` の値が、続きの塊があることを表すか。
fn remaining(value: &str) -> bool {
    decimal::unsigned(value).and_then(|n| More::try_from(n).ok()) == Some(More::Remaining)
}

/// 1 つのパケットのメタデータ。`o`・`x`・`y`・`X`・`Y` の意味は `t` ごとに違うので、数のまま持つ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meta {
    /// `t` の 1 字（省略は `a`）。知らない字もそのまま持つ（分けて送っている途中に別の `t` が来たかを見るため）。
    pub kind: char,
    /// `t` が書いてあったか（分けて送る続きのパケットは `t` を省いてよい）。
    pub kind_given: bool,
    /// `m` が 1（続きの塊がある）。
    pub more: bool,
    /// `i`（省略は 0）。
    pub id: u32,
    /// `o`。
    pub operation: Option<i64>,
    /// `x`。
    pub x: Option<i64>,
    /// `y`。
    pub y: Option<i64>,
    /// `X`。
    pub pixel_x: Option<i64>,
    /// `Y`。
    pub pixel_y: Option<i64>,
}

impl Meta {
    fn parse(meta: &str) -> Option<Meta> {
        let mut m = Meta {
            kind: u8::from(EventType::AcceptDrops) as char,
            kind_given: false,
            more: false,
            id: 0,
            operation: None,
            x: None,
            y: None,
            pixel_x: None,
            pixel_y: None,
        };
        for (k, v) in metadata_pairs(meta) {
            let Some(v) = v else { continue };
            let key = match k.as_bytes() {
                [b] => MetadataKey::try_from(*b).ok(),
                _ => None,
            };
            let int = || decimal::signed(v).filter(|&n| is_integer(n));
            match key {
                Some(MetadataKey::EventType) => {
                    let mut cs = v.chars();
                    m.kind = cs.next().filter(|_| cs.next().is_none())?;
                    m.kind_given = true;
                }
                Some(MetadataKey::More) => m.more = remaining(v),
                Some(MetadataKey::Id) => m.id = u32::try_from(int()?).ok()?,
                Some(MetadataKey::Operation) => m.operation = Some(int()?),
                Some(MetadataKey::X) => m.x = Some(int()?),
                Some(MetadataKey::Y) => m.y = Some(int()?),
                Some(MetadataKey::PixelX) => m.pixel_x = Some(int()?),
                Some(MetadataKey::PixelY) => m.pixel_y = Some(int()?),
                None => {}
            }
        }
        Some(m)
    }

    /// 返事に入れる `i`: このパケットのもの。無ければ、覚えているもの（`noted`）。
    pub fn reply_id(&self, noted: u32) -> u32 {
        if self.id == 0 {
            noted
        } else {
            self.id
        }
    }

    /// `t` を規格の値として読む。知らない字なら `None`。
    pub fn event_type(&self) -> Option<EventType> {
        EventType::try_from(u8::try_from(self.kind).ok()?).ok()
    }

    /// データを運ぶ出来事（`t=p`・`t=e`・`t=k`）か。分けて送る上限と、上限を超えたときにドラッグを止めるかが違う。
    pub fn carries_data(&self) -> bool {
        matches!(
            self.event_type(),
            Some(EventType::PresentData | EventType::OfferEvent | EventType::RemoteData)
        )
    }

    /// `t=a` で、ペイロードが機械の ID だけのパケットか（`x` が [`ACCEPT_MACHINE_ID_X`]）。
    pub fn is_machine_id(&self) -> bool {
        self.x == Some(ACCEPT_MACHINE_ID_X.into())
    }

    /// `t=o` の `x`。申し出の切り替えでなければ `None`。
    pub fn offer_switch(&self) -> Option<OfferSwitch> {
        OfferSwitch::try_from(u32::try_from(self.x?).ok()?).ok()
    }

    /// `o` をドロップの操作として読む（省略は 0）。知らない値なら `None`。
    pub fn drop_operation(&self) -> Option<Option<DndOperation>> {
        DndOperation::from_code(self.operation.unwrap_or(0))
    }

    /// `t=o` の `o` を申し出る操作として読む（省略は 0、読めない）。
    pub fn offered_operations(&self) -> Option<DndOperations> {
        u8::try_from(self.operation.unwrap_or(0))
            .ok()
            .and_then(DndOperations::from_bits)
    }

    /// `t=P` の `x` がドラッグを始める値（[`START_DRAG_X`]、省略は 0）か。
    pub fn starts_drag(&self) -> bool {
        self.x == Some(START_DRAG_X.into())
    }

    /// `t=E` の `y` がドラッグ全体をやめる値（[`CANCEL_DRAG_Y`]）か。
    pub fn cancels_drag(&self) -> bool {
        self.y == Some(CANCEL_DRAG_Y.into())
    }
}

/// OSC 72 のパケット 1 つ（`メタデータ ; ペイロード`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet<'a> {
    /// メタデータ。
    pub meta: Meta,
    /// ペイロード（base64 かテキストのまま）。
    pub payload: &'a [u8],
}

impl DropRequestKind {
    /// `t=r` のメタデータから頼みを組む。データの頼みでなく、ドロップの終わり（`x` も `Y` も無い）なら
    /// `None`。頼みとして組めなければ `Some(Err(…))`。
    pub(super) fn from_meta(meta: &Meta) -> Option<Result<DropRequestKind, RejectedRequest>> {
        if meta.x.is_none() && meta.pixel_y.is_none() {
            return None;
        }
        let positive = |n: Option<i64>| n.and_then(|n| u32::try_from(n).ok()).filter(|&n| n >= 1);
        let handle = meta.pixel_y.map(|h| u32::try_from(h).ok());
        let req = match (handle, meta.x, meta.y) {
            (Some(handle), None, _) => handle.map(|handle| DropRequestKind::DirClose { handle }),
            (Some(handle), Some(_), _) => handle
                .zip(positive(meta.x))
                .map(|(handle, index)| DropRequestKind::DirEntry { handle, index }),
            (None, Some(_), Some(_)) => positive(meta.x)
                .zip(positive(meta.y))
                .map(|(index, sub_index)| DropRequestKind::Entry { index, sub_index }),
            (None, Some(_), None) => positive(meta.x).map(|index| DropRequestKind::Data { index }),
            (None, None, _) => None,
        };
        Some(req.ok_or(RejectedRequest {
            x: meta.x,
            y: meta.y,
            pixel_y: meta.pixel_y,
        }))
    }
}

/// OSC の中身をドラッグとドロップの命令にする。Ps（最初の `;` の前）がちょうど `72` でなければ `None`
/// （`072` などは扱わない）。中身が読めない形でも `Some` を返す（[`Command::packet`] が `None`）。
#[inline]
pub(crate) fn from_osc(data: &[u8], terminator: Terminator) -> Option<Command<'_>> {
    let number = osc::number(osc::split(data).0)?;
    (KittyOsc::try_from(number) == Ok(KittyOsc::DragAndDrop))
        .then_some(Command { data, terminator })
}

// ---- ペイロード ----

/// ペイロードの MIME の種類の並び（[`MIME_SEPARATOR`] 1 字で区切る）。空なら種類は無い。UTF-8 でなければ `None`。
pub(super) fn mime_types(payload: &[u8]) -> Option<impl Iterator<Item = &str>> {
    let text = std::str::from_utf8(payload).ok()?;
    Some(
        (!text.is_empty())
            .then(|| text.split(char::from(MIME_SEPARATOR)))
            .into_iter()
            .flatten(),
    )
}

/// MIME の種類を、区切り（[`MIME_SEPARATOR`]）でつないだテキストにする。
pub(super) fn join_mime_types<'m>(mimes: impl IntoIterator<Item = &'m str>) -> String {
    let mut text = String::new();
    for (i, m) in mimes.into_iter().enumerate() {
        if i > 0 {
            text.push(MIME_SEPARATOR as char);
        }
        text.push_str(m);
    }
    text
}

/// `text/uri-list`（[`URI_LIST_MIME`]）か。
pub(super) fn is_uri_list(mime: &str) -> bool {
    mime == URI_LIST_MIME
}

/// 誤りのペイロード（`名前[:説明]`）を読む。名前は英大文字・数字・`_` だけを 32 字まで残し、空なら
/// [`ERROR_UNKNOWN`]。説明はそのまま返す（字の制限は呼ぶ側がする）。
pub(super) fn error_payload(payload: &[u8]) -> (String, String) {
    let text = String::from_utf8_lossy(payload);
    let (name, description) = text
        .split_once(ERROR_SEPARATOR as char)
        .unwrap_or((&text, ""));
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
        .take(32)
        .collect();
    let name = if name.is_empty() {
        ERROR_UNKNOWN.to_string()
    } else {
        name
    };
    (name, description.to_string())
}

/// ペイロードの base64（詰め物は省いてよい）を戻す。読めなければ `None`。
pub(super) fn decode(payload: &[u8]) -> Option<Vec<u8>> {
    base64::decode_unpadded(payload)
}

/// 分けて届くデータ（`t=p`・`t=e`・`t=k`）を、届くたびに戻すもの。結果は、全部をつなげて [`decode`] で戻したのと同じ。
/// `text` があれば（字のドラッグ画像）、戻したバイト列が UTF-8 かも、その続きから届くたびに確かめる。
pub(super) fn decoder(text: Option<Utf8Check>) -> Base64Decoder<Decoded> {
    Base64Decoder::with_sink(
        Padding::Optional,
        Decoded {
            bytes: Vec::new(),
            text,
        },
    )
}

/// 分けて届いたデータを戻したもの。
#[derive(Debug, Default)]
pub(super) struct Decoded {
    pub(super) bytes: Vec<u8>,
    /// 字のドラッグ画像なら、`bytes` を足すたびに進めた UTF-8 の確かめ。
    pub(super) text: Option<Utf8Check>,
}

impl ByteSink for Decoded {
    fn reserve(&mut self, n: usize) {
        self.bytes.reserve(n);
    }

    fn extend_from_slice(&mut self, src: &[u8]) {
        self.bytes.extend_from_slice(src);
        if let Some(t) = &mut self.text {
            t.push(src);
        }
    }
}

/// そろったパケットのペイロード。1 つのパケットならそのまま、分けて届いたデータは届くたびに戻したもの。
#[derive(Debug)]
pub(super) enum Payload<'a> {
    /// パケットのペイロードそのもの（base64 のまま、または文字）。
    Raw(&'a [u8]),
    /// 分けて届いたデータを戻したもの。base64 が読めなければ `None`。
    Decoded(Option<Decoded>),
}

impl Payload<'_> {
    /// 文字のペイロード。データを戻したものには文字が無いので空。
    pub(super) fn text(&self) -> &[u8] {
        match self {
            Payload::Raw(p) => p,
            Payload::Decoded(_) => &[],
        }
    }

    /// base64 を戻したデータ。読めなければ `None`。
    pub(super) fn decode(self) -> Option<Vec<u8>> {
        self.decode_checked().map(|d| d.bytes)
    }

    /// base64 を戻したデータと、分けて届いたなら、届くたびに進めた UTF-8 の確かめ。読めなければ `None`。
    pub(super) fn decode_checked(self) -> Option<Decoded> {
        match self {
            Payload::Raw(p) => decode(p).map(|bytes| Decoded { bytes, text: None }),
            Payload::Decoded(d) => d,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::read_osc;

    fn packet_of(data: &[u8]) -> Option<Packet<'_>> {
        from_osc(data, Terminator::St).expect("72").packet()
    }

    fn meta(data: &[u8]) -> Meta {
        packet_of(data).expect("読めるパケット").meta
    }

    #[test]
    fn numbers_and_semicolon() {
        let c = from_osc(b"72;t=q;x", Terminator::Bel).unwrap();
        assert_eq!(c.number(), 72);
        assert_eq!(c.text(), b"t=q;x");
        assert_eq!(c.data(), b"72;t=q;x");
        assert_eq!(c.terminator(), Terminator::Bel);
        for other in [&b"072;t=q"[..], b"71;t=q", b"", b"7"] {
            assert_eq!(from_osc(other, Terminator::St), None, "{other:?}");
        }
        // `;` が無ければ読まない。`72;` は `t` を省いた `t=a` の空のパケット
        assert_eq!(packet_of(b"72"), None);
        let p = packet_of(b"72;").unwrap();
        assert_eq!(p.meta.kind, 'a');
        assert!(!p.meta.kind_given);
        assert_eq!(p.payload, b"");
    }

    #[test]
    fn metadata_and_payload() {
        let p = packet_of(b"72;t=m:i=7:o=2:x=1:y=-2:X=30:Y=40:m=1;text/plain a;b").unwrap();
        assert_eq!(
            p.meta,
            Meta {
                kind: 'm',
                kind_given: true,
                more: true,
                id: 7,
                operation: Some(2),
                x: Some(1),
                y: Some(-2),
                pixel_x: Some(30),
                pixel_y: Some(40),
            }
        );
        assert_eq!(p.payload, b"text/plain a;b");
        assert_eq!(p.meta.event_type(), Some(EventType::DropMove));
    }

    #[test]
    fn numbers_are_32_bit_integers() {
        assert_eq!(meta(b"72;x=05").x, Some(5));
        assert_eq!(meta(b"72;y=-0").y, Some(0));
        // 読めない数・32 ビットに収まらない数・負の `i` は、パケットごと読まない
        for bad in [
            &b"72;x=a"[..],
            b"72;x=",
            b"72;x=4294967296",
            b"72;x=-2147483649",
            b"72;i=-1",
            b"72;o=1.5",
            b"72;x=+5",
        ] {
            assert_eq!(packet_of(bad), None, "{bad:?}");
        }
        assert_eq!(meta(b"72;x=-2147483648").x, Some(-2147483648));
        assert_eq!(meta(b"72;X=4294967295").pixel_x, Some(4294967295));
        assert_eq!(meta(b"72;i=4294967295").id, 4294967295);
    }

    #[test]
    fn only_one_means_more() {
        assert!(meta(b"72;m=1").more);
        assert!(meta(b"72;m=01").more);
        for not_more in [&b"72;m=2"[..], b"72;m=", b"72;m=+1", b"72;m=0", b"72;m=x"] {
            assert!(!meta(not_more).more, "{not_more:?}");
        }
        // 後のものを読む
        assert!(!meta(b"72;m=1:m=0").more);
    }

    #[test]
    fn kind_is_one_char() {
        assert_eq!(meta(b"72;t=z").kind, 'z');
        assert_eq!(meta(b"72;t=z").event_type(), None);
        assert_eq!(meta("72;t=日".as_bytes()).kind, '日');
        assert_eq!(packet_of(b"72;t=ab"), None);
        assert_eq!(packet_of(b"72;t="), None);
        assert_eq!(packet_of(b"72;t=a\xff"), None);
    }

    #[test]
    fn unknown_keys_and_items_without_equals_are_skipped() {
        let m = meta(b"72;t=r:zz=1:x:q=3:x=2");
        assert_eq!(m.kind, 'r');
        assert_eq!(m.x, Some(2));
        // 知らないキーの値は読まない（数でなくてよい）
        assert_eq!(meta(b"72;Z=abc").x, None);
    }

    #[test]
    fn meta_helpers() {
        assert!(meta(b"72;t=p").carries_data());
        assert!(meta(b"72;t=e").carries_data());
        assert!(meta(b"72;t=k").carries_data());
        assert!(!meta(b"72;t=a").carries_data());
        assert!(meta(b"72;t=a:x=1").is_machine_id());
        assert!(!meta(b"72;t=a:x=2").is_machine_id());
        assert_eq!(
            meta(b"72;t=o:x=1").offer_switch(),
            Some(OfferSwitch::Enable)
        );
        assert_eq!(
            meta(b"72;t=o:x=2").offer_switch(),
            Some(OfferSwitch::Disable)
        );
        assert_eq!(meta(b"72;t=o:x=3").offer_switch(), None);
        assert_eq!(meta(b"72;t=o").offer_switch(), None);
        assert_eq!(meta(b"72;t=m").drop_operation(), Some(None));
        assert_eq!(
            meta(b"72;t=m:o=2").drop_operation(),
            Some(Some(DndOperation::Move))
        );
        assert_eq!(meta(b"72;t=m:o=3").drop_operation(), None);
        assert_eq!(meta(b"72;t=m:o=-1").drop_operation(), None);
        assert_eq!(
            meta(b"72;t=o:o=3").offered_operations(),
            Some(DndOperations {
                copy: true,
                r#move: true
            })
        );
        assert_eq!(meta(b"72;t=o").offered_operations(), None);
        assert_eq!(meta(b"72;t=o:o=256").offered_operations(), None);
        assert!(meta(b"72;t=P:x=-1").starts_drag());
        assert!(!meta(b"72;t=P").starts_drag());
        assert!(meta(b"72;t=E:y=-1").cancels_drag());
        assert!(!meta(b"72;t=E").cancels_drag());
    }

    #[test]
    fn drop_requests() {
        let req = |data: &[u8]| DropRequestKind::from_meta(&meta(data));
        assert_eq!(req(b"72;t=r:o=1"), None);
        assert_eq!(
            req(b"72;t=r:x=2"),
            Some(Ok(DropRequestKind::Data { index: 2 }))
        );
        assert_eq!(
            req(b"72;t=r:x=2:y=3"),
            Some(Ok(DropRequestKind::Entry {
                index: 2,
                sub_index: 3
            }))
        );
        assert_eq!(
            req(b"72;t=r:Y=5:x=1"),
            Some(Ok(DropRequestKind::DirEntry {
                handle: 5,
                index: 1
            }))
        );
        assert_eq!(
            req(b"72;t=r:Y=5"),
            Some(Ok(DropRequestKind::DirClose { handle: 5 }))
        );
        assert_eq!(
            req(b"72;t=r:Y=-1"),
            Some(Err(RejectedRequest {
                x: None,
                y: None,
                pixel_y: Some(-1)
            }))
        );
        assert_eq!(
            req(b"72;t=r:x=0:y=-1"),
            Some(Err(RejectedRequest {
                x: Some(0),
                y: Some(-1),
                pixel_y: None
            }))
        );
    }

    /// OSC 72 を振り分ける。
    /// 番号を認識できても本文が空の場合と、番号自体を認識できない場合を区別する。
    #[test]
    fn drag_and_drop_osc_is_typed() {
        let kinds = read_osc(
            b"\x1b]72;t=q\x07\x1b]72\x1b\\\x1b]072;t=q\x07",
            |d, terminator| {
                from_osc(d, terminator).map(|c| {
                    let value = format!("{:?}", c.packet());
                    (c.data().to_vec(), c.terminator() == Terminator::Bel, value)
                })
            },
        );
        assert_eq!(kinds.len(), 3);
        let first = kinds[0].as_ref().expect("型付き");
        assert_eq!(first.0, b"72;t=q");
        assert!(first.1);
        assert!(first.2.starts_with("Some(Packet"));
        // `;` が無いものも型を割り当て、中身は読まない
        assert_eq!(kinds[1], Some((b"72".to_vec(), false, "None".to_string())));
        // 先頭が `0` の Ps は型を割り当てない
        assert_eq!(kinds[2], None);
    }

    #[test]
    fn mime_type_lists() {
        let mimes = |payload| mime_types(payload).unwrap().collect::<Vec<&str>>();
        assert_eq!(mimes(b"text/plain image/png"), ["text/plain", "image/png"]);
        assert_eq!(mimes(b"a/b\tc/d  e/f"), ["a/b\tc/d", "", "e/f"]);
        assert!(mimes(b"").is_empty());
        assert!(mime_types(b"\xff").is_none());
        assert_eq!(join_mime_types(["a/b", "c/d"]), "a/b c/d");
        assert_eq!(join_mime_types([]), "");
        assert!(is_uri_list("text/uri-list"));
        assert!(!is_uri_list("text/plain"));
    }

    #[test]
    fn error_name_and_description() {
        assert_eq!(
            error_payload(b"ENOENT:no such file"),
            ("ENOENT".to_string(), "no such file".to_string())
        );
        assert_eq!(
            error_payload(b"e-x:a:b"),
            ("EUNKNOWN".to_string(), "a:b".to_string())
        );
        assert_eq!(error_payload(b""), ("EUNKNOWN".to_string(), String::new()));
        assert_eq!(error_payload(&[b'A'; 40]).0.len(), 32);
    }

    #[test]
    fn base64_padding_is_optional() {
        assert_eq!(decode(b"YQ").unwrap(), b"a");
        assert_eq!(decode(b"YQ==").unwrap(), b"a");
        assert_eq!(decode(b"YWJj="), None);
    }
}
