//! マウスとホイールの報告。

use coneko_term::mouse::{MouseAction, MouseButton, MouseEvent, WheelAction};
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

#[wasm_bindgen]
impl WasmTerminal {
    /// マウスの報告が有効か。
    pub fn mouse_reporting(&self) -> bool {
        self.term.mouse_reporting()
    }

    /// マウスのイベントを報告する。報告したら `true`（バイト列は `take_output` に出る）。
    ///
    /// `button`: 0 左、1 真ん中、2 右、3 押していない、4 戻る、5 進む、6 ホイール上、
    /// 7 ホイール下、8 ホイール左、9 ホイール右。`action`: 0 押した、1 離した、2 動かした。
    /// `mods`: ビット 0 が Shift、1 が Alt、2 が Ctrl。`col` と `row` は 0 始まり。
    #[allow(clippy::too_many_arguments)] // JS から引数を並べて呼ぶ wasm-bindgen の境目なので、構造体にまとめない
    pub fn report_mouse(
        &mut self,
        button: u8,
        action: u8,
        col: usize,
        row: usize,
        x: u32,
        y: u32,
        mods: u8,
    ) -> bool {
        let action = match action {
            0 => MouseAction::Press,
            1 => MouseAction::Release,
            _ => MouseAction::Move,
        };
        self.term
            .report_mouse(&mouse_event(button, action, col, row, x, y, mods))
    }

    /// マウスが窓から出たことを報告する（kitty の拡張）。報告したら `true`。
    pub fn report_mouse_leave(&mut self) -> bool {
        self.term.report_mouse_leave()
    }

    /// ホイールのボタン `button`（6 上、7 下、8 左、9 右）の操作を、いまの端末がどう扱うか。何も送らない。
    /// 0 は何もしない（ホストも扱わない）、1 は報告、2 は矢印キー、3 は履歴の表示位置（ホストが動かす）。
    /// `shift` は Shift を押しているか。
    pub fn wheel_action(&self, button: u8, shift: bool) -> u8 {
        wheel_action_code(self.term.wheel_action(mouse_button(button), shift))
    }

    /// ホイールの操作を `count` 回分（行か列の数）送る（バイト列は `take_output` に出る）。引数は
    /// `report_mouse` と同じ（`action` は無い）。戻り値は `wheel_action` と同じ番号で、矢印キーにする場面で
    /// `count` が 0 なら 0。
    #[allow(clippy::too_many_arguments)] // JS から引数を並べて呼ぶ wasm-bindgen の境目なので、構造体にまとめない
    pub fn report_wheel(
        &mut self,
        button: u8,
        count: usize,
        col: usize,
        row: usize,
        x: u32,
        y: u32,
        mods: u8,
    ) -> u8 {
        let e = mouse_event(button, MouseAction::Press, col, row, x, y, mods);
        wheel_action_code(self.term.report_wheel(&e, count))
    }
}

/// `report_mouse` などのボタンの番号を `MouseButton` にする。
fn mouse_button(button: u8) -> MouseButton {
    match button {
        0 => MouseButton::Left,
        1 => MouseButton::Middle,
        2 => MouseButton::Right,
        4 => MouseButton::Back,
        5 => MouseButton::Forward,
        6 => MouseButton::WheelUp,
        7 => MouseButton::WheelDown,
        8 => MouseButton::WheelLeft,
        9 => MouseButton::WheelRight,
        _ => MouseButton::NoButton,
    }
}

/// `report_mouse`・`report_wheel` の引数から `MouseEvent` を作る。`mods` はビット 0 が Shift、1 が Alt、2 が Ctrl。
#[allow(clippy::too_many_arguments)] // `report_mouse`・`report_wheel` の引数をそのまま受ける
fn mouse_event(
    button: u8,
    action: MouseAction,
    col: usize,
    row: usize,
    x: u32,
    y: u32,
    mods: u8,
) -> MouseEvent {
    let mut e = MouseEvent::new(mouse_button(button), action, col, row);
    e.x = x;
    e.y = y;
    e.shift = mods & 1 != 0;
    e.alt = mods & 2 != 0;
    e.ctrl = mods & 4 != 0;
    e
}

/// `WheelAction` を、`wheel_action`・`report_wheel` が返す番号にする。
fn wheel_action_code(action: WheelAction) -> u8 {
    match action {
        WheelAction::Report => 1,
        WheelAction::CursorKeys => 2,
        WheelAction::Scrollback => 3,
        _ => 0,
    }
}
