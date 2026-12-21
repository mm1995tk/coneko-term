//! 画像の選び方と置き方: 書き出す画像を、容量の上限の中で選び、画像のデータと行に付いた配置を書く。

use std::collections::HashSet;

use super::{num, Out};
use crate::graphics::{Graphics, Image, ImageFormat, Placement};
use crate::screen::{Line, Screen};
use coneko_term_codec::command::graphics::{self, Format};
use coneko_term_codec::command::screen::cursor::{self, RestoreMotion};

/// 書き出す画像のデータの合計の上限（字）。base64 にしたあとの字数（書き出しに入る大きさ。元のデータの
/// 約 4/3 倍）で数える。
///
/// 32 MiB にするのは、kisui-terminal がこの書き出しをさらに base64 にして JSON で窓へ送るため。
/// つなぎ直すたびに窓へ流れる量を 50 MiB 前後に抑える。kisui-terminal がターミナルに出す画像は
/// 1 枚 16 MiB まで（base64 で約 21 MiB）なので、その 1 枚は必ず入る。
pub const MAX_IMAGE_BASE64_LEN: usize = 32 * 1024 * 1024;

/// 書き出す画像の ID。書き出す配置が使う画像を、代替画面と主画面の見えている画面の下から上へ、
/// 仮の配置、主画面の scrollback の新しい行から古い行へ、の順に選び、データの合計（base64 にしたあとの
/// 字数）が `base64_limit` を超える画像は飛ばす。
pub(super) fn select(
    screen: &Screen,
    graphics: &Graphics,
    max_scrollback: usize,
    base64_limit: usize,
) -> HashSet<u32> {
    let (primary, alt) = screen.buffers();
    let ids = |lines: &[&Line]| -> Vec<u32> {
        lines
            .iter()
            .rev()
            .flat_map(|l| l.placements.iter().map(|p| p.image_id))
            .collect()
    };
    let total = primary.scrollback_len();
    let scrollback: Vec<&Line> = primary
        .all_lines()
        .skip(total - total.min(max_scrollback))
        .take(total.min(max_scrollback))
        .collect();
    let visible: Vec<&Line> = primary.all_lines().skip(total).collect();
    let mut wanted: Vec<u32> = Vec::new();
    if screen.is_alt_screen() {
        wanted.extend(ids(&alt.lines.iter().collect::<Vec<_>>()));
    }
    wanted.extend(ids(&visible));
    wanted.extend(graphics.virtuals().iter().map(|v| v.image_id));
    wanted.extend(ids(&scrollback));

    let mut chosen = HashSet::new();
    let mut base64_len = 0usize;
    for id in wanted {
        if id == 0 || chosen.contains(&id) {
            continue;
        }
        let Some(image) = graphics.get(id) else {
            continue;
        };
        // base64 にしたあとの字数。
        let n = image.data.len().div_ceil(3) * 4;
        if base64_len + n > base64_limit {
            continue;
        }
        base64_len += n;
        chosen.insert(id);
    }
    chosen
}

impl Out {
    /// 画像のデータを送る（`a=t`。返事はさせない）。
    pub(super) fn transmit(&mut self, image: &Image) {
        let format = match image.format {
            ImageFormat::Rgb => Format::Rgb,
            ImageFormat::Rgba => Format::Rgba,
            ImageFormat::Png => Format::Png,
        };
        graphics::write_image(
            &mut self.buf,
            &graphics::Image {
                id: image.id,
                number: image.number,
                format,
                compressed: image.compressed,
                width: image.width,
                height: image.height,
                data: &image.data,
            },
        );
    }

    /// 配置を、いまのカーソルの位置に置く（`a=p`。カーソルは動かさず、返事はさせない）。
    /// `virtual_placement` なら、`U=1` の仮の配置にする。
    pub(super) fn place(&mut self, p: &Placement, virtual_placement: bool) {
        // 画素のままの配置は、書かれる側のセルの大きさでセルの数を決め直す。
        let cells = (virtual_placement || !p.native_size).then_some((p.cols, p.rows));
        graphics::write_placement(
            &mut self.buf,
            &graphics::Placement {
                image_id: p.image_id,
                placement_id: p.placement_id,
                source: [p.src_x, p.src_y, p.src_w, p.src_h],
                offset: [p.offset_x, p.offset_y],
                cells,
                z: p.z,
                virtual_placement,
            },
        );
    }

    /// 行 `lines` に付いた配置を置く。`absolute` なら行 `j` は画面の `j` 行目。そうでなければ、
    /// カーソルは最後の行（`last`）にいて、行 `j` はその `last - j` 行上（`rows` 行より上は届かない）。
    pub(super) fn line_placements(
        &mut self,
        lines: &[&Line],
        from: usize,
        last: usize,
        absolute: bool,
        rows: usize,
    ) {
        for (j, line) in lines.iter().enumerate().take(last + 1).skip(from) {
            let ps: Vec<&Placement> = line
                .placements
                .iter()
                .filter(|p| self.images.contains(&p.image_id))
                .collect();
            if ps.is_empty() {
                continue;
            }
            let up = last - j;
            if !absolute && up >= rows {
                continue;
            }
            if !absolute && up > 0 {
                cursor::write_motion(&mut self.buf, RestoreMotion::Up(num(up)));
            }
            for p in ps {
                if absolute {
                    self.cup(p.col, j);
                } else {
                    self.cha(p.col);
                }
                self.place(p, false);
            }
            if !absolute && up > 0 {
                cursor::write_motion(&mut self.buf, RestoreMotion::Down(num(up)));
            }
        }
    }
}
