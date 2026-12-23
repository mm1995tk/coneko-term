//! coneko-term を WebAssembly にするための wasm-bindgen の層。中身は `coneko-term` に置く。
//!
//! 画面の中身は、WASM のメモリにあるバッファー（[`WasmTerminal::cells_ptr`]）に 1 行ずつ
//! 書き出す。TypeScript は `memory.buffer` から直接読む。
//!
//! 構成は本体（`coneko-term`）の機能の分け方に合わせ、1 つの機能を 1 つのファイルに置く。
//! `terminal` が [`WasmTerminal`] の状態と基本の操作を、`event` が [`WasmEvent`] とイベントの
//! 受け渡しを持つ。機能のファイル（`clipboard`・`dnd` など）は、その機能の [`WasmTerminal`] の
//! メソッドと、その機能のイベントの中身を読む [`WasmEvent`] のメソッドを持つ。

mod clipboard;
mod color;
mod cursor;
mod dnd;
mod event;
mod file_transfer;
mod graphics;
mod keyboard;
mod mouse;
mod notification;
mod paste;
mod rows;
mod selection;
mod shell;
mod terminal;
mod urls;
mod window;

pub use clipboard::WasmClipboardLocation;
pub use color::WasmColorChange;
pub use cursor::WasmCursorShape;
pub use dnd::{
    WasmDndKind, WasmDndOperation, WasmDragEntryForm, WasmDragImageFormat, WasmDropForm,
    WasmDropRequestKind,
};
pub use event::{WasmEvent, WasmEventKind};
pub use file_transfer::{
    WasmFileCompression, WasmFileTransferAction, WasmFileTransmission, WasmFileType,
};
pub use graphics::PLACEMENT_STRIDE;
pub use keyboard::{
    WasmKeyEncoding, WasmKeyEventKind, WasmKeyKind, WasmKeypadKey, WasmModifierKey,
};
pub use mouse::{WasmMouseAction, WasmMouseButton, WasmWheelAction};
pub use notification::WasmNotificationWhen;
pub use rows::{WasmAlign, WasmColorKind, CELL_STRIDE, CLUSTER_FLAG};
pub use selection::{WasmCellSide, WasmSelection, WasmSelectionKind};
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
