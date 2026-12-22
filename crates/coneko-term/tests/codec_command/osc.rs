use super::*;

/// 未対応の OSC でも BEL と ST のどちらで終わったかを残し、ST の直後の文字は別に渡す。
#[test]
fn osc_terminated_by_bel_and_st() {
    assert_eq!(
        decode_all_splits(b"\x1b]9;t\x07"),
        vec![Ev::Osc(b"9;t".to_vec(), true)]
    );
    assert_eq!(
        decode_all_splits(b"\x1b]9;t\x1b\\x"),
        vec![Ev::Osc(b"9;t".to_vec(), false), Ev::Print('x')]
    );
}

fn prompt(mark: Option<PromptMark>, data: &[u8], bell: bool) -> Ev {
    Ev::Prompt {
        mark,
        data: data.to_vec(),
        bell,
    }
}

/// 同じプロンプト開始命令を BEL と ST で続けて送る。
/// 型付き命令になっても各終端の違いを区別できる。
#[test]
fn prompt_terminator_is_kept() {
    assert_eq!(
        decode_all_splits(b"\x1b]133;A\x07\x1b]133;A\x1b\\"),
        vec![
            prompt(Some(PromptMark::PromptStart), b"133;A", true),
            prompt(Some(PromptMark::PromptStart), b"133;A", false),
        ]
    );
}

/// OSC 133 の印を認識した後も、終了コードやプロンプトの追加情報を元のバイト列のまま渡す。
#[test]
fn prompt_extra_params_are_kept_as_is() {
    let evs = decode_all_splits(b"\x1b]133;D;0\x07\x1b]133;A;aid=1;cl=m\x07");
    assert_eq!(
        evs,
        vec![
            prompt(Some(PromptMark::CommandFinished), b"133;D;0", true),
            prompt(Some(PromptMark::PromptStart), b"133;A;aid=1;cl=m", true),
        ]
    );
}

/// OSC 133 に似た番号や不正な番号をシェル連携の命令に誤分類せず、元のデータを返す。
#[test]
fn other_osc_numbers_stay_raw() {
    for data in [
        &b"0133;A"[..],
        b"00133;A",
        b"1330;A",
        b"13;A",
        b"133A",
        b"4294967296133;A",
        b";133;A",
        b"02;t",
        b"",
    ] {
        let mut input = b"\x1b]".to_vec();
        input.extend_from_slice(data);
        input.push(0x07);
        assert_eq!(
            decode_all_splits(&input),
            vec![Ev::Osc(data.to_vec(), true)],
            "{data:?}"
        );
    }
}

/// パレット、既定色、個別の色の OSC を続けて読み、色の要求の種類と終端が各命令に対応するかを見る。
#[test]
fn colour_osc_is_typed() {
    use colour::{Dynamic, Function, Query, Request, Target, XtermTarget};
    let ev = |function, data: &[u8], bell, requests: Vec<Request<'_>>| Ev::Colour {
        function,
        data: data.to_vec(),
        bell,
        requests: format!("{requests:?}"),
    };
    assert_eq!(
        decode_all_splits(b"\x1b]4;1;?\x07\x1b]10;?;red\x1b\\\x1b]104\x07"),
        vec![
            ev(
                Function::Palette,
                b"4;1;?",
                true,
                vec![Request::Query(Query::Xterm(XtermTarget::Palette(1)))]
            ),
            ev(
                Function::Dynamic(Dynamic::Foreground),
                b"10;?;red",
                false,
                vec![
                    Request::Query(Query::Xterm(XtermTarget::Dynamic(Dynamic::Foreground))),
                    Request::Set {
                        target: Target::Background,
                        colour: [255, 0, 0]
                    },
                ]
            ),
            ev(
                Function::ResetPalette,
                b"104",
                true,
                vec![Request::ResetPalette]
            ),
        ]
    );
    assert_eq!(
        decode_all_splits(b"\x1b]21;cursor=?;x\x1b\\"),
        vec![ev(
            Function::Control,
            b"21;cursor=?;x",
            false,
            vec![
                Request::Query(Query::Control {
                    target: Target::Cursor,
                    key: b"cursor"
                }),
                Request::Unknown { key: b"x" },
            ]
        )]
    );
}

/// 色の番号に似ていても、先頭のゼロや不正な区切りがある OSC は生のまま渡す。
#[test]
fn other_colour_like_osc_stay_raw() {
    for data in [&b"0004;1;?"[..], b"04;?", b"4?", b"0104", b"13;?"] {
        let mut input = b"\x1b]".to_vec();
        input.extend_from_slice(data);
        input.push(0x07);
        assert_eq!(
            decode_all_splits(&input),
            vec![Ev::Osc(data.to_vec(), true)],
            "{data:?}"
        );
    }
}

/// クリップボードと通知を交互に送る。
/// 番号、本文、終端が隣の命令と混ざらず、先頭にゼロのある番号は未解釈のまま届く。
#[test]
fn clipboard_and_notification_osc_are_typed() {
    let events = decode_all_splits(
        b"\x1b]52;c;?\x07\x1b]5522;type=read;Lg==\x1b\\\x1b]99;i=1;hi\x07\x1b]052;c;?\x07\x1b]5522\x07",
    );
    let kinds: Vec<(&str, Vec<u8>, bool)> = events
        .iter()
        .map(|e| match e {
            Ev::Clipboard { data, bell, .. } => ("clipboard", data.clone(), *bell),
            Ev::Notification { data, bell, .. } => ("notification", data.clone(), *bell),
            Ev::Osc(data, bell) => ("raw", data.clone(), *bell),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("clipboard", b"52;c;?".to_vec(), true),
            ("clipboard", b"5522;type=read;Lg==".to_vec(), false),
            ("notification", b"99;i=1;hi".to_vec(), true),
            // 先頭が `0` の Ps は型を割り当てない
            ("raw", b"052;c;?".to_vec(), true),
            ("clipboard", b"5522".to_vec(), true),
        ]
    );
}

/// タイトル、ポインター、文字サイズ、進捗報告と未知の OSC を連続させ、各機能への振り分けと入力順を確認する。
#[test]
fn title_pointer_text_sizing_and_program_status_osc_are_typed() {
    let events = decode_all_splits(
        b"\x1b]0;a\x07\x1b]1;b\x1b\\\x1b]2\x07\x1b]02;x\x07\x1b]22;>wait\x07\x1b]022;x\x07\x1b]66;s=2;ab\x1b\\\x1b]66\x07\x1b]7501;?\x07\x1b]07501;?\x07\x1b]3;x\x07\x1b]9999;x\x07",
    );
    let kinds: Vec<(&str, Vec<u8>, bool, String)> = events
        .iter()
        .map(|e| match e {
            Ev::TypedOsc {
                kind,
                data,
                bell,
                value,
            } => (*kind, data.clone(), *bell, value.clone()),
            Ev::Osc(data, bell) => ("raw", data.clone(), *bell, String::new()),
            other => panic!("{other:?}"),
        })
        .collect();
    let s = |v: &str| v.to_string();
    assert_eq!(
        kinds,
        vec![
            (
                "title",
                b"0;a".to_vec(),
                true,
                s("IconNameAndWindowTitle Some([97])")
            ),
            ("title", b"1;b".to_vec(), false, s("IconName Some([98])")),
            ("title", b"2".to_vec(), true, s("WindowTitle None")),
            // 先頭が `0` の Ps は型を割り当てない
            ("raw", b"02;x".to_vec(), true, s("")),
            (
                "pointer",
                b"22;>wait".to_vec(),
                true,
                s("Some(Push(Names { rest: \"wait\" }))")
            ),
            ("raw", b"022;x".to_vec(), true, s("")),
            (
                "text sizing",
                b"66;s=2;ab".to_vec(),
                false,
                s("Some(SizedText { scale: 2, width: 0, numerator: 0, denominator: 0, vertical: Top, horizontal: Left, text: \"ab\" })")
            ),
            ("text sizing", b"66".to_vec(), true, s("None")),
            ("status", b"7501;?".to_vec(), true, s("Some(Query)")),
            ("raw", b"07501;?".to_vec(), true, s("")),
            ("raw", b"3;x".to_vec(), true, s("")),
            ("raw", b"9999;x".to_vec(), true, s("")),
        ]
    );
}

/// OSC 72 と 5113 を振り分ける。
/// 番号を認識できても本文が空の場合と、番号自体を認識できない場合を区別する。
#[test]
fn drag_and_drop_and_file_transfer_osc_are_typed() {
    let events = decode_all_splits(
        b"\x1b]72;t=q\x07\x1b]72\x1b\\\x1b]5113;ac=finish;id=a\x07\x1b]072;t=q\x07\x1b]5113\x1b\\",
    );
    let kinds: Vec<(Vec<u8>, bool, String)> = events
        .iter()
        .map(|e| match e {
            Ev::TypedOsc {
                data, bell, value, ..
            } => (data.clone(), *bell, value.clone()),
            Ev::Osc(data, bell) => (data.clone(), *bell, "raw".into()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(kinds.len(), 5);
    assert_eq!(kinds[0].0, b"72;t=q");
    assert!(kinds[0].1);
    assert!(kinds[0].2.starts_with("Some(Packet"));
    // `;` が無いものも型を割り当て、中身は読まない
    assert_eq!(
        (kinds[1].0.as_slice(), kinds[1].1, kinds[1].2.as_str()),
        (&b"72"[..], false, "None")
    );
    assert_eq!(kinds[2].2, r#"Some(Finish { id: "a" })"#);
    // 先頭が `0` の Ps は型を割り当てない
    assert_eq!(kinds[3], (b"072;t=q".to_vec(), true, "raw".to_string()));
    assert_eq!(kinds[4], (b"5113".to_vec(), false, "None".to_string()));
}
