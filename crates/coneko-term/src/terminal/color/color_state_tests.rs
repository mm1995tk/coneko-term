//! 色の状態（`ColorState`）の動き。端末や画面を作らずに確かめる。

use super::color_control::{ColorChanges, ColorState, Colors};
use super::theme::Theme;
use coneko_term_codec::command::colour::Target;

const RED: [u8; 3] = [0xff, 0, 0];

const NONE: ColorChanges = ColorChanges {
    colors: false,
    palette: false,
};
const COLORS: ColorChanges = ColorChanges {
    colors: true,
    palette: false,
};
const PALETTE: ColorChanges = ColorChanges {
    colors: false,
    palette: true,
};
const BOTH: ColorChanges = ColorChanges {
    colors: true,
    palette: true,
};

fn defaults() -> Colors {
    Colors::from_theme(&Theme::default())
}

/// 文字の色を `c` にして確定する。
fn set_foreground(s: &mut ColorState, c: [u8; 3]) {
    let mut e = s.edit();
    e.set(Target::Foreground, Some(c));
    s.commit(e);
}

#[test]
fn default_is_the_default_theme_and_unchanged() {
    let mut s = ColorState::default();
    assert_eq!(s.theme(), &Theme::default());
    assert_eq!(s.colors(), &defaults());
    assert_eq!(s.take_changed(), NONE);
    assert_eq!(s.stack_report(), (0, 0));
}

#[test]
fn commit_reports_a_change_only_when_the_colors_differ() {
    let mut s = ColorState::default();
    set_foreground(&mut s, RED);
    assert_eq!(s.colors().foreground, RED);
    assert_eq!(s.take_changed(), COLORS);
    assert_eq!(s.take_changed(), NONE);
    set_foreground(&mut s, RED);
    assert_eq!(s.take_changed(), NONE);
}

#[test]
fn edit_reads_its_own_changes_and_does_not_touch_the_state_before_commit() {
    let mut s = ColorState::default();
    let mut e = s.edit();
    e.set(Target::Foreground, Some(RED));
    assert_eq!(e.get(Target::Foreground), Some(RED));
    assert_eq!(s.colors(), &defaults());
    // 確定しなければ変わらない
    drop(e);
    assert_eq!(s.take_changed(), NONE);
}

#[test]
fn edit_resets_to_the_theme_and_to_dynamic() {
    let theme = Theme {
        foreground: [1, 2, 3],
        ..Theme::default()
    };
    let mut s = ColorState::default();
    s.set_theme(theme);
    s.take_changed();
    let mut e = s.edit();
    e.set(Target::Foreground, Some(RED));
    e.set(Target::Palette(7), Some(RED));
    e.set(Target::SelectionBackground, Some(RED));
    e.reset(Target::Foreground);
    e.reset(Target::SelectionBackground);
    assert_eq!(e.get(Target::Foreground), Some([1, 2, 3]));
    assert_eq!(e.get(Target::SelectionBackground), None);
    assert_eq!(e.get(Target::Palette(7)), Some(RED));
    e.reset_palette();
    assert_eq!(e.get(Target::Palette(7)), Some(Theme::default().ansi[7]));
    s.commit(e);
    // 全部が元に戻ったので、変更の印は立たない
    assert_eq!(s.take_changed(), NONE);
}

#[test]
fn edit_ignores_dynamic_for_colors_that_cannot_be_dynamic() {
    let s = ColorState::default();
    let mut e = s.edit();
    e.set(Target::Background, None);
    assert_eq!(e.get(Target::Background), Some(Theme::default().background));
}

#[test]
fn push_and_pop() {
    let mut s = ColorState::default();
    set_foreground(&mut s, RED);
    s.push(0);
    assert_eq!(s.stack_report(), (1, 1));
    set_foreground(&mut s, [1, 1, 1]);
    s.take_changed();
    s.pop(0);
    assert_eq!(s.colors().foreground, RED);
    assert_eq!(s.take_changed(), COLORS);
    assert_eq!(s.stack_report(), (0, 0));
    // 空の積み重ねからは何もしない
    s.pop(0);
    assert_eq!(s.take_changed(), NONE);
}

#[test]
fn pop_of_the_same_colors_does_not_report_a_change() {
    let mut s = ColorState::default();
    s.push(0);
    s.pop(0);
    assert_eq!(s.take_changed(), NONE);
}

#[test]
fn numbered_slot_is_kept_after_pop() {
    let mut s = ColorState::default();
    set_foreground(&mut s, RED);
    s.push(3);
    set_foreground(&mut s, [1, 1, 1]);
    s.pop(3);
    assert_eq!(s.colors().foreground, RED);
    set_foreground(&mut s, [1, 1, 1]);
    s.pop(3);
    assert_eq!(s.colors().foreground, RED);
    assert_eq!(s.stack_report(), (0, 1));
}

#[test]
fn reset_restores_the_theme_and_clears_the_stack() {
    let mut s = ColorState::default();
    set_foreground(&mut s, RED);
    s.push(0);
    s.take_changed();
    s.reset();
    assert_eq!(s.colors(), &defaults());
    assert_eq!(s.take_changed(), COLORS);
    assert_eq!(s.stack_report(), (0, 0));
    // テーマの色のままならリセットしても印は立たない
    s.reset();
    assert_eq!(s.take_changed(), NONE);
}

#[test]
fn reset_uses_the_current_theme() {
    let theme = Theme {
        background: [9, 9, 9],
        ..Theme::default()
    };
    let mut s = ColorState::default();
    s.set_theme(theme.clone());
    set_foreground(&mut s, RED);
    s.reset();
    assert_eq!(s.colors(), &Colors::from_theme(&theme));
}

#[test]
fn set_theme_always_reports_a_change_and_keeps_the_stack() {
    let mut s = ColorState::default();
    s.set_theme(Theme::default());
    assert_eq!(s.take_changed(), BOTH);
    set_foreground(&mut s, RED);
    s.push(0);
    s.set_theme(Theme {
        foreground: [1, 2, 3],
        ..Theme::default()
    });
    assert_eq!(s.colors().foreground, [1, 2, 3]);
    assert_eq!(s.stack_report(), (1, 1));
    s.take_changed();
    s.pop(0);
    assert_eq!(s.colors().foreground, RED);
}

/// 256 色の表の 1 つを `c` にして確定する。
fn set_palette(s: &mut ColorState, i: u8, c: [u8; 3]) {
    let mut e = s.edit();
    e.set(Target::Palette(i), Some(c));
    s.commit(e);
}

#[test]
fn changes_are_split_into_the_palette_and_the_other_colors() {
    let mut s = ColorState::default();
    // 256 色の表だけ
    set_palette(&mut s, 200, RED);
    assert_eq!(s.take_changed(), PALETTE);
    set_palette(&mut s, 200, RED);
    assert_eq!(s.take_changed(), NONE);
    // 256 色の表のほかの色だけ（動的にできる色も）
    let mut e = s.edit();
    e.set(Target::SelectionBackground, Some(RED));
    s.commit(e);
    assert_eq!(s.take_changed(), COLORS);
    // 両方を 1 つの OSC で
    let mut e = s.edit();
    e.set(Target::Background, Some(RED));
    e.set(Target::Palette(3), Some(RED));
    s.commit(e);
    assert_eq!(s.take_changed(), BOTH);
}

#[test]
fn changes_accumulate_until_they_are_taken() {
    let mut s = ColorState::default();
    set_palette(&mut s, 1, RED);
    set_foreground(&mut s, RED);
    assert_eq!(s.take_changed(), BOTH);
    assert_eq!(s.take_changed(), NONE);
}

#[test]
fn reset_palette_and_pop_report_only_the_palette() {
    let mut s = ColorState::default();
    s.push(0);
    set_palette(&mut s, 255, RED);
    s.take_changed();
    // 積み重ねから戻す
    s.pop(0);
    assert_eq!(s.colors(), &defaults());
    assert_eq!(s.take_changed(), PALETTE);
    // 256 色の表を全部既定に戻す（OSC 104）
    set_palette(&mut s, 16, RED);
    s.take_changed();
    let mut e = s.edit();
    e.reset_palette();
    s.commit(e);
    assert_eq!(s.colors(), &defaults());
    assert_eq!(s.take_changed(), PALETTE);
    // RIS
    set_palette(&mut s, 231, RED);
    s.take_changed();
    s.reset();
    assert_eq!(s.take_changed(), PALETTE);
}
