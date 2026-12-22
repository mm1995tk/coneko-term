//! 256 色の既定の色（[`Theme::palette`]）。xterm の `256colres.pl` の式から、本体とは別に書いた期待値と比べる。

use coneko_term::terminal::{Rgb, Theme};

/// xterm の式で計算した `index` 番の色。16〜231 は 6x6x6 の立方体（段は 0 なら 0、それ以外は
/// 55 + 40 × 段）、232〜255 は 24 段階の灰色（8 + 10 × 段）。
fn xterm_color(ansi: &[Rgb; 16], index: usize) -> Rgb {
    if index < 16 {
        return ansi[index];
    }
    if index >= 232 {
        let v = (8 + 10 * (index - 232)) as u8;
        return [v, v, v];
    }
    let n = index - 16;
    let level = |step: usize| if step == 0 { 0 } else { (55 + 40 * step) as u8 };
    [level(n / 36), level(n / 6 % 6), level(n % 6)]
}

#[test]
fn all_256_defaults_follow_the_xterm_formula() {
    let theme = Theme::default();
    let table = theme.palette_table();
    for (i, c) in table.iter().enumerate() {
        assert_eq!(*c, xterm_color(&theme.ansi, i), "{i} 番");
        assert_eq!(*c, theme.palette(i as u8), "{i} 番");
    }
}

#[test]
fn boundaries_of_the_cube_and_the_grays() {
    let theme = Theme::default();
    let t = theme.palette_table();
    assert_eq!(t[15], [0xee, 0xee, 0xec]);
    assert_eq!(t[16], [0, 0, 0]);
    assert_eq!(t[17], [0, 0, 95]);
    assert_eq!(t[196], [255, 0, 0]);
    assert_eq!(t[231], [255, 255, 255]);
    assert_eq!(t[232], [8, 8, 8]);
    assert_eq!(t[255], [238, 238, 238]);
}

#[test]
fn the_theme_overrides_only_the_first_16() {
    let mut ansi = [[0; 3]; 16];
    for (i, c) in ansi.iter_mut().enumerate() {
        *c = [i as u8, 0x80, 0xff - i as u8];
    }
    let theme = Theme {
        ansi,
        ..Theme::default()
    };
    let table = theme.palette_table();
    assert_eq!(table[..16], ansi);
    assert_eq!(table[16..], Theme::default().palette_table()[16..]);
}
