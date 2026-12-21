//! kitty graphics（APC `G`）の命令の実行。画像の持ち方と命令の読み方は [`crate::graphics`] にある。ここは、
//! 画像の側が頼んだ仕事（配置を画面に置く・消す・行を送る）を画面に当てる。呼ぶ側が画像と配置を引く・
//! アニメーションを進める・容量の上限とセルの大きさを変える公開 API（`impl Terminal`）もここに置く。

use super::outbox::Outbox;
use super::pending::Pending;
use super::state::Sink;
use super::work_meter::WorkMeter;
use super::Terminal;
use crate::graphics::{DeleteSpec, DeleteTarget, Effect, Graphics, Image, PlacedImage, Placement};
use crate::screen::Screen;
use coneko_term_codec::command::graphics;

/// 画像の命令が借りる状態。画像・画面・持ち越し（配置のあとの行送り）を書き、返事を出す。
pub(super) struct Images<'a> {
    pub(super) graphics: &'a mut Graphics,
    pub(super) screen: &'a mut Screen,
    pub(super) pending: &'a mut Option<Pending>,
    pub(super) outbox: &'a mut Outbox,
    pub(super) work: &'a mut WorkMeter,
}

impl Images<'_> {
    /// kitty graphics の命令（APC `G`）。
    pub(super) fn command(&mut self, command: graphics::Command<'_>) {
        let mut out = Vec::new();
        self.graphics.command(command, &mut out);
        if !out.is_empty() {
            Sink {
                outbox: self.outbox,
                work: self.work,
            }
            .reply_bytes(&out);
        }
        self.apply_graphics();
    }

    /// 捨てた画像の配置を消し、画像のコマンドが頼んだ仕事（置く、消す）をする。
    fn apply_graphics(&mut self) {
        drop_removed_images(self.graphics, self.screen);
        for effect in self.graphics.take_effects() {
            match effect {
                Effect::Place {
                    mut placement,
                    move_cursor,
                } => {
                    let c = self.screen.cursor();
                    let (cols, rows) = (placement.cols as usize, placement.rows as usize);
                    placement.col = c.x;
                    self.screen.add_placement(placement);
                    if move_cursor {
                        // カーソルを下げる所だけをその場でし、送る行は 1 歩ずつ送る（行送りは
                        // カーソルを動かさないので、先にカーソルを右へ動かしても同じ）。
                        let feed = self.screen.feed_start(rows.saturating_sub(1));
                        let y = self.screen.cursor().y;
                        self.screen.set_cursor(c.x.saturating_add(cols), y);
                        if !feed.is_done() {
                            debug_assert!(self.pending.is_none());
                            *self.pending = Some(Pending::Feed(feed));
                        }
                    }
                }
                Effect::Delete(spec) => self.delete_placements(spec),
            }
            drop_removed_images(self.graphics, self.screen);
        }
    }

    /// `a=d`。
    fn delete_placements(&mut self, spec: DeleteSpec) {
        let rows = self.screen.rows() as i64;
        let c = self.screen.cursor();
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
        let mut ids = self.screen.retain_placements(|row, p| !hit(row, p));
        if let DeleteTarget::Image { id, .. } = spec.target {
            ids.push(id);
        }
        if spec.free {
            self.work.charge(ids.len());
            ids.sort_unstable();
            ids.dedup();
            for id in ids {
                if !self.screen.image_is_placed(id) {
                    self.graphics.remove(id);
                }
            }
        }
    }
}

/// 捨てた画像の配置を、画面から消す。
pub(super) fn drop_removed_images(graphics: &mut Graphics, screen: &mut Screen) {
    let removed = graphics.take_removed();
    if !removed.is_empty() {
        screen.drop_image_placements(&removed);
    }
}

// ---- 呼ぶ側の API（画像の参照・アニメーション・容量・セルの大きさ）----

impl Terminal {
    /// 受け取った画像を ID で引く（kitty graphics の `i=`）。
    pub fn image(&self, id: u32) -> Option<&Image> {
        self.state.graphics.get(id)
    }

    /// 受け取った画像を番号で引く（`I=`）。同じ番号の画像が複数あるときは、いちばん新しいもの。
    pub fn image_by_number(&self, number: u32) -> Option<&Image> {
        self.state.graphics.get_by_number(number)
    }

    /// 持っている画像を古い順に。
    pub fn images(&self) -> impl Iterator<Item = &Image> {
        self.state.graphics.iter()
    }

    /// 持っている画像のバイト列の合計。
    pub fn image_bytes(&self) -> usize {
        self.state.graphics.bytes()
    }

    /// 画像 `id` のいまのコマの表示時間が過ぎたと知らせ、次のコマへ進める。進んだら `true`。
    /// 止まっているとき、画像が無いとき、最後のコマで次を待つときは `false`。
    /// 時計は持たないので、いつ呼ぶかは呼ぶ側が決める（表示時間は [`crate::graphics::Animation::gaps`]）。
    pub fn animation_step(&mut self, id: u32) -> bool {
        self.state.graphics.step_animation(id)
    }

    /// 画像の合計の大きさの上限（バイト）。既定は [`crate::graphics::DEFAULT_QUOTA`]。
    pub fn image_quota(&self) -> usize {
        self.state.graphics.quota()
    }

    /// 画像の合計の大きさの上限を変える。超えている分は、古い画像から捨てる。
    pub fn set_image_quota(&mut self, bytes: usize) {
        self.state.graphics.set_quota(bytes);
        drop_removed_images(&mut self.state.graphics, &mut self.state.screen);
    }

    /// 画面に置いてある画像の配置を、上の行から順に。今の画面（主画面か代替画面）のもので、
    /// スクロールバックの中のものも含む。
    pub fn placements(&self) -> Vec<PlacedImage> {
        let mut out: Vec<PlacedImage> = self
            .state
            .screen
            .placements()
            .into_iter()
            .map(|(row, p)| PlacedImage {
                row,
                placement: p.clone(),
            })
            .collect();
        out.extend(crate::graphics::derive_placeholders(
            &self.state.graphics,
            self.state.screen.rows_with_index(),
        ));
        out
    }

    /// セルの大きさ（画素。幅, 高さ）。
    pub fn cell_size(&self) -> (u32, u32) {
        self.state.graphics.cell_size()
    }

    /// セルの大きさを教える。`c`・`r` が無い画像の配置の大きさを決めるのに使う。0 は無視する。
    /// 既定は [`crate::graphics::DEFAULT_CELL_SIZE`]。
    pub fn set_cell_size(&mut self, width: u32, height: u32) {
        self.state.graphics.set_cell_size(width, height);
    }
}
