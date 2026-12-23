// テーマといまの色。既定の色（テーマで省いた色と 256 色の表）は Rust の本体（`Theme::default`・
// `Theme::palette_table`）が決め、ここは CSS の色の文字列とバイト列の変換と、描画に渡す色の表
// （`Palette`）を作ることをする。本体は選択範囲の既定の色を持たない（描画だけが使う）ので、それはここが決める。
import {
  WasmColorChange,
  type WasmTerminal,
} from "../wasm/coneko_term_wasm.js";
import { createPalette, type Palette } from "../palette.js";

/** 色。`#rgb` か `#rrggbb`。 */
export interface Theme {
  /** 文字の色（OSC 10 の問い合わせに返す）。 */
  foreground?: string;
  /** 背景の色（OSC 11）。 */
  background?: string;
  /** カーソルの色（OSC 12）。 */
  cursor?: string;
  /** 選択範囲の背景。`#rgb`、`#rgba`、`#rrggbb`、`#rrggbbaa`。字はこの色の下に見えるので、半透明にする。既定は `#ffffff4d`（xterm.js と同じ）。 */
  selectionBackground?: string;
  black?: string;
  red?: string;
  green?: string;
  yellow?: string;
  blue?: string;
  magenta?: string;
  cyan?: string;
  white?: string;
  brightBlack?: string;
  brightRed?: string;
  brightGreen?: string;
  brightYellow?: string;
  brightBlue?: string;
  brightMagenta?: string;
  brightCyan?: string;
  brightWhite?: string;
}

/** いまの色。テーマで決め、プログラムが OSC 4・10・11・12・21 などで変える。 */
export interface Colors {
  /** 字・背景・カーソルのいまの色。プログラムが OSC で変えた色も入る。16 色は `table` の 0〜15 番。 */
  readonly theme: BaseColors;
  /** 選択範囲の背景。 */
  readonly selection: string;
  /** `theme.selectionBackground` で決めた選択範囲の色（プログラムが OSC 21 で変える前の色）。 */
  readonly configuredSelection: string;
  /** 描画に使う 256 色の表。 */
  readonly table: string[];
  /** プログラムが OSC で決めたカーソルの下の字の色（決めていなければ `undefined`）。 */
  readonly cursorText?: string;
}

/** 字・背景・カーソルの色。 */
type BaseColors = Readonly<
  Pick<Required<Theme>, "foreground" | "background" | "cursor">
>;

/** テーマの色の名前。並びは本体に渡す順（字・背景・カーソル、続けてパレットの 0〜15 番）。 */
const THEME_NAMES = [
  "foreground",
  "background",
  "cursor",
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

/**
 * 選択範囲の色の透明度（30%）。字はこの色の下に見えるので、プログラムが OSC で決めた色にもこれを付ける。
 * xterm.js 6.0.0 の既定と同じ。
 */
const SELECTION_ALPHA = "4d";

/** 選択範囲の既定の色（白に `SELECTION_ALPHA`）。 */
const DEFAULT_SELECTION = `#ffffff${SELECTION_ALPHA}`;

/** テーマの色（`#rgb` か `#rrggbb`）を RGB にする。ほかの形は例外。 */
function parseColor(value: string): [number, number, number] {
  const m = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(value.trim());
  if (!m) {
    throw new Error(
      `coneko-term: unsupported color "${value}" (use #rgb or #rrggbb)`,
    );
  }
  let h = m[1];
  if (h.length === 3) h = [...h].map((c) => c + c).join("");
  return [
    parseInt(h.slice(0, 2), 16),
    parseInt(h.slice(2, 4), 16),
    parseInt(h.slice(4, 6), 16),
  ];
}

/** テーマの `selectionBackground` を確かめる。使えない形なら投げる。 */
function parseSelectionColor(value: string): string {
  const v = value.trim();
  if (!/^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(v)) {
    throw new Error(
      `coneko-term: unsupported selectionBackground "${value}" (use #rgb, #rgba, #rrggbb or #rrggbbaa)`,
    );
  }
  return v;
}

/** `bytes` の `offset` から 3 バイトの RGB を `#rrggbb` にする。 */
function rgbHex(bytes: Uint8Array, offset: number): string {
  let s = "#";
  for (let i = 0; i < 3; i++) {
    s += bytes[offset + i].toString(16).padStart(2, "0");
  }
  return s;
}

/** 本体の `colors()` の先頭 9 バイト（字・背景・カーソルの RGB）を読む。 */
function baseColorsFromBytes(bytes: Uint8Array): BaseColors {
  return {
    foreground: rgbHex(bytes, 0),
    background: rgbHex(bytes, 3),
    cursor: rgbHex(bytes, 6),
  };
}

/** 256 色の RGB（768 バイト）を `#rrggbb` の 256 個の並びにする。 */
function paletteFromBytes(bytes: Uint8Array): string[] {
  const out: string[] = [];
  for (let i = 0; i < 256; i++) out.push(rgbHex(bytes, i * 3));
  return out;
}

/** テーマを本体に渡し、その色を返す。省いた色は本体の既定の色になる。 */
export function themeColors(core: WasmTerminal, theme: Theme): Colors {
  const selection =
    theme.selectionBackground === undefined
      ? DEFAULT_SELECTION
      : parseSelectionColor(theme.selectionBackground);
  // 1 色 4 バイト（決めるなら 1、R、G、B。省くなら 0 が 4 つ）
  const bytes = new Uint8Array(THEME_NAMES.length * 4);
  THEME_NAMES.forEach((name, i) => {
    const value = theme[name];
    if (value !== undefined) bytes.set([1, ...parseColor(value)], i * 4);
  });
  core.set_theme(bytes);
  // 256 色の表は本体がテーマから作る。テーマの設定は描画の色にもう入っているので、「色が変わった」印は消す
  const base = baseColorsFromBytes(core.colors());
  const table = paletteFromBytes(core.palette());
  core.colors_changed();
  return { theme: base, selection, configuredSelection: selection, table };
}

/**
 * プログラムが変えた色を本体から読む。`changed` は `colors_changed` の印（`WasmColorChange` のビットの和）。
 * 選択範囲の背景は、字が見えるように `SELECTION_ALPHA` の透明度にする。
 */
export function changedColors(
  core: WasmTerminal,
  colors: Colors,
  changed: number,
): Colors {
  let next = colors;
  if (changed & WasmColorChange.Colors) {
    const b = core.colors();
    next = {
      ...next,
      theme: baseColorsFromBytes(b),
      selection:
        b[13] === 1
          ? `${rgbHex(b, 14)}${SELECTION_ALPHA}`
          : next.configuredSelection,
      cursorText: b[9] === 1 ? rgbHex(b, 10) : undefined,
    };
  }
  if (changed & WasmColorChange.Palette) {
    next = { ...next, table: paletteFromBytes(core.palette()) };
  }
  return next;
}

/** 描画に渡す色の表。 */
export function paletteOf(colors: Colors): Palette {
  const t = colors.theme;
  return createPalette(
    colors.table,
    t.foreground,
    t.background,
    t.cursor,
    colors.selection,
    colors.cursorText ?? t.background,
  );
}
