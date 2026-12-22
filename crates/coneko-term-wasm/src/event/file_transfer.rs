//! kitty の file transfer protocol（OSC 5113）のイベントの中身と、その読み出し。

use coneko_term::file_transfer::{FileCompression, FileTransferEvent, FileTransmission, FileType};
use wasm_bindgen::prelude::*;

use super::WasmEvent;

/// OSC 5113 のイベントの中身。`action` は 0 が send、1 が receive、2 が file、3 が data、4 が end_data、
/// 5 が finish、6 が cancel。
#[derive(Default)]
pub(super) struct FtPayload {
    action: u8,
    id: String,
    file_id: String,
    name: String,
    bypass: Option<String>,
    quiet: u8,
    file_type: u8,
    compression: u8,
    transmission: u8,
    mtime: Option<i64>,
    permissions: Option<u32>,
    size: Option<u64>,
    parent: Option<String>,
    data: Vec<u8>,
}

pub(super) fn ft_payload(e: FileTransferEvent) -> Option<FtPayload> {
    let mut p = FtPayload::default();
    let is_send = matches!(e, FileTransferEvent::Send(_));
    match e {
        FileTransferEvent::Send(s) | FileTransferEvent::Receive(s) => {
            p.action = u8::from(!is_send);
            p.id = s.id;
            p.bypass = s.bypass;
            p.quiet = s.quiet;
            p.size = s.paths;
        }
        FileTransferEvent::File(f) => {
            p.action = 2;
            p.id = f.id;
            p.file_id = f.file_id;
            p.name = f.name;
            p.file_type = match f.file_type {
                FileType::Regular => 0,
                FileType::Directory => 1,
                FileType::Symlink => 2,
                FileType::Link => 3,
                _ => return None,
            };
            p.compression = match f.compression {
                FileCompression::None => 0,
                FileCompression::Zlib => 1,
                _ => return None,
            };
            p.transmission = match f.transmission {
                FileTransmission::Simple => 0,
                FileTransmission::Rsync => 1,
                _ => return None,
            };
            p.mtime = f.mtime;
            p.permissions = f.permissions;
            p.size = f.size;
            p.parent = f.parent;
        }
        FileTransferEvent::Data(d) => {
            p.action = if d.end { 4 } else { 3 };
            p.id = d.id;
            p.file_id = d.file_id;
            p.data = d.data;
        }
        FileTransferEvent::Finish { id } => {
            p.action = 5;
            p.id = id;
        }
        FileTransferEvent::Cancel { id } => {
            p.action = 6;
            p.id = id;
        }
        _ => return None,
    }
    Some(p)
}

#[wasm_bindgen]
impl WasmEvent {
    /// OSC 5113 の命令の種類（`WasmEvent` の種類が 11 のとき）。0 が send、1 が receive、2 が file、
    /// 3 が data、4 が end_data、5 が finish、6 が cancel。
    #[wasm_bindgen(getter)]
    pub fn ft_action(&self) -> u8 {
        self.ft.action
    }
    /// セッションの `id`。
    #[wasm_bindgen(getter)]
    pub fn ft_id(&self) -> String {
        self.ft.id.clone()
    }
    /// `fid`（file・data・end_data）。
    #[wasm_bindgen(getter)]
    pub fn ft_file_id(&self) -> String {
        self.ft.file_id.clone()
    }
    /// 戻したパス（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_name(&self) -> String {
        self.ft.name.clone()
    }
    /// 戻した `pw`（send・receive）。
    #[wasm_bindgen(getter)]
    pub fn ft_bypass(&self) -> Option<String> {
        self.ft.bypass.clone()
    }
    /// `q`（send・receive）。
    #[wasm_bindgen(getter)]
    pub fn ft_quiet(&self) -> u8 {
        self.ft.quiet
    }
    /// 0 が regular、1 が directory、2 が symlink、3 が link（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_file_type(&self) -> u8 {
        self.ft.file_type
    }
    /// 0 が圧縮なし、1 が zlib（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_compression(&self) -> u8 {
        self.ft.compression
    }
    /// 0 が simple、1 が rsync（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_transmission(&self) -> u8 {
        self.ft.transmission
    }
    /// `mod`（ナノ秒。file）。
    #[wasm_bindgen(getter)]
    pub fn ft_mtime(&self) -> Option<i64> {
        self.ft.mtime
    }
    /// `prm`（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_permissions(&self) -> Option<u32> {
        self.ft.permissions
    }
    /// `sz`（file。send・receive では頼むパスの数）。
    #[wasm_bindgen(getter)]
    pub fn ft_size(&self) -> Option<f64> {
        self.ft.size.map(|s| s as f64)
    }
    /// `pr`（file）。
    #[wasm_bindgen(getter)]
    pub fn ft_parent(&self) -> Option<String> {
        self.ft.parent.clone()
    }
    /// データ（data・end_data）。
    pub fn ft_data(&self) -> Vec<u8> {
        self.ft.data.clone()
    }
}
