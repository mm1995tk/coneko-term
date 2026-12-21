//! 問い合わせ（DA・DSR・DECRQM）と色の積み上げ（`CSI #` の 3 つ、OSC 30001・30101）の実行。
//!
//! 命令の読み分けと返答のバイト列はコーデック（`coneko_term_codec::command::report`・`coneko_term_codec::command::colour::stack`）が受け持つ。
//! ここは返答に入れる値（名乗る属性、カーソルの位置、モードの状態、色の積み具合）を決め、返答の残り枠
//! （[`Sink::reply_with`]）に通す。色の積み上げの OSC の形を呼ぶ側へ転送するかは、振り分け
//! （[`super::dispatch`]）が決める。

use super::color::color_control::ColorState;
use super::modes::mode_status;
use super::state::Sink;
use super::Modes;
use crate::screen::Screen;
use coneko_term_codec::command::colour::stack::{self as colour_stack, Function};
use coneko_term_codec::command::mode::Mode;
use coneko_term_codec::command::report::{self, DeviceStatus, PositionForm, Query, Reply};

#[cfg(test)]
mod tests;

/// Primary DA で名乗る属性。VT100 に Advanced Video Option を付けたもの（1 と 2）。
const PRIMARY_DEVICE_ATTRIBUTES: &[u32] = &[1, 2];

/// Secondary DA で名乗る値。端末の種類 0（VT100）、版 276（xterm の版に合わせる）、ROM 0。
const SECONDARY_DEVICE_ATTRIBUTES: Reply<'static> = Reply::SecondaryDeviceAttributes {
    terminal_type: 0,
    version: 276,
    rom: 0,
};

/// DA・DSR・DECRQM。画面とモードは読むだけ。
pub(super) fn report(
    screen: &Screen,
    modes: &Modes,
    mut sink: Sink<'_>,
    command: report::Command<'_>,
) {
    let reply = match command.query {
        Query::PrimaryDeviceAttributes => Reply::PrimaryDeviceAttributes(PRIMARY_DEVICE_ATTRIBUTES),
        Query::SecondaryDeviceAttributes => SECONDARY_DEVICE_ATTRIBUTES,
        Query::DeviceStatus => Reply::DeviceStatus(DeviceStatus::Ready),
        Query::CursorPosition(form) => cursor_position(screen, modes, form),
        Query::Mode(query) => Reply::Mode {
            query,
            status: mode_status(screen, modes, Mode::from_number(query.kind, query.number)),
        },
    };
    sink.reply_with(|out| reply.write(out));
}

/// CPR・DECXCPR に入れる位置。原点モードでは、スクロール範囲の上端から数える。
fn cursor_position(screen: &Screen, modes: &Modes, form: PositionForm) -> Reply<'static> {
    let c = screen.cursor();
    let top = if modes.origin {
        screen.scroll_region().0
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
pub(super) fn colour_stack(
    colours: &mut ColorState,
    mut sink: Sink<'_>,
    command: colour_stack::Command<'_>,
) {
    match command.function {
        Function::Push { index } => colours.push(index as usize),
        Function::Pop { index } => colours.pop(index as usize),
        Function::Report => {
            let (index, count) = colours.stack_report();
            sink.reply_with(|out| colour_stack::Reply { index, count }.write(out));
        }
    }
}
