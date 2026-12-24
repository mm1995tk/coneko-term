//! 字（`Print`）と、直前の字の繰り返しの命令（REP）の読み取りと実行。REP で繰り返す直前の字（[`LastChar`]）は
//! 端末の状態（[`crate::terminal::last_char`]）が持つ。
//!
//! 字は、文字集合で置き換えて画面に書き、REP のために覚え、シェルが入力を受けている間（OSC 133 の状態）なら
//! 行に印を付ける（[`print()`]・[`put`]）。端末の状態の文字集合・直前の字・シェルの入力・画面を組み合わせる。
//! REP は構文だけで決まること（機能・数の省略値）を [`from_csi`] で読み、何を繰り返すか（直前の表示した字）と
//! 繰り返す回数の上限は [`repeat`] が決める。字はその場では書かず、[`Repeat`] を返す。入出力の係がそれを持ち、
//! 書き込みの繰り返しごとに [`repeat_step`] で 1 字ずつ書く。

use crate::terminal::charsets::Charsets;
use crate::terminal::last_char::LastChar;
use crate::terminal::screen::Screen;
use crate::terminal::shell_input::{LineMark, ShellInput};
use crate::vt::parser::Params;
use crate::vt::sequence::count;
use terminal_control_functions::ecma48::{ControlSequence, CsiKey};

/// REP（REPEAT、`CSI Pn b`、ECMA-48 8.3.103）。直前の字を、数だけ繰り返す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 繰り返す回数。省略か 0 なら 1。大きい値はそのまま持つ（上限は [`repeat`] が決める）。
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
pub(crate) fn from_csi<'a>(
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

/// 字（`Print`）を 1 つ書く: 文字集合（`charsets`、読むだけ）で置き換えて書き、REP のために覚え、シェルが入力を
/// 受けている間（`shell`、読むだけ）なら字を書いたカーソルの行に印を付ける（[`put`]）。字の書き込みは最も熱い経路
/// なので、呼ぶ所に展開させる。
#[inline(always)]
pub(crate) fn print(
    charsets: &Charsets,
    last: &mut LastChar,
    shell: &ShellInput,
    screen: &mut Screen,
    c: char,
) {
    put(last, shell, screen, charsets.map(c));
}

/// 文字集合で置き換え済みの字を 1 つ書き、REP のために覚え、シェルが入力を受けている間なら行に印を付ける
/// （OSC 66 のふつうの字もこれで書く）。
#[inline]
pub(crate) fn put(last: &mut LastChar, shell: &ShellInput, screen: &mut Screen, c: char) {
    screen.print(c);
    last.remember(c);
    if let Some(LineMark::Input) = shell.line_mark_for_text() {
        screen.mark_input();
    }
}

/// REP の繰り返しの上限。
const MAX_REPEAT: usize = 65535;

/// REP のまだ書いていない分（[`repeat`] が返す）。入出力の係が持ち越しに置き、[`repeat_step`] で 1 字ずつ書く。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Repeat {
    /// 繰り返す字。
    pub(crate) ch: char,
    /// あと何回書くか（初めは、上限で切り詰めた回数。1 以上）。
    pub(crate) left: usize,
}

/// REP。字はここでは書かず、書く字と回数を返す。回数の上限もここで決める。直前の字（`last`）は読むだけ。
/// 繰り返せる字が無ければ `None`。
pub(crate) fn repeat(last: &LastChar, command: Command<'_>) -> Option<Repeat> {
    last.repeatable().map(|ch| Repeat {
        ch,
        left: (command.count as usize).min(MAX_REPEAT),
    })
}

/// REP の字を 1 つ書き、まだ残りがあるかを返す。繰り返しの字は、行に印を付けず、直前の字も変えない。
#[inline]
pub(crate) fn repeat_step(screen: &mut Screen, repeat: &mut Repeat) -> bool {
    screen.print(repeat.ch);
    repeat.left -= 1;
    repeat.left > 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::read_csi;

    /// 回数の書き方を変えながら REP を続けて送る。省略と 0 は 1 回、
    /// 複数の値があれば先頭を回数として扱い、元の引数は命令ごとにそのまま残す。
    #[test]
    fn count_uses_first_value() {
        let got = read_csi(b"\x1b[4294967295b\x1b[;5b", |p, i, m, a| {
            from_csi(p, i, m, a).map(|c| (c.count, c.params.to_groups()))
        });
        assert_eq!(
            got,
            [
                Some((u32::MAX, vec![vec![u32::MAX]])),
                Some((1, vec![vec![0], vec![5]])),
            ]
        );
    }

    /// 書いた字を覚え、幅 0 の字は繰り返さない。回数は上限で切り詰める。
    #[test]
    fn repeat_uses_the_last_printed_char() {
        let mut screen = Screen::new(2, 10);
        let mut last = LastChar::default();
        let params = Params::default();
        let rep = |count| Command {
            count,
            params: &params,
        };
        assert_eq!(repeat(&last, rep(3)), None);
        let shell = ShellInput::default();
        print(&Charsets::default(), &mut last, &shell, &mut screen, 'a');
        assert_eq!(repeat(&last, rep(3)), Some(Repeat { ch: 'a', left: 3 }));
        assert_eq!(
            repeat(&last, rep(u32::MAX)),
            Some(Repeat {
                ch: 'a',
                left: MAX_REPEAT
            })
        );
        put(&mut last, &shell, &mut screen, '\u{301}');
        assert_eq!(repeat(&last, rep(1)), None);
        last.forget();
        assert_eq!(repeat(&last, rep(1)), None);
    }
}
