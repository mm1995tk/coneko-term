//! PTY に送る OSC 72 のパケット（[`Outgoing`]）と、その書き出し、上限を超えるデータの分け方。
//!
//! 両側は、送るものを [`Outgoing`] の値で返す。入出力の係がそれを [`Outgoing::write`] で出口に書く。

use terminal_specs::spec::kitty::dnd::{
    DropOperation, FinishOutcome, MetadataKey, More, OfferEvent, ENTRY_SYMLINK, ERROR_SEPARATOR,
    KEY_SEPARATOR, KEY_VALUE_SEPARATOR, MAX_CHUNK_ENCODED_BYTES, METADATA_END, REMOTE_SOURCE_X,
    STATUS_OK,
};
use terminal_specs::spec::kitty::OperatingSystemCommand as KittyOsc;
use terminal_specs::WriteSequence;

use super::{
    DndError, DndLocation, DndOperation, DndOperations, DragNotice, DropForm, DropRequestKind,
    EventType, RequestKeys,
};
use crate::support::base64;
use crate::vt::osc;
use crate::vt::osc::Terminator;
use crate::vt::sequence::write_decimal;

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
        notice: DragNotice,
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
pub(super) fn drag_notice(notice: DragNotice, id: u32) -> Outgoing<'static> {
    Outgoing(Kind::DragNotice { notice, id })
}

/// 遠くの機械へのドラッグの項目の頼み（`t=k`）。
pub(super) fn remote_request(index: u32, id: u32) -> Outgoing<'static> {
    Outgoing(Kind::RemoteRequest { index, id })
}

impl DropRequestKind {
    fn write_keys(&self, out: &mut impl Extend<u8>) {
        match *self {
            DropRequestKind::Data { index } => key(out, MetadataKey::X, index.into()),
            DropRequestKind::Entry { index, sub_index } => {
                key(out, MetadataKey::X, index.into());
                key(out, MetadataKey::Y, sub_index.into());
            }
            DropRequestKind::DirEntry { handle, index } => {
                key(out, MetadataKey::PixelY, handle.into());
                key(out, MetadataKey::X, index.into());
            }
            DropRequestKind::DirClose { handle } => key(out, MetadataKey::PixelY, handle.into()),
        }
    }
}

fn key(out: &mut impl Extend<u8>, key: MetadataKey, value: i64) {
    out.extend([KEY_SEPARATOR]);
    out.extend([u8::from(key)]);
    out.extend([KEY_VALUE_SEPARATOR]);
    if value < 0 {
        out.extend(*b"-");
    }
    write_decimal(out, value.unsigned_abs());
}

/// `ESC ] 72 ; t=K <keys> [:m=…] [:i=…] [; 中身] ESC \`。`keys` は、`:` から始まるキーの並びを書く。
fn packet<O: Extend<u8>>(
    out: &mut O,
    kind: EventType,
    keys: impl FnOnce(&mut O),
    more: Option<More>,
    id: u32,
    payload: &[u8],
) {
    osc::write_start(out);
    write_decimal(out, u32::from(KittyOsc::DragAndDrop).into());
    out.extend([METADATA_END]);
    out.extend([u8::from(MetadataKey::EventType)]);
    out.extend([KEY_VALUE_SEPARATOR]);
    out.extend([u8::from(kind)]);
    keys(out);
    if let Some(more) = more {
        key(out, MetadataKey::More, u32::from(more).into());
    }
    if id != 0 {
        key(out, MetadataKey::Id, id.into());
    }
    if !payload.is_empty() {
        out.extend([METADATA_END]);
        out.extend(payload.iter().copied());
    }
    out.extend(Terminator::St.bytes().iter().copied());
}

/// テキストを、1 パケットの上限を超えるなら `m=1` で分けて書く（字の途中では分けない）。
fn text_packets<O: Extend<u8>>(
    out: &mut O,
    kind: EventType,
    keys: impl Fn(&mut O),
    id: u32,
    text: &str,
) {
    if text.len() <= MAX_CHUNK_ENCODED_BYTES {
        packet(out, kind, keys, None, id, text.as_bytes());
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
        packet(out, kind, &keys, Some(more), id, head.as_bytes());
        rest = tail;
    }
}

/// データを base64 にして `m=1` で分けて書き、終わりに空の `m=0` を書く。
fn data_packets<O: Extend<u8>>(
    out: &mut O,
    kind: EventType,
    keys: impl Fn(&mut O),
    id: u32,
    data: &[u8],
) {
    for chunk in data.chunks(RAW_CHUNK) {
        packet(
            out,
            kind,
            &keys,
            Some(More::Remaining),
            id,
            base64::encode(chunk).as_bytes(),
        );
    }
    packet(out, kind, &keys, Some(More::Last), id, b"");
}

fn error_text(error: &str, description: &str) -> Vec<u8> {
    let mut p = error.as_bytes().to_vec();
    if !description.is_empty() {
        p.push(ERROR_SEPARATOR);
        p.extend_from_slice(description.as_bytes());
    }
    p
}

fn location(out: &mut impl Extend<u8>, loc: DndLocation) {
    key(out, MetadataKey::X, loc.x.into());
    key(out, MetadataKey::Y, loc.y.into());
    key(out, MetadataKey::PixelX, loc.pixel_x.into());
    key(out, MetadataKey::PixelY, loc.pixel_y.into());
}

/// 対応の問い合わせ（`t=q`）への返事を書く。
fn write_query_reply(out: &mut impl Extend<u8>, id: u32) {
    packet(out, EventType::Query, |_| {}, None, id, b"");
}

/// ドラッグが窓の上で動いた（`t=m`）か、ドロップされた（`dropped` が真なら `t=M`）ことを書く。
/// `mimes` は空白で区切った MIME の種類（[`join_mime_types`](super::packet::join_mime_types)）。空なら書かない。
fn write_drop_position<O: Extend<u8>>(
    out: &mut O,
    dropped: bool,
    loc: DndLocation,
    allowed: DndOperations,
    id: u32,
    mimes: &str,
) {
    let kind = if dropped {
        EventType::Dropped
    } else {
        EventType::DropMove
    };
    let keys = |out: &mut O| {
        location(out, loc);
        key(out, MetadataKey::Operation, allowed.bits().into());
    };
    text_packets(out, kind, keys, id, mimes);
}

/// ドロップされたデータの頼みへの答え（`t=r`）を書く。データは base64 にして分ける。
fn write_drop_data<O: Extend<u8>>(
    out: &mut O,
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
    let keys = |out: &mut O| {
        request.write_keys(out);
        if let Some(x) = x {
            key(out, MetadataKey::PixelX, x);
        }
    };
    data_packets(out, EventType::RequestData, keys, id, data);
}

/// ドロップの頼みへの誤り（`t=R`、ペイロードは `名前[:説明]`）を書く。
fn write_drop_error<O: Extend<u8>>(
    out: &mut O,
    keys: RequestKeys,
    id: u32,
    error: DndError,
    description: &str,
) {
    let write_keys = |out: &mut O| match keys {
        RequestKeys::None => {}
        RequestKeys::Request(r) => r.write_keys(out),
        RequestKeys::Rejected(r) => {
            for (k, v) in [
                (MetadataKey::X, r.x),
                (MetadataKey::Y, r.y),
                (MetadataKey::PixelY, r.pixel_y),
            ] {
                if let Some(v) = v {
                    key(out, k, v.into());
                }
            }
        }
    };
    packet(
        out,
        EventType::RequestError,
        write_keys,
        None,
        id,
        &error_text(error.code(), description),
    );
}

/// ドラッグの誤り（`t=E`、`y` があれば MIME の種類の番号）を書く。ペイロードは `名前[:説明]`。
fn write_drag_error<O: Extend<u8>>(
    out: &mut O,
    y: Option<i32>,
    id: u32,
    error: DndError,
    description: &str,
) {
    let keys = |out: &mut O| {
        if let Some(y) = y {
            key(out, MetadataKey::Y, y.into());
        }
    };
    packet(
        out,
        EventType::OfferError,
        keys,
        None,
        id,
        &error_text(error.code(), description),
    );
}

/// ドラッグを始められた（`t=E ; OK`）ことを書く。
fn write_drag_started(out: &mut impl Extend<u8>, id: u32) {
    packet(
        out,
        EventType::OfferError,
        |_| {},
        None,
        id,
        STATUS_OK.as_bytes(),
    );
}

/// ドラッグの身振り（`t=o` と位置）を書く。
fn write_drag_gesture(out: &mut impl Extend<u8>, loc: DndLocation, id: u32) {
    packet(
        out,
        EventType::Offer,
        |out| location(out, loc),
        None,
        id,
        b"",
    );
}

/// ドラッグの申し出の出来事（`t=e`）を書く。
fn write_drag_notice<O: Extend<u8>>(out: &mut O, notice: DragNotice, id: u32) {
    let keys = |out: &mut O| {
        let (event, rest) = match notice {
            DragNotice::Accepted(i) => (OfferEvent::Accepted, Some((MetadataKey::Y, i64::from(i)))),
            DragNotice::ActionChanged(op) => (
                OfferEvent::ActionChanged,
                Some((
                    MetadataKey::Operation,
                    i64::from(op.map_or(u32::from(DropOperation::None), DndOperation::number)),
                )),
            ),
            DragNotice::Dropped => (OfferEvent::Dropped, None),
            DragNotice::Finished { canceled } => {
                let outcome = if canceled {
                    FinishOutcome::Canceled
                } else {
                    FinishOutcome::Completed
                };
                (
                    OfferEvent::Finished,
                    Some((MetadataKey::Y, i64::from(u32::from(outcome)))),
                )
            }
            DragNotice::DataRequest(i) => (
                OfferEvent::DataRequest,
                Some((MetadataKey::Y, i64::from(i))),
            ),
        };
        key(out, MetadataKey::X, u32::from(event).into());
        if let Some((k, v)) = rest {
            key(out, k, v);
        }
    };
    packet(out, EventType::OfferEvent, keys, None, id, b"");
}

/// 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目を頼む（`t=k`）ことを書く。
fn write_remote_request(out: &mut impl Extend<u8>, index: u32, id: u32) {
    packet(
        out,
        EventType::RemoteData,
        |out| key(out, MetadataKey::X, index.into()),
        None,
        id,
        b"",
    );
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
    fn drag_notices() {
        let n = |notice| written(|o| write_drag_notice(o, notice, 0));
        assert_eq!(n(DragNotice::Accepted(2)), "\x1b]72;t=e:x=1:y=2\x1b\\");
        assert_eq!(
            n(DragNotice::ActionChanged(Some(DndOperation::Move))),
            "\x1b]72;t=e:x=2:o=2\x1b\\"
        );
        assert_eq!(
            n(DragNotice::ActionChanged(None)),
            "\x1b]72;t=e:x=2:o=0\x1b\\"
        );
        assert_eq!(n(DragNotice::Dropped), "\x1b]72;t=e:x=3\x1b\\");
        assert_eq!(
            n(DragNotice::Finished { canceled: false }),
            "\x1b]72;t=e:x=4:y=0\x1b\\"
        );
        assert_eq!(
            n(DragNotice::Finished { canceled: true }),
            "\x1b]72;t=e:x=4:y=1\x1b\\"
        );
        assert_eq!(n(DragNotice::DataRequest(5)), "\x1b]72;t=e:x=5:y=5\x1b\\");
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
