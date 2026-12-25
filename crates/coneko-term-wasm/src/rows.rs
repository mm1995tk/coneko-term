//! 画面の行を、TypeScript が `memory.buffer` から直接読むセルのバッファーに書き出す。

use coneko_term::screen::Line;
use coneko_term::screen::{Cell, Color, Content, UnderlineStyle};
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

/// セル 1 つが使う `u32` の数。1 つのセルは次の並び:
///
/// 0. 字。`0` は空、`CLUSTER_FLAG` つきは `cluster(番号)`、それ以外は Unicode のコードポイント。
/// 1. 字が使うセルの数（全角の右半分は 0）。
/// 2. 前景色。3. 背景色。色は上位 8 ビットが種類（[`WasmColorKind`]）、下位 24 ビットが値。
/// 4. ビット 0 から 6 が属性（太字、薄字、斜体、点滅、反転、不可視、取り消し線）、
///    ビット 8 から 10 が下線の形（0 なし、1 1 本、2 2 本、3 波、4 点、5 破）。
/// 5. 下線の色。
/// 6. 複数のセルにまたがる字（OSC 66）の一部なら、下位 16 ビットが `sized_info`・`sized_text` の番号 + 1、
///    ビット 16 から 23 が四角の左上から右へ何セル目か、ビット 24 から 31 が下へ何セル目か。それ以外は 0。
///    この字のセルは、字（0）を空にし、幅を 1 にして書き出す（四角は `sized_info` が持つ）。
pub const CELL_STRIDE: usize = 7;

/// クラスター（結合文字を含む書記素）のセルの字に立てるビット。残りのビットが `cluster(番号)` の番号。
pub const CLUSTER_FLAG: u32 = 0x8000_0000;

/// 色の語の種類（上位 8 ビット）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmColorKind {
    /// セルなら既定の色、追加のカーソルなら主のカーソルと同じ色。値は 0。
    Default = 0,
    /// パレット。値はパレットの番号。
    Palette = 1,
    /// RGB。値は `0xRRGGBB`。
    Rgb = 2,
    /// 反転（追加のカーソルだけ）。値は 0。
    Special = 3,
}

/// 色の語（セルの前景色・背景色・下線の色と、追加のカーソルの色）。上位 8 ビットが種類
/// （[`WasmColorKind`]）、下位 24 ビットが値。
#[derive(Clone, Copy)]
pub(crate) enum ColorWord {
    Default,
    Palette(u8),
    Rgb(u8, u8, u8),
    Special,
}

impl ColorWord {
    pub(crate) fn encode(self) -> u32 {
        let (kind, value) = match self {
            ColorWord::Default => (WasmColorKind::Default, 0),
            ColorWord::Palette(i) => (WasmColorKind::Palette, u32::from(i)),
            ColorWord::Rgb(r, g, b) => (
                WasmColorKind::Rgb,
                u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b),
            ),
            ColorWord::Special => (WasmColorKind::Special, 0),
        };
        (kind as u32) << 24 | value
    }
}

/// 複数のセルにまたがる字の寄せ方（`sized_info` の縦・横の寄せ方の値）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmAlign {
    /// 上か左。
    Start = 0,
    /// 下か右。
    End = 1,
    /// 中央。
    Center = 2,
}

/// 行を読んだあとに TypeScript へ返す値（`cluster`・`sized_text` の字など）のために空けておく大きさ（バイト）。
/// どちらの字も 4 KiB ほどまで。
const ROOM: usize = 64 * 1024;

/// ヒープに [`ROOM`] 以上の続いた空きがある状態にする。WASM のメモリが広がると、TypeScript が持つ
/// セルのバッファーの見え方が切り離される。広がるなら、行を渡す前のここで広がるようにして、行を読んでいる間に
/// 小さな値を受け取っても、見え方が使えるままにする。
fn keep_room() {
    drop(std::hint::black_box(Vec::<u8>::with_capacity(ROOM)));
}

fn color_word(c: Color) -> u32 {
    match c {
        Color::Palette(i) => ColorWord::Palette(i),
        Color::Rgb(r, g, b) => ColorWord::Rgb(r, g, b),
        _ => ColorWord::Default,
    }
    .encode()
}

fn underline_code(s: UnderlineStyle) -> u32 {
    match s {
        UnderlineStyle::None => 0,
        UnderlineStyle::Single => 1,
        UnderlineStyle::Double => 2,
        UnderlineStyle::Curly => 3,
        UnderlineStyle::Dotted => 4,
        UnderlineStyle::Dashed => 5,
        _ => 1,
    }
}

#[wasm_bindgen]
impl WasmTerminal {
    /// 変わった行（見えている画面の行番号）を返し、「変わった」の印を消す。
    pub fn take_dirty_rows(&mut self) -> Vec<u32> {
        self.term
            .screen_mut()
            .take_dirty_rows()
            .into_iter()
            .map(|y| y as u32)
            .collect()
    }

    /// 見えている画面の `y` 行目を、セルのバッファーに書き出す。セルの数を返す。
    pub fn read_row(&mut self, y: usize) -> usize {
        if y >= self.term.screen().rows() {
            return self.fill(None);
        }
        let line = self.term.screen().row(y).clone();
        self.fill(Some(&line))
    }

    /// スクロールバックの `i` 行目（0 が一番古い）を、セルのバッファーに書き出す。
    pub fn read_scrollback_row(&mut self, i: usize) -> usize {
        if i >= self.term.screen().scrollback_len() {
            return self.fill(None);
        }
        let line = self.term.screen().scrollback_row(i).clone();
        self.fill(Some(&line))
    }

    /// 直前の `read_*` で書き出した行が、次の行へ折り返されているか。
    pub fn row_wrapped(&self) -> bool {
        self.last_wrapped
    }

    /// 直前の `read_*` で書き出した行が、シェルが入力を受けている行（プロンプトと打っている途中のコマンド）か。
    pub fn row_input(&self) -> bool {
        self.last_input
    }

    /// セルのバッファーの位置（WASM のメモリの中の byte offset）。
    pub fn cells_ptr(&self) -> *const u32 {
        self.cells.as_ptr()
    }

    /// クラスター（結合文字を含む書記素）の字。番号は、直前の `read_*` で書き出したセルのもの。
    pub fn cluster(&self, index: usize) -> String {
        self.clusters.get(index).cloned().unwrap_or_default()
    }
    /// 複数のセルにまたがる字（OSC 66）の字。番号は、セルの並びの 6 番目の下位 16 ビットから 1 を引いたもの。
    pub fn sized_text(&self, index: usize) -> String {
        self.sized
            .get(index)
            .map(|b| b.text.to_string())
            .unwrap_or_default()
    }

    /// 複数のセルにまたがる字の四角。幅（セル）・高さ（セル、大きさ `s`）・分数の分子・分母・縦の寄せ方・
    /// 横の寄せ方（[`WasmAlign`] の値）の 6 つ。
    pub fn sized_info(&self, index: usize) -> Vec<u32> {
        use coneko_term::screen::Align;
        let code = |a: Align| match a {
            Align::End => WasmAlign::End,
            Align::Center => WasmAlign::Center,
            _ => WasmAlign::Start,
        } as u32;
        self.sized.get(index).map_or_else(Vec::new, |b| {
            vec![
                u32::from(b.cols),
                u32::from(b.scale),
                u32::from(b.numerator),
                u32::from(b.denominator),
                code(b.vertical),
                code(b.horizontal),
            ]
        })
    }
}

impl WasmTerminal {
    fn fill(&mut self, line: Option<&Line>) -> usize {
        self.cells.clear();
        self.clusters.clear();
        self.sized.clear();
        self.last_wrapped = line.is_some_and(|l| l.is_wrapped());
        self.last_input = line.is_some_and(|l| l.is_input());
        let Some(line) = line else { return 0 };
        for cell in line.cells() {
            self.push_cell(cell);
        }
        keep_room();
        line.cells().len()
    }

    fn push_cell(&mut self, cell: &Cell) {
        let cp = match &cell.content {
            Content::Empty | Content::WideTail => 0,
            Content::Char(c) => *c as u32,
            Content::Sized { .. } => 0,
            Content::Cluster(s) => {
                self.clusters.push(s.to_string());
                CLUSTER_FLAG | (self.clusters.len() as u32 - 1)
            }
            _ => 0,
        };
        let (width, sized) = match &cell.content {
            Content::Sized { block, dx, dy } => {
                if !self
                    .sized
                    .last()
                    .is_some_and(|b| std::sync::Arc::ptr_eq(b, block))
                {
                    self.sized.push(block.clone());
                }
                let n = (self.sized.len() as u32) & 0xFFFF;
                (1, n | (u32::from(*dx) << 16) | (u32::from(*dy) << 24))
            }
            _ => (cell.width as u32, 0),
        };
        let f = cell.attrs.flags;
        use coneko_term::screen::AttrFlags as F;
        let bits = [
            F::BOLD,
            F::DIM,
            F::ITALIC,
            F::BLINK,
            F::INVERSE,
            F::INVISIBLE,
            F::STRIKETHROUGH,
        ]
        .iter()
        .enumerate()
        .fold(0u32, |acc, (i, b)| acc | ((f.contains(*b) as u32) << i));
        self.cells.extend_from_slice(&[
            cp,
            width,
            color_word(cell.attrs.fg),
            color_word(cell.attrs.bg),
            bits | (underline_code(cell.attrs.underline.style) << 8),
            color_word(cell.attrs.underline.color),
            sized,
        ]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_exported_to_buffer() {
        let mut t = WasmTerminal::new(2, 4, 10);
        t.write("a\u{1b}[1;31mあ".as_bytes());
        assert_eq!(t.take_dirty_rows(), vec![0, 1]);
        assert_eq!(t.read_row(0), 4);
        assert_eq!(t.cells[0], 'a' as u32);
        assert_eq!(t.cells[CELL_STRIDE], 'あ' as u32);
        assert_eq!(t.cells[CELL_STRIDE + 1], 2);
        assert_eq!(t.cells[CELL_STRIDE + 2], (1 << 24) | 1);
        assert_eq!(t.cells[CELL_STRIDE + 4] & 1, 1);
        assert_eq!(t.cells[2 * CELL_STRIDE + 1], 0);
        assert!(t.take_dirty_rows().is_empty());
    }

    #[test]
    fn sized_cells_are_exported() {
        let mut t = WasmTerminal::new(3, 6, 10);
        t.write(b"\x1b]66;s=2;Hi\x07");
        assert_eq!(t.read_row(1), 6);
        // 2 行目の 2 文字目の左から 2 番目（dx = 1, dy = 1）
        let o = 3 * CELL_STRIDE;
        assert_eq!(t.cells[o], 0);
        assert_eq!(t.cells[o + 1], 1);
        assert_eq!(t.cells[o + 6], 2 | (1 << 16) | (1 << 24));
        assert_eq!(t.sized_text(1), "i");
        assert_eq!(t.sized_info(1), vec![2, 2, 0, 0, 0, 0]);
        assert_eq!(t.cells[4 * CELL_STRIDE + 6], 0);
        assert!(t.sized_info(5).is_empty());
    }
}
