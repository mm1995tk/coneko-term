//! シェルのプロンプトの印（OSC 133）と、幅を変えたときの行の組み直し（`Buffer::reflow`）を通して検査する。
//!
//! シェルが入力を受けている間は、プロンプトの始まりから下を組み直さずに残し（幅に合わせて切り詰めるか
//! 空白で延ばす）、シェルが SIGWINCH で描き直すのに任せる。印の付け方はシェルの機能、組み直しは画面の
//! 機能が受け持つので、どちらか一方のテストだけでは、描き直しのあとにプロンプトが 1 回だけ残ることを
//! 確かめられない。

use super::*;
use coneko_term::screen::Line;

/// スクロールバックと画面を、折り返しでつながった行を 1 本にして並べる（末尾の空行は除く）。
fn logical_lines(t: &Terminal) -> Vec<String> {
    let s = t.screen();
    let rows: Vec<&Line> = (0..s.scrollback_len())
        .map(|i| s.scrollback_row(i))
        .chain((0..s.rows()).map(|y| s.row(y)))
        .collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    for l in rows {
        let text: String = l
            .cells()
            .iter()
            .map(|c| if c.is_empty() { " ".into() } else { c.text() })
            .collect();
        cur.push_str(if l.is_wrapped() {
            &text
        } else {
            text.trim_end()
        });
        if !l.is_wrapped() {
            out.push(std::mem::take(&mut cur));
        }
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out
}

const PROMPT1_LEN: usize = 120;

fn prompt1() -> String {
    format!("~/work/{}", "d".repeat(PROMPT1_LEN - 7))
}

fn ls_lines() -> Vec<String> {
    (0..5)
        .map(|i| format!("ls{i}:{}", "x".repeat(130)))
        .collect()
}

/// `ls` の長い行 5 本のあとに、2 行のプロンプト（1 行目は 100 列より長い）を書いた端末。
/// `marks` が真なら、OSC 133 の `A`・`B` を付ける。
fn shell_term(marks: bool) -> Terminal {
    let mut t = term(24, 100);
    // 前のコマンドの出力の始まり。シェルが `C` を出すと分かってから、プロンプトの始まりの印をつける
    w(&mut t, "\x1b]133;C\x07");
    for l in ls_lines() {
        w(&mut t, &format!("{l}\r\n"));
    }
    w(&mut t, &prompt(marks));
    t
}

fn prompt(marks: bool) -> String {
    let (a, b) = if marks {
        ("\x1b]133;A\x07", "\x1b]133;B\x07")
    } else {
        ("", "")
    };
    format!("{a}{}\r\n% {b}", prompt1())
}

/// zsh が SIGWINCH で描き直す出力。`up` は、シェルが覚えている、プロンプトの先頭へ戻る段数。
fn zsh_redraw(up: usize, marks: bool) -> String {
    format!("\r{}\x1b[0m\x1b[J{}", "\x1b[A".repeat(up), prompt(marks))
}

fn expected_after_redraw() -> Vec<String> {
    let mut v = ls_lines();
    v.push(prompt1());
    v.push("%".to_string());
    v
}

#[test]
fn prompt_is_redrawn_by_the_shell_instead_of_reflowed() {
    let mut t = shell_term(true);
    t.resize(24, 60);
    // 上の `ls` は組み直される（3 行ずつ）
    assert_eq!(text(&t, 0), format!("ls0:{}", "x".repeat(56)));
    // 組み直さず、プロンプトの始まりから下も、行の数を変えずに前の中身を残す（60 列に切り詰める）
    assert_eq!(text(&t, 15), prompt1()[..60]);
    assert_eq!(text(&t, 16), prompt1()[100..]);
    assert_eq!(text(&t, 17), "%");
    assert_eq!(t.screen().row(15).cells().len(), 60);
    // カーソルは、始まりから同じ段目（2 段目）に残る
    let c = t.screen().cursor();
    assert_eq!(c.y, 5 * 3 + 2);
    assert_eq!(c.x, 2);
    // シェルが描き直すと、プロンプトの 1 行目は 1 回だけ出る
    w(&mut t, &zsh_redraw(2, true));
    assert_eq!(logical_lines(&t), expected_after_redraw());
    assert_eq!(t.screen().scrollback_len(), 0);
}

#[test]
fn prompt_keeps_its_contents_when_widened() {
    let mut t = shell_term(true);
    t.resize(24, 140);
    // `ls` は 1 行ずつになる。プロンプトの行は組み直さず、空白で延ばす（行の数は 3 行のまま）
    assert_eq!(text(&t, 4), format!("ls4:{}", "x".repeat(130)));
    assert_eq!(text(&t, 5), prompt1()[..100]);
    assert_eq!(text(&t, 6), prompt1()[100..]);
    assert_eq!(text(&t, 7), "%");
    assert_eq!(t.screen().row(5).cells().len(), 140);
    let c = t.screen().cursor();
    assert_eq!(c.y, 5 + 2);
    assert_eq!(c.x, 2);
    // 描き直しのあと、切れ端は残らない
    w(&mut t, &zsh_redraw(2, true));
    assert_eq!(logical_lines(&t), expected_after_redraw());
    assert_eq!(t.screen().scrollback_len(), 0);
}

#[test]
fn prompt_keeps_its_contents_when_resized_again_before_the_redraw() {
    // ドラッグの間は、シェルの描き直しが届く前にまた幅が変わる
    let mut t = shell_term(true);
    t.resize(24, 60);
    t.resize(24, 40);
    assert_eq!(text(&t, 5 * 4), prompt1()[..40]);
    assert_eq!(text(&t, 5 * 4 + 2), "%");
    t.resize(24, 100);
    w(&mut t, &zsh_redraw(2, true));
    assert_eq!(logical_lines(&t), expected_after_redraw());
}

#[test]
fn wide_char_cut_at_the_right_edge_is_dropped_from_the_kept_prompt() {
    let mut t = term(8, 20);
    w(&mut t, "\x1b]133;C\x07\x1b]133;A\x07$ ");
    w(&mut t, "ab\u{3042}\u{3044}\x1b]133;B\x07");
    // 「$ ab」の 4 列のあとに、全角 2 字が 4〜7 列に入る。5 列にすると「あ」が半分切れる
    t.resize(8, 5);
    assert_eq!(text(&t, 0), "$ ab");
}

#[test]
fn prompt_does_not_pile_up_when_narrowed_step_by_step() {
    let mut t = shell_term(true);
    let mut width = 100;
    while width > 60 {
        let up = PROMPT1_LEN.div_ceil(width);
        width -= 3;
        t.resize(24, width);
        w(&mut t, &zsh_redraw(up, true));
        assert_eq!(logical_lines(&t), expected_after_redraw(), "{width} 列");
    }
}

#[test]
fn only_the_lines_from_the_prompt_start_are_kept_not_reflowed() {
    let mut t = term(8, 20);
    w(
        &mut t,
        "\x1b]133;C\x07out\r\n\x1b]133;A\x07$ \x1b]133;B\x07",
    );
    t.resize(8, 10);
    assert_eq!(logical_lines(&t), ["out", "$"]);
    assert_eq!(t.screen().cursor().y, 1);
}

#[test]
fn cursor_outside_the_prompt_reflows_as_before() {
    let mut t = term(8, 20);
    w(&mut t, "\x1b]133;A\x07$ ls\r\n\x1b]133;C\x07");
    w(&mut t, &"y".repeat(30));
    w(&mut t, "\r\n\x1b]133;D;0\x07");
    t.resize(8, 10);
    assert_eq!(logical_lines(&t), ["$ ls", &"y".repeat(30)]);
}

#[test]
fn shell_without_osc_133_is_reflowed_as_before() {
    let mut t = shell_term(false);
    t.resize(24, 60);
    // プロンプトも組み直される
    let mut want = ls_lines();
    want.push(prompt1());
    want.push("%".to_string());
    assert_eq!(logical_lines(&t), want);
    let c = t.screen().cursor();
    assert_eq!(c.y, 5 * 3 + 2);
    assert_eq!(c.x, 2);
}

#[test]
fn shell_that_never_sends_osc_133_c_is_reflowed_as_before() {
    // `A` だけのシェルは、実行中のコマンドの出力の行にも入力の印がつくので、空にすると出力が消える
    let mut t = term(8, 20);
    w(&mut t, "\x1b]133;A\x07$ make\r\n");
    w(&mut t, "line1\r\nline2\r\nline3");
    t.resize(8, 10);
    assert_eq!(logical_lines(&t), ["$ make", "line1", "line2", "line3"]);
}

#[test]
fn alt_screen_does_not_change_the_primary_prompt_rule() {
    // 全画面のプログラムを動かしている間も、主画面のプロンプトは組み直されず、切り詰めて残る（シェルが描き直す前提）
    let mut t = shell_term(true);
    w(&mut t, "\x1b[?1049h");
    t.resize(24, 60);
    w(&mut t, "\x1b[?1049l");
    assert_eq!(logical_lines(&t)[..5], ls_lines()[..]);
    assert_eq!(text(&t, 15), prompt1()[..60]);
}

/// `A` をプロンプトの外（bash の `PROMPT_COMMAND` など）で出すシェルは、描き直すときに `A` を送り直さない。
/// 行を消して描き直しても、組み直さないのは今のプロンプトだけで、前のプロンプトからの出力は組み直す。
#[test]
fn a_prompt_redrawn_without_its_mark_is_still_the_current_prompt() {
    for (output, want) in [
        (
            "0123456789 the output of make\r\n",
            &["$ make", "0123456789 the output of make", "$ l"][..],
        ),
        ("", &["$ make", "$ l"]),
    ] {
        let mut t = term(12, 40);
        w(
            &mut t,
            "\x1b]133;C\x07\x1b]133;A\x07$ make\r\n\x1b]133;C\x07",
        );
        w(&mut t, output);
        w(&mut t, "\x1b]133;A\x07$ l");
        for cols in [30, 20, 5, 40] {
            t.resize(12, cols);
            w(&mut t, "\r\x1b[K\r$ l");
            if cols > 5 {
                assert_eq!(logical_lines(&t), want, "{cols} columns");
            }
        }
        assert_eq!(logical_lines(&t), want);
    }
}

/// 改行の無い出力のすぐ右にプロンプトが出ていても、出力は組み直す。プロンプトは行を分けるので、シェルがその行を
/// 消して描き直しても、出力は残る。
#[test]
fn output_without_a_newline_before_the_prompt_is_reflowed() {
    let redraw = "\r\x1b[K\r\x1b]133;A\x07$ \x1b]133;B\x07ls";
    for len in [10, 39, 40, 70, 80] {
        for redraws in [true, false] {
            let output = "x".repeat(len);
            let mut t = term(12, 40);
            w(&mut t, "\x1b]133;A\x07$ cat\r\n\x1b]133;C\x07");
            w(&mut t, &output);
            w(&mut t, "\x1b]133;A\x07$ \x1b]133;B\x07ls");
            for cols in [30, 50, 9, 40] {
                t.resize(12, cols);
                if redraws {
                    w(&mut t, redraw);
                }
                let c = t.screen().cursor();
                assert_eq!((text(&t, c.y).as_str(), c.x), ("$ ls", 4));
                assert_eq!(
                    logical_lines(&t),
                    ["$ cat", &output, "$ ls"],
                    "{len} letters, {cols} columns"
                );
            }
        }
    }
}

/// カーソルより下に残っている出力も組み直す（画面の途中でプロンプトを出したとき）。
#[test]
fn output_below_the_prompt_is_reflowed() {
    let mut t = term(8, 20);
    w(&mut t, "\x1b]133;C\x07\r\n\r\nabcdefghijklmnop\x1b[H");
    w(&mut t, "\x1b]133;A\x07$ \x1b]133;B\x07");
    t.resize(8, 10);
    assert_eq!(logical_lines(&t), ["$", "", "abcdefghijklmnop"]);
    assert_eq!((t.screen().cursor().x, t.screen().cursor().y), (2, 0));
}
