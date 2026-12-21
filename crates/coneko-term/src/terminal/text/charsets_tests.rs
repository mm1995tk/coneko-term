//! 文字集合の状態（`Charsets`）の動き。端末や画面を作らずに確かめる。

use super::charsets::Charsets;
use coneko_term_codec::command::text::charset::{Command, Designation, GraphicSet, LockingShift};

fn designate(set: GraphicSet, final_byte: u8) -> Command {
    Command::Designate(Designation { set, final_byte })
}

#[test]
fn default_is_ascii() {
    let c = Charsets::default();
    assert_eq!(c.map('#'), '#');
    assert_eq!(c.map('q'), 'q');
}

#[test]
fn uk_maps_only_hash() {
    let mut c = Charsets::default();
    c.apply(designate(GraphicSet::G0, b'A'));
    assert_eq!(c.map('#'), '£');
    assert_eq!(c.map('q'), 'q');
}

#[test]
fn dec_special_graphics() {
    let mut c = Charsets::default();
    c.apply(designate(GraphicSet::G0, b'0'));
    assert_eq!(c.map('q'), '─');
    assert_eq!(c.map('x'), '│');
    assert_eq!(c.map('A'), 'A');
}

#[test]
fn unknown_final_byte_is_ascii() {
    let mut c = Charsets::default();
    c.apply(designate(GraphicSet::G0, b'A'));
    c.apply(designate(GraphicSet::G0, b'C'));
    assert_eq!(c.map('#'), '#');
}

#[test]
fn select_g1_to_g3() {
    let mut c = Charsets::default();
    c.apply(designate(GraphicSet::G1, b'A'));
    c.apply(designate(GraphicSet::G2, b'0'));
    c.apply(designate(GraphicSet::G3, b'A'));
    // 指定しただけでは GL（G0）は変わらない
    assert_eq!(c.map('#'), '#');
    c.apply(Command::Select(LockingShift::Ls1));
    assert_eq!(c.map('#'), '£');
    c.apply(Command::Select(LockingShift::Ls2));
    assert_eq!(c.map('q'), '─');
    c.apply(Command::Select(LockingShift::Ls3));
    assert_eq!(c.map('#'), '£');
    c.apply(Command::Select(LockingShift::Ls0));
    assert_eq!(c.map('#'), '#');
}

#[test]
fn non_ascii_is_not_mapped() {
    let mut c = Charsets::default();
    c.apply(designate(GraphicSet::G0, b'0'));
    assert_eq!(c.map('あ'), 'あ');
    assert_eq!(c.map('£'), '£');
}

#[test]
fn save_and_restore() {
    let mut c = Charsets::default();
    c.apply(designate(GraphicSet::G1, b'0'));
    c.apply(Command::Select(LockingShift::Ls1));
    c.save();
    c.apply(designate(GraphicSet::G1, b'B'));
    c.apply(Command::Select(LockingShift::Ls0));
    assert_eq!(c.map('q'), 'q');
    c.restore();
    assert_eq!(c.map('q'), '─');
    // 保存は復元しても残る
    c.apply(Command::Select(LockingShift::Ls0));
    c.restore();
    assert_eq!(c.map('q'), '─');
}

#[test]
fn restore_without_save_is_default() {
    let mut c = Charsets::default();
    c.apply(designate(GraphicSet::G0, b'0'));
    c.apply(designate(GraphicSet::G1, b'A'));
    c.apply(Command::Select(LockingShift::Ls1));
    c.restore();
    assert_eq!(c, Charsets::default());
}

#[test]
fn reset_clears_saved() {
    let mut c = Charsets::default();
    c.apply(designate(GraphicSet::G0, b'0'));
    c.save();
    c.reset();
    assert_eq!(c, Charsets::default());
    // 保存も消えているので、復元しても既定値のまま
    c.restore();
    assert_eq!(c.map('q'), 'q');
}
