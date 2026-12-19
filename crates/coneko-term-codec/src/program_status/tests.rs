//! プログラムの状態の命令のテスト。期待値はリテラルで書く。

use super::*;

fn report(data: &[u8]) -> Option<Report<'_>> {
    from_osc(data, true).expect("OSC 7501").report()
}

fn status(state: ProgramState) -> Status<'static> {
    Status {
        state,
        kind: None,
        progress: None,
        app: None,
        title: None,
        msg: None,
    }
}

#[test]
fn number_must_be_exactly_7501() {
    assert!(from_osc(b"7501;?", true).is_some());
    assert!(from_osc(b"7501", true).is_some());
    for data in [&b"07501;?"[..], b"750;?", b"75011;?", b""] {
        assert_eq!(from_osc(data, true), None, "{data:?}");
    }
    let c = from_osc(b"7501;state=idle", false).unwrap();
    assert_eq!(c.number(), 7501);
    assert_eq!(c.text(), b"state=idle");
    assert_eq!(c.data(), b"7501;state=idle");
    assert_eq!(c.terminator(), Terminator::St);
}

#[test]
fn query() {
    assert_eq!(report(b"7501;?"), Some(Report::Query));
    assert_eq!(report(b"7501; ? "), Some(Report::Query));
    assert_eq!(report(b"7501"), None);
    assert_eq!(report(b"7501;??"), None);
}

#[test]
fn states_and_fields() {
    assert_eq!(
        report(b"7501;state=idle"),
        Some(Report::Set {
            id: "",
            status: status(ProgramState::Idle)
        })
    );
    assert_eq!(
        report(b"7501;id=a/b:state=blocked:kind=auth:progress=100:app=x.y:title=dA:msg=bWVzc2FnZQ"),
        Some(Report::Set {
            id: "a/b",
            status: Status {
                state: ProgramState::Blocked,
                kind: Some(ProgramKind::Auth),
                progress: Some(100),
                app: Some("x.y"),
                title: Some("t".into()),
                msg: Some("message".into()),
            }
        })
    );
    // kind は blocked のときだけ、progress は working・blocked のときだけ使う
    assert_eq!(
        report(b"7501;state=working:kind=auth:progress=5"),
        Some(Report::Set {
            id: "",
            status: Status {
                progress: Some(5),
                ..status(ProgramState::Working)
            }
        })
    );
    assert_eq!(
        report(b"7501;state=done:kind=auth:progress=5"),
        Some(Report::Set {
            id: "",
            status: status(ProgramState::Done)
        })
    );
    // 使えない progress・kind・app は無いものとして扱う
    assert_eq!(
        report(b"7501;state=blocked:kind=nope:progress=101:app="),
        Some(Report::Set {
            id: "",
            status: status(ProgramState::Blocked)
        })
    );
    assert_eq!(
        report(b"7501;state=error:progress=+5"),
        Some(Report::Set {
            id: "",
            status: status(ProgramState::Error)
        })
    );
    assert_eq!(
        report(b"7501;id=a:state=clear"),
        Some(Report::Clear { id: Some("a") })
    );
    assert_eq!(
        report(b"7501;state=clear"),
        Some(Report::Clear { id: None })
    );
}

#[test]
fn dropped_reports() {
    for bad in [
        &b"7501;"[..],
        b"7501;id=a",
        b"7501;state=nope",
        b"7501;state=Idle",
        b"7501;state=idle:id=a//b",
        b"7501;state=idle:id=/a",
        b"7501;state=idle:id=a/",
        b"7501;state=idle:app=abcdefghijklmnopqrstuvwxyzabcdefg",
        b"7501;state=idle:title=a.b",
        b"7501;state=idle:msg=Y",
        b"7501;state=idle:msg=Cg",
        b"7501;state=idle:msg=/w",
        b"7501;state=clear:msg=Cg",
        b"7501;state=idle\xff",
    ] {
        assert_eq!(report(bad), None, "{bad:?}");
    }
}

#[test]
fn pair_rules() {
    // `id` の値に使えない字がある対は、後ろに正しい `id` があっても報告ごと捨てる
    assert_eq!(report(b"7501;id=a!b:id=c:state=done"), None);
    // 値に使えない字のある `title` は読み飛ばす（報告は捨てない）
    assert_eq!(
        report(b"7501;state=idle:title=!"),
        Some(Report::Set {
            id: "",
            status: status(ProgramState::Idle)
        })
    );
    // `id` の字は使えるが文法が壊れているものは、後ろの正しい `id` が勝つ
    assert_eq!(
        report(b"7501;id=a//b:id=d:state=error"),
        Some(Report::Set {
            id: "d",
            status: status(ProgramState::Error)
        })
    );
    // 17 バイト以上のキーでも、値に使えない字があれば読み飛ばすだけ
    assert_eq!(
        report(b"7501;abcdefghijklmnopq=!:state=idle:id=e"),
        Some(Report::Set {
            id: "e",
            status: status(ProgramState::Idle)
        })
    );
    assert_eq!(report(b"7501;abcdefghijklmnopq=1:state=idle"), None);
    // 16 バイトのキーは知らないキーとして読み飛ばす
    assert!(report(b"7501;abcdefghijklmnop=1:state=idle").is_some());
    // 同じキーは最後が勝つ・空白は除く・`=` の無い対や英小文字でないキーは読み飛ばす
    assert_eq!(
        report(b"7501;state=done: state = idle :x:Kind=auth:=1"),
        Some(Report::Set {
            id: "",
            status: status(ProgramState::Idle)
        })
    );
}

#[test]
fn title_padding() {
    let title = |data: &[u8]| match report(data) {
        Some(Report::Set { status, .. }) => status.title,
        other => panic!("{data:?} {other:?}"),
    };
    assert_eq!(title(b"7501;state=done:title=YQ"), Some("a".into()));
    assert_eq!(title(b"7501;state=done:title=YQ=="), Some("a".into()));
    assert_eq!(title(b"7501;state=done:title=YQ="), Some("a".into()));
    assert_eq!(title(b"7501;state=done:title="), Some("".into()));
    // 長さを 4 で割った余りが 1 の値は読めない
    assert_eq!(report(b"7501;state=done:title=Y"), None);
    assert_eq!(report(b"7501;state=done:title=YWJjZ"), None);
}

#[test]
fn limits() {
    // title は base64 で 256 バイト・戻して 192 バイトまで
    let ok = format!("7501;state=done:title={}", "YWJj".repeat(64));
    assert!(report(ok.as_bytes()).is_some());
    let long = format!("7501;state=done:title={}", "YWJj".repeat(64) + "YQ");
    assert_eq!(report(long.as_bytes()), None);
    // id は 128 バイト・部分 32 バイト・深さ 8 まで
    let seg = "a".repeat(32);
    let ok = format!("7501;state=done:id={seg}/{seg}/{seg}/{}", "a".repeat(29));
    assert!(report(ok.as_bytes()).is_some());
    let long = format!("7501;state=done:id={seg}/{seg}/{seg}/{}", "a".repeat(30));
    assert_eq!(report(long.as_bytes()), None);
    assert_eq!(
        report(format!("7501;state=done:id={}", "a".repeat(33)).as_bytes()),
        None
    );
    assert!(report(b"7501;state=done:id=a/b/c/d/e/f/g/h").is_some());
    assert_eq!(report(b"7501;state=done:id=a/b/c/d/e/f/g/h/i"), None);
    // 列全体（`ESC ]` と ST を含む）は 4096 バイトまで
    let pad = |n: usize| format!("7501;state=done:{}", "x".repeat(n));
    let fits = 4096 - 4 - pad(0).len();
    assert!(report(pad(fits).as_bytes()).is_some());
    assert_eq!(report(pad(fits + 1).as_bytes()), None);
}

#[test]
fn names() {
    assert_eq!(ProgramState::Blocked.name(), "blocked");
    assert_eq!(ProgramKind::Permission.name(), "permission");
}

#[test]
fn query_reply_bytes() {
    let mut out = Vec::new();
    write_query_reply(&mut out, Terminator::Bel);
    assert_eq!(
        out,
        b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x07"
    );
    out.clear();
    write_query_reply(&mut out, Terminator::St);
    assert_eq!(
        out,
        b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"
    );
}
