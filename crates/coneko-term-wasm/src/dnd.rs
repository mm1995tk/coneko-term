//! kitty の drag and drop protocol（OSC 72）。イベントの中身の読み出しと、ドロップを受け入れる側と
//! ドラッグを始める側の操作。

use coneko_term::dnd::{
    DndError, DndEvent, DndLocation, DndOperation, DndOperations, DragEntryForm, DragImageFormat,
    DropForm, DropRequest, DropRequestKind,
};
use coneko_term::{Event, Terminal};
use wasm_bindgen::prelude::*;

use crate::{WasmEvent, WasmTerminal};

// ---- イベントの中身（`WasmEvent` の種類が `Dnd`）

/// OSC 72 のイベントの種類（[`WasmEvent::dnd_kind`]）。中身は、数の並び（[`WasmEvent::dnd_ints`]）・
/// 文字列の並び（[`WasmEvent::dnd_strings`]）・バイト列（[`WasmEvent::dnd_blob`]）で渡す。並びは各値の
/// 説明のとおりで、書いていない並びは空。数の並びの中の番号は [`WasmDndOperation`]・
/// [`WasmDropRequestKind`]・[`WasmDragImageFormat`]・[`WasmDragEntryForm`] の値。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmDndKind {
    /// プログラムがドロップを受け付ける。文字列は MIME の種類。
    DropEnabled = 0,
    /// プログラムがドロップを受け付けなくなった。
    DropDisabled = 1,
    /// ドラッグが窓の上にある間の答え。数は `[操作 (無ければ 0), MIME の一覧があるか]`、文字列は MIME の種類。
    DropResponse = 2,
    /// ドロップされたデータの頼み。数は `[種類, a, b, どのドロップか]` で、`種類, a, b` は、`Data` なら
    /// `Data, index, 0`、`Entry` なら `Entry, index, sub_index`、`DirEntry` なら `DirEntry, handle, index`、
    /// `DirClose` なら `DirClose, handle, 0`。
    DropRequest = 3,
    /// プログラムがドロップを読み終えた。数は `[操作 (無ければ 0)]`。
    DropFinished = 4,
    /// プログラムがドラッグを始められると言った。数は `[機械の ID があるか]`、文字列は `[機械の ID]`。
    DragEnabled = 5,
    /// プログラムがドラッグを始められなくなった。
    DragDisabled = 6,
    /// ドラッグを始める求め。数は `[許す操作 (WasmDndOperation のビットの和), 始める画像の番号 (無ければ -1),
    /// MIME の数 n, 画像の数 m, 先に送ったデータがあるか × n, (形式, 幅, 高さ, 不透明度) × m, 機械の ID があるか, どのドラッグか]`、
    /// 文字列は `MIME の種類 × n, [機械の ID]`、バイト列は `データ × n, 画像のデータ × m`。
    DragStart = 7,
    /// ドラッグの画像を変える。数は `[番号 (外すなら -1)]`。
    DragImage = 8,
    /// 頼んだデータ。数は `[番号]`、バイト列は `[データ]`。
    DragData = 9,
    /// 頼んだデータのエラー。数は `[番号]`、文字列は `[記号名, 説明]`。
    DragDataError = 10,
    /// 頼んだ項目のデータ。数は `[index, sub_index, parent, 形, handle]`、バイト列は `[データ]`。
    DragEntry = 11,
    /// プログラムがドラッグを取り消した。
    DragCanceled = 12,
    /// プログラムがドラッグをエラーで止めた。文字列は `[記号名, 説明]`。
    DragAborted = 13,
    /// この版の WASM が知らないイベント。
    Unknown = 255,
}

/// ドロップやドラッグの操作。`drop_move`・`drop_drop` の `allowed` と、`DragStart` の許す操作は、
/// この値のビットの和（3 が両方）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmDndOperation {
    /// copy。
    Copy = 1,
    /// move。
    Move = 2,
}

/// ドロップのデータの頼みの種類（`DropRequest` の数の並びの先頭、`drop_data_reply`・`drop_error_reply`）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmDropRequestKind {
    /// MIME の種類のデータ（`a` が index）。
    Data = 0,
    /// `text/uri-list` の項目（`a` が index、`b` が sub_index）。
    Entry = 1,
    /// ディレクトリの項目（`a` が handle、`b` が index）。
    DirEntry = 2,
    /// ディレクトリを読み終えた（`a` が handle）。
    DirClose = 3,
}

/// ドロップのデータの答えの形（`drop_data_reply` の `form`）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmDropForm {
    /// MIME の種類のデータ（`remote` が遠くの機械か）。
    Mime = 0,
    /// 普通のファイルの中身。
    File = 1,
    /// シンボリックリンク。
    Symlink = 2,
    /// ディレクトリ（`handle` がその handle）。
    Directory = 3,
}

/// ドラッグの画像の形式（`DragStart` の数の並び）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmDragImageFormat {
    /// 24 ビットの RGB。
    Rgb = 0,
    /// 32 ビットの RGBA。
    Rgba = 1,
    /// PNG。
    Png = 2,
    /// UTF-8 のテキスト。
    Text = 3,
}

/// 遠くの機械へのドラッグで、プログラムが返した項目の形（`DragEntry` の数の並び）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmDragEntryForm {
    /// 普通のファイルの中身。
    File = 0,
    /// シンボリックリンク。
    Symlink = 1,
    /// ディレクトリ（数の並びの `handle` がその handle）。
    Directory = 2,
}

/// 操作を数の並びに入れる値。無ければ 0。
fn op_code(op: Option<DndOperation>) -> i64 {
    match op {
        None => 0,
        Some(DndOperation::Copy) => WasmDndOperation::Copy as i64,
        Some(DndOperation::Move) => WasmDndOperation::Move as i64,
    }
}

fn kind_of(ev: &DndEvent) -> WasmDndKind {
    match ev {
        DndEvent::DropEnabled { .. } => WasmDndKind::DropEnabled,
        DndEvent::DropDisabled => WasmDndKind::DropDisabled,
        DndEvent::DropResponse { .. } => WasmDndKind::DropResponse,
        DndEvent::DropRequest(_) => WasmDndKind::DropRequest,
        DndEvent::DropFinished { .. } => WasmDndKind::DropFinished,
        DndEvent::DragEnabled { .. } => WasmDndKind::DragEnabled,
        DndEvent::DragDisabled => WasmDndKind::DragDisabled,
        DndEvent::DragStart(_) => WasmDndKind::DragStart,
        DndEvent::DragImage { .. } => WasmDndKind::DragImage,
        DndEvent::DragData { .. } => WasmDndKind::DragData,
        DndEvent::DragDataError { .. } => WasmDndKind::DragDataError,
        DndEvent::DragEntry { .. } => WasmDndKind::DragEntry,
        DndEvent::DragCanceled => WasmDndKind::DragCanceled,
        DndEvent::DragAborted { .. } => WasmDndKind::DragAborted,
        _ => WasmDndKind::Unknown,
    }
}

fn ints_of(ev: &DndEvent) -> Vec<i64> {
    match ev {
        DndEvent::DropResponse { operation, mimes } => {
            vec![op_code(*operation), mimes.is_some() as i64]
        }
        DndEvent::DropRequest(r) => {
            let (kind, a, b) = match r.kind {
                DropRequestKind::Data { index } => (WasmDropRequestKind::Data, index, 0),
                DropRequestKind::Entry { index, sub_index } => {
                    (WasmDropRequestKind::Entry, index, sub_index)
                }
                DropRequestKind::DirEntry { handle, index } => {
                    (WasmDropRequestKind::DirEntry, handle, index)
                }
                DropRequestKind::DirClose { handle } => (WasmDropRequestKind::DirClose, handle, 0),
            };
            vec![kind as i64, a as i64, b as i64, r.drop as i64]
        }
        DndEvent::DropFinished { operation } => vec![op_code(*operation)],
        DndEvent::DragEnabled { machine_id } => vec![machine_id.is_some() as i64],
        DndEvent::DragStart(o) => {
            let bit = |on: bool, op: WasmDndOperation| if on { op as i64 } else { 0 };
            let ops = bit(o.operations.copy, WasmDndOperation::Copy)
                | bit(o.operations.r#move, WasmDndOperation::Move);
            let mut ints = vec![
                ops,
                o.image.map_or(-1, |i| i as i64),
                o.mimes.len() as i64,
                o.images.len() as i64,
            ];
            ints.extend(o.data.iter().map(|d| d.is_some() as i64));
            for img in &o.images {
                let format = match img.format {
                    DragImageFormat::Rgb => WasmDragImageFormat::Rgb,
                    DragImageFormat::Rgba => WasmDragImageFormat::Rgba,
                    DragImageFormat::Png => WasmDragImageFormat::Png,
                    DragImageFormat::Text => WasmDragImageFormat::Text,
                };
                ints.push(format as i64);
                ints.push(img.width as i64);
                ints.push(img.height as i64);
                ints.push(img.opacity as i64);
            }
            ints.push(o.machine_id.is_some() as i64);
            ints.push(o.drag as i64);
            ints
        }
        DndEvent::DragImage { index } => vec![index.map_or(-1, |i| i as i64)],
        DndEvent::DragData { index, .. } | DndEvent::DragDataError { index, .. } => {
            vec![*index as i64]
        }
        DndEvent::DragEntry { key, form, .. } => {
            let (form, handle) = match form {
                DragEntryForm::File => (WasmDragEntryForm::File, 0),
                DragEntryForm::Symlink => (WasmDragEntryForm::Symlink, 0),
                DragEntryForm::Directory(h) => (WasmDragEntryForm::Directory, *h),
            };
            vec![
                key.index as i64,
                key.sub_index as i64,
                key.parent,
                form as i64,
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
    /// OSC 72 のイベントの種類（`WasmEvent` の種類が `Dnd` のとき）。並びは [`WasmDndKind`] の説明のとおり。
    #[wasm_bindgen(getter)]
    pub fn dnd_kind(&self) -> WasmDndKind {
        self.dnd().map_or(WasmDndKind::Unknown, kind_of)
    }
    /// OSC 72 のイベントの数の並び。符号付きと符号無しのどちらの 32 ビットの整数も入る。
    #[wasm_bindgen(getter)]
    pub fn dnd_ints(&self) -> Vec<f64> {
        let ints = self.dnd().map(ints_of).unwrap_or_default();
        ints.into_iter().map(|n| n as f64).collect()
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

/// 頼み（`dnd_ints` の並びの `[request_kind, a, b, drop]`）。
fn dnd_request(kind: WasmDropRequestKind, a: u32, b: u32, drop: u32) -> DropRequest {
    let kind = match kind {
        WasmDropRequestKind::Data => DropRequestKind::Data { index: a },
        WasmDropRequestKind::Entry => DropRequestKind::Entry {
            index: a,
            sub_index: b,
        },
        WasmDropRequestKind::DirEntry => DropRequestKind::DirEntry {
            handle: a,
            index: b,
        },
        WasmDropRequestKind::DirClose => DropRequestKind::DirClose { handle: a },
    };
    DropRequest { drop, kind }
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

    /// ドラッグが窓の上を動いた。`allowed` は許す操作の [`WasmDndOperation`] のビットの和。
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

    /// ドロップされた。`allowed` は `drop_move` と同じ。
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

    /// ドロップのデータの頼み（`dnd_ints` の並びの `request_kind`・`a`・`b`・`drop`）にデータで答える。
    /// `handle` は `form` が `Directory` のときのその handle、`remote` は `form` が `Mime` のとき遠くの機械か。
    #[allow(clippy::too_many_arguments)] // JS から引数を並べて呼ぶ wasm-bindgen の境目なので、構造体にまとめない
    pub fn drop_data_reply(
        &mut self,
        request_kind: WasmDropRequestKind,
        a: u32,
        b: u32,
        drop: u32,
        form: WasmDropForm,
        handle: u32,
        remote: bool,
        data: Vec<u8>,
    ) {
        let form = match form {
            WasmDropForm::Mime => DropForm::Mime { remote },
            WasmDropForm::File => DropForm::File,
            WasmDropForm::Symlink => DropForm::Symlink,
            WasmDropForm::Directory => DropForm::Directory(handle),
        };
        self.term
            .drop_data_reply(&dnd_request(request_kind, a, b, drop), form, &data);
    }

    /// ドロップのデータの頼みにエラーで答える。`error` は POSIX の記号名（`ENOENT` など）。
    pub fn drop_error_reply(
        &mut self,
        request_kind: WasmDropRequestKind,
        a: u32,
        b: u32,
        drop: u32,
        error: &str,
        description: &str,
    ) {
        self.term.drop_error_reply(
            &dnd_request(request_kind, a, b, drop),
            dnd_error(error),
            description,
        );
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
    ///
    /// ここから下の `drag` は、どのドラッグの知らせか（`DragStart` の数の並びの最後）。省けば、いまのドラッグ。
    /// 終わったドラッグなら何もせず、偽を返す。
    pub fn drag_started(&mut self, drag: Option<u32>) -> bool {
        self.for_drag(drag, |t, drag| t.drag_started(drag))
    }

    /// ドラッグを始められなかった・止める。`error` は POSIX の記号名。
    pub fn drag_error(&mut self, error: &str, description: &str, drag: Option<u32>) -> bool {
        self.for_drag(drag, |t, drag| {
            t.drag_error(drag, dnd_error(error), description)
        })
    }

    /// ドラッグが受け入れられた。
    pub fn drag_accepted(&mut self, index: u32, drag: Option<u32>) -> bool {
        self.for_drag(drag, |t, drag| t.drag_accepted(drag, index))
    }

    /// 相手が行いそうな操作が変わった。`operation` が無ければ受け付けない。
    pub fn drag_action(&mut self, operation: Option<WasmDndOperation>, drag: Option<u32>) -> bool {
        let operation = operation.map(|op| match op {
            WasmDndOperation::Copy => DndOperation::Copy,
            WasmDndOperation::Move => DndOperation::Move,
        });
        self.for_drag(drag, |t, drag| t.drag_action(drag, operation))
    }

    /// ドラッグが相手に落とされた。
    pub fn drag_dropped(&mut self, drag: Option<u32>) -> bool {
        self.for_drag(drag, |t, drag| t.drag_dropped(drag))
    }

    /// ドラッグが終わった。
    pub fn drag_finished(&mut self, canceled: bool, drag: Option<u32>) -> bool {
        self.for_drag(drag, |t, drag| t.drag_finished(drag, canceled))
    }

    /// MIME の種類のデータをプログラムに頼む。
    pub fn drag_data_request(&mut self, index: u32, drag: Option<u32>) -> bool {
        self.for_drag(drag, |t, drag| t.drag_data_request(drag, index))
    }

    /// 遠くの機械へのドラッグで、`text/uri-list` の項目をプログラムに頼む。
    pub fn drag_entry_request(&mut self, index: u32, drag: Option<u32>) -> bool {
        self.for_drag(drag, |t, drag| t.drag_entry_request(drag, index))
    }
}

impl WasmTerminal {
    /// ドラッグ `drag`（省けば、いまのドラッグ）の知らせをする。ドラッグの途中でなければ偽。
    fn for_drag(
        &mut self,
        drag: Option<u32>,
        report: impl FnOnce(&mut Terminal, u32) -> bool,
    ) -> bool {
        drag.or(self.term.current_drag())
            .is_some_and(|drag| report(&mut self.term, drag))
    }
}
