//! カーソルの命令。保存と復元（DECSC・DECRC）、移動と位置指定（CSI の 15 個と BS・HT・CR）。
//!
//! 構文だけで決まること（機能・省略値・行と列の順）をここで読む。何を保存し戻すか（位置・属性・原点モード・
//! 文字集合の指定と選択など）と、移動先（スクロール範囲・原点モード・折り返し・タブ位置・画面の端）は
//! 端末本体が決める。

pub use terminal_control_functions::ecma48::ControlSequence;

use crate::parser::Params;
use terminal_control_functions::dec::EscFinal;
use terminal_control_functions::ecma48::{CsiKey, C0};

/// カーソルの命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command<'a> {
    /// DECSC（`ESC 7`）。カーソルと、それに付く状態を保存する。
    Save,
    /// DECRC（`ESC 8`）。[`Command::Save`] で保存したものを戻す。
    Restore,
    /// CSI の移動と位置指定。
    Move(Move<'a>),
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

/// CSI をカーソルの移動と位置指定にする。そうでなければ `None`。
///
/// 私用の印も中間バイトも無いものだけを受ける。数と位置は、そのパラメーターの最初の値で、
/// 無いか 0 なら 1。サブパラメーターの 2 つ目以降と、使わないパラメーターは読み捨てる。
#[inline]
pub fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    if marker.is_some() || !intermediates.is_empty() {
        return None;
    }
    let function = ControlSequence::from_key(CsiKey::new(None, None, action))?;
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
