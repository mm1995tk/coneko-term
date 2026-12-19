//! kitty のマウスのポインターの形の命令（OSC 22）と、問い合わせへの返答の書き出し。
//!
//! 操作・形の名前・問い合わせの名前・返答の値の定義は `terminal-control-functions` の `kitty::pointer_shape` の
//! ものを使う。形の積み重ね（主画面と代替画面）・積み重ねの深さ・問い合わせにどう答えるかは端末本体が持つ。

use terminal_control_functions::kitty::pointer_shape::{Operation, NAME_SEPARATOR, NO_SHAPE};
use terminal_control_functions::kitty::OperatingSystemCommand as KittyOsc;

use crate::osc;
pub use crate::osc::Terminator;
/// 形の名前・問い合わせの名前・対応の有無（[`Names`]・[`QueryItem`]・[`Answer`]）。
pub use terminal_control_functions::kitty::pointer_shape::{QueryName, Shape, Support};

/// ポインターの形の OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// OSC の番号（Ps）。22。
    pub const NUMBER: u32 = KittyOsc::PointerShape.number();

    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        Self::NUMBER
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`22;>wait` など）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        osc::split(self.data).1
    }

    /// OSC の終わり。
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// 本文を読む。次のときは `None`（何もしない）。
    ///
    /// - Ps の後に `;` が無い。
    /// - 本文が UTF-8 でない。
    /// - 問い合わせ（`?`）で、名前が 1 つも無い（本文が `?` だけ）。
    pub fn request(self) -> Option<Request<'a>> {
        let sep = self.data.iter().position(|&b| b == b';')?;
        let text = std::str::from_utf8(&self.data[sep + 1..]).ok()?;
        let (op, rest) = match text
            .as_bytes()
            .first()
            .and_then(|&b| Operation::from_byte(b))
        {
            Some(op) => (op, &text[1..]),
            None => (Operation::Set, text),
        };
        Some(match op {
            Operation::Set => Request::Set(Names { rest }),
            Operation::Push => Request::Push(Names { rest }),
            Operation::Pop => Request::Pop,
            Operation::Query => {
                if rest.is_empty() {
                    return None;
                }
                Request::Query(QueryNames { rest })
            }
        })
    }
}

/// 読んだ本文。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request<'a> {
    /// `=`（または操作の字が無い）。いまの形を変える。名前が空（空白だけを含む）なら積み重ねを空にする
    /// （[`Names::is_blank`]）。そうでなければ、最初の知っている名前で一番上を置き換える（空なら積む）。
    Set(Names<'a>),
    /// `>`。知っている名前を順に積む。
    Push(Names<'a>),
    /// `<`。一番上を降ろす。
    Pop,
    /// `?`。名前ごとに答える。
    Query(QueryNames<'a>),
}

/// `,` で区切った形の名前。前後の空白を除いて読み、知らない名前は飛ばす。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Names<'a> {
    rest: &'a str,
}

impl<'a> Names<'a> {
    /// 名前が空か（空白だけを含む）。
    pub fn is_blank(self) -> bool {
        self.rest.trim().is_empty()
    }
}

impl<'a> IntoIterator for Names<'a> {
    type Item = Shape;
    type IntoIter = ShapeIter<'a>;

    fn into_iter(self) -> ShapeIter<'a> {
        ShapeIter(self.rest.split(char::from(NAME_SEPARATOR)))
    }
}

/// [`Names`] の知っている形を順に返す。
#[derive(Debug, Clone)]
pub struct ShapeIter<'a>(std::str::Split<'a, char>);

impl Iterator for ShapeIter<'_> {
    type Item = Shape;

    fn next(&mut self) -> Option<Shape> {
        self.0
            .by_ref()
            .find_map(|n| Shape::from_name(n.trim().as_bytes()))
    }
}

/// 問い合わせの `,` で区切った名前。空白は除かない（` text` は知らない名前）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryNames<'a> {
    rest: &'a str,
}

impl<'a> IntoIterator for QueryNames<'a> {
    type Item = QueryItem;
    type IntoIter = QueryIter<'a>;

    fn into_iter(self) -> QueryIter<'a> {
        QueryIter(self.rest.split(char::from(NAME_SEPARATOR)))
    }
}

/// [`QueryNames`] の名前を 1 つずつ返す。
#[derive(Debug, Clone)]
pub struct QueryIter<'a>(std::str::Split<'a, char>);

impl Iterator for QueryIter<'_> {
    type Item = QueryItem;

    fn next(&mut self) -> Option<QueryItem> {
        let n = self.0.next()?.as_bytes();
        Some(match QueryName::from_name(n) {
            Some(q) => QueryItem::Name(q),
            None => QueryItem::Shape(Shape::from_name(n)),
        })
    }
}

/// 問い合わせの名前 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryItem {
    /// `__current__`・`__default__`・`__grabbed__`。形の名前を答える。
    Name(QueryName),
    /// 形の名前。知らない名前なら `None`。対応するかを答える。
    Shape(Option<Shape>),
}

/// 問い合わせの名前 1 つへの答え。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// 対応するか（`0`・`1`）。
    Support(Support),
    /// 形の名前。
    Shape(Shape),
    /// 形が無い（`__current__` で積み重ねが空）。
    NoShape,
}

/// 問い合わせへの返答（`ESC ] 22 ; 答え,答え,… 終わり`）を `out` の後ろに書く。答えは名前と同じ順に並べる。
pub fn write_query_reply(
    out: &mut Vec<u8>,
    answers: impl IntoIterator<Item = Answer>,
    terminator: Terminator,
) {
    osc::write_start(out);
    out.extend_from_slice(Command::NUMBER.to_string().as_bytes());
    out.push(b';');
    for (i, answer) in answers.into_iter().enumerate() {
        if i > 0 {
            out.push(NAME_SEPARATOR);
        }
        match answer {
            Answer::Support(s) => out.push(s.byte()),
            Answer::Shape(s) => out.extend_from_slice(s.name().as_bytes()),
            Answer::NoShape => out.extend_from_slice(NO_SHAPE.as_bytes()),
        }
    }
    terminator.write(out);
}

/// OSC の中身をポインターの形の命令にする。Ps（最初の `;` の前）がちょうど 22 でなければ `None`
/// （`022` のような先頭が `0` の 2 桁以上のものも `None`）。中身が読めない形でも `Some` を返す
/// （読めないことは [`Command::request`] が表す）。
#[inline]
pub fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    match KittyOsc::from_number(osc::number(osc::split(data).0)?) {
        Some(KittyOsc::PointerShape) => Some(Command {
            data,
            terminator: Terminator::from_bell(bell_terminated),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
