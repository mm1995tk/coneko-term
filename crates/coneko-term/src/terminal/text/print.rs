//! 字（`Print`）・REP の実行。
//!
//! 字を書く処理そのものは [`super::text_writer`] にある。ここは、文字集合で字を置き換えて渡すことと、
//! REP の字を持ち越しに置くことだけをする。

use super::charsets::Charsets;
use super::text_writer::{LastChar, TextWriter};
use crate::terminal::pending::Pending;
use coneko_term_codec::command::screen::repeat;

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
    command: repeat::Command<'_>,
) {
    if let Some(ch) = last.repeatable() {
        *pending = Some(Pending::Repeat {
            ch,
            left: (command.count as usize).min(MAX_REPEAT),
        });
    }
}
