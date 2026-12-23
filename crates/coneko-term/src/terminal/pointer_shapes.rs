//! kitty の mouse pointer shapes（OSC 22）の、画面 1 つの形の積み重ね（[`PointerShapeStack`]）。主画面と代替画面で
//! 別々に持つのは、組み合わせた端末の状態（`crate::terminal::State`）。命令の読み取りと実行、問い合わせへの答えは
//! プロトコル（`crate::protocols::external::window::pointer_shape`）。

use terminal_control_functions::kitty::pointer_shape::{Shape, MIN_STACK_DEPTH};

/// 積み重ねの最大の長さ。仕様の下限（[`MIN_STACK_DEPTH`]）より深くする。あふれたら一番下を捨てる。
const MAX_STACK: usize = 32;
const _: () = assert!(MAX_STACK >= MIN_STACK_DEPTH);

/// 画面 1 つの形の積み重ね。空なら、使う形は呼ぶ側の自由。
#[derive(Debug, Default)]
pub(crate) struct PointerShapeStack {
    stack: Vec<Shape>,
}

impl PointerShapeStack {
    /// 今の形（一番上）。空なら `None`。
    pub(crate) fn top(&self) -> Option<Shape> {
        self.stack.last().copied()
    }

    /// 今の形の名前。空なら `None`。
    pub(crate) fn current(&self) -> Option<&'static str> {
        self.stack.last().map(|s| s.name())
    }

    /// 空にする。
    pub(crate) fn clear(&mut self) {
        self.stack.clear();
    }

    /// 一番上を `shape` に置き換える。空なら積む。
    pub(crate) fn replace_top(&mut self, shape: Shape) {
        match self.stack.last_mut() {
            Some(top) => *top = shape,
            None => self.stack.push(shape),
        }
    }

    /// 積む。あふれたら一番下を捨てる。
    pub(crate) fn push(&mut self, shape: Shape) {
        if self.stack.len() >= MAX_STACK {
            self.stack.remove(0);
        }
        self.stack.push(shape);
    }

    /// 一番上を降ろす。空なら何もしない。
    pub(crate) fn pop(&mut self) {
        self.stack.pop();
    }
}
