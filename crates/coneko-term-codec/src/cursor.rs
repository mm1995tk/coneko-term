//! カーソルの命令。保存と復元（DECSC・DECRC・SCOSC・SCORC）、移動と位置指定（CSI の 15 個と BS・HT・CR）、形（DECSCUSR）。
//!
//! 構文だけで決まること（機能・省略値・行と列の順）をここで読む。何を保存し戻すか（位置・属性・原点モード・
//! 文字集合の指定と選択など）と、移動先（スクロール範囲・原点モード・折り返し・タブ位置・画面の端）は
//! 端末本体が決める。

pub use terminal_control_functions::ecma48::ControlSequence;

use crate::parser::Params;
use crate::sequence::{first_param, single_intermediate};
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
pub fn from_esc(intermediates: &[u8], final_byte: u8) -> Option<Command<'static>> {
    if !intermediates.is_empty() {
        return None;
    }
    match EscFinal::from_byte(final_byte) {
        Some(EscFinal::Decsc) => Some(Command::Save),
        Some(EscFinal::Decrc) => Some(Command::Restore),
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
pub fn from_csi<'a>(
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
    let (shape, blinking) = if let Some(style) = dec::CursorStyle::from_number(n) {
        match style {
            dec::CursorStyle::Default | dec::CursorStyle::BlinkingBlock => (Shape::Block, true),
            dec::CursorStyle::SteadyBlock => (Shape::Block, false),
            dec::CursorStyle::BlinkingUnderline => (Shape::Underline, true),
            dec::CursorStyle::SteadyUnderline => (Shape::Underline, false),
            _ => return None,
        }
    } else {
        match xterm::CursorStyle::from_number(n)? {
            xterm::CursorStyle::BlinkingBar => (Shape::Bar, true),
            xterm::CursorStyle::SteadyBar => (Shape::Bar, false),
            _ => return None,
        }
    };
    Some(Appearance { shape, blinking })
}

/// C0 の制御をカーソルの命令にする（BS・HT・CR）。ほかの制御なら `None`。
#[inline]
pub fn from_control(byte: u8) -> Option<Command<'static>> {
    match C0::from_byte(byte)? {
        C0::Bs => Some(Command::Backspace),
        C0::Ht => Some(Command::Tab),
        C0::Cr => Some(Command::CarriageReturn),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
