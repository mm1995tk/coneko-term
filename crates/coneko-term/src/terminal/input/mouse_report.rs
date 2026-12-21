//! マウスの報告（DECSET 9・1000・1002・1003 と、書き方の 1005・1006・1015・1016）を PTY への出口に入れる。
//!
//! 報告するかどうかと書き方は [`Modes`](crate::terminal::Modes) の `mouse_protocol`・`mouse_encoding` が決め、バイト列は
//! [`crate::mouse::encode`] が作る。ここは、同じ位置の動きを続けて報告しないための記録（[`MouseMoveKey`]）を
//! 持つ。

use crate::mouse::{self, MouseAction, MouseButton, MouseEvent};
use crate::terminal::modes::{MouseEncoding, MouseProtocol};
use crate::terminal::Terminal;

/// 動きの報告の重なりを見分ける印（位置、ボタン、修飾キー）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::terminal) struct MouseMoveKey {
    pos: (u64, u64),
    button: MouseButton,
    mods: (bool, bool, bool),
}

impl Terminal {
    /// マウスの報告が有効か（`CSI ? 9 h`、`1000`、`1002`、`1003` のどれか）。
    pub fn mouse_reporting(&self) -> bool {
        self.state.modes.mouse_protocol != MouseProtocol::None
    }

    /// マウスのイベントを報告する。今のモードが報告しないイベント（と、書き方で表せない位置）は
    /// 何もせず `false`。報告するときは、バイト列を [`Terminal::take_output`] の出口に入れて `true`。
    /// 位置が前と同じ動きは、続けて報告しない（`false`）。
    pub fn report_mouse(&mut self, event: &MouseEvent) -> bool {
        let m = &self.state.modes;
        let Some(bytes) = mouse::encode(m.mouse_protocol, m.mouse_encoding, event) else {
            return false;
        };
        if event.action == MouseAction::Move {
            let pixels = m.mouse_encoding == MouseEncoding::SgrPixels;
            let key = MouseMoveKey {
                pos: if pixels {
                    (event.x as u64, event.y as u64)
                } else {
                    (event.col as u64, event.row as u64)
                },
                button: event.button,
                mods: (event.shift, event.alt, event.ctrl),
            };
            if self.last_mouse_move == Some(key) {
                return false;
            }
            self.last_mouse_move = Some(key);
        } else {
            self.last_mouse_move = None;
        }
        self.state.outbox.send(&bytes);
        true
    }

    /// マウスが窓から出たことを報告する（kitty の拡張）。ピクセル単位の SGR（`CSI ? 1016 h`）で、
    /// すべての動きを報告する（`CSI ? 1003 h`）ときだけ、ボタン 3（押していない）の動きに 128 を足した
    /// 報告（`CSI < 163 ; 0 ; 0 M`）を出口に入れて `true`。位置は仕様で無視されるので 0 にする。
    pub fn report_mouse_leave(&mut self) -> bool {
        let m = &self.state.modes;
        if m.mouse_protocol != MouseProtocol::Any || m.mouse_encoding != MouseEncoding::SgrPixels {
            return false;
        }
        self.last_mouse_move = None;
        self.state
            .outbox
            .send_with(coneko_term_codec::command::input::mouse::write_leave);
        true
    }
}
