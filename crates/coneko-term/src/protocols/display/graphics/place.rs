//! `a=p`・`a=T` の置き方の読み取りと、`a=d` の読み取り。読み取った仕事（置く・消す）を画面に当てる所と、
//! 画面に置いた配置を読む所（[`placements`]）もここに置く。

use super::keys::{Keys, Numbered};
use super::protocol::Exec;
use super::protocol::{send, Fail, Target, EINVAL};
use super::{placeholder, PlacedImage};
use crate::terminal::images::{Image, Images, VirtualPlacement};
use crate::terminal::screen::{AutoSide, Feed, Placement, Screen};
use terminal_specs::spec::kitty::graphics::{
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

/// 画面に頼む仕事。命令を読んだときにためておき、[`apply_effects`] が画面に当てる。
#[derive(Clone, Debug)]
pub(super) enum Effect {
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
pub(super) enum DeleteTarget {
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
pub(super) struct DeleteSpec {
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

    pub(super) fn without_placement_id(self) -> Self {
        PlaceKeys {
            placement_id: 0,
            ..self
        }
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
        if k.is_virtual() {
            self.images.add_virtual(into_virtual(placement));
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
            // アニメーションのフレーム（`f`）は持たないので、消すものが無い。ID の範囲（`r`）は扱わない。
            Delete::Frames | Delete::IdRange => return Ok(()),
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
    drop_removed(images, screen);
    for effect in effects {
        match effect {
            Effect::Place {
                mut placement,
                move_cursor,
            } => {
                let c = screen.cursor();
                let (cols, rows) = (placement.cols as usize, placement.rows as usize);
                placement.col = c.x;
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
            Effect::Delete(spec) => delete_placements(images, screen, spec),
        }
        drop_removed(images, screen);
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
    let covers = |row: i64, p: &Placement, x: usize, y: usize| {
        let (y, r) = (y as i64, i64::from(p.rows));
        row <= y && y < row + r && p.col <= x && x < p.col + p.cols as usize
    };
    // 1 始まりの値を 0 始まりに（0 は 1 と同じ）。
    let cell = |v: u32| (v.max(1) - 1) as usize;
    let hit = |row: i64, p: &Placement| match spec.target {
        DeleteTarget::All => visible(row, p),
        DeleteTarget::Image { id, placement } => {
            p.image_id == id && (placement == 0 || p.placement_id == placement)
        }
        DeleteTarget::Cursor => visible(row, p) && covers(row, p, c.x, c.y),
        DeleteTarget::Cell { x, y } => visible(row, p) && covers(row, p, cell(x), cell(y)),
        DeleteTarget::CellZ { x, y, z } => {
            visible(row, p) && p.z == z && covers(row, p, cell(x), cell(y))
        }
        DeleteTarget::Column(x) => {
            let x = cell(x);
            visible(row, p) && p.col <= x && x < p.col + p.cols as usize
        }
        DeleteTarget::Row(y) => {
            let y = cell(y) as i64;
            visible(row, p) && row <= y && y < row + i64::from(p.rows)
        }
        DeleteTarget::Z(z) => visible(row, p) && p.z == z,
    };
    let mut ids = screen.retain_placements(|row, p| !hit(row, p));
    // 仮の配置（U=1）は、ID か番号で消すときだけ消える（ほかの d= は触らない）。
    if let DeleteTarget::Image { id, placement } = spec.target {
        // 配置の番号が無ければ、配置の無い画像も捨てる対象にする。
        if images.remove_virtuals(id, placement) || placement == 0 {
            ids.push(id);
        }
    }
    if spec.free {
        images.charge_freed(ids.len());
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            if !screen.image_is_placed(id) && !images.has_virtual_of(id) {
                images.remove(id);
            }
        }
    }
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
    drop_removed(images, screen);
    work
}

/// 捨てた画像（送り直し・上限・`a=d` の大文字）の配置を、画面から消す。
fn drop_removed(images: &mut Images, screen: &mut Screen) {
    let removed = images.take_removed();
    if !removed.is_empty() {
        screen.drop_image_placements(&removed);
    }
}

/// 画面に置いてある画像の配置を、上の行から順に。画面（今の主画面か代替画面）に置いたものと、
/// Unicode placeholder の字から導いたもの。スクロールバックの中のものも含む。
pub(crate) fn placements(images: &Images, screen: &Screen) -> Vec<PlacedImage> {
    let mut out: Vec<PlacedImage> = on_screen(images, screen).collect();
    out.extend(placeholder::derive(images, screen.rows_with_index()));
    out
}

/// [`placements`] のうち、`offset` 行さかのぼった表示の範囲にかかるもの。Unicode placeholder の字は、
/// その範囲の行だけを読む。
pub(crate) fn visible_placements(
    images: &Images,
    screen: &Screen,
    offset: usize,
) -> Vec<PlacedImage> {
    let top = -(offset.min(screen.scrollback_len()) as i64);
    let bottom = top + screen.rows() as i64;
    let mut out: Vec<PlacedImage> = on_screen(images, screen)
        .filter(|p| p.row < bottom && p.row + i64::from(p.placement.rows) > top)
        .collect();
    out.extend(placeholder::derive(images, screen.rows_in_view(offset)));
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
            placement: Placement {
                dest_size: aspect_size(p, cell),
                ..p.clone()
            },
        })
}
