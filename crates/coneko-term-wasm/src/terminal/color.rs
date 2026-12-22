//! 色。テーマの設定と、いまの色・256 色の表の読み出し。

use coneko_term::terminal::{Rgb, Theme};
use wasm_bindgen::prelude::*;

use super::WasmTerminal;

/// テーマの 16 色（`ansi`、16 色ぶんの RGB で 48 バイト）から、256 色の表の RGB（768 バイト）を作る。
/// 16〜255 番の色は本体の [`Theme::palette_table`] で決める。`Terminal` を作らずに描画の色の表を
/// 作るときに使う。`ansi` が 48 バイトでなければ、JavaScript の例外になる。
#[wasm_bindgen]
pub fn theme_palette(ansi: &[u8]) -> Result<Vec<u8>, JsError> {
    if ansi.len() != 48 {
        return Err(JsError::new(&format!(
            "coneko-term: theme_palette needs 48 bytes (16 RGB colors), got {}",
            ansi.len()
        )));
    }
    let mut theme = Theme::default();
    let (rgbs, _) = ansi.as_chunks::<3>();
    theme.ansi.copy_from_slice(rgbs);
    Ok(palette_bytes(&theme.palette_table()))
}

/// 256 色の表を RGB の並び（768 バイト）にする。
fn palette_bytes(palette: &[Rgb; 256]) -> Vec<u8> {
    palette.iter().flatten().copied().collect()
}

#[wasm_bindgen]
impl WasmTerminal {
    /// 色の問い合わせに返すテーマを変える。`ansi` は 16 色ぶんの RGB（48 バイト）。
    pub fn set_theme(&mut self, foreground: &[u8], background: &[u8], cursor: &[u8], ansi: &[u8]) {
        let rgb = |b: &[u8]| [b[0], b[1], b[2]];
        let mut theme = Theme {
            foreground: rgb(foreground),
            background: rgb(background),
            cursor: rgb(cursor),
            ..Theme::default()
        };
        for i in 0..16 {
            theme.ansi[i] = rgb(&ansi[i * 3..]);
        }
        self.term.set_theme(theme);
    }

    /// 前に呼んでから変わった色（プログラムが OSC 4・10・11・12・21 で変えた、テーマを変えた、
    /// 積み重ねから戻した）。ビット 1 は 256 色の表のほかの色（[`WasmTerminal::colors`] で読む）、
    /// ビット 2 は 256 色の表（[`WasmTerminal::palette`] で読む）。呼ぶと印を消す。
    pub fn colors_changed(&mut self) -> u8 {
        let changes = self.term.take_color_changes();
        u8::from(changes.colors) | (u8::from(changes.palette) << 1)
    }

    /// いまの色のうち 256 色の表のほか（21 バイト）。並びは、文字・背景・カーソルの RGB（9 バイト）、
    /// 続けて `cursor_text`・`selection_background`・`selection_foreground` を 1 つ 4 バイト
    /// （設定されていれば 1、R、G、B。動的なら 0 が 4 つ）。
    pub fn colors(&self) -> Vec<u8> {
        let c = self.term.colors();
        let mut out = Vec::with_capacity(9 + 12);
        for rgb in [c.foreground, c.background, c.cursor] {
            out.extend_from_slice(&rgb);
        }
        for opt in [
            c.cursor_text,
            c.selection_background,
            c.selection_foreground,
        ] {
            match opt {
                Some(rgb) => out.extend_from_slice(&[1, rgb[0], rgb[1], rgb[2]]),
                None => out.extend_from_slice(&[0; 4]),
            }
        }
        out
    }

    /// いまの 256 色の表の RGB（768 バイト）。作ったときと、[`WasmTerminal::colors_changed`] の
    /// ビット 2 が立ったときに読む。
    pub fn palette(&self) -> Vec<u8> {
        palette_bytes(&self.term.colors().palette)
    }
}
