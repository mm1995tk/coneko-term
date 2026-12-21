//! 端末全体の状態の検査。入力の分割、更新した行、RIS と `reset`（REP の直前の字を忘れることを含む）、キーパッドのモードを見る。

use super::*;
use coneko_term::screen::cell::Color;
use coneko_term::screen::CursorShape;

/// シーケンスの途中で分けて書いても、続けて書いたのと同じに読む。
#[test]
fn split_writes_continue() {
    let mut t = term(2, 10);
    w(&mut t, "a\x1b[3");
    w(&mut t, "1mb");
    assert_eq!(text(&t, 0), "ab");
    assert_eq!(pen(&t).fg, Color::Palette(1));
}

/// 書いた行だけが、更新した行として返る。
#[test]
fn dirty_rows_after_write() {
    let mut t = term(3, 5);
    t.screen_mut().take_dirty_rows();
    w(&mut t, "\x1b[2;1Hx");
    assert_eq!(t.screen_mut().take_dirty_rows(), vec![1]);
}

/// RIS（`ESC c`）は、画面・カーソル・ペン・スクロール範囲・文字集合・代替画面・カーソルの形・タブストップを初期に戻す。
#[test]
fn ris_resets_everything() {
    let mut t = term(3, 10);
    w(
        &mut t,
        "hello\x1b[1;31m\x1b[2;3r\x1b(0\x1b[?1049h\x1b[3 q\x1bc",
    );
    assert_eq!(lines(&t), vec!["", "", ""]);
    assert_eq!(pos(&t), (0, 0));
    assert_eq!(pen(&t), Attrs::default());
    assert_eq!(t.screen().scroll_region(), (0, 2));
    assert_eq!(t.screen().cursor().shape, CursorShape::Block);
    w(&mut t, "q");
    assert_eq!(text(&t, 0), "q");
    assert_eq!(t.screen().tab_stops(), vec![8]);
}

/// [`Terminal::reset`] は、モードと画面とカーソルを初期に戻す。
#[test]
fn reset_restores_initial_state() {
    let mut t = Terminal::new(3, 10);
    t.write(b"abc\x1b[?2004h\x1b[2;2H");
    t.reset();
    assert!(!t.modes().bracketed_paste);
    assert_eq!(t.screen().row(0).cells()[0].text(), "");
    assert_eq!(t.screen().cursor().x, 0);
}

/// DECKPAM（`ESC =`）と DECKPNM（`ESC >`）で、アプリケーションキーパッドを切り替える。
#[test]
fn keypad_mode() {
    let mut t = term(2, 5);
    w(&mut t, "\x1b=");
    assert!(t.modes().application_keypad);
    w(&mut t, "\x1b>");
    assert!(!t.modes().application_keypad);
}

fn ris(t: &mut Terminal) {
    w(t, "\x1bc");
}

/// RIS と [`Terminal::reset`] は、REP が繰り返す直前の字も忘れる。
#[test]
fn reset_forgets_the_char_to_repeat() {
    for reset in [ris, Terminal::reset] {
        let mut t = term(2, 10);
        w(&mut t, "a");
        reset(&mut t);
        w(&mut t, "\x1b[3b");
        assert_eq!(text(&t, 0), "");
    }
}
