//! kitty の drag and drop protocol（OSC 72）のイベントの中身と、その読み出し。

use coneko_term::terminal::{DndEvent, DndOperation, DragEntryForm, DragImageFormat, DropRequest};
use wasm_bindgen::prelude::*;

use super::WasmEvent;

/// OSC 72 のイベント（`WasmEvent` の種類 10）を、数・文字列・バイト列にして持つ。
/// `dnd_kind` ごとの並びは次のとおり（`ints` / `strings` / `blobs`）。
///
/// - 0 `DropEnabled`: / MIME の種類 /
/// - 1 `DropDisabled`
/// - 2 `DropResponse`: `[操作 (0 なし、1 copy、2 move), MIME の一覧があるか]` / MIME の種類 /
/// - 3 `DropRequest`: `[種類 (0 Data、1 Entry、2 DirEntry、3 DirClose), a, b]`。Data は `[0, index, 0]`、
///   Entry は `[1, index, sub_index]`、DirEntry は `[2, handle, index]`、DirClose は `[3, handle, 0]`
/// - 4 `DropFinished`: `[操作]`
/// - 5 `DragEnabled`: `[機械の ID があるか]` / `[機械の ID]` /
/// - 6 `DragDisabled`
/// - 7 `DragStart`: `[許す操作, 始める画像の番号 (無ければ -1), MIME の数 n, 画像の数 m,
///   先に送ったデータがあるか × n, (形式 0 Rgb・1 Rgba・2 Png・3 Text, 幅, 高さ, 不透明度) × m,
///   機械の ID があるか]` / `MIME の種類 × n, [機械の ID]` / `データ × n, 画像のデータ × m`
/// - 8 `DragImage`: `[番号 (外すなら -1)]`
/// - 9 `DragData`: `[番号]` / / `[データ]`
/// - 10 `DragDataError`: `[番号]` / `[記号名, 説明]` /
/// - 11 `DragEntry`: `[index, sub_index, parent, 形 (0 File、1 Symlink、2 Directory), handle]` / / `[データ]`
/// - 12 `DragCanceled`
/// - 13 `DragAborted`: / `[記号名, 説明]` /
#[derive(Default)]
pub(super) struct DndPayload {
    pub(super) kind: u8,
    ints: Vec<i32>,
    strings: Vec<String>,
    blobs: Vec<Vec<u8>>,
}

fn op_code(op: Option<DndOperation>) -> i32 {
    match op {
        None => 0,
        Some(DndOperation::Copy) => 1,
        Some(DndOperation::Move) => 2,
    }
}

pub(super) fn dnd_payload(ev: DndEvent) -> DndPayload {
    let mut p = DndPayload::default();
    match ev {
        DndEvent::DropEnabled { mimes } => {
            p.kind = 0;
            p.strings = mimes;
        }
        DndEvent::DropDisabled => p.kind = 1,
        DndEvent::DropResponse { operation, mimes } => {
            p.kind = 2;
            p.ints = vec![op_code(operation), mimes.is_some() as i32];
            p.strings = mimes.unwrap_or_default();
        }
        DndEvent::DropRequest(r) => {
            p.kind = 3;
            p.ints = match r {
                DropRequest::Data { index } => vec![0, index as i32, 0],
                DropRequest::Entry { index, sub_index } => vec![1, index as i32, sub_index as i32],
                DropRequest::DirEntry { handle, index } => vec![2, handle as i32, index as i32],
                DropRequest::DirClose { handle } => vec![3, handle as i32, 0],
            };
        }
        DndEvent::DropFinished { operation } => {
            p.kind = 4;
            p.ints = vec![op_code(operation)];
        }
        DndEvent::DragEnabled { machine_id } => {
            p.kind = 5;
            p.ints = vec![machine_id.is_some() as i32];
            p.strings = machine_id.into_iter().collect();
        }
        DndEvent::DragDisabled => p.kind = 6,
        DndEvent::DragStart(o) => {
            let o = *o;
            p.kind = 7;
            let ops = o.operations.copy as i32 | (o.operations.r#move as i32) << 1;
            p.ints = vec![
                ops,
                o.image.map_or(-1, |i| i as i32),
                o.mimes.len() as i32,
                o.images.len() as i32,
            ];
            p.ints.extend(o.data.iter().map(|d| d.is_some() as i32));
            for img in &o.images {
                p.ints.push(match img.format {
                    DragImageFormat::Rgb => 0,
                    DragImageFormat::Rgba => 1,
                    DragImageFormat::Png => 2,
                    _ => 3,
                });
                p.ints.push(img.width as i32);
                p.ints.push(img.height as i32);
                p.ints.push(img.opacity as i32);
            }
            p.ints.push(o.machine_id.is_some() as i32);
            p.strings = o.mimes;
            p.strings.extend(o.machine_id);
            p.blobs = o.data.into_iter().map(Option::unwrap_or_default).collect();
            p.blobs.extend(o.images.into_iter().map(|i| i.data));
        }
        DndEvent::DragImage { index } => {
            p.kind = 8;
            p.ints = vec![index.map_or(-1, |i| i as i32)];
        }
        DndEvent::DragData { index, data } => {
            p.kind = 9;
            p.ints = vec![index as i32];
            p.blobs = vec![data];
        }
        DndEvent::DragDataError {
            index,
            error,
            description,
        } => {
            p.kind = 10;
            p.ints = vec![index as i32];
            p.strings = vec![error, description];
        }
        DndEvent::DragEntry { key, form, data } => {
            p.kind = 11;
            let (form, handle) = match form {
                DragEntryForm::File => (0, 0),
                DragEntryForm::Symlink => (1, 0),
                DragEntryForm::Directory(h) => (2, h as i32),
            };
            p.ints = vec![
                key.index as i32,
                key.sub_index as i32,
                key.parent as i32,
                form,
                handle,
            ];
            p.blobs = vec![data];
        }
        DndEvent::DragCanceled => p.kind = 12,
        DndEvent::DragAborted { error, description } => {
            p.kind = 13;
            p.strings = vec![error, description];
        }
        _ => p.kind = 255,
    }
    p
}

#[wasm_bindgen]
impl WasmEvent {
    /// OSC 72 のイベントの種類（`WasmEvent` の種類が 10 のとき）。並びは `DndPayload` の説明のとおり。
    #[wasm_bindgen(getter)]
    pub fn dnd_kind(&self) -> u8 {
        self.dnd.kind
    }
    /// OSC 72 のイベントの数の並び。
    #[wasm_bindgen(getter)]
    pub fn dnd_ints(&self) -> Vec<i32> {
        self.dnd.ints.clone()
    }
    /// OSC 72 のイベントの文字列の並び。
    #[wasm_bindgen(getter)]
    pub fn dnd_strings(&self) -> Vec<String> {
        self.dnd.strings.clone()
    }
    /// OSC 72 のイベントの `index` 番目のバイト列。
    pub fn dnd_blob(&self, index: usize) -> Vec<u8> {
        self.dnd.blobs.get(index).cloned().unwrap_or_default()
    }
}
