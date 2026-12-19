//! xterm のマウスの報告の値（`xterm::mouse`・`xterm::Report`）を、固定の数とバイト列と比べる。

use super::screen::check;
use crate::ecma48::{self, CsiKey};
use crate::kitty::MOUSE_LEAVE;
use crate::xterm::mouse::{Button, CONTROL, META, MOTION, OFFSET, SHIFT};
use crate::xterm::Report;

#[test]
fn buttons() {
    let all = [
        (Button::Button1, 0),
        (Button::Button2, 1),
        (Button::Button3, 2),
        (Button::Release, 3),
        (Button::Button4, 64),
        (Button::Button5, 65),
        (Button::Button6, 66),
        (Button::Button7, 67),
        (Button::Button8, 128),
        (Button::Button9, 129),
        (Button::Button10, 130),
        (Button::Button11, 131),
    ];
    for (button, n) in all {
        assert_eq!(button.number(), n);
        assert_eq!(Button::from_number(n), Some(button));
    }
    check(
        |n| Button::from_number(n).is_some(),
        &[0, 1, 2, 3, 64, 65, 66, 67, 128, 129, 130, 131],
    );
}

#[test]
fn bits() {
    assert_eq!(SHIFT, 4);
    assert_eq!(META, 8);
    assert_eq!(CONTROL, 16);
    assert_eq!(MOTION, 32);
    assert_eq!(OFFSET, 32);
    // ボタンの番号と重ならない
    for bit in [SHIFT, META, CONTROL, MOTION] {
        assert_eq!(bit & (3 | 64 | 128), 0);
    }
    // 既定の書き方で、ボタン 8 を離したときの Cb（131）にオフセットを足すと 163
    assert_eq!(
        (Button::Button8.number() | Button::Release.number()) + OFFSET,
        163
    );
    // kitty の窓から出た報告は、ボタン 8〜11 のビットと同じ値
    assert_eq!(MOUSE_LEAVE, Button::Button8.number());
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
