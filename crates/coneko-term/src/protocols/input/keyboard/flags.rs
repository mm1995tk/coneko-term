//! kitty keyboard protocol のモードのフラグ（<https://sw.kovidgoyal.net/kitty/keyboard-protocol/>）の命令
//! （`CSI > u`・`CSI < u`・`CSI = u`・`CSI ? u`）の読み取りと、フラグの積み重ね（[`KeyboardFlagStack`]）、
//! 命令の実行（[`apply`]）、問い合わせへの返答（[`Reply`]）やフラグの保存用の命令の書き出し。
//!
//! 値の定義は `terminal-control-functions` の `kitty::keyboard` と `kitty::ControlSequence` を使う。
//!
//! フラグは積み重ね（スタック）で持つ。いまのフラグは一番上の値で、空なら 0。主画面と
//! 代替画面で別々のスタックを持つ（仕様どおり）。2 つのスタックは端末本体が持ち、いまの画面のものをここに渡す。
//! 対応しないビットは積むときに捨てる。キー入力をどの形で送るかは、[`super::encode`] がこのフラグを読んで決める。

// 一番上のフラグの変え方（`CSI = flags ; mode u` の mode）と、フラグのビット（対応するフラグを決めるのに使う）。
use terminal_control_functions::kitty::keyboard::{
    SetMode, DISAMBIGUATE_ESCAPE_CODES, REPORT_ALL_KEYS_AS_ESCAPE_CODES, REPORT_ALTERNATE_KEYS,
    REPORT_ASSOCIATED_TEXT, REPORT_EVENT_TYPES,
};

use crate::vt::parser::Params;
use crate::vt::sequence::{first_param, param, single_intermediate, write_csi};
use terminal_control_functions::ecma48::CsiKey;
use terminal_control_functions::kitty::ControlSequence;

/// キーボードのフラグの命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 何をするか。
    pub function: Function,
    /// 書かれたままのパラメーター（元の構文に戻すため）。
    pub params: &'a Params,
}

/// キーボードのフラグの操作。数は書かれたままの値（対応しないビットも残っている）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// `CSI > flags u`。フラグを積む。flags の省略は 0。
    Push {
        /// 積むフラグ。
        flags: u32,
    },
    /// `CSI < n u`。積んだフラグを降ろす。n の省略と 0 は 1。
    Pop {
        /// 降ろす数。
        count: u32,
    },
    /// `CSI = flags ; mode u`。一番上のフラグを変える。flags の省略は 0、mode の省略と 0 は置き換え。
    Set {
        /// フラグ。
        flags: u32,
        /// 変え方。
        mode: SetMode,
    },
    /// `CSI ? u`。いまのフラグを問い合わせる。
    Query,
}

impl Function {
    /// この操作のキー（印・中間バイト・終端バイト）。
    #[cfg(test)]
    pub const fn key(self) -> CsiKey {
        match self {
            Function::Push { .. } => ControlSequence::PushKeyboardFlags.key(),
            Function::Pop { .. } => ControlSequence::PopKeyboardFlags.key(),
            Function::Set { .. } => ControlSequence::SetKeyboardFlags.key(),
            Function::Query => ControlSequence::QueryKeyboardFlags.key(),
        }
    }
}

/// CSI をキーボードのフラグの命令にする。そうでなければ `None`。
///
/// どの値も、欄のサブパラメーターの先頭だけを読む。読まない欄（`CSI > 1;2 u` の 2 など）は見ない。
/// `CSI = flags ; mode u` の mode が定義に無いときも `None`（端末は何もしない）。
#[inline]
pub(crate) fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    let function = match ControlSequence::from_key(key)? {
        ControlSequence::PushKeyboardFlags => Function::Push {
            flags: first_param(params),
        },
        ControlSequence::PopKeyboardFlags => Function::Pop {
            count: first_param(params).max(1),
        },
        ControlSequence::SetKeyboardFlags => Function::Set {
            flags: first_param(params),
            mode: match param(params, 1) {
                None | Some(0) => SetMode::Replace,
                Some(mode) => SetMode::try_from(mode).ok()?,
            },
        },
        ControlSequence::QueryKeyboardFlags => Function::Query,
        _ => return None,
    };
    Some(Command { function, params })
}

/// 問い合わせへの返答（`CSI ? flags u`）を `out` の後ろに書く。
fn write_flags(out: &mut Vec<u8>, flags: u32) {
    write_csi(
        out,
        ControlSequence::QueryKeyboardFlags.key(),
        [u64::from(flags)],
    );
}

/// kitty のキーボードのフラグを積む（`CSI > flags u`）。
pub(crate) fn write_keyboard_push(out: &mut Vec<u8>, flags: u32) {
    write_csi(
        out,
        ControlSequence::PushKeyboardFlags.key(),
        [u64::from(flags)],
    );
}

/// 対応しているフラグ（1・2・4・8・16）。ほかのビットは捨てる（アプリに、効いていないフラグを
/// 効いていると思わせないため）。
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

/// 問い合わせ（`CSI ? u`）への返答（`CSI ? flags u`）。端末が [`Reply::write`] で PTY へ書く。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Reply {
    /// 答えるフラグ（いまの画面の一番上の値）。
    flags: u32,
}

impl Reply {
    /// 返答のバイト列を `out` の後ろに書く。
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        write_flags(out, self.flags);
    }
}

/// キーボードのフラグの命令を、今の画面の積み重ね（`stack`）に当てる。問い合わせには、PTY へ返す返答
/// （[`Reply`]）を返す。ほかの命令は何も返さない。
pub(crate) fn apply(stack: &mut KeyboardFlagStack, command: Command<'_>) -> Option<Reply> {
    match command.function {
        Function::Push { flags } => stack.push(flags),
        Function::Pop { count } => stack.pop(count as usize),
        Function::Set { flags, mode } => stack.modify(flags, u32::from(mode)),
        Function::Query => {
            return Some(Reply {
                flags: stack.flags(),
            })
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::vt::parser::read_csi;
    use crate::vt::sequence::bytes;

    #[test]
    fn keyboard_flags_reply() {
        let mut out = Vec::new();
        super::write_flags(&mut out, 0);
        super::write_flags(&mut out, 31);
        assert_eq!(out, b"\x1b[?0u\x1b[?31u");
    }

    #[test]
    fn keyboard_flags_and_counts() {
        use super::{Function::*, SetMode};
        use crate::vt::parser::Params;
        let check = |marker, groups: &[&[u32]], expected| {
            let params = Params::from_groups(groups);
            let cmd = super::from_csi(&params, b"", Some(marker), b'u').unwrap();
            assert_eq!(cmd.function, expected);
            assert_eq!(cmd.params, &params);
        };
        check(b'>', &[], Push { flags: 0 });
        check(b'>', &[&[1], &[2]], Push { flags: 1 });
        check(b'>', &[&[3, 5]], Push { flags: 3 });
        check(b'>', &[&[u32::MAX]], Push { flags: u32::MAX });
        check(b'<', &[], Pop { count: 1 });
        check(b'<', &[&[0]], Pop { count: 1 });
        check(b'<', &[&[7]], Pop { count: 7 });
        check(b'<', &[&[2], &[9]], Pop { count: 2 });
        check(b'<', &[&[u32::MAX]], Pop { count: u32::MAX });
        check(
            b'=',
            &[],
            Set {
                flags: 0,
                mode: SetMode::Replace,
            },
        );
        check(
            b'=',
            &[&[5]],
            Set {
                flags: 5,
                mode: SetMode::Replace,
            },
        );
        check(
            b'=',
            &[&[5], &[0]],
            Set {
                flags: 5,
                mode: SetMode::Replace,
            },
        );
        check(
            b'=',
            &[&[5], &[2]],
            Set {
                flags: 5,
                mode: SetMode::Set,
            },
        );
        check(
            b'=',
            &[&[5, 9], &[3, 1]],
            Set {
                flags: 5,
                mode: SetMode::Reset,
            },
        );
        check(b'?', &[], Query);
        check(b'?', &[&[5]], Query);
        let invalid = Params::from_groups(&[&[1], &[4]]);
        assert_eq!(super::from_csi(&invalid, b"", Some(b'='), b'u'), None);
    }

    /// 問い合わせだけが返答を返し、返答はいまの一番上のフラグ（対応しないビットは捨てたもの）を書く。
    #[test]
    fn apply_replies_only_to_the_query() {
        use crate::vt::parser::Params;
        let params = Params::from_groups(&[&[0x3f]]);
        let command = |marker| super::from_csi(&params, b"", Some(marker), b'u').unwrap();
        let mut stack = super::KeyboardFlagStack::default();
        assert_eq!(super::apply(&mut stack, command(b'>')), None);
        let reply = super::apply(&mut stack, command(b'?')).expect("返答");
        assert_eq!(bytes(|o| reply.write(o)), b"\x1b[?31u");
    }

    /// 積める数（[`super::MAX_DEPTH`]）を超えて積むと、いちばん古いものを捨てる。深さは上限のまま。
    #[test]
    fn stack_drops_the_oldest_when_full() {
        let mut stack = super::KeyboardFlagStack::default();
        stack.push(0);
        for _ in 0..super::MAX_DEPTH {
            stack.push(1);
        }
        // 最初に積んだ 0 は捨てられている
        assert_eq!(stack.entries(), [1; super::MAX_DEPTH]);
        stack.pop(super::MAX_DEPTH - 1);
        assert_eq!(stack.flags(), 1);
        stack.pop(1);
        assert_eq!(stack.flags(), 0);
    }

    /// キーボードのフラグがスタックへの追加として読み戻せる。
    #[test]
    fn keyboard_push() {
        let b = bytes(|o| super::write_keyboard_push(o, 13));
        assert_eq!(b, b"\x1b[>13u");
        let read = read_csi(&b, |p, i, m, a| {
            super::from_csi(p, i, m, a).map(|k| k.function)
        });
        assert_eq!(read, [Some(super::Function::Push { flags: 13 })]);
    }
}
