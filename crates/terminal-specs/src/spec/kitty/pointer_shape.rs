//! kitty のマウスのポインターの形（kitty の文書「Mouse pointer shapes」、
//! <https://sw.kovidgoyal.net/kitty/pointer-shapes/>）の値。
//!
//! 列は `OSC 22 ; 操作 名前,名前,… ST`（[`super::OperatingSystemCommand::PointerShape`]）。操作は [`Operation`]
//! で、省くと `=`。形の名前は CSS の `cursor` の値と同じ（[`Shape`]）。仕様が「実装してもよい」とする xterm の
//! 古い名前（`X11/cursorfont.h`）の別名は持たない。
//!
//! 問い合わせ（`?`）には、名前ごとに対応するか（[`Support`]）、[`QueryName`] ならその形の名前を、同じ順に
//! `,` で並べて答える。積み重ねの深さは端末が決め、[`MIN_STACK_DEPTH`] 以上にする。

use super::OperatingSystemCommand;
use crate::spec::xterm::{write_osc, OscTerminator};
use crate::support::WriteSequence;

/// 名前どうしの区切り。返答の値どうしの区切りにも使う。
pub const NAME_SEPARATOR: u8 = b',';

byte_enum! {
    /// 本文の先頭の字。
    pub enum Operation {
        /// `=`。いまの形を変える（一番上を置き換える）。
        Set = b'=',
        /// `>`。形を積む。最後の名前がいまの形になる。
        Push = b'>',
        /// `<`。一番上の形を降ろす。名前は読まない。
        Pop = b'<',
        /// `?`。対応といまの形を問い合わせる。
        Query = b'?',
    }
}

impl Operation {
    /// OSC 22 の Pt を受け取り、操作と、その後ろの名前の並びを返す。操作の字が省かれていれば、操作は [`Self::Set`]、
    /// 名前の並びは全体になる。
    pub fn split(text: &str) -> (Self, &str) {
        let operation = text.bytes().next().and_then(|b| Self::try_from(b).ok());
        match operation {
            Some(operation) => (operation, &text[1..]),
            None => (Self::Set, text),
        }
    }
}

name_enum! {
    /// 形の名前（CSS の `cursor` の値）。
    pub enum Shape {
        /// `alias`。
        Alias = "alias",
        /// `cell`。
        Cell = "cell",
        /// `copy`。
        Copy = "copy",
        /// `crosshair`。
        Crosshair = "crosshair",
        /// `default`。
        Default = "default",
        /// `e-resize`。
        EResize = "e-resize",
        /// `ew-resize`。
        EwResize = "ew-resize",
        /// `grab`。
        Grab = "grab",
        /// `grabbing`。
        Grabbing = "grabbing",
        /// `help`。
        Help = "help",
        /// `move`。
        Move = "move",
        /// `n-resize`。
        NResize = "n-resize",
        /// `ne-resize`。
        NeResize = "ne-resize",
        /// `nesw-resize`。
        NeswResize = "nesw-resize",
        /// `no-drop`。
        NoDrop = "no-drop",
        /// `not-allowed`。
        NotAllowed = "not-allowed",
        /// `ns-resize`。
        NsResize = "ns-resize",
        /// `nw-resize`。
        NwResize = "nw-resize",
        /// `nwse-resize`。
        NwseResize = "nwse-resize",
        /// `pointer`。
        Pointer = "pointer",
        /// `progress`。
        Progress = "progress",
        /// `s-resize`。
        SResize = "s-resize",
        /// `se-resize`。
        SeResize = "se-resize",
        /// `sw-resize`。
        SwResize = "sw-resize",
        /// `text`。
        Text = "text",
        /// `vertical-text`。
        VerticalText = "vertical-text",
        /// `w-resize`。
        WResize = "w-resize",
        /// `wait`。
        Wait = "wait",
        /// `zoom-in`。
        ZoomIn = "zoom-in",
        /// `zoom-out`。
        ZoomOut = "zoom-out",
    }
    "形の名前"
}

name_enum! {
    /// 問い合わせで、対応の有無の代わりに形の名前を答えさせる名前。
    pub enum QueryName {
        /// `__current__`。いまの形。積み重ねが空なら [`NO_SHAPE`]。
        Current = "__current__",
        /// `__default__`。既定の形。
        Default = "__default__",
        /// `__grabbed__`。マウスを掴んだ（報告している）ときの形。
        Grabbed = "__grabbed__",
    }
    "名前"
}

/// 問い合わせの名前 1 つ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryItem {
    /// `__current__`・`__default__`・`__grabbed__`。形の名前を答える。
    Name(QueryName),

    /// 形の名前。[`Shape`] に無い名前なら `None`。対応するか（[`Support`]）を答える。
    Shape(Option<Shape>),
}

impl QueryItem {
    /// 問い合わせに書かれた名前 1 つを読む。
    pub fn parse(name: &str) -> Self {
        match QueryName::try_from(name.as_bytes()) {
            Ok(name) => Self::Name(name),
            Err(name) => Self::Shape(Shape::try_from(name).ok()),
        }
    }
}

byte_enum! {
    /// 問い合わせへの返答で、形の名前に対応するか。
    pub enum Support {
        /// `0`。対応しない。
        Unsupported = b'0',
        /// `1`。対応する。
        Supported = b'1',
    }
}

/// `__current__` への返答で、積み重ねが空なことを表すもの。
pub const NO_SHAPE: &str = "0";

/// 問い合わせの名前 1 つへの答え。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// 形の名前に対応するか。
    Support(Support),

    /// 形の名前。
    Shape(Shape),

    /// 積み重ねが空で、いまの形が無い（[`NO_SHAPE`]）。
    NoShape,
}

/// 問い合わせへの返答（`OSC 22 ; 答え,答え,… ST`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryReply<'a> {
    /// 名前ごとの答え。問い合わせの名前と同じ順に並べる。
    pub answers: &'a [Answer],

    /// OSC の終わり。
    pub terminator: OscTerminator,
}

impl WriteSequence for QueryReply<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        write_osc(
            out,
            OperatingSystemCommand::PointerShape,
            self.terminator,
            |out| {
                for (i, answer) in self.answers.iter().enumerate() {
                    if i > 0 {
                        out.extend([NAME_SEPARATOR]);
                    }
                    match answer {
                        Answer::Support(support) => out.extend([u8::from(*support)]),
                        Answer::Shape(shape) => out.extend(shape.name().bytes()),
                        Answer::NoShape => out.extend(NO_SHAPE.bytes()),
                    }
                }
            },
        );
    }
}

/// 積み重ねの深さの下限。端末はこれ以上の深さを持ち、あふれたら一番下を捨てる。
pub const MIN_STACK_DEPTH: usize = 16;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_bytes;
    use crate::test_support::check_names;

    #[test]
    fn bytes_match_the_fixed_lists() {
        check_bytes::<Operation>(b"=><?");
        check_bytes::<Support>(b"01");
    }

    #[test]
    fn names_match_the_fixed_lists() {
        check_names(
            &[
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
            ],
            &["auto", "none", "hand", "e_resize"],
            |b| Shape::try_from(b).map(Shape::name),
        );
        check_names(
            &["__current__", "__default__", "__grabbed__"],
            &["current", "__Current__", "__active__"],
            |b| QueryName::try_from(b).map(QueryName::name),
        );
    }

    #[test]
    fn omitted_operation_is_set() {
        for (text, expected) in [
            ("=wait", (Operation::Set, "wait")),
            (">wait,text", (Operation::Push, "wait,text")),
            ("<", (Operation::Pop, "")),
            ("?__current__", (Operation::Query, "__current__")),
            ("wait", (Operation::Set, "wait")),
            ("", (Operation::Set, "")),
            ("形", (Operation::Set, "形")),
        ] {
            assert_eq!(Operation::split(text), expected, "{text}");
        }
    }

    #[test]
    fn query_names_and_shapes() {
        for (name, expected) in [
            ("__current__", QueryItem::Name(QueryName::Current)),
            ("text", QueryItem::Shape(Some(Shape::Text))),
            ("default", QueryItem::Shape(Some(Shape::Default))),
            ("no-such-name", QueryItem::Shape(None)),
            ("", QueryItem::Shape(None)),
        ] {
            assert_eq!(QueryItem::parse(name), expected, "{name}");
        }
    }

    #[test]
    fn query_replies_are_written() {
        let reply = |answers, terminator| {
            crate::test_support::written(|out| {
                QueryReply {
                    answers,
                    terminator,
                }
                .write(out)
            })
        };
        assert_eq!(
            reply(
                &[
                    Answer::Shape(Shape::Crosshair),
                    Answer::Support(Support::Supported),
                    Answer::Support(Support::Unsupported),
                    Answer::NoShape,
                ],
                OscTerminator::Bel,
            ),
            b"\x1b]22;crosshair,1,0,0\x07"
        );
        assert_eq!(
            reply(&[Answer::Shape(Shape::ZoomOut)], OscTerminator::St),
            b"\x1b]22;zoom-out\x1b\\"
        );
    }

    #[test]
    fn spec_constants() {
        assert_eq!(NAME_SEPARATOR, b',');
        assert_eq!(NO_SHAPE, "0");
        assert_eq!(MIN_STACK_DEPTH, 16);
    }
}
