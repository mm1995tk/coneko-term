//! ホイールの操作を、公開 API（[`Terminal::write`]・[`Terminal::report_wheel`]・[`Terminal::take_output`]）で検査する
//! 結合テスト。
//!
//! 端末のモード（マウスの報告、代替画面、DECCKM、kitty keyboard protocol のフラグ）に応じて、同じホイールの操作が
//! 報告になるか、矢印キーになるか、ホストに任されるかを確かめる。ブラウザーの `Terminal.handleWheel`
//! （`test/mouse.test.ts`）も、同じ場面で同じバイト列を送ることを確かめている。

use coneko_term::mouse::{MouseAction, MouseButton, MouseEvent, WheelAction};
use coneko_term::Terminal;

/// `setup` を書いた端末に、`button` のホイールを `count` 回分送り、扱い方と送ったバイト列を返す。
fn wheel(setup: &str, button: MouseButton, shift: bool, count: usize) -> (WheelAction, String) {
    let mut t = Terminal::new(5, 20);
    t.write(setup.as_bytes());
    t.take_output();
    let mut e = MouseEvent::new(button, MouseAction::Press, 3, 2);
    e.shift = shift;
    let before = t.wheel_action(button, shift);
    let action = t.report_wheel(&e, count);
    // 送らずに決めた扱いと、送ったときの扱いは同じ（矢印キーで 0 行のときだけ、ホストに任せる）
    if !(before == WheelAction::CursorKeys && count == 0) {
        assert_eq!(before, action);
    }
    (action, String::from_utf8(t.take_output()).unwrap())
}

use MouseButton::{WheelDown, WheelLeft, WheelRight, WheelUp};

#[test]
fn mouse_reporting_wins_in_every_direction() {
    for setup in [
        "\x1b[?1000h\x1b[?1006h",
        "\x1b[?1049h\x1b[?1000h\x1b[?1006h",
    ] {
        for (button, code) in [
            (WheelUp, 64),
            (WheelDown, 65),
            (WheelLeft, 66),
            (WheelRight, 67),
        ] {
            let (action, out) = wheel(setup, button, false, 2);
            assert_eq!(action, WheelAction::Report);
            assert_eq!(out, format!("\x1b[<{code};4;3M").repeat(2));
        }
    }
    // Shift つきも報告する（修飾キーのビット 4 が付く）
    let (action, out) = wheel("\x1b[?1000h\x1b[?1006h", WheelUp, true, 1);
    assert_eq!(
        (action, out.as_str()),
        (WheelAction::Report, "\x1b[<68;4;3M")
    );
    // 1 行に満たない（0 回）ときも、端末が受け取ったものとして扱う
    let (action, out) = wheel("\x1b[?1000h\x1b[?1006h", WheelDown, false, 0);
    assert_eq!((action, out.as_str()), (WheelAction::Report, ""));
    // X10（DECSET 9）はホイールを書かないが、報告は有効なので矢印キーにはしない
    let (action, out) = wheel("\x1b[?1049h\x1b[?9h", WheelUp, false, 1);
    assert_eq!((action, out.as_str()), (WheelAction::Report, ""));
}

#[test]
fn alternate_screen_sends_arrows_by_decckm() {
    let (action, out) = wheel("\x1b[?1049h", WheelUp, false, 2);
    assert_eq!(
        (action, out.as_str()),
        (WheelAction::CursorKeys, "\x1b[A\x1b[A")
    );
    let (action, out) = wheel("\x1b[?1049h", WheelDown, false, 1);
    assert_eq!((action, out.as_str()), (WheelAction::CursorKeys, "\x1b[B"));
    let (action, out) = wheel("\x1b[?1049h\x1b[?1h", WheelUp, false, 3);
    assert_eq!(
        (action, out.as_str()),
        (WheelAction::CursorKeys, "\x1bOA\x1bOA\x1bOA")
    );
}

#[test]
fn kitty_keyboard_flags_do_not_change_the_arrows() {
    // フラグ 31（すべて）でも、ホイールは従来の形式の矢印のまま
    let (action, out) = wheel("\x1b[?1049h\x1b[>31u", WheelUp, false, 2);
    assert_eq!(
        (action, out.as_str()),
        (WheelAction::CursorKeys, "\x1b[A\x1b[A")
    );
    let (action, out) = wheel("\x1b[?1049h\x1b[?1h\x1b[>31u", WheelDown, false, 1);
    assert_eq!((action, out.as_str()), (WheelAction::CursorKeys, "\x1bOB"));
}

#[test]
fn alternate_screen_leaves_shift_sideways_and_zero_lines_to_the_host() {
    for (button, shift, count) in [
        (WheelUp, true, 2),
        (WheelLeft, false, 2),
        (WheelRight, false, 2),
        (WheelDown, false, 0),
    ] {
        let (action, out) = wheel("\x1b[?1049h", button, shift, count);
        assert_eq!(
            (action, out.as_str()),
            (WheelAction::None, ""),
            "{button:?}"
        );
    }
}

#[test]
fn primary_screen_leaves_vertical_to_the_scrollback() {
    for (button, shift) in [(WheelUp, false), (WheelDown, false), (WheelUp, true)] {
        let (action, out) = wheel("", button, shift, 2);
        assert_eq!((action, out.as_str()), (WheelAction::Scrollback, ""));
    }
    for button in [WheelLeft, WheelRight] {
        let (action, out) = wheel("", button, false, 2);
        assert_eq!((action, out.as_str()), (WheelAction::None, ""));
    }
}

#[test]
fn non_wheel_buttons_are_not_handled() {
    // マウスの報告が有効でも、ホイールでないボタンはホイールとして扱わない
    let (action, out) = wheel("\x1b[?1000h", MouseButton::Left, false, 1);
    assert_eq!((action, out.as_str()), (WheelAction::None, ""));
}
