//! kitty のキーボードのフラグの命令（`CSI > u`・`CSI < u`・`CSI = u`・`CSI ? u`）と、フラグの保存用の命令や問い合わせへの返答の書き出し。
//!
//! 値の定義は `terminal-control-functions` の `kitty::keyboard` と `kitty::ControlSequence` を使う。
//! フラグの積み重ね（主画面と代替画面で別々）と、対応しないビットを捨てることは、端末本体が持つ。
//!
//! [`key`] は、キー入力 1 つを表す型（DOM や GUI に依らない）。[`report`] は、そのキー入力を PTY へ送るバイト列
//! （従来の形式と kitty の形式）に書き出す。

pub mod key;
pub mod report;

/// 一番上のフラグの変え方（`CSI = flags ; mode u` の mode）。
pub use terminal_control_functions::kitty::keyboard::SetMode;
/// フラグのビット（端末本体が、対応するフラグを決めるのに使う）。
pub use terminal_control_functions::kitty::keyboard::{
    DISAMBIGUATE_ESCAPE_CODES, REPORT_ALL_KEYS_AS_ESCAPE_CODES, REPORT_ALTERNATE_KEYS,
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
pub fn from_csi<'a>(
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
pub fn write_flags(out: &mut Vec<u8>, flags: u32) {
    write_csi(
        out,
        ControlSequence::QueryKeyboardFlags.key(),
        [u64::from(flags)],
    );
}

/// kitty のキーボードのフラグを積む（`CSI > flags u`）。
pub fn write_keyboard_push(out: &mut Vec<u8>, flags: u32) {
    write_csi(
        out,
        ControlSequence::PushKeyboardFlags.key(),
        [u64::from(flags)],
    );
}

#[cfg(test)]
mod tests {
    use crate::codec::command::input::keyboard;
    use crate::codec::command::screen::cursor;
    use crate::terminal::decode::testing::{bytes, check_one, decode_all_splits, ps, raw_csi, Ev};
    use crate::terminal::decode::Command;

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

    /// u で終わる CSI を印で振り分ける。
    /// キーボード操作、未対応の指定、印のないカーソル復元を区別する。
    #[test]
    fn keyboard_commands() {
        use keyboard::Function as F;
        assert_eq!(
            decode_all_splits(b"\x1b[>1;2u\x1b[<u\x1b[=5;2u\x1b[?u\x1b[=1;4u\x1b[>1 u\x1b[u"),
            vec![
                Ev::Keyboard {
                    function: F::Push { flags: 1 },
                    params: ps(&[&[1], &[2]])
                },
                Ev::Keyboard {
                    function: F::Pop { count: 1 },
                    params: vec![]
                },
                Ev::Keyboard {
                    function: F::Set {
                        flags: 5,
                        mode: keyboard::SetMode::Set
                    },
                    params: ps(&[&[5], &[2]])
                },
                Ev::Keyboard {
                    function: F::Query,
                    params: vec![]
                },
                raw_csi(&[&[1], &[4]], b"", Some(b'='), b'u'),
                raw_csi(&[&[1]], b" ", Some(b'>'), b'u'),
                Ev::Cursor(cursor::Command::RestoreSco),
            ]
        );
    }

    /// キーボードのフラグがスタックへの追加として読み戻せる。
    #[test]
    fn keyboard_push() {
        let b = bytes(|o| keyboard::write_keyboard_push(o, 13));
        assert_eq!(b, b"\x1b[>13u");
        check_one(&b, |cmd| {
            let Command::Keyboard(k) = cmd else {
                panic!("想定外の命令: {cmd:?}")
            };
            assert_eq!(k.function, keyboard::Function::Push { flags: 13 });
        });
    }
}
