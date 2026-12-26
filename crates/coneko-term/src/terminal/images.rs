//! 画像の表（kitty graphics で受け取った画像、[`Images`]）: 画像（[`Image`]）とそのアニメーション（[`Animation`]）、
//! 持つ量の上限と古いものから捨てること、ターミナルが決める ID、セルの画素の大きさ、仮の配置（`U=1`）。
//!
//! 命令（APC `G`）の読み取りと返事、どこに置くかを決めて画面に当てることは、プロトコル
//! （`crate::semantics::display::graphics`）がする。仕様と決め事の説明もそちらにある。
//!
//! 仮の配置は、画面の行に付ける配置（`crate::terminal::screen::Placement`）とは別の、自分の型
//! （[`VirtualPlacement`]）で持つ。画面には置かないので、位置（列）と、描く大きさの決め方を持たない。

use crate::support::work;
use std::collections::{HashMap, VecDeque};
use std::ops::RangeInclusive;

/// 持つ画像の合計の大きさの既定の上限（バイト）。kitty の既定と同じ 320 MiB。
pub const DEFAULT_QUOTA: usize = 320 * 1024 * 1024;

/// 持つ画像の数の上限。超えたら古いものから捨てる。
pub const MAX_IMAGES: usize = 4096;

/// 仮の配置を画像の ID と配置の番号から引く表（[`Images::virtual_index`]）。
#[derive(Debug, Default)]
pub(crate) struct VirtualIndex<'a> {
    /// （画像の ID, 配置の番号）ごとの、いちばん新しい仮の配置。
    by_number: HashMap<(u32, u32), &'a VirtualPlacement>,
    /// 画像の ID ごとの、いちばん新しい仮の配置。番号 0 で引くときに使う。
    newest: HashMap<u32, &'a VirtualPlacement>,
}

impl<'a> VirtualIndex<'a> {
    /// 画像 `image_id` の、番号 `placement_id`（0 なら番号を問わない）の、いちばん新しい仮の配置。
    pub(crate) fn get(&self, image_id: u32, placement_id: u32) -> Option<&'a VirtualPlacement> {
        if placement_id == 0 {
            self.newest.get(&image_id).copied()
        } else {
            self.by_number.get(&(image_id, placement_id)).copied()
        }
    }
}

/// 仮の配置（kitty graphics の `U=1`）。画面には置かず、Unicode placeholder が引く。
///
/// 画面の行に付ける配置と違って、位置（列）を持たない（どこに描くかは placeholder の字が決める）。描く大きさも、
/// placeholder が `cols` x `rows` のセルの枠に画像を収めて決めるので、画素のままか・画素で決めた大きさかを持たない。
/// `offset_*` と `z` は placeholder の描き方には使わないが、画面の保存（`a=p` で書き戻す）のために持つ。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VirtualPlacement {
    /// 置く画像の ID。
    pub(crate) image_id: u32,
    /// 配置の番号（`p=`）。0 は番号が無い。
    pub(crate) placement_id: u32,
    /// 元の画像の使う部分の左端（画素）。
    pub(crate) src_x: u32,
    /// 元の画像の使う部分の上端（画素）。
    pub(crate) src_y: u32,
    /// 元の画像の使う部分の幅（画素）。0 は右端まで（画像の大きさが分からないときだけ）。
    pub(crate) src_w: u32,
    /// 元の画像の使う部分の高さ（画素）。0 は下端まで（画像の大きさが分からないときだけ）。
    pub(crate) src_h: u32,
    /// セルの中でのずれ、横（画素）。
    pub(crate) offset_x: u32,
    /// セルの中でのずれ、縦（画素）。
    pub(crate) offset_y: u32,
    /// 枠のセルの列数（1 以上）。
    pub(crate) cols: u32,
    /// 枠のセルの行数（1 以上）。
    pub(crate) rows: u32,
    /// 重ねる順（`z=`）。
    pub(crate) z: i32,
    /// 置いた順番（大きいほど新しい）。画面に置いた配置とも比べられる。
    pub(crate) order: u64,
}

/// 仮の配置（`U=1`）の数の上限。超えたら古いものから捨てる。
pub const MAX_VIRTUALS: usize = 4096;

/// 画像のデータの形式（`f=`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    /// 生の RGB（`f=24`）。1 画素 3 バイト。
    Rgb,
    /// 生の RGBA（`f=32`）。1 画素 4 バイト。
    Rgba,
    /// PNG（`f=100`）。
    Png,
}

/// 受け取った画像。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// 画像の ID（`i=`）。`i=` が無かったときは、ターミナルが決めた ID。
    pub id: u32,
    /// 画像の番号（`I=`）。
    pub number: Option<u32>,
    /// データの形式。
    pub format: ImageFormat,
    /// zlib で圧縮されているか（`o=z`）。
    pub compressed: bool,
    /// 幅（画素）。0 は分からない（圧縮された PNG で `s=` が無かったとき）。
    pub width: u32,
    /// 高さ（画素）。0 は分からない。
    pub height: u32,
    /// base64 を戻したバイト列。圧縮も PNG もそのまま。
    pub data: Vec<u8>,
    /// 持った順に増える通し番号。同じ ID で送り直すと変わる。描く側が、読み解いた画像を
    /// 使い回してよいか（同じ ID で別の画像になっていないか）を確かめるのに使う。
    pub serial: u64,
    /// 同じ ID で送り直された画像なら、その初めの画像の通し番号（送り直していなければ `serial` と同じ）。
    /// 送り直す前に画像を消していれば、引き継がない。描く側が、送り直された画像を読み解き終えるまで、前の画像を
    /// 見せ続けてよいか（消された画像を見せないか）を確かめるのに使う。
    pub first_serial: u64,
    /// アニメーション（コマの操作と再生の状態）。コマを足していなければ空で、止まっている。
    pub animation: Animation,
}

impl Image {
    /// 上限に数えるバイト数。画像のデータと、コマの操作。
    pub fn stored_bytes(&self) -> usize {
        self.data.len() + self.animation.bytes()
    }
}

/// 持っている画像と仮の配置。
#[derive(Debug)]
pub(crate) struct Images {
    /// 画像。ID で引く。
    images: HashMap<u32, Image>,
    /// 画像の ID。古い順。
    order: VecDeque<u32>,
    bytes: usize,
    quota: usize,
    /// 次に ID を決めるときの候補。
    next_auto_id: u32,
    /// 次に画像へ付ける通し番号（[`Image::serial`]）。
    next_serial: u64,
    /// 次の配置の順番（[`Images::next_order`]）。
    next_order: u64,
    /// セルの大きさ（画素。幅, 高さ）。`c`・`r` が無い配置の大きさを決めるのに使う。
    cell_size: (u32, u32),
    /// 捨てた（または送り直して置き換えた）画像の ID。配置を消すために取り出す。
    removed: Vec<u32>,
    /// 仮の配置（`U=1`）。画面には置かず、Unicode placeholder が引く。
    virtuals: Vec<VirtualPlacement>,
    /// 足した仮の配置の数の合計。仮の配置を新しく足す所は、必ずこれを増やす（増やし忘れると、消えたことを見落とす）。
    virtuals_added: u64,
    /// 前に [`Images::take_virtuals_lost`] を呼んだときの、仮の配置の数と、足した仮の配置の数の合計。
    virtuals_settled: Option<(usize, u64)>,
    /// 今の呼び出し（プロトコルの実行・[`Images::set_quota`]）で使った仕事量（[`crate::support::work`]）。
    /// 呼び出しの終わりに取り出して返すので、呼び出しの間は 0。
    work: u64,
}

/// セルの大きさの既定（画素。幅, 高さ）。
pub const DEFAULT_CELL_SIZE: (u32, u32) = (10, 20);

/// ターミナルが決める ID はここから。クライアントが選ぶ小さな ID と重ならないようにする。
pub const AUTO_ID_BASE: u32 = 0x8000_0000;

impl Default for Images {
    fn default() -> Images {
        Images {
            images: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            quota: DEFAULT_QUOTA,
            next_auto_id: AUTO_ID_BASE,
            next_serial: 1,
            next_order: 1,
            cell_size: DEFAULT_CELL_SIZE,
            removed: Vec::new(),
            virtuals: Vec::new(),
            virtuals_added: 0,
            virtuals_settled: None,
            work: 0,
        }
    }
}

impl Images {
    /// 今の呼び出しで使った仕事量を取り出して 0 に戻す。
    pub(crate) fn take_work(&mut self) -> u64 {
        std::mem::take(&mut self.work)
    }

    /// 一覧をなめた分の仕事量を足す（`n` は、なめた要素の数）。
    pub(crate) fn charge(&mut self, n: usize) {
        self.work = self.work.saturating_add(work::cells(n) as u64);
    }

    /// 配置を消した画像を捨てるか確かめた分の仕事量を足す（`n` は、確かめた画像の数）。
    pub(crate) fn charge_freed(&mut self, n: usize) {
        self.work = self.work.saturating_add(n as u64);
    }

    /// 画像の一覧を番号で探す（[`Images::get_by_number`]）分の仕事量を足す。画像 1 つごとに表を引く。
    pub(crate) fn charge_number_lookup(&mut self) {
        self.work = self.work.saturating_add(self.order.len() as u64);
    }

    /// 名前の表を作るか引いた分の仕事量を足す（`n` は、表に入れたか引いた要素の数）。
    pub(crate) fn charge_names(&mut self, n: usize) {
        self.work = self.work.saturating_add(n as u64);
    }

    pub(crate) fn get(&self, id: u32) -> Option<&Image> {
        self.images.get(&id)
    }

    /// 同じ番号の画像のうち、いちばん新しいもの。
    pub(crate) fn get_by_number(&self, number: u32) -> Option<&Image> {
        self.order
            .iter()
            .rev()
            .filter_map(|id| self.images.get(id))
            .find(|i| i.number == Some(number))
    }

    /// 画像。古い順。
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Image> {
        self.order.iter().filter_map(|id| self.images.get(id))
    }

    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(crate) fn quota(&self) -> usize {
        self.quota
    }

    pub(crate) fn cell_size(&self) -> (u32, u32) {
        self.cell_size
    }

    pub(crate) fn set_cell_size(&mut self, w: u32, h: u32) {
        if w > 0 && h > 0 {
            self.cell_size = (w, h);
        }
    }

    /// 新しい配置に付ける、置いた順番。1 から始まり、呼ぶたびに増える。
    pub(crate) fn next_order(&mut self) -> u64 {
        let order = self.next_order;
        self.next_order += 1;
        order
    }

    /// 仮の配置を足す。同じ画像の同じ番号のものは置き換える。数が上限を超えたら古いものから捨てる。
    pub(crate) fn add_virtual(&mut self, p: VirtualPlacement) {
        self.charge(self.virtuals.len());
        self.virtuals
            .retain(|v| !(v.image_id == p.image_id && v.placement_id == p.placement_id));
        if self.virtuals.len() >= MAX_VIRTUALS {
            let over = self.virtuals.len() + 1 - MAX_VIRTUALS;
            self.virtuals.drain(..over);
        }
        self.virtuals.push(p);
        self.virtuals_added += 1;
    }

    /// 前に呼んだときから、仮の配置が 1 つでも消えたか（初めて呼んだときは `true`）。足した数と今の数から決める。
    pub(crate) fn take_virtuals_lost(&mut self) -> bool {
        let now = (self.virtuals.len(), self.virtuals_added);
        let lost = self.virtuals_settled.is_none_or(|(before, added)| {
            (now.0 as u64) < (before as u64).saturating_add(now.1 - added)
        });
        self.virtuals_settled = Some(now);
        lost
    }

    /// 仮の配置。足した順。
    pub(crate) fn virtuals(&self) -> &[VirtualPlacement] {
        &self.virtuals
    }

    /// 仮の配置があるか。
    pub(crate) fn has_virtuals(&self) -> bool {
        !self.virtuals.is_empty()
    }

    /// 画像 `image_id` の仮の配置。`placement_id` が 0 なら、その画像のどれでもよい（新しいもの）。
    /// 一覧を端から見る。何度も引くときは [`Images::virtual_index`] の表を使う。
    #[cfg(test)]
    pub(crate) fn virtual_placement(
        &self,
        image_id: u32,
        placement_id: u32,
    ) -> Option<&VirtualPlacement> {
        self.virtuals.iter().rev().find(|v| {
            v.image_id == image_id && (placement_id == 0 || v.placement_id == placement_id)
        })
    }

    /// 仮の配置を画像の ID と配置の番号から引く表。何度も引くときに、先に 1 度だけ作る（仮の配置の数だけの
    /// 手間）。
    pub(crate) fn virtual_index(&self) -> VirtualIndex<'_> {
        let mut index = VirtualIndex::default();
        // 後に足したものが勝つように、足した順に入れて上書きする
        for v in &self.virtuals {
            index.by_number.insert((v.image_id, v.placement_id), v);
            index.newest.insert(v.image_id, v);
        }
        index
    }

    pub(crate) fn take_removed(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.removed)
    }

    /// 上限を変える。超えている分は、古い画像から捨てる。使った仕事量を返す。
    pub(crate) fn set_quota(&mut self, quota: usize) -> u64 {
        self.quota = quota;
        self.evict_to(quota);
        self.take_work()
    }

    /// 全部捨てる（分割送信の途中は、プロトコルの側で捨てる）。
    pub(crate) fn clear(&mut self) {
        self.images.clear();
        self.order.clear();
        self.bytes = 0;
        self.virtuals.clear();
    }

    fn evict_to(&mut self, limit: usize) {
        while self.bytes > limit && self.forget_oldest() {}
    }

    /// いちばん古い画像を捨てる。無ければ `false`。
    fn forget_oldest(&mut self) -> bool {
        match self.order.pop_front() {
            Some(id) => {
                self.forget(id);
                true
            }
            None => false,
        }
    }

    /// `keep` 以外の画像を古い順に、合計が `limit` 以下になるまで捨てる。
    pub(crate) fn evict_keeping(&mut self, limit: usize, keep: u32) {
        while self.bytes > limit {
            let Some(pos) = self.order.iter().position(|&i| i != keep) else {
                break;
            };
            self.charge(pos);
            if let Some(id) = self.order.remove(pos) {
                self.forget(id);
            }
        }
    }

    /// `order` から外した画像 `id` を捨てる。
    fn forget(&mut self, id: u32) {
        if let Some(img) = self.images.remove(&id) {
            // 仮の配置の一覧と、画像のコマの操作の一覧をなめる
            self.charge(self.virtuals.len() + img.animation.ops.len());
            self.bytes -= img.stored_bytes();
            self.removed.push(id);
            self.virtuals.retain(|v| v.image_id != id);
        }
    }

    /// `id` の画像があれば捨てる。
    pub(crate) fn remove(&mut self, id: u32) {
        if self.images.contains_key(&id) {
            self.charge(self.order.len());
            self.order.retain(|&i| i != id);
            self.forget(id);
        }
    }

    /// 画像を入れる。同じ ID の画像は置き換える。上限を超えるなら古いものから捨てる。
    /// 1 つだけで上限を超えるときは入れずに `false`。
    pub(crate) fn insert(&mut self, mut image: Image) -> bool {
        if image.stored_bytes() > self.quota {
            return false;
        }
        image.serial = self.next_serial;
        self.next_serial += 1;
        image.first_serial = self
            .get(image.id)
            .map_or(image.serial, |old| old.first_serial);
        self.remove(image.id);
        self.evict_to(self.quota - image.stored_bytes());
        while self.order.len() >= MAX_IMAGES && self.forget_oldest() {}
        self.bytes += image.stored_bytes();
        // ターミナルが決める ID の範囲の ID を名指しで入れたとき（書き出した画面を書き戻したとき）は、
        // 次に決める ID をその先へ進める。書き出した側と、あとで決める ID がなるべく揃う。
        if image.id >= AUTO_ID_BASE && image.id >= self.next_auto_id {
            self.next_auto_id = image.id.checked_add(1).unwrap_or(AUTO_ID_BASE);
        }
        self.order.push_back(image.id);
        self.images.insert(image.id, image);
        true
    }

    pub(crate) fn fresh_id(&mut self) -> u32 {
        loop {
            self.charge(1);
            let id = self.next_auto_id;
            self.next_auto_id = self.next_auto_id.checked_add(1).unwrap_or(AUTO_ID_BASE);
            if self.get(id).is_none() {
                return id;
            }
        }
    }

    /// 画像 `id` を書き換えるために引く。
    pub(crate) fn image_mut(&mut self, id: u32) -> Option<&mut Image> {
        self.images.get_mut(&id)
    }

    /// 画像 `id` にコマの操作を足す。上限を超えるなら、ほかの画像を古いものから捨てる。その画像だけで上限を超えるときは
    /// 足さずに `false`。
    #[must_use]
    pub(crate) fn push_op(&mut self, id: u32, op: FrameOp) -> bool {
        let cost = op.cost();
        // 上限に数えるバイト数は、画像のコマの操作を全部なめて出す
        self.charge(self.get(id).map_or(0, |i| i.animation.ops.len()));
        let own = self.get(id).map_or(0, Image::stored_bytes);
        if own + cost > self.quota {
            return false;
        }
        self.evict_keeping(self.quota - cost, id);
        if let Some(img) = self.image_mut(id) {
            img.animation.ops.push(op);
            self.bytes += cost;
        }
        true
    }

    /// 画像 `id` の仮の配置を消す。`placement` が 0 なら、その画像のどれでも。1 つでも消したら `true`。
    pub(crate) fn remove_virtuals(&mut self, id: u32, placement: u32) -> bool {
        self.charge(self.virtuals.len());
        let before = self.virtuals.len();
        self.virtuals
            .retain(|v| !(v.image_id == id && (placement == 0 || v.placement_id == placement)));
        self.virtuals.len() != before
    }

    /// ID が `ids` にある画像の仮の配置を、すべて消す。
    pub(crate) fn remove_virtuals_of(&mut self, ids: &RangeInclusive<u32>) {
        self.charge(self.virtuals.len());
        self.virtuals.retain(|v| !ids.contains(&v.image_id));
    }

    /// ID が `ids` にある画像の ID。古い順。
    pub(crate) fn ids_in(&mut self, ids: &RangeInclusive<u32>) -> Vec<u32> {
        self.charge(self.order.len());
        self.order
            .iter()
            .copied()
            .filter(|id| ids.contains(id))
            .collect()
    }

    /// 画像 `id` の仮の配置があるか。
    pub(crate) fn has_virtual_of(&mut self, id: u32) -> bool {
        self.charge(self.virtuals.len());
        self.virtuals.iter().any(|v| v.image_id == id)
    }

    /// 画像 `id` のいまのコマの表示時間が過ぎたと知らされて、次のコマへ進める。進んだら `true`。
    pub(crate) fn step_animation(&mut self, id: u32) -> bool {
        self.image_mut(id).is_some_and(|i| i.animation.step())
    }
}

// ---- アニメーション ----
//
// コマの絵は合成しない。Rust の本体は、コマを作る「操作」（データを置く、別のコマの四角を重ねる）を届いた順に
// 持ち、コマごとの表示時間と再生の状態を持つだけ。PNG と zlib を読み解けるのは描く側（ブラウザー）だけなので、
// 合成も描く側が、操作を順に当てて行う。時計も持たない。次のコマへ進める時刻は描く側が決め、
// [`Animation::step`] で知らせる。

/// コマの表示時間の既定（ミリ秒）。根のコマ（1 コマ目）は 0。
pub const DEFAULT_GAP: i32 = 40;

/// 1 つの画像が持てるコマの数の上限。
pub const MAX_FRAMES: usize = 1000;

/// 1 つの画像が持てる操作の数の上限。
pub const MAX_OPS: usize = 10_000;

/// 操作 1 つが、データのほかに上限へ数えるバイト数。
const OP_COST: usize = 64;

/// 新しい（または編集する）コマの下地。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameBase {
    /// 編集するコマそのもの（`r=`）。
    Edit,
    /// 別のコマの絵（`c=`、1 始まり）。
    Frame(u32),
    /// 1 色（`Y=`、0xRRGGBBAA）。
    Color(u32),
}

/// コマを作る操作。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameOp {
    /// コマ `target`（1 始まり。いまのコマ数 + 1 なら新しいコマ）の下地に、データを `(x, y)` から置く。
    Load {
        /// 作る（編集する）コマ。
        target: u32,
        /// 下地。
        base: FrameBase,
        /// データを置く左端（画素）。
        x: u32,
        /// データを置く上端（画素）。
        y: u32,
        /// データの幅（画素）。0 は分からない（圧縮された PNG）。読み解いた大きさを使う。
        width: u32,
        /// データの高さ（画素）。0 は分からない。
        height: u32,
        /// 置き換え（`X=1`）か。そうでなければアルファ合成。
        overwrite: bool,
        /// データの形式。
        format: ImageFormat,
        /// zlib で圧縮されているか。
        compressed: bool,
        /// base64 を戻したバイト列（圧縮も PNG もそのまま）。
        data: Vec<u8>,
    },
    /// コマ `src` の四角を、コマ `dst` の四角に重ねる（`a=c`）。
    Compose {
        /// 重ねる元のコマ。
        src: u32,
        /// 重ねられるコマ。
        dst: u32,
        /// 元の四角の左端。
        src_x: u32,
        /// 元の四角の上端。
        src_y: u32,
        /// 重ねる先の四角の左端。
        dst_x: u32,
        /// 重ねる先の四角の上端。
        dst_y: u32,
        /// 四角の幅。
        width: u32,
        /// 四角の高さ。
        height: u32,
        /// 置き換え（`C=1`）か。
        overwrite: bool,
    },

    /// コマ `target` を消す（`a=d` の `d=f`）。後ろのコマの番号は 1 つずつ減る。
    Delete {
        /// 消すコマ。
        target: u32,
    },
}

impl FrameOp {
    pub(crate) fn cost(&self) -> usize {
        OP_COST
            + match self {
                FrameOp::Load { data, .. } => data.len(),
                FrameOp::Compose { .. } | FrameOp::Delete { .. } => 0,
            }
    }
}

/// 再生の状態（`a=a` の `s=`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    /// 止まっている（`s=1`）。はじめはこれ。
    Stopped,
    /// 回す。最後のコマに着いたら、次のコマが届くまで待つ（`s=2`）。
    Loading,
    /// 回す。最後のコマの次は最初に戻る（`s=3`）。
    Running,
}

/// 画像のアニメーション。画像の 1 コマ目（根）は画像そのもの。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Animation {
    /// コマを作る操作を、届いた順に。
    pub ops: Vec<FrameOp>,
    /// コマごとの表示時間（ミリ秒）。1 つ目が根。負は、すぐ次へ進む（見せない）コマ。
    pub gaps: Vec<i32>,
    /// 再生の状態。
    pub state: PlayState,
    /// いまのコマ（1 始まり）。
    pub current: u32,
    /// 回す回数。0 は止めるまで回し続ける。
    pub loops: u32,
    /// 回し終えた回数。
    pub played: u32,
}

impl Default for Animation {
    fn default() -> Animation {
        Animation {
            ops: Vec::new(),
            gaps: vec![0],
            state: PlayState::Stopped,
            current: 1,
            loops: 0,
            played: 0,
        }
    }
}

impl Animation {
    /// コマの数（根を含む）。
    pub fn frame_count(&self) -> usize {
        self.gaps.len()
    }

    /// いまのコマの表示時間（ミリ秒）。
    pub fn current_gap(&self) -> i32 {
        self.gaps
            .get(self.current as usize - 1)
            .copied()
            .unwrap_or(0)
    }

    /// 操作が使うバイト数（画像の上限に数える）。
    pub(crate) fn bytes(&self) -> usize {
        self.ops.iter().map(FrameOp::cost).sum()
    }

    /// コマ `target`（1 始まり。2 つ以上あるコマの 1 つ）の表示時間を除き、いまのコマの番号を合わせる。消したのが
    /// いまのコマなら、次のコマ（最後のコマだったなら、その前のコマ）がいまのコマになる。
    pub(crate) fn remove_frame(&mut self, target: u32) {
        self.gaps.remove(target as usize - 1);
        if self.current > target || self.current as usize > self.gaps.len() {
            self.current -= 1;
        }
    }

    /// いまのコマの表示時間が過ぎたと知らされたとき、次のコマへ進める。進んだら `true`。
    ///
    /// 表示時間が負のコマは飛ばす。最後のコマの次は、`Running` なら最初に戻る（決めた回数を
    /// 回し終えていたら止まる）。`Loading` なら動かず待つ。止まっていれば何もしない。
    pub fn step(&mut self) -> bool {
        if self.state == PlayState::Stopped {
            return false;
        }
        let n = self.frame_count() as u32;
        let mut cur = self.current;
        let mut played = self.played;
        for _ in 0..=n {
            cur += 1;
            if cur > n {
                if self.state == PlayState::Loading {
                    return false;
                }
                played += 1;
                if self.loops != 0 && played >= self.loops {
                    self.state = PlayState::Stopped;
                    self.played = 0;
                    return false;
                }
                cur = 1;
            }
            if self.gaps[cur as usize - 1] >= 0 {
                self.current = cur;
                self.played = played;
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    //! 仮の配置（`U=1`）の数の上限。[`Images`] は公開していないため、ここで直接確かめる。
    //! 端末の公開 API から確かめられる上限は、crate 直下の `tests/graphics/limits.rs` に置く。

    use super::*;

    #[test]
    fn the_number_of_virtual_placements_is_limited_and_the_oldest_go_first() {
        let mut g = Images::default();
        let virt = |placement_id: u32| VirtualPlacement {
            image_id: 1,
            placement_id,
            src_x: 0,
            src_y: 0,
            src_w: 0,
            src_h: 0,
            offset_x: 0,
            offset_y: 0,
            cols: 1,
            rows: 1,
            z: 0,
            order: 0,
        };
        let n = MAX_VIRTUALS as u32 + 5;
        for p in 1..=n {
            g.add_virtual(virt(p));
        }
        assert_eq!(g.virtuals().len(), MAX_VIRTUALS);
        assert!(g.virtual_placement(1, 5).is_none());
        assert!(g.virtual_placement(1, 6).is_some());
        assert!(g.virtual_placement(1, n).is_some());
        // 同じ番号を足し直すと置き換えで、数は増えない
        g.add_virtual(virt(n));
        assert_eq!(g.virtuals().len(), MAX_VIRTUALS);
    }

    #[test]
    fn the_virtual_index_answers_like_virtual_placement() {
        let mut g = Images::default();
        let virt = |image_id: u32, placement_id: u32, order: u64| VirtualPlacement {
            image_id,
            placement_id,
            src_x: 0,
            src_y: 0,
            src_w: 0,
            src_h: 0,
            offset_x: 0,
            offset_y: 0,
            cols: 1,
            rows: 1,
            z: 0,
            order,
        };
        for (i, (id, p)) in [(1, 0), (1, 3), (2, 0), (1, 0), (2, 5), (1, 7)]
            .into_iter()
            .enumerate()
        {
            g.add_virtual(virt(id, p, i as u64));
        }
        let index = g.virtual_index();
        for id in 0..=3 {
            for p in [0, 3, 5, 7, 9] {
                assert_eq!(
                    index.get(id, p),
                    g.virtual_placement(id, p),
                    "image {id}, placement {p}"
                );
            }
        }
    }
}
