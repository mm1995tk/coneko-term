//! kitty の mouse pointer shapes（OSC 22）の、形の積み重ね。
//! <https://sw.kovidgoyal.net/kitty/pointer-shapes/>
//!
//! 本文の読み方と返答のバイト列は、コーデック（`coneko_term_codec::command::window::pointer_shape`）が持つ。ここは、形を
//! 主画面と代替画面で別々の積み重ねに持つことと、問い合わせに何を答えるかを決めることだけをする。
//! 空なら、使う形は呼ぶ側（ブラウザー）の自由。マウスの報告が有効かどうかには関わらない。

use crate::terminal::state::Sink;
use crate::terminal::Terminal;
use coneko_term_codec::command::window::pointer_shape::{
    self as codec, Answer, QueryItem, QueryName, Request, Shape, Support,
};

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
    command: codec::Command<'_>,
) {
    let Some(request) = command.request() else {
        return;
    };
    if let Some(answers) = shapes.apply(alt, request) {
        let mut reply = Vec::new();
        codec::write_query_reply(&mut reply, answers, command.terminator());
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
    //! OSC 22（mouse pointer shapes）。仕様の例どおりの動き。

    use super::super::pointer_shape;
    use crate::terminal::*;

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
        for _ in 0..pointer_shape::MAX_STACK {
            w(&mut t, "\x1b]22;>wait\x1b\\");
        }
        for _ in 0..pointer_shape::MAX_STACK {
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
