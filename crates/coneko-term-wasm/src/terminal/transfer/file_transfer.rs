//! kitty の file transfer protocol（OSC 5113）への答え。

use coneko_term::file_transfer::{FileTransferError, FileTransferListing, FileType};
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

#[wasm_bindgen]
impl WasmTerminal {
    /// セッションの始まり（`send`・`receive`）や、ファイル・ディレクトリの受け付けを許す（`status=OK`）。
    /// `file_id` は空なら付けない。`size` は書き終えたバイト数、`name` はホームディレクトリ（受け取りの一覧の終わり）。
    pub fn file_transfer_ok(
        &mut self,
        id: &str,
        file_id: &str,
        size: Option<f64>,
        name: Option<String>,
    ) {
        self.term.file_transfer_ok(
            id,
            (!file_id.is_empty()).then_some(file_id),
            size.map(|s| s as u64),
            name.as_deref(),
        );
    }

    /// ファイルを受け付けた（`status=STARTED`）。
    pub fn file_transfer_started(&mut self, id: &str, file_id: &str, rsync: bool) {
        self.term.file_transfer_started(id, file_id, rsync);
    }

    /// データを書いた（`status=PROGRESS`）。
    pub fn file_transfer_progress(&mut self, id: &str, file_id: &str, written: f64) {
        self.term
            .file_transfer_progress(id, file_id, written as u64);
    }

    /// エラーで答える。`error` は `EPERM`・`ENOENT`・`EEXIST`・`EISDIR`・`ENOTDIR`・`EACCES`・`EINVAL`・`EIO`・
    /// `EFBIG`・`ENOSPC`。知らない値は `EIO`。`file_id` が空ならセッション全体のエラー。
    pub fn file_transfer_error(&mut self, id: &str, file_id: &str, error: &str, message: &str) {
        let e = match error {
            "EPERM" => FileTransferError::Eperm,
            "ENOENT" => FileTransferError::Enoent,
            "EEXIST" => FileTransferError::Eexist,
            "EISDIR" => FileTransferError::Eisdir,
            "ENOTDIR" => FileTransferError::Enotdir,
            "EACCES" => FileTransferError::Eacces,
            "EINVAL" => FileTransferError::Einval,
            "EFBIG" => FileTransferError::Efbig,
            "ENOSPC" => FileTransferError::Enospc,
            _ => FileTransferError::Eio,
        };
        self.term
            .file_transfer_error(id, (!file_id.is_empty()).then_some(file_id), e, message);
    }

    /// セッションの始まりを断る。
    pub fn file_transfer_refuse(&mut self, id: &str) {
        self.term.file_transfer_refuse(id);
    }

    /// 取り消しに答える（`status=CANCELED`）。
    pub fn file_transfer_canceled(&mut self, id: &str) {
        self.term.file_transfer_canceled(id);
    }

    /// 受け取りの一覧に項目を足す。`file_type` は 0 が regular、1 が directory、2 が symlink、3 が link。
    #[allow(clippy::too_many_arguments)] // JS から引数を並べて呼ぶ wasm-bindgen の境目なので、構造体にまとめない
    pub fn file_transfer_listing(
        &mut self,
        id: &str,
        request_id: String,
        entry_id: String,
        name: String,
        file_type: u8,
        mtime: Option<i64>,
        permissions: Option<u32>,
        size: Option<f64>,
        parent: Option<String>,
        data: Option<Vec<u8>>,
    ) {
        self.term.file_transfer_listing(
            id,
            &FileTransferListing {
                request_id,
                entry_id,
                name,
                file_type: match file_type {
                    1 => FileType::Directory,
                    2 => FileType::Symlink,
                    3 => FileType::Link,
                    _ => FileType::Regular,
                },
                mtime,
                permissions,
                size: size.map(|s| s as u64),
                parent,
                data,
            },
        );
    }

    /// 受け取るファイルのデータを送る。`last` が真なら最後を `end_data` にする。
    pub fn file_transfer_data(&mut self, id: &str, file_id: &str, bytes: &[u8], last: bool) {
        self.term.file_transfer_data(id, file_id, bytes, last);
    }
}
