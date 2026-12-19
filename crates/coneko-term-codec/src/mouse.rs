//! マウスの報告の書き出し（xterm の ctlseqs の「Mouse Tracking」と、kitty の窓から出た報告）。
//!
//! 値の定義は `terminal-control-functions` の `xterm::mouse`・`xterm::Report`・`kitty::MOUSE_LEAVE` を使う。
//! どのイベントを報告するか（報告の種類のモード）、どの書き方を使うか、位置をセルとピクセルの
//! どちらで書くか、同じ位置の動きを続けて送らないことは、端末本体が決める。ここは、決まった報告 1 つを
//! バイト列にするだけ。

/// 報告の Cb のボタンの番号。
pub use terminal_control_functions::xterm::mouse::Button;

use crate::sequence::write_csi;
use terminal_control_functions::ecma48::{C0, C1};
use terminal_control_functions::kitty::MOUSE_LEAVE;
use terminal_control_functions::xterm::mouse::{CONTROL, META, MOTION, OFFSET, SHIFT};
use terminal_control_functions::xterm::Report as Key;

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
        let mut code = (u32::from(m.shift) * SHIFT)
            | (u32::from(m.meta) * META)
            | (u32::from(m.control) * CONTROL)
            | self.button.number();
        // ホイールは、起きたことを見ない
        if !is_wheel(self.button) {
            match (self.action, format) {
                (Action::Motion, _) => code |= MOTION,
                // 既定の書き方では、離したときはどのボタンかを伝えない。下位の 2 ビットを 3 にする
                // （ボタン 8〜11 の 128 は残す）
                (Action::Release, Format::Normal) => code |= Button::Release.number(),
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
                v.checked_add(u64::from(OFFSET))
                    .and_then(|v| u8::try_from(v).ok())
            };
            let (Some(cb), Some(cx), Some(cy)) =
                (byte(u64::from(code)), byte(report.x), byte(report.y))
            else {
                return false;
            };
            out.extend_from_slice(&[
                C0::Esc.byte(),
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
    let code = MOUSE_LEAVE | MOTION | Button::Release.number();
    write_csi(out, Key::SgrMousePress.key(), [u64::from(code), 0, 0]);
}
