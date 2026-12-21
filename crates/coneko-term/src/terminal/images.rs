//! kitty graphics（APC `G`）の命令の実行。画像の持ち方と命令の読み方は [`crate::graphics`] にある。ここは、
//! 画像の側が頼んだ仕事（配置を画面に置く・消す・行を送る）を画面に当てる。

use super::outbox::Outbox;
use super::pending::Pending;
use super::state::Sink;
use super::work_meter::WorkMeter;
use crate::graphics::{DeleteSpec, DeleteTarget, Effect, Graphics, Placement};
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
