//! カーソルと、追加のカーソル（kitty の multiple cursors protocol）。

use wasm_bindgen::prelude::*;

use crate::rows::ColorWord;
use crate::WasmTerminal;

#[wasm_bindgen]
impl WasmTerminal {
    /// カーソルを点滅させるか（`DECSCUSR` で変わる）。
    pub fn set_cursor_blink(&mut self, blink: bool) {
        self.term.screen_mut().cursor_blinking = blink;
    }

    /// カーソルの状態。`[x, y, 見えるか, 点滅するか, 形（0 ブロック 1 下線 2 縦棒）]`。
    pub fn cursor(&self) -> Vec<u32> {
        use coneko_term::screen::CursorShape;
        let c = self.term.screen().cursor();
        vec![
            c.x as u32,
            c.y as u32,
            c.visible as u32,
            c.blinking as u32,
            match c.shape {
                CursorShape::Underline => 1,
                CursorShape::Bar => 2,
                _ => 0,
            },
        ]
    }

    /// 追加のカーソル（kitty の multiple cursors protocol）。`[x, y, 形]` の並び（上の行から、
    /// 左の列の順）。形は 0 ブロック 1 下線 2 縦棒 3 主のカーソルに従う。
    pub fn extra_cursors(&self) -> Vec<u32> {
        use coneko_term::screen::ExtraCursorShape;
        let mut v = Vec::new();
        for (x, y, shape) in self.term.screen().extra_cursors.iter() {
            v.push(x as u32);
            v.push(y as u32);
            v.push(match shape {
                ExtraCursorShape::Block => 0,
                ExtraCursorShape::Underline => 1,
                ExtraCursorShape::Bar => 2,
                _ => 3,
            });
        }
        v
    }

    /// 追加のカーソルの色の組 `[字の色, カーソルの色]`。色の語は、セルの色と同じ書き方
    /// （上位 8 ビットが種類: 0 主のカーソルと同じ、1 パレット、2 RGB、3 反転）。
    pub fn extra_cursor_colors(&self) -> Vec<u32> {
        use coneko_term::screen::ExtraCursorColor;
        let word = |c: ExtraCursorColor| {
            match c {
                ExtraCursorColor::Special => ColorWord::Special,
                ExtraCursorColor::Rgb(r, g, b) => ColorWord::Rgb(r, g, b),
                ExtraCursorColor::Indexed(i) => ColorWord::Palette(i),
                _ => ColorWord::Default,
            }
            .encode()
        };
        let c = &self.term.screen().extra_cursors;
        vec![word(c.text_color), word(c.cursor_color)]
    }
}
