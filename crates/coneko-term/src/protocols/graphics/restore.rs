//! 画面の復元（[`crate::Terminal::serialize`]）に使う、画像（[`write_image`]）と配置（[`write_placement`]）の
//! 書き出し。どちらも返事を抑え（`q=2`）、配置ではカーソルを動かさない（`C=1`）。APC を書く部品（[`Apc`]）は、
//! 返事の書き出し（`super::protocol`）も使う。

use crate::support::vt::sequence::write_decimal;
use terminal_control_functions::ecma48::{C0, C1};
use terminal_control_functions::kitty::graphics::{
    Action, Compression, CursorMovement, DisplayKey, Format, GeneralKey, ImageKey, More,
    PlacementKind, Quiet, TransmissionKey, APC_IDENTIFIER, CONTROL_DATA_END, KEY_SEPARATOR,
    KEY_VALUE_SEPARATOR,
};

/// 画像のデータを送るときの、1 つの APC に入れる base64 の字数（kitty の推奨と同じ）。
const IMAGE_CHUNK: usize = 4096;

/// 送り直す画像（`a=t`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Image<'a> {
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
pub(crate) struct Placement {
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
pub(crate) fn write_image(out: &mut Vec<u8>, image: &Image<'_>) {
    let data = crate::support::vt::base64::encode(image.data);
    let chunks = data.as_bytes().chunks(IMAGE_CHUNK);
    let count = chunks.len();
    for (k, chunk) in chunks.enumerate() {
        let more = k + 1 < count;
        let mut apc = Apc::start(out);
        if k == 0 {
            apc.byte(u8::from(GeneralKey::Action), u8::from(Action::Transmit));
            apc.number(u8::from(ImageKey::ImageId), image.id);
            apc.number(u8::from(TransmissionKey::Format), u32::from(image.format));
            if let Some(n) = image.number {
                apc.number(u8::from(ImageKey::ImageNumber), n);
            }
            if image.compressed {
                apc.byte(
                    u8::from(TransmissionKey::Compression),
                    u8::from(Compression::Zlib),
                );
            }
            apc.nonzero(u8::from(TransmissionKey::Width), image.width);
            apc.nonzero(u8::from(TransmissionKey::Height), image.height);
            apc.number(u8::from(GeneralKey::Quiet), u32::from(Quiet::ReportNothing));
            if more {
                apc.number(u8::from(TransmissionKey::More), u32::from(More::Remaining));
            }
        } else {
            let m = if more { More::Remaining } else { More::Last };
            apc.number(u8::from(TransmissionKey::More), u32::from(m));
        }
        apc.payload().extend_from_slice(chunk);
        apc.finish();
    }
}

/// 配置を、いまのカーソルの位置に置く（`a=p`。カーソルは動かさず、返事はさせない）。
pub(crate) fn write_placement(out: &mut Vec<u8>, p: &Placement) {
    let mut apc = Apc::start(out);
    apc.byte(u8::from(GeneralKey::Action), u8::from(Action::Put));
    apc.number(u8::from(ImageKey::ImageId), p.image_id);
    apc.nonzero(u8::from(ImageKey::PlacementId), p.placement_id);
    for (key, v) in [
        (DisplayKey::SourceLeft, p.source[0]),
        (DisplayKey::SourceTop, p.source[1]),
        (DisplayKey::SourceWidth, p.source[2]),
        (DisplayKey::SourceHeight, p.source[3]),
        (DisplayKey::CellOffsetX, p.offset[0]),
        (DisplayKey::CellOffsetY, p.offset[1]),
    ] {
        apc.nonzero(u8::from(key), v);
    }
    if let Some((cols, rows)) = p.cells {
        apc.number(u8::from(DisplayKey::Columns), cols);
        apc.number(u8::from(DisplayKey::Rows), rows);
    }
    if p.z != 0 {
        apc.key(u8::from(DisplayKey::ZIndex));
        if p.z < 0 {
            apc.out.push(b'-');
        }
        write_decimal(apc.out, u64::from(p.z.unsigned_abs()));
    }
    if p.virtual_placement {
        apc.number(
            u8::from(DisplayKey::PlacementKind),
            u32::from(PlacementKind::Virtual),
        );
    }
    apc.number(
        u8::from(DisplayKey::CursorMovement),
        u32::from(CursorMovement::Stay),
    );
    apc.number(u8::from(GeneralKey::Quiet), u32::from(Quiet::ReportNothing));
    apc.finish();
}

/// APC の開始から終端まで、制御データの `キー=値` を `,` で区切って書く。
pub(super) struct Apc<'o> {
    out: &'o mut Vec<u8>,
    first: bool,
}

impl<'o> Apc<'o> {
    pub(super) fn start(out: &'o mut Vec<u8>) -> Self {
        out.extend_from_slice(&[u8::from(C0::Esc), C1::Apc.esc_final(), APC_IDENTIFIER]);
        Self { out, first: true }
    }

    pub(super) fn payload(&mut self) -> &mut Vec<u8> {
        self.out.push(CONTROL_DATA_END);
        self.out
    }

    pub(super) fn finish(self) {
        self.out
            .extend_from_slice(&[u8::from(C0::Esc), C1::St.esc_final()]);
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

    pub(super) fn nonzero(&mut self, key: u8, v: u32) {
        if v != 0 {
            self.number(key, v);
        }
    }

    fn byte(&mut self, key: u8, v: u8) {
        self.key(key);
        self.out.push(v);
    }
}

#[cfg(test)]
mod tests {
    use super::{write_image, write_placement, Format, Image, Placement};
    use crate::terminal::decode::testing::{bytes, check_one, Check};
    use crate::terminal::decode::{Command, Decoder};

    /// 画像が一つの APC に収まる場合の制御情報とデータを確認する。空の画像は出力しない。
    #[test]
    fn image_in_one_chunk() {
        let image = Image {
            id: 7,
            number: Some(3),
            format: Format::Rgb,
            compressed: true,
            width: 2,
            height: 1,
            data: &[1, 2, 3, 4, 5, 6],
        };
        let b = bytes(|o| write_image(o, &image));
        assert_eq!(b, b"\x1b_Ga=t,i=7,f=24,I=3,o=z,s=2,v=1,q=2;AQIDBAUG\x1b\\");
        check_one(&b, |cmd| {
            let Command::Graphics(g) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
            assert_eq!(g.control(), b"a=t,i=7,f=24,I=3,o=z,s=2,v=1,q=2");
            assert_eq!(g.payload(), Some(b"AQIDBAUG".as_slice()));
        });

        let plain = Image {
            number: None,
            compressed: false,
            width: 0,
            height: 0,
            format: Format::Png,
            ..image
        };
        assert_eq!(
            bytes(|o| write_image(o, &plain)),
            b"\x1b_Ga=t,i=7,f=100,q=2;AQIDBAUG\x1b\\"
        );
        let empty = Image { data: &[], ..image };
        assert_eq!(bytes(|o| write_image(o, &empty)), b"");
    }

    /// 画像の分割境界をまたいで読み戻し、最初の APC だけに画像情報が付き、最後に継続指定が解除されることを確認する。
    #[test]
    fn image_in_chunks() {
        // base64 で 4096 + 4096 + 4 字。
        let data = vec![0u8; 3 * (2 * 4096 / 4 + 1)];
        let image = Image {
            id: 1,
            number: None,
            format: Format::Rgba,
            compressed: false,
            width: 0,
            height: 0,
            data: &data,
        };
        let b = bytes(|o| write_image(o, &image));
        let a = "A".repeat(4096);
        let want =
            format!("\x1b_Ga=t,i=1,f=32,q=2,m=1;{a}\x1b\\\x1b_Gm=1;{a}\x1b\\\x1b_Gm=0;AAAA\x1b\\");
        assert_eq!(b, want.as_bytes());
        let mut chunks = Vec::new();
        Decoder::new().advance(
            &mut Check(|cmd: Command<'_>| {
                let Command::Graphics(g) = cmd else {
                    panic!("想定外の命令: {cmd:?}")
                };
                chunks.push((g.control().to_vec(), g.payload().unwrap().len()));
            }),
            &b,
        );
        assert_eq!(
            chunks,
            [
                (b"a=t,i=1,f=32,q=2,m=1".to_vec(), 4096),
                (b"m=1".to_vec(), 4096),
                (b"m=0".to_vec(), 4),
            ]
        );
    }

    /// 画像の切り出し範囲や負の重なり順を確認し、通常配置と仮配置の出力を区別する。
    #[test]
    fn placements() {
        let p = Placement {
            image_id: 7,
            placement_id: 1,
            source: [3, 4, 10, 12],
            offset: [2, 3],
            cells: Some((2, 2)),
            z: -1,
            virtual_placement: false,
        };
        let b = bytes(|o| write_placement(o, &p));
        assert_eq!(
            b,
            b"\x1b_Ga=p,i=7,p=1,x=3,y=4,w=10,h=12,X=2,Y=3,c=2,r=2,z=-1,C=1,q=2\x1b\\"
        );
        check_one(&b, |cmd| {
            let Command::Graphics(g) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
            assert_eq!(
                g.control(),
                b"a=p,i=7,p=1,x=3,y=4,w=10,h=12,X=2,Y=3,c=2,r=2,z=-1,C=1,q=2"
            );
            assert_eq!(g.payload(), None);
        });

        let bare = Placement {
            image_id: 5,
            placement_id: 0,
            source: [0; 4],
            offset: [0; 2],
            cells: None,
            z: 0,
            virtual_placement: false,
        };
        assert_eq!(
            bytes(|o| write_placement(o, &bare)),
            b"\x1b_Ga=p,i=5,C=1,q=2\x1b\\"
        );
        let virtual_placement = Placement {
            cells: Some((2, 1)),
            z: 4,
            virtual_placement: true,
            ..bare
        };
        assert_eq!(
            bytes(|o| write_placement(o, &virtual_placement)),
            b"\x1b_Ga=p,i=5,c=2,r=1,z=4,U=1,C=1,q=2\x1b\\"
        );
    }
}
