//! 範囲のセルの属性の書き換え（[`Screen::change_attrs_in`]）: 範囲（[`Area`]）と形（[`Extent`]）を、原点モード・
//! スクロール範囲・画面の大きさに当ててセルにし、そのセルの属性を変える。
//!
//! どの属性をどう変えるか（SGR の読み方・反転する属性の選び方）は知らない。呼ぶ側が渡す関数がする。

use super::{Attrs, Screen};
use crate::support::work;

/// 属性を変える範囲。行と桁は 0 から数える。行は、原点モードではスクロール範囲の上端から数える。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Area {
    /// 上の行。
    pub(crate) top: usize,
    /// 左の桁。
    pub(crate) left: usize,
    /// 下の行（含む）。`None` なら範囲の下端（原点モードでなければ画面の下端）まで。
    pub(crate) bottom: Option<usize>,
    /// 右の桁（含む）。`None` なら右端まで。
    pub(crate) right: Option<usize>,
}

/// 範囲の形。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Extent {
    /// 始めの位置から終わりの位置まで、行をまたいで続ける。
    Stream,
    /// 矩形。
    Rectangle,
}

impl Screen {
    /// `area` のセルの属性を `f` で書き換える。字は変えない。`origin` は原点モード（行をスクロール範囲の上端から
    /// 数え、範囲の下端で止める）。範囲の下は画面の下端、右は右端で止める。範囲が空なら何もしない。
    ///
    /// `weight` は、セル 1 つに `f` がする仕事の重さ。通る行ごとに、行の桁の数の `weight` 倍を仕事量に数える
    /// （書き換えたセルの数は [`Screen::update_attrs`] が足す）。
    pub(crate) fn change_attrs_in(
        &mut self,
        area: Area,
        extent: Extent,
        origin: bool,
        weight: usize,
        mut f: impl FnMut(&mut Attrs),
    ) {
        let rows = self.rows();
        let cols = self.cols();
        let (first, last) = if origin {
            self.scroll_region()
        } else {
            (0, rows - 1)
        };
        // 行は 0 始まりの画面の行。範囲より下は、範囲の最後の行に収める。
        let top = first.saturating_add(area.top);
        let bottom = match area.bottom {
            None => last,
            Some(v) => first.saturating_add(v).min(last),
        };
        let left = area.left;
        let right = match area.right {
            None => cols - 1,
            Some(v) => v.min(cols - 1),
        };
        if top > bottom || left >= cols {
            return;
        }
        let rect = extent == Extent::Rectangle;
        if (rect || top == bottom) && left > right {
            return;
        }
        for y in top..=bottom {
            self.charge(work::cells(cols.saturating_mul(weight)));
            let (x0, x1) = if rect || top == bottom {
                (left, right + 1)
            } else {
                // 行の流れ: 最初の行は左から行末、最後の行は行頭から右まで、間は行全体。
                (
                    if y == top { left } else { 0 },
                    if y == bottom { right + 1 } else { cols },
                )
            };
            self.update_attrs(y, x0, x1, &mut f);
        }
    }
}
