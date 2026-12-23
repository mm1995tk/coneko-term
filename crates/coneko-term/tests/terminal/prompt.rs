//! シェルのプロンプトの印（OSC 133）で、シェルが入力を受けている行に印を付けるテスト。
//!
//! 印の意味の移り変わりは `ShellInput` の単体テスト（`src/protocols/display/prompt.rs` の中）が確かめる。ここでは、
//! 端末に OSC 133 を書いたときの行の印、知らない印と登録した OSC への転送、リセットのあとを見る。
//! 幅を変えたときにプロンプトを組み直さない扱いは、行の組み直しとまたがるので結合テスト
//! （`tests/cross_feature/prompt_resize.rs`）に置く。

use coneko_term::{Event, Terminal};
fn term(rows: usize, cols: usize) -> Terminal {
    Terminal::new(rows, cols)
}

fn w(t: &mut Terminal, s: &str) {
    t.write(s.as_bytes());
}

#[test]
fn osc_133_marks_the_lines_the_shell_takes_input_on() {
    let mut t = term(5, 10);
    w(
        &mut t,
        "\x1b]133;A\x07$ ls\r\n\x1b]133;C\x07out\r\n\x1b]133;D;0\x07\x1b]133;A\x07$ ",
    );
    let s = t.screen();
    assert!(s.row(0).is_input());
    assert!(!s.row(1).is_input());
    assert!(s.row(2).is_input());
    assert!(!s.row(3).is_input());
    // 消した行の印は消える
    w(&mut t, "\x1b[2K");
    assert!(!t.screen().row(2).is_input());
}

#[test]
fn no_osc_133_means_no_input_lines() {
    let mut t = term(3, 10);
    w(&mut t, "$ ls\r\n");
    assert!(!t.screen().row(0).is_input());
}

#[test]
fn osc_133_is_tracked_when_the_host_registers_it() {
    let mut t = term(3, 10);
    t.register_osc(133);
    w(&mut t, "\x1b]133;A\x07$");
    assert!(t.screen().row(0).is_input());
}

#[test]
fn unknown_osc_133_marks_are_sent_to_the_host_and_change_nothing() {
    let mut t = term(3, 10);
    t.register_osc(133);
    w(&mut t, "\x1b]133;E\x07\x1b]133;\x1b\\\x1b]133;a;x=1\x07$");
    assert!(!t.screen().row(0).is_input());
    assert_eq!(
        t.take_events(),
        vec![
            Event::Osc {
                ident: 133,
                data: b"E".to_vec()
            },
            Event::Osc {
                ident: 133,
                data: vec![]
            },
            Event::Osc {
                ident: 133,
                data: b"a;x=1".to_vec()
            },
        ]
    );
    // 入力中に来ても、入力状態を変えない
    w(&mut t, "\x1b]133;A\x07\x1b]133;E\x07\r\n$");
    assert!(t.screen().row(1).is_input());
}

#[test]
fn osc_133_with_leading_zero_is_not_a_prompt_mark() {
    let mut t = term(3, 10);
    w(&mut t, "\x1b]0133;A\x07$");
    assert!(!t.screen().row(0).is_input());
    // 登録していれば、先頭の 0 を除いた番号（133）として呼ぶ側に渡す。プロンプトの印にはしない
    t.register_osc(133);
    w(&mut t, "\x1b]0133;A\x07");
    assert_eq!(
        t.take_events(),
        vec![Event::Osc {
            ident: 133,
            data: b"A".to_vec()
        }]
    );
    assert!(!t.screen().row(0).is_input());
}

// ---- リセットのあと ----

/// OSC 133 の `C` を受け取らせ、入力中にしてから、`reset` で初期状態へ戻す。
fn shell_state_after(reset: impl Fn(&mut Terminal)) -> Terminal {
    let mut t = term(5, 10);
    w(
        &mut t,
        "\x1b]133;A\x07$ \x1b]133;C\x07\r\n\x1b]133;D\x07\x1b]133;A\x07\x1b]133;B\x07",
    );
    reset(&mut t);
    t
}

fn ris(t: &mut Terminal) {
    w(t, "\x1bc");
}

#[test]
fn reset_forgets_that_the_shell_is_taking_input() {
    for reset in [ris, Terminal::reset] {
        let mut t = shell_state_after(reset);
        w(&mut t, "ls");
        assert!(!t.screen().row(0).is_input());
    }
}

/// リセットのあとは、シェルが `C` を出すことを忘れる。書き出しに `C` を出すシェルだという印（`133;C`）を
/// 書かず、`A` を受けてもプロンプトの始まりの印を付けない。印が無いので、入力の行にカーソルがあっても、
/// 幅を変えるとプロンプトの行を組み直す（印があれば、組み直さずに切り詰めて残す）。
#[test]
fn reset_forgets_that_the_shell_marks_output() {
    for reset in [ris, Terminal::reset] {
        let mut t = shell_state_after(reset);
        w(&mut t, "\x1b]133;A\x07$ abcdefgh");
        assert!(t.screen().row(0).is_input());
        let s = String::from_utf8(t.serialize(0)).unwrap();
        assert!(!s.contains("133;C"), "{s:?}");
        t.resize(5, 5);
        let row =
            |y: usize| -> String { t.screen().row(y).cells().iter().map(|c| c.text()).collect() };
        assert_eq!([row(0), row(1)], ["$ abc", "defgh"]);
    }
}
