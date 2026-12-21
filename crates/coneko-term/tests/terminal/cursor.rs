//! カーソルの移動・保存と復元・形と、タブストップの検査。

use super::*;
use coneko_term::screen::cell::{AttrFlags, Color};
use coneko_term::screen::CursorShape;

/// DECSC と DECRC で、カーソルの位置とペンの属性を保存して戻す。
#[test]
fn decsc_decrc_restores_position_and_attrs() {
    let mut t = term(5, 10);
    w(&mut t, "\x1b[2;3H\x1b[1;31m\x1b7\x1b[5;5H\x1b[0m\x1b8");
    assert_eq!(pos(&t), (2, 1));
    assert!(pen(&t).flags.contains(AttrFlags::BOLD));
    assert_eq!(pen(&t).fg, Color::Palette(1));
}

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

/// CSI の各種のカーソル移動（CUP・CUU・CUD・CUF・CUB・CNL・CPL・CHA・VPA・VPR・HPR・HPA・HVP）。
#[test]
fn cursor_moves() {
    let mut t = term(10, 20);
    w(&mut t, "\x1b[5;7H");
    assert_eq!(pos(&t), (6, 4));
    w(&mut t, "\x1b[2A");
    assert_eq!(pos(&t), (6, 2));
    w(&mut t, "\x1b[B");
    assert_eq!(pos(&t), (6, 3));
    w(&mut t, "\x1b[3C");
    assert_eq!(pos(&t), (9, 3));
    w(&mut t, "\x1b[2D");
    assert_eq!(pos(&t), (7, 3));
    w(&mut t, "\x1b[2E");
    assert_eq!(pos(&t), (0, 5));
    w(&mut t, "\x1b[3F");
    assert_eq!(pos(&t), (0, 2));
    w(&mut t, "\x1b[8G");
    assert_eq!(pos(&t), (7, 2));
    w(&mut t, "\x1b[5d");
    assert_eq!(pos(&t), (7, 4));
    w(&mut t, "\x1b[2e\x1b[3a");
    assert_eq!(pos(&t), (10, 6));
    w(&mut t, "\x1b[3`");
    assert_eq!(pos(&t), (2, 6));
    w(&mut t, "\x1b[2;4f");
    assert_eq!(pos(&t), (3, 1));
    w(&mut t, "\x1b[H");
    assert_eq!(pos(&t), (0, 0));
}

/// 移動量の 0 は 1 として扱い、画面の外への移動は端で止まる（u32 の最大値でもあふれない）。
#[test]
fn cursor_zero_param_means_one_and_clamps() {
    let mut t = term(5, 10);
    w(&mut t, "\x1b[0;0H");
    assert_eq!(pos(&t), (0, 0));
    w(&mut t, "\x1b[0C");
    assert_eq!(pos(&t), (1, 0));
    w(&mut t, "\x1b[99;99H");
    assert_eq!(pos(&t), (9, 4));
    w(&mut t, "\x1b[99A\x1b[99D");
    assert_eq!(pos(&t), (0, 0));
    w(&mut t, "\x1b[4294967295C\x1b[4294967295B");
    assert_eq!(pos(&t), (9, 4));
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

/// DECSCUSR の値ごとのカーソルの形と点滅。値の省略は既定に戻し、未知の値は形を変えない。
#[test]
fn decscusr() {
    let mut t = term(2, 5);
    let cases = [
        (0, CursorShape::Block, true),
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
