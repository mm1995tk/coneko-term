//! モードの切り替えと保存・復元の命令（SM・RM・DECSET・DECRST・XTSAVE・XTRESTORE・DECKPAM・DECKPNM）と、
//! モードの番号の表（[`Mode`]）。
//!
//! 番号の定義は `terminal-control-functions` の `ecma48::Mode`・`dec::Mode`・`dec::PrivateMode`・
//! `xterm::PrivateMode`・`contour::PrivateMode`・`kitty::PrivateMode` を使う。モードを変えたときに何が
//! 起きるか（画面の切り替え・カーソルの保存など）と、番号の無い XTSAVE で保存するモードは端末本体が決める。

pub use terminal_control_functions::dec::ModeStatus;

use crate::vt::parser::{Params, ParamsIter};
use crate::vt::sequence::{single_intermediate, write_csi};
use terminal_control_functions::dec::{self, EscFinal};
use terminal_control_functions::ecma48::{self, CsiKey};
use terminal_control_functions::{contour, kitty, xterm};

/// モードの命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command<'a> {
    /// SM（`CSI Pm h`）・DECSET（`CSI ? Pm h`）。並べたモードを立てる。
    Set(Modes<'a>),
    /// RM（`CSI Pm l`）・DECRST（`CSI ? Pm l`）。並べたモードを下ろす。
    Reset(Modes<'a>),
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
    /// 番号が無い（kitty の拡張。どのモードかは端末本体が決める）。
    All,
    /// 並べたモード。
    Listed(Modes<'a>),
}

/// キーパッドの形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keypad {
    /// DECKPAM（`ESC =`）。アプリケーションの形。
    Application,
    /// DECKPNM（`ESC >`）。数字の形。
    Numeric,
}

/// モードの名前空間。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// ANSI のモード（SM・RM の番号）。
    Ansi,
    /// DEC の私用のモード（`?` の付いた番号）。
    Private,
}

/// 並べたモード。`for` で [`Mode`] を 1 つずつ読む（確保しない）。各パラメーターの最初の値を番号にし、
/// サブパラメーターは使わない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modes<'a> {
    kind: Kind,
    params: &'a Params,
}

impl<'a> Modes<'a> {
    /// 名前空間。
    pub fn kind(self) -> Kind {
        self.kind
    }

    /// 書かれたままのパラメーター（元の構文に戻すため）。
    pub fn params(self) -> &'a Params {
        self.params
    }
}

impl<'a> IntoIterator for Modes<'a> {
    type Item = Mode;
    type IntoIter = ModesIter<'a>;

    fn into_iter(self) -> ModesIter<'a> {
        ModesIter {
            kind: self.kind,
            params: self.params.iter(),
        }
    }
}

/// [`Modes`] のイテレーター。
#[derive(Clone)]
pub struct ModesIter<'a> {
    kind: Kind,
    params: ParamsIter<'a>,
}

impl Iterator for ModesIter<'_> {
    type Item = Mode;

    fn next(&mut self) -> Option<Mode> {
        let p = self.params.next()?;
        Some(Mode::from_number(self.kind, p[0]))
    }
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

impl Command<'_> {
    /// CSI の形のキー（印・中間バイト・終端バイト）。ESC の形（[`Command::Keypad`]）は `None`。
    pub const fn csi_key(self) -> Option<CsiKey> {
        Some(match self {
            Command::Set(Modes {
                kind: Kind::Ansi, ..
            }) => ecma48::ControlSequence::Sm.key(),
            Command::Set(Modes {
                kind: Kind::Private,
                ..
            }) => dec::ControlSequence::Decset.key(),
            Command::Reset(Modes {
                kind: Kind::Ansi, ..
            }) => ecma48::ControlSequence::Rm.key(),
            Command::Reset(Modes {
                kind: Kind::Private,
                ..
            }) => dec::ControlSequence::Decrst.key(),
            Command::Save(_) => xterm::ControlSequence::Xtsave.key(),
            Command::Restore(_) => xterm::ControlSequence::Xtrestore.key(),
            Command::Keypad(_) => return None,
        })
    }
}

impl Keypad {
    /// ESC の形の終端バイト。
    pub const fn final_byte(self) -> u8 {
        match self {
            Keypad::Application => EscFinal::Deckpam as u8,
            Keypad::Numeric => EscFinal::Deckpnm as u8,
        }
    }
}

/// CSI をモードの命令にする。そうでなければ `None`。中間バイトが 2 つ以上なら `None`。
#[inline]
pub fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    let modes = |kind| Modes { kind, params };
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
pub fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command<'static>> {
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
pub fn write_mode(out: &mut Vec<u8>, mode: Mode, on: bool) {
    let key = match (mode.kind(), on) {
        (Kind::Ansi, true) => ecma48::ControlSequence::Sm.key(),
        (Kind::Ansi, false) => ecma48::ControlSequence::Rm.key(),
        (Kind::Private, true) => dec::ControlSequence::Decset.key(),
        (Kind::Private, false) => dec::ControlSequence::Decrst.key(),
    };
    write_csi(out, key, [u64::from(mode.number())]);
}

#[cfg(test)]
mod tests {
    use super::{AnsiMode, Keypad, Kind, Mode, PrivateMode};
    use crate::codec::command::mode;
    use crate::terminal::decode::testing::{
        bytes, check_one, decode_all_splits, ps, raw_csi, Ev, ModeOp,
    };
    use crate::terminal::decode::Command;
    use crate::terminal::screen_ops::{cursor, lines};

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

    /// 印の有無でモードの保存・復元とカーソル保存・スクロール領域設定を区別し、未知のモード番号も維持する。
    #[test]
    fn mode_commands() {
        use PrivateMode as P;
        assert_eq!(
            decode_all_splits(b"\x1b[?1;25:1;9999h\x1b[4;20;25l\x1b[?s\x1b[?1000;1049r\x1b=\x1b>"),
            vec![
                Ev::Mode {
                    op: ModeOp::Set(
                        Kind::Private,
                        vec![
                            Mode::Private(P::CursorKeys),
                            Mode::Private(P::CursorVisible),
                            Mode::Private(P::Other(9999)),
                        ]
                    ),
                    params: ps(&[&[1], &[25, 1], &[9999]]),
                },
                Ev::Mode {
                    op: ModeOp::Reset(
                        Kind::Ansi,
                        vec![
                            Mode::Ansi(AnsiMode::Insert),
                            Mode::Ansi(AnsiMode::LinefeedNewline),
                            Mode::Ansi(AnsiMode::Other(25)),
                        ]
                    ),
                    params: ps(&[&[4], &[20], &[25]]),
                },
                Ev::Mode {
                    op: ModeOp::Save(None),
                    params: vec![],
                },
                Ev::Mode {
                    op: ModeOp::Restore(Some(vec![
                        Mode::Private(P::NormalMouse),
                        Mode::Private(P::AlternateScreenSaveCursor),
                    ])),
                    params: ps(&[&[1000], &[1049]]),
                },
                Ev::Mode {
                    op: ModeOp::Keypad(Keypad::Application),
                    params: vec![],
                },
                Ev::Mode {
                    op: ModeOp::Keypad(Keypad::Numeric),
                    params: vec![],
                },
            ]
        );
        // 印・中間バイトの違うもの、中間バイト付きの ESC（SCOSC・DECSTBM は、型を割り当てた別の機能）
        assert_eq!(
            decode_all_splits(b"\x1b[>1h\x1b[?1!h\x1b[?1$h\x1b[s\x1b[r\x1b[>s\x1b#="),
            vec![
                raw_csi(&[&[1]], b"", Some(b'>'), b'h'),
                raw_csi(&[&[1]], b"!", Some(b'?'), b'h'),
                raw_csi(&[&[1]], b"$", Some(b'?'), b'h'),
                Ev::Cursor(cursor::Command::SaveSco),
                Ev::Scroll {
                    function: lines::ScrollFunction::SetRegion(lines::Region {
                        top: 1,
                        bottom: None,
                    }),
                    params: vec![],
                },
                raw_csi(&[], b"", Some(b'>'), b's'),
                Ev::Esc(b"#".to_vec(), b'='),
            ]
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
            let b = bytes(|o| mode::write_mode(o, mode, on));
            assert_eq!(b, want, "{mode:?}");
            check_one(&b, |cmd| {
                let modes = match cmd {
                    Command::Mode(mode::Command::Set(m)) if on => m,
                    Command::Mode(mode::Command::Reset(m)) if !on => m,
                    _ => panic!("想定外の命令: {cmd:?}"),
                };
                assert!(modes.into_iter().eq([mode]));
            });
        }
    }
}
