//! xterm のマウスの報告の値（`xterm::MouseButton`・`xterm::Report`）を、固定の数とバイト列と比べる。

use super::screen::check;
use crate::ecma48::{self, CsiKey};
use crate::kitty::MOUSE_LEAVE;
use crate::xterm::{
    MouseButton, Report, MOUSE_CONTROL, MOUSE_META, MOUSE_MOTION, MOUSE_OFFSET, MOUSE_SHIFT,
};

#[test]
fn buttons() {
    let all = [
        (MouseButton::Button1, 0),
        (MouseButton::Button2, 1),
        (MouseButton::Button3, 2),
        (MouseButton::Release, 3),
        (MouseButton::Button4, 64),
        (MouseButton::Button5, 65),
        (MouseButton::Button6, 66),
        (MouseButton::Button7, 67),
        (MouseButton::Button8, 128),
        (MouseButton::Button9, 129),
        (MouseButton::Button10, 130),
        (MouseButton::Button11, 131),
    ];
    for (button, n) in all {
        assert_eq!(button.number(), n);
        assert_eq!(MouseButton::from_number(n), Some(button));
    }
    check(
        |n| MouseButton::from_number(n).is_some(),
        &[0, 1, 2, 3, 64, 65, 66, 67, 128, 129, 130, 131],
    );
}

#[test]
fn bits() {
    assert_eq!(MOUSE_SHIFT, 4);
    assert_eq!(MOUSE_META, 8);
    assert_eq!(MOUSE_CONTROL, 16);
    assert_eq!(MOUSE_MOTION, 32);
    assert_eq!(MOUSE_OFFSET, 32);
    // ボタンの番号と重ならない
    for bit in [MOUSE_SHIFT, MOUSE_META, MOUSE_CONTROL, MOUSE_MOTION] {
        assert_eq!(bit & (3 | 64 | 128), 0);
    }
    // 既定の書き方で、ボタン 8 を離したときの Cb（131）にオフセットを足すと 163
    assert_eq!(
        (MouseButton::Button8.number() | MouseButton::Release.number()) + MOUSE_OFFSET,
        163
    );
    // kitty の窓から出た報告は、ボタン 8〜11 のビットと同じ値
    assert_eq!(MOUSE_LEAVE, MouseButton::Button8.number());
}

#[test]
fn report_keys() {
    assert_eq!(Report::Mouse.key(), CsiKey::new(None, None, b'M'));
    assert_eq!(
        Report::SgrMousePress.key(),
        CsiKey::new(Some(b'<'), None, b'M')
    );
    assert_eq!(
        Report::SgrMouseRelease.key(),
        CsiKey::new(Some(b'<'), None, b'm')
    );
    // 既定の報告のキーは DL と重なる（だから `from_key` を持たない）
    assert_eq!(
        ecma48::ControlSequence::from_key(Report::Mouse.key()),
        Some(ecma48::ControlSequence::Dl)
    );
}
