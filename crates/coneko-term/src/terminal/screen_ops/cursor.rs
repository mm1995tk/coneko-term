//! カーソルの命令（保存と復元・移動と位置指定・形・BS・HT・CR）の実行。
//!
//! 移動先（スクロール範囲・原点モード・折り返し・画面の端）の計算は [`cursor_move`] にある。ここは、
//! 画面・文字集合（保存と復元）・モード（読むだけ）を受け取って、決まった移動先を画面に当てる。

use super::cursor_move;
use crate::screen::{CursorShape, Screen};
use crate::terminal::text::charsets::Charsets;
use crate::terminal::Modes;
use coneko_term_codec::command::screen::cursor::{self, Motion};

/// カーソルの命令。
pub(in crate::terminal) fn cursor(
    screen: &mut Screen,
    charsets: &mut Charsets,
    modes: &Modes,
    command: cursor::Command<'_>,
) {
    match command {
        cursor::Command::Save | cursor::Command::SaveSco => save_cursor(screen, charsets),
        cursor::Command::Restore | cursor::Command::RestoreSco => {
            restore_cursor(screen, charsets, modes)
        }
        cursor::Command::Move(m) => move_cursor(screen, modes, m.motion),
        cursor::Command::Style(style) => set_cursor_style(screen, style.appearance),
        cursor::Command::Backspace => backspace(screen, modes),
        cursor::Command::Tab => screen.tab(),
        cursor::Command::CarriageReturn => screen.carriage_return(),
    }
}

/// 移動先の計算に貸す、画面の大きさ・スクロール範囲・原点モード。
pub(in crate::terminal) fn limits(screen: &Screen, modes: &Modes) -> cursor_move::Limits {
    cursor_move::Limits::of(screen, modes.origin)
}

/// カーソルを左上へ。原点モードではスクロール範囲の左上。
pub(in crate::terminal) fn home_cursor(screen: &mut Screen, modes: &Modes) {
    let y = limits(screen, modes).row_from_param(1);
    screen.set_cursor(0, y);
}

/// DECSC（と 1048・1049）。カーソルと文字集合を保存する。
pub(in crate::terminal) fn save_cursor(screen: &mut Screen, charsets: &mut Charsets) {
    screen.save_cursor();
    charsets.save();
}

/// DECRC（と 1048・1049）。カーソルと文字集合を戻す。原点モードでは、行をスクロール範囲に収める。
pub(in crate::terminal) fn restore_cursor(
    screen: &mut Screen,
    charsets: &mut Charsets,
    modes: &Modes,
) {
    screen.restore_cursor();
    charsets.restore();
    if modes.origin {
        let c = screen.cursor();
        let y = cursor_move::restrict_to_region(c.y, limits(screen, modes));
        screen.set_cursor(c.x, y);
    }
}

fn move_cursor(screen: &mut Screen, modes: &Modes, motion: Motion) {
    let c = screen.cursor();
    let from = cursor_move::Pos { x: c.x, y: c.y };
    if let Some(dest) = cursor_move::destination(motion, from, limits(screen, modes)) {
        cursor_move::apply(screen, dest);
        return;
    }
    // タブ位置は画面が持っているので、タブへの移動は画面に任せる
    let count = |n: u32| n as usize;
    match motion {
        Motion::ForwardTab(n) => {
            for _ in 0..count(n).min(screen.cols()) {
                screen.tab();
            }
        }
        Motion::BackwardTab(n) => {
            for _ in 0..count(n).min(screen.cols()) {
                screen.back_tab();
            }
        }
        _ => {}
    }
}

fn set_cursor_style(screen: &mut Screen, appearance: Option<cursor::Appearance>) {
    let Some(appearance) = appearance else {
        return;
    };
    screen.cursor_shape = match appearance.shape {
        cursor::Shape::Block => CursorShape::Block,
        cursor::Shape::Underline => CursorShape::Underline,
        cursor::Shape::Bar => CursorShape::Bar,
    };
    screen.cursor_blinking = appearance.blinking;
}

/// BS。移動先は [`cursor_move::backspace_destination`] が決める。
fn backspace(screen: &mut Screen, modes: &Modes) {
    let c = screen.cursor();
    let s = &*screen;
    let to = cursor_move::backspace_destination(
        cursor_move::Pos { x: c.x, y: c.y },
        s.cols(),
        s.scroll_region().0,
        modes.reverse_wraparound,
        || s.row(c.y - 1).is_wrapped(),
    );
    screen.set_cursor(to.x, to.y);
}
