//! 字を 1 つ書く処理（[`super::print`]）を `Buffer` の上で確かめる。端末の命令から通した検査は
//! `crate::screen` と `crate::terminal::text` の検査にあり、ここではそこで見ていない、触った行の印
//! （dirty）・仕事量・右端で広がる字・大きさの変更の後のセルとカーソルを見る。

use super::*;
use unicode_width::UnicodeWidthChar;

/// `s` を 1 字ずつ、字の幅を付けて書く（`Screen::print` と同じ幅の決め方）。
fn print_str(b: &mut Buffer, s: &str, wraparound: bool) {
    let pen = Attrs::default();
    for c in s.chars() {
        let width = c.width().unwrap_or(0);
        b.print(c, width, &pen, wraparound);
    }
}

fn row_text(b: &Buffer, y: usize) -> String {
    b.line(y)
        .cells
        .iter()
        .map(|c| {
            if c.is_empty() {
                " ".to_string()
            } else {
                c.text()
            }
        })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// 相方のいない全角の字の半分が無いか。
fn assert_no_orphan_halves(b: &Buffer) {
    for (i, line) in b.lines.iter().enumerate() {
        let n = line.cells.len();
        for x in 0..n {
            let c = &line.cells[x];
            if c.is_wide() {
                assert!(
                    x + 1 < n && line.cells[x + 1].is_wide_tail(),
                    "line {i} col {x}"
                );
            }
            if c.is_wide_tail() {
                assert!(x > 0 && line.cells[x - 1].is_wide(), "line {i} col {x}");
            }
        }
    }
}

/// ふつうの字・全角の字・結合文字・ZWJ でつなぐ字は、どれも 1 字につき仕事量 1 で、
/// 書いた行だけに dirty の印をつける。
#[test]
fn printing_charges_one_per_char_and_marks_only_the_written_row() {
    for s in [
        "a",
        "あ",
        "e\u{301}",
        "\u{1F468}\u{200D}\u{1F469}",
        "\u{2764}\u{FE0F}",
    ] {
        let mut b = Buffer::new(3, 10, 0);
        b.cursor.y = 1;
        b.clear_dirty();
        b.work = 0;
        print_str(&mut b, s, true);
        assert_eq!(b.work, s.chars().count() as u64, "{s:?}");
        let dirty: Vec<bool> = (0..3).map(|y| b.line(y).dirty).collect();
        assert_eq!(dirty, [false, true, false], "{s:?}");
    }
}

/// 異体字選択子で 2 セルぶんになった字は右へ広げ、行末に届いたら折り返し待ちにする。
/// 右端の列にある字は広げられないので 1 セルのまま。
#[test]
fn a_char_widened_at_the_right_edge() {
    let mut b = Buffer::new(2, 4, 0);
    print_str(&mut b, "ab\u{2764}\u{FE0F}", true);
    let cells = &b.line(0).cells;
    assert_eq!(cells[2].width, 2);
    assert!(cells[3].is_wide_tail());
    assert_eq!((b.cursor.x, b.cursor.pending_wrap), (3, true));
    print_str(&mut b, "c", true);
    assert!(b.line(0).wrapped);
    assert_eq!(row_text(&b, 1), "c");

    let mut b = Buffer::new(2, 4, 0);
    print_str(&mut b, "abc\u{2764}\u{FE0F}", true);
    let cells = &b.line(0).cells;
    assert_eq!(cells[3].text(), "\u{2764}\u{FE0F}");
    assert_eq!(cells[3].width, 1);
    assert_eq!((b.cursor.x, b.cursor.pending_wrap), (3, true));
}

/// 全角の字の右半分に結合文字の付いた字を上書きすると、左半分も消える。結合文字は、上書きした字に付く。
#[test]
fn overwriting_a_wide_char_with_a_combining_mark() {
    let mut b = Buffer::new(2, 6, 0);
    print_str(&mut b, "あ\u{3099}い", true);
    b.cursor.x = 1;
    print_str(&mut b, "e\u{301}", true);
    let cells = &b.line(0).cells;
    assert!(cells[0].is_empty());
    assert_eq!(cells[1].text(), "e\u{301}");
    assert_eq!(cells[2].text(), "い");
    assert_eq!(b.cursor.x, 2);
    assert_no_orphan_halves(&b);
}

/// 列の数を変えた後も、全角の字・結合文字の付いた字は 1 つのセル（と相方）にまとまったままで、
/// カーソルは最後に書いた字の右にある。
#[test]
fn wide_and_combined_chars_survive_a_column_change() {
    for alt in [false, true] {
        for cols in [3, 5, 8] {
            let mut b = if alt {
                Buffer::new_alt(3, 6)
            } else {
                Buffer::new(3, 6, 10)
            };
            print_str(&mut b, "aあ\u{3099}e\u{301}", true);
            b.resize(3, cols);
            assert_no_orphan_halves(&b);
            let text: String = (0..3).map(|y| row_text(&b, y)).collect();
            if alt {
                // 代替画面は組み直さず、はみ出した列を切り詰める
                let expected = ["aあ\u{3099}", "aあ\u{3099}e\u{301}", "aあ\u{3099}e\u{301}"];
                assert_eq!(
                    text,
                    expected[[3, 5, 8].iter().position(|&c| c == cols).unwrap()]
                );
                assert_eq!(b.cursor.x, 4.min(cols - 1), "cols {cols}");
            } else {
                assert_eq!(text, "aあ\u{3099}e\u{301}", "cols {cols}");
                let y = b.cursor.y;
                let line = b.line(y);
                let last = line.cells[..b.cursor.x.min(cols)]
                    .iter()
                    .rposition(|c| !c.is_empty() && !c.is_wide_tail());
                assert_eq!(line.cells[last.unwrap()].text(), "e\u{301}", "cols {cols}");
            }
        }
    }
}
