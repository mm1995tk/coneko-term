//! ホイールの操作を、端末の状態に応じて報告するか、矢印キーにするかを決めて PTY への出口に入れる。
//!
//! 決め方（[`Terminal::wheel_action`]）:
//!
//! 1. マウスの報告が有効（DECSET 9・1000・1002・1003）なら、上下左右どれも報告する（Shift つきも）。
//! 2. 報告が無効な代替画面では、Shift の無い上下だけを、上下の矢印キーにする。DECCKM（`CSI ? 1 h`）に従い、
//!    従来の形式（`CSI A`・`SS3 A`）で書く。kitty keyboard protocol のフラグは見ない（ホイールの出力は、フラグを
//!    積んでも変わらない）。
//! 3. 報告が無効な主画面の上下は、ホストが履歴の表示位置を動かす。
//! 4. ほかは何もしない。
//!
//! ピクセルから行・列への換算と端数、一続きの動きの軸の固定、履歴の表示位置はホストが受け持つ。ここは、ホストが
//! 数えた行（列）の数を受け取る。

use crate::mouse::{MouseButton, MouseEvent, WheelAction};
use crate::terminal::Terminal;
use coneko_term_codec::command::input::keyboard::key::{Key, KeyEvent};
use coneko_term_codec::command::input::keyboard::report::{write_legacy, LegacyOptions};

impl Terminal {
    /// ホイールのボタン `button`（[`MouseButton::WheelUp`] など）の操作を、いまの端末がどう扱うか。何も送らない。
    /// `shift` は Shift を押しているか。
    ///
    /// ホストが行の数を数える前に、数えるかどうか（端数を持ち越すか）を決めるのに使う。
    pub fn wheel_action(&self, button: MouseButton, shift: bool) -> WheelAction {
        if !button.is_wheel() {
            return WheelAction::None;
        }
        if self.mouse_reporting() {
            return WheelAction::Report;
        }
        let vertical = matches!(button, MouseButton::WheelUp | MouseButton::WheelDown);
        if !vertical {
            WheelAction::None
        } else if !self.screen().is_alt_screen() {
            WheelAction::Scrollback
        } else if shift {
            WheelAction::None
        } else {
            WheelAction::CursorKeys
        }
    }

    /// ホイールの操作を `count` 回分（行か列の数）送る。`event.button` はホイールのボタン、`event.action` は
    /// 見ない。扱い方は [`Terminal::wheel_action`] と同じで、送るものは [`Terminal::take_output`] の出口に入れる。
    ///
    /// - [`WheelAction::Report`]: `count` 回、[`Terminal::report_mouse`] と同じ報告を入れる。`count` が 0 でも
    ///   `Report` を返す。
    /// - [`WheelAction::CursorKeys`]: 上か下の矢印キーを `count` 個続けて入れる。`count` が 0 なら何もせず
    ///   [`WheelAction::None`] を返す（ホストに既定の動きを任せる）。
    /// - [`WheelAction::Scrollback`]・[`WheelAction::None`]: 何も送らず、そのまま返す。
    pub fn report_wheel(&mut self, event: &MouseEvent, count: usize) -> WheelAction {
        let action = self.wheel_action(event.button, event.shift);
        match action {
            WheelAction::Report => {
                let mut e = *event;
                e.action = crate::mouse::MouseAction::Press;
                for _ in 0..count {
                    self.report_mouse(&e);
                }
                action
            }
            WheelAction::CursorKeys => {
                if count == 0 {
                    return WheelAction::None;
                }
                let key = if event.button == MouseButton::WheelUp {
                    Key::Up
                } else {
                    Key::Down
                };
                let options = LegacyOptions {
                    application_cursor_keys: self.state.modes.application_cursor_keys,
                };
                self.state.outbox.send_with(|out| {
                    let start = out.len();
                    write_legacy(out, &KeyEvent::press(key), options);
                    let end = out.len();
                    for _ in 1..count {
                        out.extend_from_within(start..end);
                    }
                });
                action
            }
            WheelAction::Scrollback | WheelAction::None => action,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::mouse::{MouseAction, MouseButton, MouseEvent, WheelAction};
    use crate::Terminal;

    fn wheel(button: MouseButton) -> MouseEvent {
        MouseEvent::new(button, MouseAction::Press, 0, 0)
    }

    fn out(t: &mut Terminal) -> String {
        String::from_utf8(t.take_output()).unwrap()
    }

    #[test]
    fn non_wheel_buttons_are_not_handled() {
        let mut t = Terminal::new(3, 10);
        t.write(b"\x1b[?1000h");
        let e = wheel(MouseButton::Left);
        assert_eq!(t.report_wheel(&e, 1), WheelAction::None);
        assert_eq!(out(&mut t), "");
    }

    #[test]
    fn copies_one_encoded_arrow_count_times() {
        let mut t = Terminal::new(3, 10);
        t.write(b"\x1b[?1049h\x1b[?1h");
        assert_eq!(
            t.report_wheel(&wheel(MouseButton::WheelDown), 3),
            WheelAction::CursorKeys
        );
        assert_eq!(out(&mut t), "\x1bOB\x1bOB\x1bOB");
    }
}
