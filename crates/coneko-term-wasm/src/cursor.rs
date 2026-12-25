//! カーソルと、追加のカーソル（kitty の multiple cursors protocol）。

use wasm_bindgen::prelude::*;

use crate::rows::ColorWord;
use crate::WasmTerminal;

/// カーソルの形（`cursor`・`extra_cursors` の並びの形の値）。
#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasmCursorShape {
    /// ブロック。
    Block = 0,
    /// 下線。
    Underline = 1,
    /// 縦棒。
    Bar = 2,
    /// 主のカーソルに従う（追加のカーソルだけ）。
    Main = 3,
}

#[wasm_bindgen]
impl WasmTerminal {
    /// カーソルを点滅させるかの既定（`DECSCUSR` で変わり、RIS・DECSTR などでここへ戻る）。
    pub fn set_cursor_blink(&mut self, blink: bool) {
        self.term.screen_mut().set_default_cursor_blinking(blink);
    }

    /// カーソルの状態。`[x, y, 見えるか, 点滅するか, 形]`。形は [`WasmCursorShape`] の値（`Main` は無い）。
    pub fn cursor(&self) -> Vec<u32> {
        use coneko_term::screen::CursorShape;
        let c = self.term.screen().cursor();
        vec![
            c.x as u32,
            c.y as u32,
            c.visible as u32,
            c.blinking as u32,
            match c.shape {
                CursorShape::Underline => WasmCursorShape::Underline,
                CursorShape::Bar => WasmCursorShape::Bar,
                _ => WasmCursorShape::Block,
            } as u32,
        ]
    }

    /// 追加のカーソル（kitty の multiple cursors protocol）。`[x, y, 形]` の並び（上の行から、
    /// 左の列の順）。形は [`WasmCursorShape`] の値。
    pub fn extra_cursors(&self) -> Vec<u32> {
        use coneko_term::screen::ExtraCursorShape;
        let mut v = Vec::new();
        for (x, y, shape) in self.term.screen().extra_cursors.iter() {
            v.push(x as u32);
            v.push(y as u32);
            v.push(match shape {
                ExtraCursorShape::Block => WasmCursorShape::Block,
                ExtraCursorShape::Underline => WasmCursorShape::Underline,
                ExtraCursorShape::Bar => WasmCursorShape::Bar,
                _ => WasmCursorShape::Main,
            } as u32);
        }
        v
    }

    /// 追加のカーソルの色の組 `[字の色, カーソルの色]`。色の語は、セルの色と同じ書き方
    /// （上位 8 ビットが種類 [`WasmColorKind`](crate::WasmColorKind)。`Default` は主のカーソルと同じ、
    /// `Special` は反転）。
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
