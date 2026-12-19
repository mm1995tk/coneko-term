//! ファイルの転送の命令のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

use super::*;

fn request_of(data: &[u8]) -> Option<Request<'_>> {
    from_osc(data, false).expect("5113").request()
}

fn written(f: impl FnOnce(&mut Vec<u8>)) -> String {
    let mut out = Vec::new();
    f(&mut out);
    String::from_utf8(out).unwrap()
}

fn start(data: &[u8]) -> Option<Start<'_>> {
    match request_of(data)? {
        Request::Send(s) => Some(s),
        other => panic!("{other:?}"),
    }
}

fn file(data: &[u8]) -> Option<File<'_>> {
    match request_of(data)? {
        Request::File(f) => Some(f),
        other => panic!("{other:?}"),
    }
}

#[test]
fn numbers_and_semicolon() {
    let c = from_osc(b"5113;ac=finish;id=a", true).unwrap();
    assert_eq!(c.number(), 5113);
    assert_eq!(c.text(), b"ac=finish;id=a");
    assert_eq!(c.data(), b"5113;ac=finish;id=a");
    assert_eq!(c.terminator(), Terminator::Bel);
    for other in [&b"05113;ac=finish;id=a"[..], b"5112;", b"", b"511"] {
        assert_eq!(from_osc(other, false), None, "{other:?}");
    }
    assert_eq!(request_of(b"5113"), None);
    assert_eq!(request_of(b"5113;"), None);
}

#[test]
fn actions() {
    assert_eq!(
        request_of(b"5113;ac=finish;id=a"),
        Some(Request::Finish { id: "a" })
    );
    assert_eq!(
        request_of(b"5113;ac=cancel;id=a"),
        Some(Request::Cancel { id: "a" })
    );
    assert_eq!(
        request_of(b"5113;ac=data;id=a;fid=f;d=AQID"),
        Some(Request::Data(Data {
            id: "a",
            file_id: "f",
            data: Some("AQID"),
            end: false
        }))
    );
    assert_eq!(
        request_of(b"5113;ac=end_data;id=a;fid=f"),
        Some(Request::Data(Data {
            id: "a",
            file_id: "f",
            data: None,
            end: true
        }))
    );
    // 端末から送るもの・知らないもの・無いもの
    for bad in [
        &b"5113;ac=status;id=a"[..],
        b"5113;ac=Send;id=a",
        b"5113;id=a",
        b"5113;ac=send",
        b"5113;ac=send;id=",
        b"5113;ac=send;id=a b",
        b"5113;ac=send;id=\xff",
        b"5113;ac=data;id=a",
    ] {
        assert_eq!(request_of(bad), None, "{bad:?}");
    }
}

#[test]
fn start_values() {
    assert_eq!(
        start(b"5113;ac=send;id=s;pw=c2hhMjU2Ong=;q=1;sz=3"),
        Some(Start {
            id: "s",
            bypass: Some("c2hhMjU2Ong="),
            quiet: Quiet::Errors,
            paths: Some(3),
        })
    );
    let s = start(b"5113;ac=send;id=s").unwrap();
    assert_eq!((s.quiet, s.paths, s.bypass), (Quiet::Verbose, None, None));
    assert_eq!(
        start(b"5113;ac=send;id=s;q=2").unwrap().quiet,
        Quiet::Silent
    );
    // `q` は字の並びで比べる
    for bad in [
        &b"5113;ac=send;id=s;q=01"[..],
        b"5113;ac=send;id=s;q=+1",
        b"5113;ac=send;id=s;q=3",
        b"5113;ac=send;id=s;q=",
    ] {
        assert_eq!(start(bad), None, "{bad:?}");
    }
    assert!(matches!(
        request_of(b"5113;ac=receive;id=r;sz=2"),
        Some(Request::Receive(Start { paths: Some(2), .. }))
    ));
}

#[test]
fn integers_take_minus_but_not_plus() {
    let sz = |data: &[u8]| start(data).map(|s| s.paths);
    assert_eq!(sz(b"5113;ac=send;id=s;sz=03"), Some(Some(3)));
    assert_eq!(sz(b"5113;ac=send;id=s;sz=-1"), Some(None));
    assert_eq!(sz(b"5113;ac=send;id=s;sz=-2"), Some(None));
    assert_eq!(sz(b"5113;ac=send;id=s;sz=+3"), None);
    assert_eq!(sz(b"5113;ac=send;id=s;sz=--3"), None);
    assert_eq!(sz(b"5113;ac=send;id=s;sz=-"), None);
    assert_eq!(sz(b"5113;ac=send;id=s;sz=9223372036854775808"), None);
    let f = file(b"5113;ac=file;id=s;fid=f;n=YQ==;mod=-5;prm=4294967296").unwrap();
    assert_eq!(f.mtime, Some(-5));
    assert_eq!(f.permissions, None);
    let f = file(b"5113;ac=file;id=s;fid=f;n=YQ==;mod=-1;prm=420").unwrap();
    assert_eq!(f.mtime, None);
    assert_eq!(f.permissions, Some(420));
}

#[test]
fn file_values() {
    assert_eq!(
        file(
            b"5113;ac=file;id=s;fid=f1;n=YQ==;ft=symlink;zip=zlib;tt=rsync;mod=5;prm=420;sz=3;pr=d"
        ),
        Some(File {
            id: "s",
            file_id: "f1",
            name: "YQ==",
            file_type: FileType::Symlink,
            compression: FileCompression::Zlib,
            transmission: FileTransmission::Rsync,
            mtime: Some(5),
            permissions: Some(420),
            size: Some(3),
            parent: Some("d"),
        })
    );
    let f = file(b"5113;ac=file;id=s;fid=f;n=YQ==;zip=none;tt=simple;ft=directory").unwrap();
    assert_eq!(f.compression, FileCompression::None);
    assert_eq!(f.transmission, FileTransmission::Simple);
    assert_eq!(f.file_type, FileType::Directory);
    for bad in [
        &b"5113;ac=file;id=s;fid=f"[..],
        b"5113;ac=file;id=s;n=YQ==",
        b"5113;ac=file;id=s;fid=f;n=YQ==;ft=Regular",
        b"5113;ac=file;id=s;fid=f;n=YQ==;zip=gzip",
        b"5113;ac=file;id=s;fid=f;n=YQ==;tt=x",
        b"5113;ac=file;id=s;fid=f;n=YQ==;pr=a b",
    ] {
        assert_eq!(file(bad), None, "{bad:?}");
    }
}

#[test]
fn unknown_keys_and_repeats() {
    assert_eq!(
        request_of(b"5113;zz=1;ac=send;nokey;ac=finish;id=x;id=y"),
        Some(Request::Finish { id: "y" })
    );
}

#[test]
fn status_replies() {
    let reply = |status, file_id, size, rsync, name| {
        written(|o| {
            write_status(
                o,
                &StatusReply {
                    id: "s",
                    file_id,
                    status,
                    size,
                    rsync,
                    name,
                },
            )
        })
    };
    assert_eq!(
        reply(ReplyStatus::Success(Status::Ok), None, None, false, None),
        "\x1b]5113;ac=status;id=s;st=T0s=\x1b\\"
    );
    assert_eq!(
        reply(
            ReplyStatus::Success(Status::Progress),
            Some("f"),
            Some(10),
            true,
            Some("/h")
        ),
        "\x1b]5113;ac=status;id=s;fid=f;st=UFJPR1JFU1M=;sz=10;tt=rsync;n=L2g=\x1b\\"
    );
    assert_eq!(
        reply(
            ReplyStatus::Error(FileTransferError::Eperm, "no"),
            Some("a b"),
            None,
            false,
            None
        ),
        "\x1b]5113;ac=status;id=s;st=RVBFUk06bm8=\x1b\\"
    );
    assert_eq!(
        reply(
            ReplyStatus::Error(FileTransferError::Enospc, ""),
            None,
            None,
            false,
            None
        ),
        "\x1b]5113;ac=status;id=s;st=RU5PU1BD\x1b\\"
    );
}

#[test]
fn listing_and_data() {
    let l = FileTransferListing {
        request_id: "r".into(),
        entry_id: "e".into(),
        name: "/a".into(),
        file_type: FileType::Link,
        mtime: Some(-3),
        permissions: Some(7),
        size: Some(0),
        parent: Some("p".into()),
        data: Some(b"x".to_vec()),
    };
    assert_eq!(
        written(|o| write_listing(o, "s", &l)),
        "\x1b]5113;ac=file;id=s;fid=r;st=ZQ==;n=L2E=;ft=link;mod=-3;prm=7;sz=0;pr=p;d=eA==\x1b\\"
    );
    assert_eq!(
        written(|o| write_data(o, "s", "f", b"", true)),
        "\x1b]5113;ac=end_data;id=s;fid=f\x1b\\"
    );
    assert_eq!(written(|o| write_data(o, "s", "f", b"", false)), "");
    assert_eq!(
        written(|o| write_data(o, "s", "f", b"ab", false)),
        "\x1b]5113;ac=data;id=s;fid=f;d=YWI=\x1b\\"
    );
    let s = written(|o| write_data(o, "s", "f", &[0; 4097], true));
    assert_eq!(s.matches("ac=data;").count(), 1);
    assert_eq!(s.matches("ac=end_data;").count(), 1);
    assert!(s.ends_with("ac=end_data;id=s;fid=f;d=AA==\x1b\\"));
}

#[test]
fn decoding_values() {
    assert_eq!(decode("YQ==").unwrap(), b"a");
    assert_eq!(decode("YQ"), None);
}
