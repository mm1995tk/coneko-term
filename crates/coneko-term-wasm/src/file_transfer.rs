//! kitty の file transfer protocol（OSC 5113）。イベントの中身の読み出しと、その答え。

use coneko_term::file_transfer::{
    FileCompression, FileTransferError, FileTransferEvent, FileTransferFile, FileTransferListing,
    FileTransmission, FileType,
};
use coneko_term::Event;
use wasm_bindgen::prelude::*;

use crate::{WasmEvent, WasmTerminal};

/// ファイルの種類の番号（`ft_file_type`・`file_transfer_listing`）。
fn file_type_code(t: FileType) -> Option<u8> {
    Some(match t {
        FileType::Regular => 0,
        FileType::Directory => 1,
        FileType::Symlink => 2,
        FileType::Link => 3,
        _ => return None,
    })
}

/// `ac=file` を、この版の WASM が番号にできるか（種類・圧縮・送り方を知っているか）。
fn known_file(f: &FileTransferFile) -> bool {
    file_type_code(f.file_type).is_some()
        && matches!(f.compression, FileCompression::None | FileCompression::Zlib)
        && matches!(
            f.transmission,
            FileTransmission::Simple | FileTransmission::Rsync
        )
}

impl WasmEvent {
    fn file_transfer(&self) -> Option<&FileTransferEvent> {
        match &self.event {
            Event::FileTransfer(e) => Some(e),
            _ => None,
        }
    }

    fn ft_file(&self) -> Option<&FileTransferFile> {
        match self.file_transfer()? {
            FileTransferEvent::File(f) => Some(f),
            _ => None,
        }
    }
}

#[wasm_bindgen]
impl WasmEvent {
    /// OSC 5113 の命令の種類（`WasmEvent` の種類が `FileTransfer` のとき）。0 が send、1 が receive、2 が file、
    /// 3 が data、4 が end_data、5 が finish、6 が cancel、255 がこの版の WASM が知らない命令
    /// （知らない種類・圧縮・送り方の file を含む）。
    #[wasm_bindgen(getter)]
    pub fn ft_action(&self) -> u8 {
        match self.file_transfer() {
            Some(FileTransferEvent::Send(_)) => 0,
            Some(FileTransferEvent::Receive(_)) => 1,
            Some(FileTransferEvent::File(f)) if known_file(f) => 2,
            Some(FileTransferEvent::Data(d)) => {
                if d.end {
                    4
                } else {
                    3
                }
            }
            Some(FileTransferEvent::Finish { .. }) => 5,
            Some(FileTransferEvent::Cancel { .. }) => 6,
            _ => 255,
        }
    }
    /// セッションの `id`。
    #[wasm_bindgen(getter)]
    pub fn ft_id(&self) -> String {
        match self.file_transfer() {
            Some(FileTransferEvent::Send(s) | FileTransferEvent::Receive(s)) => s.id.clone(),
            Some(FileTransferEvent::File(f)) => f.id.clone(),
            Some(FileTransferEvent::Data(d)) => d.id.clone(),
            Some(FileTransferEvent::Finish { id } | FileTransferEvent::Cancel { id }) => id.clone(),
            _ => String::new(),
        }
    }
    /// `fid`（file・data・end_data）。
    #[wasm_bindgen(getter)]
    pub fn ft_file_id(&self) -> String {
        match self.file_transfer() {
            Some(FileTransferEvent::File(f)) => f.file_id.clone(),
            Some(FileTransferEvent::Data(d)) => d.file_id.clone(),
            _ => String::new(),
        }
    }
    /// 戻したパス（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_name(&self) -> String {
        self.ft_file().map(|f| f.name.clone()).unwrap_or_default()
    }
    /// 戻した `pw`（send・receive）。
    #[wasm_bindgen(getter)]
    pub fn ft_bypass(&self) -> Option<String> {
        match self.file_transfer() {
            Some(FileTransferEvent::Send(s) | FileTransferEvent::Receive(s)) => s.bypass.clone(),
            _ => None,
        }
    }
    /// `q`（send・receive）。
    #[wasm_bindgen(getter)]
    pub fn ft_quiet(&self) -> u8 {
        match self.file_transfer() {
            Some(FileTransferEvent::Send(s) | FileTransferEvent::Receive(s)) => s.quiet,
            _ => 0,
        }
    }
    /// 0 が regular、1 が directory、2 が symlink、3 が link（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_file_type(&self) -> u8 {
        self.ft_file()
            .and_then(|f| file_type_code(f.file_type))
            .unwrap_or(0)
    }
    /// 0 が圧縮なし、1 が zlib（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_compression(&self) -> u8 {
        match self.ft_file().map(|f| f.compression) {
            Some(FileCompression::Zlib) => 1,
            _ => 0,
        }
    }
    /// 0 が simple、1 が rsync（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_transmission(&self) -> u8 {
        match self.ft_file().map(|f| f.transmission) {
            Some(FileTransmission::Rsync) => 1,
            _ => 0,
        }
    }
    /// `mod`（ナノ秒。file）。
    #[wasm_bindgen(getter)]
    pub fn ft_mtime(&self) -> Option<i64> {
        self.ft_file().and_then(|f| f.mtime)
    }
    /// `prm`（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_permissions(&self) -> Option<u32> {
        self.ft_file().and_then(|f| f.permissions)
    }
    /// `sz`（file。send・receive では頼むパスの数）。
    #[wasm_bindgen(getter)]
    pub fn ft_size(&self) -> Option<f64> {
        let size = match self.file_transfer() {
            Some(FileTransferEvent::Send(s) | FileTransferEvent::Receive(s)) => s.paths,
            Some(FileTransferEvent::File(f)) => f.size,
            _ => None,
        };
        size.map(|s| s as f64)
    }
    /// `pr`（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_parent(&self) -> Option<String> {
        self.ft_file().and_then(|f| f.parent.clone())
    }
    /// データ（data・end_data）。
    pub fn ft_data(&self) -> Vec<u8> {
        match self.file_transfer() {
            Some(FileTransferEvent::Data(d)) => d.data.clone(),
            _ => Vec::new(),
        }
    }
}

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
        let e = FileTransferError::from_code(error).unwrap_or(FileTransferError::Eio);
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
