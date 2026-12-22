//! ホストからの入力（キー・マウス・ホイール・貼り付け）を、端末の状態に応じて PTY への出口に入れる所と、
//! kitty keyboard protocol のフラグの命令の結果を出口に書く所。
//!
//! キー入力とマウスのイベントの型、報告の形の選択とバイト列の書き出し、フラグの積み重ねとその命令の実行は、
//! crate 直下の [`crate::protocols::keyboard`]・[`crate::protocols::mouse`] にある。ここは、端末の状態（DECCKM・いまの画面のフラグ・
//! マウスの報告のモード・代替画面か）を読んで機能に渡し、返ったバイト列を出口に入れる。
//!
//! 状態は端末本体が持つ。フラグの積み重ねは [`State`](super::state::State) の `keyboard_flags`（主画面と
//! 代替画面で 1 つずつ）、マウスの報告のモードは [`Modes`](super::Modes)、同じ位置の動きを続けて報告しない
//! ための記録は [`Terminal`] の `mouse_reporter`。
//!
//! - キー: [`Terminal::report_key`]・[`Terminal::encode_key`]。形の選択は [`crate::protocols::keyboard::encode`] に任せる。
//! - マウス: [`Terminal::report_mouse`]・[`Terminal::report_mouse_leave`]。報告するかと重複の見分けは
//!   [`crate::protocols::mouse`] の記録が決める。
//! - ホイール: [`Terminal::wheel_action`]・[`Terminal::report_wheel`]。マウスの報告か、代替画面の矢印キーかは
//!   [`crate::protocols::mouse`] が決める。代替画面の矢印キーは、mouse が返す向きと数を、ここで
//!   [`crate::protocols::keyboard`] の従来の形式で書く（mouse はキー入力を使わない）。
//! - 貼り付け（ctlseqs の「Bracketed Paste Mode」、DECSET 2004）: [`Terminal::paste`] と、貼り付ける文字列 1 つを
//!   PTY へ送るバイト列にする書き出し。キーボードにもマウスにも属さないので、ここに置く。
//!
//! # 貼り付け
//!
//! 値の定義は `terminal-control-functions` の `xterm::PasteMarker`・`xterm::TILDE_KEY_FINAL` を使う。
//! 囲むかどうかは [`Modes`](super::Modes) の `bracketed_paste` が決める。
//!
//! 囲むときは、中身にある囲みの印（`ESC [ 200 ~`・`ESC [ 201 ~` と、8 ビットの CSI U+009B で始まる形）を
//! 除く。中身に終わりの印が残ると、受け取るプログラムは貼り付けをそこで終わったと読み、残りを打鍵として
//! 実行してしまうため（kitty・VTE と同じ）。

use terminal_control_functions::ecma48::{CsiKey, C0, C1};
use terminal_control_functions::xterm::{PasteMarker, TILDE_KEY_FINAL};

use crate::protocols::keyboard::{
    self, write_legacy, Key, KeyEncoding, KeyEvent, KeyModes, LegacyOptions,
};
use crate::protocols::mouse::{
    self, AltScroll, MouseAction, MouseButton, MouseEvent, MouseProtocol, ScrollDir, WheelAction,
};
use crate::support::vt::sequence::write_csi;
use crate::terminal::Terminal;

impl Terminal {
    /// キー入力を、いまの DECCKM と、いまの画面（主画面・代替画面）の kitty のフラグに応じた形で `out` の後ろに書く。
    /// 出口には入れない。何も書かなければ `out` を変えず、[`KeyEncoding::None`] を返す。
    ///
    /// 送る前にバイト列を見て決めたい入力元（ブラウザーは、字を keydown と keypress のどちらで送るかを結果から
    /// 決める）が使う。送るときは [`Terminal::queue_output`] に渡す。そうでなければ [`Terminal::report_key`] を使う。
    pub fn encode_key(&self, out: &mut Vec<u8>, event: &KeyEvent<'_>) -> KeyEncoding {
        keyboard::encode(out, event, self.key_modes())
    }

    /// キー入力を報告する。[`Terminal::encode_key`] と同じ形で書いたバイト列を、[`Terminal::take_output`] の出口に
    /// 入れる。何も送らなければ [`KeyEncoding::None`]。
    ///
    /// IME で確定した文字列は、キー入力ではないので、ここに渡さず [`Terminal::queue_output`] で字のまま送る。
    pub fn report_key(&mut self, event: &KeyEvent<'_>) -> KeyEncoding {
        let modes = self.key_modes();
        self.state
            .outbox
            .send_with(|out| keyboard::encode(out, event, modes))
    }

    fn key_modes(&self) -> KeyModes {
        KeyModes {
            application_cursor_keys: self.state.modes.application_cursor_keys,
            kitty_flags: self.keyboard_flags(),
        }
    }

    /// マウスの報告が有効か（`CSI ? 9 h`、`1000`、`1002`、`1003` のどれか）。
    pub fn mouse_reporting(&self) -> bool {
        self.state.modes.mouse_protocol != MouseProtocol::None
    }

    /// マウスのイベントを報告する。今のモードが報告しないイベント（と、書き方で表せない位置）は
    /// 何もせず `false`。報告するときは、バイト列を [`Terminal::take_output`] の出口に入れて `true`。
    /// 位置が前と同じ動きは、続けて報告しない（`false`）。
    pub fn report_mouse(&mut self, event: &MouseEvent) -> bool {
        let m = &self.state.modes;
        let Some(report) = self
            .mouse_reporter
            .report(m.mouse_protocol, m.mouse_encoding, event)
        else {
            return false;
        };
        self.state.outbox.send_with(|out| report.write(out));
        true
    }

    /// マウスが窓から出たことを報告する（kitty の拡張）。ピクセル単位の SGR（`CSI ? 1016 h`）で、
    /// すべての動きを報告する（`CSI ? 1003 h`）ときだけ、ボタン 3（押していない）の動きに 128 を足した
    /// 報告（`CSI < 163 ; 0 ; 0 M`）を出口に入れて `true`。位置は仕様で無視されるので 0 にする。
    pub fn report_mouse_leave(&mut self) -> bool {
        let m = &self.state.modes;
        let Some(report) = self
            .mouse_reporter
            .report_leave(m.mouse_protocol, m.mouse_encoding)
        else {
            return false;
        };
        self.state.outbox.send_with(|out| report.write(out));
        true
    }

    /// ホイールのボタン `button`（[`MouseButton::WheelUp`] など）の操作を、いまの端末がどう扱うか。何も送らない。
    /// `shift` は Shift を押しているか。
    ///
    /// ホストが行の数を数える前に、数えるかどうか（端数を持ち越すか）を決めるのに使う。
    pub fn wheel_action(&self, button: MouseButton, shift: bool) -> WheelAction {
        mouse::wheel_action(
            button,
            shift,
            self.mouse_reporting(),
            self.screen().is_alt_screen(),
        )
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
                e.action = MouseAction::Press;
                for _ in 0..count {
                    self.report_mouse(&e);
                }
                action
            }
            WheelAction::CursorKeys => {
                let Some(scroll) = mouse::alt_scroll(event.button, count) else {
                    return WheelAction::None;
                };
                let application_cursor_keys = self.state.modes.application_cursor_keys;
                self.state
                    .outbox
                    .send_with(|out| write_alt_scroll(out, scroll, application_cursor_keys));
                action
            }
            WheelAction::Scrollback | WheelAction::None => action,
        }
    }

    /// 貼り付ける。改行（LF と CR LF）は CR にそろえ、bracketed paste（`CSI ? 2004 h`）が有効なら
    /// `ESC [ 200 ~` と `ESC [ 201 ~` で囲む。囲むときは、中身にある囲みの印（7 ビットの `ESC [` と
    /// 8 ビットの U+009B で始まる形）を除く。バイト列は [`Terminal::take_output`] の出口に入れる。
    ///
    /// 出口に何か入れたら `true`。空の文字列を囲まずに貼り付けたときだけ `false`。
    /// キー入力などのバイト列には、この変換をしない（[`Terminal::queue_output`] を使う）。
    pub fn paste(&mut self, text: &str) -> bool {
        let bracketed = self.state.modes.bracketed_paste;
        if text.is_empty() && !bracketed {
            return false;
        }
        self.state
            .outbox
            .send_with(|out| write_paste(out, text, bracketed));
        true
    }
}

/// 印 `CSI n ~` の、CSI の後ろ（n の 3 桁と終端）。
const fn marker_tail(marker: PasteMarker) -> [u8; 4] {
    let n = marker as u32;
    [
        b'0' + (n / 100) as u8,
        b'0' + (n / 10 % 10) as u8,
        b'0' + (n % 10) as u8,
        TILDE_KEY_FINAL,
    ]
}

const START_TAIL: [u8; 4] = marker_tail(PasteMarker::Start);
const END_TAIL: [u8; 4] = marker_tail(PasteMarker::End);
/// 7 ビットの CSI（`ESC [`）。
const CSI_7BIT: [u8; 2] = [C0::Esc as u8, C1::Csi.esc_final()];
/// 8 ビットの CSI（U+009B）の UTF-8。
const CSI_8BIT_UTF8: [u8; 2] = [0xC2, C1::Csi as u8];

/// 貼り付ける `text` を `out` の末尾に書く。
///
/// 改行（LF と CR LF）は CR にそろえる（xterm.js と同じ。単独の CR はそのまま）。`bracketed` なら
/// `ESC [ 200 ~` と `ESC [ 201 ~` で囲み、中身からは囲みの印を除く。印を除いたことで新しくできた印も
/// 除く。前から順に写し、`~` を写すたびに末尾が印になっていれば取り除くので、1 回の走査で終わる。
/// `bracketed` でなければ印は残す。
fn write_paste(out: &mut Vec<u8>, text: &str, bracketed: bool) {
    out.reserve(text.len() + if bracketed { 12 } else { 0 });
    if bracketed {
        write_marker(out, PasteMarker::Start);
    }
    // 中身の始まり。印を探すのはここから後ろだけ。
    let body = out.len();
    // 変える字（LF と、囲むときは印の終端）の間は、まとめて写す。
    let mut rest = text.as_bytes();
    while let Some(i) = rest
        .iter()
        .position(|&b| b == b'\n' || (bracketed && b == TILDE_KEY_FINAL))
    {
        out.extend_from_slice(&rest[..i]);
        if rest[i] == b'\n' {
            // CR LF の LF は捨てる。区切りの直前の字は LF か `~` なので、CR は同じ区切りの中にしか無い。
            if i == 0 || rest[i - 1] != b'\r' {
                out.push(b'\r');
            }
        } else {
            out.push(TILDE_KEY_FINAL);
            remove_trailing_marker(out, body);
        }
        rest = &rest[i + 1..];
    }
    out.extend_from_slice(rest);
    if bracketed {
        write_marker(out, PasteMarker::End);
    }
}

/// 囲みの印 `ESC [ n ~` を書く。
fn write_marker(out: &mut Vec<u8>, marker: PasteMarker) {
    write_csi(
        out,
        CsiKey::new(None, None, TILDE_KEY_FINAL),
        [u64::from(u32::from(marker))],
    );
}

/// `out[body..]` の末尾が囲みの印なら、それを取り除く。
fn remove_trailing_marker(out: &mut Vec<u8>, body: usize) {
    let content = &out[body..];
    let Some(head) = content.len().checked_sub(START_TAIL.len() + 2) else {
        return;
    };
    let tail = &content[head + 2..];
    if tail != START_TAIL && tail != END_TAIL {
        return;
    }
    let csi = &content[head..head + 2];
    if csi == CSI_8BIT_UTF8 || csi == CSI_7BIT {
        out.truncate(body + head);
    }
}

/// 代替画面のホイール（[`AltScroll`]）を、上か下の矢印キーを数の分だけ続けて `out` の後ろに書く。
/// DECCKM（`application_cursor_keys`）に従い、従来の形式（`CSI A`・`SS3 A`）で書く。kitty keyboard protocol の
/// フラグは見ない（ホイールの出力は、フラグを積んでも変わらない）。キーを 1 つ書き、残りはその写しを並べる。
fn write_alt_scroll(
    out: &mut Vec<u8>,
    AltScroll(dir, count): AltScroll,
    application_cursor_keys: bool,
) {
    let key = match dir {
        ScrollDir::Up => Key::Up,
        ScrollDir::Down => Key::Down,
    };
    let options = LegacyOptions {
        application_cursor_keys,
    };
    let start = out.len();
    write_legacy(out, &KeyEvent::press(key), options);
    let end = out.len();
    for _ in 1..count {
        out.extend_from_within(start..end);
    }
}

#[cfg(test)]
mod tests {
    //! kitty のキーボードのフラグ（積む・降ろす・置き換え・問い合わせ・画面ごとの持ち方・積める数の上限）と、
    //! マウスの報告（境目の入力・窓から出たことの報告）、ホイール、貼り付けのテスト。

    use crate::protocols::keyboard::flags::MAX_DEPTH as KEYBOARD_STACK_DEPTH;
    use crate::protocols::mouse::{
        encode, MouseAction, MouseButton, MouseEncoding, MouseEvent, MouseProtocol,
    };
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

    // ---- ホイール ----

    mod wheel {
        use crate::protocols::mouse::{MouseAction, MouseButton, MouseEvent, WheelAction};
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

    // ---- 貼り付け ----

    mod paste {
        use super::super::*;

        fn paste(text: &str, bracketed: bool) -> String {
            let mut out = Vec::new();
            write_paste(&mut out, text, bracketed);
            String::from_utf8(out).unwrap()
        }

        #[test]
        fn newlines_become_cr() {
            assert_eq!(paste("a\nb\r\nc\rd", false), "a\rb\rc\rd");
            assert_eq!(paste("\r\r\n\n\r", false), "\r\r\r\r");
            assert_eq!(paste("a\nb", true), "\x1b[200~a\rb\x1b[201~");
        }

        #[test]
        fn empty_text() {
            assert_eq!(paste("", false), "");
            assert_eq!(paste("", true), "\x1b[200~\x1b[201~");
        }

        #[test]
        fn wraps_and_keeps_text() {
            assert_eq!(paste("x", true), "\x1b[200~x\x1b[201~");
            assert_eq!(
                paste("日本語\nテキスト", true),
                "\x1b[200~日本語\rテキスト\x1b[201~"
            );
        }

        #[test]
        fn removes_markers_only_when_bracketed() {
            assert_eq!(
                paste("a\x1b[201~b\x1b[200~c", true),
                "\x1b[200~abc\x1b[201~"
            );
            assert_eq!(
                paste("a\u{9b}201~b\u{9b}200~c", true),
                "\x1b[200~abc\x1b[201~"
            );
            assert_eq!(paste("a\x1b[201~b", false), "a\x1b[201~b");
            assert_eq!(paste("a\u{9b}201~b", false), "a\u{9b}201~b");
            // 印に似ていても、印でなければ残す
            assert_eq!(
                paste("\x1b[202~\x1b[2001~\x1b[20~\u{9b}20~", true),
                "\x1b[200~\x1b[202~\x1b[2001~\x1b[20~\u{9b}20~\x1b[201~"
            );
            // 改行で分かれた印は印にならない
            assert_eq!(paste("\x1b[20\n1~", true), "\x1b[200~\x1b[20\r1~\x1b[201~");
        }

        #[test]
        fn removes_markers_made_by_removal() {
            assert_eq!(paste("a\x1b[20\x1b[201~1~b", true), "\x1b[200~ab\x1b[201~");
            assert_eq!(paste("\x1b\x1b[200~[201~", true), "\x1b[200~\x1b[201~");
            assert_eq!(paste("\u{9b}2\u{9b}200~01~", true), "\x1b[200~\x1b[201~");
        }

        #[test]
        fn nested_markers_take_linear_time() {
            let n = 200_000;
            let nested = "\x1b[20".repeat(n) + &"1~".repeat(n);
            let started = std::time::Instant::now();
            assert_eq!(paste(&nested, true), "\x1b[200~\x1b[201~");
            assert!(started.elapsed() < std::time::Duration::from_secs(2));
        }

        #[test]
        fn large_text() {
            let line = "0123456789abcdef日本語\r\n";
            let text = line.repeat(100_000);
            let want = format!(
                "\x1b[200~{}\x1b[201~",
                "0123456789abcdef日本語\r".repeat(100_000)
            );
            assert_eq!(paste(&text, true), want);
        }

        fn w(t: &mut Terminal, s: &str) {
            t.write(s.as_bytes());
        }

        #[test]
        fn paste_follows_mode_2004() {
            let mut t = Terminal::new(3, 10);
            assert!(t.paste("a\nb"));
            assert_eq!(t.take_output(), b"a\rb");
            w(&mut t, "\x1b[?2004h");
            assert!(t.paste("one\r\ntwo\nthree\x1b[201~"));
            assert_eq!(t.take_output(), b"\x1b[200~one\rtwo\rthree\x1b[201~");
            assert!(t.paste(""));
            assert_eq!(t.take_output(), b"\x1b[200~\x1b[201~");
            w(&mut t, "\x1b[?2004l");
            assert!(!t.paste(""));
            assert!(t.take_output().is_empty());
            assert!(t.paste("x\x1b[201~\ny"));
            assert_eq!(t.take_output(), b"x\x1b[201~\ry");
        }

        #[test]
        fn queue_output_is_not_pasted() {
            let mut t = Terminal::new(3, 10);
            w(&mut t, "\x1b[?2004h");
            t.queue_output(b"a\n\x1b[201~");
            assert_eq!(t.take_output(), b"a\n\x1b[201~");
        }
    }
}
