//! モードの状態: DEC のモード（DECSET・DECRST）と ANSI のモード（SM・RM）のうち画面の外に出ないもの（[`Modes`]）と、
//! XTSAVE で保存したモード（[`SavedModes`]）。
//!
//! 画面の中のモード（自動折り返し、カーソルの表示と点滅、挿入モード）は [`Screen`](crate::screen::Screen) が持つ。
//! 命令の読み取りと実行、モードの番号の表、DECRQM の引き当ては、プロトコル（`crate::protocols::modes`）がする。

use std::collections::BTreeMap;
use terminal_control_functions::xterm::{MouseEncoding, MouseProtocol};

/// モードの状態。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    /// DECCKM（1）。アプリケーションカーソルキー。
    pub application_cursor_keys: bool,
    /// DECOM（6）。カーソルの位置がスクロール範囲の左上からになる。
    pub origin: bool,
    /// 逆方向の折り返し（45）。
    pub reverse_wraparound: bool,
    /// 66。アプリケーションキーパッド（`ESC =` と `ESC >` と同じ状態）。
    pub application_keypad: bool,
    /// 1004。フォーカスの出入りを報告する。
    pub send_focus: bool,
    /// 2004。bracketed paste。
    pub bracketed_paste: bool,
    /// 2026。同期した出力。状態を持つだけで、描画を止めるのは呼ぶ側。
    pub synchronized_output: bool,
    /// 5522。クリップボードの貼り付けイベント（kitty）を受けたいか。状態を持つだけで、
    /// イベントを送るのは呼ぶ側。
    pub clipboard_paste_events: bool,
    /// LNM（20）。LF・VT・FF でカーソルが左端にも行く。
    pub linefeed_newline: bool,
    /// マウスの報告の種類。
    pub mouse_protocol: MouseProtocol,
    /// マウスの報告の書き方。
    pub mouse_encoding: MouseEncoding,
}

impl Modes {
    /// DECSTR で戻すモードを初期に戻す。xterm.js 6.0.0 と同じく、マウスの報告と LNM は残す。
    pub(crate) fn soft_reset(&mut self) {
        *self = Modes {
            linefeed_newline: self.linefeed_newline,
            mouse_protocol: self.mouse_protocol,
            mouse_encoding: self.mouse_encoding,
            ..Modes::default()
        };
    }

    /// マウスの報告の種類を立てる（`on`）・下ろす（報告しない）。
    pub(crate) fn set_mouse_protocol(&mut self, p: MouseProtocol, on: bool) {
        self.mouse_protocol = if on { p } else { MouseProtocol::None };
    }

    /// マウスの報告の書き方を立てる（`on`）・下ろす（既定の書き方）。
    pub(crate) fn set_mouse_encoding(&mut self, e: MouseEncoding, on: bool) {
        self.mouse_encoding = if on { e } else { MouseEncoding::Default };
    }
}

/// XTSAVE（`CSI ? Pm s`）で保存したモード: DEC の私用のモードの番号と、立っていたか。1 つのモードに 1 つで、保存し直すと
/// 置き換わる。番号の小さい順に読む（XTRESTORE の戻す順）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SavedModes(BTreeMap<u32, bool>);

impl SavedModes {
    /// 番号 `number` のモードを、立っていた（`on`）か下りていたかで保存する。
    pub(crate) fn insert(&mut self, number: u32, on: bool) {
        self.0.insert(number, on);
    }

    /// 番号 `number` のモードを保存してあれば、立っていたか。
    pub(crate) fn get(&self, number: u32) -> Option<bool> {
        self.0.get(&number).copied()
    }

    /// 保存してあるモードの番号。小さい順。
    pub(crate) fn numbers(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.keys().copied()
    }

    /// 全部消す（RIS）。
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 保存し直すと置き換わり、番号の小さい順に読める。
    #[test]
    fn saved_modes_replace_and_read_in_order() {
        let mut saved = SavedModes::default();
        saved.insert(2004, true);
        saved.insert(1, false);
        saved.insert(2004, false);
        assert_eq!(saved.numbers().collect::<Vec<_>>(), [1, 2004]);
        assert_eq!(saved.get(2004), Some(false));
        assert_eq!(saved.get(7), None);
        saved.clear();
        assert_eq!(saved, SavedModes::default());
    }
}
