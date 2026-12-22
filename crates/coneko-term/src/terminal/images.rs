//! kitty graphics（APC `G`）と端末のつなぎ。画像の持ち方・命令の読み方と実行・画面への当て方は
//! [`crate::protocols::graphics`] にある。ここは、実行の出力（返事・残った行送り）を出口と持ち越しに書く所と、呼ぶ側が
//! 画像と配置を引く・アニメーションを進める・容量の上限とセルの大きさを変える公開 API（`impl Terminal`）を置く。

use super::pending::Pending;
use super::state::{sink, State};
use super::Terminal;
use crate::protocols::graphics::protocol;
use crate::protocols::graphics::{Image, Output, PlacedImage};

impl State {
    /// kitty graphics の命令（APC `G`）。画像の側に実行させ、仕事量を計器に足し、返事を出口に入れ、
    /// 残った行送りを持ち越す。
    pub(super) fn graphics_command(&mut self, command: protocol::Command<'_>) {
        let Output { reply, feed, work } = self.graphics.execute(command, &mut self.screen);
        self.work.add(work);
        if !reply.is_empty() {
            sink!(self).reply_bytes(&reply);
        }
        if let Some(feed) = feed {
            debug_assert!(self.pending.is_none());
            self.pending = Some(Pending::Feed(feed));
        }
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
    /// 時計は持たないので、いつ呼ぶかは呼ぶ側が決める（表示時間は [`crate::protocols::graphics::Animation::gaps`]）。
    pub fn animation_step(&mut self, id: u32) -> bool {
        self.state.graphics.step_animation(id)
    }

    /// 画像の合計の大きさの上限（バイト）。既定は [`crate::protocols::graphics::DEFAULT_QUOTA`]。
    pub fn image_quota(&self) -> usize {
        self.state.graphics.quota()
    }

    /// 画像の合計の大きさの上限を変える。超えている分は、古い画像から捨てる。
    pub fn set_image_quota(&mut self, bytes: usize) {
        // 書き込みの外なので、画像の側の仕事量は、画面の分と同じく次の書き込みで数える
        let work = self.state.graphics.set_quota(bytes);
        self.state.work.carry(work);
        self.state.graphics.drop_removed(&mut self.state.screen);
    }

    /// 画面に置いてある画像の配置を、上の行から順に。今の画面（主画面か代替画面）のもので、
    /// スクロールバックの中のものも含む。
    pub fn placements(&self) -> Vec<PlacedImage> {
        self.state.graphics.placements(&self.state.screen)
    }

    /// セルの大きさ（画素。幅, 高さ）。
    pub fn cell_size(&self) -> (u32, u32) {
        self.state.graphics.cell_size()
    }

    /// セルの大きさを教える。`c`・`r` が無い画像の配置の大きさを決めるのに使う。0 は無視する。
    /// 既定は [`crate::protocols::graphics::DEFAULT_CELL_SIZE`]。
    pub fn set_cell_size(&mut self, width: u32, height: u32) {
        self.state.graphics.set_cell_size(width, height);
    }
}
