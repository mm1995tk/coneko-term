//! 消去。ペンの背景色で消すこと、全角の字の片方を消したときにもう片方も消すことを見る。

use super::*;

#[test]
fn erase_uses_pen_background_and_fixes_wide_halves() {
    let mut s = Screen::new(2, 6);
    s.print_str("aあb");
    s.pen.bg = Color::Palette(4);
    s.erase_cells(0, 2, 6);
    let cells = s.row(0).cells();
    assert_eq!(cells[0].text(), "a");
    assert!(cells[1].is_empty());
    assert!(cells[2].is_empty());
    assert_eq!(cells[2].attrs.bg, Color::Palette(4));
    assert_eq!(cells[5].attrs.bg, Color::Palette(4));
    assert_eq!(cells[1].attrs.bg, Color::Default);
}
