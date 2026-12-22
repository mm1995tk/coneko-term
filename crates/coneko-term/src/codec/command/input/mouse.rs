//! マウスの報告の書き出し（xterm の ctlseqs の「Mouse Tracking」と、kitty の窓から出た報告）。
//!
//! 値の定義は `terminal-control-functions` の `xterm::MouseButton`・`xterm::Report`・`kitty::MOUSE_LEAVE` を使う。
//! どのイベントを報告するか（報告の種類のモード）、どの書き方を使うか、位置をセルとピクセルの
//! どちらで書くか、同じ位置の動きを続けて送らないことは、端末本体が決める。ここは、決まった報告 1 つを
//! バイト列にするだけ。

/// 報告の Cb のボタンの番号。
pub use terminal_control_functions::xterm::MouseButton as Button;

use crate::codec::support::sequence::write_csi;
use terminal_control_functions::ecma48::{C0, C1};
use terminal_control_functions::kitty::MOUSE_LEAVE;
use terminal_control_functions::xterm::{
    Report as Key, MOUSE_CONTROL, MOUSE_META, MOUSE_MOTION, MOUSE_OFFSET, MOUSE_SHIFT,
};

/// 報告の書き方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `CSI M Cb Cx Cy`。値に 32 を足して 1 バイトずつ書く。
    Normal,
    /// `CSI < Pb ; Px ; Py M`（離したときは終わりが `m`）。値を 10 進で書く。
    Sgr,
}

/// 起きたこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// 押した（ホイールを回した）。
    Press,
    /// 離した。
    Release,
    /// 動かした。
    Motion,
}

/// 押している修飾キー。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// shift。
    pub shift: bool,
    /// meta（Alt・Option）。
    pub meta: bool,
    /// control。
    pub control: bool,
}

/// 報告 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// ボタン。
    pub button: Button,
    /// 起きたこと。
    pub action: Action,
    /// 修飾キー。
    pub modifiers: Modifiers,
    /// 報告に書く横の位置（1 から数えたセル、またはピクセル）。
    pub x: u64,
    /// 報告に書く縦の位置（1 から数えたセル、またはピクセル）。
    pub y: u64,
}

/// ホイール（ボタン 4〜7）。離したことと動きを報告しない。
fn is_wheel(button: Button) -> bool {
    matches!(
        button,
        Button::Button4 | Button::Button5 | Button::Button6 | Button::Button7
    )
}

impl Report {
    /// Cb（SGR では Pb）。
    fn code(&self, format: Format) -> u32 {
        let m = self.modifiers;
        let mut code = (u32::from(m.shift) * MOUSE_SHIFT)
            | (u32::from(m.meta) * MOUSE_META)
            | (u32::from(m.control) * MOUSE_CONTROL)
            | u32::from(self.button);
        // ホイールは、起きたことを見ない
        if !is_wheel(self.button) {
            match (self.action, format) {
                (Action::Motion, _) => code |= MOUSE_MOTION,
                // 既定の書き方では、離したときはどのボタンかを伝えない。下位の 2 ビットを 3 にする
                // （ボタン 8〜11 の 128 は残す）
                (Action::Release, Format::Normal) => code |= u32::from(Button::Release),
                _ => {}
            }
        }
        code
    }
}

/// 報告を `out` の後ろに書く。既定の書き方で 1 バイトに収まらない値（足して 255 を超える）は、
/// 何も書かずに `false`。
pub fn write_report(out: &mut Vec<u8>, format: Format, report: &Report) -> bool {
    let code = report.code(format);
    match format {
        Format::Sgr => {
            let key = if report.action == Action::Release && !is_wheel(report.button) {
                Key::SgrMouseRelease
            } else {
                Key::SgrMousePress
            };
            write_csi(out, key.key(), [u64::from(code), report.x, report.y]);
            true
        }
        Format::Normal => {
            let byte = |v: u64| {
                v.checked_add(u64::from(MOUSE_OFFSET))
                    .and_then(|v| u8::try_from(v).ok())
            };
            let (Some(cb), Some(cx), Some(cy)) =
                (byte(u64::from(code)), byte(report.x), byte(report.y))
            else {
                return false;
            };
            out.extend_from_slice(&[
                u8::from(C0::Esc),
                C1::Csi.esc_final(),
                Key::Mouse.key().final_byte,
                cb,
                cx,
                cy,
            ]);
            true
        }
    }
}

/// マウスが窓から出たことの報告（kitty の拡張、`CSI < 163 ; 0 ; 0 M`）を `out` の後ろに書く。
///
/// ボタンを押していない動き（3 + 32）に、窓から出たビット（128）を足す。位置は仕様で無視されるので 0。
pub fn write_leave(out: &mut Vec<u8>) {
    let code = MOUSE_LEAVE | MOUSE_MOTION | u32::from(Button::Release);
    write_csi(out, Key::SgrMousePress.key(), [u64::from(code), 0, 0]);
}

#[cfg(test)]
mod tests {
    #[test]
    fn mouse_reports() {
        use super::{Action, Button, Format, Modifiers, Report};
        let r = |button, action, x, y| Report {
            button,
            action,
            modifiers: Modifiers::default(),
            x,
            y,
        };
        let write = |format, report: Report| {
            let mut out = Vec::new();
            let ok = super::write_report(&mut out, format, &report);
            assert_eq!(ok, !out.is_empty());
            out
        };
        use Action::*;
        use Button::{Button1, Button2, Button3, Button4, Button5, Button7, Button8, Button9};
        use Format::*;
        // 既定の書き方
        assert_eq!(write(Normal, r(Button1, Press, 1, 1)), b"\x1b[M !!");
        assert_eq!(write(Normal, r(Button3, Press, 10, 5)), b"\x1b[M\"*%");
        assert_eq!(write(Normal, r(Button2, Release, 1, 1)), b"\x1b[M#!!");
        // 離したときは下位の 2 ビットを 3 にし、128 は残す
        assert_eq!(write(Normal, r(Button8, Release, 1, 1)), b"\x1b[M\xa3!!");
        assert_eq!(write(Normal, r(Button9, Release, 1, 1)), b"\x1b[M\xa3!!");
        assert_eq!(write(Normal, r(Button9, Press, 1, 1)), b"\x1b[M\xa1!!");
        assert_eq!(
            write(Normal, r(Button::Release, Motion, 4, 2)),
            b"\x1b[MC$\""
        );
        assert_eq!(write(Normal, r(Button5, Release, 1, 1)), b"\x1b[Ma!!");
        // 1 バイトに収まる最後の位置は 223。あふれる値も書かない
        assert_eq!(
            write(Normal, r(Button1, Press, 223, 223)),
            b"\x1b[M \xff\xff"
        );
        assert_eq!(write(Normal, r(Button1, Press, 224, 1)), b"");
        assert_eq!(write(Normal, r(Button1, Press, 1, 224)), b"");
        assert_eq!(write(Normal, r(Button1, Press, u64::MAX - 31, 1)), b"");
        assert_eq!(write(Normal, r(Button1, Press, u64::MAX, 1)), b"");
        // SGR
        assert_eq!(write(Sgr, r(Button1, Press, 5, 3)), b"\x1b[<0;5;3M");
        assert_eq!(write(Sgr, r(Button3, Release, 5, 3)), b"\x1b[<2;5;3m");
        assert_eq!(write(Sgr, r(Button9, Release, 1, 1)), b"\x1b[<129;1;1m");
        assert_eq!(write(Sgr, r(Button1, Motion, 4, 2)), b"\x1b[<32;4;2M");
        assert_eq!(
            write(Sgr, r(Button::Release, Motion, 4, 2)),
            b"\x1b[<35;4;2M"
        );
        // ホイールは、起きたことを見ない
        assert_eq!(write(Sgr, r(Button4, Release, 1, 1)), b"\x1b[<64;1;1M");
        assert_eq!(write(Sgr, r(Button7, Motion, 1, 1)), b"\x1b[<67;1;1M");
        assert_eq!(
            write(Sgr, r(Button1, Press, 0, u64::MAX)),
            b"\x1b[<0;0;18446744073709551615M"
        );
        // 修飾キー
        let mut m = r(Button8, Motion, 3, 2);
        m.modifiers = Modifiers {
            shift: true,
            meta: true,
            control: true,
        };
        assert_eq!(write(Sgr, m), b"\x1b[<188;3;2M");
        assert_eq!(write(Normal, m), b"\x1b[M\xdc#\"");
        m.modifiers = Modifiers {
            shift: false,
            meta: true,
            control: false,
        };
        assert_eq!(write(Sgr, m), b"\x1b[<168;3;2M");
    }

    #[test]
    fn mouse_leave_report() {
        let mut out = Vec::new();
        super::write_leave(&mut out);
        assert_eq!(out, b"\x1b[<163;0;0M");
    }
}
