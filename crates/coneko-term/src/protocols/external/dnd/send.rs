//! PTY に送る OSC 72 のパケット（[`Outgoing`]）と、付けるキーの選び方、上限を超えるデータの分け方。
//!
//! 両側は、送るものを [`Outgoing`] の値で返す。入出力の係がそれを [`Outgoing::write`] で出口に書く。パケット 1 つの
//! 書き方は `terminal-specs` の [`write_packet`] が持つ。
//!
//! 仕様が決めていないことは、次のとおりにする。
//!
//! - 分けて送るとき、2 つ目からのパケットにも、最初と同じキーを付ける（仕様では省いてよい）。
//! - テキストは、字の途中で分けない。
//! - base64 には詰め物を付ける（仕様では付けなくてよい）。

use terminal_specs::spec::kitty::dnd::{
    write_packet, EventType, MetadataKey, More, OfferNotice, Payload, ENTRY_SYMLINK,
    MAX_CHUNK_ENCODED_BYTES, REMOTE_SOURCE_X, STATUS_OK,
};
use terminal_specs::WriteSequence;

use super::{DndError, DndLocation, DndOperations, DropForm, DropRequestKind, RequestKeys};

/// 分けて送る生のデータの大きさ（base64 にすると、1 パケットの上限ちょうどになる）。
const RAW_CHUNK: usize = MAX_CHUNK_ENCODED_BYTES / 4 * 3;

/// PTY へ送るもの 1 つ。上限を超えるデータとテキストは、書くときに `m=1` のパケットの並びに分ける。
/// 書き方を持つ値で、入出力の係が [`Outgoing::write`] で出口に書く。`'a` は、呼ぶ側が渡したデータ（ドロップの
/// データの答え）を借りる長さ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Outgoing<'a>(Kind<'a>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind<'a> {
    QueryReply {
        id: u32,
    },
    DropPosition {
        dropped: bool,
        loc: DndLocation,
        allowed: DndOperations,
        id: u32,
        mimes: String,
    },
    DropData {
        request: DropRequestKind,
        form: DropForm,
        id: u32,
        data: &'a [u8],
    },
    DropError {
        keys: RequestKeys,
        id: u32,
        error: DndError,
        description: String,
    },
    DragError {
        y: Option<i32>,
        id: u32,
        error: DndError,
        description: String,
    },
    DragStarted {
        id: u32,
    },
    DragGesture {
        loc: DndLocation,
        id: u32,
    },
    DragNotice {
        notice: OfferNotice,
        id: u32,
    },
    RemoteRequest {
        index: u32,
        id: u32,
    },
}

impl WriteSequence for Outgoing<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        match &self.0 {
            &Kind::QueryReply { id } => write_query_reply(out, id),
            Kind::DropPosition {
                dropped,
                loc,
                allowed,
                id,
                mimes,
            } => write_drop_position(out, *dropped, *loc, *allowed, *id, mimes),
            Kind::DropData {
                request,
                form,
                id,
                data,
            } => write_drop_data(out, request, *form, *id, data),
            Kind::DropError {
                keys,
                id,
                error,
                description,
            } => write_drop_error(out, *keys, *id, *error, description),
            Kind::DragError {
                y,
                id,
                error,
                description,
            } => write_drag_error(out, *y, *id, *error, description),
            &Kind::DragStarted { id } => write_drag_started(out, id),
            &Kind::DragGesture { loc, id } => write_drag_gesture(out, loc, id),
            &Kind::DragNotice { notice, id } => write_drag_notice(out, notice, id),
            &Kind::RemoteRequest { index, id } => write_remote_request(out, index, id),
        }
    }
}

/// 対応の問い合わせ（`t=q`）への返事。
pub(super) fn query_reply(id: u32) -> Outgoing<'static> {
    Outgoing(Kind::QueryReply { id })
}

/// ドラッグが窓の上で動いた（`t=m`）か、ドロップされた（`dropped` が真なら `t=M`）こと。`mimes` は
/// 空白で区切った MIME の種類（空なら付けない）。
pub(super) fn drop_position(
    dropped: bool,
    loc: DndLocation,
    allowed: DndOperations,
    id: u32,
    mimes: String,
) -> Outgoing<'static> {
    Outgoing(Kind::DropPosition {
        dropped,
        loc,
        allowed,
        id,
        mimes,
    })
}

/// ドロップされたデータの頼みへの答え（`t=r`）。
pub(super) fn drop_data(
    request: DropRequestKind,
    form: DropForm,
    id: u32,
    data: &[u8],
) -> Outgoing<'_> {
    Outgoing(Kind::DropData {
        request,
        form,
        id,
        data,
    })
}

/// ドロップの頼みへの誤り（`t=R`）。
pub(super) fn drop_error(
    keys: RequestKeys,
    id: u32,
    error: DndError,
    description: String,
) -> Outgoing<'static> {
    Outgoing(Kind::DropError {
        keys,
        id,
        error,
        description,
    })
}

/// ドラッグの誤り（`t=E`）。
pub(super) fn drag_error(
    y: Option<i32>,
    id: u32,
    error: DndError,
    description: String,
) -> Outgoing<'static> {
    Outgoing(Kind::DragError {
        y,
        id,
        error,
        description,
    })
}

/// ドラッグを始められた（`t=E ; OK`）。
pub(super) fn drag_started(id: u32) -> Outgoing<'static> {
    Outgoing(Kind::DragStarted { id })
}

/// ドラッグの身振り（`t=o` と位置）。
pub(super) fn drag_gesture(loc: DndLocation, id: u32) -> Outgoing<'static> {
    Outgoing(Kind::DragGesture { loc, id })
}

/// ドラッグの申し出の出来事（`t=e`）。
pub(super) fn drag_notice(notice: OfferNotice, id: u32) -> Outgoing<'static> {
    Outgoing(Kind::DragNotice { notice, id })
}

/// 遠くの機械へのドラッグの項目の頼み（`t=k`）。
pub(super) fn remote_request(index: u32, id: u32) -> Outgoing<'static> {
    Outgoing(Kind::RemoteRequest { index, id })
}

impl DropRequestKind {
    /// 頼みを指すキーと値。
    fn keys(self) -> [Option<(MetadataKey, i64)>; 2] {
        match self {
            DropRequestKind::Data { index } => [Some((MetadataKey::X, index.into())), None],
            DropRequestKind::Entry { index, sub_index } => [
                Some((MetadataKey::X, index.into())),
                Some((MetadataKey::Y, sub_index.into())),
            ],
            DropRequestKind::DirEntry { handle, index } => [
                Some((MetadataKey::PixelY, handle.into())),
                Some((MetadataKey::X, index.into())),
            ],
            DropRequestKind::DirClose { handle } => {
                [Some((MetadataKey::PixelY, handle.into())), None]
            }
        }
    }
}

/// テキストを、1 パケットの上限を超えるなら `m=1` で分けて書く（字の途中では分けない）。
fn text_packets(
    out: &mut impl Extend<u8>,
    event: EventType,
    keys: impl IntoIterator<Item = (MetadataKey, i64)> + Clone,
    id: u32,
    text: &str,
) {
    if text.len() <= MAX_CHUNK_ENCODED_BYTES {
        write_packet(out, event, keys, None, id, Payload::Text(text));
        return;
    }
    let mut rest = text;
    while !rest.is_empty() {
        let mut n = rest.len().min(MAX_CHUNK_ENCODED_BYTES);
        while !rest.is_char_boundary(n) {
            n -= 1;
        }
        let (head, tail) = rest.split_at(n);
        let more = if tail.is_empty() {
            More::Last
        } else {
            More::Remaining
        };
        write_packet(
            out,
            event,
            keys.clone(),
            Some(more),
            id,
            Payload::Text(head),
        );
        rest = tail;
    }
}

/// データを base64 にして `m=1` で分けて書き、終わりに空の `m=0` を書く。
fn data_packets(
    out: &mut impl Extend<u8>,
    event: EventType,
    keys: impl IntoIterator<Item = (MetadataKey, i64)> + Clone,
    id: u32,
    data: &[u8],
) {
    let mut packet = |more, bytes| {
        let payload = Payload::Data {
            bytes,
            padded: true,
        };
        write_packet(out, event, keys.clone(), Some(more), id, payload);
    };
    for chunk in data.chunks(RAW_CHUNK) {
        packet(More::Remaining, chunk);
    }
    packet(More::Last, b"");
}

fn error_payload(error: DndError, description: &str) -> Payload<'_> {
    Payload::Error {
        name: error.code(),
        description: (!description.is_empty()).then_some(description),
    }
}

fn location(loc: DndLocation) -> [(MetadataKey, i64); 4] {
    [
        (MetadataKey::X, loc.x.into()),
        (MetadataKey::Y, loc.y.into()),
        (MetadataKey::PixelX, loc.pixel_x.into()),
        (MetadataKey::PixelY, loc.pixel_y.into()),
    ]
}

/// 対応の問い合わせ（`t=q`）への返事を書く。
fn write_query_reply(out: &mut impl Extend<u8>, id: u32) {
    write_packet(out, EventType::Query, [], None, id, Payload::Text(""));
}

/// ドラッグが窓の上で動いた（`t=m`）か、ドロップされた（`dropped` が真なら `t=M`）ことを書く。
/// `mimes` は空白で区切った MIME の種類（[`join_mime_types`](super::packet::join_mime_types)）。空なら書かない。
fn write_drop_position(
    out: &mut impl Extend<u8>,
    dropped: bool,
    loc: DndLocation,
    allowed: DndOperations,
    id: u32,
    mimes: &str,
) {
    let event = if dropped {
        EventType::Dropped
    } else {
        EventType::DropMove
    };
    let operation = (MetadataKey::Operation, allowed.bits().into());
    let keys = location(loc).into_iter().chain([operation]);
    text_packets(out, event, keys, id, mimes);
}

/// ドロップされたデータの頼みへの答え（`t=r`）を書く。データは base64 にして分ける。
fn write_drop_data(
    out: &mut impl Extend<u8>,
    request: &DropRequestKind,
    form: DropForm,
    id: u32,
    data: &[u8],
) {
    let x = match form {
        DropForm::Mime { remote: true } => Some(i64::from(REMOTE_SOURCE_X)),
        DropForm::Symlink => Some(i64::from(ENTRY_SYMLINK)),
        DropForm::Mime { remote: false } | DropForm::File => None,
        DropForm::Directory(h) => Some(i64::from(h)),
    };
    let x = x.map(|x| (MetadataKey::PixelX, x));
    let keys = request.keys().into_iter().flatten().chain(x);
    data_packets(out, EventType::RequestData, keys, id, data);
}

/// ドロップの頼みへの誤り（`t=R`、ペイロードは `名前[:説明]`）を書く。
fn write_drop_error(
    out: &mut impl Extend<u8>,
    keys: RequestKeys,
    id: u32,
    error: DndError,
    description: &str,
) {
    let keys = match keys {
        RequestKeys::None => [None; 3],
        RequestKeys::Request(request) => {
            let [first, second] = request.keys();
            [first, second, None]
        }
        RequestKeys::Rejected(r) => [
            r.x.map(|x| (MetadataKey::X, x.into())),
            r.y.map(|y| (MetadataKey::Y, y.into())),
            r.pixel_y.map(|y| (MetadataKey::PixelY, y.into())),
        ],
    };
    write_packet(
        out,
        EventType::RequestError,
        keys.into_iter().flatten(),
        None,
        id,
        error_payload(error, description),
    );
}

/// ドラッグの誤り（`t=E`）を書く。ペイロードは `名前[:説明]`。`y` は、誤りのあった MIME の種類の番号。端末が送る
/// `t=E` に `y` を付けることは、仕様には無い。
fn write_drag_error(
    out: &mut impl Extend<u8>,
    y: Option<i32>,
    id: u32,
    error: DndError,
    description: &str,
) {
    write_packet(
        out,
        EventType::OfferError,
        y.map(|y| (MetadataKey::Y, y.into())),
        None,
        id,
        error_payload(error, description),
    );
}

/// ドラッグを始められた（`t=E ; OK`）ことを書く。
fn write_drag_started(out: &mut impl Extend<u8>, id: u32) {
    let payload = Payload::Text(STATUS_OK);
    write_packet(out, EventType::OfferError, [], None, id, payload);
}

/// ドラッグの身振り（`t=o` と位置）を書く。
fn write_drag_gesture(out: &mut impl Extend<u8>, loc: DndLocation, id: u32) {
    let payload = Payload::Text("");
    write_packet(out, EventType::Offer, location(loc), None, id, payload);
}

/// ドラッグの申し出の出来事（`t=e`）を書く。
fn write_drag_notice(out: &mut impl Extend<u8>, notice: OfferNotice, id: u32) {
    let payload = Payload::Text("");
    write_packet(out, EventType::OfferEvent, notice.keys(), None, id, payload);
}

/// 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目を頼む（`t=k`）ことを書く。
fn write_remote_request(out: &mut impl Extend<u8>, index: u32, id: u32) {
    let keys = [(MetadataKey::X, index.into())];
    let payload = Payload::Text("");
    write_packet(out, EventType::RemoteData, keys, None, id, payload);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::external::dnd::RejectedRequest;

    // 送信結果は実装と独立したバイト列と照合する。
    fn written(f: impl FnOnce(&mut Vec<u8>)) -> String {
        let mut out = Vec::new();
        f(&mut out);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn packets() {
        assert_eq!(written(|o| write_query_reply(o, 0)), "\x1b]72;t=q\x1b\\");
        assert_eq!(
            written(|o| write_query_reply(o, 7)),
            "\x1b]72;t=q:i=7\x1b\\"
        );
        let loc = DndLocation {
            x: 1,
            y: 2,
            pixel_x: 13,
            pixel_y: 45,
        };
        let both = DndOperations {
            copy: true,
            r#move: true,
        };
        assert_eq!(
            written(|o| write_drop_position(o, false, loc, both, 3, "text/plain")),
            "\x1b]72;t=m:x=1:y=2:X=13:Y=45:o=3:i=3;text/plain\x1b\\"
        );
        assert_eq!(
            written(|o| write_drop_position(
                o,
                true,
                DndLocation::LEFT_WINDOW,
                DndOperations::default(),
                0,
                ""
            )),
            "\x1b]72;t=M:x=-1:y=-1:X=0:Y=0:o=0\x1b\\"
        );
        assert_eq!(
            written(|o| write_drag_gesture(o, loc, 0)),
            "\x1b]72;t=o:x=1:y=2:X=13:Y=45\x1b\\"
        );
        assert_eq!(
            written(|o| write_remote_request(o, 4, 9)),
            "\x1b]72;t=k:x=4:i=9\x1b\\"
        );
        assert_eq!(
            written(|o| write_drag_started(o, 0)),
            "\x1b]72;t=E;OK\x1b\\"
        );
        assert_eq!(
            written(|o| write_drag_error(o, None, 0, DndError::Efbig, "")),
            "\x1b]72;t=E;EFBIG\x1b\\"
        );
        assert_eq!(
            written(|o| write_drag_error(o, Some(-1), 2, DndError::Eio, "bad")),
            "\x1b]72;t=E:y=-1:i=2;EIO:bad\x1b\\"
        );
    }

    #[test]
    fn drop_errors() {
        let e = |keys, description| {
            written(|o| write_drop_error(o, keys, 4, DndError::Enoent, description))
        };
        assert_eq!(e(RequestKeys::None, ""), "\x1b]72;t=R:i=4;ENOENT\x1b\\");
        assert_eq!(
            e(
                RequestKeys::Request(DropRequestKind::DirEntry {
                    handle: 5,
                    index: 2
                }),
                "gone"
            ),
            "\x1b]72;t=R:Y=5:x=2:i=4;ENOENT:gone\x1b\\"
        );
        assert_eq!(
            e(
                RequestKeys::Rejected(RejectedRequest {
                    x: Some(0),
                    y: None,
                    pixel_y: Some(-3)
                }),
                ""
            ),
            "\x1b]72;t=R:x=0:Y=-3:i=4;ENOENT\x1b\\"
        );
    }

    #[test]
    fn drop_data_is_chunked() {
        let req = DropRequestKind::Entry {
            index: 1,
            sub_index: 2,
        };
        assert_eq!(
            written(|o| write_drop_data(o, &req, DropForm::Mime { remote: true }, 0, b"abc")),
            "\x1b]72;t=r:x=1:y=2:X=1:m=1;YWJj\x1b\\\x1b]72;t=r:x=1:y=2:X=1:m=0\x1b\\"
        );
        assert_eq!(
            written(|o| write_drop_data(
                o,
                &DropRequestKind::Data { index: 1 },
                DropForm::File,
                3,
                b""
            )),
            "\x1b]72;t=r:x=1:m=0:i=3\x1b\\"
        );
        assert_eq!(
            written(|o| write_drop_data(
                o,
                &DropRequestKind::Data { index: 1 },
                DropForm::Directory(7),
                0,
                b""
            )),
            "\x1b]72;t=r:x=1:X=7:m=0\x1b\\"
        );
        assert_eq!(
            written(|o| write_drop_data(
                o,
                &DropRequestKind::Data { index: 1 },
                DropForm::Symlink,
                0,
                b""
            )),
            "\x1b]72;t=r:x=1:X=1:m=0\x1b\\"
        );
        // 3072 バイトちょうどは 1 つ（base64 で 4096 字）、1 つ超えると 2 つ
        let s = written(|o| {
            write_drop_data(
                o,
                &DropRequestKind::Data { index: 1 },
                DropForm::File,
                0,
                &[0; 3072],
            )
        });
        assert_eq!(s.matches("m=1;").count(), 1);
        assert!(s.contains(&format!("m=1;{}\x1b\\", "A".repeat(4096))));
        let s = written(|o| {
            write_drop_data(
                o,
                &DropRequestKind::Data { index: 1 },
                DropForm::File,
                0,
                &[0; 3073],
            )
        });
        assert_eq!(s.matches("m=1;").count(), 2);
    }

    #[test]
    fn text_is_split_at_4096_bytes_on_char_boundaries() {
        let loc = DndLocation::default();
        let ops = DndOperations::default();
        let exact = "a".repeat(4096);
        assert_eq!(
            written(|o| write_drop_position(o, false, loc, ops, 0, &exact)),
            format!("\x1b]72;t=m:x=0:y=0:X=0:Y=0:o=0;{exact}\x1b\\")
        );
        // 4095 バイトの後に 3 バイトの字: 字の前で分ける
        let text = format!("{}日", "a".repeat(4095));
        assert_eq!(
        written(|o| write_drop_position(o, false, loc, ops, 1, &text)),
        format!(
            "\x1b]72;t=m:x=0:y=0:X=0:Y=0:o=0:m=1:i=1;{}\x1b\\\x1b]72;t=m:x=0:y=0:X=0:Y=0:o=0:m=0:i=1;日\x1b\\",
            "a".repeat(4095)
        )
    );
    }
}
