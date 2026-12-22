//! カーソルの命令。保存と復元（DECSC・DECRC・SCOSC・SCORC）、移動と位置指定（CSI の 15 個と BS・HT・CR）、
//! 形（DECSCUSR）の読み取りと書き出し、その実行。
//!
//! 読み取り（`from_*`）は、構文だけで決まること（機能・省略値・行と列の順）を読む。書き出し（`write_*`）は、
//! 画面の復元に使う。実行は、画面・文字集合（保存と復元）・モード（読むだけ）を受け取って、決まった移動先を
//! 画面に当てる。移動先（スクロール範囲・原点モード・折り返し・画面の端）の計算は [`cursor_move`] にある。
//! タブ位置への移動は、タブ位置を持つ画面に任せる。

pub(in crate::terminal) use terminal_control_functions::ecma48::ControlSequence;

use super::cursor_move;
use crate::protocols::text::charsets::Charsets;
use crate::screen::{CursorShape, Screen};
use crate::support::vt::parser::Params;
use crate::support::vt::sequence::{first_param, single_intermediate, write_csi};
use crate::terminal::Modes;
use terminal_control_functions::dec::{self, EscFinal};
use terminal_control_functions::ecma48::{CsiKey, C0};
use terminal_control_functions::xterm;

/// カーソルの命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command<'a> {
    /// DECSC（`ESC 7`）。カーソルと、それに付く状態を保存する。
    Save,
    /// DECRC（`ESC 8`）。[`Command::Save`] で保存したものを戻す。
    Restore,
    /// SCOSC（`CSI s`）。動作は [`Command::Save`] と同じ。
    SaveSco,
    /// SCORC（`CSI u`）。動作は [`Command::Restore`] と同じ。
    RestoreSco,
    /// CSI の移動と位置指定。
    Move(Move<'a>),
    /// DECSCUSR（`CSI Ps SP q`）。カーソルの形。
    Style(Style<'a>),
    /// BS（0x08）。1 つ左へ。
    Backspace,
    /// HT（0x09）。次のタブ位置へ。
    Tab,
    /// CR（0x0D）。行頭へ。
    CarriageReturn,
}

/// CSI の移動と位置指定 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move<'a> {
    /// 解釈した移動。端末はこれだけを読む。
    pub motion: Motion,
    /// 元の機能（[`Motion`] の説明にある 15 個のどれか）。構文に戻せるように残す。
    pub function: ControlSequence,
    /// 元のパラメーター。省略と明示の `0`、余分なパラメーターなどの書き方の違いを、構文に戻せるように残す。
    ///
    /// 値の解釈は [`Move::motion`] で済んでいるので、端末は読み直さない。
    pub params: &'a Params,
}

/// DECSCUSR 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style<'a> {
    /// 解釈した形。定義に無い値（7 以上など）なら `None`（端末は何もしない）。
    pub appearance: Option<Appearance>,
    /// 元のパラメーター。省略と明示の `0`、余分なパラメーターなどの書き方の違いを、構文に戻せるように残す。
    ///
    /// 値の解釈は [`Style::appearance`] で済んでいるので、端末は読み直さない。
    pub params: &'a Params,
}

/// カーソルの形と点滅。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    /// 形。
    pub shape: Shape,
    /// 点滅するとき真。
    pub blinking: bool,
}

/// カーソルの形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// ブロック。
    Block,
    /// 下線。
    Underline,
    /// 棒。
    Bar,
}

/// 解釈した移動。数と位置はどれも省略値を当てた後の値で、1 以上。位置は 1 から数える。
///
/// 規格の上で別の機能でも、端末が同じに扱うもの（CUD と VPR など）は同じ variant にする（元の機能は
/// [`Move::function`] に残る）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// CUU（`CSI Pn A`）。上へ。
    Up(u32),
    /// CUD（`CSI Pn B`）・VPR（`CSI Pn e`）。下へ。
    Down(u32),
    /// CUF（`CSI Pn C`）・HPR（`CSI Pn a`）。右へ。
    Forward(u32),
    /// CUB（`CSI Pn D`）。左へ。
    Backward(u32),
    /// CNL（`CSI Pn E`）。下へ動かして行頭へ。
    NextLine(u32),
    /// CPL（`CSI Pn F`）。上へ動かして行頭へ。
    PrecedingLine(u32),
    /// CHA（`CSI Pn G`）・HPA（`CSI Pn 06/00`）。列。
    Column(u32),
    /// VPA（`CSI Pn d`）。行（原点モードでの読み替えの前）。
    Row(u32),
    /// CUP（`CSI Pl;Pc H`）・HVP（`CSI Pl;Pc f`）。1 つ目のパラメーターが行、2 つ目が列。
    Position {
        /// 行（原点モードでの読み替えの前）。
        row: u32,
        /// 列。
        column: u32,
    },
    /// CHT（`CSI Pn I`）。次のタブ位置へ、その回数。
    ForwardTab(u32),
    /// CBT（`CSI Pn Z`）。前のタブ位置へ、その回数。
    BackwardTab(u32),
}

/// ESC シーケンスをカーソルの命令にする。カーソルの命令でなければ `None`。
#[inline]
pub(in crate::terminal) fn from_esc(
    intermediates: &[u8],
    final_byte: u8,
) -> Option<Command<'static>> {
    if !intermediates.is_empty() {
        return None;
    }
    match EscFinal::try_from(final_byte) {
        Ok(EscFinal::Decsc) => Some(Command::Save),
        Ok(EscFinal::Decrc) => Some(Command::Restore),
        _ => None,
    }
}

/// CSI をカーソルの移動と位置指定・形・保存と復元にする。そうでなければ `None`。
///
/// 移動と位置指定は、私用の印も中間バイトも無いものだけを受ける。数と位置は、そのパラメーターの最初の値で、
/// 無いか 0 なら 1。サブパラメーターの 2 つ目以降と、使わないパラメーターは読み捨てる。
///
/// 形（DECSCUSR）は、中間バイトが SP 1 つで私用の印が無いものを受ける。値は最初のパラメーターの最初の値で、
/// 無ければ 0。保存と復元（SCOSC・SCORC）は、パラメーターが 1 つも無いものだけを受ける（`CSI 1 s` は `None`）。
#[inline]
pub(in crate::terminal) fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    let Some(function) = ControlSequence::from_key(key) else {
        return other_csi(params, key);
    };
    let n = |index: usize| match params.get(index).and_then(|p| p.first().copied()) {
        None | Some(0) => 1,
        Some(v) => v,
    };
    let motion = match function {
        ControlSequence::Cuu => Motion::Up(n(0)),
        ControlSequence::Cud | ControlSequence::Vpr => Motion::Down(n(0)),
        ControlSequence::Cuf | ControlSequence::Hpr => Motion::Forward(n(0)),
        ControlSequence::Cub => Motion::Backward(n(0)),
        ControlSequence::Cnl => Motion::NextLine(n(0)),
        ControlSequence::Cpl => Motion::PrecedingLine(n(0)),
        ControlSequence::Cha | ControlSequence::Hpa => Motion::Column(n(0)),
        ControlSequence::Vpa => Motion::Row(n(0)),
        ControlSequence::Cup | ControlSequence::Hvp => Motion::Position {
            row: n(0),
            column: n(1),
        },
        ControlSequence::Cht => Motion::ForwardTab(n(0)),
        ControlSequence::Cbt => Motion::BackwardTab(n(0)),
        _ => return None,
    };
    Some(Command::Move(Move {
        motion,
        function,
        params,
    }))
}

/// 移動と位置指定のほかの CSI（DECSCUSR・SCOSC・SCORC）。
#[inline]
fn other_csi<'a>(params: &'a Params, key: CsiKey) -> Option<Command<'a>> {
    if dec::ControlSequence::from_key(key) == Some(dec::ControlSequence::Decscusr) {
        return Some(Command::Style(Style {
            appearance: appearance(first_param(params)),
            params,
        }));
    }
    match xterm::ControlSequence::from_key(key)? {
        xterm::ControlSequence::Scosc if params.is_empty() => Some(Command::SaveSco),
        xterm::ControlSequence::Scorc if params.is_empty() => Some(Command::RestoreSco),
        _ => None,
    }
}

/// DECSCUSR のパラメーターに当たる形。定義に無い値なら `None`。
fn appearance(n: u32) -> Option<Appearance> {
    let (shape, blinking) = if let Ok(style) = dec::CursorStyle::try_from(n) {
        match style {
            dec::CursorStyle::Default | dec::CursorStyle::BlinkingBlock => (Shape::Block, true),
            dec::CursorStyle::SteadyBlock => (Shape::Block, false),
            dec::CursorStyle::BlinkingUnderline => (Shape::Underline, true),
            dec::CursorStyle::SteadyUnderline => (Shape::Underline, false),
        }
    } else {
        match xterm::CursorStyle::try_from(n).ok()? {
            xterm::CursorStyle::BlinkingBar => (Shape::Bar, true),
            xterm::CursorStyle::SteadyBar => (Shape::Bar, false),
        }
    };
    Some(Appearance { shape, blinking })
}

/// C0 の制御をカーソルの命令にする（BS・HT・CR）。ほかの制御なら `None`。
#[inline]
pub(in crate::terminal) fn from_control(byte: u8) -> Option<Command<'static>> {
    match C0::try_from(byte).ok()? {
        C0::Bs => Some(Command::Backspace),
        C0::Ht => Some(Command::Tab),
        C0::Cr => Some(Command::CarriageReturn),
        _ => None,
    }
}

/// 画面の復元に使うカーソルの移動。行と列は 1 から数える。
/// 受信用の [`Motion`] のうち、書き出す 4 種類だけを表す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::terminal) enum RestoreMotion {
    /// CUP（`CSI 行 ; 列 H`）。
    Position {
        /// 行。
        row: u32,
        /// 列。
        column: u32,
    },
    /// CHA（`CSI 列 G`）。
    Column(u32),
    /// CUU（`CSI n A`）。
    Up(u32),
    /// CUD（`CSI n B`）。
    Down(u32),
}

/// カーソルの移動を CUP・CHA・CUU・CUD のいずれかで書き出す。
pub(in crate::terminal) fn write_motion(out: &mut Vec<u8>, motion: RestoreMotion) {
    match motion {
        RestoreMotion::Position { row, column } => write_csi(
            out,
            ControlSequence::Cup.key(),
            [u64::from(row), u64::from(column)],
        ),
        RestoreMotion::Column(n) => write_csi(out, ControlSequence::Cha.key(), [u64::from(n)]),
        RestoreMotion::Up(n) => write_csi(out, ControlSequence::Cuu.key(), [u64::from(n)]),
        RestoreMotion::Down(n) => write_csi(out, ControlSequence::Cud.key(), [u64::from(n)]),
    }
}

/// DECSC（`ESC 7`）。
pub(in crate::terminal) fn write_save_cursor(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), u8::from(EscFinal::Decsc)]);
}

/// DECSCUSR（`CSI n SP q`、1〜6）。
pub(in crate::terminal) fn write_cursor_style(out: &mut Vec<u8>, appearance: Appearance) {
    let n = match (appearance.shape, appearance.blinking) {
        (Shape::Block, true) => u32::from(dec::CursorStyle::BlinkingBlock),
        (Shape::Block, false) => u32::from(dec::CursorStyle::SteadyBlock),
        (Shape::Underline, true) => u32::from(dec::CursorStyle::BlinkingUnderline),
        (Shape::Underline, false) => u32::from(dec::CursorStyle::SteadyUnderline),
        (Shape::Bar, true) => u32::from(xterm::CursorStyle::BlinkingBar),
        (Shape::Bar, false) => u32::from(xterm::CursorStyle::SteadyBar),
    };
    write_csi(out, dec::ControlSequence::Decscusr.key(), [u64::from(n)]);
}

/// カーソルの命令。
pub(in crate::terminal) fn cursor(
    screen: &mut Screen,
    charsets: &mut Charsets,
    modes: &Modes,
    command: Command<'_>,
) {
    match command {
        Command::Save | Command::SaveSco => save_cursor(screen, charsets),
        Command::Restore | Command::RestoreSco => restore_cursor(screen, charsets, modes),
        Command::Move(m) => move_cursor(screen, modes, m.motion),
        Command::Style(style) => set_cursor_style(screen, style.appearance),
        Command::Backspace => backspace(screen, modes),
        Command::Tab => screen.tab(),
        Command::CarriageReturn => screen.carriage_return(),
    }
}

/// 移動先の計算に貸す、画面の大きさ・スクロール範囲・原点モード。
pub(in crate::terminal) fn limits(screen: &Screen, modes: &Modes) -> cursor_move::Limits {
    cursor_move::Limits::of(screen, modes.origin)
}

/// カーソルを左上へ。原点モードではスクロール範囲の左上。
pub(in crate::terminal) fn home_cursor(screen: &mut Screen, modes: &Modes) {
    let y = limits(screen, modes).row_from_param(1);
    screen.set_cursor(0, y);
}

/// DECSC（と 1048・1049）。カーソルと文字集合を保存する。
pub(in crate::terminal) fn save_cursor(screen: &mut Screen, charsets: &mut Charsets) {
    screen.save_cursor();
    charsets.save();
}

/// DECRC（と 1048・1049）。カーソルと文字集合を戻す。原点モードでは、行をスクロール範囲に収める。
pub(in crate::terminal) fn restore_cursor(
    screen: &mut Screen,
    charsets: &mut Charsets,
    modes: &Modes,
) {
    screen.restore_cursor();
    charsets.restore();
    if modes.origin {
        let c = screen.cursor();
        let y = cursor_move::restrict_to_region(c.y, limits(screen, modes));
        screen.set_cursor(c.x, y);
    }
}

fn move_cursor(screen: &mut Screen, modes: &Modes, motion: Motion) {
    let c = screen.cursor();
    let from = cursor_move::Pos { x: c.x, y: c.y };
    if let Some(dest) = cursor_move::destination(motion, from, limits(screen, modes)) {
        cursor_move::apply(screen, dest);
        return;
    }
    // タブ位置は画面が持っているので、タブへの移動は画面に任せる
    let count = |n: u32| n as usize;
    match motion {
        Motion::ForwardTab(n) => {
            for _ in 0..count(n).min(screen.cols()) {
                screen.tab();
            }
        }
        Motion::BackwardTab(n) => {
            for _ in 0..count(n).min(screen.cols()) {
                screen.back_tab();
            }
        }
        _ => {}
    }
}

fn set_cursor_style(screen: &mut Screen, appearance: Option<Appearance>) {
    let Some(appearance) = appearance else {
        return;
    };
    screen.cursor_shape = match appearance.shape {
        Shape::Block => CursorShape::Block,
        Shape::Underline => CursorShape::Underline,
        Shape::Bar => CursorShape::Bar,
    };
    screen.cursor_blinking = appearance.blinking;
}

/// BS。移動先は [`cursor_move::backspace_destination`] が決める。
fn backspace(screen: &mut Screen, modes: &Modes) {
    let c = screen.cursor();
    let s = &*screen;
    let to = cursor_move::backspace_destination(
        cursor_move::Pos { x: c.x, y: c.y },
        s.cols(),
        s.scroll_region().0,
        modes.reverse_wraparound,
        || s.row(c.y - 1).is_wrapped(),
    );
    screen.set_cursor(to.x, to.y);
}

#[cfg(test)]
mod tests {
    //! カーソルの命令の読み取りと書き出しのテストと、移動先の範囲（[`limits`]）を直接見る検査。
    //! 命令のテストの入力と期待値はバイトと数のリテラルで書き、規格の定義の crate の定数を使わない。
    //! 範囲は公開しないため、ここで確かめる。端末に命令を書いて移動先を見る検査は
    //! `tests/terminal/cursor_moves.rs` にある。

    use super::*;
    use crate::terminal::decode::testing::{bytes, check_one, decode_all_splits, ps, raw_csi, Ev};
    use crate::terminal::decode::{Command as Any, Decoder, Handler};
    use crate::terminal::screen_ops::cursor;
    use crate::terminal::*;

    /// 受け取った命令を、比べやすい形にしたもの。
    #[derive(Debug, PartialEq, Eq)]
    enum Got {
        /// 移動と位置指定。解釈した移動と、元の機能の終端バイト。
        Move(Motion, u8),
        /// 移動と位置指定を除くカーソルの命令。
        Other(Command<'static>),
        /// 形の命令（DECSCUSR）。
        Style,
        /// カーソルの命令でないもの。
        NotCursor,
    }

    #[derive(Default)]
    struct Rec(Vec<Got>);

    impl Handler for Rec {
        fn command(&mut self, command: Any<'_>) {
            self.0.push(match command {
                Any::Cursor(Command::Move(m)) => Got::Move(m.motion, m.function.key().final_byte),
                Any::Cursor(Command::Save) => Got::Other(Command::Save),
                Any::Cursor(Command::Restore) => Got::Other(Command::Restore),
                Any::Cursor(Command::SaveSco) => Got::Other(Command::SaveSco),
                Any::Cursor(Command::RestoreSco) => Got::Other(Command::RestoreSco),
                Any::Cursor(Command::Style(_)) => Got::Style,
                Any::Cursor(Command::Backspace) => Got::Other(Command::Backspace),
                Any::Cursor(Command::Tab) => Got::Other(Command::Tab),
                Any::Cursor(Command::CarriageReturn) => Got::Other(Command::CarriageReturn),
                _ => Got::NotCursor,
            });
        }
    }

    /// 1 つの命令になる入力を読んだ結果。
    fn one(input: &[u8]) -> Got {
        let mut rec = Rec::default();
        Decoder::new().advance(&mut rec, input);
        assert_eq!(rec.0.len(), 1, "{input:?}");
        rec.0.pop().unwrap()
    }

    #[test]
    fn counts_default_to_one_and_keep_large_values() {
        use Motion::*;
        let cases: &[(&[u8], Motion, u8)] = &[
            (b"\x1b[A", Up(1), b'A'),
            (b"\x1b[0A", Up(1), b'A'),
            (b"\x1b[7A", Up(7), b'A'),
            (b"\x1b[4294967295A", Up(4294967295), b'A'),
            (b"\x1b[99999999999A", Up(4294967295), b'A'),
            (b"\x1b[B", Down(1), b'B'),
            (b"\x1b[0B", Down(1), b'B'),
            (b"\x1b[3B", Down(3), b'B'),
            (b"\x1b[e", Down(1), b'e'),
            (b"\x1b[0e", Down(1), b'e'),
            (b"\x1b[3e", Down(3), b'e'),
            (b"\x1b[C", Forward(1), b'C'),
            (b"\x1b[0C", Forward(1), b'C'),
            (b"\x1b[5C", Forward(5), b'C'),
            (b"\x1b[a", Forward(1), b'a'),
            (b"\x1b[5a", Forward(5), b'a'),
            (b"\x1b[D", Backward(1), b'D'),
            (b"\x1b[0D", Backward(1), b'D'),
            (b"\x1b[2D", Backward(2), b'D'),
            (b"\x1b[E", NextLine(1), b'E'),
            (b"\x1b[0E", NextLine(1), b'E'),
            (b"\x1b[2E", NextLine(2), b'E'),
            (b"\x1b[F", PrecedingLine(1), b'F'),
            (b"\x1b[0F", PrecedingLine(1), b'F'),
            (b"\x1b[2F", PrecedingLine(2), b'F'),
            (b"\x1b[G", Column(1), b'G'),
            (b"\x1b[0G", Column(1), b'G'),
            (b"\x1b[8G", Column(8), b'G'),
            (b"\x1b[`", Column(1), b'`'),
            (b"\x1b[0`", Column(1), b'`'),
            (b"\x1b[8`", Column(8), b'`'),
            (b"\x1b[d", Row(1), b'd'),
            (b"\x1b[0d", Row(1), b'd'),
            (b"\x1b[4d", Row(4), b'd'),
            (b"\x1b[I", ForwardTab(1), b'I'),
            (b"\x1b[0I", ForwardTab(1), b'I'),
            (b"\x1b[3I", ForwardTab(3), b'I'),
            (b"\x1b[Z", BackwardTab(1), b'Z'),
            (b"\x1b[0Z", BackwardTab(1), b'Z'),
            (b"\x1b[3Z", BackwardTab(3), b'Z'),
            // サブパラメーターは先頭だけ、余分なパラメーターは読み捨て
            (b"\x1b[2:5A", Up(2), b'A'),
            (b"\x1b[1;2A", Up(1), b'A'),
            (b"\x1b[;9A", Up(1), b'A'),
            (b"\x1b[3;4;5G", Column(3), b'G'),
        ];
        for &(input, motion, final_byte) in cases {
            assert_eq!(one(input), Got::Move(motion, final_byte), "{input:?}");
        }
    }

    #[test]
    fn position_reads_row_then_column() {
        let at = |row, column| Motion::Position { row, column };
        let cases: &[(&[u8], Motion, u8)] = &[
            (b"\x1b[H", at(1, 1), b'H'),
            (b"\x1b[0;0H", at(1, 1), b'H'),
            (b"\x1b[3;7H", at(3, 7), b'H'),
            (b"\x1b[;7H", at(1, 7), b'H'),
            (b"\x1b[3H", at(3, 1), b'H'),
            (b"\x1b[3;H", at(3, 1), b'H'),
            (b"\x1b[3;7;1H", at(3, 7), b'H'),
            (b"\x1b[3:9;7:1H", at(3, 7), b'H'),
            (
                b"\x1b[4294967295;99999999999H",
                at(4294967295, 4294967295),
                b'H',
            ),
            (b"\x1b[f", at(1, 1), b'f'),
            (b"\x1b[3;7f", at(3, 7), b'f'),
            (b"\x1b[;7f", at(1, 7), b'f'),
        ];
        for &(input, motion, final_byte) in cases {
            assert_eq!(one(input), Got::Move(motion, final_byte), "{input:?}");
        }
    }

    #[test]
    fn controls() {
        assert_eq!(one(b"\x08"), Got::Other(Command::Backspace));
        assert_eq!(one(b"\x09"), Got::Other(Command::Tab));
        assert_eq!(one(b"\x0d"), Got::Other(Command::CarriageReturn));
        // 画面をスクロールさせる行送り（LF・VT・FF）と、ほかの C0 は、カーソルの命令にしない
        for input in [&b"\x0a"[..], b"\x0b", b"\x0c", b"\x07", b"\x0e", b"\x00"] {
            assert_eq!(one(input), Got::NotCursor, "{input:?}");
        }
    }

    #[test]
    fn save_and_restore() {
        assert_eq!(one(b"\x1b7"), Got::Other(Command::Save));
        assert_eq!(one(b"\x1b8"), Got::Other(Command::Restore));
    }

    #[test]
    fn save_and_restore_by_csi_only_without_params() {
        assert_eq!(one(b"\x1b[s"), Got::Other(Command::SaveSco));
        assert_eq!(one(b"\x1b[u"), Got::Other(Command::RestoreSco));
        for input in [
            &b"\x1b[1s"[..],
            b"\x1b[0u",
            b"\x1b[;s",
            b"\x1b[?s",
            b"\x1b[>u",
            b"\x1b[ s",
            b"\x1b[$u",
        ] {
            assert_eq!(one(input), Got::NotCursor, "{input:?}");
        }
    }

    #[test]
    fn style_is_only_for_a_space_intermediate_without_a_marker() {
        assert_eq!(one(b"\x1b[2 q"), Got::Style);
        for input in [
            &b"\x1b[>2 q"[..],
            b"\x1b[?2 q",
            b"\x1b[2q",
            b"\x1b[2$q",
            b"\x1b[2! q",
            b"\x1b[2 !q",
        ] {
            assert_eq!(one(input), Got::NotCursor, "{input:?}");
        }
    }

    /// 前置きの印・中間バイトの付いたもの、ほかの終端バイト、行送りやスクロールの ESC は、カーソルの命令にしない。
    #[test]
    fn others_are_not_cursor_commands() {
        for input in [
            &b"\x1b[?5A"[..],
            b"\x1b[>2H",
            b"\x1b[=3d",
            b"\x1b[5$A",
            b"\x1b[2 C",
            b"\x1b[3;7!H",
            b"\x1b[J",
            b"\x1b[2S",
            b"\x1b[m",
            b"\x1bD",
            b"\x1bE",
            b"\x1bM",
        ] {
            assert_eq!(one(input), Got::NotCursor, "{input:?}");
        }
    }

    #[test]
    fn cursor_style_values() {
        use Shape::{Bar, Block, Underline};
        let check = |groups: &[&[u32]], expected: Option<(Shape, bool)>| {
            let params = Params::from_groups(groups);
            let Some(Command::Style(style)) = from_csi(&params, b" ", None, b'q') else {
                panic!("{groups:?}")
            };
            assert_eq!(
                style.appearance,
                expected.map(|(shape, blinking)| Appearance { shape, blinking })
            );
            assert_eq!(style.params, &params);
        };
        check(&[], Some((Block, true)));
        for (n, shape, blink) in [
            (0, Block, true),
            (1, Block, true),
            (2, Block, false),
            (3, Underline, true),
            (4, Underline, false),
            (5, Bar, true),
            (6, Bar, false),
        ] {
            check(&[&[n]], Some((shape, blink)));
        }
        for n in [7, 99, u32::MAX] {
            check(&[&[n]], None);
        }
        check(&[&[2], &[9]], Some((Block, false)));
        check(&[&[3, 1]], Some((Underline, true)));
        check(&[&[0], &[2]], Some((Block, true)));
    }

    /// CSI と ESC のカーソル保存・復元を区別する。
    /// 引数を伴う CSI は別の構文として残す。
    #[test]
    fn cursor_save_and_restore_by_csi() {
        assert_eq!(
            decode_all_splits(b"\x1b[s\x1b[u\x1b7\x1b8"),
            vec![
                Ev::Cursor(cursor::Command::SaveSco),
                Ev::Cursor(cursor::Command::RestoreSco),
                Ev::Cursor(cursor::Command::Save),
                Ev::Cursor(cursor::Command::Restore),
            ]
        );
        // パラメーターが 1 つでもあるものは、命令にしない
        assert_eq!(
            decode_all_splits(b"\x1b[1s\x1b[0u\x1b[;s\x1b[:u"),
            vec![
                raw_csi(&[&[1]], b"", None, b's'),
                raw_csi(&[&[0]], b"", None, b'u'),
                raw_csi(&[&[0], &[0]], b"", None, b's'),
                raw_csi(&[&[0, 0]], b"", None, b'u'),
            ]
        );
    }

    /// カーソルの形の命令が、自分の引数をそのまま受け取る。
    #[test]
    fn style_keeps_its_parameters() {
        assert_eq!(
            decode_all_splits(b"\x1b[3 q"),
            vec![Ev::CursorStyle {
                appearance: Some(Appearance {
                    shape: cursor::Shape::Underline,
                    blinking: true
                }),
                params: ps(&[&[3]])
            }]
        );
    }

    /// カーソル保存の書き出しを読み戻す。
    #[test]
    fn save_cursor_is_read_back() {
        assert_eq!(bytes(cursor::write_save_cursor), b"\x1b7");
        check_one(&bytes(cursor::write_save_cursor), |cmd| {
            let Any::Cursor(cursor::Command::Save) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
        });
    }

    /// 位置指定と相対移動を読み戻し、行・列の順序と移動方向を確認する。
    #[test]
    fn motions() {
        let cases: [(RestoreMotion, &[u8], cursor::Motion); 4] = [
            (
                RestoreMotion::Position { row: 3, column: 12 },
                b"\x1b[3;12H",
                cursor::Motion::Position { row: 3, column: 12 },
            ),
            (
                RestoreMotion::Column(7),
                b"\x1b[7G",
                cursor::Motion::Column(7),
            ),
            (RestoreMotion::Up(2), b"\x1b[2A", cursor::Motion::Up(2)),
            (
                RestoreMotion::Down(15),
                b"\x1b[15B",
                cursor::Motion::Down(15),
            ),
        ];
        for (m, want, read) in cases {
            let b = bytes(|o| cursor::write_motion(o, m));
            assert_eq!(b, want, "{m:?}");
            check_one(&b, |cmd| {
                let Any::Cursor(cursor::Command::Move(movement)) = cmd else {
                    panic!("想定外の命令: {cmd:?}")
                };
                assert_eq!(movement.motion, read);
            });
        }
    }

    /// カーソルの形と点滅を書き出して読み戻す。
    #[test]
    fn cursor_styles_are_read_back() {
        for (shape, blinking, want) in [
            (Shape::Block, true, b"\x1b[1 q"),
            (Shape::Block, false, b"\x1b[2 q"),
            (Shape::Underline, true, b"\x1b[3 q"),
            (Shape::Underline, false, b"\x1b[4 q"),
            (Shape::Bar, true, b"\x1b[5 q"),
            (Shape::Bar, false, b"\x1b[6 q"),
        ] {
            let appearance = Appearance { shape, blinking };
            let b = bytes(|o| cursor::write_cursor_style(o, appearance));
            assert_eq!(b, want);
            check_one(&b, |cmd| {
                let Any::Cursor(cursor::Command::Style(style)) = cmd else {
                    panic!("想定外の命令: {cmd:?}")
                };
                assert_eq!(style.appearance, Some(appearance));
            });
        }
    }

    fn term(rows: usize, cols: usize) -> Terminal {
        Terminal::new(rows, cols)
    }

    fn w(t: &mut Terminal, s: &str) {
        t.write(s.as_bytes());
    }

    fn pos(t: &Terminal) -> (usize, usize) {
        let c = t.screen().cursor();
        (c.x, c.y)
    }

    /// 原点モードで、どれだけ大きな行の指定も範囲の下端に収まる（足し算があふれない）。
    #[test]
    fn origin_mode_huge_row_stays_in_region() {
        let mut t = term(10, 10);
        w(&mut t, "\x1b[3;6r\x1b[?6h");
        let limits = limits(&t.state.screen, &t.state.modes);
        assert_eq!(limits.row_from_param(usize::MAX), 5);
        w(&mut t, "\x1b[4294967295;1H");
        assert_eq!(pos(&t), (0, 5));
        w(&mut t, "\x1b[4294967295d");
        assert_eq!(pos(&t), (0, 5));
    }
}
