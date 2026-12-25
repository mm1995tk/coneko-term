//! 不正な入力の検査。知らない制御文字やシーケンスは捨て、壊れた入力や極端な値でもパニックしないことを見る。

use super::*;

/// 意味を持たない C0 の制御文字は捨て、前後の字はそのまま書く。
#[test]
fn unknown_c0_is_ignored() {
    let mut t = term(2, 5);
    w(&mut t, "a\x00\x01\x05\x1fb");
    assert_eq!(text(&t, 0), "ab");
}

/// 対応していない CSI・ESC・DCS・APC は、画面に字を残さず、イベントにもしない。
#[test]
fn unknown_sequences_are_dropped() {
    let mut t = term(3, 10);
    w(
        &mut t,
        "a\x1b[?25l\x1b[>c\x1b[99z\x1b[1;2;3;4;5Y\x1b%G\x1bPq...\x1b\\\x1b_Gi=1\x1b\\\x1b[=1u\x1b[0 P\x1b[1$~b",
    );
    assert_eq!(text(&t, 0), "ab");
    assert!(t.take_events().is_empty());
}

/// でたらめなバイト列と、極端に大きな数やスクロール範囲の端を使うシーケンスでパニックしない。
#[test]
fn garbage_does_not_panic() {
    let mut t = term(3, 4);
    let mut x: u32 = 12345;
    let mut bytes = Vec::new();
    for _ in 0..20000 {
        x = x.wrapping_mul(1103515245).wrapping_add(12345);
        bytes.push((x >> 16) as u8);
    }
    t.write(&bytes);
    // 大きな数やスクロール範囲の端
    t.write(
        b"\x1b[999999999999;999999999999H\x1b[999999999999L\x1b[1;1r\x1b[3;1r\x1b[999999999999@",
    );
    t.write(b"\x1b[999999999999P\x1b[999999999999M\x1b[999999999999S\x1b[999999999999T");
    t.write(b"\x1b[999999999999 @\x1b[999999999999 A\x1b[999999999999'}\x1b[999999999999'~");
}

/// 1 行 1 列の画面で、行と字の挿入・削除・スクロール・消去を受けてもパニックせず、カーソルは原点にある。
#[test]
fn works_with_one_cell_screen() {
    let mut t = term(1, 1);
    w(
        &mut t,
        "ab\r\n\x1b[L\x1b[M\x1b[@\x1b[P\x1b[r\x1b[1;1r\x1b[S\x1b[T\x1bM\x1bD\x1b[2J\x1b[2K",
    );
    w(
        &mut t,
        "\x1b[1\"qa\x1b[?2J\x1b[ @a\x1b[ A\x1b['}\x1b['~\x1b[?K\x1b[!p",
    );
    assert_eq!(pos(&t), (0, 0));
}
