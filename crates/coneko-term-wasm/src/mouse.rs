//! マウスとホイールの報告。

use coneko_term::mouse::{MouseAction, MouseButton, MouseEvent, WheelAction};
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

/// マウスのボタン（`report_mouse`・`wheel_action`・`report_wheel` の `button`）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmMouseButton {
    /// 左。
    Left = 0,
    /// 真ん中。
    Middle = 1,
    /// 右。
    Right = 2,
    /// 押していない（ボタンを押さずに動かした）。
    NoButton = 3,
    /// 戻る。
    Back = 4,
    /// 進む。
    Forward = 5,
    /// ホイールの上。
    WheelUp = 6,
    /// ホイールの下。
    WheelDown = 7,
    /// ホイールの左。
    WheelLeft = 8,
    /// ホイールの右。
    WheelRight = 9,
}

/// マウスの操作（`report_mouse` の `action`）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmMouseAction {
    /// 押した。
    Press = 0,
    /// 離した。
    Release = 1,
    /// 動かした。
    Move = 2,
}

/// ホイールの操作を、いまの端末がどう扱うか（`wheel_action`・`report_wheel` の戻り値）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmWheelAction {
    /// 何もしない（ホストも扱わない）。
    None = 0,
    /// マウスの報告として送る。
    Report = 1,
    /// 矢印キーとして送る。
    CursorKeys = 2,
    /// 履歴の表示位置を、ホストが動かす。
    Scrollback = 3,
}

#[wasm_bindgen]
impl WasmTerminal {
    /// マウスの報告が有効か。
    pub fn mouse_reporting(&self) -> bool {
        self.term.mouse_reporting()
    }

    /// マウスのイベントを報告する。報告したら `true`（バイト列は `take_output` に出る）。
    ///
    /// `mods`: ビット 0 が Shift、1 が Alt、2 が Ctrl。`col` と `row` は 0 始まり。
    #[allow(clippy::too_many_arguments)] // JS から引数を並べて呼ぶ wasm-bindgen の境目なので、構造体にまとめない
    pub fn report_mouse(
        &mut self,
        button: WasmMouseButton,
        action: WasmMouseAction,
        col: usize,
        row: usize,
        x: u32,
        y: u32,
        mods: u8,
    ) -> bool {
        let action = match action {
            WasmMouseAction::Press => MouseAction::Press,
            WasmMouseAction::Release => MouseAction::Release,
            WasmMouseAction::Move => MouseAction::Move,
        };
        self.term
            .report_mouse(&mouse_event(button, action, col, row, x, y, mods))
    }

    /// マウスが窓から出たことを報告する（kitty の拡張）。報告したら `true`。
    pub fn report_mouse_leave(&mut self) -> bool {
        self.term.report_mouse_leave()
    }

    /// ホイールのボタン `button` の操作を、いまの端末がどう扱うか。何も送らない。
    /// `shift` は Shift を押しているか。
    pub fn wheel_action(&self, button: WasmMouseButton, shift: bool) -> WasmWheelAction {
        wheel_action_code(self.term.wheel_action(mouse_button(button), shift))
    }

    /// ホイールの操作を `count` 回分（行か列の数）送る（バイト列は `take_output` に出る）。引数は
    /// `report_mouse` と同じ（`action` は無い）。戻り値は `wheel_action` と同じで、矢印キーにする場面で
    /// `count` が 0 なら `None`。
    #[allow(clippy::too_many_arguments)] // JS から引数を並べて呼ぶ wasm-bindgen の境目なので、構造体にまとめない
    pub fn report_wheel(
        &mut self,
        button: WasmMouseButton,
        count: usize,
        col: usize,
        row: usize,
        x: u32,
        y: u32,
        mods: u8,
    ) -> WasmWheelAction {
        let e = mouse_event(button, MouseAction::Press, col, row, x, y, mods);
        wheel_action_code(self.term.report_wheel(&e, count))
    }
}

/// ボタンを本体の [`MouseButton`] にする。
fn mouse_button(button: WasmMouseButton) -> MouseButton {
    match button {
        WasmMouseButton::Left => MouseButton::Left,
        WasmMouseButton::Middle => MouseButton::Middle,
        WasmMouseButton::Right => MouseButton::Right,
        WasmMouseButton::NoButton => MouseButton::NoButton,
        WasmMouseButton::Back => MouseButton::Back,
        WasmMouseButton::Forward => MouseButton::Forward,
        WasmMouseButton::WheelUp => MouseButton::WheelUp,
        WasmMouseButton::WheelDown => MouseButton::WheelDown,
        WasmMouseButton::WheelLeft => MouseButton::WheelLeft,
        WasmMouseButton::WheelRight => MouseButton::WheelRight,
    }
}

/// `report_mouse`・`report_wheel` の引数から `MouseEvent` を作る。`mods` はビット 0 が Shift、1 が Alt、2 が Ctrl。
#[allow(clippy::too_many_arguments)] // `report_mouse`・`report_wheel` の引数をそのまま受ける
fn mouse_event(
    button: WasmMouseButton,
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

/// 本体の [`WheelAction`] を、`wheel_action`・`report_wheel` が返す値にする。
fn wheel_action_code(action: WheelAction) -> WasmWheelAction {
    match action {
        WheelAction::Report => WasmWheelAction::Report,
        WheelAction::CursorKeys => WasmWheelAction::CursorKeys,
        WheelAction::Scrollback => WasmWheelAction::Scrollback,
        _ => WasmWheelAction::None,
    }
}
