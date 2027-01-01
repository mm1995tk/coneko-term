//! 字の書き込み。カーソルの進み、ペンの属性、全角の字、結合文字と絵文字のつなげ方を見る。

use super::*;

#[test]
fn writes_chars_and_advances_cursor() {
    let mut s = Screen::new(3, 10);
    s.print_str("abc");
    assert_eq!(row_text(&s, 0), "abc");
    let c = s.cursor();
    assert_eq!((c.x, c.y, c.pending_wrap), (3, 0, false));
}

#[test]
fn written_cells_carry_pen_attrs() {
    let mut s = Screen::new(3, 10);
    s.pen.fg = Color::Rgb(1, 2, 3);
    s.pen.flags.insert(AttrFlags::BOLD);
    s.pen.underline = Underline {
        style: UnderlineStyle::Curly,
        color: Color::Palette(9),
    };
    s.print('x');
    let cell = &s.row(0).cells()[0];
    assert_eq!(cell.attrs, s.pen);
    assert!(cell.attrs.flags.contains(AttrFlags::BOLD));
}

#[test]
fn wide_char_uses_two_cells() {
    let mut s = Screen::new(3, 10);
    s.print('あ');
    s.print('b');
    let cells = s.row(0).cells();
    assert_eq!(cells[0].width, 2);
    assert_eq!(cells[0].text(), "あ");
    assert!(cells[1].is_wide_tail());
    assert_eq!(cells[2].text(), "b");
    assert_eq!(s.cursor().x, 3);
}

#[test]
fn overwriting_half_of_wide_char_clears_the_other_half() {
    let mut s = Screen::new(3, 10);
    s.print('あ');
    s.set_cursor(1, 0);
    s.print('x');
    let cells = s.row(0).cells();
    assert!(cells[0].is_empty());
    assert_eq!(cells[1].text(), "x");

    let mut s = Screen::new(3, 10);
    s.print('あ');
    s.set_cursor(0, 0);
    s.print('x');
    let cells = s.row(0).cells();
    assert_eq!(cells[0].text(), "x");
    assert!(cells[1].is_empty());
}

#[test]
fn combining_char_attaches_to_previous_cell() {
    let mut s = Screen::new(3, 10);
    s.print_str("e\u{0301}x");
    let cells = s.row(0).cells();
    assert_eq!(cells[0].text(), "e\u{0301}");
    assert_eq!(cells[0].width, 1);
    assert_eq!(cells[1].text(), "x");
    assert_eq!(s.cursor().x, 2);
}

#[test]
fn combining_char_after_wide_char_and_at_line_end() {
    let mut s = Screen::new(3, 4);
    s.print_str("あ\u{3099}");
    assert_eq!(s.row(0).cells()[0].text(), "あ\u{3099}");
    assert_eq!(s.cursor().x, 2);

    let mut s = Screen::new(3, 3);
    s.print_str("abc\u{0301}");
    assert_eq!(s.row(0).cells()[2].text(), "c\u{0301}");
    assert!(s.cursor().pending_wrap);
}

#[test]
fn emoji_variation_selector_and_zwj_widen_cell() {
    let mut s = Screen::new(3, 10);
    s.print_str("\u{2764}\u{FE0F}x");
    let cells = s.row(0).cells();
    assert_eq!(cells[0].width, 2);
    assert!(cells[1].is_wide_tail());
    assert_eq!(cells[2].text(), "x");

    let mut s = Screen::new(3, 10);
    s.print_str("\u{1F468}\u{200D}\u{1F469}x");
    let cells = s.row(0).cells();
    assert_eq!(cells[0].text(), "\u{1F468}\u{200D}\u{1F469}");
    assert_eq!(cells[2].text(), "x");
}

/// 肌の色（U+1F3FB〜U+1F3FF）は、肌の色を変えられる絵文字とつながって 1 つの字になる。
#[test]
fn skin_tone_joins_the_emoji_before_it() {
    for emoji in [
        "\u{1F44D}\u{1F3FD}",
        "\u{1F44B}\u{1F3FF}",
        // 1 セルの字は 2 セルに広がる
        "\u{261D}\u{1F3FB}",
        // ZWJ でつなぐ絵文字の途中と末尾
        "\u{1F469}\u{1F3FD}\u{200D}\u{1F4BB}",
        "\u{1F469}\u{1F3FD}\u{200D}\u{1F91D}\u{200D}\u{1F468}\u{1F3FB}",
    ] {
        let mut s = Screen::new(3, 10);
        s.print_str(&format!("{emoji}x"));
        let cells = s.row(0).cells();
        assert_eq!((cells[0].text().as_str(), cells[0].width), (emoji, 2));
        assert!(cells[1].is_wide_tail());
        assert_eq!(cells[2].text(), "x");
        assert_eq!(s.cursor().x, 3);
    }
}

/// 肌の色を変えられない字のあとと、行の頭の肌の色は、つながらずに 1 つの四角の絵文字になる。
#[test]
fn skin_tone_stands_alone_after_other_characters() {
    for before in [
        "",
        "a",
        "あ",
        " ",
        "e\u{301}",
        "\u{1F44D}\u{1F3FD}",
        "\u{1F697}",
    ] {
        let mut s = Screen::new(3, 10);
        s.print_str(before);
        let x = s.cursor().x;
        s.print('\u{1F3FF}');
        let cell = &s.row(0).cells()[x];
        assert_eq!(
            (cell.text().as_str(), cell.width),
            ("\u{1F3FF}", 2),
            "{before:?}"
        );
        assert_eq!(s.cursor().x, x + 2, "{before:?}");
    }
}

/// 国旗は地域の字 2 つずつで 1 つの字になり、余った 1 つはそのまま残る。
#[test]
fn regional_indicators_pair_up_into_flags() {
    let mut s = Screen::new(3, 10);
    s.print_str("\u{1F1EF}\u{1F1F5}\u{1F1FA}\u{1F1F8}\u{1F1EB}x");
    let cells = s.row(0).cells();
    assert_eq!(
        (cells[0].text().as_str(), cells[0].width),
        ("\u{1F1EF}\u{1F1F5}", 2)
    );
    assert_eq!(
        (cells[2].text().as_str(), cells[2].width),
        ("\u{1F1FA}\u{1F1F8}", 2)
    );
    assert_eq!((cells[4].text().as_str(), cells[4].width), ("\u{1F1EB}", 1));
    assert_eq!(cells[5].text(), "x");

    // 間に別の字があれば、つながらない
    let mut s = Screen::new(3, 10);
    s.print_str("\u{1F1EF} \u{1F1F5}");
    assert_eq!(s.row(0).cells()[0].text(), "\u{1F1EF}");
    assert_eq!(s.row(0).cells()[2].text(), "\u{1F1F5}");
}
