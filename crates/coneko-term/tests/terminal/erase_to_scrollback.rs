//! kitty の `CSI 22 J`（画面の内容をスクロールバックへ移してから消す）の動き。
//! 仕様: <https://sw.kovidgoyal.net/kitty/misc-protocol/>
//!
//! ED の 0・1・2・3 は結合テスト（`tests/terminal/erase.rs`）が確かめる。追加のカーソルを消すことは
//! `tests/terminal/multi_cursor.rs`、画像の配置を一緒に移すことは結合テスト（`tests/cross_feature/scrollback_clear.rs`）
//! が確かめる。

use coneko_term::screen::Content;
use coneko_term::terminal::*;

fn term(rows: usize, cols: usize) -> Terminal {
    Terminal::new(rows, cols)
}

fn w(t: &mut Terminal, s: &str) {
    t.write(s.as_bytes());
}

fn row_text(t: &Terminal, y: usize) -> String {
    let s: String = t
        .screen()
        .row(y)
        .cells()
        .iter()
        .map(|c| match &c.content {
            Content::Char(ch) => *ch,
            _ => ' ',
        })
        .collect();
    s.trim_end().to_string()
}

#[test]
fn csi_22_j_moves_the_screen_into_the_scrollback() {
    let mut t = term(4, 6);
    w(&mut t, "one\r\ntwo\r\nthree");
    assert_eq!(t.screen().scrollback_len(), 0);
    w(&mut t, "\x1b[22J");
    assert_eq!(t.screen().scrollback_len(), 3);
    let sb: Vec<String> = (0..3)
        .map(|i| {
            t.screen()
                .scrollback_row(i)
                .cells()
                .iter()
                .map(|c| c.text())
                .collect::<String>()
                .trim()
                .to_string()
        })
        .collect();
    assert_eq!(sb, ["one", "two", "three"]);
    // 画面は CSI 2 J のあとと同じ空。カーソルは動かない
    for y in 0..4 {
        assert_eq!(row_text(&t, y), "");
    }
    assert_eq!((t.screen().cursor().x, t.screen().cursor().y), (5, 2));
}

#[test]
fn csi_22_j_leaves_the_same_screen_as_csi_2_j() {
    let mut a = term(4, 6);
    let mut b = term(4, 6);
    for t in [&mut a, &mut b] {
        w(t, "\x1b[41mx\r\ny\x1b[2;3H");
    }
    w(&mut a, "\x1b[2J");
    w(&mut b, "\x1b[22J");
    assert_eq!(a.screen().cursor(), b.screen().cursor());
    for y in 0..4 {
        assert_eq!(a.screen().row(y).cells(), b.screen().row(y).cells());
    }
}

#[test]
fn csi_22_j_on_an_empty_screen_adds_nothing() {
    let mut t = term(4, 6);
    w(&mut t, "\x1b[22J");
    assert_eq!(t.screen().scrollback_len(), 0);
}

#[test]
fn csi_22_j_on_the_alt_screen_just_clears() {
    let mut t = term(3, 6);
    w(&mut t, "main\x1b[?1049hhello\x1b[22J");
    assert_eq!(row_text(&t, 0), "");
    assert_eq!(t.screen().scrollback_len(), 0);
    w(&mut t, "\x1b[?1049l");
    assert_eq!(row_text(&t, 0), "main");
    assert_eq!(t.screen().scrollback_len(), 0);
}
