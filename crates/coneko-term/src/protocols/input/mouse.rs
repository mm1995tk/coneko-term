//! マウスの報告。押した・離した・動かした・ホイールを、PTY へ送るバイト列にする。
//!
//! どのイベントを送るか（[`MouseProtocol`]）と、バイト列の書き方（[`MouseEncoding`]）は、
//! xterm.js 6.0.0 の `CoreMouseService` に合わせてある。
//!
//! - 書き方は既定（`CSI M` に 3 バイト）、SGR（1006）、ピクセル単位の SGR（1016）の 3 つ。
//!   xterm.js が対応しない UTF-8（1005）と urxvt（1015）は、既定の書き方として扱う。
//! - 既定の書き方で 1 バイトに収まらない位置（列か行が 223 を超える）は送らない。
//!
//! どのイベントを報告するか、どの書き方を使うか、位置をセルとピクセルのどちらで書くか、どのボタンをどの番号で
//! 送るかを決め（[`encode`]）、決まった報告 1 つをバイト列に書く（ボタンの番号・修飾キーと動きのビット・書き方。
//! xterm の ctlseqs の「Mouse Tracking」と、kitty の窓から出た報告）。値の定義は `terminal-control-functions` の
//! `xterm::MouseButton`・`xterm::Report`・`kitty::MOUSE_LEAVE` を使う。
//!
//! 端末に渡すときの決め方もここに置く。同じ位置の動きを続けて送らないこと（`Reporter`）、窓から出たことを報告する
//! モード、ホイールをマウスの報告にするか矢印キーにするか（`wheel_action`）と、ホイールを何回分か送るときに送るもの
//! （`Reporter::wheel`）。いまのモード（[`MouseProtocol`]・
//! [`MouseEncoding`]）は端末本体が持ち（[`Terminal::modes`](crate::Terminal::modes)）、報告は
//! [`Terminal::report_mouse`](crate::Terminal::report_mouse)・
//! [`Terminal::report_mouse_leave`](crate::Terminal::report_mouse_leave)・
//! [`Terminal::report_wheel`](crate::Terminal::report_wheel) が出口に入れる。
//!
//! キー入力（`crate::protocols::input::keyboard`）は使わない。代替画面のホイールは、送る矢印キーの向きと数
//! （`AltScroll`）だけを返し、キーのバイト列にするのは入出力の係（`crate::driver`）がする。

/// 報告の種類と書き方の値は、モード（[`crate::Modes`]）と共有するので `terminal-control-functions` に置く。
pub use terminal_control_functions::xterm::{MouseEncoding, MouseProtocol};

use crate::vt::sequence::write_csi;
use terminal_control_functions::ecma48::{C0, C1};
use terminal_control_functions::kitty::MOUSE_LEAVE;
// 報告の Cb のボタンの番号。
use terminal_control_functions::xterm::MouseButton as Button;
use terminal_control_functions::xterm::{
    Report as Key, MOUSE_CONTROL, MOUSE_META, MOUSE_MOTION, MOUSE_OFFSET, MOUSE_SHIFT,
};

/// マウスのボタン。ホイールもボタンの一種として扱う（xterm.js と同じ）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MouseButton {
    /// 左。
    Left,
    /// 真ん中。
    Middle,
    /// 右。
    Right,
    /// ボタンを押していない（動きだけ）。
    NoButton,
    /// 戻る（ボタン 8）。
    Back,
    /// 進む（ボタン 9）。
    Forward,
    /// ホイールを上へ。
    WheelUp,
    /// ホイールを下へ。
    WheelDown,
    /// ホイールを左へ。
    WheelLeft,
    /// ホイールを右へ。
    WheelRight,
}

impl MouseButton {
    /// ホイールのボタン（上・下・左・右）か。
    pub fn is_wheel(self) -> bool {
        matches!(
            self,
            MouseButton::WheelUp
                | MouseButton::WheelDown
                | MouseButton::WheelLeft
                | MouseButton::WheelRight
        )
    }
}

/// マウスで起きたこと。ホイールは `Press` で表す。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MouseAction {
    /// 押した（ホイールを回した）。
    Press,
    /// 離した。
    Release,
    /// 動かした。
    Move,
}

/// マウスのイベント 1 つ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseEvent {
    /// ボタン。
    pub button: MouseButton,
    /// 起きたこと。
    pub action: MouseAction,
    /// 列（0 始まり）。
    pub col: usize,
    /// 行（0 始まり）。
    pub row: usize,
    /// 画面の左端からのピクセル（ピクセル単位の SGR だけが使う）。
    pub x: u32,
    /// 画面の上端からのピクセル（ピクセル単位の SGR だけが使う）。
    pub y: u32,
    /// Shift を押している。
    pub shift: bool,
    /// Alt（Option）を押している。
    pub alt: bool,
    /// Ctrl を押している。
    pub ctrl: bool,
}

impl MouseEvent {
    /// 位置と修飾キーが無いイベント。
    pub fn new(button: MouseButton, action: MouseAction, col: usize, row: usize) -> MouseEvent {
        MouseEvent {
            button,
            action,
            col,
            row,
            x: 0,
            y: 0,
            shift: false,
            alt: false,
            ctrl: false,
        }
    }
}

/// ホイールの操作を端末がどう扱うか（[`Terminal::wheel_action`](crate::Terminal::wheel_action)・
/// [`Terminal::report_wheel`](crate::Terminal::report_wheel)）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WheelAction {
    /// マウスの報告が有効なので、ホイールのボタンとして報告する（送れない位置などで報告が 0 個でも、
    /// ホイールの操作は端末が受け取ったものとして扱う）。
    Report,
    /// 代替画面でマウスの報告が無効なので、上下の矢印キー（DECCKM に従う従来の形式）を行の数だけ送る。
    CursorKeys,
    /// 主画面でマウスの報告が無効な縦の操作。端末は何も送らず、ホストが履歴の表示位置を動かす。
    Scrollback,
    /// 端末は何も送らず、ホストも扱わない（ブラウザーなどの既定の動きに任せる）。代替画面での横の操作と
    /// Shift つきの操作、主画面での横の操作、ホイールでないボタン。
    None,
}

/// `protocol` が、このイベントを報告するか。X10 は修飾キーを報告しないので、
/// 報告するときは修飾キーを外したイベントを返す。
fn restrict(protocol: MouseProtocol, mut e: MouseEvent) -> Option<MouseEvent> {
    match protocol {
        MouseProtocol::None => None,
        MouseProtocol::X10 => {
            // 押したときだけ。ホイールも送らない。修飾キーは付けない
            if e.button.is_wheel() || e.action != MouseAction::Press {
                return None;
            }
            e.shift = false;
            e.alt = false;
            e.ctrl = false;
            Some(e)
        }
        // 動きは送らない
        MouseProtocol::Vt200 => (e.action != MouseAction::Move).then_some(e),
        // ボタンを押していない動きは送らない
        MouseProtocol::Drag => {
            (!(e.action == MouseAction::Move && e.button == MouseButton::NoButton)).then_some(e)
        }
        MouseProtocol::Any => Some(e),
    }
}

impl MouseButton {
    /// 報告に書くボタンの番号。戻る・進むをボタン 8・9 にするのは xterm.js に合わせたもの。
    fn code(self) -> Button {
        match self {
            MouseButton::Left => Button::Button1,
            MouseButton::Middle => Button::Button2,
            MouseButton::Right => Button::Button3,
            MouseButton::NoButton => Button::Release,
            MouseButton::Back => Button::Button8,
            MouseButton::Forward => Button::Button9,
            MouseButton::WheelUp => Button::Button4,
            MouseButton::WheelDown => Button::Button5,
            MouseButton::WheelLeft => Button::Button6,
            MouseButton::WheelRight => Button::Button7,
        }
    }
}

/// イベントを PTY へ送るバイト列にする。送らないイベントと、既定の書き方で表せない位置は `None`。
pub fn encode(
    protocol: MouseProtocol,
    encoding: MouseEncoding,
    event: &MouseEvent,
) -> Option<Vec<u8>> {
    let encoded = encoded(protocol, encoding, event)?;
    let mut out = Vec::new();
    encoded.write(&mut out);
    Some(out)
}

/// イベントを、書き方まで決めた報告（[`Encoded`]）にする。送らないイベントと、既定の書き方で表せない位置は `None`。
fn encoded(
    protocol: MouseProtocol,
    encoding: MouseEncoding,
    event: &MouseEvent,
) -> Option<Encoded> {
    let e = restrict(protocol, *event)?;
    // xterm.js が対応しない UTF-8（1005）と urxvt（1015）も、既定の書き方にする
    let format = match encoding {
        MouseEncoding::Sgr | MouseEncoding::SgrPixels => Format::Sgr,
        _ => Format::Normal,
    };
    // ピクセル単位の SGR だけがピクセル（0 から数える）を書く。ほかは 1 から数えたセル
    let (x, y) = if encoding == MouseEncoding::SgrPixels {
        (u64::from(e.x), u64::from(e.y))
    } else {
        (e.col as u64 + 1, e.row as u64 + 1)
    };
    let report = Report {
        button: e.button.code(),
        action: match e.action {
            MouseAction::Press => Action::Press,
            MouseAction::Release => Action::Release,
            MouseAction::Move => Action::Motion,
        },
        modifiers: Modifiers {
            shift: e.shift,
            meta: e.alt,
            control: e.ctrl,
        },
        x,
        y,
    };
    Encoded::report(format, &report)
}

/// 報告の書き方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    /// `CSI M Cb Cx Cy`。値に 32 を足して 1 バイトずつ書く。
    Normal,
    /// `CSI < Pb ; Px ; Py M`（離したときは終わりが `m`）。値を 10 進で書く。
    Sgr,
}

/// 起きたこと。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// 押した（ホイールを回した）。
    Press,
    /// 離した。
    Release,
    /// 動かした。
    Motion,
}

/// 押している修飾キー。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Modifiers {
    /// shift。
    pub shift: bool,
    /// meta（Alt・Option）。
    pub meta: bool,
    /// control。
    pub control: bool,
}

/// 報告 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Report {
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

/// PTY へ送るマウスの報告 1 つ。書き方と値まで決めたもので、[`Encoded::write`] で書く（書くときに失敗しない）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Encoded {
    /// 既定の書き方（`CSI M Cb Cx Cy`）。値は 32 を足した後の 1 バイト。
    Normal {
        /// Cb。
        code: u8,
        /// Cx。
        x: u8,
        /// Cy。
        y: u8,
    },
    /// SGR（`CSI < Pb ; Px ; Py M`、離したときは終わりが `m`）。
    Sgr {
        /// 終わりの字で分けた報告の種類。
        key: Key,
        /// Pb。
        code: u32,
        /// Px。
        x: u64,
        /// Py。
        y: u64,
    },
    /// マウスが窓から出たことの報告（kitty の拡張、`CSI < 163 ; 0 ; 0 M`）。
    ///
    /// ボタンを押していない動き（3 + 32）に、窓から出たビット（128）を足す。位置は仕様で無視されるので 0。
    Leave,
}

impl Encoded {
    /// 報告 1 つを書き方 `format` で表す。既定の書き方で 1 バイトに収まらない値（足して 255 を超える）は `None`。
    fn report(format: Format, report: &Report) -> Option<Encoded> {
        let code = report.code(format);
        match format {
            Format::Sgr => {
                let key = if report.action == Action::Release && !is_wheel(report.button) {
                    Key::SgrMouseRelease
                } else {
                    Key::SgrMousePress
                };
                Some(Encoded::Sgr {
                    key,
                    code,
                    x: report.x,
                    y: report.y,
                })
            }
            Format::Normal => {
                let byte = |v: u64| {
                    v.checked_add(u64::from(MOUSE_OFFSET))
                        .and_then(|v| u8::try_from(v).ok())
                };
                Some(Encoded::Normal {
                    code: byte(u64::from(code))?,
                    x: byte(report.x)?,
                    y: byte(report.y)?,
                })
            }
        }
    }

    /// 報告のバイト列を `out` の後ろに書く。
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        match *self {
            Encoded::Normal { code, x, y } => out.extend_from_slice(&[
                u8::from(C0::Esc),
                C1::Csi.esc_final(),
                Key::Mouse.key().final_byte,
                code,
                x,
                y,
            ]),
            Encoded::Sgr { key, code, x, y } => {
                write_csi(out, key.key(), [u64::from(code), x, y]);
            }
            Encoded::Leave => {
                let code = MOUSE_LEAVE | MOUSE_MOTION | u32::from(Button::Release);
                write_csi(out, Key::SgrMousePress.key(), [u64::from(code), 0, 0]);
            }
        }
    }
}

/// 端末に渡したマウスの報告の記録。同じ位置の動きを続けて報告しないため、最後に報告した動きの印を覚える。
/// 入出力の係の [`crate::Terminal`] が 1 つ持つ。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reporter {
    last_move: Option<MoveKey>,
}

/// 動きの報告の重なりを見分ける印（位置、ボタン、修飾キー）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MoveKey {
    pos: (u64, u64),
    button: MouseButton,
    mods: (bool, bool, bool),
}

impl Reporter {
    /// イベントを、いまのモード（`protocol`・`encoding`）で報告する値（[`Encoded`]）にする。モードが報告しない
    /// イベント（と、書き方で表せない位置）は `None`。位置が前と同じ動きも、続けて報告しない（`None`）。位置は、
    /// ピクセル単位の SGR ではピクセル、ほかではセルで比べる。
    pub(crate) fn report(
        &mut self,
        protocol: MouseProtocol,
        encoding: MouseEncoding,
        event: &MouseEvent,
    ) -> Option<Encoded> {
        let encoded = encoded(protocol, encoding, event)?;
        if event.action == MouseAction::Move {
            let pixels = encoding == MouseEncoding::SgrPixels;
            let key = MoveKey {
                pos: if pixels {
                    (event.x as u64, event.y as u64)
                } else {
                    (event.col as u64, event.row as u64)
                },
                button: event.button,
                mods: (event.shift, event.alt, event.ctrl),
            };
            if self.last_move == Some(key) {
                return None;
            }
            self.last_move = Some(key);
        } else {
            self.last_move = None;
        }
        Some(encoded)
    }

    /// マウスが窓から出たことの報告（kitty の拡張）。ピクセル単位の SGR（`CSI ? 1016 h`）で、すべての動きを報告する
    /// （`CSI ? 1003 h`）ときだけ、報告（[`Encoded::Leave`]）を返す。ほかのモードでは `None`。
    /// 報告したら、覚えた動きを忘れる（戻ってきた最初の動きは、位置が同じでも報告する）。
    pub(crate) fn report_leave(
        &mut self,
        protocol: MouseProtocol,
        encoding: MouseEncoding,
    ) -> Option<Encoded> {
        if protocol != MouseProtocol::Any || encoding != MouseEncoding::SgrPixels {
            return None;
        }
        self.last_move = None;
        Some(Encoded::Leave)
    }

    /// ホイールの操作（`event.button`。`event.action` は見ない）を `count` 回分送るときに、何を送るか
    /// （[`Wheel`]）。扱い方は [`wheel_action`] と同じで、`alt_screen` は代替画面か。報告は押したときの形にする。
    /// 報告を 1 つでも送るなら、覚えた動きを忘れる（[`Reporter::report`] と同じ）。
    pub(crate) fn wheel(
        &mut self,
        protocol: MouseProtocol,
        encoding: MouseEncoding,
        alt_screen: bool,
        event: &MouseEvent,
        count: usize,
    ) -> Wheel {
        let reporting = protocol != MouseProtocol::None;
        match wheel_action(event.button, event.shift, reporting, alt_screen) {
            WheelAction::Report => {
                let mut e = *event;
                e.action = MouseAction::Press;
                let report = if count == 0 {
                    None
                } else {
                    self.report(protocol, encoding, &e)
                };
                Wheel::Report(report, count)
            }
            WheelAction::CursorKeys => match alt_scroll(event.button, count) {
                Some(scroll) => Wheel::AltScroll(scroll),
                None => Wheel::Ignored(WheelAction::None),
            },
            action => Wheel::Ignored(action),
        }
    }
}

/// ホイールのボタン `button`（[`MouseButton::WheelUp`] など）の操作を、端末がどう扱うか。`shift` は Shift を
/// 押しているか、`reporting` はマウスの報告が有効か、`alt_screen` は代替画面か。
///
/// 1. マウスの報告が有効（DECSET 9・1000・1002・1003）なら、上下左右どれも報告する（Shift つきも）。
/// 2. 報告が無効な代替画面では、Shift の無い上下だけを、上下の矢印キーにする（[`alt_scroll`]）。
/// 3. 報告が無効な主画面の上下は、ホストが履歴の表示位置を動かす。
/// 4. ほかは何もしない。
///
/// ピクセルから行・列への換算と端数、一続きの動きの軸の固定、履歴の表示位置はホストが受け持つ。
pub(crate) fn wheel_action(
    button: MouseButton,
    shift: bool,
    reporting: bool,
    alt_screen: bool,
) -> WheelAction {
    if !button.is_wheel() {
        return WheelAction::None;
    }
    if reporting {
        return WheelAction::Report;
    }
    let vertical = matches!(button, MouseButton::WheelUp | MouseButton::WheelDown);
    if !vertical {
        WheelAction::None
    } else if !alt_screen {
        WheelAction::Scrollback
    } else if shift {
        WheelAction::None
    } else {
        WheelAction::CursorKeys
    }
}

/// 代替画面のホイールを送る矢印キーの向き（[`AltScroll`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScrollDir {
    /// 上の矢印キー（[`MouseButton::WheelUp`]）。
    Up,
    /// 下の矢印キー（[`MouseButton::WheelDown`]）。
    Down,
}

/// 報告が無効な代替画面でのホイール（[`WheelAction::CursorKeys`]）が送るもの。向き（`.0`）の矢印キーを、
/// 数（`.1`、1 以上）だけ続けて送る。キーをどの形で書くかは入出力の係（`crate::driver`）が決める。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AltScroll(pub(crate) ScrollDir, pub(crate) usize);

/// ホイールのボタン `button` を `count` 回分、代替画面で送る矢印キー（[`AltScroll`]）にする。上
/// （[`MouseButton::WheelUp`]）は上、ほかは下。`count` が 0 なら何も送らない（`None`）。
fn alt_scroll(button: MouseButton, count: usize) -> Option<AltScroll> {
    if count == 0 {
        return None;
    }
    let dir = if button == MouseButton::WheelUp {
        ScrollDir::Up
    } else {
        ScrollDir::Down
    };
    Some(AltScroll(dir, count))
}

/// ホイールの操作を `count` 回分送った結果（[`Reporter::wheel`]）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wheel {
    /// マウスの報告（[`WheelAction::Report`]）。報告 1 つ（今のモードと書き方で表せなければ `None`）を、
    /// 数（`.1`。0 でもよい）だけ続けて送る。
    Report(Option<Encoded>, usize),
    /// 代替画面の矢印キー（[`WheelAction::CursorKeys`]）。キーのバイト列にするのは入出力の係がする。
    AltScroll(AltScroll),
    /// 何も送らない。扱い（[`WheelAction::Scrollback`]・[`WheelAction::None`]、`count` が 0 の矢印キーは
    /// [`WheelAction::None`]）を返す。
    Ignored(WheelAction),
}

impl Wheel {
    /// 呼ぶ側に返す扱い。
    pub(crate) fn action(self) -> WheelAction {
        match self {
            Wheel::Report(..) => WheelAction::Report,
            Wheel::AltScroll(_) => WheelAction::CursorKeys,
            Wheel::Ignored(action) => action,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MouseAction::*;
    use MouseButton::*;

    fn ev(button: MouseButton, action: MouseAction, col: usize, row: usize) -> MouseEvent {
        MouseEvent::new(button, action, col, row)
    }

    fn enc(p: MouseProtocol, e: MouseEncoding, event: MouseEvent) -> Option<String> {
        encode(p, e, &event).map(|v| v.iter().map(|&b| b as char).collect())
    }

    use MouseEncoding as E;
    use MouseProtocol as P;

    /// 代替画面のホイールは、矢印キーの向きと数だけを返す（キーの書き方は入出力の係が決める）。0 回なら何も送らない。
    #[test]
    fn alt_scroll_returns_the_direction_and_count() {
        assert_eq!(alt_scroll(WheelUp, 0), None);
        assert_eq!(alt_scroll(WheelUp, 2), Some(AltScroll(ScrollDir::Up, 2)));
        assert_eq!(
            alt_scroll(WheelDown, 1),
            Some(AltScroll(ScrollDir::Down, 1))
        );
    }

    #[test]
    fn none_reports_nothing() {
        assert_eq!(enc(P::None, E::Default, ev(Left, Press, 0, 0)), None);
        assert_eq!(enc(P::None, E::Sgr, ev(WheelUp, Press, 0, 0)), None);
    }

    #[test]
    fn default_encoding_is_csi_m_with_offsets() {
        let s = enc(P::Vt200, E::Default, ev(Left, Press, 0, 0)).unwrap();
        assert_eq!(s, "\x1b[M !!");
        let s = enc(P::Vt200, E::Default, ev(Right, Press, 9, 4)).unwrap();
        assert_eq!(s, "\x1b[M\"*%");
        // 離したときはどのボタンでも 3
        let s = enc(P::Vt200, E::Default, ev(Left, Release, 0, 0)).unwrap();
        assert_eq!(s, "\x1b[M#!!");
        let s = enc(P::Vt200, E::Default, ev(Right, Release, 0, 0)).unwrap();
        assert_eq!(s, "\x1b[M#!!");
    }

    #[test]
    fn default_encoding_drops_positions_that_do_not_fit_in_a_byte() {
        // 列 223（1 始まり）が最後に送れる位置
        assert!(enc(P::Vt200, E::Default, ev(Left, Press, 222, 0)).is_some());
        assert_eq!(enc(P::Vt200, E::Default, ev(Left, Press, 223, 0)), None);
        assert_eq!(enc(P::Vt200, E::Default, ev(Left, Press, 0, 223)), None);
        let s = encode(P::Vt200, E::Default, &ev(Left, Press, 222, 222)).unwrap();
        assert_eq!(s, vec![0x1b, b'[', b'M', 32, 255, 255]);
        // SGR は大きな位置も送れる（1 から数えた位置は u32 に収まらなくてもあふれない）
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(Left, Press, 299, 0)).unwrap(),
            "\x1b[<0;300;1M"
        );
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(Left, Press, 4_294_967_295, 0)).unwrap(),
            "\x1b[<0;4294967296;1M"
        );
    }

    #[test]
    fn utf8_and_urxvt_fall_back_to_the_default_encoding() {
        let e = ev(Left, Press, 1, 2);
        let d = enc(P::Vt200, E::Default, e);
        assert_eq!(enc(P::Vt200, E::Utf8, e), d);
        assert_eq!(enc(P::Vt200, E::Urxvt, e), d);
        // 送れる位置も既定の書き方と同じ（1 バイトに収まらない位置は送らない）
        assert_eq!(enc(P::Vt200, E::Utf8, ev(Left, Press, 0, 223)), None);
        assert_eq!(enc(P::Vt200, E::Urxvt, ev(Left, Press, 223, 0)), None);
    }

    #[test]
    fn sgr_encoding_uses_m_for_release_and_keeps_the_button() {
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(Left, Press, 4, 2)).unwrap(),
            "\x1b[<0;5;3M"
        );
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(Left, Release, 4, 2)).unwrap(),
            "\x1b[<0;5;3m"
        );
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(Right, Release, 4, 2)).unwrap(),
            "\x1b[<2;5;3m"
        );
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(Middle, Press, 0, 0)).unwrap(),
            "\x1b[<1;1;1M"
        );
    }

    #[test]
    fn sgr_pixels_reports_pixel_positions() {
        let mut e = ev(Left, Press, 4, 2);
        e.x = 123;
        e.y = 45;
        assert_eq!(enc(P::Vt200, E::SgrPixels, e).unwrap(), "\x1b[<0;123;45M");
        e.action = Release;
        assert_eq!(enc(P::Vt200, E::SgrPixels, e).unwrap(), "\x1b[<0;123;45m");
        // ピクセルは 0 から数え、u32 の最大値もそのまま書く
        let mut e = ev(Left, Press, 7, 9);
        e.x = 0;
        e.y = u32::MAX;
        assert_eq!(
            enc(P::Vt200, E::SgrPixels, e).unwrap(),
            "\x1b[<0;0;4294967295M"
        );
    }

    #[test]
    fn modifiers_are_added_to_the_button_code() {
        let mut e = ev(Left, Press, 0, 0);
        e.shift = true;
        assert_eq!(enc(P::Vt200, E::Sgr, e).unwrap(), "\x1b[<4;1;1M");
        e.alt = true;
        assert_eq!(enc(P::Vt200, E::Sgr, e).unwrap(), "\x1b[<12;1;1M");
        e.ctrl = true;
        assert_eq!(enc(P::Vt200, E::Sgr, e).unwrap(), "\x1b[<28;1;1M");
        // 既定の書き方では 32 を足す
        assert_eq!(encode(P::Vt200, E::Default, &e).unwrap()[3], 28 + 32);
    }

    #[test]
    fn wheel_uses_codes_64_to_67_and_never_a_release() {
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(WheelUp, Press, 0, 0)).unwrap(),
            "\x1b[<64;1;1M"
        );
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(WheelDown, Press, 0, 0)).unwrap(),
            "\x1b[<65;1;1M"
        );
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(WheelLeft, Press, 0, 0)).unwrap(),
            "\x1b[<66;1;1M"
        );
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(WheelRight, Press, 0, 0)).unwrap(),
            "\x1b[<67;1;1M"
        );
        assert_eq!(
            enc(P::Vt200, E::Default, ev(WheelDown, Press, 0, 0)).unwrap(),
            "\x1b[Ma!!"
        );
        // 離しても動かしても、押したときと同じ報告（SGR の終わりも `M`）
        assert_eq!(
            enc(P::Any, E::Sgr, ev(WheelUp, Release, 0, 0)).unwrap(),
            "\x1b[<64;1;1M"
        );
        assert_eq!(
            enc(P::Any, E::Sgr, ev(WheelLeft, Move, 0, 0)).unwrap(),
            "\x1b[<66;1;1M"
        );
        assert_eq!(
            enc(P::Any, E::Default, ev(WheelRight, Release, 0, 0)).unwrap(),
            "\x1b[Mc!!"
        );
    }

    #[test]
    fn x10_reports_only_presses_without_modifiers() {
        let mut e = ev(Left, Press, 1, 1);
        e.ctrl = true;
        e.shift = true;
        assert_eq!(enc(P::X10, E::Default, e).unwrap(), "\x1b[M \"\"");
        assert_eq!(enc(P::X10, E::Default, ev(Left, Release, 1, 1)), None);
        assert_eq!(enc(P::X10, E::Default, ev(Left, Move, 1, 1)), None);
        assert_eq!(enc(P::X10, E::Default, ev(WheelUp, Press, 1, 1)), None);
        assert_eq!(
            enc(P::X10, E::Sgr, ev(Right, Press, 1, 1)).unwrap(),
            "\x1b[<2;2;2M"
        );
    }

    #[test]
    fn vt200_reports_press_release_and_wheel_but_not_motion() {
        let p = P::Vt200;
        assert!(enc(p, E::Sgr, ev(Left, Press, 0, 0)).is_some());
        assert!(enc(p, E::Sgr, ev(Left, Release, 0, 0)).is_some());
        assert!(enc(p, E::Sgr, ev(WheelUp, Press, 0, 0)).is_some());
        assert_eq!(enc(p, E::Sgr, ev(Left, Move, 0, 0)), None);
        assert_eq!(enc(p, E::Sgr, ev(NoButton, Move, 0, 0)), None);
    }

    #[test]
    fn drag_reports_motion_only_while_a_button_is_down() {
        let p = P::Drag;
        assert_eq!(
            enc(p, E::Sgr, ev(Left, Move, 3, 1)).unwrap(),
            "\x1b[<32;4;2M"
        );
        assert_eq!(
            enc(p, E::Sgr, ev(Right, Move, 3, 1)).unwrap(),
            "\x1b[<34;4;2M"
        );
        assert_eq!(enc(p, E::Sgr, ev(NoButton, Move, 3, 1)), None);
        assert!(enc(p, E::Sgr, ev(Left, Press, 0, 0)).is_some());
        assert!(enc(p, E::Sgr, ev(WheelDown, Press, 0, 0)).is_some());
    }

    #[test]
    fn any_reports_all_motion() {
        let p = P::Any;
        assert_eq!(
            enc(p, E::Sgr, ev(NoButton, Move, 3, 1)).unwrap(),
            "\x1b[<35;4;2M"
        );
        assert_eq!(
            enc(p, E::Default, ev(NoButton, Move, 3, 1)).unwrap(),
            "\x1b[MC$\""
        );
        assert!(enc(p, E::Sgr, ev(Left, Move, 3, 1)).is_some());
    }

    #[test]
    fn back_and_forward_buttons_set_bit_128() {
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(Back, Press, 0, 0)).unwrap(),
            "\x1b[<128;1;1M"
        );
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(Forward, Press, 0, 0)).unwrap(),
            "\x1b[<129;1;1M"
        );
        // 離したときは下位の 2 ビットを 3 にし、128 は残す（既定の書き方の Cb は 131、送るバイトは 163）
        for button in [Back, Forward] {
            assert_eq!(
                encode(P::Vt200, E::Default, &ev(button, Release, 0, 0)).unwrap(),
                [0x1b, b'[', b'M', 163, 33, 33]
            );
        }
        // SGR では離してもボタンを残す
        assert_eq!(
            enc(P::Vt200, E::Sgr, ev(Forward, Release, 0, 0)).unwrap(),
            "\x1b[<129;1;1m"
        );
    }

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
            if let Some(encoded) = super::Encoded::report(format, &report) {
                encoded.write(&mut out);
                assert!(!out.is_empty());
            }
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
        super::Encoded::Leave.write(&mut out);
        assert_eq!(out, b"\x1b[<163;0;0M");
    }
}
