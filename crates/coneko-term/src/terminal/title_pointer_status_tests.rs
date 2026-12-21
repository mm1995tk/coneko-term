//! 題名（OSC 0・1・2）・ポインターの形（OSC 22）・字の大きさ（OSC 66）・プログラムの状態（OSC 7501）の、
//! 既存のケース・知らない番号・登録した OSC への転送・分けた入力のテスト。
//! 1 つの OSC の読み方と返答のバイト列は、`coneko_term_codec::command` の
//! `window::title`・`window::pointer_shape`・`text::text_sizing`・`shell::program_status` のテストが確かめる。

use super::{Event, Terminal};

fn events(t: &mut Terminal, input: &[u8]) -> Vec<Event> {
    t.write(input);
    t.take_events()
}

/// 書いた後のイベント・PTY への出力・画面・ポインターの形（どれも `Debug` の書き方）。
fn run(input: &[u8], cuts: impl IntoIterator<Item = usize>) -> (String, Vec<u8>, String) {
    let mut t = Terminal::new(5, 20);
    let mut from = 0;
    for cut in cuts.into_iter().chain([input.len()]) {
        t.write(&input[from..cut]);
        from = cut;
    }
    (
        format!("{:?}", t.take_events()),
        t.take_output(),
        format!("{:?} {:?}", t.screen(), t.pointer_shape()),
    )
}

const MIXED: &[u8] = b"\x1b]0;t\xffi\x07\x1b]1;icon\x1b\\\x1b]2\x07\
\x1b]22;>wait,help\x07\x1b]22;?__current__,text,bogus\x1b\\\x1b]22;<\x07\
\x1b]66;s=2;ab\x07\x1b]66;w=2:s=2;c\x1b\\x\x1b]66;;plain\x07\
\x1b]7501;?\x1b\\\x1b]7501;id=a/b:state=blocked:kind=auth:progress=7:title=dA\x07\x1b]7501;id=a:state=clear\x07";

#[test]
fn title_and_icon_name() {
    let mut t = Terminal::new(5, 20);
    assert_eq!(
        events(&mut t, b"\x1b]0;both\x07"),
        vec![Event::IconName("both".into()), Event::Title("both".into())]
    );
    assert_eq!(
        events(&mut t, b"\x1b]1;icon\x1b\\\x1b]2;title;x\x07\x1b]2;\x07"),
        vec![
            Event::IconName("icon".into()),
            Event::Title("title;x".into()),
            Event::Title("".into()),
        ]
    );
    // UTF-8 でない字は置き換える
    assert_eq!(
        events(&mut t, b"\x1b]2;a\xffb\x07"),
        vec![Event::Title("a\u{fffd}b".into())]
    );
    // `;` が無いものは何もしない
    assert_eq!(events(&mut t, b"\x1b]0\x07\x1b]1\x07\x1b]2\x07"), vec![]);
}

#[test]
fn unknown_numbers_do_nothing() {
    let mut t = Terminal::new(5, 20);
    let before = format!("{:?}", t.screen());
    let ev = events(
        &mut t,
        b"\x1b]3;x\x07\x1b]9999;x\x07\x1b];x\x07\x1b]02;x\x07\x1b]022;?text\x07\x1b]066;s=2;a\x07\x1b]07501;?\x07\x1b]x;y\x07",
    );
    assert_eq!(ev, vec![]);
    assert!(t.take_output().is_empty());
    assert_eq!(format!("{:?}", t.screen()), before);
    assert_eq!(t.pointer_shape(), None);
}

#[test]
fn registered_numbers_are_forwarded_without_being_run() {
    let mut t = Terminal::new(5, 20);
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
            // 先頭が `0` の Ps も、今と同じく番号として転送する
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
fn split_input_gives_the_same_events_replies_and_screen() {
    let whole = run(MIXED, []);
    assert!(whole.0.contains("Title("), "{}", whole.0);
    assert!(whole.0.contains("ProgramStatus("), "{}", whole.0);
    assert!(!whole.1.is_empty());
    // 1 バイトずつ
    assert_eq!(run(MIXED, 1..MIXED.len()), whole);
    // どこで 2 つに分けても
    for cut in 0..=MIXED.len() {
        assert_eq!(run(MIXED, [cut]), whole, "{cut} で分割");
    }
}

#[test]
fn query_replies_use_the_request_terminator() {
    let mut t = Terminal::new(5, 20);
    t.write(b"\x1b]22;?text\x07\x1b]22;?text\x1b\\");
    assert_eq!(t.take_output(), b"\x1b]22;1\x07\x1b]22;1\x1b\\");
    t.write(b"\x1b]7501;?\x07");
    assert_eq!(
        t.take_output(),
        b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x07"
    );
}
