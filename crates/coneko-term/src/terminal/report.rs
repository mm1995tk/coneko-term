//! 問い合わせ（DA・DSR・DECRQM）と色の積み上げ（`CSI #` の 3 つ、OSC 30001・30101）の実行。
//!
//! 命令の読み分けと返答のバイト列はコーデック（`coneko_term_codec::report`・`colour_stack`）が受け持つ。
//! ここは返答に入れる値（名乗る属性、カーソルの位置、モードの状態、色の積み具合）を決め、返事の予算
//! （[`State::reply_bytes`]）に通す。

use super::State;
use crate::work;
use coneko_term_codec::colour_stack::{self, Function, Syntax};
use coneko_term_codec::mode::Mode;
use coneko_term_codec::report::{self, DeviceStatus, PositionForm, Query, Reply};

/// Primary DA で名乗る属性。VT100 に Advanced Video Option を付けたもの（1 と 2）。
const PRIMARY_DEVICE_ATTRIBUTES: &[u32] = &[1, 2];

/// Secondary DA で名乗る値。端末の種類 0（VT100）、版 276（xterm の版に合わせる）、ROM 0。
const SECONDARY_DEVICE_ATTRIBUTES: Reply<'static> = Reply::SecondaryDeviceAttributes {
    terminal_type: 0,
    version: 276,
    rom: 0,
};

impl State {
    /// DA・DSR・DECRQM。
    pub(super) fn report(&mut self, command: report::Command<'_>) {
        // `csi_dispatch` で数えていたのと同じ量
        self.charge(work::DISPATCH);
        let reply = match command.query {
            Query::PrimaryDeviceAttributes => {
                Reply::PrimaryDeviceAttributes(PRIMARY_DEVICE_ATTRIBUTES)
            }
            Query::SecondaryDeviceAttributes => SECONDARY_DEVICE_ATTRIBUTES,
            Query::DeviceStatus => Reply::DeviceStatus(DeviceStatus::Ready),
            Query::CursorPosition(form) => self.cursor_position(form),
            Query::Mode(query) => Reply::Mode {
                query,
                status: self.mode_status(Mode::from_number(query.kind, query.number)),
            },
        };
        let mut out = Vec::new();
        reply.write(&mut out);
        self.reply_bytes(&out);
    }

    /// CPR・DECXCPR に入れる位置。原点モードでは、スクロール範囲の上端から数える。
    fn cursor_position(&self, form: PositionForm) -> Reply<'static> {
        let c = self.screen.cursor();
        let top = if self.modes.origin {
            self.screen.scroll_region().0
        } else {
            0
        };
        Reply::CursorPosition {
            form,
            row: c.y.saturating_sub(top) + 1,
            column: c.x + 1,
        }
    }

    /// XTPUSHCOLORS・XTPOPCOLORS・XTREPORTCOLORS と OSC 30001・30101。
    pub(super) fn colour_stack(&mut self, command: colour_stack::Command<'_>) {
        if let Syntax::Osc { .. } = command.syntax {
            // `osc_dispatch` で数えていたのと同じく、中身全部の長さで数える（中身は番号だけ）
            let number = command.function.osc_number().unwrap_or(0);
            self.charge(work::DISPATCH + work::cells(decimal_len(number)));
            // 呼ぶ側が番号を登録していれば、色を積まず・戻さずにイベントにする（ほかの OSC と同じ順）
            if self.forward_osc(number, &[]) {
                return;
            }
        } else {
            // `csi_dispatch` で数えていたのと同じ量
            self.charge(work::DISPATCH);
        }
        match command.function {
            Function::Push { index } => self.colours.push(index as usize),
            Function::Pop { index } => self.colours.pop(index as usize),
            Function::Report => {
                let (index, count) = self.colours.stack_report();
                let mut out = Vec::new();
                colour_stack::Reply { index, count }.write(&mut out);
                self.reply_bytes(&out);
            }
        }
    }
}

/// 10 進で書いたときの桁数。
fn decimal_len(mut n: u32) -> usize {
    let mut len = 1;
    while n >= 10 {
        n /= 10;
        len += 1;
    }
    len
}
