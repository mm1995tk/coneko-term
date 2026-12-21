//! OSC の検査。タイトルとアイコン名のイベント、登録した OSC のイベント、それ以外の OSC を見る。

use super::*;
use coneko_term::Event;

/// OSC 2・1・0 はタイトル・アイコン名・両方のイベントになり、BEL と ST のどちらで終わってもよい。
#[test]
fn osc_titles() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b]2;hello\x07\x1b]1;icon\x1b\\\x1b]0;both\x07");
    assert_eq!(
        t.take_events(),
        vec![
            Event::Title("hello".into()),
            Event::IconName("icon".into()),
            Event::IconName("both".into()),
            Event::Title("both".into()),
        ]
    );
}

/// タイトルは UTF-8 として読み、最初の `;` より後の `;` はタイトルの一部にする。
#[test]
fn osc_title_utf8_and_semicolons() {
    let mut t = term(2, 10);
    t.write("\x1b]2;日本語;x\x07".as_bytes());
    assert_eq!(t.take_events(), vec![Event::Title("日本語;x".into())]);
}

/// 登録していない OSC（OSC 8 など）と、データの無い OSC 2 は、イベントにせず画面にも書かない。
#[test]
fn osc_other_is_dropped() {
    let mut t = term(2, 10);
    w(
        &mut t,
        "\x1b]8;;http://example.com\x07x\x1b]8;;\x07\x1b]2\x07",
    );
    assert!(t.take_events().is_empty());
    assert_eq!(text(&t, 0), "x");
}

/// 登録した OSC は番号とデータのイベントになり、タイトルの OSC も登録すれば横取りできる。登録を解くと元に戻る。
#[test]
fn registered_osc_becomes_event() {
    let mut t = Terminal::new(3, 10);
    t.register_osc(133);
    t.register_osc(2);
    t.write(b"\x1b]133;A;x=1\x07\x1b]133\x07\x1b]2;t\x07\x1b]1;i\x07");
    assert_eq!(
        t.take_events(),
        vec![
            Event::Osc {
                ident: 133,
                data: b"A;x=1".to_vec()
            },
            Event::Osc {
                ident: 133,
                data: vec![]
            },
            Event::Osc {
                ident: 2,
                data: b"t".to_vec()
            },
            Event::IconName("i".into()),
        ]
    );
    t.unregister_osc(2);
    t.write(b"\x1b]2;u\x07");
    assert_eq!(t.take_events(), vec![Event::Title("u".into())]);
}
