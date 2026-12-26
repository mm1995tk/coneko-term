//! Unicode placeholder（[`PLACEHOLDER`] の字）の読み取り。
//!
//! 仕様の「Unicode placeholders」の節のとおり、画像の ID は前景色（256 色なら 8 ビット、
//! 24 ビット色なら 24 ビット。3 つ目の結合文字が上位 8 ビット）、配置の番号は下線の色、
//! 行と列は 1 つ目と 2 つ目の結合文字で表す。
//!
//! placeholder の字は、特別なセルの種類にせず、ふつうの字（`Content::Char` / `Content::Cluster`）
//! として持つ。画面のコピー、組み直し、消去がほかの字と同じに働くため。画像は、画面を読む
//! たびにセルから導き、[`PlacedImage`] にして返す（画面には保存しない）。

use super::PlacedImage;
use crate::terminal::images::Images;
use crate::terminal::screen::{Cell, Color, Content, Placement, PlacementName};
use std::collections::{HashMap, HashSet};

/// placeholder の字。値は外部規格の定義（kitty graphics）のものを再公開する。
pub use terminal_specs::spec::kitty::graphics::PLACEHOLDER;
use terminal_specs::spec::kitty::graphics::{diacritic_number, Placeholder, PlaceholderCell};

/// 色が表す番号。既定の色は番号を持たない。
fn color_number(c: Color) -> Option<u32> {
    match c {
        Color::Palette(n) => Some(u32::from(n)),
        Color::Rgb(r, g, b) => Some(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)),
        _ => None,
    }
}

/// セルが placeholder なら、色と結合文字から読んだ値。省かれた値は `None`。
fn read_cell(cell: &Cell) -> Option<PlaceholderCell> {
    let text: &str = match &cell.content {
        Content::Char(c) if *c == PLACEHOLDER => "",
        Content::Cluster(s) if s.starts_with(PLACEHOLDER) => &s[PLACEHOLDER.len_utf8()..],
        _ => return None,
    };
    // 表にある字だけを数える（知らない結合文字は捨てる）。4 つ目以降も捨てる。
    let mut marks = text.chars().filter_map(diacritic_number);
    Some(PlaceholderCell {
        foreground: color_number(cell.attrs.fg)?,
        underline: color_number(cell.attrs.underline.color).unwrap_or(0),
        row: marks.next(),
        column: marks.next(),
        image_id_high: marks.next(),
    })
}

/// 同じ行で続く、同じ画像・同じ配置の、列が 1 つずつ増える placeholder の連なり。
struct Run {
    x: usize,
    image_id: u32,
    placement_id: u32,
    row: u32,
    col: u32,
    len: u32,
}

/// 行のセルの列と、placeholder ならその値。
fn read_row(cells: &[Cell]) -> impl Iterator<Item = (usize, Option<Placeholder>)> + '_ {
    let mut left: Option<Placeholder> = None;
    cells.iter().enumerate().map(move |(x, cell)| {
        // 左のセルから決まらない値は 0 にする
        left = read_cell(cell).map(|c| c.resolve(left, || 0, || 0, || 0));
        (x, left)
    })
}

/// placeholder が表す画像の ID。
fn image_id(holder: Placeholder) -> u32 {
    holder.image_id_high << 24 | holder.foreground
}

/// 仮の配置 `wanted` の位置（行, 列）。それを引く placeholder のうち、いちばん上の行といちばん左の列。
/// 引く字が無い配置は入れない。
pub(super) fn positions<'a>(
    graphics: &Images,
    rows: impl Iterator<Item = (i64, &'a [Cell])>,
    wanted: &HashSet<PlacementName>,
) -> HashMap<PlacementName, (i64, i64)> {
    let mut out: HashMap<PlacementName, (i64, i64)> = HashMap::new();
    // 字の画像の ID と配置の番号（0 のこともある）から引いた、仮の配置
    let mut referred: HashMap<(u32, u32), Option<PlacementName>> = HashMap::new();
    for (row, cells) in rows {
        for (x, holder) in read_row(cells) {
            let Some(holder) = holder else { continue };
            let key = (image_id(holder), holder.underline);
            let name = *referred.entry(key).or_insert_with(|| {
                let v = graphics.virtual_placement(key.0, key.1)?;
                let name = PlacementName {
                    image_id: v.image_id,
                    placement_id: v.placement_id,
                };
                wanted.contains(&name).then_some(name)
            });
            if let Some(name) = name {
                let (top, left) = out.entry(name).or_insert((row, x as i64));
                *top = row.min(*top);
                *left = (x as i64).min(*left);
            }
        }
    }
    out
}

/// 見えている行と、スクロールバックの行を読み、placeholder が表す画像を配置にして返す。
pub(crate) fn derive<'a>(
    graphics: &Images,
    rows: impl Iterator<Item = (i64, &'a [Cell])>,
) -> Vec<PlacedImage> {
    let mut out = Vec::new();
    if !graphics.has_virtuals() {
        return out;
    }
    for (row, cells) in rows {
        let mut run: Option<Run> = None;
        for (x, holder) in read_row(cells) {
            let next = holder.map(|h| (image_id(h), h.underline, h.row, h.column));
            if let (Some(r), Some((image_id, placement_id, hr, hc))) = (&mut run, next) {
                if r.image_id == image_id
                    && r.placement_id == placement_id
                    && r.row == hr
                    && r.col + r.len == hc
                {
                    r.len += 1;
                    continue;
                }
            }
            if let Some(r) = run.take() {
                finish(graphics, row, &r, &mut out);
            }
            if let Some((image_id, placement_id, hr, hc)) = next {
                run = Some(Run {
                    x,
                    image_id,
                    placement_id,
                    row: hr,
                    col: hc,
                    len: 1,
                });
            }
        }
        if let Some(r) = run.take() {
            finish(graphics, row, &r, &mut out);
        }
    }
    out
}

fn div_ceil(a: u64, b: u64) -> u64 {
    a.div_ceil(b.max(1))
}

/// 連なり 1 つを、画像の該当する部分を描く配置にする。
///
/// 仮の配置の `cols` x `rows` のセルの枠に、画像（`src_*` の部分）を縦横比を保って収め、
/// 中央に置く。連なりのセルがその枠のどこにあたるかから、使う画素の部分と描く場所を決める。
fn finish(graphics: &Images, row: i64, run: &Run, out: &mut Vec<PlacedImage>) {
    let Some(vp) = graphics.virtual_placement(run.image_id, run.placement_id) else {
        return;
    };
    if graphics.get(run.image_id).is_none() || vp.src_w == 0 || vp.src_h == 0 {
        return;
    }
    if run.row >= vp.rows || run.col >= vp.cols {
        return;
    }
    // 枠からはみ出す列は捨てる。
    let len = run.len.min(vp.cols - run.col);
    let (cw, ch) = graphics.cell_size();
    let (cw, ch) = (u64::from(cw), u64::from(ch));
    let (grid_w, grid_h) = (u64::from(vp.cols) * cw, u64::from(vp.rows) * ch);
    let (sw, sh) = (u64::from(vp.src_w), u64::from(vp.src_h));
    // 枠に収まる大きさ（切り捨てて、枠を超えない）。
    let (iw, ih) = if grid_w * sh <= grid_h * sw {
        (grid_w, (grid_w * sh / sw).max(1))
    } else {
        ((grid_h * sw / sh).max(1), grid_h)
    };
    let (ox, oy) = ((grid_w - iw) / 2, (grid_h - ih) / 2);
    // 連なりが枠のどこか（画素）。
    let (x0, x1) = (u64::from(run.col) * cw, u64::from(run.col + len) * cw);
    let (y0, y1) = (u64::from(run.row) * ch, u64::from(run.row + 1) * ch);
    let (ix0, ix1) = (x0.max(ox), x1.min(ox + iw));
    let (iy0, iy1) = (y0.max(oy), y1.min(oy + ih));
    if ix1 <= ix0 || iy1 <= iy0 {
        return;
    }
    // 画像の中の位置（画素）。四捨五入する。
    let to_src = |d: u64, total: u64, size: u64| (d * size * 2 + total) / (total * 2);
    let sx0 = to_src(ix0 - ox, iw, sw);
    let sx1 = to_src(ix1 - ox, iw, sw).max(sx0 + 1).min(sw);
    let sy0 = to_src(iy0 - oy, ih, sh);
    let sy1 = to_src(iy1 - oy, ih, sh).max(sy0 + 1).min(sh);
    let sx0 = sx0.min(sx1 - 1);
    let sy0 = sy0.min(sy1 - 1);
    // 描く場所: 連なりの最初のセルから見たずれ。ずれがセルの幅を超えるぶんは列を進める。
    let skip = (ix0 - x0) / cw;
    let offset_x = (ix0 - x0) - skip * cw;
    let offset_y = iy0 - y0;
    let (dest_w, dest_h) = (ix1 - ix0, iy1 - iy0);
    let placement = Placement {
        image_id: run.image_id,
        placement_id: run.placement_id,
        col: run.x + skip as usize,
        src_x: vp.src_x + sx0 as u32,
        src_y: vp.src_y + sy0 as u32,
        src_w: (sx1 - sx0) as u32,
        src_h: (sy1 - sy0) as u32,
        offset_x: offset_x as u32,
        offset_y: offset_y as u32,
        cols: div_ceil(offset_x + dest_w, cw) as u32,
        rows: div_ceil(offset_y + dest_h, ch) as u32,
        z: 0,
        native_size: false,
        dest_size: Some((dest_w as u32, dest_h as u32)),
        auto_side: None,
    };
    out.push(PlacedImage {
        row,
        col: placement.col as i64,
        placement,
    });
}
