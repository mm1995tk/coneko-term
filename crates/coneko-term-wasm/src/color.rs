//! 色。テーマの設定と、いまの色・256 色の表の読み出し。

use coneko_term::color::{Rgb, Theme};
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

/// `colors_changed` のビット。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmColorChange {
    /// 256 色の表のほかの色（[`WasmTerminal::colors`] で読む）。
    Colors = 1,
    /// 256 色の表（[`WasmTerminal::palette`] で読む）。
    Palette = 2,
}

/// 256 色の表を RGB の並び（768 バイト）にする。
fn palette_bytes(palette: &[Rgb; 256]) -> Vec<u8> {
    palette.iter().flatten().copied().collect()
}

#[wasm_bindgen]
impl WasmTerminal {
    /// 色の問い合わせに返すテーマを変える。`foreground`・`background`・`cursor` は RGB（3 バイト）、
    /// `ansi` は 16 色ぶんの RGB（48 バイト）。長さが違えば panic する（呼ぶのは npm パッケージだけ）。
    pub fn set_theme(&mut self, foreground: &[u8], background: &[u8], cursor: &[u8], ansi: &[u8]) {
        let rgb =
            |b: &[u8]| -> Rgb { b.try_into().expect("テーマの色は RGB の 3 バイト") };
        let ansi: [Rgb; 16] = match ansi.as_chunks::<3>() {
            (colors, []) => colors.try_into().ok(),
            _ => None,
        }
        .expect("テーマの 16 色は 48 バイト");
        self.term.set_theme(Theme {
            foreground: rgb(foreground),
            background: rgb(background),
            cursor: rgb(cursor),
            ansi,
        });
    }

    /// 前に呼んでから変わった色（プログラムが OSC 4・10・11・12・21 で変えた、テーマを変えた、
    /// 積み重ねから戻した）の、[`WasmColorChange`] のビットの和。呼ぶと印を消す。
    pub fn colors_changed(&mut self) -> u8 {
        let changes = self.term.take_color_changes();
        let bit = |changed: bool, bit: WasmColorChange| if changed { bit as u8 } else { 0 };
        bit(changes.colors, WasmColorChange::Colors)
            | bit(changes.palette, WasmColorChange::Palette)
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

    /// いまの 256 色の表の RGB（768 バイト）。作ったときと、[`WasmTerminal::colors_changed`] に
    /// [`WasmColorChange::Palette`] が立ったときに読む。
    pub fn palette(&self) -> Vec<u8> {
        palette_bytes(&self.term.colors().palette)
    }
}

#[cfg(test)]
mod tests {
    use crate::WasmTerminal;

    #[test]
    fn theme_is_set() {
        let mut t = WasmTerminal::new(1, 1, 0);
        let ansi: Vec<u8> = (0..48).collect();
        t.set_theme(&[1, 2, 3], &[4, 5, 6], &[7, 8, 9], &ansi);
        assert_eq!(t.colors()[..9], [1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(t.palette()[..48], ansi[..]);
    }

    #[test]
    #[should_panic(expected = "48 バイト")]
    fn theme_needs_16_colors() {
        let mut t = WasmTerminal::new(1, 1, 0);
        t.set_theme(&[0; 3], &[0; 3], &[0; 3], &[0; 45]);
    }
}
