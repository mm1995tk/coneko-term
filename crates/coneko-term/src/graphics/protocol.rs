//! APC `G` の命令の実行。命令の読み取りと返事の書き出しには [`coneko_term_codec::command::graphics`] を、
//! ペイロードの逐次復号には [`Base64Decoder`] を使う。省略時の値・対応しない値の扱い・誤りの符号と文言・
//! 分割送信の続き・画像の保持はここで決める。

use super::animation::{self, FrameKeys};
use super::place::{self, Effect, PlaceKeys};
use super::{Graphics, Image, ImageFormat};
use coneko_term_codec::command::graphics::{
    Command as Apc, Compression, DisplayKey, Format, FrameKey, ImageKey, Keys, Medium, Numbered,
    Request, Response, Target, TransmissionKey,
};
use coneko_term_codec::support::base64::Base64Decoder;

/// 幅・高さの上限（kitty と同じ）。
const MAX_DIMENSION: u32 = 10000;

/// 分割送信の途中の状態。
#[derive(Debug)]
pub(crate) struct Pending {
    /// 最初の塊の命令。`None` は、読み捨てている（最初の塊でもう返事をした）。
    cmd: Option<Command>,
    /// 届いた塊を、届くたびに base64 から戻して溜める。
    data: Base64Decoder,
}

#[derive(Debug)]
struct Command {
    action: Action,
    format: ImageFormat,
    compressed: bool,
    width: u32,
    height: u32,
    /// 送り手が付けた返事の宛先（`p` は使わない。[`Command::reply`]）。
    target: Target,
    /// `a=T` の置き方。
    place: PlaceKeys,
    /// `a=f` のキー。
    frame: FrameKeys,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Transmit,
    /// `a=T`: 送って置く。
    TransmitPlace,
    Query,
    /// `a=f`: アニメーションのコマ。
    Frame,
}

pub(super) type Fail = (&'static str, &'static str);

pub(super) const EINVAL: &str = "EINVAL";

/// 返事を `out` に入れる。`assigned_id` は書き出す `i=` に使う ID（[`Response`]）。
pub(super) fn send(target: &Target, assigned_id: u32, result: Result<(), Fail>, out: &mut Vec<u8>) {
    Response {
        target: *target,
        assigned_id,
        body: result,
    }
    .write(out);
}

/// 送る命令（`a=t`・`a=T`・`a=q`・`a=f`）の、動作と読み口。
struct Transmission<'a> {
    action: Action,
    keys: Keys<'a, TransmissionKey>,
    display: Option<Keys<'a, DisplayKey>>,
    frame: Option<Keys<'a, FrameKey>>,
}

impl<'a> Transmission<'a> {
    /// 送る動作（`a=t`・`a=T`・`a=q`・`a=f`）の読み口。ほかの動作なら `None`。
    fn from_request(request: Request<'a>) -> Option<Self> {
        let (action, keys, display, frame) = match request {
            Request::Transmit { transmission } => (Action::Transmit, transmission, None, None),
            Request::TransmitAndDisplay {
                transmission,
                display,
            } => (Action::TransmitPlace, transmission, Some(display), None),
            Request::Query { transmission } => (Action::Query, transmission, None, None),
            Request::Frame {
                transmission,
                frame,
            } => (Action::Frame, transmission, None, Some(frame)),
            _ => return None,
        };
        Some(Transmission {
            action,
            keys,
            display,
            frame,
        })
    }
}

/// 最初の塊の命令を読む。`Err` は返事に使うので宛先も返す。
fn parse_command(
    image: Keys<'_, ImageKey>,
    target: Target,
    t: Transmission<'_>,
) -> Result<Command, (Target, Fail)> {
    let fail = |m: Fail| (target, m);
    // `i=` と `I=` の両方は誤り。ただし `i=` がターミナルの決める ID の範囲なら受け入れる。
    // `I=` で送った画像の ID はターミナルが決めるので、書き出した画面（`Terminal::serialize`）を
    // 書き戻すときに ID と番号の両方を戻すには、この形しかない。
    if target.id != 0 && target.number != 0 && target.id < super::AUTO_ID_BASE {
        return Err(fail((EINVAL, "cannot specify both i and I")));
    }
    match t.keys.medium() {
        Ok(None) | Ok(Some(Medium::Direct)) => {}
        Ok(Some(Medium::File | Medium::TemporaryFile | Medium::SharedMemory)) => {
            return Err(fail((
                "EBADF",
                "this transmission medium is not supported, use t=d",
            )))
        }
        Err(_) => return Err(fail((EINVAL, "unknown transmission medium"))),
    }
    let format = match t.keys.format() {
        Ok(None) | Ok(Some(Numbered::Known(Format::Rgba))) => ImageFormat::Rgba,
        Ok(Some(Numbered::Known(Format::Rgb))) => ImageFormat::Rgb,
        Ok(Some(Numbered::Known(Format::Png))) => ImageFormat::Png,
        Ok(Some(Numbered::Known(Format::Palette | Format::PaletteAlpha) | Numbered::Other(_)))
        | Err(_) => return Err(fail((EINVAL, "unknown format"))),
    };
    let compressed = match t.keys.compression() {
        Ok(None) => false,
        Ok(Some(Compression::Zlib)) => true,
        Err(_) => return Err(fail((EINVAL, "unknown compression"))),
    };
    let size = |key| {
        t.keys
            .number(key)
            .map_err(|_| fail((EINVAL, "invalid size")))
    };
    let width = size(TransmissionKey::Width)?.unwrap_or(0);
    let height = size(TransmissionKey::Height)?.unwrap_or(0);
    let place = match t.display {
        Some(display) => place::parse_keys(image, display).map_err(fail)?,
        None => PlaceKeys::default(),
    };
    let frame = match t.frame {
        Some(frame) => animation::parse_frame_keys(frame).map_err(fail)?,
        None => FrameKeys::default(),
    };
    Ok(Command {
        action: t.action,
        format,
        compressed,
        width,
        height,
        target,
        place,
        frame,
    })
}

/// PNG の IHDR から幅と高さを読む。
fn png_size(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 24 || &data[..8] != b"\x89PNG\r\n\x1a\n" || &data[12..16] != b"IHDR" {
        return None;
    }
    let be = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    Some((be(&data[16..20]), be(&data[20..24])))
}

impl Graphics {
    /// APC `G` の命令 1 つを処理する。返事は `out` に入れる。分割送信の続きの塊か、どの動作かだけを決める。
    pub(crate) fn command(&mut self, apc: Apc<'_>, out: &mut Vec<u8>) {
        let payload = apc.payload().unwrap_or_default();
        let more = apc.more();
        if let Some(p) = self.pending.take() {
            return self.continue_chunk(p, payload, more, out);
        }
        let target = apc.target();
        match apc.request() {
            Request::Put { display } => self.place_command(apc.image(), display, target, out),
            Request::Delete(keys) => self.delete_command(keys, &target),
            Request::Animate(keys) => self.animate_command(keys, target, out),
            Request::Compose(keys) => self.compose_command(keys, target, out),
            request => {
                self.begin_transmission(apc, target, Transmission::from_request(request), more, out)
            }
        }
    }

    /// 分割送信の続きの塊。使うのは m だけ（q は最初の塊のものを使う）。
    fn continue_chunk(&mut self, mut p: Pending, payload: &[u8], more: bool, out: &mut Vec<u8>) {
        self.push_chunk(&mut p, payload, out);
        if more {
            self.pending = Some(p);
        } else if let Some(cmd) = p.cmd {
            self.finish(cmd, p.data, out);
        }
    }

    /// 送る命令の最初の塊。`t` が `None`（知らない動作）か読み取りの誤りなら、続きの塊を読み捨てる。
    fn begin_transmission(
        &mut self,
        apc: Apc<'_>,
        target: Target,
        t: Option<Transmission<'_>>,
        more: bool,
        out: &mut Vec<u8>,
    ) {
        let payload = apc.payload().unwrap_or_default();
        let cmd = match t.map(|t| parse_command(apc.image(), target, t)) {
            Some(Ok(c)) => c,
            None => return self.discard_rest(more),
            Some(Err((target, fail))) => {
                send(&target, 0, Err(fail), out);
                return self.discard_rest(more);
            }
        };
        if more {
            let mut p = Pending {
                cmd: Some(cmd),
                data: Base64Decoder::default(),
            };
            self.push_chunk(&mut p, payload, out);
            self.pending = Some(p);
        } else {
            let mut data = Base64Decoder::default();
            data.push(payload);
            self.finish(cmd, data, out);
        }
    }

    /// 続きの塊があれば、読み捨てる状態にする。
    fn discard_rest(&mut self, more: bool) {
        if more {
            self.pending = Some(Pending {
                cmd: None,
                data: Base64Decoder::default(),
            });
        }
    }

    /// 塊を足す。溜まった大きさが上限を超えたら、エラーを返して、続きは読み捨てる。
    fn push_chunk(&self, p: &mut Pending, payload: &[u8], out: &mut Vec<u8>) {
        let Some(cmd) = &p.cmd else { return };
        p.data.push(payload);
        if p.data.len() / 4 * 3 > self.quota {
            send(&cmd.reply(), 0, Err(too_big()), out);
            p.cmd = None;
            p.data = Base64Decoder::default();
        }
    }

    fn finish(&mut self, cmd: Command, b64: Base64Decoder, out: &mut Vec<u8>) {
        let reply = cmd.reply();
        if cmd.action == Action::Frame {
            let frame = cmd.frame;
            let result = match self.build(cmd, 0, b64) {
                Ok(Some(data)) => self.add_frame(&reply, frame, data),
                Ok(None) => return,
                Err(f) => Err((0, f)),
            };
            match result {
                Ok(id) => send(&reply, id, Ok(()), out),
                Err((id, f)) => send(&reply, id, Err(f), out),
            }
            return;
        }
        let place = cmd.action == Action::TransmitPlace;
        let place_keys = cmd.place;
        // `i=` が無ければ、送るだけの a=t も、送って置く a=T も、新しい名前の無い画像にする。
        let assigned = if cmd.target.id == 0
            && matches!(cmd.action, Action::Transmit | Action::TransmitPlace)
        {
            self.fresh_id()
        } else {
            cmd.target.id
        };
        match self.build(cmd, assigned, b64) {
            Ok(image) => {
                if let Some(image) = image {
                    if !self.insert(image) {
                        send(&reply, assigned, Err(too_big()), out);
                        return;
                    }
                }
                if place {
                    let Some(image) = self.get(assigned) else {
                        return;
                    };
                    match place::resolve(
                        image,
                        &place_keys,
                        place_keys.placement_id(),
                        self.cell_size,
                    ) {
                        Ok(placement) if place_keys.is_virtual() => self.add_virtual(placement),
                        Ok(placement) => self.effects.push(Effect::Place {
                            placement,
                            move_cursor: !place_keys.no_move(),
                        }),
                        Err(f) => {
                            send(&reply, assigned, Err(f), out);
                            return;
                        }
                    }
                }
                send(&reply, assigned, Ok(()), out);
            }
            Err(f) => send(&reply, assigned, Err(f), out),
        }
    }

    /// 検査して画像にする。問い合わせなら `Ok(None)`。
    fn build(&self, cmd: Command, id: u32, b64: Base64Decoder) -> Result<Option<Image>, Fail> {
        if b64.is_empty() {
            return Err(("ENODATA", "no image data"));
        }
        if b64.len() / 4 * 3 > self.quota {
            return Err(too_big());
        }
        let data = b64.finish().ok_or((EINVAL, "invalid base64 data"))?;
        let (mut width, mut height) = (cmd.width, cmd.height);
        match cmd.format {
            ImageFormat::Png => {
                if !cmd.compressed {
                    let (w, h) = png_size(&data).ok_or((EINVAL, "invalid PNG data"))?;
                    (width, height) = (w, h);
                }
            }
            ImageFormat::Rgb | ImageFormat::Rgba => {
                if width == 0 || height == 0 {
                    return Err((EINVAL, "width and height (s and v) are required"));
                }
                if !cmd.compressed {
                    let bpp: usize = if cmd.format == ImageFormat::Rgb { 3 } else { 4 };
                    let expected = (width as usize)
                        .checked_mul(height as usize)
                        .and_then(|n| n.checked_mul(bpp));
                    if expected != Some(data.len()) {
                        return Err((
                            EINVAL,
                            "data length does not match width, height and format",
                        ));
                    }
                }
            }
        }
        if width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err((EINVAL, "image dimensions too large"));
        }
        if cmd.action == Action::Query {
            return Ok(None);
        }
        Ok(Some(Image {
            id,
            number: (cmd.target.number != 0).then_some(cmd.target.number),
            format: cmd.format,
            compressed: cmd.compressed,
            width,
            height,
            data,
            serial: 0,
            animation: Default::default(),
        }))
    }
}

impl Command {
    /// 返事の宛先。`p=` は、`a=T` では置き方の読み取りで厳しく読んだ値、ほかの動作では書かない。
    fn reply(&self) -> Target {
        Target {
            id: self.target.id,
            number: self.target.number,
            quiet: self.target.quiet,
            placement: if self.action == Action::TransmitPlace {
                self.place.placement_id()
            } else {
                0
            },
        }
    }
}

fn too_big() -> Fail {
    ("EFBIG", "image is larger than the storage quota")
}
