use super::*;

fn erase_ev(function: Function, params: &[&[u32]]) -> Ev {
    Ev::Erase {
        function,
        params: params.iter().map(|p| p.to_vec()).collect(),
    }
}

#[test]
fn erase_in_page_values() {
    let page = Function::InPage;
    assert_eq!(
        decode_all_splits(b"\x1b[J\x1b[0J\x1b[1J\x1b[2J\x1b[3J\x1b[22J\x1b[4J"),
        vec![
            erase_ev(page(InPage::ToEnd), &[]),
            erase_ev(page(InPage::ToEnd), &[&[0]]),
            erase_ev(page(InPage::FromStart), &[&[1]]),
            erase_ev(page(InPage::All), &[&[2]]),
            erase_ev(page(InPage::SavedLines), &[&[3]]),
            erase_ev(page(InPage::ScrollbackThenAll), &[&[22]]),
            erase_ev(page(InPage::Other(4)), &[&[4]]),
        ]
    );
}

#[test]
fn erase_in_line_values() {
    let line = Function::InLine;
    assert_eq!(
        decode_all_splits(b"\x1b[K\x1b[0K\x1b[1K\x1b[2K\x1b[3K\x1b[22K"),
        vec![
            erase_ev(line(InLine::ToEnd), &[]),
            erase_ev(line(InLine::ToEnd), &[&[0]]),
            erase_ev(line(InLine::FromStart), &[&[1]]),
            erase_ev(line(InLine::All), &[&[2]]),
            erase_ev(line(InLine::Other(3)), &[&[3]]),
            erase_ev(line(InLine::Other(22)), &[&[22]]),
        ]
    );
}

/// 値は最初のパラメーターの最初の値だけで決まる。元のパラメーターはそのまま残る。
#[test]
fn erase_uses_first_value_and_keeps_params() {
    let page = Function::InPage;
    assert_eq!(
        decode_all_splits(b"\x1b[;J\x1b[2;5J\x1b[2:1J\x1b[99999999999J\x1b[;2K"),
        vec![
            erase_ev(page(InPage::ToEnd), &[&[0], &[0]]),
            erase_ev(page(InPage::All), &[&[2], &[5]]),
            erase_ev(page(InPage::All), &[&[2, 1]]),
            erase_ev(page(InPage::Other(u32::MAX)), &[&[u32::MAX]]),
            erase_ev(Function::InLine(InLine::ToEnd), &[&[0], &[2]]),
        ]
    );
}

/// 私用の印か中間バイトのあるもの（DECSED・DECSEL など）は、型を割り当てない。
#[test]
fn erase_with_marker_or_intermediate_stays_raw() {
    let csi = |params: Vec<Vec<u32>>, inter: &[u8], marker, action| Ev::Csi {
        params,
        inter: inter.to_vec(),
        marker,
        action,
    };
    assert_eq!(
        decode_all_splits(b"\x1b[?2J\x1b[?2K\x1b[2$J\x1b[>K"),
        vec![
            csi(vec![vec![2]], b"", Some(b'?'), b'J'),
            csi(vec![vec![2]], b"", Some(b'?'), b'K'),
            csi(vec![vec![2]], b"$", None, b'J'),
            csi(vec![], b"", Some(b'>'), b'K'),
        ]
    );
}

#[test]
fn csi_preserves_params_intermediates_and_marker() {
    // 型の無い構文（中間バイト付きの SGR）
    assert_eq!(
        decode_all_splits(b"\x1b[1;38:5:196$m"),
        vec![Ev::Csi {
            params: vec![vec![1], vec![38, 5, 196]],
            inter: b"$".to_vec(),
            marker: None,
            action: b'm',
        }]
    );
    assert_eq!(
        decode_all_splits(b"\x1b[?1$w"),
        vec![Ev::Csi {
            params: vec![vec![1]],
            inter: b"$".to_vec(),
            marker: Some(b'?'),
            action: b'w',
        }]
    );
}

#[test]
fn unscroll_commands() {
    use scroll::Function::Unscroll;
    assert_eq!(
        decode_all_splits(b"\x1b[+T\x1b[0+T\x1b[5:1+T\x1b[1;2+T\x1b[1$T\x1b[?1+T"),
        vec![
            Ev::Scroll {
                function: Unscroll(1),
                params: vec![],
            },
            Ev::Scroll {
                function: Unscroll(1),
                params: ps(&[&[0]]),
            },
            Ev::Scroll {
                function: Unscroll(5),
                params: ps(&[&[5, 1]]),
            },
            raw_csi(&[&[1], &[2]], b"+", None, b'T'),
            raw_csi(&[&[1]], b"$", None, b'T'),
            raw_csi(&[&[1]], b"+", Some(b'?'), b'T'),
        ]
    );
}

/// 数を取る機能の、省略・0・大きい値・複数指定・サブパラメーターの読み方。
///
/// `single_only` は、パラメーターが 2 つ以上のものを命令にしない機能（SU・SD）。
fn count_cases(final_byte: u8, single_only: bool, make: impl Fn(u32, Vec<Vec<u32>>) -> Ev) {
    let f = char::from(final_byte);
    // 省略したパラメーターは、パーサーが 0 にして渡す
    let cases: &[(String, u32, &[&[u32]])] = &[
        (format!("\x1b[{f}"), 1, &[]),
        (format!("\x1b[0{f}"), 1, &[&[0]]),
        (format!("\x1b[;{f}"), 1, &[&[0], &[0]]),
        (format!("\x1b[3{f}"), 3, &[&[3]]),
        (format!("\x1b[4294967295{f}"), 4294967295, &[&[4294967295]]),
        (format!("\x1b[99999999999{f}"), 4294967295, &[&[4294967295]]),
        // 2 つ目以降のパラメーターとサブパラメーターは読み捨てる
        (format!("\x1b[2;9{f}"), 2, &[&[2], &[9]]),
        (format!("\x1b[0;9{f}"), 1, &[&[0], &[9]]),
        (format!("\x1b[5:7{f}"), 5, &[&[5, 7]]),
        (format!("\x1b[;5{f}"), 1, &[&[0], &[5]]),
    ];
    for (input, count, params) in cases {
        if single_only && params.len() > 1 {
            continue;
        }
        assert_eq!(
            decode_all_splits(input.as_bytes()),
            vec![make(*count, ps(params))],
            "{input:?}"
        );
    }
}

#[test]
fn insert_and_delete_values() {
    use edit::Function as F;
    let edit = |function, params| Ev::Edit { function, params };
    count_cases(b'@', false, |n, p| edit(F::InsertCharacters(n), p));
    count_cases(b'P', false, |n, p| edit(F::DeleteCharacters(n), p));
    count_cases(b'L', false, |n, p| edit(F::InsertLines(n), p));
    count_cases(b'M', false, |n, p| edit(F::DeleteLines(n), p));
}

#[test]
fn erase_characters_values() {
    count_cases(b'X', false, |n, params| Ev::Erase {
        function: Function::Characters(n),
        params,
    });
}

#[test]
fn scroll_up_and_down_values() {
    use scroll::Function as F;
    let scroll = |function, params| Ev::Scroll { function, params };
    count_cases(b'S', true, |n, p| scroll(F::Up(n), p));
    count_cases(b'T', true, |n, p| scroll(F::Down(n), p));
}

/// パラメーターが 2 つ以上の SU・SD・unscroll は、型を割り当てない（端末は何もしない）。
#[test]
fn scroll_with_more_than_one_param_stays_raw() {
    assert_eq!(
        decode_all_splits(b"\x1b[2;9S\x1b[1;2T\x1b[;S\x1b[5;T\x1b[1;2+T"),
        vec![
            raw_csi(&[&[2], &[9]], b"", None, b'S'),
            raw_csi(&[&[1], &[2]], b"", None, b'T'),
            raw_csi(&[&[0], &[0]], b"", None, b'S'),
            raw_csi(&[&[5], &[0]], b"", None, b'T'),
            raw_csi(&[&[1], &[2]], b"+", None, b'T'),
        ]
    );
}

#[test]
fn scroll_region_values() {
    use scroll::{Function::SetRegion, Region};
    let region = |top, bottom| SetRegion(Region { top, bottom });
    type Case = (&'static [u8], scroll::Function, &'static [&'static [u32]]);
    let cases: &[Case] = &[
        (b"\x1b[r", region(1, None), &[]),
        (b"\x1b[0;0r", region(1, None), &[&[0], &[0]]),
        (b"\x1b[;r", region(1, None), &[&[0], &[0]]),
        (b"\x1b[3r", region(3, None), &[&[3]]),
        (b"\x1b[;4r", region(1, Some(4)), &[&[0], &[4]]),
        (b"\x1b[2;5r", region(2, Some(5)), &[&[2], &[5]]),
        (b"\x1b[5;2r", region(5, Some(2)), &[&[5], &[2]]),
        (b"\x1b[2;0r", region(2, None), &[&[2], &[0]]),
        (
            b"\x1b[2;99999999999r",
            region(2, Some(4294967295)),
            &[&[2], &[4294967295]],
        ),
        // 3 つ目以降のパラメーターとサブパラメーターは読み捨てる
        (b"\x1b[2;5;7r", region(2, Some(5)), &[&[2], &[5], &[7]]),
        (b"\x1b[2:9;5:9r", region(2, Some(5)), &[&[2, 9], &[5, 9]]),
    ];
    for &(input, function, params) in cases {
        assert_eq!(
            decode_all_splits(input),
            vec![Ev::Scroll {
                function,
                params: ps(params),
            }],
            "{input:?}"
        );
    }
}

#[test]
fn tab_stop_commands() {
    use tab::Scope;
    let clear = |scope, params: &[&[u32]]| Ev::Tab {
        op: TabOp::Clear(scope),
        params: ps(params),
    };
    assert_eq!(
        decode_all_splits(
            b"\x1bH\x1b[g\x1b[0g\x1b[3g\x1b[1g\x1b[2g\x1b[4g\x1b[5g\x1b[99g\x1b[4294967295g\x1b[3;1g\x1b[0:3g\x1b[;3g"
        ),
        vec![
            Ev::Tab {
                op: TabOp::Set,
                params: vec![]
            },
            clear(Scope::AtCursor, &[]),
            clear(Scope::AtCursor, &[&[0]]),
            clear(Scope::All, &[&[3]]),
            clear(Scope::Other(1), &[&[1]]),
            clear(Scope::Other(2), &[&[2]]),
            clear(Scope::Other(4), &[&[4]]),
            clear(Scope::Other(5), &[&[5]]),
            clear(Scope::Other(99), &[&[99]]),
            clear(Scope::Other(4294967295), &[&[4294967295]]),
            // 2 つ目以降のパラメーターとサブパラメーターは使わない
            clear(Scope::All, &[&[3], &[1]]),
            clear(Scope::AtCursor, &[&[0, 3]]),
            clear(Scope::AtCursor, &[&[0], &[3]]),
        ]
    );
}

#[test]
fn repeat_values() {
    count_cases(b'b', false, |count, params| Ev::Repeat { count, params });
}

#[test]
fn cursor_style_values() {
    use cursor::Shape::{Bar, Block, Underline};
    let style = |appearance: Option<(cursor::Shape, bool)>, params: &[&[u32]]| Ev::CursorStyle {
        appearance: appearance.map(|(shape, blinking)| Appearance { shape, blinking }),
        params: ps(params),
    };
    assert_eq!(
        decode_all_splits(
            b"\x1b[ q\x1b[0 q\x1b[1 q\x1b[2 q\x1b[3 q\x1b[4 q\x1b[5 q\x1b[6 q\x1b[7 q\x1b[99 q\x1b[4294967295 q\x1b[2;9 q\x1b[3:1 q\x1b[;2 q"
        ),
        vec![
            style(Some((Block, true)), &[]),
            style(Some((Block, true)), &[&[0]]),
            style(Some((Block, true)), &[&[1]]),
            style(Some((Block, false)), &[&[2]]),
            style(Some((Underline, true)), &[&[3]]),
            style(Some((Underline, false)), &[&[4]]),
            style(Some((Bar, true)), &[&[5]]),
            style(Some((Bar, false)), &[&[6]]),
            style(None, &[&[7]]),
            style(None, &[&[99]]),
            style(None, &[&[4294967295]]),
            // 2 つ目以降のパラメーターとサブパラメーターは使わない
            style(Some((Block, false)), &[&[2], &[9]]),
            style(Some((Underline, true)), &[&[3, 1]]),
            style(Some((Block, true)), &[&[0], &[2]]),
        ]
    );
}

#[test]
fn cursor_save_and_restore_by_csi() {
    assert_eq!(
        decode_all_splits(b"\x1b[s\x1b[u\x1b7\x1b8"),
        vec![
            Ev::Cursor(cursor::Command::SaveSco),
            Ev::Cursor(cursor::Command::RestoreSco),
            Ev::Cursor(cursor::Command::Save),
            Ev::Cursor(cursor::Command::Restore),
        ]
    );
    // パラメーターが 1 つでもあるものは、命令にしない
    assert_eq!(
        decode_all_splits(b"\x1b[1s\x1b[0u\x1b[;s\x1b[:u"),
        vec![
            raw_csi(&[&[1]], b"", None, b's'),
            raw_csi(&[&[0]], b"", None, b'u'),
            raw_csi(&[&[0], &[0]], b"", None, b's'),
            raw_csi(&[&[0, 0]], b"", None, b'u'),
        ]
    );
}

#[test]
fn index_and_terminal_commands() {
    use index::{Command as I, Control};
    assert_eq!(
        decode_all_splits(b"\x1bD\x1bE\x1bM\x0a\x0b\x0c\x1bH\x1bc\x1b#8\x07"),
        vec![
            Ev::Index(I::Index),
            Ev::Index(I::NextLine),
            Ev::Index(I::ReverseIndex),
            Ev::Index(I::LineFeed(Control::Lf)),
            Ev::Index(I::LineFeed(Control::Vt)),
            Ev::Index(I::LineFeed(Control::Ff)),
            Ev::Tab {
                op: TabOp::Set,
                params: vec![]
            },
            Ev::Terminal(terminal::Command::FullReset),
            Ev::Terminal(terminal::Command::AlignmentTest),
            Ev::Terminal(terminal::Command::Bell),
        ]
    );
}

/// 印や中間バイトの付いたもの、中間バイトの付いた ESC、ほかの終端バイトは、型を割り当てない。
#[test]
fn remaining_commands_with_marker_or_intermediate_stay_raw() {
    assert_eq!(
        decode_all_splits(
            b"\x1b[?2@\x1b[$P\x1b[>1L\x1b[2 M\x1b[?3X\x1b[?2S\x1b[2$T\x1b[>2;4r\x1b[2;4 r\x1b[?3g\x1b[3$g\x1b[?2b\x1b[2 b\x1b[=1 q\x1b[?2 q\x1b[2!q\x1b[2$q\x1b[>s\x1b[ s\x1b[$u\x1b D\x1b#E\x1b#D\x1b!c"
        ),
        vec![
            raw_csi(&[&[2]], b"", Some(b'?'), b'@'),
            raw_csi(&[], b"$", None, b'P'),
            raw_csi(&[&[1]], b"", Some(b'>'), b'L'),
            raw_csi(&[&[2]], b" ", None, b'M'),
            raw_csi(&[&[3]], b"", Some(b'?'), b'X'),
            raw_csi(&[&[2]], b"", Some(b'?'), b'S'),
            raw_csi(&[&[2]], b"$", None, b'T'),
            raw_csi(&[&[2], &[4]], b"", Some(b'>'), b'r'),
            raw_csi(&[&[2], &[4]], b" ", None, b'r'),
            raw_csi(&[&[3]], b"", Some(b'?'), b'g'),
            raw_csi(&[&[3]], b"$", None, b'g'),
            raw_csi(&[&[2]], b"", Some(b'?'), b'b'),
            raw_csi(&[&[2]], b" ", None, b'b'),
            raw_csi(&[&[1]], b" ", Some(b'='), b'q'),
            raw_csi(&[&[2]], b" ", Some(b'?'), b'q'),
            raw_csi(&[&[2]], b"!", None, b'q'),
            raw_csi(&[&[2]], b"$", None, b'q'),
            raw_csi(&[], b"", Some(b'>'), b's'),
            raw_csi(&[], b" ", None, b's'),
            raw_csi(&[], b"$", None, b'u'),
            Ev::Esc(b" ".to_vec(), b'D'),
            Ev::Esc(b"#".to_vec(), b'E'),
            Ev::Esc(b"#".to_vec(), b'D'),
            Ev::Esc(b"!".to_vec(), b'c'),
        ]
    );
}
