//! DEC のモード（DECSET・DECRST）と ANSI のモード（SM・RM）のうち、画面の外に出ないもの。
//!
//! 画面の中のモード（自動折り返し、カーソルの表示と点滅、挿入モード）は
//! [`Screen`](crate::screen::Screen) が持つ。
//!
//! モードの切り替えと保存・復元の命令の実行（[`ModeSwitch::mode`]）もここに置く。

use super::screen_ops::cursor::{home_cursor, restore_cursor, save_cursor};
use super::text::charsets::Charsets;
use crate::screen::Screen;
use coneko_term_codec::command::mode::{
    self, AnsiMode, Keypad, Mode, ModeStatus, PrivateMode, Selection,
};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

/// マウスの報告の種類（`CSI ? 9 h`、`1000`、`1002`、`1003`）。ここでは状態を持つだけで、
/// 報告のバイト列を作るのは #10。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum MouseProtocol {
    #[default]
    /// 報告しない。
    None,
    /// 9。押したときだけ。
    X10,
    /// 1000。押したときと離したとき。
    Vt200,
    /// 1002。押したままの動きも。
    Drag,
    /// 1003。すべての動き。
    Any,
}

/// マウスの報告の書き方（`CSI ? 1005 h`、`1006`、`1015`、`1016`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum MouseEncoding {
    #[default]
    /// 既定（`CSI M` に 3 バイト）。
    Default,
    /// 1005。UTF-8。
    Utf8,
    /// 1006。SGR。
    Sgr,
    /// 1015。urxvt。
    Urxvt,
    /// 1016。ピクセル単位の SGR。
    SgrPixels,
}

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

// ---- モードの切り替えと保存・復元の実行 ----
//
// 命令の読み分けとモードの番号の表はコーデック（`coneko_term_codec::command::mode`）が受け持つ。ここは、モードを
// 変えたときに何が起きるか（画面の切り替え・カーソルの保存など）と、番号の無い XTSAVE で保存するモードを決める。

/// 副作用の無いモード（番号の無い XTSAVE の対象）。DECOM（6）はカーソルを動かし、47・1047・1048・1049 は
/// 画面とカーソルを動かすので入れない。
const SIDE_EFFECT_FREE_MODES: [PrivateMode; 18] = [
    PrivateMode::CursorKeys,
    PrivateMode::AutoWrap,
    PrivateMode::X10Mouse,
    PrivateMode::BlinkingCursor,
    PrivateMode::CursorVisible,
    PrivateMode::ReverseWraparound,
    PrivateMode::Keypad,
    PrivateMode::NormalMouse,
    PrivateMode::ButtonEventMouse,
    PrivateMode::AnyEventMouse,
    PrivateMode::FocusEvent,
    PrivateMode::Utf8Mouse,
    PrivateMode::SgrMouse,
    PrivateMode::UrxvtMouse,
    PrivateMode::SgrPixelsMouse,
    PrivateMode::BracketedPaste,
    PrivateMode::SynchronizedOutput,
    PrivateMode::ClipboardPasteEvents,
];

/// 画面を切り替えるモード。XTSAVE・XTRESTORE は扱わない。
fn switches_screen(m: PrivateMode) -> bool {
    matches!(
        m,
        PrivateMode::AlternateScreen
            | PrivateMode::AlternateScreenClear
            | PrivateMode::SaveCursor
            | PrivateMode::AlternateScreenSaveCursor
    )
}

/// モードの命令が借りる状態。画面（画面の切り替え・カーソル・折り返しなど）・モード・XTSAVE で保存した
/// モード・文字集合（DECSC を兼ねる 1048・1049）を書く。
pub(super) struct ModeSwitch<'a> {
    pub(super) screen: &'a mut Screen,
    pub(super) modes: &'a mut Modes,
    pub(super) saved_modes: &'a mut BTreeMap<u32, bool>,
    pub(super) charsets: &'a mut Charsets,
}

impl ModeSwitch<'_> {
    /// SM・RM・DECSET・DECRST・XTSAVE・XTRESTORE・DECKPAM・DECKPNM。
    pub(super) fn mode(&mut self, command: mode::Command<'_>) {
        match command {
            mode::Command::Set(modes) => modes.into_iter().for_each(|m| self.set_mode(m, true)),
            mode::Command::Reset(modes) => modes.into_iter().for_each(|m| self.set_mode(m, false)),
            mode::Command::Save(selection) => self.save_modes(selection),
            mode::Command::Restore(selection) => self.restore_modes(selection),
            mode::Command::Keypad(keypad) => {
                self.modes.application_keypad = keypad == Keypad::Application;
            }
        }
    }

    /// モードを立てる・下ろす。知らないモードは何もしない。
    pub(super) fn set_mode(&mut self, mode: Mode, on: bool) {
        let m = match mode {
            Mode::Ansi(AnsiMode::Insert) => return self.screen.insert_mode = on,
            Mode::Ansi(AnsiMode::LinefeedNewline) => return self.modes.linefeed_newline = on,
            Mode::Ansi(AnsiMode::Other(_)) => return,
            Mode::Private(m) => m,
        };
        match m {
            PrivateMode::CursorKeys => self.modes.application_cursor_keys = on,
            PrivateMode::Origin => {
                self.modes.origin = on;
                home_cursor(self.screen, self.modes);
            }
            PrivateMode::AutoWrap => self.screen.wraparound = on,
            PrivateMode::X10Mouse => self.set_mouse_protocol(MouseProtocol::X10, on),
            PrivateMode::BlinkingCursor => self.screen.cursor_blinking = on,
            PrivateMode::CursorVisible => self.screen.cursor_visible = on,
            PrivateMode::ReverseWraparound => self.modes.reverse_wraparound = on,
            PrivateMode::AlternateScreen | PrivateMode::AlternateScreenClear => {
                self.switch_screen(on)
            }
            PrivateMode::SaveCursor => {
                if on {
                    save_cursor(self.screen, self.charsets);
                } else {
                    restore_cursor(self.screen, self.charsets, self.modes);
                }
            }
            PrivateMode::AlternateScreenSaveCursor => {
                if on {
                    if !self.screen.is_alt_screen() {
                        save_cursor(self.screen, self.charsets);
                    }
                    self.switch_screen(true);
                } else if self.screen.is_alt_screen() {
                    self.switch_screen(false);
                    restore_cursor(self.screen, self.charsets, self.modes);
                }
            }
            PrivateMode::Keypad => self.modes.application_keypad = on,
            PrivateMode::NormalMouse => self.set_mouse_protocol(MouseProtocol::Vt200, on),
            PrivateMode::ButtonEventMouse => self.set_mouse_protocol(MouseProtocol::Drag, on),
            PrivateMode::AnyEventMouse => self.set_mouse_protocol(MouseProtocol::Any, on),
            PrivateMode::FocusEvent => self.modes.send_focus = on,
            PrivateMode::Utf8Mouse => self.set_mouse_encoding(MouseEncoding::Utf8, on),
            PrivateMode::SgrMouse => self.set_mouse_encoding(MouseEncoding::Sgr, on),
            PrivateMode::UrxvtMouse => self.set_mouse_encoding(MouseEncoding::Urxvt, on),
            PrivateMode::SgrPixelsMouse => self.set_mouse_encoding(MouseEncoding::SgrPixels, on),
            PrivateMode::BracketedPaste => self.modes.bracketed_paste = on,
            PrivateMode::SynchronizedOutput => self.modes.synchronized_output = on,
            PrivateMode::ClipboardPasteEvents => self.modes.clipboard_paste_events = on,
            PrivateMode::Other(_) => {}
        }
    }

    /// 主画面と代替画面を切り替える。カーソルの位置は引き継ぐ（xterm.js と同じ）。
    fn switch_screen(&mut self, alt: bool) {
        if self.screen.is_alt_screen() == alt {
            return;
        }
        let c = self.screen.cursor();
        if alt {
            self.screen.enter_alt_screen();
        } else {
            self.screen.leave_alt_screen();
        }
        self.screen.set_cursor(c.x, c.y);
    }

    fn set_mouse_protocol(&mut self, p: MouseProtocol, on: bool) {
        self.modes.mouse_protocol = if on { p } else { MouseProtocol::None };
    }

    fn set_mouse_encoding(&mut self, e: MouseEncoding, on: bool) {
        self.modes.mouse_encoding = if on { e } else { MouseEncoding::Default };
    }

    /// XTSAVE。番号を並べたら、そのモードを保存する。kitty の拡張で、番号が無いときは副作用の無いモードを
    /// すべて保存する。保存は 1 つのモードに 1 つで、保存し直すと置き換わる。画面を切り替えるモードと、
    /// 知らないモードは無視する。
    fn save_modes(&mut self, selection: Selection<'_>) {
        let list: Vec<PrivateMode> = match selection {
            Selection::All => SIDE_EFFECT_FREE_MODES.to_vec(),
            Selection::Listed(modes) => modes.into_iter().filter_map(private).collect(),
        };
        for m in list {
            if switches_screen(m) {
                continue;
            }
            // 復元の順（番号の小さい順）を保つため、番号をキーにする
            match mode_status(self.screen, self.modes, Mode::Private(m)) {
                ModeStatus::Set => self.saved_modes.insert(m.number(), true),
                ModeStatus::Reset => self.saved_modes.insert(m.number(), false),
                ModeStatus::NotRecognized
                | ModeStatus::PermanentlySet
                | ModeStatus::PermanentlyReset => continue,
            };
        }
    }

    /// XTRESTORE。番号を並べたら、保存してあるそのモードを戻す。kitty の拡張で、番号が無いときは保存して
    /// あるモードをすべて戻す。保存していないモードは触らない。
    fn restore_modes(&mut self, selection: Selection<'_>) {
        let list: Vec<u32> = match selection {
            Selection::All => self.saved_modes.keys().copied().collect(),
            Selection::Listed(modes) => modes.into_iter().map(Mode::number).collect(),
        };
        let wanted: Vec<(PrivateMode, bool)> = list
            .into_iter()
            .filter_map(|n| {
                self.saved_modes
                    .get(&n)
                    .map(|&on| (PrivateMode::from_number(n), on))
            })
            .filter(|&(m, on)| {
                mode_status(self.screen, self.modes, Mode::Private(m))
                    != if on {
                        ModeStatus::Set
                    } else {
                        ModeStatus::Reset
                    }
            })
            .collect();
        // マウスの報告の種類は互いに打ち消し合うので、解除を先に、設定を後にする。
        for on in [false, true] {
            for &(m, _) in wanted.iter().filter(|(_, o)| *o == on) {
                self.set_mode(Mode::Private(m), on);
            }
        }
    }
}

/// モードの状態（DECRQM の返答と XTSAVE が使う）。知らないモードと、状態ではない 1048 は
/// [`ModeStatus::NotRecognized`]。画面とモードは読むだけ。
pub(super) fn mode_status(screen: &Screen, m: &Modes, mode: Mode) -> ModeStatus {
    let v = match mode {
        Mode::Ansi(AnsiMode::Insert) => screen.insert_mode,
        Mode::Ansi(AnsiMode::LinefeedNewline) => m.linefeed_newline,
        Mode::Ansi(AnsiMode::Other(_)) => return ModeStatus::NotRecognized,
        Mode::Private(p) => match p {
            PrivateMode::CursorKeys => m.application_cursor_keys,
            PrivateMode::Origin => m.origin,
            PrivateMode::AutoWrap => screen.wraparound,
            PrivateMode::X10Mouse => m.mouse_protocol == MouseProtocol::X10,
            PrivateMode::BlinkingCursor => screen.cursor_blinking,
            PrivateMode::CursorVisible => screen.cursor_visible,
            PrivateMode::ReverseWraparound => m.reverse_wraparound,
            PrivateMode::AlternateScreen
            | PrivateMode::AlternateScreenClear
            | PrivateMode::AlternateScreenSaveCursor => screen.is_alt_screen(),
            // 1048 は保存の操作で、状態ではない。
            PrivateMode::SaveCursor => return ModeStatus::NotRecognized,
            PrivateMode::Keypad => m.application_keypad,
            PrivateMode::NormalMouse => m.mouse_protocol == MouseProtocol::Vt200,
            PrivateMode::ButtonEventMouse => m.mouse_protocol == MouseProtocol::Drag,
            PrivateMode::AnyEventMouse => m.mouse_protocol == MouseProtocol::Any,
            PrivateMode::FocusEvent => m.send_focus,
            PrivateMode::Utf8Mouse => m.mouse_encoding == MouseEncoding::Utf8,
            PrivateMode::SgrMouse => m.mouse_encoding == MouseEncoding::Sgr,
            PrivateMode::UrxvtMouse => m.mouse_encoding == MouseEncoding::Urxvt,
            PrivateMode::SgrPixelsMouse => m.mouse_encoding == MouseEncoding::SgrPixels,
            PrivateMode::BracketedPaste => m.bracketed_paste,
            PrivateMode::SynchronizedOutput => m.synchronized_output,
            PrivateMode::ClipboardPasteEvents => m.clipboard_paste_events,
            PrivateMode::Other(_) => return ModeStatus::NotRecognized,
        },
    };
    if v {
        ModeStatus::Set
    } else {
        ModeStatus::Reset
    }
}

/// DEC の私用のモードだけを取り出す（XTSAVE・XTRESTORE の番号は DEC の私用の名前空間）。
fn private(m: Mode) -> Option<PrivateMode> {
    match m {
        Mode::Private(p) => Some(p),
        Mode::Ansi(_) => None,
    }
}
