//! 画像の配置。セルに錨を下ろした画像の置き方（[`Placement`]）と、画面がそれを行と一緒に持つ操作。
//!
//! 配置は、左上のセルがある行（[`super::Line`]）に付けて持つ。行が動けば配置も動き（スクロール、IL・DL、
//! スクロールバックへの押し出し、折り返しの組み直し）、行が捨てられれば配置も消える。画像の中身（画素・
//! アニメーション・番号の振り方・容量の上限）と、どこに置くかを決めるのは kitty graphics の側
//! （[`crate::graphics`]）。画面は、渡された配置を持って動かすだけ。

use super::{Buffer, Screen};
use crate::support::work;

/// 画像の置き方（配置）。セルに錨を下ろしたもので、位置は、持っている行と `col` で決まる。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    /// 置く画像の ID。
    pub image_id: u32,
    /// 配置の番号（`p=`）。0 は番号が無い。
    pub placement_id: u32,
    /// 左上のセルの列（0 始まり）。
    pub col: usize,
    /// 元の画像の使う部分の左端（画素）。
    pub src_x: u32,
    /// 元の画像の使う部分の上端（画素）。
    pub src_y: u32,
    /// 元の画像の使う部分の幅（画素）。0 は右端まで（画像の大きさが分からないときだけ）。
    pub src_w: u32,
    /// 元の画像の使う部分の高さ（画素）。0 は下端まで（画像の大きさが分からないときだけ）。
    pub src_h: u32,
    /// 左上のセルの中でのずれ、横（画素）。セルの幅より小さい。
    pub offset_x: u32,
    /// 左上のセルの中でのずれ、縦（画素）。セルの高さより小さい。
    pub offset_y: u32,
    /// 使うセルの列数（1 以上）。
    pub cols: u32,
    /// 使うセルの行数（1 以上）。
    pub rows: u32,
    /// 重ねる順（`z=`）。負の値は字の下に描く。
    pub z: i32,
    /// `c` も `r` も無く、元の部分を拡大も縮小もせず（画素のまま）置くか。そうでなければ、
    /// `cols` x `rows` のセルいっぱいに引き伸ばして描く。
    pub native_size: bool,
    /// 画素で決めた描く大きさ（幅, 高さ）。Unicode placeholder の配置と、`c` か `r` の片方だけで置いた配置
    /// （縦横比を保つ）が使う。`None` は `native_size` と `cols` x `rows` で決める。
    ///
    /// セルの大きさが要るので、[`crate::Terminal::placements`] が決める。[`Screen::placements`] では `None` のまま。
    pub dest_size: Option<(u32, u32)>,
    /// `c` と `r` のうち、書かれず、縦横比から決めた側。両方書いたときと、両方無いときは `None`。
    pub(crate) auto_side: Option<AutoSide>,
}

/// 縦横比から決めた側（[`Placement`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AutoSide {
    /// 列の数（`r` だけを書いた）。
    Cols,
    /// 行の数（`c` だけを書いた）。
    Rows,
}

impl Screen {
    /// 今の画面（主画面か代替画面）にある配置と、その位置。上の行から順に。
    /// 行は、見えている画面の一番上を 0 とし、スクロールバックの中は負。
    pub fn placements(&self) -> Vec<(i64, &Placement)> {
        let b = self.buf();
        let base = b.scrollback_len() as i64;
        let mut blanks = b.blank_counter();
        let mut out = Vec::new();
        for (i, line) in b.lines.iter().enumerate() {
            if line.placements.is_empty() {
                continue;
            }
            let row = (i + blanks.before(i)) as i64 - base;
            for p in &line.placements {
                out.push((row, p));
            }
        }
        out
    }

    /// カーソルの行に配置を足す。位置の列は `p.col`。
    pub(crate) fn add_placement(&mut self, p: Placement) {
        let y = self.buf().cursor.y;
        self.buf_mut().add_placement(y, p);
    }

    /// 今の画面の配置のうち、`keep` が偽を返したものを捨てる。捨てた配置の画像の ID を返す。
    pub(crate) fn retain_placements(
        &mut self,
        keep: impl FnMut(i64, &Placement) -> bool,
    ) -> Vec<u32> {
        self.buf_mut().retain_placements(keep)
    }

    /// 画像が捨てられたので、その配置を主画面と代替画面の両方から消す。
    pub(crate) fn drop_image_placements(&mut self, ids: &[u32]) {
        // 配置 1 つごとに `ids` を探す
        let mut seen = 0usize;
        let mut keep = |_: i64, p: &Placement| {
            seen += 1;
            !ids.contains(&p.image_id)
        };
        self.buffers.main.retain_placements(&mut keep);
        self.buffers.alt.retain_placements(&mut keep);
        self.charge(work::cells(seen.saturating_mul(ids.len())));
    }

    /// この画像の配置が主画面か代替画面にあるか。
    pub(crate) fn image_is_placed(&mut self, id: u32) -> bool {
        // 両方の画面の全部の行と配置を見る
        for b in [&mut self.buffers.main, &mut self.buffers.alt] {
            b.charge_cells(b.lines.len());
            b.charge_cells(b.placements_bound());
        }
        let has = |b: &Buffer| {
            b.lines
                .iter()
                .any(|l| l.placements.iter().any(|p| p.image_id == id))
        };
        has(&self.buffers.main) || has(&self.buffers.alt)
    }

    /// 見えている画面の配置をすべて消す。
    pub(crate) fn clear_visible_placements(&mut self) {
        let rows = self.rows() as i64;
        self.buf_mut()
            .retain_placements(|row, p| !(row + i64::from(p.rows) > 0 && row < rows));
    }
}
