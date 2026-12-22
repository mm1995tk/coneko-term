//! 入力の状態と報告: kitty keyboard protocol のフラグ（`CSI > u`・`CSI < u`・`CSI = u`・`CSI ? u`）と、
//! マウスの報告（DECSET 9・1000・1002・1003 と、書き方の 1005・1006・1015・1016）、貼り付け（DECSET 2004）。
//!
//! コーデックの `coneko_term_codec::command::input`（`keyboard`・`mouse`・`paste`）に対応する。命令の読み分けと
//! 報告や返答のバイト列はコーデックが受け持ち、ここは端末の状態に応じて何を覚え、何を報告するかを決める。
//! キー入力とマウスのイベントの型と、報告の形の選択は crate 直下の [`crate::keyboard`]・[`crate::mouse`] にある。
//!
//! 状態は端末本体が持つ。フラグの積み重ねは [`State`](super::state::State) の `keyboard_flags`（主画面と
//! 代替画面で 1 つずつ）、マウスの報告のモードは [`Modes`](super::Modes)、同じ位置の動きを続けて報告しない
//! ための記録は [`Terminal`](super::Terminal) の `last_mouse_move`。
//!
//! - [`key_report`] は、キー入力の報告の公開 API（`Terminal::report_key`・`Terminal::encode_key`）。DECCKM と
//!   いまの画面のフラグを読み、形の選択は [`crate::keyboard::encode`] に任せる。
//! - [`kitty_keyboard`] は、フラグの積み重ね（[`KeyboardFlagStack`](kitty_keyboard::KeyboardFlagStack)）と
//!   命令の実行。
//! - [`mouse_report`] は、マウスの報告の公開 API（`Terminal::report_mouse` など）と、重複を見分ける印。
//! - [`paste`] は、貼り付けの公開 API（`Terminal::paste`）。bracketed paste（DECSET 2004）に応じて囲む。
//! - [`wheel_report`] は、ホイールの公開 API（`Terminal::wheel_action`・`Terminal::report_wheel`）。マウスの報告か、
//!   代替画面の矢印キーかを決める。

pub(super) mod key_report;
pub(super) mod kitty_keyboard;
pub(super) mod mouse_report;
pub(super) mod paste;
pub(super) mod wheel_report;

#[cfg(test)]
mod tests {
    //! kitty のキーボードのフラグ（積む・降ろす・置き換え・問い合わせ・画面ごとの持ち方・積める数の上限）と、
    //! マウスの報告（境目の入力・窓から出たことの報告）のテスト。

    use crate::mouse::{encode, MouseAction, MouseButton, MouseEvent};
    use crate::terminal::input::kitty_keyboard::MAX_DEPTH as KEYBOARD_STACK_DEPTH;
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

    /// カーソルの位置（列, 行）。
    fn pos(t: &Terminal) -> (usize, usize) {
        let c = t.screen().cursor();
        (c.x, c.y)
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

    #[test]
    fn kitty_flags_query_push_pop() {
        let mut t = term();
        w(&mut t, "\x1b[?u");
        assert_eq!(out(&mut t), "\x1b[?0u");
        w(&mut t, "\x1b[>1u");
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[?u");
        assert_eq!(out(&mut t), "\x1b[?1u");
        // 空のパラメーターは 0 を積む
        w(&mut t, "\x1b[>u");
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[<u");
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[<u");
        assert_eq!(t.keyboard_flags(), 0);
        // 積んでいる数より多く降ろしても panic せず、0 になる
        w(&mut t, "\x1b[>1u\x1b[>1u\x1b[<99u");
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[<u");
        assert_eq!(t.keyboard_flags(), 0);
    }

    #[test]
    fn kitty_flags_set_modes() {
        let mut t = term();
        w(&mut t, "\x1b[=1u"); // mode 省略 = 置き換え
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[=1;3u"); // 引く
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[=1;2u"); // 足す
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[=0;1u"); // 置き換え
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[=1;9u"); // 知らない mode は捨てる
        assert_eq!(t.keyboard_flags(), 0);
        // 2・4・8・16 も立つ。ほかのビット（32 以上）は捨てる
        w(&mut t, "\x1b[=31u");
        assert_eq!(t.keyboard_flags(), 31);
        w(&mut t, "\x1b[>30u");
        assert_eq!(t.keyboard_flags(), 30);
        w(&mut t, "\x1b[?u");
        assert_eq!(out(&mut t), "\x1b[?30u");
        w(&mut t, "\x1b[=255;1u");
        assert_eq!(t.keyboard_flags(), 31);
        w(&mut t, "\x1b[=8;3u"); // 8 だけ引く
        assert_eq!(t.keyboard_flags(), 23);
        w(&mut t, "\x1b[=32u");
        assert_eq!(t.keyboard_flags(), 0);
    }

    #[test]
    fn kitty_flags_are_per_screen() {
        let mut t = term();
        w(&mut t, "\x1b[>1u");
        w(&mut t, "\x1b[?1049h");
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[?u");
        assert_eq!(out(&mut t), "\x1b[?0u");
        w(&mut t, "\x1b[>1u\x1b[>0u\x1b[<u");
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[?1049l");
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[<u");
        assert_eq!(t.keyboard_flags(), 0);
        w(&mut t, "\x1b[?1049h");
        assert_eq!(t.keyboard_flags(), 1);
    }

    #[test]
    fn kitty_stack_drops_oldest_when_full() {
        let mut t = term();
        w(&mut t, "\x1b[>0u");
        for _ in 0..KEYBOARD_STACK_DEPTH {
            w(&mut t, "\x1b[>1u");
        }
        // 最初に積んだ 0 は捨てられている。全部降ろすと 0 になるが、深さは上限のまま
        w(&mut t, &"\x1b[<u".repeat(KEYBOARD_STACK_DEPTH - 1));
        assert_eq!(t.keyboard_flags(), 1);
        w(&mut t, "\x1b[<u");
        assert_eq!(t.keyboard_flags(), 0);
    }

    #[test]
    fn kitty_flags_reset_and_csi_u_restore_cursor_unchanged() {
        let mut t = term();
        w(&mut t, "\x1b[>1u\x1bc");
        assert_eq!(t.keyboard_flags(), 0);
        // パラメーターの無い CSI u はカーソルの復元のまま
        w(&mut t, "\x1b[2;3H\x1b[s\x1b[1;1H\x1b[u");
        assert_eq!(pos(&t), (2, 1));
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

    #[test]
    fn mouse_leave_is_not_reported_in_other_modes() {
        let mut t = term();
        assert!(!t.report_mouse_leave());
        w(&mut t, "\x1b[?1003h");
        assert!(!t.report_mouse_leave());
        w(&mut t, "\x1b[?1006h");
        assert!(!t.report_mouse_leave());
        w(&mut t, "\x1b[?1000h\x1b[?1016h");
        assert!(!t.report_mouse_leave());
        assert_eq!(out(&mut t), "");
    }

    #[test]
    fn mouse_move_is_reported_again_after_leaving() {
        let mut t = term();
        w(&mut t, "\x1b[?1003h\x1b[?1016h");
        let mut e = MouseEvent::new(MouseButton::NoButton, MouseAction::Move, 1, 1);
        e.x = 12;
        e.y = 20;
        assert!(t.report_mouse(&e));
        assert!(!t.report_mouse(&e));
        assert!(t.report_mouse_leave());
        assert!(t.report_mouse(&e));
    }
}
