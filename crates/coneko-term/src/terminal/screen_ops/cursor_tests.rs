//! カーソルの移動と位置指定のテスト。省略・0・大きい値・行と列の順・後退の命令で、移動先を固定する。

use crate::terminal::*;

fn term(rows: usize, cols: usize) -> Terminal {
    Terminal::new(rows, cols)
}

fn w(t: &mut Terminal, s: &str) {
    t.write(s.as_bytes());
}

fn pos(t: &Terminal) -> (usize, usize) {
    let c = t.screen().cursor();
    (c.x, c.y)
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

/// 右端での折り返し待ちは、どの移動でも解ける。
#[test]
fn every_move_clears_pending_wrap() {
    for input in [
        "\x1b[A", "\x1b[B", "\x1b[C", "\x1b[D", "\x1b[E", "\x1b[F", "\x1b[G", "\x1b[d", "\x1b[H",
        "\x1b[e", "\x1b[a", "\x1b[`", "\x1b[f", "\x1b[I", "\x1b[Z", "\x08", "\t", "\r",
    ] {
        let mut t = term(3, 5);
        w(&mut t, "\x1b[2;1Habcde");
        assert!(t.screen().cursor().pending_wrap);
        w(&mut t, input);
        assert!(!t.screen().cursor().pending_wrap, "{input:?}");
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

/// 原点モードで、どれだけ大きな行の指定も範囲の下端に収まる（足し算があふれない）。
#[test]
fn origin_mode_huge_row_stays_in_region() {
    let mut t = term(10, 10);
    w(&mut t, "\x1b[3;6r\x1b[?6h");
    let limits = super::cursor::limits(&t.state.screen, &t.state.modes);
    assert_eq!(limits.row_from_param(usize::MAX), 5);
    w(&mut t, "\x1b[4294967295;1H");
    assert_eq!(pos(&t), (0, 5));
    w(&mut t, "\x1b[4294967295d");
    assert_eq!(pos(&t), (0, 5));
}
