//! シェル。プログラムの状態の記録（OSC 7501）の、イベントの中身の読み出しと操作。

use coneko_term::shell::ProgramStatus;
use coneko_term::Event;
use wasm_bindgen::prelude::*;

use crate::{WasmEvent, WasmTerminal};

/// プログラムの状態の記録を、`\0` で区切った項目にする。並びは、消えたか（`1`・`0`）、id、状態、
/// `blocked` の理由、進み具合、app、title、msg。無い項目は空。報告の本文に制御文字は入らないので、
/// `\0` で区切ってよい。
fn program_status_fields(id: &str, s: Option<&ProgramStatus>) -> String {
    let Some(s) = s else {
        return format!("1\0{id}\0\0\0\0\0\0");
    };
    let progress = s.progress.map(|p| p.to_string()).unwrap_or_default();
    let kind = s.kind.map(|k| k.name()).unwrap_or_default();
    format!(
        "0\0{id}\0{}\0{kind}\0{progress}\0{}\0{}\0{}",
        s.state.name(),
        s.app.as_deref().unwrap_or_default(),
        s.title.as_deref().unwrap_or_default(),
        s.msg.as_deref().unwrap_or_default(),
    )
}

#[wasm_bindgen]
impl WasmEvent {
    /// 変わった記録（種類が `ProgramStatus` のとき）。項目を `\0` で区切る（並びは `program_status_fields`）。
    /// ほかの種類は空。
    #[wasm_bindgen(getter)]
    pub fn program_status(&self) -> String {
        match &self.event {
            Event::ProgramStatus(c) => program_status_fields(&c.id, c.status.as_ref()),
            _ => String::new(),
        }
    }
}

#[wasm_bindgen]
impl WasmTerminal {
    /// キーを押したことを知らせる（終わった・失敗した状態の記録を消す）。
    pub fn program_status_key_pressed(&mut self) {
        self.term.program_status_key_pressed();
        self.events.extend(self.term.take_events());
    }

    /// プロセスが終わったことを知らせる（動いている・待っている状態の記録を消す）。
    pub fn program_status_drop_running(&mut self) {
        self.term.program_status_drop_running();
        self.events.extend(self.term.take_events());
    }

    /// いま持っているプログラムの状態の記録。記録を `\u{1}` で、項目を `\0` で区切る
    /// （項目は `program_status_fields` の並び）。
    pub fn program_status_records(&self) -> String {
        self.term
            .program_status()
            .iter()
            .map(|(id, s)| program_status_fields(id, Some(s)))
            .collect::<Vec<_>>()
            .join("\u{1}")
    }
}
