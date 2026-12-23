//! kitty keyboard protocol のフラグの積み重ね（[`KeyboardFlagStack`]）。いまのフラグは一番上の値で、空なら 0。
//! 対応しないビットは積むときに捨てる。主画面と代替画面で別々のスタックを持つ（仕様どおり）のは、組み合わせた
//! 端末の状態（`crate::terminal::State`）。命令の読み取りと実行はプロトコル（`crate::protocols::input::keyboard::flags`）。

use terminal_control_functions::kitty::keyboard::{
    SetMode, DISAMBIGUATE_ESCAPE_CODES, REPORT_ALL_KEYS_AS_ESCAPE_CODES, REPORT_ALTERNATE_KEYS,
    REPORT_ASSOCIATED_TEXT, REPORT_EVENT_TYPES,
};

const SUPPORTED: u32 = DISAMBIGUATE_ESCAPE_CODES
    | REPORT_EVENT_TYPES
    | REPORT_ALTERNATE_KEYS
    | REPORT_ALL_KEYS_AS_ESCAPE_CODES
    | REPORT_ASSOCIATED_TEXT;

/// スタックの深さの上限。超えたら古いものを捨てる。仕様は「適切な上限を置け」とだけ言い、
/// 値は決めていない（kitty 本体は 8）。ここでは 100 にした。
pub(crate) const MAX_DEPTH: usize = 100;

/// フラグのスタック 1 つ分。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KeyboardFlagStack {
    stack: Vec<u32>,
}

impl KeyboardFlagStack {
    /// 積んでいるフラグ。古いものが先。
    pub(crate) fn entries(&self) -> &[u32] {
        &self.stack
    }

    /// いまのフラグ。
    pub(crate) fn flags(&self) -> u32 {
        self.stack.last().copied().unwrap_or(0)
    }

    /// `CSI > flags u`。積む。
    pub(crate) fn push(&mut self, flags: u32) {
        if self.stack.len() >= MAX_DEPTH {
            self.stack.remove(0);
        }
        self.stack.push(flags & SUPPORTED);
    }

    /// `CSI < n u`。`n` 個降ろす。積んでいる数より多くても、空になるだけ。
    pub(crate) fn pop(&mut self, n: usize) {
        let keep = self.stack.len().saturating_sub(n);
        self.stack.truncate(keep);
    }

    /// `CSI = flags ; mode u`。一番上を置き換える（1）・足す（2）・引く（3）。
    /// ほかの `mode` は捨てる。空なら、0 を積んだものとして変える。
    pub(crate) fn modify(&mut self, flags: u32, mode: u32) {
        let flags = flags & SUPPORTED;
        let cur = self.flags();
        let new = match SetMode::try_from(mode) {
            Ok(SetMode::Replace) => flags,
            Ok(SetMode::Set) => cur | flags,
            Ok(SetMode::Reset) => cur & !flags,
            Err(_) => return,
        };
        match self.stack.last_mut() {
            Some(top) => *top = new,
            None => self.stack.push(new),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 積める数（[`MAX_DEPTH`]）を超えて積むと、いちばん古いものを捨てる。深さは上限のまま。
    #[test]
    fn stack_drops_the_oldest_when_full() {
        let mut stack = KeyboardFlagStack::default();
        stack.push(0);
        for _ in 0..MAX_DEPTH {
            stack.push(1);
        }
        // 最初に積んだ 0 は捨てられている
        assert_eq!(stack.entries(), [1; MAX_DEPTH]);
        stack.pop(MAX_DEPTH - 1);
        assert_eq!(stack.flags(), 1);
        stack.pop(1);
        assert_eq!(stack.flags(), 0);
    }
}
