// テーマの色の読み方と、256 色の表。256 色の既定の色は Rust の本体（`Theme::palette_table`）が決め、
// ここは CSS の色の文字列とバイト列の変換だけをする。
import { theme_palette } from "./wasm/coneko_term_wasm.js";
import type { Theme } from "./terminal/theme.js";

/** テーマの 16 色の名前。並びはパレットの 0〜15 番。 */
export const ANSI_NAMES = [
  "black",
  "red",
  "green",
  "yellow",
  "blue",
  "magenta",
  "cyan",
  "white",
  "brightBlack",
  "brightRed",
  "brightGreen",
  "brightYellow",
  "brightBlue",
  "brightMagenta",
  "brightCyan",
  "brightWhite",
] as const;

// xterm.js 6.0.0 の既定のテーマ（Rust の本体の既定と同じ）
export const DEFAULT_THEME: Readonly<
  Required<Omit<Theme, "selectionBackground">>
> = {
  foreground: "#ffffff",
  background: "#000000",
  cursor: "#ffffff",
  black: "#2e3436",
  red: "#cc0000",
  green: "#4e9a06",
  yellow: "#c4a000",
  blue: "#3465a4",
  magenta: "#75507b",
  cyan: "#06989a",
  white: "#d3d7cf",
  brightBlack: "#555753",
  brightRed: "#ef2929",
  brightGreen: "#8ae234",
  brightYellow: "#fce94f",
  brightBlue: "#729fcf",
  brightMagenta: "#ad7fa8",
  brightCyan: "#34e2e2",
  brightWhite: "#eeeeec",
};

/** テーマの色（`#rgb` か `#rrggbb`）を RGB にする。ほかの形は例外。 */
export function parseColor(value: string): [number, number, number] {
  const m = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(value.trim());
  if (!m) {
    throw new Error(`coneko-term: unsupported color "${value}" (use #rgb or #rrggbb)`);
  }
  let h = m[1];
  if (h.length === 3) h = [...h].map((c) => c + c).join("");
  return [
    parseInt(h.slice(0, 2), 16),
    parseInt(h.slice(2, 4), 16),
    parseInt(h.slice(4, 6), 16),
  ];
}

/** `bytes` の `offset` から 3 バイトの RGB を `#rrggbb` にする。 */
export function rgbHex(bytes: Uint8Array, offset: number): string {
  let s = "#";
  for (let i = 0; i < 3; i++) s += bytes[offset + i].toString(16).padStart(2, "0");
  return s;
}

/** 256 色の RGB（768 バイト）を `#rrggbb` の 256 個の並びにする。 */
export function paletteFromBytes(bytes: Uint8Array): string[] {
  const out: string[] = [];
  for (let i = 0; i < 256; i++) out.push(rgbHex(bytes, i * 3));
  return out;
}

/**
 * テーマの 16 色から、描画に使う 256 色の表（`Palette` に渡すもの）を作る。16〜255 番の色
 * （6x6x6 の立方体と 24 段階の灰色）は、`Terminal` と同じく WebAssembly の本体で計算する。
 * `init()` のあとに呼ぶ。
 *
 * `ansi16` はパレットの 0〜15 番の色（`#rgb` か `#rrggbb`）。省くと既定のテーマの 16 色。
 * 16 個でないとき、色の形が違うときは例外。
 */
export function themePalette(ansi16?: readonly string[]): string[] {
  const colors = ansi16 ?? ANSI_NAMES.map((n) => DEFAULT_THEME[n]);
  if (colors.length !== 16) {
    throw new Error(
      `coneko-term: themePalette needs 16 colors, got ${colors.length}`,
    );
  }
  const bytes = new Uint8Array(48);
  colors.forEach((c, i) => bytes.set(parseColor(c), i * 3));
  return paletteFromBytes(theme_palette(bytes));
}
