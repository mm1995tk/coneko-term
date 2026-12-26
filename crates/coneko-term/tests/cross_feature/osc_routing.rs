//! OSC の入口（番号の読み分けと、呼ぶ側が登録した番号の転送）と、題名（OSC 0・1・2）・ポインターの形（OSC 22）・
//! 字の大きさ（OSC 66）・プログラムの状態（OSC 7501）の各機能を通して検査する。
//!
//! 入口が知らない番号を捨てること、登録した番号は各機能に渡さずに転送すること、返答の終端を各機能が
//! 要求に合わせることは、どれか 1 つの機能の型だけでは確かめられない。1 つの OSC の読み方と返答のバイト列は、
//! 各機能のファイル（`src/protocols/external/window/title.rs`・`external/window/pointer_shape.rs`・
//! `display/text/text_sizing.rs`・`external/program_status.rs`）の単体テストが確かめる。

use super::*;

#[test]
fn unknown_numbers_do_nothing() {
    let mut t = term(5, 20);
    let before = format!("{:?}", t.screen());
    let ev = events(
        &mut t,
        b"\x1b]3;x\x07\x1b]9999;x\x07\x1b];x\x07\x1b]4294967298;x\x07\x1b]+2;x\x07\x1b]x;y\x07",
    );
    assert_eq!(ev, vec![]);
    assert!(t.take_output().is_empty());
    assert_eq!(format!("{:?}", t.screen()), before);
    assert_eq!(t.pointer_shape(), None);
}

/// 番号は 10 進の数として読むので、先頭に 0 があっても同じ機能に届く。
#[test]
fn leading_zeros_do_not_change_the_number() {
    let mut t = term(5, 20);
    t.write(b"\x1b]022;?text\x07");
    assert_eq!(t.take_output(), b"\x1b]22;1\x07");
}

#[test]
fn registered_numbers_are_forwarded_without_being_run() {
    let mut t = term(5, 20);
    for ident in [0, 1, 2, 22, 66, 7501] {
        t.register_osc(ident);
    }
    let before = format!("{:?}", t.screen());
    let ev = events(
        &mut t,
        b"\x1b]0;a\x07\x1b]1;b\x07\x1b]2\x07\x1b]02;c\x07\x1b]22;>wait\x07\x1b]22;?text\x07\x1b]66;s=2;ab\x07\x1b]7501;?\x07\x1b]7501;state=done\x07",
    );
    let osc = |ident: u32, data: &[u8]| Event::Osc {
        ident,
        data: data.to_vec(),
    };
    assert_eq!(
        ev,
        vec![
            osc(0, b"a"),
            osc(1, b"b"),
            osc(2, b""),
            // 先頭が 0 の Ps（02）も、番号 2 として転送する
            osc(2, b"c"),
            osc(22, b">wait"),
            osc(22, b"?text"),
            osc(66, b"s=2;ab"),
            osc(7501, b"?"),
            osc(7501, b"state=done"),
        ]
    );
    // 実行しないので、返事も字も形も記録も無い
    assert!(t.take_output().is_empty());
    assert_eq!(format!("{:?}", t.screen()), before);
    assert_eq!(t.pointer_shape(), None);
    assert!(t.program_status().is_empty());
}

#[test]
fn query_replies_use_the_request_terminator() {
    let mut t = term(5, 20);
    t.write(b"\x1b]22;?text\x07\x1b]22;?text\x1b\\");
    assert_eq!(t.take_output(), b"\x1b]22;1\x07\x1b]22;1\x1b\\");
    t.write(b"\x1b]7501;?\x07");
    assert_eq!(
        t.take_output(),
        b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x07"
    );
}
