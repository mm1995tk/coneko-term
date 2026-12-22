//! coneko-term を WebAssembly にするための wasm-bindgen の層。中身は `coneko-term` に置く。
//!
//! 画面の中身は、WASM のメモリにあるバッファー（[`WasmTerminal::cells_ptr`]）に 1 行ずつ
//! 書き出す。TypeScript は `memory.buffer` から直接読む。
//!
//! 構成は本体（`coneko-term`）の機能の分け方に合わせる。[`WasmTerminal`] の公開メソッドは、
//! 担当する機能のモジュール（`terminal` の下）の `impl` に置く。ホストへ渡すイベントは `event`、
//! 選択は `selection`、URL は `urls` が持つ。

mod event;
mod selection;
mod terminal;
mod urls;

pub use event::WasmEvent;
pub use selection::WasmSelection;
pub use terminal::color::theme_palette;
pub use terminal::images::PLACEMENT_STRIDE;
pub use terminal::rows::{CELL_STRIDE, CLUSTER_FLAG};
pub use terminal::WasmTerminal;
pub use urls::WasmUrls;

use wasm_bindgen::prelude::*;

/// このライブラリの版を返す。
#[wasm_bindgen]
pub fn version() -> String {
    coneko_term::version().to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_matches_core() {
        assert_eq!(super::version(), coneko_term::version());
    }
}
