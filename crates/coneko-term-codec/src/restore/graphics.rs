//! 画面の復元用に画像データと配置を kitty graphics の APC に書き出す。

use crate::command::graphics::Format;
use crate::support::sequence::write_decimal;
use terminal_control_functions::ecma48::{C0, C1};
use terminal_control_functions::kitty::graphics::{
    Action, Compression, CursorMovement, DisplayKey, GeneralKey, ImageKey, More, PlacementKind,
    Quiet, TransmissionKey, APC_IDENTIFIER, CONTROL_DATA_END, KEY_SEPARATOR, KEY_VALUE_SEPARATOR,
};

/// 画像のデータを送るときの、1 つの APC に入れる base64 の字数（kitty の推奨と同じ）。
pub const IMAGE_CHUNK: usize = 4096;

/// 送り直す画像（`a=t`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Image<'a> {
    /// `i`。0 でないこと（0 は名指しできない）。
    pub id: u32,
    /// `I`。番号があれば。
    pub number: Option<u32>,
    /// `f`。
    pub format: Format,
    /// `o=z` を付けるか（データが zlib で圧縮したままか）。
    pub compressed: bool,
    /// `s`。0 なら書かない。
    pub width: u32,
    /// `v`。0 なら書かない。
    pub height: u32,
    /// データ（base64 にする前）。
    pub data: &'a [u8],
}

/// 置き直す配置（`a=p`）。いまのカーソルの位置に置く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// `i`。
    pub image_id: u32,
    /// `p`。0 なら書かない。
    pub placement_id: u32,
    /// `x`・`y`・`w`・`h`（画像のうち表示する部分）。0 のものは書かない。
    pub source: [u32; 4],
    /// `X`・`Y`（最初のセルの中のずれ）。0 のものは書かない。
    pub offset: [u32; 2],
    /// `c`・`r`。`None` なら書かない（書かれる側のセルの大きさで決め直す）。
    pub cells: Option<(u32, u32)>,
    /// `z`。0 なら書かない。
    pub z: i32,
    /// `U=1`（仮の配置）にするか。
    pub virtual_placement: bool,
}

/// 画像のデータを送る（`a=t`、返事はさせない）。base64 を [`IMAGE_CHUNK`] 字ずつに分け、続きがあれば
/// `m=1` でつなぐ。データが空なら何も書かない。
pub fn write_image(out: &mut Vec<u8>, image: &Image<'_>) {
    let data = crate::support::base64::encode(image.data);
    let chunks: Vec<&[u8]> = data.as_bytes().chunks(IMAGE_CHUNK).collect();
    for (k, chunk) in chunks.iter().enumerate() {
        let more = k + 1 < chunks.len();
        write_apc_start(out);
        let mut keys = Keys::new(out);
        if k == 0 {
            keys.byte(u8::from(GeneralKey::Action), u8::from(Action::Transmit));
            keys.number(u8::from(ImageKey::ImageId), image.id);
            keys.number(u8::from(TransmissionKey::Format), u32::from(image.format));
            if let Some(n) = image.number {
                keys.number(u8::from(ImageKey::ImageNumber), n);
            }
            if image.compressed {
                keys.byte(
                    u8::from(TransmissionKey::Compression),
                    u8::from(Compression::Zlib),
                );
            }
            keys.nonzero(u8::from(TransmissionKey::Width), image.width);
            keys.nonzero(u8::from(TransmissionKey::Height), image.height);
            keys.number(u8::from(GeneralKey::Quiet), u32::from(Quiet::ReportNothing));
            if more {
                keys.number(u8::from(TransmissionKey::More), u32::from(More::Remaining));
            }
        } else {
            let m = if more { More::Remaining } else { More::Last };
            keys.number(u8::from(TransmissionKey::More), u32::from(m));
        }
        out.push(CONTROL_DATA_END);
        out.extend_from_slice(chunk);
        write_st(out);
    }
}

/// 配置を、いまのカーソルの位置に置く（`a=p`。カーソルは動かさず、返事はさせない）。
pub fn write_placement(out: &mut Vec<u8>, p: &Placement) {
    write_apc_start(out);
    let mut keys = Keys::new(out);
    keys.byte(u8::from(GeneralKey::Action), u8::from(Action::Put));
    keys.number(u8::from(ImageKey::ImageId), p.image_id);
    keys.nonzero(u8::from(ImageKey::PlacementId), p.placement_id);
    for (key, v) in [
        (DisplayKey::SourceLeft, p.source[0]),
        (DisplayKey::SourceTop, p.source[1]),
        (DisplayKey::SourceWidth, p.source[2]),
        (DisplayKey::SourceHeight, p.source[3]),
        (DisplayKey::CellOffsetX, p.offset[0]),
        (DisplayKey::CellOffsetY, p.offset[1]),
    ] {
        keys.nonzero(u8::from(key), v);
    }
    if let Some((cols, rows)) = p.cells {
        keys.number(u8::from(DisplayKey::Columns), cols);
        keys.number(u8::from(DisplayKey::Rows), rows);
    }
    if p.z != 0 {
        keys.key(u8::from(DisplayKey::ZIndex));
        if p.z < 0 {
            keys.out.push(b'-');
        }
        write_decimal(keys.out, u64::from(p.z.unsigned_abs()));
    }
    if p.virtual_placement {
        keys.number(
            u8::from(DisplayKey::PlacementKind),
            u32::from(PlacementKind::Virtual),
        );
    }
    keys.number(
        u8::from(DisplayKey::CursorMovement),
        u32::from(CursorMovement::Stay),
    );
    keys.number(u8::from(GeneralKey::Quiet), u32::from(Quiet::ReportNothing));
    write_st(out);
}

fn write_apc_start(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), C1::Apc.esc_final(), APC_IDENTIFIER]);
}

fn write_st(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), C1::St.esc_final()]);
}

/// kitty graphics の制御データの `キー=値` を `,` で区切って書く。
struct Keys<'o> {
    out: &'o mut Vec<u8>,
    first: bool,
}

impl<'o> Keys<'o> {
    fn new(out: &'o mut Vec<u8>) -> Self {
        Keys { out, first: true }
    }

    fn key(&mut self, key: u8) {
        if !self.first {
            self.out.push(KEY_SEPARATOR);
        }
        self.first = false;
        self.out.extend_from_slice(&[key, KEY_VALUE_SEPARATOR]);
    }

    fn number(&mut self, key: u8, v: u32) {
        self.key(key);
        write_decimal(self.out, u64::from(v));
    }

    fn nonzero(&mut self, key: u8, v: u32) {
        if v != 0 {
            self.number(key, v);
        }
    }

    fn byte(&mut self, key: u8, v: u8) {
        self.key(key);
        self.out.push(v);
    }
}
