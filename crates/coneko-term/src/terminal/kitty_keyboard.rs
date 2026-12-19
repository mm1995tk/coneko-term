//! kitty keyboard protocol のモードのフラグ（<https://sw.kovidgoyal.net/kitty/keyboard-protocol/>）。
//!
//! フラグは積み重ね（スタック）で持つ。いまのフラグは一番上の値で、空なら 0。主画面と
//! 代替画面で別々のスタックを持つ（仕様どおり）。キーのエンコードは呼ぶ側（TypeScript）が
//! このフラグを読んで決める。
//!
//! 命令の読み分け（`CSI > u`・`CSI < u`・`CSI = u`・`CSI ? u`）と、問い合わせの返答のバイト列は
//! コーデック（`coneko_term_codec::keyboard`）が受け持つ。ここはフラグの積み重ねを持ち、
//! 対応しないビットを捨てる。

use super::State;
use crate::work;
use coneko_term_codec::keyboard::{self, Function, SetMode};

/// フラグ 1。disambiguate escape codes。
pub const DISAMBIGUATE: u32 = keyboard::DISAMBIGUATE_ESCAPE_CODES;

/// 対応しているフラグ（1・2・4・8・16）。ほかのビットは捨てる（アプリに、効いていないフラグを
/// 効いていると思わせないため）。
const SUPPORTED: u32 = keyboard::DISAMBIGUATE_ESCAPE_CODES
    | keyboard::REPORT_EVENT_TYPES
    | keyboard::REPORT_ALTERNATE_KEYS
    | keyboard::REPORT_ALL_KEYS_AS_ESCAPE_CODES
    | keyboard::REPORT_ASSOCIATED_TEXT;

/// スタックの深さの上限。超えたら古いものを捨てる。仕様は「適切な上限を置け」とだけ言い、
/// 値は決めていない（kitty 本体は 8）。ここでは 100 にした。
pub const MAX_DEPTH: usize = 100;

/// フラグのスタック 1 つ分。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyboardFlagStack {
    stack: Vec<u32>,
}

impl KeyboardFlagStack {
    /// 積んでいるフラグ。古いものが先。
    pub(crate) fn entries(&self) -> &[u32] {
        &self.stack
    }

    /// いまのフラグ。
    pub fn flags(&self) -> u32 {
        self.stack.last().copied().unwrap_or(0)
    }

    /// `CSI > flags u`。積む。
    pub fn push(&mut self, flags: u32) {
        if self.stack.len() >= MAX_DEPTH {
            self.stack.remove(0);
        }
        self.stack.push(flags & SUPPORTED);
    }

    /// `CSI < n u`。`n` 個降ろす。積んでいる数より多くても、空になるだけ。
    pub fn pop(&mut self, n: usize) {
        let keep = self.stack.len().saturating_sub(n);
        self.stack.truncate(keep);
    }

    /// `CSI = flags ; mode u`。一番上を置き換える（1）・足す（2）・引く（3）。
    /// ほかの `mode` は捨てる。空なら、0 を積んだものとして変える。
    pub fn modify(&mut self, flags: u32, mode: u32) {
        let flags = flags & SUPPORTED;
        let cur = self.flags();
        let new = match SetMode::from_number(mode) {
            Some(SetMode::Replace) => flags,
            Some(SetMode::Set) => cur | flags,
            Some(SetMode::Reset) => cur & !flags,
            None => return,
        };
        match self.stack.last_mut() {
            Some(top) => *top = new,
            None => self.stack.push(new),
        }
    }
}

impl State {
    /// キーボードのフラグの命令を、今の画面の積み重ねに当てる。
    pub(super) fn keyboard(&mut self, command: keyboard::Command<'_>) {
        // `csi_dispatch` で数えていたのと同じ量
        self.charge(work::DISPATCH);
        match command.function {
            Function::Push { flags } => self.active_keyboard_flags_mut().push(flags),
            Function::Pop { count } => self.active_keyboard_flags_mut().pop(count as usize),
            Function::Set { flags, mode } => self
                .active_keyboard_flags_mut()
                .modify(flags, mode.number()),
            Function::Query => {
                let mut out = Vec::new();
                keyboard::write_flags(&mut out, self.active_keyboard_flags().flags());
                self.reply_bytes(&out);
            }
        }
    }
}
