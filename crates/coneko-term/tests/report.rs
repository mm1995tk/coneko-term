//! 問い合わせ（DA・DSR・DECRQM）への返答のテスト。
//!
//! 返答のバイト列、返答しない入力（違う印・中間バイト・定義に無い値）、原点モードでのカーソルの位置の
//! 数え方、1 バイトずつ書いても同じ返答になることを確かめる。

use coneko_term::Terminal;

fn term() -> Terminal {
    Terminal::new(10, 10)
}

fn w(t: &mut Terminal, s: &[u8]) {
    t.write(s);
}

fn out(t: &mut Terminal) -> Vec<u8> {
    t.take_output()
}

fn out_str(t: &mut Terminal) -> String {
    String::from_utf8(t.take_output()).unwrap()
}

/// 1 バイトずつ書いても、まとめて書いたときと同じ返答になる。
fn same_when_split(input: &[u8], expected: &[u8]) {
    let mut whole = term();
    w(&mut whole, input);
    assert_eq!(out(&mut whole), expected, "まとめて: {input:?}");
    let mut split = term();
    for &b in input {
        w(&mut split, &[b]);
    }
    assert_eq!(out(&mut split), expected, "1 バイトずつ: {input:?}");
}

#[test]
fn queries_answered() {
    let cases: [(&[u8], &[u8]); 11] = [
        (b"\x1b[c", b"\x1b[?1;2c"),
        (b"\x1b[0c", b"\x1b[?1;2c"),
        (b"\x1b[;c", b"\x1b[?1;2c"),
        (b"\x1b[0;5c", b"\x1b[?1;2c"),
        (b"\x1b[>c", b"\x1b[>0;276;0c"),
        (b"\x1b[>0c", b"\x1b[>0;276;0c"),
        (b"\x1b[5n", b"\x1b[0n"),
        (b"\x1b[?6n", b"\x1b[?1;1R"),
        (b"\x1b[$p", b"\x1b[0;0$y"),
        (b"\x1b[?4294967295$p", b"\x1b[?4294967295;0$y"),
        (b"\x1b[?25;1$p", b"\x1b[?25;1$y"),
    ];
    for (input, expected) in cases {
        same_when_split(input, expected);
    }
}

#[test]
fn queries_not_answered() {
    for input in [
        &b"\x1b[1c"[..],
        b"\x1b[>1c",
        b"\x1b[?c",
        b"\x1b[=c",
        b"\x1b[7n",
        // サブパラメーターの意味は決まっていない
        b"\x1b[6:1n",
        b"\x1b[0n",
        b"\x1b[?5n",
        b"\x1b[>6n",
        b"\x1b[?1!$p",
        b"\x1b[1$$p",
        b"\x1b[>1$p",
        b"\x1b[?#R",
        b"\x1b[!#R",
        b"\x1b[1R",
        b"\x1b[?1;2$y",
    ] {
        same_when_split(input, b"");
    }
}

#[test]
fn cursor_position_in_origin_mode() {
    let mut t = term();
    w(
        &mut t,
        b"\x1b[3;6r\x1b[?6h\x1b[2;5H\x1b[6n\x1b[?6n\x1b[?6l\x1b[6n",
    );
    assert_eq!(out(&mut t), b"\x1b[2;5R\x1b[?2;5R\x1b[1;1R");
}

#[test]
fn device_status_report() {
    let mut t = term();
    w(&mut t, b"\x1b[5n");
    assert_eq!(out_str(&mut t), "\x1b[0n");
    w(&mut t, b"\x1b[3;4H\x1b[6n");
    assert_eq!(out_str(&mut t), "\x1b[3;4R");
    w(&mut t, b"\x1b[?6n");
    assert_eq!(out_str(&mut t), "\x1b[?3;4R");
    w(&mut t, b"\x1b[7n");
    assert!(out_str(&mut t).is_empty());
}

#[test]
fn decrqm_ansi() {
    let mut t = term();
    w(&mut t, b"\x1b[4$p\x1b[20$p\x1b[99$p");
    assert_eq!(out_str(&mut t), "\x1b[4;2$y\x1b[20;2$y\x1b[99;0$y");
    w(&mut t, b"\x1b[4h\x1b[20h\x1b[4$p\x1b[20$p");
    assert_eq!(out_str(&mut t), "\x1b[4;1$y\x1b[20;1$y");
}

#[test]
fn decrqm_dec() {
    let mut t = term();
    w(
        &mut t,
        b"\x1b[?1$p\x1b[?7$p\x1b[?25$p\x1b[?2004$p\x1b[?9999$p",
    );
    assert_eq!(
        out_str(&mut t),
        "\x1b[?1;2$y\x1b[?7;1$y\x1b[?25;1$y\x1b[?2004;2$y\x1b[?9999;0$y"
    );
    w(
        &mut t,
        b"\x1b[?1h\x1b[?7l\x1b[?25l\x1b[?2004h\x1b[?1006h\x1b[?1003h\x1b[?1049h",
    );
    w(
        &mut t,
        b"\x1b[?1$p\x1b[?7$p\x1b[?25$p\x1b[?2004$p\x1b[?1006$p\x1b[?1003$p",
    );
    w(&mut t, b"\x1b[?1049$p\x1b[?1000$p");
    assert_eq!(
        out_str(&mut t),
        "\x1b[?1;1$y\x1b[?7;2$y\x1b[?25;2$y\x1b[?2004;1$y\x1b[?1006;1$y\x1b[?1003;1$y\
         \x1b[?1049;1$y\x1b[?1000;2$y"
    );
}
