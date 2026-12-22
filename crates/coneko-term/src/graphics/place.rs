//! `a=p`・`a=T` の置き方の読み取りと、`a=d` の読み取り。

use super::keys::{Keys, Numbered};
use super::protocol::{send, Fail, Target, EINVAL};
use super::{Graphics, Image, Placement};
use terminal_control_functions::kitty::graphics::{
    CursorMovement, DeleteKey, DeleteTarget as Delete, DisplayKey, ImageKey, PlacementKind,
};

/// 1 つの配置が使うセルの数の上限（行も列も）。
const MAX_CELLS: u32 = 10_000;

/// 置き方のキー（読んだままの値。画像の大きさでの補正は [`resolve`]）。
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PlaceKeys {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    offset_x: u32,
    offset_y: u32,
    cols: u32,
    rows: u32,
    z: i32,
    placement_id: u32,
    no_move: bool,
    /// `U=1`: 画面に置かず、Unicode placeholder が引く仮の配置にする。
    virtual_placement: bool,
}

/// 画面に頼む仕事。
#[derive(Clone, Debug)]
pub(crate) enum Effect {
    /// カーソルの位置に置く。`move_cursor` は、置いたあとカーソルを動かすか。
    Place {
        placement: Placement,
        move_cursor: bool,
    },
    /// 消す。
    Delete(DeleteSpec),
}

/// `a=d` の対象。`x`・`y` は 1 始まり（kitty と同じ）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeleteTarget {
    /// 見えている配置すべて。
    All,
    /// 画像の配置。`placement` が 0 でなければその配置だけ。
    Image { id: u32, placement: u32 },
    /// カーソルのセルにかかる配置。
    Cursor,
    /// セル `(x, y)` にかかる配置。
    Cell { x: u32, y: u32 },
    /// セル `(x, y)` にかかり、`z` が合う配置。
    CellZ { x: u32, y: u32, z: i32 },
    /// 列 `x` にかかる配置。
    Column(u32),
    /// 行 `y` にかかる配置。
    Row(u32),
    /// `z` が合う配置。
    Z(i32),
}

/// `a=d` の中身。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DeleteSpec {
    pub target: DeleteTarget,
    /// 大文字: 配置が無くなった画像のデータも捨てる。
    pub free: bool,
}

impl PlaceKeys {
    pub(super) fn no_move(&self) -> bool {
        self.no_move
    }

    pub(super) fn placement_id(&self) -> u32 {
        self.placement_id
    }

    pub(super) fn is_virtual(&self) -> bool {
        self.virtual_placement
    }
}

/// 置き方を読む。読む順番（`z` が先）と誤りの文言は、返事を変えないために決まっている。
pub(super) fn parse_keys(
    image: Keys<'_, ImageKey>,
    display: Keys<'_, DisplayKey>,
) -> Result<PlaceKeys, Fail> {
    const INVALID: Fail = (EINVAL, "invalid placement key");
    let n = |key| display.number(key).map_err(|_| INVALID);
    let z = display
        .signed(DisplayKey::ZIndex)
        .map_err(|_| (EINVAL, "invalid z-index"))?
        .unwrap_or(0);
    Ok(PlaceKeys {
        x: n(DisplayKey::SourceLeft)?.unwrap_or(0),
        y: n(DisplayKey::SourceTop)?.unwrap_or(0),
        w: n(DisplayKey::SourceWidth)?.unwrap_or(0),
        h: n(DisplayKey::SourceHeight)?.unwrap_or(0),
        offset_x: n(DisplayKey::CellOffsetX)?.unwrap_or(0),
        offset_y: n(DisplayKey::CellOffsetY)?.unwrap_or(0),
        cols: n(DisplayKey::Columns)?.unwrap_or(0),
        rows: n(DisplayKey::Rows)?.unwrap_or(0),
        z,
        placement_id: image
            .number(ImageKey::PlacementId)
            .map_err(|_| INVALID)?
            .unwrap_or(0),
        // 規格に無い数（`C=2` など）は、既定（動かす）と同じに扱う。
        no_move: display.cursor_movement().map_err(|_| INVALID)?
            == Some(Numbered::Known(CursorMovement::Stay)),
        // 規格に無い数（`U=2` など）は、既定（画面に置く）と同じに扱う。
        virtual_placement: display.placement_kind().map_err(|_| INVALID)?
            == Some(Numbered::Known(PlacementKind::Virtual)),
    })
}

fn div_ceil(a: u64, b: u64) -> u64 {
    a.div_ceil(b.max(1))
}

/// 画像と置き方のキーから、配置（`col` は 0。あとで画面が決める）を作る。
pub(super) fn resolve(
    image: &Image,
    k: &PlaceKeys,
    placement_id: u32,
    cell: (u32, u32),
) -> Result<Placement, Fail> {
    let (iw, ih) = (image.width, image.height);
    let known = iw > 0 && ih > 0;
    if known && (k.x >= iw || k.y >= ih) {
        return Err((EINVAL, "source rectangle is outside the image"));
    }
    let clip = |start: u32, len: u32, total: u32| {
        if !known {
            len
        } else if len == 0 {
            total - start
        } else {
            len.min(total - start)
        }
    };
    let (sw, sh) = (clip(k.x, k.w, iw), clip(k.y, k.h, ih));
    let (cw, ch) = cell;
    let (offset_x, offset_y) = (k.offset_x.min(cw - 1), k.offset_y.min(ch - 1));
    let (sw64, sh64) = (u64::from(sw), u64::from(sh));
    let (cw64, ch64) = (u64::from(cw), u64::from(ch));
    let by_size = |px: u64, off: u64, cell: u64| div_ceil(px + off, cell);
    let (cols, rows) = match (k.cols, k.rows) {
        (0, 0) => (
            by_size(sw64, offset_x.into(), cw64),
            by_size(sh64, offset_y.into(), ch64),
        ),
        (c, 0) => {
            let c = u64::from(c);
            let r = if sw > 0 && sh > 0 {
                div_ceil(sh64 * c * cw64, sw64 * ch64)
            } else {
                1
            };
            (c, r)
        }
        (0, r) => {
            let r = u64::from(r);
            let c = if sw > 0 && sh > 0 {
                div_ceil(sw64 * r * ch64, sh64 * cw64)
            } else {
                1
            };
            (c, r)
        }
        (c, r) => (c.into(), r.into()),
    };
    let clamp = |n: u64| n.clamp(1, MAX_CELLS.into()) as u32;
    Ok(Placement {
        image_id: image.id,
        placement_id,
        col: 0,
        src_x: k.x,
        src_y: k.y,
        src_w: sw,
        src_h: sh,
        offset_x,
        offset_y,
        cols: clamp(cols),
        rows: clamp(rows),
        z: k.z,
        native_size: k.cols == 0 && k.rows == 0,
        dest_size: None,
    })
}

impl Graphics {
    /// `a=p`。画像を ID か番号で引いて置く。返事はここで返す。
    pub(super) fn place_command(
        &mut self,
        image: Keys<'_, ImageKey>,
        display: Keys<'_, DisplayKey>,
        target: Target,
        out: &mut Vec<u8>,
    ) {
        let result = self.place_inner(image, display, &target);
        match result {
            Ok((id, effect)) => {
                self.effects.extend(effect);
                send(&target, id, Ok(()), out);
            }
            Err((id, f)) => send(&target, id, Err(f), out),
        }
    }

    fn place_inner(
        &mut self,
        keys: Keys<'_, ImageKey>,
        display: Keys<'_, DisplayKey>,
        target: &Target,
    ) -> Result<(u32, Option<Effect>), (u32, Fail)> {
        if target.id != 0 && target.number != 0 {
            return Err((0, (EINVAL, "cannot specify both i and I")));
        }
        if target.id == 0 && target.number != 0 {
            self.charge_number_lookup();
        }
        let image = if target.id != 0 {
            self.get(target.id)
        } else if target.number != 0 {
            self.get_by_number(target.number)
        } else {
            return Err((0, (EINVAL, "image id or number is required")));
        };
        let id = image.map_or(0, |i| i.id);
        let Some(image) = image else {
            return Err((0, ("ENOENT", "image not found")));
        };
        let k = parse_keys(keys, display).map_err(|f| (id, f))?;
        let placement = resolve(image, &k, k.placement_id, self.cell_size).map_err(|f| (id, f))?;
        if k.is_virtual() {
            self.add_virtual(placement);
            return Ok((id, None));
        }
        Ok((
            id,
            Some(Effect::Place {
                placement,
                move_cursor: !k.no_move,
            }),
        ))
    }

    /// `a=d`。返事はしない（kitty も返さない）。`i`・`I`・`p` は宛先（`target`）の、読めない値を 0 と
    /// した値を使う。
    pub(super) fn delete_command(&mut self, keys: Keys<'_, DeleteKey>, image: &Target) {
        let key = |k| keys.number(k).ok().flatten().unwrap_or(0);
        let signed_z = || keys.signed(DeleteKey::Z).ok().flatten().unwrap_or(0);
        // 1 字でない値と知らない値は何もしない。
        let Some(delete) = keys.delete() else {
            return;
        };
        let target = match delete.target {
            Delete::All => DeleteTarget::All,
            Delete::Image => DeleteTarget::Image {
                id: image.id,
                placement: image.placement,
            },
            Delete::Number => {
                self.charge_number_lookup();
                let Some(img) = self.get_by_number(image.number) else {
                    return;
                };
                DeleteTarget::Image {
                    id: img.id,
                    placement: image.placement,
                }
            }
            Delete::Cursor => DeleteTarget::Cursor,
            Delete::Cell => DeleteTarget::Cell {
                x: key(DeleteKey::X),
                y: key(DeleteKey::Y),
            },
            Delete::CellZIndex => DeleteTarget::CellZ {
                x: key(DeleteKey::X),
                y: key(DeleteKey::Y),
                z: signed_z(),
            },
            Delete::Column => DeleteTarget::Column(key(DeleteKey::X)),
            Delete::Row => DeleteTarget::Row(key(DeleteKey::Y)),
            Delete::ZIndex => DeleteTarget::Z(signed_z()),
            // アニメーションのフレーム（`f`）は持たないので、消すものが無い。ID の範囲（`r`）は扱わない。
            Delete::Frames | Delete::IdRange => return,
        };
        // 仮の配置（U=1）は、ID か番号で消すときだけ消える（ほかの d= は触らない）。
        if let DeleteTarget::Image { id, placement } = target {
            self.charge(self.virtuals.len());
            self.virtuals
                .retain(|v| !(v.image_id == id && (placement == 0 || v.placement_id == placement)));
        }
        self.effects.push(Effect::Delete(DeleteSpec {
            target,
            free: delete.free,
        }));
    }
}
