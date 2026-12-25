//! カーソルの検査。移動（省略・0・大きい値・行と列の順・スクロール範囲と原点モード・折り返し待ち・後退）、
//! 保存と復元、形、タブストップ。

use super::*;
use coneko_term::screen::{AttrFlags, Color, CursorShape};

// ---- 保存と復元 ----

/// DECSC と DECRC で、カーソルの位置とペンの属性を保存して戻す。
#[test]
fn decsc_decrc_restores_position_and_attrs() {
    let mut t = term(5, 10);
    w(&mut t, "\x1b[2;3H\x1b[1;31m\x1b7\x1b[5;5H\x1b[0m\x1b8");
    assert_eq!(pos(&t), (2, 1));
    assert!(pen(&t).flags.contains(AttrFlags::BOLD));
    assert_eq!(pen(&t).fg, Color::Palette(1));
}

/// `CSI s` と `CSI u` でカーソルの位置を保存して戻す。
#[test]
fn csi_s_and_u_save_restore() {
    let mut t = term(5, 10);
    w(&mut t, "\x1b[3;4H\x1b[s\x1b[1;1H\x1b[u");
    assert_eq!(pos(&t), (3, 2));
}

/// 私用の印やパラメーターの付いた `CSI u`（kitty のキーボードの命令など）は、カーソルの復元にしない。
#[test]
fn csi_u_with_marker_or_params_is_not_restore() {
    let mut t = term(5, 10);
    w(&mut t, "\x1b[3;4H\x1b[s\x1b[1;1H\x1b[?u\x1b[>1u\x1b[5u");
    assert_eq!(pos(&t), (0, 0));
}

// ---- 移動 ----

/// IND は列を保って下へ、NEL は次の行の頭へ、RI は上へ動き、上端での RI は画面を下へスクロールする。
#[test]
fn ind_nel_ri() {
    let mut t = term(3, 10);
    w(&mut t, "ab\x1bDc");
    assert_eq!(text(&t, 1), "  c");
    w(&mut t, "\x1bEd");
    assert_eq!(text(&t, 2), "d");
    w(&mut t, "\x1bM\x1bM");
    assert_eq!(pos(&t), (1, 0));
    w(&mut t, "\x1bMX");
    // 上端での RI はスクロールダウン
    assert_eq!(lines(&t), vec![" X", "ab", "  c"]);
    assert_eq!(pos(&t), (2, 0));
}

/// 10 行 20 桁の画面で、カーソルを 5 行 10 桁目（`(9, 4)`）に置いてから `input` を書いた後の位置。
fn after(input: &str) -> (usize, usize) {
    let mut t = term(10, 20);
    w(&mut t, "\x1b[5;10H");
    assert_eq!(pos(&t), (9, 4));
    w(&mut t, input);
    pos(&t)
}

#[test]
fn moves_with_omitted_zero_and_large_counts() {
    let cases: &[(&str, (usize, usize))] = &[
        // CUU
        ("\x1b[A", (9, 3)),
        ("\x1b[0A", (9, 3)),
        ("\x1b[2A", (9, 2)),
        ("\x1b[4294967295A", (9, 0)),
        ("\x1b[99999999999A", (9, 0)),
        // CUD・VPR
        ("\x1b[B", (9, 5)),
        ("\x1b[0B", (9, 5)),
        ("\x1b[4294967295B", (9, 9)),
        ("\x1b[e", (9, 5)),
        ("\x1b[0e", (9, 5)),
        ("\x1b[3e", (9, 7)),
        ("\x1b[4294967295e", (9, 9)),
        // CUF・HPR
        ("\x1b[C", (10, 4)),
        ("\x1b[0C", (10, 4)),
        ("\x1b[4294967295C", (19, 4)),
        ("\x1b[a", (10, 4)),
        ("\x1b[0a", (10, 4)),
        ("\x1b[4a", (13, 4)),
        // CUB
        ("\x1b[D", (8, 4)),
        ("\x1b[0D", (8, 4)),
        ("\x1b[3D", (6, 4)),
        ("\x1b[4294967295D", (0, 4)),
        // CNL・CPL
        ("\x1b[E", (0, 5)),
        ("\x1b[0E", (0, 5)),
        ("\x1b[2E", (0, 6)),
        ("\x1b[4294967295E", (0, 9)),
        ("\x1b[F", (0, 3)),
        ("\x1b[0F", (0, 3)),
        ("\x1b[4294967295F", (0, 0)),
        // CHA・HPA
        ("\x1b[G", (0, 4)),
        ("\x1b[0G", (0, 4)),
        ("\x1b[3G", (2, 4)),
        ("\x1b[4294967295G", (19, 4)),
        ("\x1b[`", (0, 4)),
        ("\x1b[0`", (0, 4)),
        ("\x1b[3`", (2, 4)),
        // VPA
        ("\x1b[d", (9, 0)),
        ("\x1b[0d", (9, 0)),
        ("\x1b[3d", (9, 2)),
        ("\x1b[4294967295d", (9, 9)),
        // CHT・CBT（タブ位置は 8 桁ごと）
        ("\x1b[I", (16, 4)),
        ("\x1b[0I", (16, 4)),
        ("\x1b[2I", (19, 4)),
        ("\x1b[4294967295I", (19, 4)),
        ("\x1b[Z", (8, 4)),
        ("\x1b[0Z", (8, 4)),
        ("\x1b[2Z", (0, 4)),
        ("\x1b[4294967295Z", (0, 4)),
        // BS・HT・CR
        ("\x08", (8, 4)),
        ("\t", (16, 4)),
        ("\r", (0, 4)),
        // サブパラメーターは先頭だけ、余分なパラメーターは読み捨て
        ("\x1b[2:5A", (9, 2)),
        ("\x1b[1;2A", (9, 3)),
        ("\x1b[3;4;5G", (2, 4)),
    ];
    for &(input, expected) in cases {
        assert_eq!(after(input), expected, "{input:?}");
    }
}

#[test]
fn position_reads_row_then_column() {
    let cases: &[(&str, (usize, usize))] = &[
        ("\x1b[H", (0, 0)),
        ("\x1b[0;0H", (0, 0)),
        ("\x1b[3;7H", (6, 2)),
        ("\x1b[;7H", (6, 0)),
        ("\x1b[3H", (0, 2)),
        ("\x1b[3;H", (0, 2)),
        ("\x1b[0;7H", (6, 0)),
        ("\x1b[3;0H", (0, 2)),
        ("\x1b[4294967295;4294967295H", (19, 9)),
        ("\x1b[3:9;7:1H", (6, 2)),
        ("\x1b[3;7;1H", (6, 2)),
        ("\x1b[f", (0, 0)),
        ("\x1b[3;7f", (6, 2)),
        ("\x1b[;7f", (6, 0)),
    ];
    for &(input, expected) in cases {
        assert_eq!(after(input), expected, "{input:?}");
    }
}

/// 前置きの印や中間バイトの付いたものは、カーソルを動かさない。
#[test]
fn marked_sequences_do_not_move() {
    for input in [
        "\x1b[?5A",
        "\x1b[>2H",
        "\x1b[=3d",
        "\x1b[5$A",
        "\x1b[2!C",
        "\x1b[3;7$H",
        "\x1b[?2I",
    ] {
        assert_eq!(after(input), (9, 4), "{input:?}");
    }
}

/// CUU・CUD は、スクロール範囲の中からはその上端・下端で止まり、範囲の外からは画面の端か範囲の上端で止まる。
#[test]
fn cursor_up_down_stop_at_scroll_region_margins() {
    let mut t = term(10, 10);
    w(&mut t, "\x1b[3;6r\x1b[4;1H\x1b[9A");
    assert_eq!(pos(&t), (0, 2));
    w(&mut t, "\x1b[9B");
    assert_eq!(pos(&t), (0, 5));
    // 範囲の外（下）からは、上へは上端の行まで、下へは画面の端まで
    w(&mut t, "\x1b[9;1H\x1b[9B");
    assert_eq!(pos(&t), (0, 9));
    w(&mut t, "\x1b[9A");
    assert_eq!(pos(&t), (0, 2));
}

#[test]
fn origin_mode_rows_count_from_the_region_top() {
    let mut t = term(10, 20);
    w(&mut t, "\x1b[3;8r\x1b[?6h");
    assert_eq!(pos(&t), (0, 2));
    w(&mut t, "\x1b[2;5H");
    assert_eq!(pos(&t), (4, 3));
    w(&mut t, "\x1b[4d");
    assert_eq!(pos(&t), (4, 5));
    w(&mut t, "\x1b[99d");
    assert_eq!(pos(&t), (4, 7));
    w(&mut t, "\x1b[;3f");
    assert_eq!(pos(&t), (2, 2));
    // 列は原点モードでも画面の左端から数える
    w(&mut t, "\x1b[7G");
    assert_eq!(pos(&t), (6, 2));
}

/// 原点モードで、どれだけ大きな行の指定も範囲の下端に収まる（足し算があふれない）。
#[test]
fn origin_mode_huge_row_stays_in_region() {
    let mut t = term(10, 10);
    w(&mut t, "\x1b[3;6r\x1b[?6h");
    w(&mut t, "\x1b[4294967295;1H");
    assert_eq!(pos(&t), (0, 5));
    w(&mut t, "\x1b[4294967295d");
    assert_eq!(pos(&t), (0, 5));
}

/// 行末で折り返し待ちのとき、CUB は折り返し待ちを解いて最後の列から戻る。
#[test]
fn cursor_back_clears_pending_wrap() {
    let mut t = term(2, 5);
    w(&mut t, "abcde");
    assert!(t.screen().cursor().pending_wrap);
    w(&mut t, "\x1b[D");
    assert_eq!(pos(&t), (3, 0));
    assert!(!t.screen().cursor().pending_wrap);
}

/// 右端での折り返し待ちは、移動すると解ける（次のタブ位置への移動は別。下のテスト）。
#[test]
fn every_move_clears_pending_wrap() {
    for input in [
        "\x1b[A", "\x1b[B", "\x1b[C", "\x1b[D", "\x1b[E", "\x1b[F", "\x1b[G", "\x1b[d", "\x1b[H",
        "\x1b[e", "\x1b[a", "\x1b[`", "\x1b[f", "\x1b[Z", "\x08", "\r",
    ] {
        let mut t = term(3, 5);
        w(&mut t, "\x1b[2;1Habcde");
        assert!(t.screen().cursor().pending_wrap);
        w(&mut t, input);
        assert!(!t.screen().cursor().pending_wrap, "{input:?}");
    }
}

/// 右端で折り返しを待っているとき、次のタブ位置への移動（HT・CHT）は何もせず、次の字は折り返す（xterm と同じ）。
#[test]
fn tabs_at_the_right_edge_keep_waiting_to_wrap() {
    for tab in ["\t", "\x1b[I", "\x1b[3I"] {
        let mut t = term(3, 5);
        w(&mut t, "abcde");
        w(&mut t, tab);
        assert!(t.screen().cursor().pending_wrap, "{tab:?}");
        w(&mut t, "f");
        assert_eq!(lines(&t)[..2], ["abcde", "f"]);
        // 右端まで動いただけなら、折り返しは待たない
        w(&mut t, "\r");
        w(&mut t, tab);
        assert!(!t.screen().cursor().pending_wrap, "{tab:?}");
    }
}

/// 後退（BS）は、逆方向の折り返しのモードでだけ、折り返された前の行の末尾へ戻る。CUB と CBT は戻らない。
#[test]
fn backward_moves_at_the_left_edge() {
    let mut t = term(3, 4);
    w(&mut t, "\x1b[?45habcde\x08");
    assert_eq!(pos(&t), (0, 1));
    w(&mut t, "\x1b[D");
    assert_eq!(pos(&t), (0, 1));
    w(&mut t, "\x1b[Z");
    assert_eq!(pos(&t), (0, 1));
    w(&mut t, "\x08");
    assert_eq!(pos(&t), (3, 0));
    // 左端の BS は、モードが無ければ動かない
    w(&mut t, "\x1b[?45l\x1b[2;1H\x08");
    assert_eq!(pos(&t), (0, 1));
}

// ---- 形 ----

/// DECSCUSR の値ごとのカーソルの形と点滅。値の省略は既定に戻し、未知の値は形を変えない。
#[test]
fn decscusr() {
    let mut t = term(2, 5);
    let cases = [
        (0, CursorShape::Block, false),
        (1, CursorShape::Block, true),
        (2, CursorShape::Block, false),
        (3, CursorShape::Underline, true),
        (4, CursorShape::Underline, false),
        (5, CursorShape::Bar, true),
        (6, CursorShape::Bar, false),
    ];
    for (ps, shape, blinking) in cases {
        w(&mut t, &format!("\x1b[{ps} q"));
        let c = t.screen().cursor();
        assert_eq!((c.shape, c.blinking), (shape, blinking), "ps={ps}");
    }
    w(&mut t, "\x1b[ q");
    assert_eq!(t.screen().cursor().shape, CursorShape::Block);
    w(&mut t, "\x1b[4 q\x1b[9 q");
    assert_eq!(t.screen().cursor().shape, CursorShape::Underline);
}

/// 呼ぶ側が決めた点滅の既定には、値 0（と省略）の DECSCUSR・RIS・[`Terminal::reset`] で戻る。書き出した画面は、
/// 書かれる側の既定が違っても同じ見た目になる。
#[test]
fn cursor_returns_to_the_blinking_chosen_by_the_host() {
    for blinking in [true, false] {
        let mut t = term(2, 5);
        t.screen_mut().set_default_cursor_blinking(blinking);
        assert_eq!(t.screen().cursor().blinking, blinking);
        let style = |t: &Terminal| (t.screen().cursor().shape, t.screen().cursor().blinking);
        let other = if blinking { "\x1b[6 q" } else { "\x1b[5 q" };
        for back in ["\x1b[0 q", "\x1b[ q", "\x1bc"] {
            w(&mut t, other);
            assert_eq!(style(&t), (CursorShape::Bar, !blinking));
            w(&mut t, back);
            assert_eq!(style(&t), (CursorShape::Block, blinking), "{back:?}");
        }
        let mut restored = term(2, 5);
        restored.screen_mut().set_default_cursor_blinking(!blinking);
        restored.write(&t.serialize(0));
        assert_eq!(style(&restored), style(&t));
        w(&mut t, other);
        t.reset();
        assert_eq!(style(&t), (CursorShape::Block, blinking));
    }
}

// ---- タブストップ ----

/// HTS はカーソルの列にタブストップを置き、HT はそこへ進む。
#[test]
fn hts_sets_tab_stop() {
    let mut t = term(2, 20);
    w(&mut t, "\x1b[3g\x1b[1;5H\x1bH\r\tX");
    assert_eq!(text(&t, 0), "    X");
}

/// CHT・CBT はタブストップを前後に数えて動き、TBC は 1 つまたはすべてのタブストップを消す。
/// タブストップが無いときの CHT は行末まで進む。
#[test]
fn tbc_cht_cbt() {
    let mut t = term(2, 40);
    w(&mut t, "\x1b[2I");
    assert_eq!(pos(&t), (16, 0));
    w(&mut t, "\x1b[Z");
    assert_eq!(pos(&t), (8, 0));
    w(&mut t, "\x1b[2Z");
    assert_eq!(pos(&t), (0, 0));
    w(&mut t, "\x1b[9G\x1b[g");
    assert_eq!(t.screen().tab_stops(), vec![16, 24, 32]);
    w(&mut t, "\x1b[3g");
    assert!(t.screen().tab_stops().is_empty());
    w(&mut t, "\x1b[I");
    assert_eq!(pos(&t), (39, 0));
}
