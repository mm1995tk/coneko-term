//! 複数のセルにまたがる字（[`super::sized`]）を `Buffer` の上で確かめる。OSC 66 の命令から通した
//! 検査は `crate::terminal::text` の `text_sizing_tests` にあり、ここではそこで見ていない、
//! 字の一部を壊したときに残りが全部の行から消えること、触った行の dirty の印、全角の字との重なりを見る。

use super::*;
use crate::screen::cell::{Align, SizedBlock};

fn block(text: &str, scale: u8, cols: u8) -> SizedBlock {
    SizedBlock {
        text: text.into(),
        cols,
        scale,
        numerator: 0,
        denominator: 0,
        vertical: Align::default(),
        horizontal: Align::default(),
    }
}

/// どの行にも四角のセルが残っていないか。
fn no_sized_cells(b: &Buffer) -> bool {
    b.lines
        .iter()
        .all(|l| l.cells.iter().all(|c| !c.is_sized()))
}

/// 行 1・2、列 2・3 に、縦 2 行・横 2 列の字を置き、印を消した画面。
fn placed() -> Buffer {
    let pen = Attrs::default();
    let mut b = Buffer::new(4, 6, 0);
    b.cursor.x = 2;
    b.cursor.y = 1;
    b.print_sized(block("A", 2, 2), &pen, true);
    for (y, x) in [(1, 2), (1, 3), (2, 2), (2, 3)] {
        assert!(b.line(y).cells[x].is_sized());
    }
    b.clear_dirty();
    b
}

/// 四角のどのセルを書き換えても（ふつうの字で上書き・一部だけの消去・全角の字が半分重なる）、
/// 四角の残りは両方の行から消え、その 2 行に dirty の印がつき、ほかの行にはつかない。
#[test]
fn breaking_any_cell_clears_the_whole_block_from_every_row() {
    let pen = Attrs::default();
    type Op = fn(&mut Buffer, &Attrs);
    let ops: [(&str, Op); 4] = [
        ("print on the top row", |b, pen| {
            b.cursor.x = 3;
            b.cursor.y = 1;
            b.print('x', 1, pen, true);
        }),
        ("erase one cell of the lower row", |b, pen| {
            b.erase_cells(2, 3, 4, pen)
        }),
        ("wide char over the left edge", |b, pen| {
            b.cursor.x = 1;
            b.cursor.y = 1;
            b.print('あ', 2, pen, true);
        }),
        ("insert cells on the lower row", |b, pen| {
            b.cursor.x = 0;
            b.cursor.y = 2;
            b.insert_cells(1, pen);
        }),
    ];
    for (name, op) in ops {
        let mut b = placed();
        op(&mut b, &pen);
        assert!(no_sized_cells(&b), "{name}");
        let dirty: Vec<bool> = (0..4).map(|y| b.line(y).dirty).collect();
        assert_eq!(dirty, [false, true, true, false], "{name}");
    }
}

/// 四角の上の行だけを範囲の外へ送ると、下の行の欠片も消える。
#[test]
fn scrolling_away_the_top_row_clears_the_rest() {
    let pen = Attrs::default();
    let mut b = placed();
    b.scroll_up(0, 1, 1, &pen);
    assert!(no_sized_cells(&b));
}

/// 列の数を変えると、字は左上のセルにふつうの大きさで残り、四角のセルはどこにも残らない。
/// 行の数だけを変えたときは、四角を切らない限りそのまま残る。
#[test]
fn resizing_degrades_or_keeps_the_block() {
    let mut b = placed();
    b.resize(4, 8);
    assert!(no_sized_cells(&b));
    let found: Vec<String> = b
        .lines
        .iter()
        .flat_map(|l| l.cells.iter())
        .filter(|c| !c.is_empty())
        .map(|c| c.text())
        .collect();
    assert_eq!(found, ["A"]);

    let mut b = placed();
    b.resize(5, 6);
    let sized = b
        .lines
        .iter()
        .map(|l| l.cells.iter().filter(|c| c.is_sized()).count())
        .sum::<usize>();
    assert_eq!(sized, 4);
}
