//! Unicode placeholder（[`PLACEHOLDER`] の字）の読み取り。
//!
//! 仕様の「Unicode placeholders」の節のとおり、画像の ID は前景色（256 色なら 8 ビット、
//! 24 ビット色なら 24 ビット。3 つ目の結合文字が上位 8 ビット）、配置の番号は下線の色、
//! 行と列は 1 つ目と 2 つ目の結合文字で表す。
//!
//! placeholder の字は、特別なセルの種類にせず、ふつうの字（`Content::Char` / `Content::Cluster`）
//! として持つ。画面のコピー、組み直し、消去がほかの字と同じに働くため。画像は、画面を読む
//! たびにセルから導き、[`PlacedImage`] にして返す（画面には保存しない）。

use super::{Graphics, PlacedImage};
use crate::screen::{Cell, Color, Content, Placement};

use terminal_control_functions::kitty::graphics::diacritic_number;
/// placeholder の字。値は外部規格の定義（kitty graphics）のものを再公開する。
pub use terminal_control_functions::kitty::graphics::PLACEHOLDER;

/// 色が表す番号。既定の色は番号を持たない。
fn color_number(c: Color) -> Option<u32> {
    match c {
        Color::Palette(n) => Some(u32::from(n)),
        Color::Rgb(r, g, b) => Some(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)),
        _ => None,
    }
}

/// 読み取ったセル 1 つ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Holder {
    /// 前景色の番号（上位 8 ビットを足す前）。
    fg: u32,
    /// 下線の色の番号（0 は無い）。
    underline: u32,
    row: u32,
    col: u32,
    /// 画像の ID の上位 8 ビット。
    msb: u32,
}

/// セルが placeholder なら、結合文字から取れた値（行・列・上位 8 ビット。無ければ `None`）と色。
fn read_cell(cell: &Cell) -> Option<(u32, u32, [Option<u32>; 3])> {
    let text: &str = match &cell.content {
        Content::Char(c) if *c == PLACEHOLDER => "",
        Content::Cluster(s) if s.starts_with(PLACEHOLDER) => &s[PLACEHOLDER.len_utf8()..],
        _ => return None,
    };
    let fg = color_number(cell.attrs.fg)?;
    let underline = color_number(cell.attrs.underline.color).unwrap_or(0);
    let mut marks = [None; 3];
    // 表にある字だけを数える（知らない結合文字は捨てる）。4 つ目以降も捨てる。
    for (slot, n) in marks
        .iter_mut()
        .zip(text.chars().filter_map(diacritic_number))
    {
        *slot = Some(n);
    }
    Some((fg, underline, marks))
}

/// 左のセル `left` を踏まえて、省かれた値を埋める（仕様の 3 つの規則を左から順に当てる）。
fn resolve(fg: u32, underline: u32, marks: [Option<u32>; 3], left: Option<Holder>) -> Holder {
    let same = |l: &Holder| l.fg == fg && l.underline == underline;
    let (row, col, msb) = match (marks, left) {
        // 結合文字が無い: 左のセルの行、1 つ右の列。
        ([None, ..], Some(l)) if same(&l) => (l.row, l.col + 1, l.msb),
        ([None, ..], _) => (0, 0, 0),
        // 行だけ: 左のセルと同じ行なら 1 つ右の列。
        ([Some(r), None, _], Some(l)) if same(&l) && l.row == r => (r, l.col + 1, l.msb),
        ([Some(r), None, m], _) => (r, 0, m.unwrap_or(0)),
        // 行と列: 左のセルと同じ行で列が 1 つ違うなら、上位 8 ビットを引き継ぐ。
        ([Some(r), Some(c), None], Some(l)) if same(&l) && l.row == r && l.col + 1 == c => {
            (r, c, l.msb)
        }
        ([Some(r), Some(c), m], _) => (r, c, m.unwrap_or(0)),
    };
    Holder {
        fg,
        underline,
        row,
        col,
        msb,
    }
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

/// 見えている行と、スクロールバックの行を読み、placeholder が表す画像を配置にして返す。
pub(crate) fn derive<'a>(
    graphics: &Graphics,
    rows: impl Iterator<Item = (i64, &'a [Cell])>,
) -> Vec<PlacedImage> {
    let mut out = Vec::new();
    if !graphics.has_virtuals() {
        return out;
    }
    for (row, cells) in rows {
        let mut left: Option<Holder> = None;
        let mut run: Option<Run> = None;
        for (x, cell) in cells.iter().enumerate() {
            let holder = read_cell(cell).map(|(fg, ul, marks)| resolve(fg, ul, marks, left));
            left = holder;
            let next = holder.map(|h| (h.msb << 24 | h.fg, h.underline, h.row, h.col));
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
fn finish(graphics: &Graphics, row: i64, run: &Run, out: &mut Vec<PlacedImage>) {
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
    };
    out.push(PlacedImage { row, placement });
}

#[cfg(test)]
mod tests {
    //! 仕様の「Unicode placeholders」の例に沿ったテスト。セルの大きさは既定の 10 x 20 画素。

    use crate::protocols::graphics::PlacedImage;
    use crate::Terminal;

    const P: char = '\u{10EEEE}';
    // 仕様の例が使う結合文字: 0 は U+0305、1 は U+030D、2 は U+030E。
    const D0: char = '\u{0305}';
    const D1: char = '\u{030D}';
    const D2: char = '\u{030E}';

    fn apc(t: &mut Terminal, body: &str) {
        t.write(format!("\x1b_G{body}\x1b\\").as_bytes());
    }

    /// 幅 `w`、高さ `h` 画素の RGB 画像（全部 0）を `id` で送る。
    fn send(t: &mut Terminal, id: u32, w: usize, h: usize) {
        let data = "A".repeat(w * h * 4);
        apc(t, &format!("a=t,f=24,s={w},v={h},i={id},q=2;{data}"));
    }

    fn rows(t: &Terminal) -> Vec<PlacedImage> {
        t.placements()
    }

    /// `(行, 列, src_x, src_y, src_w, src_h, offset_x, offset_y, 描く幅, 描く高さ)`
    type Summary = (i64, usize, u32, u32, u32, u32, u32, u32, u32, u32);

    fn summary(t: &Terminal) -> Vec<Summary> {
        rows(t)
            .iter()
            .map(|p| {
                let q = &p.placement;
                let (dw, dh) = q.dest_size.unwrap();
                (
                    p.row, q.col, q.src_x, q.src_y, q.src_w, q.src_h, q.offset_x, q.offset_y, dw,
                    dh,
                )
            })
            .collect()
    }

    #[test]
    fn spec_example_2x2() {
        let mut t = Terminal::new(5, 20);
        // 2 列 x 2 行 = 20 x 40 画素。同じ縦横比の画像なら、枠いっぱいに伸ばす。
        send(&mut t, 42, 20, 40);
        apc(&mut t, "a=p,U=1,i=42,c=2,r=2,q=2");
        t.write(
            format!("\x1b[38;5;42m{P}{D0}{D0}{P}{D0}{D1}\r\n{P}{D1}{D0}{P}{D1}{D1}").as_bytes(),
        );
        assert_eq!(
            summary(&t),
            [
                (0, 0, 0, 0, 20, 20, 0, 0, 20, 20),
                (1, 0, 0, 20, 20, 20, 0, 0, 20, 20),
            ]
        );
        let first = &rows(&t)[0].placement;
        assert_eq!((first.cols, first.rows, first.image_id), (2, 1, 42));
        // 画面には置かない仮の配置なので、カーソルは文字の分だけ動く（画像の大きさでは動かない）。
        assert_eq!(cursor(&t), (2, 1));
    }

    #[test]
    fn virtual_placement_alone_draws_nothing_and_keeps_cursor() {
        let mut t = Terminal::new(5, 20);
        send(&mut t, 42, 20, 40);
        apc(&mut t, "a=p,U=1,i=42,c=2,r=2,q=2");
        assert!(rows(&t).is_empty());
        assert_eq!(cursor(&t), (0, 0));
        // 仮の配置はあるが、placeholder の字が無ければ何も無い。
        t.write(b"hello");
        assert!(rows(&t).is_empty());
    }

    #[test]
    fn transmit_and_place_in_one_command() {
        let mut t = Terminal::new(5, 20);
        let data = "A".repeat(20 * 40 * 4);
        apc(
            &mut t,
            &format!("a=T,U=1,f=24,s=20,v=40,i=42,c=2,r=2,q=2;{data}"),
        );
        t.write(format!("\x1b[38;5;42m{P}{D0}{D0}{P}{D0}{D1}").as_bytes());
        assert_eq!(summary(&t), [(0, 0, 0, 0, 20, 20, 0, 0, 20, 20)]);
        assert_eq!(cursor(&t), (2, 0));
    }

    #[test]
    fn omitted_diacritics_follow_the_left_cell() {
        let mut t = Terminal::new(5, 20);
        // 3 列 x 2 行 = 30 x 40 画素。
        send(&mut t, 42, 30, 40);
        apc(&mut t, "a=p,U=1,i=42,c=3,r=2,q=2");
        // 仕様の例: 1 行目は先頭だけ行と列、2 行目は先頭だけ行（列は 0）で、残りは省く。
        t.write(format!("\x1b[38;5;42m{P}{D0}{D0}{P}{P}\r\n{P}{D1}{P}{P}").as_bytes());
        assert_eq!(
            summary(&t),
            [
                (0, 0, 0, 0, 30, 20, 0, 0, 30, 20),
                (1, 0, 0, 20, 30, 20, 0, 0, 30, 20),
            ]
        );
    }

    #[test]
    fn row_only_with_a_different_row_restarts_at_column_0() {
        let mut t = Terminal::new(5, 20);
        send(&mut t, 42, 30, 40);
        apc(&mut t, "a=p,U=1,i=42,c=3,r=2,q=2");
        // 左のセルと行が違う（行だけ）ときは、列は 0 から。
        t.write(format!("\x1b[38;5;42m{P}{D0}{D1}{P}{D1}").as_bytes());
        assert_eq!(
            summary(&t),
            [
                (0, 0, 10, 0, 10, 20, 0, 0, 10, 20),
                (0, 1, 0, 20, 10, 20, 0, 0, 10, 20),
            ]
        );
    }

    #[test]
    fn first_cell_without_diacritics_is_row_0_column_0() {
        let mut t = Terminal::new(5, 20);
        send(&mut t, 42, 30, 40);
        apc(&mut t, "a=p,U=1,i=42,c=3,r=2,q=2");
        t.write(format!("\x1b[38;5;42m{P}{P}").as_bytes());
        assert_eq!(summary(&t), [(0, 0, 0, 0, 20, 20, 0, 0, 20, 20)]);
    }

    #[test]
    fn colors_must_match_to_follow_the_left_cell() {
        let mut t = Terminal::new(5, 20);
        send(&mut t, 42, 30, 40);
        apc(&mut t, "a=p,U=1,i=42,c=3,r=2,q=2");
        // 2 つ目は前景色が違う: 左の続きではないので、色が表す画像（41）の行 0 列 0。画像が無いので何も描かない。
        t.write(format!("\x1b[38;5;42m{P}{D0}{D0}\x1b[38;5;41m{P}").as_bytes());
        assert_eq!(summary(&t), [(0, 0, 0, 0, 10, 20, 0, 0, 10, 20)]);
    }

    #[test]
    fn image_id_high_byte_from_the_third_diacritic() {
        let mut t = Terminal::new(5, 20);
        let id = 42 + (2 << 24);
        send(&mut t, id, 20, 40);
        apc(&mut t, &format!("a=p,U=1,i={id},c=2,r=2,q=2"));
        // 24 ビット色の前景で下位 24 ビット、3 つ目の結合文字で上位 8 ビット（仕様の 33554474）。
        // 2 つ目のセルは省いた上位 8 ビットを左から引き継ぐ。
        t.write(format!("\x1b[38;2;0;0;42m{P}{D0}{D0}{D2}{P}{D0}{D1}").as_bytes());
        let got = rows(&t);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].placement.image_id, id);
        assert_eq!(got[0].placement.cols, 2);
    }

    #[test]
    fn underline_color_picks_the_placement() {
        let mut t = Terminal::new(5, 20);
        send(&mut t, 1, 20, 20);
        apc(&mut t, "a=p,U=1,i=1,p=7,c=1,r=1,q=2");
        apc(&mut t, "a=p,U=1,i=1,p=8,c=2,r=1,q=2");
        t.write(format!("\x1b[38;5;1m\x1b[58;5;8m{P}{D0}{D0}{P}{D0}{D1}").as_bytes());
        let got = rows(&t);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].placement.placement_id, 8);
        assert_eq!(got[0].placement.cols, 2);
        // 番号が 0（下線の色が無い）なら、その画像のどの仮の配置でもよい（新しいもの）。
        let mut t = Terminal::new(5, 20);
        send(&mut t, 1, 20, 20);
        apc(&mut t, "a=p,U=1,i=1,p=7,c=1,r=1,q=2");
        t.write(format!("\x1b[38;5;1m{P}{D0}{D0}").as_bytes());
        assert_eq!(rows(&t).len(), 1);
        // 番号が合わなければ描かない。
        let mut t = Terminal::new(5, 20);
        send(&mut t, 1, 20, 20);
        apc(&mut t, "a=p,U=1,i=1,p=7,c=1,r=1,q=2");
        t.write(format!("\x1b[38;5;1m\x1b[58;5;9m{P}{D0}{D0}").as_bytes());
        assert!(rows(&t).is_empty());
    }

    #[test]
    fn image_is_fitted_and_centered_in_the_grid() {
        let mut t = Terminal::new(5, 20);
        // 2 x 2 セル = 20 x 40 画素の枠に正方形の画像: 20 x 20 で、上下に 10 画素ずつの余白。
        send(&mut t, 1, 4, 4);
        apc(&mut t, "a=p,U=1,i=1,c=2,r=2,q=2");
        t.write(format!("\x1b[38;5;1m{P}{D0}{D0}{P}{D0}{D1}\r\n{P}{D1}{D0}{P}{D1}{D1}").as_bytes());
        // 1 行目は下の半分 10 画素（画像の上半分 = 2 画素ぶん）、2 行目は上から 10 画素の高さ。
        assert_eq!(
            summary(&t),
            [
                (0, 0, 0, 0, 4, 2, 0, 10, 20, 10),
                (1, 0, 0, 2, 4, 2, 0, 0, 20, 10),
            ]
        );
    }

    #[test]
    fn rows_outside_the_grid_and_missing_images_are_dropped() {
        let mut t = Terminal::new(5, 20);
        send(&mut t, 1, 10, 20);
        apc(&mut t, "a=p,U=1,i=1,c=1,r=1,q=2");
        // 行 1 と列 1 は枠の外。画像 2 は無い。
        t.write(format!("\x1b[38;5;1m{P}{D1}{D0}{P}{D0}{D1}\x1b[38;5;2m{P}{D0}{D0}").as_bytes());
        assert!(rows(&t).is_empty());
    }

    #[test]
    fn deleting_by_id_removes_the_virtual_placement_but_a_deletes_do_not() {
        let mut t = Terminal::new(5, 20);
        send(&mut t, 1, 10, 20);
        apc(&mut t, "a=p,U=1,i=1,c=1,r=1,q=2");
        t.write(format!("\x1b[38;5;1m{P}{D0}{D0}").as_bytes());
        assert_eq!(rows(&t).len(), 1);
        apc(&mut t, "a=d,d=a");
        apc(&mut t, "a=d,d=z");
        assert_eq!(rows(&t).len(), 1);
        apc(&mut t, "a=d,d=i,i=1");
        assert!(rows(&t).is_empty());
    }

    #[test]
    fn replacing_the_image_drops_its_virtual_placements() {
        let mut t = Terminal::new(5, 20);
        send(&mut t, 1, 10, 20);
        apc(&mut t, "a=p,U=1,i=1,c=1,r=1,q=2");
        t.write(format!("\x1b[38;5;1m{P}{D0}{D0}").as_bytes());
        send(&mut t, 1, 10, 20);
        assert!(rows(&t).is_empty());
    }

    #[test]
    fn placeholders_move_with_the_text() {
        let mut t = Terminal::new(3, 20);
        send(&mut t, 1, 10, 20);
        apc(&mut t, "a=p,U=1,i=1,c=1,r=1,q=2");
        t.write(format!("\x1b[38;5;1m{P}{D0}{D0}").as_bytes());
        t.write(b"\x1b[0m\r\n\r\n\r\n\r\n");
        // 1 行ぶんスクロールバックに入る: 行は -2。
        assert_eq!(summary(&t)[0].0, -2);
    }

    #[test]
    fn unknown_combining_marks_are_ignored_and_the_cell_stays_text() {
        let mut t = Terminal::new(5, 20);
        send(&mut t, 1, 10, 20);
        apc(&mut t, "a=p,U=1,i=1,c=1,r=1,q=2");
        t.write(format!("\x1b[38;5;1m{P}\u{0301}{D0}{D0}").as_bytes());
        assert_eq!(summary(&t).len(), 1);
        // 字として持つ。
        assert!(t.screen().row(0).cells()[0].text().starts_with(P));
    }

    fn cursor(t: &Terminal) -> (usize, usize) {
        let c = t.screen().cursor();
        (c.x, c.y)
    }
}
