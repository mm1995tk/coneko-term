//! モード: 切り替えと保存・復元の命令（SM・RM・DECSET・DECRST・XTSAVE・XTRESTORE・DECKPAM・DECKPNM）の
//! 読み取りと書き出し、その実行（[`apply`]）。DEC のモード（DECSET・DECRST）と ANSI のモード（SM・RM）のうち
//! 画面の外に出ないものの状態（[`Modes`]）と、XTSAVE で保存したモードは端末の状態（[`crate::terminal::modes`]）が持つ。
//!
//! 画面の中のモード（自動折り返し、カーソルの表示と点滅、挿入モード）は
//! [`Screen`](crate::screen::Screen) が持つ。モードの番号の表は、このファイルの後ろの方に置く（「モードの番号の表」）。
//!
//! モードを変えると、カーソルを動かす・保存する・戻すことがある（DECOM、1048・1049）。カーソルの保存は文字集合も
//! 一緒に保存する（DECSC と同じ）。1 つの命令に並べたモードの順に、モードの状態の変化とカーソルの操作が交互に
//! 起きるので、切り替えは続きを持つ [`Switch`] で 1 歩ずつ進め、[`Switch::step`] が返した [`Output`] を [`apply`] が
//! その場でする（端末の状態のモード・保存したモード・画面・文字集合を組み合わせる）。
//!
//! # モードの番号の表
//!
//! モードの番号の表: 名前空間（ANSI・DEC の私用、[`Kind`]）と番号から、モード（[`Mode`]）を引く。
//!
//! 番号の定義は `terminal-control-functions` の `ecma48::Mode`・`dec::Mode`・`dec::PrivateMode`・
//! `xterm::PrivateMode`・`contour::PrivateMode`・`kitty::PrivateMode` を使う。モードの命令（[`Command`]）、
//! 問い合わせ（DECRQM。`report` が返した問い合わせを、入出力の係がこの表（[`mode_status`]）で引く）、画面の復元が、
//! この表でモードを名指しする。
pub use terminal_control_functions::dec::ModeStatus;

use crate::terminal::charsets::Charsets;
use crate::terminal::modes::Modes;
use crate::terminal::modes::SavedModes;
use crate::terminal::screen::{Motion, PerScreen, Screen};
use terminal_control_functions::xterm::{MouseEncoding, MouseProtocol};

use crate::vt::parser::{Params, ParamsIter};
use crate::vt::sequence::{single_intermediate, write_csi};
use terminal_control_functions::dec::{self, EscFinal};
use terminal_control_functions::ecma48::{self, CsiKey};
use terminal_control_functions::{contour, kitty, xterm};

/// モードの命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command<'a> {
    /// SM（`CSI Pm h`）・DECSET（`CSI ? Pm h`）。並べたモードを立てる。
    Set(ModeList<'a>),
    /// RM（`CSI Pm l`）・DECRST（`CSI ? Pm l`）。並べたモードを下ろす。
    Reset(ModeList<'a>),
    /// XTSAVE（`CSI ? Pm s`）。DEC の私用のモードを保存する。
    Save(Selection<'a>),
    /// XTRESTORE（`CSI ? Pm r`）。保存した DEC の私用のモードを戻す。
    Restore(Selection<'a>),
    /// DECKPAM（`ESC =`）・DECKPNM（`ESC >`）。キーパッドの形を選ぶ。
    Keypad(Keypad),
}

/// XTSAVE・XTRESTORE の対象。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection<'a> {
    /// 番号が無い（kitty の拡張。どのモードかは、実行（`apply`）が決める）。
    All,
    /// 並べたモード。
    Listed(ModeList<'a>),
}

/// キーパッドの形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keypad {
    /// DECKPAM（`ESC =`）。アプリケーションの形。
    Application,
    /// DECKPNM（`ESC >`）。数字の形。
    Numeric,
}

/// 並べたモード。`for` で [`Mode`] を 1 つずつ読む（確保しない）。各パラメーターの最初の値を番号にし、
/// サブパラメーターは使わない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeList<'a> {
    kind: Kind,
    params: &'a Params,
}

impl<'a> ModeList<'a> {
    /// 名前空間。
    #[cfg(test)]
    pub fn kind(self) -> Kind {
        self.kind
    }

    /// 書かれたままのパラメーター（元の構文に戻すため）。
    #[cfg(test)]
    pub fn params(self) -> &'a Params {
        self.params
    }
}

impl<'a> IntoIterator for ModeList<'a> {
    type Item = Mode;
    type IntoIter = ModeListIter<'a>;

    fn into_iter(self) -> ModeListIter<'a> {
        ModeListIter {
            kind: self.kind,
            params: self.params.iter(),
        }
    }
}

/// [`ModeList`] のイテレーター。
#[derive(Clone)]
pub struct ModeListIter<'a> {
    kind: Kind,
    params: ParamsIter<'a>,
}

impl Iterator for ModeListIter<'_> {
    type Item = Mode;

    fn next(&mut self) -> Option<Mode> {
        let p = self.params.next()?;
        Some(Mode::from_number(self.kind, p[0]))
    }
}

/// CSI をモードの命令にする。そうでなければ `None`。中間バイトが 2 つ以上なら `None`。
#[inline]
pub(crate) fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    let modes = |kind| ModeList { kind, params };
    let selection = || {
        if params.is_empty() {
            Selection::All
        } else {
            Selection::Listed(modes(Kind::Private))
        }
    };
    if let Some(function) = ecma48::ControlSequence::from_key(key) {
        return match function {
            ecma48::ControlSequence::Sm => Some(Command::Set(modes(Kind::Ansi))),
            ecma48::ControlSequence::Rm => Some(Command::Reset(modes(Kind::Ansi))),
            _ => None,
        };
    }
    if let Some(function) = dec::ControlSequence::from_key(key) {
        return match function {
            dec::ControlSequence::Decset => Some(Command::Set(modes(Kind::Private))),
            dec::ControlSequence::Decrst => Some(Command::Reset(modes(Kind::Private))),
            _ => None,
        };
    }
    match xterm::ControlSequence::from_key(key)? {
        xterm::ControlSequence::Xtsave => Some(Command::Save(selection())),
        xterm::ControlSequence::Xtrestore => Some(Command::Restore(selection())),
        _ => None,
    }
}

/// ESC シーケンスをモードの命令にする（DECKPAM・DECKPNM）。そうでなければ `None`。
#[inline]
pub(crate) fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command<'static>> {
    if !intermediates.is_empty() {
        return None;
    }
    match EscFinal::try_from(final_byte).ok()? {
        EscFinal::Deckpam => Some(Command::Keypad(Keypad::Application)),
        EscFinal::Deckpnm => Some(Command::Keypad(Keypad::Numeric)),
        _ => None,
    }
}

/// モードを立てる（`on`）か下ろす。DEC の私用のモードは `CSI ? n h`・`CSI ? n l`、ANSI のモードは
/// `CSI n h`・`CSI n l`。
pub(crate) fn write_mode(out: &mut Vec<u8>, mode: Mode, on: bool) {
    let key = match (mode.kind(), on) {
        (Kind::Ansi, true) => ecma48::ControlSequence::Sm.key(),
        (Kind::Ansi, false) => ecma48::ControlSequence::Rm.key(),
        (Kind::Private, true) => dec::ControlSequence::Decset.key(),
        (Kind::Private, false) => dec::ControlSequence::Decrst.key(),
    };
    write_csi(out, key, [u64::from(mode.number())]);
}

// ---- モードの切り替えと保存・復元の実行 ----
//
// モードを変えたときに何が起きるか（画面の切り替えと、`apply` が続けてするカーソルの操作）と、番号の無い XTSAVE で
// 保存するモードを決める。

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

/// モードを変えたときに、続けてすること（カーソルの操作）。[`Switch::step`] が 1 つずつ返し、[`apply`] がする。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Output {
    /// DECOM（6）を変えた。カーソルを左上へ（原点モードではスクロール範囲の左上）。
    Home,
    /// 1048・1049 を立てた。カーソルと文字集合を保存する（DECSC と同じ）。
    Save,
    /// 1048・1049 を下ろした。カーソルと文字集合を戻す（DECRC と同じ）。
    Restore,
}

/// SM・RM・DECSET・DECRST・XTSAVE・XTRESTORE・DECKPAM・DECKPNM。保存（XTSAVE）とキーパッドの形はその場で済ませ、
/// 復元（XTRESTORE）は戻すモードを先に決める（今の状態で決めるので、変える前に読む）。モードの切り替えは、並べた
/// モードの順に、切り替え（[`Switch::step`]）が返したカーソルの操作と交互に進める。カーソルの保存と復元は DECSC・
/// DECRC と同じに、カーソルに付く文字集合（`charsets`）も画面ごと（`saved_charsets`）に保存して戻す。
pub(crate) fn apply(
    modes: &mut Modes,
    saved: &mut SavedModes,
    screen: &mut Screen,
    charsets: &mut Charsets,
    saved_charsets: &mut PerScreen<Charsets>,
    command: Command<'_>,
) {
    let mut switch = start(modes, saved, screen, command);
    while let Some(out) = switch.step(modes, screen) {
        match out {
            Output::Home => screen.move_cursor(Motion::Position { y: 0, x: 0 }, modes.origin),
            Output::Save => {
                screen.save_cursor();
                *saved_charsets.get_mut(screen.is_alt_screen()) = *charsets;
            }
            Output::Restore => {
                screen.restore_cursor();
                screen.restrict_cursor_to_region(modes.origin);
                *charsets = match screen.saved_cursor() {
                    Some(_) => *saved_charsets.get(screen.is_alt_screen()),
                    None => Charsets::default(),
                };
            }
        }
    }
}

/// 命令を始める（[`apply`] の前半）。画面とモードは読むだけ、保存したモード（`saved`）は書く。
fn start<'a>(
    modes: &mut Modes,
    saved: &mut SavedModes,
    screen: &Screen,
    command: Command<'a>,
) -> Switch<'a> {
    let rest = match command {
        Command::Set(list) => Rest::Listed {
            modes: list.into_iter(),
            on: true,
        },
        Command::Reset(list) => Rest::Listed {
            modes: list.into_iter(),
            on: false,
        },
        Command::Save(selection) => {
            save_modes(modes, saved, screen, selection);
            Rest::Done
        }
        Command::Restore(selection) => {
            Rest::Restored(modes_to_restore(modes, saved, screen, selection).into_iter())
        }
        Command::Keypad(keypad) => {
            modes.application_keypad = keypad == Keypad::Application;
            Rest::Done
        }
    };
    Switch {
        rest,
        then_alt_screen: false,
    }
}

/// モードの命令の続き（`start` が返す）。[`Switch::step`] を `None` まで呼ぶ。
struct Switch<'a> {
    rest: Rest<'a>,
    /// 次の歩みの初めに代替画面へ移る（1049 を立てたとき、カーソルの保存のあとで移る）。
    then_alt_screen: bool,
}

/// まだ変えていないモード。
enum Rest<'a> {
    /// SM・RM・DECSET・DECRST で並べたモード。`on` なら立てる。
    Listed { modes: ModeListIter<'a>, on: bool },
    /// XTRESTORE で戻すモードと、立てるか。
    Restored(std::vec::IntoIter<(PrivateMode, bool)>),
    /// 残りは無い。
    Done,
}

impl Switch<'_> {
    /// 続けてすること（[`Output`]）が出るまでモードを変え、それを返す。残りが無ければ `None`。返したことは、次に
    /// 呼ぶ前にすること（後ろのモードの切り替えが、その結果のカーソルを見る）。
    fn step(&mut self, modes: &mut Modes, screen: &mut Screen) -> Option<Output> {
        if std::mem::take(&mut self.then_alt_screen) {
            switch_screen(screen, true);
        }
        loop {
            let (mode, on) = match &mut self.rest {
                Rest::Listed { modes, on } => (modes.next()?, *on),
                Rest::Restored(list) => {
                    let (m, on) = list.next()?;
                    (Mode::Private(m), on)
                }
                Rest::Done => return None,
            };
            if let Some(out) = set_mode(modes, screen, mode, on, &mut self.then_alt_screen) {
                return Some(out);
            }
        }
    }
}

/// モードを立てる・下ろす。知らないモードは何もしない。続けてすること（[`Output`]）があれば返す。1049 を立てて
/// 代替画面へ移るときは、カーソルの保存を返し、移ることは `then_alt_screen` に残す（保存のあとで移る）。
fn set_mode(
    modes: &mut Modes,
    screen: &mut Screen,
    mode: Mode,
    on: bool,
    then_alt_screen: &mut bool,
) -> Option<Output> {
    let m = match mode {
        Mode::Ansi(AnsiMode::Insert) => {
            screen.insert_mode = on;
            return None;
        }
        Mode::Ansi(AnsiMode::LinefeedNewline) => {
            modes.linefeed_newline = on;
            return None;
        }
        Mode::Ansi(AnsiMode::Other(_)) => return None,
        Mode::Private(m) => m,
    };
    match m {
        PrivateMode::CursorKeys => modes.application_cursor_keys = on,
        PrivateMode::Origin => {
            modes.origin = on;
            return Some(Output::Home);
        }
        PrivateMode::AutoWrap => screen.wraparound = on,
        PrivateMode::X10Mouse => modes.set_mouse_protocol(MouseProtocol::X10, on),
        PrivateMode::BlinkingCursor => screen.cursor_blinking = on,
        PrivateMode::CursorVisible => screen.cursor_visible = on,
        PrivateMode::ReverseWraparound => modes.reverse_wraparound = on,
        PrivateMode::AlternateScreen | PrivateMode::AlternateScreenClear => {
            switch_screen(screen, on)
        }
        PrivateMode::SaveCursor => {
            return Some(if on { Output::Save } else { Output::Restore });
        }
        PrivateMode::AlternateScreenSaveCursor => {
            if on {
                if !screen.is_alt_screen() {
                    *then_alt_screen = true;
                    return Some(Output::Save);
                }
                switch_screen(screen, true);
            } else if screen.is_alt_screen() {
                switch_screen(screen, false);
                return Some(Output::Restore);
            }
        }
        PrivateMode::Keypad => modes.application_keypad = on,
        PrivateMode::NormalMouse => modes.set_mouse_protocol(MouseProtocol::Vt200, on),
        PrivateMode::ButtonEventMouse => modes.set_mouse_protocol(MouseProtocol::Drag, on),
        PrivateMode::AnyEventMouse => modes.set_mouse_protocol(MouseProtocol::Any, on),
        PrivateMode::FocusEvent => modes.send_focus = on,
        PrivateMode::Utf8Mouse => modes.set_mouse_encoding(MouseEncoding::Utf8, on),
        PrivateMode::SgrMouse => modes.set_mouse_encoding(MouseEncoding::Sgr, on),
        PrivateMode::UrxvtMouse => modes.set_mouse_encoding(MouseEncoding::Urxvt, on),
        PrivateMode::SgrPixelsMouse => modes.set_mouse_encoding(MouseEncoding::SgrPixels, on),
        PrivateMode::BracketedPaste => modes.bracketed_paste = on,
        PrivateMode::SynchronizedOutput => modes.synchronized_output = on,
        PrivateMode::ClipboardPasteEvents => modes.clipboard_paste_events = on,
        PrivateMode::Other(_) => {}
    }
    None
}

/// 主画面と代替画面を切り替える。カーソルの位置は引き継ぐ（xterm.js と同じ）。
fn switch_screen(screen: &mut Screen, alt: bool) {
    if screen.is_alt_screen() == alt {
        return;
    }
    let c = screen.cursor();
    if alt {
        screen.enter_alt_screen();
    } else {
        screen.leave_alt_screen();
    }
    screen.set_cursor(c.x, c.y);
}

/// XTSAVE。番号を並べたら、そのモードを保存する。kitty の拡張で、番号が無いときは副作用の無いモードを
/// すべて保存する。保存は 1 つのモードに 1 つで、保存し直すと置き換わる。画面を切り替えるモードと、
/// 知らないモードは無視する。
fn save_modes(modes: &Modes, saved: &mut SavedModes, screen: &Screen, selection: Selection<'_>) {
    let list: Vec<PrivateMode> = match selection {
        Selection::All => SIDE_EFFECT_FREE_MODES.to_vec(),
        Selection::Listed(modes) => modes.into_iter().filter_map(private).collect(),
    };
    for m in list {
        if switches_screen(m) {
            continue;
        }
        // 復元の順（番号の小さい順）を保つため、番号をキーにする
        match mode_status(screen, modes, Mode::Private(m)) {
            ModeStatus::Set => saved.insert(m.number(), true),
            ModeStatus::Reset => saved.insert(m.number(), false),
            ModeStatus::NotRecognized
            | ModeStatus::PermanentlySet
            | ModeStatus::PermanentlyReset => continue,
        };
    }
}

/// XTRESTORE で戻すモードと、立てるか。番号を並べたら、保存してあるそのモード。kitty の拡張で、番号が無いときは
/// 保存してあるモードすべて。保存していないモードと、今の状態が保存したものと同じモードは入れない。マウスの
/// 報告の種類は互いに打ち消し合うので、下ろすものを先に、立てるものを後に並べる。
fn modes_to_restore(
    modes: &Modes,
    saved: &SavedModes,
    screen: &Screen,
    selection: Selection<'_>,
) -> Vec<(PrivateMode, bool)> {
    let list: Vec<u32> = match selection {
        Selection::All => saved.numbers().collect(),
        Selection::Listed(modes) => modes.into_iter().map(Mode::number).collect(),
    };
    let mut wanted: Vec<(PrivateMode, bool)> = list
        .into_iter()
        .filter_map(|n| saved.get(n).map(|on| (PrivateMode::from_number(n), on)))
        .filter(|&(m, on)| {
            mode_status(screen, modes, Mode::Private(m))
                != if on {
                    ModeStatus::Set
                } else {
                    ModeStatus::Reset
                }
        })
        .collect();
    // 並べ替えは安定なので、下ろすもの・立てるものの中の順は変わらない
    wanted.sort_by_key(|&(_, on)| on);
    wanted
}

/// モードの状態（DECRQM の返答と XTSAVE が使う）。知らないモードと、状態ではない 1048 は
/// [`ModeStatus::NotRecognized`]。画面とモードは読むだけ。
pub(crate) fn mode_status(screen: &Screen, m: &Modes, mode: Mode) -> ModeStatus {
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

/// モードの名前空間。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// ANSI のモード（SM・RM の番号）。
    Ansi,
    /// DEC の私用のモード（`?` の付いた番号）。
    Private,
}

/// モード 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// ANSI のモード。
    Ansi(AnsiMode),
    /// DEC の私用のモード。
    Private(PrivateMode),
}

/// ANSI のモード。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnsiMode {
    /// IRM（4、ECMA-48）。挿入。
    Insert,
    /// LNM（20、DEC）。LF・VT・FF で左端にも戻る。
    LinefeedNewline,
    /// 定義に無い番号。そのままの数を持つ。
    Other(u32),
}

/// DEC の私用のモード。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PrivateMode {
    /// DECCKM（1、DEC）。
    CursorKeys,
    /// DECOM（6、DEC）。
    Origin,
    /// DECAWM（7、DEC）。
    AutoWrap,
    /// DECTCEM（25、DEC）。
    CursorVisible,
    /// DECNKM（66、DEC）。
    Keypad,
    /// 9（xterm）。押したときだけマウスを報告する。
    X10Mouse,
    /// 12（xterm）。カーソルを点滅させる。
    BlinkingCursor,
    /// 45（xterm）。逆向きの折り返し。
    ReverseWraparound,
    /// 47（xterm）。代替画面。
    AlternateScreen,
    /// 1000（xterm）。押したときと離したときにマウスを報告する。
    NormalMouse,
    /// 1002（xterm）。押したままの動きも報告する。
    ButtonEventMouse,
    /// 1003（xterm）。すべての動きを報告する。
    AnyEventMouse,
    /// 1004（xterm）。フォーカスの出入りを報告する。
    FocusEvent,
    /// 1005（xterm）。マウスの報告を UTF-8 で書く。
    Utf8Mouse,
    /// 1006（xterm）。マウスの報告を SGR の形で書く。
    SgrMouse,
    /// 1015（xterm）。マウスの報告を urxvt の形で書く。
    UrxvtMouse,
    /// 1016（xterm）。マウスの報告をピクセル単位の SGR の形で書く。
    SgrPixelsMouse,
    /// 1047（xterm）。代替画面（戻るときに消す）。
    AlternateScreenClear,
    /// 1048（xterm）。カーソルを保存する（下ろすと戻す）。
    SaveCursor,
    /// 1049（xterm）。カーソルを保存して、消した代替画面に移る。
    AlternateScreenSaveCursor,
    /// 2004（xterm）。貼り付けを括る。
    BracketedPaste,
    /// 2026（Contour）。出力を同期する。
    SynchronizedOutput,
    /// 5522（kitty）。クリップボードの貼り付けをイベントとして受ける。
    ClipboardPasteEvents,
    /// 定義に無い番号。そのままの数を持つ。
    Other(u32),
}

impl Mode {
    /// 名前空間と番号に当たるモード。定義に無い番号は `Other`。
    pub fn from_number(kind: Kind, number: u32) -> Mode {
        match kind {
            Kind::Ansi => Mode::Ansi(AnsiMode::from_number(number)),
            Kind::Private => Mode::Private(PrivateMode::from_number(number)),
        }
    }

    /// 名前空間。
    pub fn kind(self) -> Kind {
        match self {
            Mode::Ansi(_) => Kind::Ansi,
            Mode::Private(_) => Kind::Private,
        }
    }

    /// 番号。
    pub fn number(self) -> u32 {
        match self {
            Mode::Ansi(m) => m.number(),
            Mode::Private(m) => m.number(),
        }
    }
}

impl AnsiMode {
    /// 番号に当たるモード。定義に無い番号は `Other`。
    pub fn from_number(number: u32) -> AnsiMode {
        match ecma48::Mode::try_from(number) {
            Ok(ecma48::Mode::Irm) => AnsiMode::Insert,
            Err(number) => match dec::Mode::try_from(number) {
                Ok(dec::Mode::Lnm) => AnsiMode::LinefeedNewline,
                Err(number) => AnsiMode::Other(number),
            },
        }
    }

    /// 番号。
    pub fn number(self) -> u32 {
        match self {
            AnsiMode::Insert => u32::from(ecma48::Mode::Irm),
            AnsiMode::LinefeedNewline => u32::from(dec::Mode::Lnm),
            AnsiMode::Other(n) => n,
        }
    }
}

impl PrivateMode {
    /// 番号に当たるモード。定義に無い番号は `Other`。
    pub fn from_number(number: u32) -> PrivateMode {
        use PrivateMode as M;
        if let Ok(m) = dec::PrivateMode::try_from(number) {
            return match m {
                dec::PrivateMode::Decckm => M::CursorKeys,
                dec::PrivateMode::Decom => M::Origin,
                dec::PrivateMode::Decawm => M::AutoWrap,
                dec::PrivateMode::Dectcem => M::CursorVisible,
                dec::PrivateMode::Decnkm => M::Keypad,
            };
        }
        if let Ok(m) = xterm::PrivateMode::try_from(number) {
            use xterm::PrivateMode as X;
            return match m {
                X::X10Mouse => M::X10Mouse,
                X::BlinkingCursor => M::BlinkingCursor,
                X::ReverseWraparound => M::ReverseWraparound,
                X::AlternateScreen => M::AlternateScreen,
                X::NormalMouse => M::NormalMouse,
                X::ButtonEventMouse => M::ButtonEventMouse,
                X::AnyEventMouse => M::AnyEventMouse,
                X::FocusEvent => M::FocusEvent,
                X::Utf8Mouse => M::Utf8Mouse,
                X::SgrMouse => M::SgrMouse,
                X::UrxvtMouse => M::UrxvtMouse,
                X::SgrPixelsMouse => M::SgrPixelsMouse,
                X::AlternateScreenClear => M::AlternateScreenClear,
                X::SaveCursor => M::SaveCursor,
                X::AlternateScreenSaveCursor => M::AlternateScreenSaveCursor,
                X::BracketedPaste => M::BracketedPaste,
            };
        }
        match contour::PrivateMode::try_from(number) {
            Ok(contour::PrivateMode::SynchronizedOutput) => M::SynchronizedOutput,
            Err(number) => match kitty::PrivateMode::try_from(number) {
                Ok(kitty::PrivateMode::ClipboardPasteEvents) => M::ClipboardPasteEvents,
                Err(number) => M::Other(number),
            },
        }
    }

    /// 番号。
    pub fn number(self) -> u32 {
        use xterm::PrivateMode as X;
        use PrivateMode as M;
        match self {
            M::CursorKeys => u32::from(dec::PrivateMode::Decckm),
            M::Origin => u32::from(dec::PrivateMode::Decom),
            M::AutoWrap => u32::from(dec::PrivateMode::Decawm),
            M::CursorVisible => u32::from(dec::PrivateMode::Dectcem),
            M::Keypad => u32::from(dec::PrivateMode::Decnkm),
            M::X10Mouse => u32::from(X::X10Mouse),
            M::BlinkingCursor => u32::from(X::BlinkingCursor),
            M::ReverseWraparound => u32::from(X::ReverseWraparound),
            M::AlternateScreen => u32::from(X::AlternateScreen),
            M::NormalMouse => u32::from(X::NormalMouse),
            M::ButtonEventMouse => u32::from(X::ButtonEventMouse),
            M::AnyEventMouse => u32::from(X::AnyEventMouse),
            M::FocusEvent => u32::from(X::FocusEvent),
            M::Utf8Mouse => u32::from(X::Utf8Mouse),
            M::SgrMouse => u32::from(X::SgrMouse),
            M::UrxvtMouse => u32::from(X::UrxvtMouse),
            M::SgrPixelsMouse => u32::from(X::SgrPixelsMouse),
            M::AlternateScreenClear => u32::from(X::AlternateScreenClear),
            M::SaveCursor => u32::from(X::SaveCursor),
            M::AlternateScreenSaveCursor => u32::from(X::AlternateScreenSaveCursor),
            M::BracketedPaste => u32::from(X::BracketedPaste),
            M::SynchronizedOutput => u32::from(contour::PrivateMode::SynchronizedOutput),
            M::ClipboardPasteEvents => u32::from(kitty::PrivateMode::ClipboardPasteEvents),
            M::Other(n) => n,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        from_csi, from_esc, AnsiMode, Command, Keypad, Kind, Mode, PrivateMode, Selection,
    };
    use crate::vt::parser::{read_csi, read_each, Sequence};
    use crate::vt::sequence::bytes;

    /// モードの命令（モードの並びは読んだもの。`None` は番号の無い XTSAVE・XTRESTORE）。
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Op {
        Set(Kind, Vec<Mode>),
        Reset(Kind, Vec<Mode>),
        Save(Option<Vec<Mode>>),
        Restore(Option<Vec<Mode>>),
        Keypad(Keypad),
    }

    /// 読んだ命令と引数。モードの命令でなければ `None`。
    type Read = Option<(Op, Vec<Vec<u32>>)>;

    fn op(c: Command<'_>) -> (Op, Vec<Vec<u32>>) {
        let selection = |s: Selection<'_>| match s {
            Selection::All => (None, vec![]),
            Selection::Listed(m) => (Some(m.into_iter().collect()), m.params().to_groups()),
        };
        match c {
            Command::Set(m) => (
                Op::Set(m.kind(), m.into_iter().collect()),
                m.params().to_groups(),
            ),
            Command::Reset(m) => (
                Op::Reset(m.kind(), m.into_iter().collect()),
                m.params().to_groups(),
            ),
            Command::Save(s) => {
                let (modes, params) = selection(s);
                (Op::Save(modes), params)
            }
            Command::Restore(s) => {
                let (modes, params) = selection(s);
                (Op::Restore(modes), params)
            }
            Command::Keypad(k) => (Op::Keypad(k), vec![]),
        }
    }

    /// パーサーが分けたもの 1 つずつを、モードの命令として読む。
    fn read(bytes: &[u8]) -> Vec<Read> {
        read_each(bytes, |s| match s {
            Sequence::Esc {
                intermediates,
                final_byte,
            } => from_esc(intermediates, final_byte).map(op),
            Sequence::Csi {
                params,
                intermediates,
                marker,
                action,
            } => from_csi(params, intermediates, marker, action).map(op),
            other => panic!("{other:?}"),
        })
    }

    fn ps(groups: &[&[u32]]) -> Vec<Vec<u32>> {
        groups.iter().map(|g| g.to_vec()).collect()
    }

    /// 印の有無でモードの保存・復元とカーソル保存・スクロール領域設定を区別し、未知のモード番号も維持する。
    #[test]
    fn mode_commands() {
        use PrivateMode as P;
        assert_eq!(
            read(b"\x1b[?1;25:1;9999h\x1b[4;20;25l\x1b[?s\x1b[?1000;1049r\x1b=\x1b>"),
            [
                Some((
                    Op::Set(
                        Kind::Private,
                        vec![
                            Mode::Private(P::CursorKeys),
                            Mode::Private(P::CursorVisible),
                            Mode::Private(P::Other(9999)),
                        ]
                    ),
                    ps(&[&[1], &[25, 1], &[9999]]),
                )),
                Some((
                    Op::Reset(
                        Kind::Ansi,
                        vec![
                            Mode::Ansi(AnsiMode::Insert),
                            Mode::Ansi(AnsiMode::LinefeedNewline),
                            Mode::Ansi(AnsiMode::Other(25)),
                        ]
                    ),
                    ps(&[&[4], &[20], &[25]]),
                )),
                Some((Op::Save(None), vec![])),
                Some((
                    Op::Restore(Some(vec![
                        Mode::Private(P::NormalMouse),
                        Mode::Private(P::AlternateScreenSaveCursor),
                    ])),
                    ps(&[&[1000], &[1049]]),
                )),
                Some((Op::Keypad(Keypad::Application), vec![])),
                Some((Op::Keypad(Keypad::Numeric), vec![])),
            ]
        );
        // 印・中間バイトの違うもの、印の無い s と r（SCOSC・DECSTBM は、型を割り当てた別の機能）、中間バイト付きの ESC
        assert_eq!(
            read(b"\x1b[>1h\x1b[?1!h\x1b[?1$h\x1b[s\x1b[r\x1b[>s\x1b#="),
            [None, None, None, None, None, None, None]
        );
    }

    /// ANSI と私用モードの区別、モード番号、設定と解除の向きが保たれる。
    #[test]
    fn modes() {
        let cases: [(Mode, bool, &[u8]); 5] = [
            (Mode::Private(PrivateMode::CursorKeys), true, b"\x1b[?1h"),
            (
                Mode::Private(PrivateMode::ClipboardPasteEvents),
                false,
                b"\x1b[?5522l",
            ),
            (
                Mode::Private(PrivateMode::AlternateScreenClear),
                true,
                b"\x1b[?1047h",
            ),
            (Mode::Ansi(AnsiMode::Insert), true, b"\x1b[4h"),
            (Mode::Ansi(AnsiMode::LinefeedNewline), false, b"\x1b[20l"),
        ];
        for (mode, on, want) in cases {
            let b = bytes(|o| super::write_mode(o, mode, on));
            assert_eq!(b, want, "{mode:?}");
            let read = read_csi(&b, |p, i, m, a| match from_csi(p, i, m, a) {
                Some(Command::Set(m)) if on => m.into_iter().collect::<Vec<_>>(),
                Some(Command::Reset(m)) if !on => m.into_iter().collect(),
                other => panic!("想定外の命令: {other:?}"),
            });
            assert_eq!(read, [vec![mode]]);
        }
    }

    /// モードの番号の表。番号はリテラルで書く（規格の値を誤って変えたら見つけられるように）。
    #[test]
    fn mode_numbers() {
        use PrivateMode as P;
        let private = [
            (1, P::CursorKeys),
            (6, P::Origin),
            (7, P::AutoWrap),
            (9, P::X10Mouse),
            (12, P::BlinkingCursor),
            (25, P::CursorVisible),
            (45, P::ReverseWraparound),
            (47, P::AlternateScreen),
            (66, P::Keypad),
            (1000, P::NormalMouse),
            (1002, P::ButtonEventMouse),
            (1003, P::AnyEventMouse),
            (1004, P::FocusEvent),
            (1005, P::Utf8Mouse),
            (1006, P::SgrMouse),
            (1015, P::UrxvtMouse),
            (1016, P::SgrPixelsMouse),
            (1047, P::AlternateScreenClear),
            (1048, P::SaveCursor),
            (1049, P::AlternateScreenSaveCursor),
            (2004, P::BracketedPaste),
            (2026, P::SynchronizedOutput),
            (5522, P::ClipboardPasteEvents),
        ];
        for (n, m) in private {
            assert_eq!(P::from_number(n), m, "{n}");
            assert_eq!(m.number(), n, "{m:?}");
            assert_eq!(Mode::from_number(Kind::Private, n), Mode::Private(m));
        }
        for (n, m) in [(4, AnsiMode::Insert), (20, AnsiMode::LinefeedNewline)] {
            assert_eq!(AnsiMode::from_number(n), m);
            assert_eq!(m.number(), n);
        }
        for n in [0, 2, 4, 20, 1001, 4294967295] {
            assert_eq!(P::from_number(n), P::Other(n));
            assert_eq!(P::Other(n).number(), n);
        }
        for n in [0, 1, 25, 4294967295] {
            assert_eq!(AnsiMode::from_number(n), AnsiMode::Other(n));
        }
    }
}
