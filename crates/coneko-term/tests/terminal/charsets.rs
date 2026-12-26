//! 文字集合の指定（SCS）と呼び出し（SO・SI・LS2・LS3）の検査。

use super::*;

/// G0 に DEC の線画を指定すると罫線になり、ASCII に戻すと元の字になる。
#[test]
fn dec_line_drawing_with_designation() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b(0lqk\x1b(Bq");
    assert_eq!(text(&t, 0), "┌─┐q");
}

/// 線画の文字集合でも、ASCII でない字は変えない。
#[test]
fn non_ascii_is_not_mapped() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b(0qéあ");
    assert_eq!(text(&t, 0), "─éあ");
}

/// SO で G1 を、SI で G0 を呼び出す。
#[test]
fn shift_out_and_in() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b)0x\x0ex\x0fx");
    assert_eq!(text(&t, 0), "x│x");
}

/// UK の文字集合では `#` が `£` になる。
#[test]
fn uk_charset() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b(A#\x1b(B#");
    assert_eq!(text(&t, 0), "£#");
}

/// DECSC は文字集合も保存し、DECRC で戻す。
#[test]
fn charset_is_saved_by_decsc() {
    let mut t = term(2, 10);
    w(&mut t, "a\x1b(0\x1b7\x1b(Bq\x1b8q");
    assert_eq!(text(&t, 0), "a─");
}

/// DECSC の前の DECRC は、文字集合を既定（G0 が ASCII）に戻す。
#[test]
fn charset_restore_without_decsc_is_ascii() {
    let mut t = term(2, 10);
    // DECSC の前に DECRC を受けると、文字集合は既定（G0 が ASCII）に戻る
    w(&mut t, "\x1b(0q\x1b8q");
    assert_eq!(text(&t, 0), "q");
}

/// DECSC で保存する文字集合は、カーソルと同じく画面ごと。代替画面の中の DECSC は、`CSI ? 1049 l` で主画面に
/// 戻る文字集合を変えない。
#[test]
fn decsc_in_alt_screen_keeps_main_saved_charset() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[?1049h\x1b(0\x1b7\x1b(B\x1b[?1049lqqq");
    assert_eq!(text(&t, 0), "qqq");
}

/// 主画面の DECSC で保存した文字集合は、代替画面の DECRC に出ない。主画面に戻れば、DECRC で戻る。
#[test]
fn main_saved_charset_is_not_restored_in_alt_screen() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b(0\x1b7\x1b(B\x1b[?47h\x1b8qqq");
    assert_eq!(text(&t, 0), "qqq");
    w(&mut t, "\x1b[?47l\x1b8q");
    assert_eq!(text(&t, 0), "─");
}

/// 代替画面で保存した文字集合は、カーソルと同じく、代替画面に入り直すと残らない。
#[test]
fn alt_saved_charset_is_dropped_when_alt_screen_starts_again() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b[?47h\x1b(0\x1b7\x1b(B\x1b[?47l\x1b[?47h\x1b8q");
    assert_eq!(text(&t, 0), "q");
}

/// 対応していない文字集合を指定すると、その G は ASCII に戻る。
#[test]
fn unsupported_designation_resets_set_to_ascii() {
    let mut t = term(2, 10);
    // G1 に UK を指定して呼び出し、そのあと G1 に未対応の文字集合（`C`）を指定する
    w(&mut t, "\x1b)A\x0e#\x1b)C#");
    assert_eq!(text(&t, 0), "£#");
}

/// 中間バイトが 2 つの指定と 96 文字集合の指定は、今の指定を変えない。
#[test]
fn other_designations_change_nothing() {
    let mut t = term(2, 10);
    // 中間バイトが 2 つの指定と、96 文字集合の指定は、G0 の UK を変えない
    w(&mut t, "\x1b(A#\x1b(%5#\x1b-B#");
    assert_eq!(text(&t, 0), "£££");
}

/// LS2（`ESC n`）と LS3（`ESC o`）で G2・G3 を呼び出し、SI で G0 に戻る。
#[test]
fn locking_shift_two_and_three() {
    let mut t = term(2, 10);
    w(&mut t, "\x1b*0\x1b+A\x1bnq\x1bo#\x0fq");
    assert_eq!(text(&t, 0), "─£q");
}
