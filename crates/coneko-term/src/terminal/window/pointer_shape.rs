//! kitty の mouse pointer shapes（OSC 22）: 命令の読み取りと問い合わせへの返答の書き出し、形の積み重ね。
//! <https://sw.kovidgoyal.net/kitty/pointer-shapes/>
//!
//! 操作・形の名前・問い合わせの名前・返答の値の定義は `terminal-control-functions` の `kitty::pointer_shape` の
//! ものを使う。本文を読むことと返答のバイト列を書くことに加えて、形を主画面と代替画面で別々の積み重ねに持つことと、
//! 問い合わせに何を答えるかを決めることをする。空なら、使う形は呼ぶ側（ブラウザー）の自由。マウスの報告が
//! 有効かどうかには関わらない。

use terminal_control_functions::kitty::pointer_shape::{Operation, NAME_SEPARATOR, NO_SHAPE};
use terminal_control_functions::kitty::OperatingSystemCommand as KittyOsc;

use crate::support::vt::osc;
use crate::support::vt::osc::Terminator;
use crate::terminal::state::Sink;
use crate::terminal::Terminal;
/// 形の名前・問い合わせの名前・対応の有無（[`Names`]・[`QueryItem`]・[`Answer`]）。
use terminal_control_functions::kitty::pointer_shape::{QueryName, Shape, Support};

/// ポインターの形の OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// OSC の番号（Ps）。22。
    pub const NUMBER: u32 = KittyOsc::PointerShape as u32;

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
            .and_then(|&b| Operation::try_from(b).ok())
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
            .find_map(|n| Shape::try_from(n.trim().as_bytes()).ok())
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
        Some(match QueryName::try_from(n) {
            Ok(q) => QueryItem::Name(q),
            Err(n) => QueryItem::Shape(Shape::try_from(n).ok()),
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
pub(in crate::terminal) fn write_query_reply(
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
            Answer::Support(s) => out.push(u8::from(s)),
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
pub(in crate::terminal) fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    match KittyOsc::try_from(osc::number(osc::split(data).0)?) {
        Ok(KittyOsc::PointerShape) => Some(Command {
            data,
            terminator: Terminator::from_bell(bell_terminated),
        }),
        _ => None,
    }
}

// ---- 形の積み重ね ----

/// 積み重ねの最大の長さ（仕様の下限は 16）。あふれたら一番下を捨てる。
pub(in crate::terminal) const MAX_STACK: usize = 32;

/// `__default__` に答える形。
const DEFAULT_SHAPE: Shape = Shape::Text;
/// `__grabbed__` に答える形。
const GRABBED_SHAPE: Shape = Shape::Default;

/// 主画面（0）と代替画面（1）の形の積み重ね。
#[derive(Debug, Default)]
pub(in crate::terminal) struct PointerShapes {
    stacks: [Vec<Shape>; 2],
}

impl PointerShapes {
    /// 両方の積み重ねを空にする。
    pub(in crate::terminal) fn clear(&mut self) {
        self.stacks = Default::default();
    }

    /// 画面 `alt` の今の形（積み重ねの一番上）。空なら `None`。
    pub(in crate::terminal) fn current(&self, alt: bool) -> Option<&'static str> {
        self.stacks[usize::from(alt)].last().map(|s| s.name())
    }

    /// 画面 `alt` の積み重ねに、読んだ本文を当てる。問い合わせなら、名前ごとの答えを同じ順に返す。
    pub(in crate::terminal) fn apply(
        &mut self,
        alt: bool,
        request: Request<'_>,
    ) -> Option<Vec<Answer>> {
        let stack = &mut self.stacks[usize::from(alt)];
        match request {
            Request::Set(names) => {
                if names.is_blank() {
                    stack.clear();
                } else if let Some(shape) = names.into_iter().next() {
                    match stack.last_mut() {
                        Some(top) => *top = shape,
                        None => stack.push(shape),
                    }
                }
                None
            }
            Request::Push(names) => {
                for shape in names {
                    if stack.len() >= MAX_STACK {
                        stack.remove(0);
                    }
                    stack.push(shape);
                }
                None
            }
            Request::Pop => {
                stack.pop();
                None
            }
            Request::Query(names) => {
                let current = stack.last().copied();
                let answers = names
                    .into_iter()
                    .map(|item| match item {
                        QueryItem::Name(QueryName::Current) => {
                            current.map_or(Answer::NoShape, Answer::Shape)
                        }
                        QueryItem::Name(QueryName::Default) => Answer::Shape(DEFAULT_SHAPE),
                        QueryItem::Name(QueryName::Grabbed) => Answer::Shape(GRABBED_SHAPE),
                        QueryItem::Shape(Some(_)) => Answer::Support(Support::Supported),
                        QueryItem::Shape(None) => Answer::Support(Support::Unsupported),
                    })
                    .collect();
                Some(answers)
            }
        }
    }
}

/// OSC 22。`alt` は今の画面が代替画面か。問い合わせには返事を出す。
pub(in crate::terminal) fn osc(
    shapes: &mut PointerShapes,
    alt: bool,
    mut sink: Sink<'_>,
    command: Command<'_>,
) {
    let Some(request) = command.request() else {
        return;
    };
    if let Some(answers) = shapes.apply(alt, request) {
        let mut reply = Vec::new();
        write_query_reply(&mut reply, answers, command.terminator());
        sink.reply_bytes(&reply);
    }
}

// ---- 呼ぶ側の API ----

impl Terminal {
    /// OSC 22 で決まった、いまのポインターの形（CSS の `cursor` の値）。今の画面のもので、
    /// 決まっていなければ `None`（形は呼ぶ側の自由）。
    pub fn pointer_shape(&self) -> Option<&'static str> {
        self.state
            .pointer_shapes
            .current(self.state.screen.is_alt_screen())
    }
}

#[cfg(test)]
mod tests {
    //! ポインターの形の命令の読み取りと返答のバイト列（期待値はバイトのリテラルで書く）と、仕様の例どおりの
    //! 積み重ねの動き。

    use super::*;
    use crate::terminal::decode::testing::{decode_all_splits, typed_osc};
    use crate::terminal::*;

    fn request(data: &'static [u8]) -> Option<Request<'static>> {
        from_osc(data, true).expect("OSC 22").request()
    }

    fn shapes(names: Names<'_>) -> Vec<&'static str> {
        names.into_iter().map(Shape::name).collect()
    }

    #[test]
    fn number_must_be_exactly_22() {
        assert!(from_osc(b"22;text", true).is_some());
        assert!(from_osc(b"22", true).is_some());
        for data in [&b"022;text"[..], b"2;text", b"222;x", b"", b";22"] {
            assert_eq!(from_osc(data, true), None, "{data:?}");
        }
        let c = from_osc(b"22;>wait", false).unwrap();
        assert_eq!(c.number(), 22);
        assert_eq!(c.data(), b"22;>wait");
        assert_eq!(c.text(), b">wait");
        assert_eq!(c.terminator(), Terminator::St);
    }

    #[test]
    fn operations() {
        match request(b"22;pointer") {
            Some(Request::Set(n)) => assert_eq!(shapes(n), ["pointer"]),
            other => panic!("{other:?}"),
        }
        match request(b"22;=bogus, help ,wait") {
            Some(Request::Set(n)) => {
                assert!(!n.is_blank());
                assert_eq!(shapes(n), ["help", "wait"]);
            }
            other => panic!("{other:?}"),
        }
        match request(b"22;>wait,,text") {
            Some(Request::Push(n)) => assert_eq!(shapes(n), ["wait", "text"]),
            other => panic!("{other:?}"),
        }
        assert_eq!(request(b"22;<"), Some(Request::Pop));
        assert_eq!(request(b"22;<text"), Some(Request::Pop));
        for blank in [&b"22;"[..], b"22;=", b"22;= ", b"22;=\t"] {
            match request(blank) {
                Some(Request::Set(n)) => assert!(n.is_blank(), "{blank:?}"),
                other => panic!("{blank:?} {other:?}"),
            }
        }
        match request(b"22;=bogus") {
            Some(Request::Set(n)) => {
                assert!(!n.is_blank());
                assert!(shapes(n).is_empty());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn unreadable_requests() {
        assert_eq!(request(b"22"), None);
        assert_eq!(request(b"22;\xff"), None);
        assert_eq!(request(b"22;?"), None);
    }

    #[test]
    fn query_names_are_not_trimmed() {
        let Some(Request::Query(q)) =
            request(b"22;?__current__,__default__,__grabbed__,text, text,bogus,")
        else {
            panic!()
        };
        assert_eq!(
            q.into_iter().collect::<Vec<_>>(),
            vec![
                QueryItem::Name(QueryName::Current),
                QueryItem::Name(QueryName::Default),
                QueryItem::Name(QueryName::Grabbed),
                QueryItem::Shape(Some(Shape::Text)),
                QueryItem::Shape(None),
                QueryItem::Shape(None),
                QueryItem::Shape(None),
            ]
        );
    }

    #[test]
    fn query_reply_bytes() {
        let mut out = Vec::new();
        write_query_reply(
            &mut out,
            [
                Answer::Shape(Shape::Crosshair),
                Answer::Support(Support::Supported),
                Answer::Support(Support::Unsupported),
                Answer::NoShape,
            ],
            Terminator::Bel,
        );
        assert_eq!(out, b"\x1b]22;crosshair,1,0,0\x07");
        out.clear();
        write_query_reply(&mut out, [Answer::Shape(Shape::ZoomOut)], Terminator::St);
        assert_eq!(out, b"\x1b]22;zoom-out\x1b\\");
    }

    /// ポインターの形の OSC が型付きの命令になり、先頭にゼロのある番号は未解釈のまま届く。
    #[test]
    fn pointer_shape_osc_is_typed() {
        let kinds = typed_osc(&decode_all_splits(b"\x1b]22;>wait\x07\x1b]022;x\x07"));
        let s = |v: &str| v.to_string();
        assert_eq!(
            kinds,
            vec![
                (
                    "pointer",
                    b"22;>wait".to_vec(),
                    true,
                    s("Some(Push(Names { rest: \"wait\" }))")
                ),
                ("raw", b"022;x".to_vec(), true, s("")),
            ]
        );
    }

    fn term() -> Terminal {
        Terminal::new(5, 20)
    }

    fn w(t: &mut Terminal, s: &str) {
        t.write(s.as_bytes());
    }

    fn reply(t: &mut Terminal) -> String {
        String::from_utf8(t.take_output()).unwrap()
    }

    #[test]
    fn nothing_set_means_no_shape() {
        let t = term();
        assert_eq!(t.pointer_shape(), None);
    }

    #[test]
    fn set_with_and_without_equals() {
        let mut t = term();
        w(&mut t, "\x1b]22;pointer\x1b\\");
        assert_eq!(t.pointer_shape(), Some("pointer"));
        w(&mut t, "\x1b]22;=crosshair\x07");
        assert_eq!(t.pointer_shape(), Some("crosshair"));
    }

    #[test]
    fn empty_set_resets_to_default() {
        let mut t = term();
        w(
            &mut t,
            "\x1b]22;>wait\x1b\\\x1b]22;>help\x1b\\\x1b]22;\x1b\\",
        );
        assert_eq!(t.pointer_shape(), None);
        // 積み重ねも空になっている
        w(&mut t, "\x1b]22;<\x1b\\");
        assert_eq!(t.pointer_shape(), None);
    }

    #[test]
    fn set_replaces_the_top_of_the_stack() {
        let mut t = term();
        w(
            &mut t,
            "\x1b]22;>wait\x1b\\\x1b]22;>help\x1b\\\x1b]22;text\x1b\\",
        );
        assert_eq!(t.pointer_shape(), Some("text"));
        w(&mut t, "\x1b]22;<\x1b\\");
        assert_eq!(t.pointer_shape(), Some("wait"));
    }

    #[test]
    fn push_and_pop() {
        let mut t = term();
        w(&mut t, "\x1b]22;>wait\x1b\\");
        assert_eq!(t.pointer_shape(), Some("wait"));
        w(&mut t, "\x1b]22;>pointer,move\x1b\\");
        assert_eq!(t.pointer_shape(), Some("move"));
        w(&mut t, "\x1b]22;<\x1b\\");
        assert_eq!(t.pointer_shape(), Some("pointer"));
        // 名前は読まない
        w(&mut t, "\x1b]22;<nonsense\x1b\\");
        assert_eq!(t.pointer_shape(), Some("wait"));
        w(&mut t, "\x1b]22;<\x1b\\\x1b]22;<\x1b\\");
        assert_eq!(t.pointer_shape(), None);
    }

    #[test]
    fn full_stack_drops_the_bottom() {
        let mut t = term();
        w(&mut t, "\x1b]22;>help\x1b\\");
        for _ in 0..MAX_STACK {
            w(&mut t, "\x1b]22;>wait\x1b\\");
        }
        for _ in 0..MAX_STACK {
            w(&mut t, "\x1b]22;<\x1b\\");
        }
        // `help` は押し出されている
        assert_eq!(t.pointer_shape(), None);
    }

    #[test]
    fn unknown_names_are_dropped() {
        let mut t = term();
        w(&mut t, "\x1b]22;pointer\x1b\\\x1b]22;no-such-name\x1b\\");
        assert_eq!(t.pointer_shape(), Some("pointer"));
        w(&mut t, "\x1b]22;>nope,wait,Pointer, \x1b\\");
        assert_eq!(t.pointer_shape(), Some("wait"));
        w(&mut t, "\x1b]22;<\x1b\\");
        assert_eq!(t.pointer_shape(), Some("pointer"));
        t.write(b"\x1b]22;\xff\xfe\x1b\\");
        assert_eq!(t.pointer_shape(), Some("pointer"));
    }

    #[test]
    fn query_current() {
        let mut t = term();
        w(&mut t, "\x1b]22;?__current__\x1b\\");
        assert_eq!(reply(&mut t), "\x1b]22;0\x1b\\");
        w(&mut t, "\x1b]22;>wait\x1b\\\x1b]22;?__current__\x07");
        assert_eq!(reply(&mut t), "\x1b]22;wait\x07");
    }

    #[test]
    fn query_support_and_specials() {
        let mut t = term();
        w(&mut t, "\x1b]22;?pointer,crosshair,no-such-name,wait\x1b\\");
        assert_eq!(reply(&mut t), "\x1b]22;1,1,0,1\x1b\\");
        w(&mut t, "\x1b]22;?__default__,__grabbed__\x1b\\");
        assert_eq!(reply(&mut t), "\x1b]22;text,default\x1b\\");
    }

    #[test]
    fn every_spec_name_is_supported() {
        let mut t = term();
        // 仕様の形の名前（CSS の `cursor` の値）。
        const SHAPES: [&str; 30] = [
            "alias",
            "cell",
            "copy",
            "crosshair",
            "default",
            "e-resize",
            "ew-resize",
            "grab",
            "grabbing",
            "help",
            "move",
            "n-resize",
            "ne-resize",
            "nesw-resize",
            "no-drop",
            "not-allowed",
            "ns-resize",
            "nw-resize",
            "nwse-resize",
            "pointer",
            "progress",
            "s-resize",
            "se-resize",
            "sw-resize",
            "text",
            "vertical-text",
            "w-resize",
            "wait",
            "zoom-in",
            "zoom-out",
        ];
        for name in SHAPES {
            w(&mut t, &format!("\x1b]22;{name}\x1b\\"));
            assert_eq!(t.pointer_shape(), Some(name));
        }
    }

    #[test]
    fn main_and_alternate_screens_have_separate_stacks() {
        let mut t = term();
        w(&mut t, "\x1b]22;>wait\x1b\\");
        w(&mut t, "\x1b[?1049h");
        assert_eq!(t.pointer_shape(), None);
        w(&mut t, "\x1b]22;>help\x1b\\");
        assert_eq!(t.pointer_shape(), Some("help"));
        w(&mut t, "\x1b]22;?__current__\x1b\\");
        assert_eq!(reply(&mut t), "\x1b]22;help\x1b\\");
        w(&mut t, "\x1b[?1049l");
        assert_eq!(t.pointer_shape(), Some("wait"));
        w(&mut t, "\x1b[?1049h");
        assert_eq!(t.pointer_shape(), Some("help"));
    }

    #[test]
    fn reset_empties_both_stacks() {
        let mut t = term();
        w(&mut t, "\x1b]22;>wait\x1b\\\x1b[?1049h\x1b]22;>help\x1b\\");
        w(&mut t, "\x1bc");
        assert_eq!(t.pointer_shape(), None);
        w(&mut t, "\x1b[?1049h");
        assert_eq!(t.pointer_shape(), None);
    }

    #[test]
    fn independent_of_mouse_reporting() {
        let mut t = term();
        w(&mut t, "\x1b]22;pointer\x1b\\");
        assert!(!t.mouse_reporting());
        assert_eq!(t.pointer_shape(), Some("pointer"));
        w(&mut t, "\x1b[?1000h\x1b[?1006h\x1b]22;>wait\x1b\\");
        assert!(t.mouse_reporting());
        assert_eq!(t.pointer_shape(), Some("wait"));
        w(&mut t, "\x1b[?1000l");
        assert_eq!(t.pointer_shape(), Some("wait"));
    }
}
