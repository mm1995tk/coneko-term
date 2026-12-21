//! kitty のキーボードのフラグと、マウスの報告の境目の入力のテスト。
//!
//! 命令の読み方と報告の書き方をコーデックに移す前と後で、同じ結果になることを確かめる。

use crate::mouse::{encode, MouseAction, MouseButton, MouseEvent};
use crate::terminal::*;

fn term() -> Terminal {
    Terminal::new(3, 10)
}

fn w(t: &mut Terminal, s: &str) {
    t.write(s.as_bytes());
}

fn out(t: &mut Terminal) -> String {
    String::from_utf8(t.take_output()).unwrap()
}

fn stack(t: &Terminal) -> Vec<u32> {
    t.state.active_keyboard_flags().entries().to_vec()
}

// ---- kitty のキーボードのフラグ ----

#[test]
fn keyboard_push_reads_only_the_first_value() {
    let mut t = term();
    // 2 つ目より後の欄は見ない
    w(&mut t, "\x1b[>1;2u");
    assert_eq!(stack(&t), [1]);
    // サブパラメーターは先頭だけ
    w(&mut t, "\x1b[>3:5u");
    assert_eq!(stack(&t), [1, 3]);
    // 空の欄は 0
    w(&mut t, "\x1b[>;4u");
    assert_eq!(stack(&t), [1, 3, 0]);
    // 知らないビットは捨てる
    w(&mut t, "\x1b[>65535u");
    assert_eq!(stack(&t), [1, 3, 0, 31]);
    assert!(out(&mut t).is_empty());
}

#[test]
fn keyboard_pop_counts() {
    let mut t = term();
    w(&mut t, "\x1b[>1u\x1b[>2u\x1b[>4u\x1b[>8u");
    // 0 は 1 つ
    w(&mut t, "\x1b[<0u");
    assert_eq!(stack(&t), [1, 2, 4]);
    // 2 つ目より後の欄は見ない
    w(&mut t, "\x1b[<2;9u");
    assert_eq!(stack(&t), [1]);
    w(&mut t, "\x1b[<4294967295u");
    assert!(stack(&t).is_empty());
}

#[test]
fn keyboard_set_modes_at_the_edges() {
    let mut t = term();
    // mode 0 は置き換え
    w(&mut t, "\x1b[=5;0u");
    assert_eq!(stack(&t), [5]);
    // 知らない mode は何もしない
    w(&mut t, "\x1b[=1;4u");
    assert_eq!(stack(&t), [5]);
    // mode のサブパラメーターも先頭だけ
    w(&mut t, "\x1b[=2:3;2:3u");
    assert_eq!(stack(&t), [7]);
    // flags の省略は 0（置き換えで 0 になる）
    w(&mut t, "\x1b[=u");
    assert_eq!(stack(&t), [0]);
    assert!(out(&mut t).is_empty());
}

#[test]
fn keyboard_query_ignores_parameters() {
    let mut t = term();
    w(&mut t, "\x1b[>9u\x1b[?5u\x1b[?1;2u");
    assert_eq!(out(&mut t), "\x1b[?9u\x1b[?9u");
}

#[test]
fn keyboard_sequences_with_an_intermediate_do_nothing() {
    let mut t = term();
    w(&mut t, "\x1b[>1 u\x1b[>1$u\x1b[=1 u\x1b[? u");
    assert!(stack(&t).is_empty());
    assert!(out(&mut t).is_empty());
}

// ---- マウスの報告 ----

fn ev(button: MouseButton, action: MouseAction, col: usize, row: usize) -> MouseEvent {
    MouseEvent::new(button, action, col, row)
}

fn enc(p: MouseProtocol, e: MouseEncoding, event: MouseEvent) -> Option<Vec<u8>> {
    encode(p, e, &event)
}

#[test]
fn back_and_forward_release_keep_bit_128_in_the_default_encoding() {
    use MouseAction::*;
    use MouseButton::*;
    let (p, e) = (MouseProtocol::Vt200, MouseEncoding::Default);
    // 下位の 2 ビットを 3 にし、128 は残す（Cb は 131、送るバイトは 163）
    assert_eq!(
        enc(p, e, ev(Back, Release, 0, 0)).unwrap(),
        [0x1b, b'[', b'M', 163, 33, 33]
    );
    assert_eq!(
        enc(p, e, ev(Forward, Release, 0, 0)).unwrap(),
        [0x1b, b'[', b'M', 163, 33, 33]
    );
    assert_eq!(
        enc(p, e, ev(Back, Press, 0, 0)).unwrap(),
        [0x1b, b'[', b'M', 160, 33, 33]
    );
    assert_eq!(
        enc(p, e, ev(Forward, Press, 0, 0)).unwrap(),
        [0x1b, b'[', b'M', 161, 33, 33]
    );
    // SGR では離してもボタンを残す
    assert_eq!(
        enc(p, MouseEncoding::Sgr, ev(Forward, Release, 0, 0)).unwrap(),
        b"\x1b[<129;1;1m"
    );
}

#[test]
fn wheel_ignores_the_action() {
    use MouseAction::*;
    use MouseButton::*;
    let p = MouseProtocol::Any;
    // 離しても、動かしても、押したときと同じ報告
    assert_eq!(
        enc(p, MouseEncoding::Sgr, ev(WheelUp, Release, 0, 0)).unwrap(),
        b"\x1b[<64;1;1M"
    );
    assert_eq!(
        enc(p, MouseEncoding::Sgr, ev(WheelLeft, Move, 0, 0)).unwrap(),
        b"\x1b[<66;1;1M"
    );
    assert_eq!(
        enc(p, MouseEncoding::Default, ev(WheelRight, Release, 0, 0)).unwrap(),
        b"\x1b[Mc!!"
    );
}

#[test]
fn motion_with_modifiers_and_extra_buttons() {
    use MouseAction::*;
    use MouseButton::*;
    let mut e = ev(Back, Move, 2, 1);
    e.shift = true;
    e.alt = true;
    e.ctrl = true;
    // 128 + 32 + 16 + 8 + 4
    assert_eq!(
        enc(MouseProtocol::Drag, MouseEncoding::Sgr, e).unwrap(),
        b"\x1b[<188;3;2M"
    );
    assert_eq!(
        enc(MouseProtocol::Drag, MouseEncoding::Default, e).unwrap(),
        [0x1b, b'[', b'M', 220, 35, 34]
    );
}

#[test]
fn default_encoding_limits_and_sgr_pixels_coordinates() {
    use MouseAction::*;
    use MouseButton::*;
    let p = MouseProtocol::Vt200;
    assert_eq!(enc(p, MouseEncoding::Utf8, ev(Left, Press, 0, 223)), None);
    assert_eq!(enc(p, MouseEncoding::Urxvt, ev(Left, Press, 223, 0)), None);
    assert_eq!(
        enc(p, MouseEncoding::Sgr, ev(Left, Press, 4_294_967_295, 0)).unwrap(),
        b"\x1b[<0;4294967296;1M"
    );
    // ピクセル単位の SGR は、セルの位置を見ずにピクセルを書く（0 から数える）
    let mut e = ev(Left, Press, 7, 9);
    e.x = 0;
    e.y = u32::MAX;
    assert_eq!(
        enc(p, MouseEncoding::SgrPixels, e).unwrap(),
        b"\x1b[<0;0;4294967295M"
    );
}

#[test]
fn mouse_leave_needs_both_any_motion_and_sgr_pixels() {
    let mut t = term();
    w(&mut t, "\x1b[?1016h\x1b[?1002h");
    assert!(!t.report_mouse_leave());
    w(&mut t, "\x1b[?1003h");
    assert!(t.report_mouse_leave());
    assert!(t.report_mouse_leave());
    assert_eq!(out(&mut t), "\x1b[<163;0;0M\x1b[<163;0;0M");
}
