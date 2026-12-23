//! マウスポインターの形（kitty の mouse pointer shapes、OSC 22）の検査。形の積み重ね・問い合わせの答え・
//! 主画面と代替画面・RIS を見る。命令の読み取りと返答の書き出しは `src/protocols/external/window/pointer_shape.rs` の
//! 単体テストが確かめる。

use super::*;

/// 出口に入った返答。
fn reply(t: &mut Terminal) -> String {
    String::from_utf8(t.take_output()).unwrap()
}

/// 何も指定していなければ、形は無い。
#[test]
fn nothing_set_means_no_shape() {
    let t = term(5, 20);
    assert_eq!(t.pointer_shape(), None);
}

/// `=` があってもなくても、形を指定する。
#[test]
fn set_with_and_without_equals() {
    let mut t = term(5, 20);
    w(&mut t, "\x1b]22;pointer\x1b\\");
    assert_eq!(t.pointer_shape(), Some("pointer"));
    w(&mut t, "\x1b]22;=crosshair\x07");
    assert_eq!(t.pointer_shape(), Some("crosshair"));
}

/// 空の指定は既定の形に戻し、積み重ねも空にする。
#[test]
fn empty_set_resets_to_default() {
    let mut t = term(5, 20);
    w(
        &mut t,
        "\x1b]22;>wait\x1b\\\x1b]22;>help\x1b\\\x1b]22;\x1b\\",
    );
    assert_eq!(t.pointer_shape(), None);
    // 積み重ねも空になっている
    w(&mut t, "\x1b]22;<\x1b\\");
    assert_eq!(t.pointer_shape(), None);
}

/// 指定は、積み重ねのいちばん上を置き換える。
#[test]
fn set_replaces_the_top_of_the_stack() {
    let mut t = term(5, 20);
    w(
        &mut t,
        "\x1b]22;>wait\x1b\\\x1b]22;>help\x1b\\\x1b]22;text\x1b\\",
    );
    assert_eq!(t.pointer_shape(), Some("text"));
    w(&mut t, "\x1b]22;<\x1b\\");
    assert_eq!(t.pointer_shape(), Some("wait"));
}

/// `>` で積み、`<` で下ろす。`<` のあとの名前は読まない。
#[test]
fn push_and_pop() {
    let mut t = term(5, 20);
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

/// 積み重ねは 32 まで持ち、超えたらいちばん下を捨てる。
#[test]
fn full_stack_drops_the_bottom() {
    let mut t = term(5, 20);
    w(&mut t, "\x1b]22;>help\x1b\\");
    for _ in 0..32 {
        w(&mut t, "\x1b]22;>wait\x1b\\");
    }
    for _ in 0..32 {
        w(&mut t, "\x1b]22;<\x1b\\");
    }
    // `help` は押し出されている
    assert_eq!(t.pointer_shape(), None);
}

/// 知らない名前と読めないバイト列は捨て、形を変えない。
#[test]
fn unknown_names_are_dropped() {
    let mut t = term(5, 20);
    w(&mut t, "\x1b]22;pointer\x1b\\\x1b]22;no-such-name\x1b\\");
    assert_eq!(t.pointer_shape(), Some("pointer"));
    w(&mut t, "\x1b]22;>nope,wait,Pointer, \x1b\\");
    assert_eq!(t.pointer_shape(), Some("wait"));
    w(&mut t, "\x1b]22;<\x1b\\");
    assert_eq!(t.pointer_shape(), Some("pointer"));
    t.write(b"\x1b]22;\xff\xfe\x1b\\");
    assert_eq!(t.pointer_shape(), Some("pointer"));
}

/// `__current__` の問い合わせは、いまの形（無ければ 0）を答え、問い合わせと同じ終端で返す。
#[test]
fn query_current() {
    let mut t = term(5, 20);
    w(&mut t, "\x1b]22;?__current__\x1b\\");
    assert_eq!(reply(&mut t), "\x1b]22;0\x1b\\");
    w(&mut t, "\x1b]22;>wait\x1b\\\x1b]22;?__current__\x07");
    assert_eq!(reply(&mut t), "\x1b]22;wait\x07");
}

/// 名前ごとに対応するかを答え、`__default__`・`__grabbed__` には決まった形を答える。
#[test]
fn query_support_and_specials() {
    let mut t = term(5, 20);
    w(&mut t, "\x1b]22;?pointer,crosshair,no-such-name,wait\x1b\\");
    assert_eq!(reply(&mut t), "\x1b]22;1,1,0,1\x1b\\");
    w(&mut t, "\x1b]22;?__default__,__grabbed__\x1b\\");
    assert_eq!(reply(&mut t), "\x1b]22;text,default\x1b\\");
}

/// 仕様の形の名前は、どれも指定できる。
#[test]
fn every_spec_name_is_supported() {
    let mut t = term(5, 20);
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

/// 主画面と代替画面は、別の積み重ねを持つ。
#[test]
fn main_and_alternate_screens_have_separate_stacks() {
    let mut t = term(5, 20);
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

/// RIS は両方の画面の積み重ねを空にする。
#[test]
fn reset_empties_both_stacks() {
    let mut t = term(5, 20);
    w(&mut t, "\x1b]22;>wait\x1b\\\x1b[?1049h\x1b]22;>help\x1b\\");
    w(&mut t, "\x1bc");
    assert_eq!(t.pointer_shape(), None);
    w(&mut t, "\x1b[?1049h");
    assert_eq!(t.pointer_shape(), None);
}

/// マウスの報告のモードと形は、互いに変えない。
#[test]
fn independent_of_mouse_reporting() {
    let mut t = term(5, 20);
    w(&mut t, "\x1b]22;pointer\x1b\\");
    assert!(!t.mouse_reporting());
    assert_eq!(t.pointer_shape(), Some("pointer"));
    w(&mut t, "\x1b[?1000h\x1b[?1006h\x1b]22;>wait\x1b\\");
    assert!(t.mouse_reporting());
    assert_eq!(t.pointer_shape(), Some("wait"));
    w(&mut t, "\x1b[?1000l");
    assert_eq!(t.pointer_shape(), Some("wait"));
}
