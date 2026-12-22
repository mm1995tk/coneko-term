//! 文字と行の挿入・削除の命令（ICH・DCH・IL・DL）。
//!
//! 構文だけで決まること（機能・数の省略値）をここで読む。挿入と削除の範囲（スクロール範囲・画面の端・
//! 空いた所を埋める属性）は端末本体が決める。
//!
//! 値の定義は `terminal-control-functions` の ECMA-48 のものを使う。

use crate::vt::parser::Params;
use crate::vt::sequence::count;
use terminal_control_functions::ecma48::{ControlSequence, CsiKey};

/// 挿入・削除の命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 何をするか。値の解釈はここで済んでいる。
    pub function: Function,
    /// 元のパラメーター。省略と明示の `0`、余分なパラメーターなどの書き方の違いを、構文に戻せるように残す。
    ///
    /// 値の解釈は [`Command::function`] で済んでいるので、端末は読み直さない。
    pub params: &'a Params,
}

/// 挿入と削除の操作。数はどれも省略値（省略か 0 なら 1）を当てた後の値で、1 以上。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// ICH（INSERT CHARACTER、`CSI Pn @`）。今の位置に空白を挿入し、右の字を右へ送る。
    InsertCharacters(u32),
    /// DCH（DELETE CHARACTER、`CSI Pn P`）。今の位置から字を削除し、右の字を左へ詰める。
    DeleteCharacters(u32),
    /// IL（INSERT LINE、`CSI Pn L`）。今の行に空行を挿入し、下の行を下へ送る。
    InsertLines(u32),
    /// DL（DELETE LINE、`CSI Pn M`）。今の行から行を削除し、下の行を上へ詰める。
    DeleteLines(u32),
}

impl Function {
    /// この操作のキー（終端バイト）。
    pub const fn key(self) -> CsiKey {
        match self {
            Function::InsertCharacters(_) => ControlSequence::Ich.key(),
            Function::DeleteCharacters(_) => ControlSequence::Dch.key(),
            Function::InsertLines(_) => ControlSequence::Il.key(),
            Function::DeleteLines(_) => ControlSequence::Dl.key(),
        }
    }
}

/// CSI を挿入・削除の命令にする。そうでなければ `None`。
///
/// 私用の印も中間バイトも無いものだけを受ける。数は最初のパラメーターの最初の値で、無いか 0 なら 1。
/// サブパラメーターの 2 つ目以降と、2 つ目以降のパラメーターは読み捨てる。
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
    let function = match ControlSequence::from_key(CsiKey::new(None, None, action))? {
        ControlSequence::Ich => Function::InsertCharacters(count(params)),
        ControlSequence::Dch => Function::DeleteCharacters(count(params)),
        ControlSequence::Il => Function::InsertLines(count(params)),
        ControlSequence::Dl => Function::DeleteLines(count(params)),
        _ => return None,
    };
    Some(Command { function, params })
}

#[cfg(test)]
mod tests {
    use super::Function;
    use crate::terminal::decode::testing::{decode_all_splits, ps, Ev};

    /// 回数の書き方を変えながら挿入・削除の命令を続けて送る。省略と 0 は 1 回、
    /// 複数の値があれば先頭を回数として扱い、元の引数は命令ごとにそのまま残す。
    #[test]
    fn count_commands_route_by_final_byte() {
        use Function as E;
        assert_eq!(
            decode_all_splits(b"\x1b[@\x1b[0P\x1b[;L\x1b[0;9M"),
            vec![
                Ev::Edit {
                    function: E::InsertCharacters(1),
                    params: ps(&[])
                },
                Ev::Edit {
                    function: E::DeleteCharacters(1),
                    params: ps(&[&[0]])
                },
                Ev::Edit {
                    function: E::InsertLines(1),
                    params: ps(&[&[0], &[0]])
                },
                Ev::Edit {
                    function: E::DeleteLines(1),
                    params: ps(&[&[0], &[9]])
                },
            ]
        );
    }
}
