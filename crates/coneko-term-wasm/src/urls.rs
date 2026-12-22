//! URL の検出（本体の [`urls`]）の結果（[`WasmUrls`]）と、それを返す [`WasmTerminal`] のメソッド。

use coneko_term::screen::urls::{self, FoundUrl};
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

/// 見つけた URL の一覧（`url_at` と `urls_in_rows` が返す）。読み終えたら `free` する。
#[wasm_bindgen]
pub struct WasmUrls {
    urls: Vec<String>,
    segments: Vec<u32>,
}

impl WasmUrls {
    fn new(found: Vec<FoundUrl>) -> WasmUrls {
        let mut segments = Vec::new();
        for (i, u) in found.iter().enumerate() {
            for s in &u.segments {
                segments.extend_from_slice(&[
                    i as u32,
                    s.row as u32,
                    s.start_col as u32,
                    s.end_col as u32,
                ]);
            }
        }
        WasmUrls {
            urls: found.into_iter().map(|u| u.url).collect(),
            segments,
        }
    }
}

#[wasm_bindgen]
impl WasmUrls {
    /// URL の数。
    #[wasm_bindgen(getter)]
    pub fn count(&self) -> usize {
        self.urls.len()
    }
    /// `i` 番目の URL の字。
    pub fn url(&self, i: usize) -> String {
        self.urls.get(i).cloned().unwrap_or_default()
    }
    /// 区間を `[URL の番号, 行, 開始の列, 終わりの列]` の 4 つずつ並べたもの（終わりの列は含まない）。
    #[wasm_bindgen(getter)]
    pub fn segments(&self) -> Vec<u32> {
        self.segments.clone()
    }
}

#[wasm_bindgen]
impl WasmTerminal {
    /// 行の並びの `row` 行 `col` 列のセルにかかる URL（0 個か 1 個）。区間は URL 全体。
    pub fn url_at(&self, row: usize, col: usize) -> WasmUrls {
        WasmUrls::new(
            urls::url_at(self.term.screen(), row, col)
                .into_iter()
                .collect(),
        )
    }

    /// 行の並びの `[start, end)` 行にかかる URL。区間はその範囲の行だけ。
    pub fn urls_in_rows(&self, start: usize, end: usize) -> WasmUrls {
        WasmUrls::new(urls::urls_in_rows(self.term.screen(), start..end))
    }
}
