//! ポインターの形の命令のテスト。期待値はバイトのリテラルで書く。

use super::*;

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
