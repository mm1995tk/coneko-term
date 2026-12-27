//! 画像の配置。セルに錨を下ろした画像の置き方（[`Placement`]）と、画面がそれを行と一緒に持つ操作。
//!
//! 配置は、左上のセルがある行（[`super::Line`]）に付けて持つ。行が動けば配置も動き（スクロール、IL・DL、
//! スクロールバックへの押し出し、折り返しの組み直し）、行が捨てられれば配置も消える。画像の中身（画素・
//! アニメーション・番号の振り方・容量の上限）と、どこに置くかを決めるのは kitty graphics の側
//! （[`crate::graphics`]）。画面は、渡された配置を持って動かすだけ。
//!
//! ほかの配置を親にする配置（[`RelativePlacement`]）は、行には付けず、画面ごとの一覧で持つ。位置は持たず、読むたびに
//! 親の位置とずれから決める（[`Screen::relative_positions`]）ので、親が動けば一緒に動く。

use super::{Buffer, Screen};
use crate::support::work;
use std::collections::{HashMap, HashSet};
use terminal_specs::spec::kitty::graphics::MIN_RELATIVE_CHAIN;

/// 画像の置き方（配置）。セルに錨を下ろしたもので、位置は、持っている行と `col` で決まる。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    /// 置く画像の ID。
    pub image_id: u32,
    /// 配置の番号（`p=`）。0 は番号が無い。
    pub placement_id: u32,
    /// 左上のセルの列（0 始まり）。ほかの配置を基準にした配置では 0（位置は [`crate::graphics::PlacedImage`] が持つ）。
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
    /// 置いた順番（大きいほど新しい）。同じ番号で置き直しても変わらない。画面にある配置では重ならない。
    /// [`crate::Terminal::placements`] では 0。
    pub(crate) order: u64,
}

/// 縦横比から決めた側（[`Placement`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AutoSide {
    /// 列の数（`r` だけを書いた）。
    Cols,
    /// 行の数（`c` だけを書いた）。
    Rows,
}

impl Placement {
    /// 配置の名前。
    pub(crate) fn name(&self) -> PlacementName {
        PlacementName::new(self.image_id, self.placement_id, self.order)
    }
}

/// 配置 1 つを指す名前。番号のある配置は画像の ID と番号で、番号の無い配置は画像の ID と置いた順番で見分ける。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct PlacementName {
    /// 画像の ID。
    pub(crate) image_id: u32,

    /// 配置の番号。0 は番号が無い。
    pub(crate) placement_id: u32,

    /// 番号の無い配置の、置いた順番。番号があれば 0。
    order: u64,
}

impl PlacementName {
    /// `order` は置いた順番（[`Placement::order`]）。番号があれば使わない。
    pub(crate) fn new(image_id: u32, placement_id: u32, order: u64) -> Self {
        PlacementName {
            image_id,
            placement_id,
            order: if placement_id == 0 { order } else { 0 },
        }
    }
}

/// ほかの配置（親）を基準にした配置。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RelativePlacement {
    /// 置き方。列（`col`）は使わず、0。
    pub(crate) placement: Placement,

    /// 親の配置。
    pub(crate) parent: PlacementName,

    /// 親の左上のセルからのずれ（列）。負は左。
    pub(crate) columns: i32,

    /// 親の左上のセルからのずれ（行）。負は上。
    pub(crate) rows: i32,
}

/// 1 つの画面（主画面か代替画面）が持つ、ほかの配置を基準にした配置の数の上限。
pub const MAX_RELATIVES: usize = 4096;

/// 配置 `name` から、親へ順にたどった相対の配置（自分を含む）。相対でない配置に着いたら終わる。
fn chain(
    relatives: &[RelativePlacement],
    name: PlacementName,
) -> impl Iterator<Item = &RelativePlacement> {
    let find = move |name| relatives.iter().find(move |r| r.placement.name() == name);
    std::iter::successors(find(name), move |r| find(r.parent))
}

/// 配置 `name` の下に、相対の配置が何段連なっているか。
fn height(relatives: &[RelativePlacement], name: PlacementName) -> usize {
    let mut parents = HashSet::from([name]);
    let mut height = 0;
    loop {
        let mut children = relatives
            .iter()
            .filter(|r| parents.contains(&r.parent))
            .peekable();
        if children.peek().is_none() {
            return height;
        }
        height += 1;
        parents = children.map(|r| r.placement.name()).collect();
    }
}

impl Buffer {
    /// 行に付いた配置の、親として指すときの名前と位置（行, 列）。行の数え方は [`Screen::placements`] と同じ。
    fn anchored_positions(&self) -> HashMap<PlacementName, (i64, i64)> {
        let mut out = HashMap::new();
        for (row, p) in self.placements() {
            out.entry(p.name()).or_insert((row, p.col as i64));
        }
        out
    }

    /// 相対の配置を、親が子より先に来る順に並べたもの。
    pub(crate) fn relatives_parents_first(&self) -> Vec<&RelativePlacement> {
        let mut sorted: Vec<&RelativePlacement> = self.relatives.iter().collect();
        sorted.sort_by_cached_key(|r| chain(&self.relatives, r.parent).count());
        sorted
    }

    /// `keep` が偽を返した相対の配置を捨てる。捨てた配置の画像の ID を返す。
    fn retain_relatives(&mut self, mut keep: impl FnMut(&RelativePlacement) -> bool) -> Vec<u32> {
        let mut removed = Vec::new();
        self.charge(self.relatives.len());
        self.relatives.retain(|r| {
            let k = keep(r);
            if !k {
                removed.push(r.placement.image_id);
            }
            k
        });
        removed
    }

    /// 行に付いた配置と相対の配置の数。
    fn placement_count(&self) -> usize {
        let anchored: usize = self.lines.iter().map(|l| l.placements.len()).sum();
        anchored + self.relatives.len()
    }

    /// 親が（親の親も含めて）無くなった相対の配置を捨てる。捨てた配置の画像の ID を返す。`virtuals_lost` は、
    /// 前の片付けのあとに仮の配置が消えたか。前の片付けのあとに配置がどれも消えていなければ、親の無くなった
    /// 配置も無いので、親をたどらない。
    fn drop_orphans(
        &mut self,
        virtuals_lost: bool,
        is_virtual: impl Fn(PlacementName) -> bool,
    ) -> Vec<u32> {
        if self.relatives.is_empty() {
            self.settled = None;
            return Vec::new();
        }
        self.charge_cells(self.lines.len());
        let count = self.placement_count();
        let lost = self.settled.is_none_or(|(before, added)| {
            (count as u64) < (before as u64).saturating_add(self.placements_added - added)
        });
        if !lost && !virtuals_lost {
            self.settled = Some((count, self.placements_added));
            return Vec::new();
        }
        let mut present: HashSet<PlacementName> = self.anchored_positions().into_keys().collect();
        // 行に付いた配置を表に入れ、相対の配置ごとに、親が仮の配置かを引く
        self.charge(present.len() + self.relatives.len());
        present.extend(
            self.relatives
                .iter()
                .map(|r| r.parent)
                .filter(|&parent| is_virtual(parent)),
        );
        // 根から 1 段ずつ、残る配置を足す
        loop {
            self.charge(self.relatives.len());
            let before = present.len();
            let reached: Vec<PlacementName> = self
                .relatives
                .iter()
                .filter(|r| present.contains(&r.parent))
                .map(|r| r.placement.name())
                .collect();
            present.extend(reached);
            if present.len() == before {
                break;
            }
        }
        let removed = self.retain_relatives(|r| present.contains(&r.parent));
        self.settled = Some((self.placement_count(), self.placements_added));
        removed
    }

    fn placements(&self) -> Vec<(i64, &Placement)> {
        let base = self.scrollback_len() as i64;
        let mut blanks = self.blank_counter();
        let mut out = Vec::new();
        for (i, line) in self.lines.iter().enumerate() {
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
}

impl Buffer {
    /// この名前の配置（相対の配置を含む）を消す。
    pub(super) fn remove_named(&mut self, name: PlacementName) {
        self.retain_placements(|_, p| p.name() != name);
        self.retain_relatives(|r| r.placement.name() != name);
    }
}

impl Screen {
    /// 今の画面（主画面か代替画面）にある配置と、その位置。上の行から順に。
    /// 行は、見えている画面の一番上を 0 とし、スクロールバックの中は負。
    pub fn placements(&self) -> Vec<(i64, &Placement)> {
        self.buf().placements()
    }

    /// 今の画面の、ほかの配置を基準にした配置。足した順。
    pub(crate) fn relatives(&self) -> &[RelativePlacement] {
        &self.buf().relatives
    }

    /// 今の画面の、ほかの配置を基準にした配置と、親から決めた位置（行, 列）。行の数え方は [`Screen::placements`] と
    /// 同じで、列は画面の外（負を含む）にもなる。`virtual_position` は、画面の行に付いていない親（仮の配置）の位置を
    /// 返す。親の位置が決まらなければ、位置は `None`。
    pub(crate) fn relative_positions(
        &self,
        virtual_position: impl Fn(PlacementName) -> Option<(i64, i64)>,
    ) -> Vec<(Option<(i64, i64)>, &RelativePlacement)> {
        let b = self.buf();
        if b.relatives.is_empty() {
            return Vec::new();
        }
        let anchored = b.anchored_positions();
        let named: HashMap<PlacementName, &RelativePlacement> = b
            .relatives
            .iter()
            .map(|r| (r.placement.name(), r))
            .collect();
        let position = |r: &RelativePlacement| {
            let (mut row, mut col) = (0, 0);
            let mut at = r;
            loop {
                row += i64::from(at.rows);
                col += i64::from(at.columns);
                let root = anchored.get(&at.parent).copied();
                if let Some((y, x)) = root.or_else(|| virtual_position(at.parent)) {
                    return Some((y + row, x + col));
                }
                at = named.get(&at.parent)?;
            }
        };
        b.relatives.iter().map(|r| (position(r), r)).collect()
    }

    /// 今の画面にある配置（相対の配置を含む）。
    fn all_placements(&mut self) -> impl Iterator<Item = &Placement> {
        self.charge_placements();
        let b = self.buf();
        b.lines
            .iter()
            .flat_map(|l| &l.placements)
            .chain(b.relatives.iter().map(|r| &r.placement))
    }

    /// 今の画面にある、この名前の配置（相対の配置を含む）の、置いた順番。無ければ `None`。
    pub(crate) fn placement_order(&mut self, name: PlacementName) -> Option<u64> {
        self.all_placements()
            .find(|p| p.name() == name)
            .map(|p| p.order)
    }

    /// 今の画面にある、この画像の配置（相対の配置を含む）のうち、いちばん古いものの順番と名前。
    pub(crate) fn oldest_placement(&mut self, image_id: u32) -> Option<(u64, PlacementName)> {
        self.all_placements()
            .filter(|p| p.image_id == image_id)
            .map(|p| (p.order, p.name()))
            .min_by_key(|&(order, _)| order)
    }

    /// 今の画面の配置（相対の配置を含む）を全部なめる分の仕事量を足す。
    fn charge_placements(&mut self) {
        let b = self.buf_mut();
        b.charge_cells(b.lines.len());
        b.charge(b.placements_bound() + b.relatives.len());
    }

    /// 今の画面の配置 `parent` の下に配置 `name` を置くと、親をたどって自分に戻るか。
    pub(crate) fn makes_cycle(&mut self, name: PlacementName, parent: PlacementName) -> bool {
        self.charge_chain();
        name == parent || chain(&self.buf().relatives, parent).any(|r| r.parent == name)
    }

    /// 今の画面の配置 `parent` の下に配置 `name` を置いたときの、相対の配置が連なる長さ。すでに `name` の下に
    /// 連なっているものも数える。
    pub(crate) fn chain_length(&mut self, name: PlacementName, parent: PlacementName) -> usize {
        self.charge_chain();
        let relatives = &self.buf().relatives;
        chain(relatives, parent).count() + 1 + height(relatives, name)
    }

    /// 今の画面の相対の配置の位置を求める（[`Screen::relative_positions`]）分の仕事量を足す。行に付いた配置を
    /// 表にし、相対の配置ごとに親をたどって表を引く。
    pub(super) fn charge_relative_positions(&mut self) {
        let b = self.buf_mut();
        if b.relatives.is_empty() {
            return;
        }
        b.charge_cells(b.lines.len());
        b.charge(b.placements_bound() + b.relatives.len().saturating_mul(MIN_RELATIVE_CHAIN + 2));
    }

    /// 相対の配置の一覧を、連なりの段の数だけなめる分の仕事量を足す。
    fn charge_chain(&mut self) {
        let b = self.buf_mut();
        b.charge(b.relatives.len().saturating_mul(10));
    }

    /// 今の画面に、ほかの配置を基準にした配置を足す。同じ画像の同じ（0 でない）番号の配置は置き換える。
    pub(crate) fn add_relative(&mut self, r: RelativePlacement) {
        let b = self.buf_mut();
        if r.placement.placement_id != 0 {
            b.remove_named(r.placement.name());
        }
        b.relatives.push(r);
        b.placements_added += 1;
    }

    /// この名前の配置を、主画面と代替画面の両方から消す。
    pub(crate) fn remove_placement(&mut self, name: PlacementName) {
        self.buffers.main.remove_named(name);
        self.buffers.alt.remove_named(name);
    }

    /// 今の画面の、ほかの配置を基準にした配置のうち、`keep` が偽を返したものを捨てる。`keep` は足した順に呼ぶ。
    /// 捨てた配置の画像の ID を返す。
    pub(crate) fn retain_relatives(
        &mut self,
        keep: impl FnMut(&RelativePlacement) -> bool,
    ) -> Vec<u32> {
        self.buf_mut().retain_relatives(keep)
    }

    /// 親が無くなった相対の配置を、主画面と代替画面の両方から捨てる。`virtuals_lost` は、前の片付けのあとに
    /// 仮の配置が消えたか。`is_virtual` は、名前が仮の配置のものか。捨てた配置の画像の ID を返す。
    pub(crate) fn drop_orphans(
        &mut self,
        virtuals_lost: bool,
        is_virtual: impl Fn(PlacementName) -> bool,
    ) -> Vec<u32> {
        let mut removed = self.buffers.main.drop_orphans(virtuals_lost, &is_virtual);
        removed.extend(self.buffers.alt.drop_orphans(virtuals_lost, &is_virtual));
        removed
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
        for b in [&mut self.buffers.main, &mut self.buffers.alt] {
            b.retain_relatives(|r| keep(0, &r.placement));
        }
        self.charge(work::cells(seen.saturating_mul(ids.len())));
    }

    /// この画像の配置が主画面か代替画面にあるか。
    pub(crate) fn image_is_placed(&mut self, id: u32) -> bool {
        // 両方の画面の全部の行と配置を見る
        for b in [&mut self.buffers.main, &mut self.buffers.alt] {
            b.charge_cells(b.lines.len());
            b.charge_cells(b.placements_bound() + b.relatives.len());
        }
        let has = |b: &Buffer| {
            b.lines
                .iter()
                .any(|l| l.placements.iter().any(|p| p.image_id == id))
                || b.relatives.iter().any(|r| r.placement.image_id == id)
        };
        has(&self.buffers.main) || has(&self.buffers.alt)
    }

    /// 見えている画面の配置をすべて消す。仮の配置を親にする配置は、親と同じく残す（描く場所を決める字が消えれば
    /// 出なくなる）。
    pub(crate) fn clear_visible_placements(&mut self) {
        self.charge_relative_positions();
        let rows = self.rows() as i64;
        let visible = |row: i64, p: &Placement| row + i64::from(p.rows) > 0 && row < rows;
        let mut shown = self
            .relative_positions(|_| None)
            .into_iter()
            .map(|(at, r)| at.is_some_and(|(row, _)| visible(row, &r.placement)))
            .collect::<Vec<bool>>()
            .into_iter();
        let b = self.buf_mut();
        b.retain_placements(|row, p| !visible(row, p));
        b.retain_relatives(|_| !shown.next().unwrap_or(false));
    }
}
