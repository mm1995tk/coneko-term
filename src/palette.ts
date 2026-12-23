import { WasmColorKind } from "./wasm/coneko_term_wasm.js";

/** 色の語（`RowView.cells` の色の並び）から作る、描画に使う色の表。`createPalette` で作る。 */
export interface Palette {
  /** パレットの 0〜255 番の CSS の色。 */
  readonly ansi: readonly string[];
  readonly foreground: string;
  readonly background: string;
  readonly cursor: string;
  /** 選択範囲の色。半透明でよい（CSS の色）。 */
  readonly selection: string;
  /** ブロックカーソルの下の字の色。 */
  readonly cursorText: string;
}

/**
 * 色の表を作る。`ansi` は 256 色すべて（パレットの 0〜255 番の CSS の色。テーマの 16 色からは Rust の本体が
 * 作る）。256 個でなければ例外。`cursorText` を省いたら背景の色。
 */
export function createPalette(
  ansi: readonly string[],
  foreground: string,
  background: string,
  cursor: string,
  selection = "#ffffff4d",
  cursorText = background,
): Palette {
  if (ansi.length !== 256) {
    throw new Error(
      `coneko-term: Palette needs all 256 colors, got ${ansi.length}`,
    );
  }
  return {
    ansi: [...ansi],
    foreground,
    background,
    cursor,
    selection,
    cursorText,
  };
}

/** パレットの `index` 番の色。 */
export function paletteColor(palette: Palette, index: number): string {
  return palette.ansi[index] ?? palette.foreground;
}

/** 色の語（セルの色と追加のカーソルの色）の種類。上位 8 ビット。 */
export function colorKind(word: number): WasmColorKind {
  return (word >>> 24) as WasmColorKind;
}

/**
 * 色の語を CSS の色にする。上位 8 ビットが種類（`colorKind`）、下位 24 ビットが値。
 * `bold` のときは、パレットの 0 から 7 を明るい色（8 から 15）にする（xterm.js の既定）。
 */
export function resolveColor(
  palette: Palette,
  word: number,
  isBackground: boolean,
  bold = false,
): string {
  const kind = colorKind(word);
  const value = word & 0xff_ffff;
  if (kind === WasmColorKind.Palette) {
    return paletteColor(palette, bold && value < 8 ? value + 8 : value);
  }
  if (kind === WasmColorKind.Rgb) {
    return `#${value.toString(16).padStart(6, "0")}`;
  }
  return isBackground ? palette.background : palette.foreground;
}
