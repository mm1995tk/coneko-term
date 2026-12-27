//! 画面の復元（[`crate::Terminal::serialize`]）に使う、画像（[`write_image`]）と配置（[`write_placement`]）、配置の削除
//! （[`write_delete_placement`]）の書き出し。どれも返事を抑え（`q=2`）、配置ではカーソルを動かさない（`C=1`）。

use terminal_specs::spec::kitty::graphics::{
    write_command, Action, Compression, ControlValue, CursorMovement, DeleteKey, DeleteTarget,
    DisplayKey, Format, GeneralKey, ImageKey, More, PlacementKind, Quiet, TransmissionKey,
};

/// 画像のデータを送るときの、1 つの APC に入れるデータの大きさ（base64 にすると 4096 字。kitty の推奨と同じ）。
const IMAGE_CHUNK: usize = 4096 / 4 * 3;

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

/// 置き直す配置（`a=p`）。いまのカーソルの位置か、ほかの配置を基準に置く。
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
    /// `c`・`r`。0 のものは書かない（書かれる側のセルの大きさと縦横比で決め直す）。
    pub cells: [u32; 2],
    /// `z`。0 なら書かない。
    pub z: i32,
    /// `U=1`（仮の配置）にするか。
    pub virtual_placement: bool,
    /// ほかの配置を基準に置くときの、親とずれ。
    pub parent: Option<Parent>,
}

/// 基準にする配置と、その左上のセルからのずれ（セル）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Parent {
    /// `P`。
    pub image_id: u32,

    /// `Q`。
    pub placement_id: u32,

    /// `H`。0 なら書かない。
    pub columns: i32,

    /// `V`。0 なら書かない。
    pub rows: i32,
}

/// 画像のデータを送る（`a=t`、返事はさせない）。[`IMAGE_CHUNK`] ずつに分け、続きがあれば `m=1` でつなぐ。
/// データが空なら何も書かない。
pub(crate) fn write_image(out: &mut Vec<u8>, image: &Image<'_>) {
    let first = [
        letter(GeneralKey::Action, Action::Transmit),
        number(ImageKey::ImageId, image.id),
        number(TransmissionKey::Format, u32::from(image.format)),
    ]
    .into_iter()
    .chain(image.number.map(|n| number(ImageKey::ImageNumber, n)))
    .chain(
        image
            .compressed
            .then(|| letter(TransmissionKey::Compression, Compression::Zlib)),
    )
    .chain(nonzero(TransmissionKey::Width, image.width))
    .chain(nonzero(TransmissionKey::Height, image.height))
    .chain([number(GeneralKey::Quiet, u32::from(Quiet::ReportNothing))]);
    let mut chunks = image.data.chunks(IMAGE_CHUNK).peekable();

    let Some(chunk) = chunks.next() else {
        return;
    };
    let more = chunks
        .peek()
        .map(|_| number(TransmissionKey::More, u32::from(More::Remaining)));
    write_command(out, first.chain(more), chunk);

    while let Some(chunk) = chunks.next() {
        let more = if chunks.peek().is_some() {
            More::Remaining
        } else {
            More::Last
        };
        write_command(out, [number(TransmissionKey::More, u32::from(more))], chunk);
    }
}

/// 配置を、いまのカーソルの位置か、ほかの配置を基準に置く（`a=p`。カーソルは動かさず、返事はさせない）。
pub(crate) fn write_placement(out: &mut Vec<u8>, p: &Placement) {
    let [source_x, source_y, source_width, source_height] = p.source;
    let [offset_x, offset_y] = p.offset;
    let [columns, rows] = p.cells;
    let control = [
        Some(letter(GeneralKey::Action, Action::Put)),
        Some(number(ImageKey::ImageId, p.image_id)),
        nonzero(ImageKey::PlacementId, p.placement_id),
        nonzero(DisplayKey::SourceLeft, source_x),
        nonzero(DisplayKey::SourceTop, source_y),
        nonzero(DisplayKey::SourceWidth, source_width),
        nonzero(DisplayKey::SourceHeight, source_height),
        nonzero(DisplayKey::CellOffsetX, offset_x),
        nonzero(DisplayKey::CellOffsetY, offset_y),
        nonzero(DisplayKey::Columns, columns),
        nonzero(DisplayKey::Rows, rows),
        nonzero(DisplayKey::ZIndex, p.z),
        p.virtual_placement
            .then(|| number(DisplayKey::PlacementKind, u32::from(PlacementKind::Virtual))),
        p.parent
            .map(|parent| number(DisplayKey::ParentImageId, parent.image_id)),
        p.parent
            .map(|parent| number(DisplayKey::ParentPlacementId, parent.placement_id)),
        p.parent
            .and_then(|parent| nonzero(DisplayKey::HorizontalOffset, parent.columns)),
        p.parent
            .and_then(|parent| nonzero(DisplayKey::VerticalOffset, parent.rows)),
        Some(number(
            DisplayKey::CursorMovement,
            u32::from(CursorMovement::Stay),
        )),
        Some(number(GeneralKey::Quiet, u32::from(Quiet::ReportNothing))),
    ];
    write_command(out, control.into_iter().flatten(), b"");
}

/// 画像 `image_id` の、番号 `placement_id`（0 でないこと）の配置を消す（`a=d`）。画像のデータは残す。
pub(crate) fn write_delete_placement(out: &mut Vec<u8>, image_id: u32, placement_id: u32) {
    let control = [
        letter(GeneralKey::Action, Action::Delete),
        letter(DeleteKey::Target, DeleteTarget::Image),
        number(ImageKey::ImageId, image_id),
        number(ImageKey::PlacementId, placement_id),
        number(GeneralKey::Quiet, u32::from(Quiet::ReportNothing)),
    ];
    write_command(out, control, b"");
}

fn letter(key: impl Into<u8>, value: impl Into<u8>) -> (u8, ControlValue) {
    (key.into(), ControlValue::Letter(value.into()))
}

fn number(key: impl Into<u8>, value: impl Into<i64>) -> (u8, ControlValue) {
    (key.into(), ControlValue::Number(value.into()))
}

/// 0 なら `None`（キーを書かない）。
fn nonzero(key: impl Into<u8>, value: impl Into<i64>) -> Option<(u8, ControlValue)> {
    let value = value.into();
    (value != 0).then(|| number(key, value))
}

#[cfg(test)]
mod tests {
    use super::{write_image, write_placement, Format, Image, Parent, Placement};
    use crate::semantics::display::graphics::command::from_apc;
    use crate::vt::parser::{read_each, Sequence};
    use crate::vt::sequence::bytes;

    /// 読んだ画像の命令の制御データと、`;` の後のペイロード。どれも画像の命令でなければ panic する。
    fn read(bytes: &[u8]) -> Vec<(Vec<u8>, Option<Vec<u8>>)> {
        read_each(bytes, |s| {
            let Sequence::Apc { data } = s else {
                panic!("想定外の命令: {s:?}")
            };
            let g = from_apc(data).expect("画像の命令");
            (g.control().to_vec(), g.payload().map(<[u8]>::to_vec))
        })
    }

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
        assert_eq!(
            read(&b),
            [(
                b"a=t,i=7,f=24,I=3,o=z,s=2,v=1,q=2".to_vec(),
                Some(b"AQIDBAUG".to_vec())
            )]
        );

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
        let chunks: Vec<_> = read(&b)
            .into_iter()
            .map(|(control, payload)| (control, payload.unwrap().len()))
            .collect();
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
            cells: [2, 2],
            z: -1,
            virtual_placement: false,
            parent: None,
        };
        let b = bytes(|o| write_placement(o, &p));
        assert_eq!(
            b,
            b"\x1b_Ga=p,i=7,p=1,x=3,y=4,w=10,h=12,X=2,Y=3,c=2,r=2,z=-1,C=1,q=2\x1b\\"
        );
        assert_eq!(
            read(&b),
            [(
                b"a=p,i=7,p=1,x=3,y=4,w=10,h=12,X=2,Y=3,c=2,r=2,z=-1,C=1,q=2".to_vec(),
                None
            )]
        );

        let bare = Placement {
            image_id: 5,
            placement_id: 0,
            source: [0; 4],
            offset: [0; 2],
            cells: [0, 0],
            z: 0,
            virtual_placement: false,
            parent: None,
        };
        assert_eq!(
            bytes(|o| write_placement(o, &bare)),
            b"\x1b_Ga=p,i=5,C=1,q=2\x1b\\"
        );
        let virtual_placement = Placement {
            cells: [2, 1],
            z: 4,
            virtual_placement: true,
            ..bare
        };
        assert_eq!(
            bytes(|o| write_placement(o, &virtual_placement)),
            b"\x1b_Ga=p,i=5,c=2,r=1,z=4,U=1,C=1,q=2\x1b\\"
        );
        let relative = Placement {
            parent: Some(Parent {
                image_id: 7,
                placement_id: 1,
                columns: -2,
                rows: 0,
            }),
            ..bare
        };
        assert_eq!(
            bytes(|o| write_placement(o, &relative)),
            b"\x1b_Ga=p,i=5,P=7,Q=1,H=-2,C=1,q=2\x1b\\"
        );
    }
}
