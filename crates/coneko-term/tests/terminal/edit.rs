//! 字と行の挿入・削除、スクロールとスクロール範囲、REP、DECALN の検査。

use super::*;

/// ICH は空白を差し込んで右へ押し出し、DCH は字を消して左へ詰める。行末を越える数は行末までにする。
#[test]
fn ich_and_dch() {
    let mut t = term(2, 8);
    w(&mut t, "abcdefgh\x1b[1;3H\x1b[2@");
    assert_eq!(text(&t, 0), "ab  cdef");
    assert_eq!(pos(&t), (2, 0));
    w(&mut t, "\x1b[3P");
    assert_eq!(text(&t, 0), "abdef");
    w(&mut t, "\x1b[99P");
    assert_eq!(text(&t, 0), "ab");
    w(&mut t, "\x1b[99@");
    assert_eq!(text(&t, 0), "ab");
}

/// ICH・DCH は全角の字の片方だけを残さない。
#[test]
fn ich_dch_do_not_leave_half_wide_chars() {
    let mut t = term(2, 6);
    w(&mut t, "a\u{3042}b\u{3044}\x1b[1;3H\x1b[P");
    // 「あ」の右半分を消すと、左半分も消える
    assert_eq!(text(&t, 0), "a b\u{3044}");
    let mut t = term(2, 4);
    w(&mut t, "ab\u{3042}\x1b[1;1H\x1b[@");
    // 押し出されて右端に残った「あ」の左半分は消える
    assert_eq!(text(&t, 0), " ab");
}

/// IL は空の行を差し込み、DL は行を消して詰め、カーソルを行頭に置く。消した行はスクロールバックに入れない。
#[test]
fn il_and_dl() {
    let mut t = term(4, 3);
    w(&mut t, "a\r\nb\r\nc\r\nd\x1b[2;2H\x1b[L");
    assert_eq!(lines(&t), vec!["a", "", "b", "c"]);
    assert_eq!(pos(&t), (0, 1));
    w(&mut t, "\x1b[2M");
    assert_eq!(lines(&t), vec!["a", "c", "", ""]);
    assert_eq!(t.screen().scrollback_len(), 0);
}

/// IL・DL はスクロール範囲の中だけを動かし、範囲の外では何もしない。
#[test]
fn il_dl_respect_scroll_region() {
    let mut t = term(5, 3);
    w(&mut t, "a\r\nb\r\nc\r\nd\r\ne\x1b[2;4r\x1b[2;1H\x1b[L");
    assert_eq!(lines(&t), vec!["a", "", "b", "c", "e"]);
    w(&mut t, "\x1b[M");
    assert_eq!(lines(&t), vec!["a", "b", "c", "", "e"]);
    // 範囲の外では何もしない
    w(&mut t, "\x1b[5;2H\x1b[L\x1b[M");
    assert_eq!(lines(&t), vec!["a", "b", "c", "", "e"]);
    assert_eq!(pos(&t), (1, 4));
}

/// 上端の行での DL は、消した行をスクロールバックに入れない。
#[test]
fn dl_at_top_does_not_feed_scrollback() {
    let mut t = term(3, 3);
    w(&mut t, "a\r\nb\r\nc\x1b[H\x1b[M");
    assert_eq!(lines(&t), vec!["b", "c", ""]);
    assert_eq!(t.screen().scrollback_len(), 0);
}

/// SU は画面を上へ、SD は下へスクロールし、SU で押し出した行はスクロールバックに入れない。
#[test]
fn su_and_sd() {
    let mut t = term(3, 3);
    w(&mut t, "a\r\nb\r\nc\x1b[S");
    assert_eq!(lines(&t), vec!["b", "c", ""]);
    assert_eq!(t.screen().scrollback_len(), 0);
    w(&mut t, "\x1b[2T");
    assert_eq!(lines(&t), vec!["", "", "b"]);
}

/// DECSTBM はスクロール範囲を決めてカーソルを原点へ戻し、LF のスクロールは範囲の中だけで起きる。
/// パラメーターの省略は画面全体に戻す。
#[test]
fn decstbm_limits_scrolling() {
    let mut t = term(5, 3);
    w(&mut t, "a\r\nb\r\nc\r\nd\r\ne\x1b[2;4r");
    assert_eq!(t.screen().scroll_region(), (1, 3));
    assert_eq!(pos(&t), (0, 0));
    w(&mut t, "\x1b[4;1H\n");
    assert_eq!(lines(&t), vec!["a", "c", "d", "", "e"]);
    w(&mut t, "\x1b[r");
    assert_eq!(t.screen().scroll_region(), (0, 4));
    assert_eq!(pos(&t), (0, 0));
}

/// 上端が下端以上の DECSTBM は無視し、画面を越える下端は最下行にする。
#[test]
fn decstbm_invalid_is_ignored() {
    let mut t = term(5, 3);
    w(&mut t, "\x1b[3;3r");
    assert_eq!(t.screen().scroll_region(), (0, 4));
    w(&mut t, "\x1b[4;2r");
    assert_eq!(t.screen().scroll_region(), (0, 4));
    w(&mut t, "\x1b[2;99r");
    assert_eq!(t.screen().scroll_region(), (1, 4));
}

/// REP は直前に書いた字を繰り返し、直前の字が無ければ何も書かない。
#[test]
fn rep_repeats_last_char() {
    let mut t = term(2, 10);
    w(&mut t, "ab\x1b[3b");
    assert_eq!(text(&t, 0), "abbbb");
    let mut t = term(2, 10);
    w(&mut t, "\x1b[3b");
    assert_eq!(text(&t, 0), "");
}

/// REP の回数が大きくても、行を埋めたところで止まる。
#[test]
fn rep_with_huge_count_is_bounded() {
    let mut t = term(2, 10);
    w(&mut t, "a\x1b[4294967295b");
    assert_eq!(text(&t, 0).len(), 10);
}

/// 直前の字が結合文字のときの REP は何も書かない。
#[test]
fn rep_does_not_repeat_a_combining_char() {
    let mut t = term(2, 10);
    w(&mut t, "a\u{301}\x1b[65535b\x1b[65535b");
    assert_eq!(text(&t, 0), "a\u{301}");
}

/// DECALN は画面を `E` で埋め、スクロール範囲を画面全体に戻してカーソルを原点に置く。
#[test]
fn decaln_fills_with_e() {
    let mut t = term(2, 3);
    w(&mut t, "\x1b[2;2r\x1b#8");
    assert_eq!(lines(&t), vec!["EEE", "EEE"]);
    assert_eq!(pos(&t), (0, 0));
    assert_eq!(t.screen().scroll_region(), (0, 1));
}

/// 続きの行を消したり、間に行が入ったりしたら、上の行の印は下りる（残すと、幅を広げたときとコピーで、
/// 別の行がつながる）。`edit` は 4 行 4 列の画面に「abcdef」（1 行目から 2 行目へ折り返す）を書いたあとの操作。
fn is_linked_after(edit: impl Fn(&mut Terminal)) -> bool {
    let mut t = term(4, 4);
    w(&mut t, "abcdef");
    assert!(t.screen().row(0).is_wrapped());
    edit(&mut t);
    t.screen().row(0).is_wrapped()
}

#[test]
fn erasing_the_continuation_unlinks_the_row_above() {
    for edit in [
        "\r\x1b[K",
        "\x1b[2K",
        "\r\x1b[J",
        "\x1b[1;2H\x1b[J",
        "\x1b[M",
        "\r\x1b[L",
    ] {
        assert!(!is_linked_after(|t| w(t, edit)), "{edit:?}");
    }
    // 続きの行の一部だけを消しても、つながったまま
    for edit in ["\x1b[K", "\x1b[1K", "\r\x1b[X", "\x1b[1;2H\x1b[K"] {
        assert!(is_linked_after(|t| w(t, edit)), "{edit:?}");
    }
}

#[test]
fn scrolling_a_region_unlinks_the_rows_at_its_edges() {
    // 範囲の上の行・下端の行・下端のすぐ下の行が、続きの行と離れる
    for edit in [
        "\x1b[2;4r\x1b[4;1H\n",
        "\x1b[2;4r\x1b[2;1H\x1bM",
        "\x1b[1;1r\x1b[1;1H\x1bM",
    ] {
        assert!(!is_linked_after(|t| w(t, edit)), "{edit:?}");
    }
    // 範囲の下端で折り返した行は、送ったあとも続きの行とつながる
    let mut t = term(4, 4);
    w(&mut t, "\x1b[2;3r\x1b[3;1Habcdef");
    assert_eq!(text(&t, 1), "abcd");
    assert!(t.screen().row(1).is_wrapped());
    assert_eq!(text(&t, 2), "ef");
    // 1 行だけの範囲で送った行は残らないので、上の行には印を付けない
    let mut t = term(4, 4);
    w(&mut t, "x\x1b[2;2r\x1b[2;1Habcdef");
    assert!(!t.screen().row(0).is_wrapped());
}

/// bash が、折り返した長いコマンドを短いものに替えたときの書き方。
#[test]
fn a_shortened_command_is_not_joined_with_its_output() {
    let mut t = term(6, 30);
    w(&mut t, "$ echo this is a long command that wraps");
    w(
        &mut t,
        "\x1b[A\r\x1b[C\x1b[C\x1b[K\r\n\r\x1b[K\x1b[A\x1b[C\x1b[Cecho hi\r\nhi\r\n$ ",
    );
    t.resize(6, 60);
    assert_eq!(text(&t, 0), "$ echo hi");
    assert_eq!(text(&t, 1), "hi");
}
