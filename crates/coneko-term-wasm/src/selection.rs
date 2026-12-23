//! 選択（[`WasmSelection`]）。本体の [`Selection`] をビューごとに持つ。

use coneko_term::screen::selection::{CellSide, Pos, Selection, SelectionKind};
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

/// 選択の状態（ビューごとに 1 つ持つ）。端末とは別のオブジェクトで、画面を読む操作のたびに
/// 端末を渡す。使い終えたら `free` する。
///
/// 位置は、行の並び（スクロールバック + 画面）の行と列。選択の単位は [`WasmSelectionKind`]、
/// 押した所がセルの左右どちらの半分かは [`WasmCellSide`]（指定しないなら `undefined`）。
#[wasm_bindgen]
pub struct WasmSelection {
    selection: Selection,
}

/// 選択の単位（[`WasmSelection::start`] の `kind`）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmSelectionKind {
    /// セル（ドラッグ）。
    Cell = 0,
    /// 単語（ダブルクリック）。
    Word = 1,
    /// 折り返しでつながった行（トリプルクリック）。
    Line = 2,
}

/// 押した所が、セルの左右どちらの半分か（[`WasmSelection`] の `side`）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmCellSide {
    /// 左半分。
    Left = 0,
    /// 右半分。
    Right = 1,
}

fn cell_side(side: Option<WasmCellSide>) -> Option<CellSide> {
    side.map(|side| match side {
        WasmCellSide::Left => CellSide::Left,
        WasmCellSide::Right => CellSide::Right,
    })
}

impl Default for WasmSelection {
    fn default() -> WasmSelection {
        WasmSelection::new()
    }
}

#[wasm_bindgen]
impl WasmSelection {
    /// 何も選んでいない状態。
    #[wasm_bindgen(constructor)]
    pub fn new() -> WasmSelection {
        WasmSelection {
            selection: Selection::new(),
        }
    }

    /// 単語の区切りの字を変える。
    pub fn set_word_separators(&mut self, separators: &str) {
        self.selection.set_word_separators(separators);
    }

    /// 行の並びが、選び始めたときから変わっていたら、選択を消す。書き込みと大きさの変更の
    /// あとに呼ぶ。
    pub fn sync(&mut self, term: &WasmTerminal) {
        self.selection.sync(term.term.screen());
    }

    /// `row` 行 `col` 列から選び始める。
    pub fn start(
        &mut self,
        term: &WasmTerminal,
        kind: WasmSelectionKind,
        row: usize,
        col: usize,
        side: Option<WasmCellSide>,
    ) {
        let kind = match kind {
            WasmSelectionKind::Cell => SelectionKind::Cell,
            WasmSelectionKind::Word => SelectionKind::Word,
            WasmSelectionKind::Line => SelectionKind::Line,
        };
        self.selection.start(
            term.term.screen(),
            kind,
            Pos::new(row, col),
            cell_side(side),
        );
    }

    /// ドラッグして `row` 行 `col` 列まで広げる。
    pub fn extend(
        &mut self,
        term: &WasmTerminal,
        row: usize,
        col: usize,
        side: Option<WasmCellSide>,
    ) {
        self.selection
            .extend(term.term.screen(), Pos::new(row, col), cell_side(side));
    }

    /// 今の選択を `row` 行 `col` 列まで広げる（Shift を押したクリック）。
    pub fn extend_to(
        &mut self,
        term: &WasmTerminal,
        row: usize,
        col: usize,
        side: Option<WasmCellSide>,
    ) {
        self.selection
            .extend_to(term.term.screen(), Pos::new(row, col), cell_side(side));
    }

    /// 全部を選ぶ。
    pub fn select_all(&mut self, term: &WasmTerminal) {
        self.selection.select_all(term.term.screen());
    }

    /// 選択を消す。
    pub fn clear(&mut self) {
        self.selection.clear();
    }

    /// 今の範囲 `[開始の行, 開始の列, 終わりの行, 終わりの列]`（終わりは含まない）。選択が
    /// 無ければ空。
    pub fn range(&self, term: &WasmTerminal) -> Vec<u32> {
        match self.selection.range(term.term.screen()) {
            Some(r) => vec![
                r.start.row as u32,
                r.start.col as u32,
                r.end.row as u32,
                r.end.col as u32,
            ],
            None => Vec::new(),
        }
    }

    /// 選んだ字。折り返した行は改行を入れずにつなぐ。選択が無ければ空文字列。
    pub fn text(&self, term: &WasmTerminal) -> String {
        self.selection.text(term.term.screen())
    }

    /// 行の並びの `row` 行目のうち、選ばれている列 `[開始の列, 終わりの列)`。無ければ空。
    pub fn columns_in_row(&self, term: &WasmTerminal, row: usize) -> Vec<u32> {
        match self.selection.columns_in_row(term.term.screen(), row) {
            Some((a, b)) => vec![a as u32, b as u32],
            None => Vec::new(),
        }
    }
}
