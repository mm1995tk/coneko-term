//! kitty の drag and drop protocol（OSC 72）。ドロップを受け入れる側とドラッグを始める側の操作。

use coneko_term::dnd::{DndError, DndLocation, DndOperation, DndOperations, DropForm, DropRequest};
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

fn dnd_error(name: &str) -> DndError {
    match name {
        "ENOENT" => DndError::Enoent,
        "EINVAL" => DndError::Einval,
        "EPERM" => DndError::Eperm,
        "EMFILE" => DndError::Emfile,
        "ENOMEM" => DndError::Enomem,
        "EFBIG" => DndError::Efbig,
        "EUNKNOWN" => DndError::Eunknown,
        _ => DndError::Eio,
    }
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
