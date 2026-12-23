//! kitty の drag and drop protocol（OSC 72）。イベントの中身の読み出しと、ドロップを受け入れる側と
//! ドラッグを始める側の操作。

use coneko_term::dnd::{
    DndError, DndEvent, DndLocation, DndOperation, DndOperations, DragEntryForm, DragImageFormat,
    DropForm, DropRequest,
};
use coneko_term::Event;
use wasm_bindgen::prelude::*;

use crate::{WasmEvent, WasmTerminal};

// ---- イベントの中身（`WasmEvent` の種類が `Dnd`）

// OSC 72 のイベントは、数・文字列・バイト列の並びにして渡す。`dnd_kind` ごとの並びは次のとおり
// （`dnd_ints` / `dnd_strings` / `dnd_blob`）。
//
// - 0 `DropEnabled`: / MIME の種類 /
// - 1 `DropDisabled`
// - 2 `DropResponse`: `[操作 (0 なし、1 copy、2 move), MIME の一覧があるか]` / MIME の種類 /
// - 3 `DropRequest`: `[種類 (0 Data、1 Entry、2 DirEntry、3 DirClose), a, b]`。Data は `[0, index, 0]`、
//   Entry は `[1, index, sub_index]`、DirEntry は `[2, handle, index]`、DirClose は `[3, handle, 0]`
// - 4 `DropFinished`: `[操作]`
// - 5 `DragEnabled`: `[機械の ID があるか]` / `[機械の ID]` /
// - 6 `DragDisabled`
// - 7 `DragStart`: `[許す操作, 始める画像の番号 (無ければ -1), MIME の数 n, 画像の数 m,
//   先に送ったデータがあるか × n, (形式 0 Rgb・1 Rgba・2 Png・3 Text, 幅, 高さ, 不透明度) × m,
//   機械の ID があるか]` / `MIME の種類 × n, [機械の ID]` / `データ × n, 画像のデータ × m`
// - 8 `DragImage`: `[番号 (外すなら -1)]`
// - 9 `DragData`: `[番号]` / / `[データ]`
// - 10 `DragDataError`: `[番号]` / `[記号名, 説明]` /
// - 11 `DragEntry`: `[index, sub_index, parent, 形 (0 File、1 Symlink、2 Directory), handle]` / / `[データ]`
// - 12 `DragCanceled`
// - 13 `DragAborted`: / `[記号名, 説明]` /
// - 255 この版の WASM が知らないイベント

fn op_code(op: Option<DndOperation>) -> i32 {
    match op {
        None => 0,
        Some(DndOperation::Copy) => 1,
        Some(DndOperation::Move) => 2,
    }
}

fn kind_of(ev: &DndEvent) -> u8 {
    match ev {
        DndEvent::DropEnabled { .. } => 0,
        DndEvent::DropDisabled => 1,
        DndEvent::DropResponse { .. } => 2,
        DndEvent::DropRequest(_) => 3,
        DndEvent::DropFinished { .. } => 4,
        DndEvent::DragEnabled { .. } => 5,
        DndEvent::DragDisabled => 6,
        DndEvent::DragStart(_) => 7,
        DndEvent::DragImage { .. } => 8,
        DndEvent::DragData { .. } => 9,
        DndEvent::DragDataError { .. } => 10,
        DndEvent::DragEntry { .. } => 11,
        DndEvent::DragCanceled => 12,
        DndEvent::DragAborted { .. } => 13,
        _ => 255,
    }
}

fn ints_of(ev: &DndEvent) -> Vec<i32> {
    match ev {
        DndEvent::DropResponse { operation, mimes } => {
            vec![op_code(*operation), mimes.is_some() as i32]
        }
        DndEvent::DropRequest(r) => match *r {
            DropRequest::Data { index } => vec![0, index as i32, 0],
            DropRequest::Entry { index, sub_index } => vec![1, index as i32, sub_index as i32],
            DropRequest::DirEntry { handle, index } => vec![2, handle as i32, index as i32],
            DropRequest::DirClose { handle } => vec![3, handle as i32, 0],
        },
        DndEvent::DropFinished { operation } => vec![op_code(*operation)],
        DndEvent::DragEnabled { machine_id } => vec![machine_id.is_some() as i32],
        DndEvent::DragStart(o) => {
            let ops = o.operations.copy as i32 | (o.operations.r#move as i32) << 1;
            let mut ints = vec![
                ops,
                o.image.map_or(-1, |i| i as i32),
                o.mimes.len() as i32,
                o.images.len() as i32,
            ];
            ints.extend(o.data.iter().map(|d| d.is_some() as i32));
            for img in &o.images {
                ints.push(match img.format {
                    DragImageFormat::Rgb => 0,
                    DragImageFormat::Rgba => 1,
                    DragImageFormat::Png => 2,
                    _ => 3,
                });
                ints.push(img.width as i32);
                ints.push(img.height as i32);
                ints.push(img.opacity as i32);
            }
            ints.push(o.machine_id.is_some() as i32);
            ints
        }
        DndEvent::DragImage { index } => vec![index.map_or(-1, |i| i as i32)],
        DndEvent::DragData { index, .. } | DndEvent::DragDataError { index, .. } => {
            vec![*index as i32]
        }
        DndEvent::DragEntry { key, form, .. } => {
            let (form, handle) = match form {
                DragEntryForm::File => (0, 0),
                DragEntryForm::Symlink => (1, 0),
                DragEntryForm::Directory(h) => (2, *h as i32),
            };
            vec![
                key.index as i32,
                key.sub_index as i32,
                key.parent as i32,
                form,
                handle,
            ]
        }
        _ => Vec::new(),
    }
}

fn strings_of(ev: &DndEvent) -> Vec<String> {
    match ev {
        DndEvent::DropEnabled { mimes } => mimes.clone(),
        DndEvent::DropResponse { mimes, .. } => mimes.clone().unwrap_or_default(),
        DndEvent::DragEnabled { machine_id } => machine_id.iter().cloned().collect(),
        DndEvent::DragStart(o) => o.mimes.iter().chain(&o.machine_id).cloned().collect(),
        DndEvent::DragDataError {
            error, description, ..
        }
        | DndEvent::DragAborted { error, description } => {
            vec![error.clone(), description.clone()]
        }
        _ => Vec::new(),
    }
}

fn blob_of(ev: &DndEvent, index: usize) -> Option<&[u8]> {
    match ev {
        DndEvent::DragStart(o) => match o.data.get(index) {
            Some(data) => Some(data.as_deref().unwrap_or_default()),
            None => o.images.get(index - o.data.len()).map(|i| &i.data[..]),
        },
        DndEvent::DragData { data, .. } | DndEvent::DragEntry { data, .. } => {
            (index == 0).then_some(&data[..])
        }
        _ => None,
    }
}

impl WasmEvent {
    fn dnd(&self) -> Option<&DndEvent> {
        match &self.event {
            Event::Dnd(d) => Some(d),
            _ => None,
        }
    }
}

#[wasm_bindgen]
impl WasmEvent {
    /// OSC 72 のイベントの種類（`WasmEvent` の種類が `Dnd` のとき）。並びは、このファイルの説明のとおり。
    #[wasm_bindgen(getter)]
    pub fn dnd_kind(&self) -> u8 {
        self.dnd().map_or(255, kind_of)
    }
    /// OSC 72 のイベントの数の並び。
    #[wasm_bindgen(getter)]
    pub fn dnd_ints(&self) -> Vec<i32> {
        self.dnd().map(ints_of).unwrap_or_default()
    }
    /// OSC 72 のイベントの文字列の並び。
    #[wasm_bindgen(getter)]
    pub fn dnd_strings(&self) -> Vec<String> {
        self.dnd().map(strings_of).unwrap_or_default()
    }
    /// OSC 72 のイベントの `index` 番目のバイト列。
    pub fn dnd_blob(&self, index: usize) -> Vec<u8> {
        self.dnd()
            .and_then(|d| blob_of(d, index))
            .unwrap_or_default()
            .to_vec()
    }
}

// ---- ホストの操作

fn dnd_error(name: &str) -> DndError {
    DndError::from_code(name).unwrap_or(DndError::Eio)
}

fn dnd_location(x: i32, y: i32, pixel_x: i32, pixel_y: i32) -> DndLocation {
    DndLocation {
        x,
        y,
        pixel_x,
        pixel_y,
    }
}

fn dnd_ops(bits: u8) -> DndOperations {
    DndOperations::from_bits(bits).unwrap_or_default()
}

fn dnd_request(kind: u8, a: u32, b: u32) -> Option<DropRequest> {
    Some(match kind {
        0 => DropRequest::Data { index: a },
        1 => DropRequest::Entry {
            index: a,
            sub_index: b,
        },
        2 => DropRequest::DirEntry {
            handle: a,
            index: b,
        },
        3 => DropRequest::DirClose { handle: a },
        _ => return None,
    })
}

#[wasm_bindgen]
impl WasmTerminal {
    /// プログラムがドロップを受け付けると言っているか。
    pub fn drop_accepting(&self) -> bool {
        self.term.drop_accepting()
    }

    /// プログラムがドロップを受け付けると言った MIME の種類。
    pub fn drop_accepted_mimes(&self) -> Vec<String> {
        self.term.drop_accepted_mimes().to_vec()
    }

    /// プログラムが渡した機械の ID（ドロップ側）。
    pub fn drop_machine_id(&self) -> Option<String> {
        self.term.drop_machine_id().map(str::to_string)
    }

    /// ドラッグが窓の上を動いた。`allowed` は 1 が copy、2 が move、3 が両方。
    pub fn drop_move(
        &mut self,
        x: i32,
        y: i32,
        pixel_x: i32,
        pixel_y: i32,
        mimes: Vec<String>,
        allowed: u8,
    ) -> bool {
        self.term.drop_move(
            dnd_location(x, y, pixel_x, pixel_y),
            &mimes,
            dnd_ops(allowed),
        )
    }

    /// ドラッグが窓から出た。
    pub fn drop_leave(&mut self) -> bool {
        self.term.drop_leave()
    }

    /// ドロップされた。
    #[allow(clippy::too_many_arguments)] // JS から引数を並べて呼ぶ wasm-bindgen の境目なので、構造体にまとめない
    pub fn drop_drop(
        &mut self,
        x: i32,
        y: i32,
        pixel_x: i32,
        pixel_y: i32,
        mimes: Vec<String>,
        allowed: u8,
        from_this_window: bool,
    ) -> bool {
        self.term.drop_drop(
            dnd_location(x, y, pixel_x, pixel_y),
            &mimes,
            dnd_ops(allowed),
            from_this_window,
        )
    }

    /// ドロップのデータの頼み（`dnd_ints` の並びの `request_kind`・`a`・`b`）にデータで答える。
    /// `form` は 0 が MIME の種類のデータ（`flag` が遠くの機械か）、1 がファイル、2 がシンボリックリンク、
    /// 3 がディレクトリ（`handle` がその handle）。
    #[allow(clippy::too_many_arguments)] // JS から引数を並べて呼ぶ wasm-bindgen の境目なので、構造体にまとめない
    pub fn drop_data_reply(
        &mut self,
        request_kind: u8,
        a: u32,
        b: u32,
        form: u8,
        handle: u32,
        remote: bool,
        data: Vec<u8>,
    ) {
        let Some(req) = dnd_request(request_kind, a, b) else {
            return;
        };
        let form = match form {
            0 => DropForm::Mime { remote },
            1 => DropForm::File,
            2 => DropForm::Symlink,
            _ => DropForm::Directory(handle),
        };
        self.term.drop_data_reply(&req, form, &data);
    }

    /// ドロップのデータの頼みにエラーで答える。`error` は POSIX の記号名（`ENOENT` など）。
    pub fn drop_error_reply(
        &mut self,
        request_kind: u8,
        a: u32,
        b: u32,
        error: &str,
        description: &str,
    ) {
        let Some(req) = dnd_request(request_kind, a, b) else {
            return;
        };
        self.term
            .drop_error_reply(&req, dnd_error(error), description);
    }

    /// プログラムがドラッグを始められると言っているか。
    pub fn drag_offers_enabled(&self) -> bool {
        self.term.drag_offers_enabled()
    }

    /// プログラムが渡した機械の ID（ドラッグ側）。
    pub fn drag_machine_id(&self) -> Option<String> {
        self.term.drag_machine_id().map(str::to_string)
    }

    /// ドラッグの身振りを見つけた。
    pub fn drag_gesture(&mut self, x: i32, y: i32, pixel_x: i32, pixel_y: i32) -> bool {
        self.term.drag_gesture(dnd_location(x, y, pixel_x, pixel_y))
    }

    /// OS のドラッグが始まった。
    pub fn drag_started(&mut self) -> bool {
        self.term.drag_started()
    }

    /// ドラッグを始められなかった・止める。`error` は POSIX の記号名。
    pub fn drag_error(&mut self, error: &str, description: &str) -> bool {
        self.term.drag_error(dnd_error(error), description)
    }

    /// ドラッグが受け入れられた。
    pub fn drag_accepted(&mut self, index: u32) -> bool {
        self.term.drag_accepted(index)
    }

    /// 相手が行いそうな操作が変わった。`operation` は 0 が受け付けない、1 が copy、2 が move。
    pub fn drag_action(&mut self, operation: u8) -> bool {
        let op = match operation {
            1 => Some(DndOperation::Copy),
            2 => Some(DndOperation::Move),
            _ => None,
        };
        self.term.drag_action(op)
    }

    /// ドラッグが相手に落とされた。
    pub fn drag_dropped(&mut self) -> bool {
        self.term.drag_dropped()
    }

    /// ドラッグが終わった。
    pub fn drag_finished(&mut self, canceled: bool) -> bool {
        self.term.drag_finished(canceled)
    }

    /// MIME の種類のデータをプログラムに頼む。
    pub fn drag_data_request(&mut self, index: u32) -> bool {
        self.term.drag_data_request(index)
    }

    /// 遠くの機械へのドラッグで、`text/uri-list` の項目をプログラムに頼む。
    pub fn drag_entry_request(&mut self, index: u32) -> bool {
        self.term.drag_entry_request(index)
    }
}
