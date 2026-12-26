//! 画像の配置: 置く命令（`a=p`・`a=T`）と消す命令（`a=d`）の読み取り、読み取った仕事を画面に当てること、捨てた画像や
//! 親の無くなった配置の片付け、画面に置いた配置の一覧（[`placements`]）。

use super::animation::reference_error;
use super::command::Exec;
use super::command::{send, Fail, Target, EINVAL};
use super::keys::{Keys, Numbered};
use super::{placeholder, PlacedImage};
use crate::terminal::images::{Image, Images, VirtualPlacement};
use crate::terminal::screen::{
    AutoSide, Feed, Placement, PlacementName, RelativePlacement, Screen, MAX_RELATIVES,
};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use terminal_specs::spec::kitty::graphics::{
    delete_frames, CursorMovement, DeleteKey, DeleteTarget as Delete, DisplayKey, ImageKey,
    PlacementKind, MIN_RELATIVE_CHAIN, PARENT_CYCLE, PARENT_NOT_FOUND, PARENT_TOO_DEEP,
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
    /// ほかの配置を基準に置くときの、親とずれ。
    parent: Option<Parent>,
}

/// 基準にする配置（`P`・`Q`）と、その左上のセルからのずれ（`H`・`V`）。
#[derive(Clone, Copy, Debug)]
struct Parent {
    image_id: u32,
    /// 0 なら、その画像のいちばん古い配置。
    placement_id: u32,
    columns: i32,
    rows: i32,
}

/// 画面に頼む仕事。命令を読んだときにためておき、[`apply_effects`] が画面に当てる。
#[derive(Clone, Debug)]
pub(super) enum Effect {
    /// カーソルの位置に置く。`move_cursor` は、置いたあとカーソルを動かすか。
    Place {
        placement: Placement,
        move_cursor: bool,
    },
    /// ほかの配置を基準に置く。カーソルは動かさない。
    PlaceRelative(RelativePlacement),
    /// 消す。
    Delete(DeleteSpec),
}

/// `a=d` の対象。`x`・`y` は 1 始まり（kitty と同じ）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DeleteTarget {
    /// 見えている配置すべて。
    All,
    /// 画像の配置。`placement` が 0 でなければその配置だけ。
    Image { id: u32, placement: u32 },
    /// ID がこの範囲の画像の配置。
    IdRange(RangeInclusive<u32>),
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DeleteSpec {
    pub target: DeleteTarget,
    /// 大文字: 配置が無くなった画像のデータも捨てる。
    pub free: bool,
}

impl PlaceKeys {
    pub(super) fn placement_id(&self) -> u32 {
        self.placement_id
    }

    pub(super) fn without_placement_id(self) -> Self {
        PlaceKeys {
            placement_id: 0,
            ..self
        }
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
    // 規格に無い数（`U=2` など）は、kitty と同じく仮の配置として扱う。
    let virtual_placement =
        display.placement_kind().map_err(|_| INVALID)? != Numbered::Known(PlacementKind::Normal);
    let image_id = n(DisplayKey::ParentImageId)?.unwrap_or(0);
    let placement_id = n(DisplayKey::ParentPlacementId)?.unwrap_or(0);
    let offset = |key| display.signed(key).map_err(|_| INVALID);
    let parent = Parent {
        image_id,
        placement_id,
        columns: offset(DisplayKey::HorizontalOffset)?.unwrap_or(0),
        rows: offset(DisplayKey::VerticalOffset)?.unwrap_or(0),
    };
    // `P` が無ければ、kitty と同じく `Q` だけを書いても相対の配置にしない
    let is_relative = parent.image_id != 0;
    if is_relative && virtual_placement {
        return Err((EINVAL, "a virtual placement cannot be relative"));
    }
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
            == Numbered::Known(CursorMovement::Stay),
        virtual_placement,
        parent: is_relative.then_some(parent),
    })
}

fn div_ceil(a: u64, b: u64) -> u64 {
    a.div_ceil(b.max(1))
}

/// 画像と置き方のキーから、配置（`col` と `order` は 0。あとで決める）を作る。
pub(super) fn resolve(image: &Image, k: &PlaceKeys, cell: (u32, u32)) -> Result<Placement, Fail> {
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
        placement_id: k.placement_id,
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
        auto_side: match (k.cols, k.rows) {
            (0, 1..) if known => Some(AutoSide::Cols),
            (1.., 0) if known => Some(AutoSide::Rows),
            _ => None,
        },
        order: 0,
    })
}

/// `c` か `r` の片方だけで置いた配置の描く大きさ（画素）。書かれた側はセルの境目まで、もう片方は元の部分の
/// 縦横比から決める（kitty と同じ）。セルの大きさが変わったら決め直すので、配置を読むたびに計算する。
fn aspect_size(p: &Placement, cell: (u32, u32)) -> Option<(u32, u32)> {
    let side = |cells: u32, cell: u32, offset: u32| {
        (u128::from(cells) * u128::from(cell))
            .saturating_sub(offset.into())
            .clamp(1, u32::MAX.into())
    };
    // 四捨五入する。
    let scaled = |n: u128, to: u32, from: u32| {
        let from = u128::from(from.max(1));
        ((n * u128::from(to) * 2 + from) / (from * 2)).max(1)
    };
    let (w, h) = match p.auto_side? {
        AutoSide::Rows => {
            let w = side(p.cols, cell.0, p.offset_x);
            (w, scaled(w, p.src_h, p.src_w))
        }
        AutoSide::Cols => {
            let h = side(p.rows, cell.1, p.offset_y);
            (scaled(h, p.src_w, p.src_h), h)
        }
    };
    let clamp = |n: u128| u32::try_from(n).unwrap_or(u32::MAX);
    Some((clamp(w), clamp(h)))
}

/// 決めた配置を、仮の配置（`U=1`）にする。仮の配置は画面に置かないので、列（`resolve` では常に 0）と、
/// 描く大きさの決め方（画素のままか・画素で決めた大きさか。placeholder が枠から決める）を捨てる。
pub(super) fn into_virtual(p: Placement) -> VirtualPlacement {
    let Placement {
        image_id,
        placement_id,
        col: _,
        src_x,
        src_y,
        src_w,
        src_h,
        offset_x,
        offset_y,
        cols,
        rows,
        z,
        native_size: _,
        dest_size: _,
        auto_side: _,
        order,
    } = p;
    VirtualPlacement {
        image_id,
        placement_id,
        src_x,
        src_y,
        src_w,
        src_h,
        offset_x,
        offset_y,
        cols,
        rows,
        z,
        order,
    }
}

impl Exec<'_> {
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
            Ok(id) => send(&target, id, Ok(()), out),
            Err((id, f)) => send(&target, id, Err(f), out),
        }
    }

    fn place_inner(
        &mut self,
        keys: Keys<'_, ImageKey>,
        display: Keys<'_, DisplayKey>,
        target: &Target,
    ) -> Result<u32, (u32, Fail)> {
        if target.id != 0 && target.number != 0 {
            return Err((0, (EINVAL, "cannot specify both i and I")));
        }
        if target.id == 0 && target.number != 0 {
            self.images.charge_number_lookup();
        }
        let image = if target.id != 0 {
            self.images.get(target.id)
        } else if target.number != 0 {
            self.images.get_by_number(target.number)
        } else {
            return Err((0, (EINVAL, "image id or number is required")));
        };
        let id = image.map_or(0, |i| i.id);
        let Some(image) = image else {
            return Err((0, ("ENOENT", "image not found")));
        };
        let k = parse_keys(keys, display).map_err(|f| (id, f))?;
        let placement = resolve(image, &k, self.images.cell_size()).map_err(|f| (id, f))?;
        self.put(placement, &k).map_err(|f| (id, f))?;
        Ok(id)
    }

    /// 決めた配置を、キーが選んだ置き方（画面・仮の配置・ほかの配置を基準）で置く。
    pub(super) fn put(&mut self, mut placement: Placement, k: &PlaceKeys) -> Result<(), Fail> {
        if let Some(parent) = k.parent {
            // 送り直した画像や捨てた画像の配置を、親にしない
            settle(self.images, self.screen);
            let name = self.find_parent(parent.image_id, parent.placement_id)?;
            self.check_parent(placement.name(), name)?;
            self.effects.push(Effect::PlaceRelative(RelativePlacement {
                placement,
                parent: name,
                columns: parent.columns,
                rows: parent.rows,
            }));
        } else if k.virtual_placement {
            // 送り直す前の画像の配置から、順番を引き継がない
            drop_removed(self.images, self.screen);
            placement.order = order(self.images, self.screen, &placement);
            if placement.placement_id != 0 {
                self.screen.remove_placement(placement.name());
            }
            self.images.add_virtual(into_virtual(placement));
        } else {
            self.effects.push(Effect::Place {
                placement,
                move_cursor: !k.no_move,
            });
        }
        Ok(())
    }

    /// `P` と `Q` が指す、今の画面の配置か仮の配置。`Q` が無ければ（0 なら）、kitty と同じく、その画像の
    /// いちばん古い配置。
    fn find_parent(&mut self, image_id: u32, placement_id: u32) -> Result<PlacementName, Fail> {
        let found = if placement_id != 0 {
            let name = PlacementName::new(image_id, placement_id, 0);
            (is_virtual(self.images, name) || self.screen.placement_order(name).is_some())
                .then_some(name)
        } else {
            self.images.charge(self.images.virtuals().len());
            let virtuals = self.images.virtuals().iter();
            virtuals
                .filter(|v| v.image_id == image_id)
                .map(|v| (v.order, virtual_name(v)))
                .chain(self.screen.oldest_placement(image_id))
                .min_by_key(|&(order, _)| order)
                .map(|(_, name)| name)
        };
        found.ok_or((PARENT_NOT_FOUND, "parent placement not found"))
    }

    /// 配置 `name` を、今ある配置 `parent` を親にして置けるか。
    fn check_parent(&mut self, name: PlacementName, parent: PlacementName) -> Result<(), Fail> {
        if self.screen.makes_cycle(name, parent) {
            return Err((PARENT_CYCLE, "the placement would be its own ancestor"));
        }
        if self.screen.chain_length(name, parent) > MIN_RELATIVE_CHAIN {
            return Err((PARENT_TOO_DEEP, "too many levels of relative placements"));
        }
        let relatives = self.screen.relatives();
        let replaces = relatives.iter().any(|r| r.placement.name() == name);
        if relatives.len() >= MAX_RELATIVES && !replaces {
            return Err(("ENOSPC", "too many relative placements"));
        }
        Ok(())
    }

    /// `a=d`。返事は、断ったときだけする（kitty は、消したことの返事をしない）。
    pub(super) fn delete_command(
        &mut self,
        image: Keys<'_, ImageKey>,
        keys: Keys<'_, DeleteKey>,
        target: &Target,
        out: &mut Vec<u8>,
    ) {
        if let Err(f) = self.delete(image, keys, target) {
            send(target, 0, Err(f), out);
        }
    }

    fn delete(
        &mut self,
        image_keys: Keys<'_, ImageKey>,
        keys: Keys<'_, DeleteKey>,
        image: &Target,
    ) -> Result<(), Fail> {
        const INVALID: Fail = (EINVAL, "invalid delete key");
        if image.id != 0 && image.number != 0 {
            return Err((EINVAL, "cannot specify both i and I"));
        }
        // 読めない値を 0 として扱うと、書かれたものと違う配置を消す。
        let placement = || {
            image_keys
                .number(ImageKey::PlacementId)
                .map(Option::unwrap_or_default)
                .map_err(|_| INVALID)
        };
        let key = |k| {
            keys.number(k)
                .map(Option::unwrap_or_default)
                .map_err(|_| INVALID)
        };
        let signed_z = || {
            keys.signed(DeleteKey::Z)
                .map(Option::unwrap_or_default)
                .map_err(|_| INVALID)
        };
        // 1 字でない値と知らない値は何もしない。
        let Some(delete) = keys.delete() else {
            return Ok(());
        };
        let target = match delete.target {
            Delete::All => DeleteTarget::All,
            Delete::Image => DeleteTarget::Image {
                id: image.id,
                placement: placement()?,
            },
            Delete::Number => {
                let placement = placement()?;
                self.images.charge_number_lookup();
                let Some(img) = self.images.get_by_number(image.number) else {
                    return Ok(());
                };
                DeleteTarget::Image {
                    id: img.id,
                    placement,
                }
            }
            Delete::Cursor => DeleteTarget::Cursor,
            Delete::Cell => DeleteTarget::Cell {
                x: key(DeleteKey::X)?,
                y: key(DeleteKey::Y)?,
            },
            Delete::CellZIndex => DeleteTarget::CellZ {
                x: key(DeleteKey::X)?,
                y: key(DeleteKey::Y)?,
                z: signed_z()?,
            },
            Delete::Column => DeleteTarget::Column(key(DeleteKey::X)?),
            Delete::Row => DeleteTarget::Row(key(DeleteKey::Y)?),
            Delete::ZIndex => DeleteTarget::Z(signed_z()?),
            Delete::IdRange => DeleteTarget::IdRange(key(DeleteKey::X)?..=key(DeleteKey::Y)?),
            Delete::Frames => {
                let frame = keys.frame().map_err(|_| INVALID)?.unwrap_or(1);
                return delete_frames(image.id, image.number, delete.free, |image, free| {
                    self.delete_frame(image, frame, free)
                })
                .map_err(|e| (EINVAL, reference_error(e)))?;
            }
        };
        self.effects.push(Effect::Delete(DeleteSpec {
            target,
            free: delete.free,
        }));
        Ok(())
    }
}

// ---- 画面に当てる（命令が頼んだ仕事・捨てた画像）と、画面の配置を読む ----

/// 捨てた画像の配置を消し、命令が頼んだ仕事（置く、消す）を画面に当てる。配置のあとのカーソルの
/// 行送りのうち、その場で終わらなかった分を返す（呼ぶ側が 1 歩ずつ送る）。
pub(super) fn apply_effects(
    images: &mut Images,
    screen: &mut Screen,
    effects: Vec<Effect>,
) -> Option<Feed> {
    let mut rest = None;
    settle(images, screen);
    for effect in effects {
        match effect {
            Effect::Place {
                mut placement,
                move_cursor,
            } => {
                let c = screen.cursor();
                let (cols, rows) = (placement.cols as usize, placement.rows as usize);
                placement.col = c.x;
                placement.order = order(images, screen, &placement);
                if placement.placement_id != 0 {
                    images.remove_virtuals(placement.image_id, placement.placement_id);
                }
                screen.add_placement(placement);
                if move_cursor {
                    // カーソルを下げる所だけをその場でし、送る行は 1 歩ずつ送る（行送りは
                    // カーソルを動かさないので、先にカーソルを右へ動かしても同じ）。
                    let feed = screen.feed_start(rows.saturating_sub(1));
                    let y = screen.cursor().y;
                    screen.set_cursor(c.x.saturating_add(cols), y);
                    if !feed.is_done() {
                        debug_assert!(rest.is_none());
                        rest = Some(feed);
                    }
                }
            }
            Effect::PlaceRelative(mut relative) => {
                let placement = &mut relative.placement;
                placement.order = order(images, screen, placement);
                if placement.placement_id != 0 {
                    images.remove_virtuals(placement.image_id, placement.placement_id);
                }
                screen.add_relative(relative);
            }
            Effect::Delete(spec) => delete_placements(images, screen, spec),
        }
        settle(images, screen);
    }
    rest
}

/// `a=d`。画面の配置を消し、大文字なら、配置（仮の配置も数える）の無くなった画像も捨てる。
fn delete_placements(images: &mut Images, screen: &mut Screen, spec: DeleteSpec) {
    let rows = screen.rows() as i64;
    let c = screen.cursor();
    // 見えている画面にかかるか。
    let visible = |row: i64, p: &Placement| row + i64::from(p.rows) > 0 && row < rows;
    // 画面のセル (x, y)（0 始まり）にかかるか。
    let covers = |row: i64, col: i64, p: &Placement, x: i64, y: i64| {
        row <= y && y < row + i64::from(p.rows) && col <= x && x < col + i64::from(p.cols)
    };
    // 1 始まりの値を 0 始まりに（0 は 1 と同じ）。
    let cell = |v: u32| i64::from(v.max(1) - 1);
    let hit = |row: i64, col: i64, p: &Placement| match &spec.target {
        DeleteTarget::All => visible(row, p),
        &DeleteTarget::Image { id, placement } => {
            p.image_id == id && (placement == 0 || p.placement_id == placement)
        }
        DeleteTarget::IdRange(ids) => ids.contains(&p.image_id),
        DeleteTarget::Cursor => visible(row, p) && covers(row, col, p, c.x as i64, c.y as i64),
        &DeleteTarget::Cell { x, y } => visible(row, p) && covers(row, col, p, cell(x), cell(y)),
        &DeleteTarget::CellZ { x, y, z } => {
            visible(row, p) && p.z == z && covers(row, col, p, cell(x), cell(y))
        }
        &DeleteTarget::Column(x) => {
            let x = cell(x);
            visible(row, p) && col <= x && x < col + i64::from(p.cols)
        }
        &DeleteTarget::Row(y) => {
            let y = cell(y);
            visible(row, p) && row <= y && y < row + i64::from(p.rows)
        }
        &DeleteTarget::Z(z) => visible(row, p) && p.z == z,
    };
    // 相対の配置の位置は親から決まるので、親を消す前に選ぶ
    let relatives = relatives_to_delete(images, screen, &spec.target, hit);
    let mut ids = screen.retain_placements(|row, p| !hit(row, p.col as i64, p));
    if let Some(relatives) = relatives {
        let mut relatives = relatives.into_iter();
        ids.extend(screen.retain_relatives(|_| !relatives.next().unwrap_or(false)));
    }
    // 仮の配置（U=1）は、ID か番号で消すときだけ消える（ほかの d= は触らない）。
    // 配置の番号が無ければ、配置の無い画像も捨てる対象にする。
    match &spec.target {
        &DeleteTarget::Image { id, placement } => {
            if images.remove_virtuals(id, placement) || placement == 0 {
                ids.push(id);
            }
        }
        DeleteTarget::IdRange(range) => {
            images.remove_virtuals_of(range);
            ids.extend(images.ids_in(range));
        }
        DeleteTarget::All
        | DeleteTarget::Cursor
        | DeleteTarget::Cell { .. }
        | DeleteTarget::CellZ { .. }
        | DeleteTarget::Column(_)
        | DeleteTarget::Row(_)
        | DeleteTarget::Z(_) => {}
    }
    if spec.free {
        free_unplaced(images, screen, ids);
    }
}

/// 削除 `target` で消す、今の画面の相対の配置（足した順に、消すなら `true`）。`hit` は、その位置（行, 列）の
/// 配置を消すか。位置によらない条件で外れる配置しか無ければ、位置を求めずに `None` を返す。
fn relatives_to_delete(
    images: &mut Images,
    screen: &Screen,
    target: &DeleteTarget,
    hit: impl Fn(i64, i64, &Placement) -> bool,
) -> Option<Vec<bool>> {
    let by_name = matches!(
        target,
        DeleteTarget::Image { .. } | DeleteTarget::IdRange(_)
    );
    let may_hit = |p: &Placement| match target {
        DeleteTarget::Image { .. } | DeleteTarget::IdRange(_) => hit(0, 0, p),
        &DeleteTarget::CellZ { z, .. } | &DeleteTarget::Z(z) => p.z == z,
        DeleteTarget::All
        | DeleteTarget::Cursor
        | DeleteTarget::Cell { .. }
        | DeleteTarget::Column(_)
        | DeleteTarget::Row(_) => true,
    };
    let relatives = screen.relatives();
    images.charge(relatives.len());
    if !relatives.iter().any(|r| may_hit(&r.placement)) {
        return None;
    }
    // 仮の配置の名前の表を作り、相対の配置ごとに親をたどって表を引く
    images.charge_names(images.virtuals().len());
    images.charge_names(relatives.len().saturating_mul(MIN_RELATIVE_CHAIN + 2));
    let lines = screen.scrollback_len() + screen.rows();
    images.charge(lines);
    if !virtual_parents(images, screen).is_empty() {
        // 仮の配置を引く表を作り、全部の行の placeholder の字を読む
        images.charge_names(images.virtuals().len());
        // placeholder の字 1 つごとに表を引くので、セル 1 つを 1 と数える
        images.charge_names(screen.cols().saturating_mul(lines));
    }
    let doomed = relative_positions(images, screen)
        .into_iter()
        .map(|(at, r)| match at {
            Some((row, col)) => hit(row, col, &r.placement),
            // 位置が決まらない配置は、名指しでだけ消える
            None => by_name && hit(0, 0, &r.placement),
        })
        .collect();
    Some(doomed)
}

/// 画像 `ids` のうち、配置（仮の配置も数える）の無いものを捨てる。
fn free_unplaced(images: &mut Images, screen: &mut Screen, mut ids: Vec<u32>) {
    images.charge_freed(ids.len());
    ids.sort_unstable();
    ids.dedup();
    for id in ids {
        if !screen.image_is_placed(id) && !images.has_virtual_of(id) {
            images.remove(id);
        }
    }
}

/// これから置く配置の順番。同じ番号の配置があれば、その順番を引き継ぐ（kitty と同じ）。
fn order(images: &mut Images, screen: &mut Screen, placement: &Placement) -> u64 {
    let replaced = (placement.placement_id != 0)
        .then(|| {
            images.charge(images.virtuals().len());
            let name = placement.name();
            let virtuals = images.virtuals().iter();
            virtuals
                .filter(|v| virtual_name(v) == name)
                .map(|v| v.order)
                .next()
                .or_else(|| screen.placement_order(name))
        })
        .flatten();
    replaced.unwrap_or_else(|| images.next_order())
}

/// 仮の配置の名前。
pub(crate) fn virtual_name(v: &VirtualPlacement) -> PlacementName {
    PlacementName::new(v.image_id, v.placement_id, v.order)
}

/// 名前が仮の配置のものか。仮の配置の一覧をなめる分の仕事量を足す。
fn is_virtual(images: &mut Images, name: PlacementName) -> bool {
    images.charge(images.virtuals().len());
    images.virtuals().iter().any(|v| virtual_name(v) == name)
}

/// 仮の配置の名前の集合。
fn virtual_names(images: &Images) -> HashSet<PlacementName> {
    images.virtuals().iter().map(virtual_name).collect()
}

/// 今の画面の相対の配置の親のうち、仮の配置。
fn virtual_parents(images: &Images, screen: &Screen) -> HashSet<PlacementName> {
    let relatives = screen.relatives();
    if relatives.is_empty() || !images.has_virtuals() {
        return HashSet::new();
    }
    let virtuals = virtual_names(images);
    relatives
        .iter()
        .map(|r| r.parent)
        .filter(|parent| virtuals.contains(parent))
        .collect()
}

/// 今の画面の、ほかの配置を基準にした配置と、その位置（行, 列）。仮の配置を基準にしたものの位置は、画面の
/// placeholder の字から決める。
fn relative_positions<'a>(
    images: &Images,
    screen: &'a Screen,
) -> Vec<(Option<(i64, i64)>, &'a RelativePlacement)> {
    let parents = virtual_parents(images, screen);
    let virtuals = if parents.is_empty() {
        HashMap::new()
    } else {
        placeholder::positions(images, screen.rows_with_index(), &parents)
    };
    screen.relative_positions(|name| virtuals.get(&name).copied())
}

/// 配置のあとの行送りの残りを 1 歩（カーソルを下げるか、範囲の高さまで送る）進め、まだ残りがあるかを返す。
#[inline]
pub(crate) fn feed_step(screen: &mut Screen, feed: &mut Feed) -> bool {
    screen.feed_step(feed);
    !feed.is_done()
}

/// 画像のバイト列の合計の上限を変える（呼ぶ側の操作）。超えた分の画像を古いものから捨て、その配置を画面から消す。
/// 画像の側で使った仕事量を返す。
pub(crate) fn set_quota(images: &mut Images, screen: &mut Screen, bytes: usize) -> u64 {
    let work = images.set_quota(bytes);
    settle(images, screen);
    work.saturating_add(images.take_work())
}

/// 捨てた画像（送り直し・上限・`a=d` の大文字）の配置を、画面から消す。
fn drop_removed(images: &mut Images, screen: &mut Screen) {
    let removed = images.take_removed();
    if !removed.is_empty() {
        screen.drop_image_placements(&removed);
    }
}

/// 捨てた画像の配置と、親が無くなった相対の配置を消す。親と一緒に消えて、配置が無くなった画像は捨てる。
pub(super) fn settle(images: &mut Images, screen: &mut Screen) {
    drop_removed(images, screen);
    // 前の片付けのあとに配置が消えていなければ、親をたどらない
    let virtuals_lost = images.take_virtuals_lost();
    // 仮の配置の名前の表は、親をたどるときだけ、1 度だけ作る
    let virtuals = OnceCell::new();
    let orphans = screen.drop_orphans(virtuals_lost, |name| {
        virtuals
            .get_or_init(|| virtual_names(images))
            .contains(&name)
    });
    if virtuals.get().is_some() {
        images.charge_names(images.virtuals().len());
    }
    if !orphans.is_empty() {
        free_unplaced(images, screen, orphans);
        drop_removed(images, screen);
    }
}

/// 画面に置いてある画像の配置を、上の行から順に。画面（今の主画面か代替画面）に置いたものと、
/// Unicode placeholder の字から導いたものと、ほかの配置を基準にしたもの（足した順）。スクロールバックの中のものも含む。
pub(crate) fn placements(images: &Images, screen: &Screen) -> Vec<PlacedImage> {
    let mut out: Vec<PlacedImage> = on_screen(images, screen).collect();
    out.extend(placeholder::derive(images, screen.rows_with_index()));
    out.extend(relative(images, screen));
    out
}

/// [`placements`] のうち、`offset` 行さかのぼった表示の範囲にかかるもの。Unicode placeholder の字は、
/// その範囲の行だけを読む（仮の配置を基準にした配置があるときは、その位置を決めるために全部の行を読む）。
pub(crate) fn visible_placements(
    images: &Images,
    screen: &Screen,
    offset: usize,
) -> Vec<PlacedImage> {
    let top = -(offset.min(screen.scrollback_len()) as i64);
    let bottom = top + screen.rows() as i64;
    let in_view = |p: &PlacedImage| p.row < bottom && p.row + i64::from(p.placement.rows) > top;
    let mut out: Vec<PlacedImage> = on_screen(images, screen).filter(in_view).collect();
    out.extend(placeholder::derive(images, screen.rows_in_view(offset)));
    out.extend(relative(images, screen).filter(in_view));
    out
}

/// 画面に置いた画像の配置に、描く大きさを付けたもの。
fn on_screen<'a>(images: &Images, screen: &'a Screen) -> impl Iterator<Item = PlacedImage> + 'a {
    let cell = images.cell_size();
    screen
        .placements()
        .into_iter()
        .map(move |(row, p)| PlacedImage {
            row,
            col: p.col as i64,
            placement: Placement {
                dest_size: aspect_size(p, cell),
                order: 0,
                ..p.clone()
            },
        })
}

/// ほかの配置を基準にした配置のうち、位置が決まるものに、描く大きさを付けたもの。
fn relative<'a>(images: &Images, screen: &'a Screen) -> impl Iterator<Item = PlacedImage> + 'a {
    let cell = images.cell_size();
    relative_positions(images, screen)
        .into_iter()
        .filter_map(move |(at, r)| {
            let (row, col) = at?;
            Some(PlacedImage {
                row,
                col,
                placement: Placement {
                    dest_size: aspect_size(&r.placement, cell),
                    order: 0,
                    ..r.placement.clone()
                },
            })
        })
}
