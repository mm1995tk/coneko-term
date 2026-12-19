//! 問い合わせ（DA・DSR・DECRQM）と色の積み上げ（`CSI #`・OSC 30001・30101）のテスト。
//! 型付きの命令に移す前の動作を固めるため、移す前の作業コピーでも同じく通る形で書く。

use super::*;

fn term() -> Terminal {
    Terminal::new(10, 10)
}

fn w(t: &mut Terminal, s: &[u8]) {
    t.write(s);
}

fn out(t: &mut Terminal) -> Vec<u8> {
    t.take_output()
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
    let cases: [(&[u8], &[u8]); 12] = [
        (b"\x1b[c", b"\x1b[?1;2c"),
        (b"\x1b[0c", b"\x1b[?1;2c"),
        (b"\x1b[;c", b"\x1b[?1;2c"),
        (b"\x1b[0;5c", b"\x1b[?1;2c"),
        (b"\x1b[>c", b"\x1b[>0;276;0c"),
        (b"\x1b[>0c", b"\x1b[>0;276;0c"),
        (b"\x1b[5n", b"\x1b[0n"),
        (b"\x1b[6:1n", b"\x1b[1;1R"),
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
fn colour_stack_csi_forms() {
    let mut t = term();
    // 2 つ目のパラメーターは見ない。印や中間バイトの違うものは扱わない。
    w(
        &mut t,
        b"\x1b]10;#010101\x07\x1b[0;3#P\x1b[?#P\x1b[!#P\x1b[#R",
    );
    assert_eq!(out(&mut t), b"\x1b[1;1#Q");
    w(&mut t, b"\x1b]10;#020202\x07\x1b[?#Q\x1b[#Q");
    assert_eq!(t.colors().foreground, [1, 1, 1]);
    w(&mut t, b"\x1b[5#R");
    assert_eq!(out(&mut t), b"\x1b[0;0#Q");
}

#[test]
fn colour_stack_osc_forms() {
    let mut t = term();
    // BEL でも ST でも積み、戻す。
    w(
        &mut t,
        b"\x1b]10;#010101\x07\x1b]30001\x1b\\\x1b]30001\x07\x1b[#R",
    );
    assert_eq!(out(&mut t), b"\x1b[2;2#Q");
    w(&mut t, b"\x1b]10;#020202\x07\x1b]30101\x1b\\");
    assert_eq!(t.colors().foreground, [1, 1, 1]);
    // `;` の付いたもの・先頭に 0 の付いたものは扱わない。
    w(
        &mut t,
        b"\x1b]30001;x\x07\x1b]030001\x07\x1b]30101;\x07\x1b[#R",
    );
    assert_eq!(out(&mut t), b"\x1b[1;1#Q");
    assert!(t.take_events().is_empty());
}

#[test]
fn colour_stack_osc_goes_to_the_host_when_registered() {
    let mut t = term();
    w(&mut t, b"\x1b]10;#010101\x07\x1b[#P\x1b]10;#020202\x07");
    t.register_osc(30001);
    t.register_osc(30101);
    w(&mut t, b"\x1b]30001\x07\x1b]30101\x1b\\\x1b]030001\x07");
    // 積まれず、戻らない。
    assert_eq!(t.colors().foreground, [2, 2, 2]);
    w(&mut t, b"\x1b[#R");
    assert_eq!(out(&mut t), b"\x1b[1;1#Q");
    assert_eq!(
        t.take_events(),
        vec![
            Event::Osc {
                ident: 30001,
                data: vec![]
            },
            Event::Osc {
                ident: 30101,
                data: vec![]
            },
            Event::Osc {
                ident: 30001,
                data: vec![]
            },
        ]
    );
    // CSI の形は登録に関わらず積む。
    w(&mut t, b"\x1b[#P\x1b[#R");
    assert_eq!(out(&mut t), b"\x1b[2;2#Q");
}

/// OSC の形の色の積み上げは、ほかの OSC と同じく、中身（番号だけ）の長さで仕事量を数える。
#[test]
fn colour_stack_osc_work_counts_its_number_like_other_oscs() {
    let spent = |input: &[u8]| {
        let mut t = term();
        assert_eq!(t.write_budgeted(input, u64::MAX), input.len());
        t.work_spent()
    };
    // 39999 は型の無い OSC（何もしない）。中身の長さは同じ 5
    assert_eq!(spent(b"\x1b]30001\x07"), spent(b"\x1b]39999\x07"));
    assert_eq!(spent(b"\x1b]30101\x1b\\"), spent(b"\x1b]39999\x1b\\"));
}
