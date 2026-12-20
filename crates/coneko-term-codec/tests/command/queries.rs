use super::*;

fn report(query: Query, params: Vec<Vec<u32>>) -> Ev {
    Ev::Report { query, params }
}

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
