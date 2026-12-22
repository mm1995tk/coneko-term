//! 字（`Print`）と、直前の字の繰り返しの命令（REP）の読み取りと実行、REP で繰り返す直前の字（[`LastChar`]）。
//!
//! 字は、文字集合で置き換えて画面に書き、REP のために覚える（[`print()`]・[`put`]）。シェルが入力を受けている
//! 行に印を付けることは、シェルの入力の状態を持つ端末（`crate::terminal`）が、字を書いたあとにする。
//! REP は構文だけで決まること（機能・数の省略値）を [`from_csi`] で読み、何を繰り返すか（直前の表示した字）と
//! 繰り返す回数の上限は [`repeat`] が決める。字はその場では書かず、[`Repeat`] を返す（書き込みの繰り返しが
//! 1 つずつ書く）。

use super::charsets::Charsets;
use crate::screen::Screen;
use crate::support::vt::parser::Params;
use crate::support::vt::sequence::count;
use terminal_control_functions::ecma48::{ControlSequence, CsiKey};
use unicode_width::UnicodeWidthChar;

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

/// 直前に書いた字（REP で繰り返す）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LastChar(Option<char>);

impl LastChar {
    /// 書いた字を覚える。
    #[inline]
    fn remember(&mut self, c: char) {
        self.0 = Some(c);
    }

    /// 忘れる（RIS、OSC 66 の大きさを変えた字のあと）。
    pub(crate) fn forget(&mut self) {
        self.0 = None;
    }

    /// REP で繰り返す字。幅 0 の字（結合文字など）は前の字に足されるだけなので、繰り返さない。
    fn repeatable(&self) -> Option<char> {
        self.0.filter(|c| c.width() != Some(0))
    }
}

/// 字を 1 つ書く。文字集合（`charsets`）は読むだけ。字の書き込みは最も熱い経路なので、呼ぶ所に展開させる。
#[inline]
pub(crate) fn print(charsets: &Charsets, last: &mut LastChar, screen: &mut Screen, c: char) {
    put(last, screen, charsets.map(c));
}

/// 文字集合で置き換え済みの字を 1 つ書き、REP のために覚える（OSC 66 のふつうの字もこれで書く）。
#[inline]
pub(crate) fn put(last: &mut LastChar, screen: &mut Screen, c: char) {
    screen.print(c);
    last.remember(c);
}

/// REP の繰り返しの上限。
const MAX_REPEAT: usize = 65535;

/// REP で書く字と回数（[`repeat`] が返す）。端末が持ち越しに置き、1 字ずつ書く。繰り返しの字は
/// 行に印を付けず、直前の字も変えない（今までどおり）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Repeat {
    /// 繰り返す字。
    pub(crate) ch: char,
    /// 書く回数（上限で切り詰めたもの、1 以上）。
    pub(crate) count: usize,
}

/// REP。字はここでは書かず、書く字と回数を返す。回数の上限もここで決める。直前の字（`last`）は読むだけ。
/// 繰り返せる字が無ければ `None`。
pub(crate) fn repeat(last: &LastChar, command: Command<'_>) -> Option<Repeat> {
    last.repeatable().map(|ch| Repeat {
        ch,
        count: (command.count as usize).min(MAX_REPEAT),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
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
        print(&Charsets::default(), &mut last, &mut screen, 'a');
        assert_eq!(repeat(&last, rep(3)), Some(Repeat { ch: 'a', count: 3 }));
        assert_eq!(
            repeat(&last, rep(u32::MAX)),
            Some(Repeat {
                ch: 'a',
                count: MAX_REPEAT
            })
        );
        put(&mut last, &mut screen, '\u{301}');
        assert_eq!(repeat(&last, rep(1)), None);
        last.forget();
        assert_eq!(repeat(&last, rep(1)), None);
    }
}
