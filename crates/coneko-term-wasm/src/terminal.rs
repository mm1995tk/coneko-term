//! ターミナル（[`WasmTerminal`]）の状態と、書き込み・大きさ・出口・フォーカス・OSC の登録の基本の操作。
//! 機能ごとの公開メソッドは、その機能のファイル（`crate::clipboard` など）の `impl` に置く。

use coneko_term::clipboard::ClipboardItem;
use coneko_term::{Event, Terminal};
use wasm_bindgen::prelude::*;

/// ターミナル。
#[wasm_bindgen]
pub struct WasmTerminal {
    pub(crate) term: Terminal,
    /// 直前の `read_*` で書き出したセル（`crate::rows`）。
    pub(crate) cells: Vec<u32>,
    /// 直前の `read_*` で書き出したクラスターの字。
    pub(crate) clusters: Vec<String>,
    /// 直前の `read_*` で書き出した、複数のセルにまたがる字の四角。
    pub(crate) sized: Vec<std::sync::Arc<coneko_term::screen::SizedBlock>>,
    /// まだ取り出していないイベント（`crate::event`）。
    pub(crate) events: std::collections::VecDeque<Event>,
    /// 直前の `read_*` で書き出した行が折り返されているか。
    pub(crate) last_wrapped: bool,
    /// 直前の `read_*` で書き出した行が、シェルが入力を受けている行か。
    pub(crate) last_input: bool,
    /// クリップボードの読み取りの答えに入れるデータ（`crate::clipboard`）。
    pub(crate) clipboard_reply_items: Vec<ClipboardItem>,
}

#[wasm_bindgen]
impl WasmTerminal {
    /// `rows` 行 `cols` 列で、スクロールバックが `scrollback` 行のターミナル。
    #[wasm_bindgen(constructor)]
    pub fn new(rows: usize, cols: usize, scrollback: usize) -> WasmTerminal {
        let screen = coneko_term::screen::Screen::with_scrollback(rows, cols, scrollback);
        WasmTerminal {
            term: Terminal::with_screen(screen),
            cells: Vec::new(),
            clusters: Vec::new(),
            sized: Vec::new(),
            events: Default::default(),
            last_wrapped: false,
            last_input: false,
            clipboard_reply_items: Vec::new(),
        }
    }

    /// バイト列を書く。
    pub fn write(&mut self, bytes: &[u8]) {
        self.term.write(bytes);
        self.events.extend(self.term.take_events());
    }

    /// バイト列を、仕事量の予算 `budget` を使い切るまで書く。処理したバイト数を返す
    /// （`Terminal::write_budgeted`）。残りは、続きから渡して呼び直す。ホストが答える要求が来たら、予算が
    /// 残っていても戻るので、続きを書く前にイベントを渡し切る（`has_event`）。
    pub fn write_budgeted(&mut self, bytes: &[u8], budget: u32) -> usize {
        let read = self.term.write_budgeted(bytes, u64::from(budget));
        self.events.extend(self.term.take_events());
        read
    }

    /// 読み終えたシーケンスが書く字が、まだ残っているか（`Terminal::write_pending`）。
    pub fn write_pending(&self) -> bool {
        self.term.write_pending()
    }

    /// 初期状態に戻す。
    pub fn reset(&mut self) {
        self.term.reset();
        self.events.extend(self.term.take_events());
    }

    /// 大きさを変える。
    pub fn resize(&mut self, rows: usize, cols: usize) {
        self.term.resize(rows.max(1), cols.max(1));
    }

    /// 行の数。
    pub fn rows(&self) -> usize {
        self.term.screen().rows()
    }

    /// 列の数。
    pub fn cols(&self) -> usize {
        self.term.screen().cols()
    }

    /// スクロールバックの行の数。
    pub fn scrollback_len(&self) -> usize {
        self.term.screen().scrollback_len()
    }

    /// スクロールバックの上から捨てた行の数の合計（代替画面では 0）。選択の位置を覚えるのに使う。
    pub fn scrollback_trimmed(&self) -> f64 {
        self.term.screen().scrollback_trimmed() as f64
    }

    /// 代替画面か。
    pub fn is_alt_screen(&self) -> bool {
        self.term.screen().is_alt_screen()
    }

    /// PTY へ送るバイト列を取り出す。
    pub fn take_output(&mut self) -> Vec<u8> {
        self.term.take_output()
    }

    /// PTY へ送るバイト列を、返事と同じ出口に入れる（キーボードやマウス用）。
    pub fn queue_output(&mut self, bytes: &[u8]) {
        self.term.queue_output(bytes);
    }

    /// ウィンドウのフォーカスの出入りを知らせる。
    pub fn set_focus(&mut self, focused: bool) {
        self.term.set_focus(focused);
        self.events.extend(self.term.take_events());
    }

    /// OSC の番号 `ident` を呼ぶ側で拾う。
    pub fn register_osc(&mut self, ident: u32) {
        self.term.register_osc(ident);
    }

    /// OSC の番号の登録を外す。
    pub fn unregister_osc(&mut self, ident: u32) {
        self.term.unregister_osc(ident);
    }
}
