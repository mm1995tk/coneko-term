//! クリップボードの命令のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

use super::*;

fn request(data: &[u8]) -> Option<Request<'_>> {
    from_osc(data, false).expect("52 か 5522").request()
}

fn sel(data: &[u8]) -> Selection<'_> {
    match request(data) {
        Some(Request::Selection(s)) => s,
        other => panic!("{other:?}"),
    }
}

fn pkt(data: &[u8]) -> Packet<'_> {
    match request(data) {
        Some(Request::Packet(p)) => p,
        other => panic!("{other:?}"),
    }
}

#[test]
fn numbers() {
    let c = from_osc(b"52;c;?", true).unwrap();
    assert_eq!(c.function(), Function::Selection);
    assert_eq!(c.number(), 52);
    assert_eq!(c.text(), b"c;?");
    assert_eq!(c.data(), b"52;c;?");
    assert_eq!(c.terminator(), Terminator::Bel);
    let c = from_osc(b"5522;type=read", false).unwrap();
    assert_eq!(c.function(), Function::Kitty);
    assert_eq!(c.number(), 5522);
    assert_eq!(c.terminator(), Terminator::St);
    for other in [
        &b"052;c;?"[..],
        b"05522;type=read",
        b"53;c;?",
        b"5523;",
        b"",
        b"x",
    ] {
        assert_eq!(from_osc(other, false), None, "{other:?}");
    }
    // `;` が無ければ、命令ではあるが中身は読まない
    assert_eq!(from_osc(b"52", false).unwrap().request(), None);
    assert_eq!(from_osc(b"5522", false).unwrap().request(), None);
}

#[test]
fn selection_locations() {
    let s = sel(b"52;c;?");
    assert_eq!(s.selection, b"c");
    assert_eq!(s.location, Some(ClipboardLocation::Clipboard));
    assert_eq!(s.data, SelectionData::Query);
    assert_eq!(s.reply_selection(), b"c");
    let s = sel(b"52;;aGk=");
    assert_eq!(s.location, Some(ClipboardLocation::Clipboard));
    assert_eq!(s.data, SelectionData::Write(b"aGk="));
    assert_eq!(s.reply_selection(), b"c");
    assert_eq!(sel(b"52;pc;?").location, Some(ClipboardLocation::Clipboard));
    assert_eq!(sel(b"52;p;?").location, Some(ClipboardLocation::Primary));
    assert_eq!(sel(b"52;s0;?").location, Some(ClipboardLocation::Primary));
    assert_eq!(sel(b"52;s0;?").reply_selection(), b"s0");
    assert_eq!(sel(b"52;q;?").location, None);
    assert_eq!(sel(b"52;01234567;?").location, None);
    // `?` のほかに字があれば書き込み
    assert_eq!(sel(b"52;c;??").data, SelectionData::Write(b"??"));
    assert_eq!(sel(b"52;c;").data, SelectionData::Write(b""));
}

#[test]
fn selection_rejections() {
    assert_eq!(request(b"52;c"), None);
    assert_eq!(request(b"52;"), None);
    assert_eq!(request(b"52;x;?"), None);
    assert_eq!(request(b"52;c8;?"), None);
    assert_eq!(request(b"52;C;?"), None);
}

#[test]
fn packet_keys() {
    let p = pkt(b"5522;type=wdata:id=a b:mime=dGV4dC9wbGFpbg==;aGk=");
    assert_eq!(p.kind, Some(Type::WriteData));
    assert_eq!(p.id, "a b");
    assert_eq!(p.location, Some(ClipboardLocation::Clipboard));
    assert_eq!(p.mime, Some("dGV4dC9wbGFpbg=="));
    assert_eq!(p.payload, b"aGk=");
    // 後のキーが勝つ。`=` の無いもの・知らないキーは読み飛ばす
    let p = pkt(b"5522;type=read:type=write:loc=primary:junk:pw=x:id=1:id=2");
    assert_eq!(p.kind, Some(Type::Write));
    assert_eq!(p.id, "2");
    assert_eq!(p.location, Some(ClipboardLocation::Primary));
    assert_eq!(p.payload, b"");
    assert_eq!(pkt(b"5522;type=walias").kind, Some(Type::WriteAlias));
    assert_eq!(pkt(b"5522;type=read").kind, Some(Type::Read));
    assert_eq!(pkt(b"5522;type=bogus").kind, None);
    assert_eq!(pkt(b"5522;").kind, None);
    assert_eq!(
        pkt(b"5522;loc=").location,
        Some(ClipboardLocation::Clipboard)
    );
    assert_eq!(pkt(b"5522;loc=secondary").location, None);
    // ペイロードの中の `;` はペイロードのまま
    assert_eq!(pkt(b"5522;type=wdata;a;b").payload, b"a;b");
    // メタデータが UTF-8 でなければ読まない
    assert_eq!(request(b"5522;type=read:id=\xff;"), None);
}

#[test]
fn decoded_contents() {
    assert_eq!(clean_id("a b\x1b[c_+.-日"), "abc_+.-");
    assert_eq!(mime(b"text/plain"), Some("text/plain"));
    assert_eq!(mime(b""), None);
    assert_eq!(mime(b"text plain"), None);
    assert_eq!(mime(b"text\tplain"), None);
    assert_eq!(mime(b"text\x7f"), None);
    assert_eq!(mime(b"\xff"), None);

    let m = mime_types(b"text/plain  image/png\t\nx").unwrap();
    assert_eq!(
        m.iter().collect::<Vec<_>>(),
        ["text/plain", "image/png", "x"]
    );
    assert!(!m.is_list_request());
    // 規格の区切り（空白 1 字）でも分ける
    let sep = terminal_control_functions::kitty::clipboard::MIME_SEPARATOR;
    let joined = [b"a".as_slice(), &[sep], b"b"].concat();
    assert_eq!(mime_types(&joined).unwrap().iter().count(), 2);
    assert!(mime_types(b".").unwrap().is_list_request());
    assert!(mime_types(b" . ").unwrap().is_list_request());
    assert!(!mime_types(b". .").unwrap().is_list_request());
    assert!(!mime_types(b".x").unwrap().is_list_request());
    assert_eq!(mime_types(b"").unwrap().iter().count(), 0);
    assert_eq!(mime_types(b"\xff"), None);
}

fn out(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut v = Vec::new();
    f(&mut v);
    v
}

#[test]
fn write_replies() {
    assert_eq!(
        out(|o| write_write_reply(o, "", Ok(()))),
        b"\x1b]5522;type=write:status=DONE\x1b\\"
    );
    assert_eq!(
        out(|o| write_write_reply(o, "a b", Err(ClipboardWriteError::Eperm))),
        b"\x1b]5522;type=write:status=EPERM:id=ab\x1b\\"
    );
    for (e, code) in [
        (ClipboardWriteError::Eio, &b"EIO"[..]),
        (ClipboardWriteError::Einval, b"EINVAL"),
        (ClipboardWriteError::Enosys, b"ENOSYS"),
        (ClipboardWriteError::Ebusy, b"EBUSY"),
        (ClipboardWriteError::Efbig, b"EFBIG"),
    ] {
        let want = [&b"\x1b]5522;type=write:status="[..], code, b"\x1b\\"].concat();
        assert_eq!(out(|o| write_write_reply(o, "", Err(e))), want);
    }
}

#[test]
fn read_replies() {
    assert_eq!(
        out(|o| write_read_error(o, "i", ClipboardReadError::Enosys)),
        b"\x1b]5522;type=read:status=ENOSYS:id=i\x1b\\"
    );
    assert_eq!(
        out(|o| write_read_error(o, "", ClipboardReadError::Eperm)),
        b"\x1b]5522;type=read:status=EPERM\x1b\\"
    );
    assert_eq!(
        out(|o| write_read_error(o, "", ClipboardReadError::Ebusy)),
        b"\x1b]5522;type=read:status=EBUSY\x1b\\"
    );
    assert_eq!(
        out(|o| write_read_data_reply(o, "i", [("text/plain", &b"hi"[..])])),
        &b"\x1b]5522;type=read:status=OK:id=i\x1b\\\
           \x1b]5522;type=read:status=DATA:mime=dGV4dC9wbGFpbg==:id=i;aGk=\x1b\\\
           \x1b]5522;type=read:status=DONE:id=i\x1b\\"[..]
    );
    assert_eq!(
        out(|o| write_read_data_reply(o, "", [("a/b", &b""[..])])),
        &b"\x1b]5522;type=read:status=OK\x1b\\\
           \x1b]5522;type=read:status=DATA:mime=YS9i\x1b\\\
           \x1b]5522;type=read:status=DONE\x1b\\"[..]
    );
    assert_eq!(
        out(|o| write_read_data_reply(o, "", [])),
        &b"\x1b]5522;type=read:status=OK\x1b\\\x1b]5522;type=read:status=DONE\x1b\\"[..]
    );
    assert_eq!(
        out(|o| write_read_types_reply(o, "", &["text/plain", "image/png"])),
        &b"\x1b]5522;type=read:status=OK\x1b\\\
           \x1b]5522;type=read:status=DATA:mime=Lg==;dGV4dC9wbGFpbiBpbWFnZS9wbmc=\x1b\\\
           \x1b]5522;type=read:status=DONE\x1b\\"[..]
    );
    assert_eq!(
        out(|o| write_read_types_reply::<&str>(o, "", &[])),
        &b"\x1b]5522;type=read:status=OK\x1b\\\x1b]5522;type=read:status=DONE\x1b\\"[..]
    );
}

#[test]
fn data_is_split_into_4096_byte_packets() {
    let data = vec![0u8; 4096 * 2 + 1];
    let o = out(|o| write_read_data_reply(o, "", [("a/b", &data[..])]));
    let text = String::from_utf8(o).unwrap();
    let sizes: Vec<usize> = text
        .split("\x1b\\")
        .filter(|p| p.contains("status=DATA"))
        .map(|p| {
            crate::base64::decode(p.rsplit(';').next().unwrap().as_bytes())
                .unwrap()
                .len()
        })
        .collect();
    assert_eq!(sizes, [4096, 4096, 1]);
}

#[test]
fn selection_reply() {
    assert_eq!(
        out(|o| write_selection_reply(o, b"c", b"hi", Terminator::Bel)),
        b"\x1b]52;c;aGk=\x07"
    );
    assert_eq!(
        out(|o| write_selection_reply(o, b"p", b"", Terminator::St)),
        b"\x1b]52;p;\x1b\\"
    );
}
