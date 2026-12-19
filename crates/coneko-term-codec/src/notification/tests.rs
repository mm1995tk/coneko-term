//! 通知の命令のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

use super::*;

fn chunk_of(data: &[u8]) -> Option<Chunk<'_>> {
    from_osc(data, false).expect("99").chunk()
}

fn one(data: &[u8]) -> Chunk<'_> {
    chunk_of(data).expect("読める塊")
}

#[test]
fn numbers() {
    let c = from_osc(b"99;;hi", true).unwrap();
    assert_eq!(c.number(), 99);
    assert_eq!(Command::NUMBER, 99);
    assert_eq!(c.text(), b";hi");
    assert_eq!(c.data(), b"99;;hi");
    assert_eq!(c.terminator(), Terminator::Bel);
    for other in [&b"099;;hi"[..], b"98;;", b"", b"9"] {
        assert_eq!(from_osc(other, false), None, "{other:?}");
    }
    // `;` が無ければ読まない（`99;` は空の塊）
    assert_eq!(from_osc(b"99", false).unwrap().chunk(), None);
    assert!(from_osc(b"99;", false).unwrap().chunk().is_some());
}

#[test]
fn defaults() {
    let c = one(b"99;;Hello; world");
    assert_eq!(c.id, "");
    assert!(c.done);
    assert_eq!(c.payload_type, PayloadType::Title);
    assert_eq!(c.base64, None);
    assert_eq!(c.actions, None);
    assert_eq!(c.when, None);
    assert_eq!(c.urgency, None);
    assert_eq!(c.report_close, None);
    assert_eq!(c.timeout, None);
    assert_eq!(c.app_name, None);
    assert_eq!(c.sound, None);
    assert_eq!(c.icon_cache_id, None);
    assert_eq!(c.payload, b"Hello; world");
    assert_eq!(c.types().count(), 0);
}

#[test]
fn keys() {
    let c = one(
        b"99;i=a.1:d=0:p=body:e=1:a=-focus,report:o=invisible:u=2:c=1:w=-1:f=YXBw:s=c25k:g=img:t=dA==:n=bg==:t=dTI=;x",
    );
    assert_eq!(c.id, "a.1");
    assert!(!c.done);
    assert_eq!(c.payload_type, PayloadType::Body);
    assert_eq!(c.base64, Some(true));
    assert_eq!(
        c.actions,
        Some(Actions {
            focus: false,
            report: true
        })
    );
    assert_eq!(c.when, Some(When::Invisible));
    assert_eq!(c.urgency, Some(2));
    assert_eq!(c.report_close, Some(true));
    assert_eq!(c.timeout, Some(-1));
    assert_eq!(c.app_name, Some("YXBw"));
    assert_eq!(c.sound, Some("c25k"));
    assert_eq!(c.icon_cache_id, Some("img"));
    assert_eq!(c.types().collect::<Vec<_>>(), ["dA==", "dTI="]);
    assert_eq!(c.icon_names().collect::<Vec<_>>(), ["bg=="]);
}

#[test]
fn values_out_of_range_are_skipped() {
    let c = one(b"99;d=0:d=2:e=1:e=x:o=unfocused:o=bogus:u=1:u=3:c=1:c=9:w=5:w=-2:g=ok:g=:g=b\\d:a=focus,zzz;");
    assert!(!c.done);
    assert_eq!(c.base64, Some(true));
    assert_eq!(c.when, Some(When::Unfocused));
    assert_eq!(c.urgency, Some(1));
    assert_eq!(c.report_close, Some(true));
    assert_eq!(c.timeout, Some(5));
    assert_eq!(c.icon_cache_id, Some("ok"));
    assert_eq!(c.actions, Some(Actions::default()));
    // 後の `a` が勝ち、既定から当て直す
    assert_eq!(
        one(b"99;a=report:a=-focus;").actions,
        Some(Actions {
            focus: false,
            report: false
        })
    );
    // 長いキー・`=` の無いものは読み飛ばす
    assert_eq!(one(b"99;ii=x:i:zz;").id, "");
}

#[test]
fn payload_types() {
    for (name, t) in [
        (&b"title"[..], PayloadType::Title),
        (b"body", PayloadType::Body),
        (b"close", PayloadType::Close),
        (b"?", PayloadType::Query),
        (b"alive", PayloadType::Alive),
        (b"icon", PayloadType::Icon),
        (b"buttons", PayloadType::Buttons),
    ] {
        let data = [&b"99;p="[..], name, b";"].concat();
        assert_eq!(one(&data).payload_type, t);
    }
}

#[test]
fn rejected_chunks() {
    assert_eq!(chunk_of(b"99;p=bogus;x"), None);
    assert_eq!(chunk_of(b"99;i=a b;x"), None);
    assert_eq!(chunk_of(b"99;i=ok:i=\x1b;x"), None);
    assert_eq!(chunk_of(b"99;i=\xff;x"), None);
}

#[test]
fn buttons_split() {
    assert_eq!(buttons("").count(), 0);
    assert_eq!(buttons("Yes").collect::<Vec<_>>(), ["Yes"]);
    assert_eq!(
        buttons("Yes\u{2028}No\u{2028}").collect::<Vec<_>>(),
        ["Yes", "No", ""]
    );
}

fn out(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut v = Vec::new();
    f(&mut v);
    v
}

#[test]
fn replies() {
    assert_eq!(
        out(|o| write_activated(o, "1", None)),
        b"\x1b]99;i=1;\x1b\\"
    );
    assert_eq!(
        out(|o| write_activated(o, "1", Some(2))),
        b"\x1b]99;i=1;2\x1b\\"
    );
    assert_eq!(out(|o| write_activated(o, "", None)), b"\x1b]99;i=0;\x1b\\");
    assert_eq!(out(|o| write_activated(o, "bad\x1b", None)), b"");
    assert_eq!(out(|o| write_closed(o, "1")), b"\x1b]99;i=1:p=close;\x1b\\");
    assert_eq!(out(|o| write_closed(o, "")), b"\x1b]99;i=0:p=close;\x1b\\");
    assert_eq!(out(|o| write_closed(o, "a:b")), b"");
    assert_eq!(
        out(|o| write_alive_reply(o, "9", &["a", "b c", "d"])),
        b"\x1b]99;i=9:p=alive;a,d\x1b\\"
    );
    assert_eq!(
        out(|o| write_alive_reply::<&str>(o, "", &[])),
        b"\x1b]99;p=alive;\x1b\\"
    );
    assert_eq!(out(|o| write_alive_reply::<&str>(o, ";", &[])), b"");
}

#[test]
fn query_reply() {
    assert_eq!(
        out(|o| write_query_reply(o, "", &NotificationSupport::default())),
        b"\x1b]99;p=?;o=always\x1b\\"
    );
    let s = NotificationSupport {
        actions: vec!["focus".into(), "report".into()],
        when: vec!["always".into(), "unfocused".into()],
        payloads: vec!["title".into(), "?".into(), "x;y".into()],
        urgencies: vec![0, 1, 2],
        close_report: true,
        timeout: true,
        sounds: vec!["system".into()],
        types: vec![";".into()],
    };
    assert_eq!(
        out(|o| write_query_reply(o, "q", &s)),
        &b"\x1b]99;i=q:p=?;a=focus,report:c=1:o=always,unfocused:p=title,?,xy:s=system:u=0,1,2:w=1\x1b\\"[..]
    );
    assert_eq!(out(|o| write_query_reply(o, "\x07", &s)), b"");
}
