//! 字（`Print`）と、直前の字の繰り返しの命令（REP）の読み取りと実行。
//!
//! 字を書く処理そのものは [`super::text_writer`] にある。ここは、文字集合で字を置き換えて渡すことと、
//! REP の字を持ち越しに置くことだけをする。REP は構文だけで決まること（機能・数の省略値）を [`from_csi`] で読み、
//! 何を繰り返すか（直前の表示した字）と繰り返す回数の上限は [`repeat`] が決める。

use super::charsets::Charsets;
use super::text_writer::{LastChar, TextWriter};
use crate::support::vt::parser::Params;
use crate::support::vt::sequence::count;
use crate::terminal::pending::Pending;
use terminal_control_functions::ecma48::{ControlSequence, CsiKey};

/// REP（REPEAT、`CSI Pn b`、ECMA-48 8.3.103）。直前の字を、数だけ繰り返す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 繰り返す回数。省略か 0 なら 1。大きい値はそのまま持つ（上限は端末が決める）。
    pub count: u32,
    /// 元のパラメーター。書き方の違いを、構文に戻せるように残す。
    ///
    /// 値の解釈は [`Command::count`] で済んでいるので、端末は読み直さない。
    pub params: &'a Params,
}

/// CSI を繰り返しの命令にする。REP でなければ `None`。
///
/// 私用の印も中間バイトも無いものだけを受ける。回数は最初のパラメーターの最初の値で、無いか 0 なら 1。
/// サブパラメーターの 2 つ目以降と、2 つ目以降のパラメーターは読み捨てる。
#[inline]
pub(in crate::terminal) fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    if marker.is_some() || !intermediates.is_empty() {
        return None;
    }
    match ControlSequence::from_key(CsiKey::new(None, None, action))? {
        ControlSequence::Rep => Some(Command {
            count: count(params),
            params,
        }),
        _ => None,
    }
}

/// REP の繰り返しの上限。
const MAX_REPEAT: usize = 65535;

/// 字を 1 つ書く。文字集合（`charsets`）は読むだけ。
#[inline]
pub(in crate::terminal) fn print(charsets: &Charsets, mut text: TextWriter<'_>, c: char) {
    text.put(charsets.map(c));
}

/// REP。字はここでは書かず、持ち越し（`pending`）に置く（書き込みの繰り返しが 1 つずつ書く）。回数の上限も
/// ここで決める。直前の字（`last`）は読むだけ。
pub(in crate::terminal) fn repeat(
    last: &LastChar,
    pending: &mut Option<Pending>,
    command: Command<'_>,
) {
    if let Some(ch) = last.repeatable() {
        *pending = Some(Pending::Repeat {
            ch,
            left: (command.count as usize).min(MAX_REPEAT),
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::terminal::decode::testing::{decode_all_splits, ps, Ev};

    /// 回数の書き方を変えながら REP を続けて送る。省略と 0 は 1 回、
    /// 複数の値があれば先頭を回数として扱い、元の引数は命令ごとにそのまま残す。
    #[test]
    fn count_uses_first_value() {
        assert_eq!(
            decode_all_splits(b"\x1b[4294967295b\x1b[;5b"),
            vec![
                Ev::Repeat {
                    count: u32::MAX,
                    params: ps(&[&[u32::MAX]])
                },
                Ev::Repeat {
                    count: 1,
                    params: ps(&[&[0], &[5]])
                },
            ]
        );
    }
}
