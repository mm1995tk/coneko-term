use super::*;

fn erase_ev(function: Function, params: &[&[u32]]) -> Ev {
    Ev::Erase {
        function,
        params: params.iter().map(|p| p.to_vec()).collect(),
    }
}

/// 同じ引数 2 を渡しても、終端が J なら画面全体、K なら行全体の消去として届く。
#[test]
fn page_and_line_erasure_are_distinct() {
    assert_eq!(
        decode_all_splits(b"\x1b[2J\x1b[2K"),
        vec![
            erase_ev(Function::InPage(InPage::All), &[&[2]]),
            erase_ev(Function::InLine(InLine::All), &[&[2]])
        ]
    );
}

/// 消去範囲には最初の値だけを使い、パーサーが読んだ空欄やサブパラメーターも命令に残す。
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

/// 私用の印や中間バイトを含む消去命令を、通常の行・画面消去に誤分類しない。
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

/// 型の付かない CSI でも、パーサーが区別した数値のまとまり、印、中間バイト、終端を復元できる。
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

/// 中間バイト + を含む T を通常の下スクロールと区別し、不正な引数や印がある場合は生の CSI に残す。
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

/// 回数の書き方を変えながら複数の命令を続けて送る。省略と 0 は 1 回、
/// 複数の値があれば先頭を回数として扱い、元の引数は命令ごとにそのまま残す。
#[test]
fn count_commands_route_by_final_byte() {
    use edit::Function as E;
    use scroll::Function as S;
    assert_eq!(
        decode_all_splits(
            b"\x1b[@\x1b[0P\x1b[;L\x1b[0;9M\x1b[2;9X\x1b[5:7S\x1b[3T\x1b[4294967295b\x1b[;5b"
        ),
        vec![
            Ev::Edit {
                function: E::InsertCharacters(1),
                params: ps(&[])
            },
            Ev::Edit {
                function: E::DeleteCharacters(1),
                params: ps(&[&[0]])
            },
            Ev::Edit {
                function: E::InsertLines(1),
                params: ps(&[&[0], &[0]])
            },
            Ev::Edit {
                function: E::DeleteLines(1),
                params: ps(&[&[0], &[9]])
            },
            erase_ev(Function::Characters(2), &[&[2], &[9]]),
            Ev::Scroll {
                function: S::Up(5),
                params: ps(&[&[5, 7]])
            },
            Ev::Scroll {
                function: S::Down(3),
                params: ps(&[&[3]])
            },
            Ev::Repeat {
                count: u32::MAX,
                params: ps(&[&[u32::MAX]])
            },
            Ev::Repeat {
                count: 1,
                params: ps(&[&[0], &[5]])
            },
        ]
    );
}

/// 空欄を含む領域指定、タブ消去、カーソル形状を続けて送り、各命令が自分の引数だけを受け取るかを見る。
#[test]
fn region_tab_and_style_keep_their_parameters() {
    assert_eq!(
        decode_all_splits(b"\x1b[;4r\x1b[3g\x1b[3 q"),
        vec![
            Ev::Scroll {
                function: scroll::Function::SetRegion(scroll::Region {
                    top: 1,
                    bottom: Some(4)
                }),
                params: ps(&[&[0], &[4]])
            },
            Ev::Tab {
                op: TabOp::Clear(tab::Scope::All),
                params: ps(&[&[3]])
            },
            Ev::CursorStyle {
                appearance: Some(Appearance {
                    shape: cursor::Shape::Underline,
                    blinking: true
                }),
                params: ps(&[&[3]])
            }
        ]
    );
}

/// 空欄も一つの引数に数える。
/// 複数の引数を持つ SU・SD・unscroll を誤って実行可能な命令にしない。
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

/// CSI と ESC のカーソル保存・復元を区別する。
/// 引数を伴う CSI は別の構文として残す。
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

/// ESC 命令と制御文字を混ぜ、行送り、タブ設定、リセット、画面調整、ベルが入力順に届くかを見る。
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

/// 既知の終端に別の印や中間バイトを付けたとき、該当する機能がなければ元の CSI や ESC を渡す。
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
