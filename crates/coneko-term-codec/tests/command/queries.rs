use super::*;

fn report(query: Query, params: Vec<Vec<u32>>) -> Ev {
    Ev::Report { query, params }
}

/// 終端が同じ c でも、印 > の有無で端末属性の一次・二次問い合わせを区別し、元の引数も保持する。
#[test]
fn device_attributes_queries() {
    assert_eq!(
        decode_all_splits(b"\x1b[c\x1b[0c\x1b[0;5c\x1b[>c\x1b[>0c"),
        vec![
            report(Query::PrimaryDeviceAttributes, vec![]),
            report(Query::PrimaryDeviceAttributes, vec![vec![0]]),
            report(Query::PrimaryDeviceAttributes, vec![vec![0], vec![5]]),
            report(Query::SecondaryDeviceAttributes, vec![]),
            report(Query::SecondaryDeviceAttributes, vec![vec![0]]),
        ]
    );
}

/// n で終わる問い合わせを、数値と印の組み合わせで端末状態・通常のカーソル位置・拡張カーソル位置に振り分ける。
#[test]
fn device_status_queries() {
    assert_eq!(
        decode_all_splits(b"\x1b[5n\x1b[6n\x1b[6:1n\x1b[?6n"),
        vec![
            report(Query::DeviceStatus, vec![vec![5]]),
            report(Query::CursorPosition(PositionForm::Cpr), vec![vec![6]]),
            report(Query::CursorPosition(PositionForm::Cpr), vec![vec![6, 1]]),
            report(Query::CursorPosition(PositionForm::Decxcpr), vec![vec![6]]),
        ]
    );
}

/// モード問い合わせの印と番号が欠けると、呼び出し側が別のモードに返答してしまう。
/// 省略と最大値も含めて確認する。
#[test]
fn mode_queries_keep_the_number() {
    let mode = |kind, number| Query::Mode(ModeQuery { kind, number });
    assert_eq!(
        decode_all_splits(b"\x1b[$p\x1b[4$p\x1b[?2004$p\x1b[?4294967295$p"),
        vec![
            report(mode(ModeKind::Ansi, 0), vec![]),
            report(mode(ModeKind::Ansi, 4), vec![vec![4]]),
            report(mode(ModeKind::Private, 2004), vec![vec![2004]]),
            report(mode(ModeKind::Private, u32::MAX), vec![vec![u32::MAX]]),
        ]
    );
}

/// CSI と OSC のどちらで色を保存・復元しても同じ種類の操作になり、元の引数や終端も区別できる。
#[test]
fn colour_stack_commands() {
    assert_eq!(
        decode_all_splits(b"\x1b[#P\x1b[3;1#Q\x1b[2#R\x1b]30001\x07\x1b]30101\x1b\\"),
        vec![
            Ev::ColourStackCsi {
                function: StackFunction::Push { index: 0 },
                params: vec![],
            },
            Ev::ColourStackCsi {
                function: StackFunction::Pop { index: 3 },
                params: vec![vec![3], vec![1]],
            },
            Ev::ColourStackCsi {
                function: StackFunction::Report,
                params: vec![vec![2]],
            },
            Ev::ColourStackOsc {
                function: StackFunction::Push { index: 0 },
                bell: true,
            },
            Ev::ColourStackOsc {
                function: StackFunction::Pop { index: 0 },
                bell: false,
            },
        ]
    );
}

/// 終端だけが問い合わせと一致しても、引数や印が未対応なら返答を促す命令にせず、生の CSI を渡す。
#[test]
fn other_queries_stay_raw() {
    for input in [
        &b"\x1b[1c"[..],
        b"\x1b[>1c",
        b"\x1b[?c",
        b"\x1b[0n",
        b"\x1b[7n",
        b"\x1b[?5n",
        b"\x1b[>6n",
        b"\x1b[?1!$p",
        b"\x1b[1$$p",
        b"\x1b[>1$p",
        b"\x1b[?#R",
        b"\x1b[!#R",
        b"\x1b[#$R",
        b"\x1b[1R",
    ] {
        let evs = decode_all_splits(input);
        assert!(
            matches!(evs.as_slice(), [Ev::Csi { .. }]),
            "{input:?}: {evs:?}"
        );
    }
}
