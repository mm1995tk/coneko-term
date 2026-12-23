// テーマといまの色。256 色の既定の色は Rust の本体（`Theme::palette_table`）が決め、ここは CSS の色の
// 文字列とバイト列の変換と、描画に渡す色の表（`Palette`）を作ることをする。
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
  /** 字・背景・カーソルの色と 16 色。プログラムが OSC で変えた字・背景・カーソルの色も入る。 */
  readonly theme: Readonly<Required<Omit<Theme, "selectionBackground">>>;
  /** 選択範囲の背景。 */
  readonly selection: string;
  /** `theme.selectionBackground` で決めた選択範囲の色（プログラムが OSC 21 で変える前の色）。 */
  readonly configuredSelection: string;
  /** 描画に使う 256 色の表。 */
  readonly table: string[];
  /** プログラムが OSC で決めたカーソルの下の字の色（決めていなければ `undefined`）。 */
  readonly cursorText?: string;
}

/** テーマの 16 色の名前。並びはパレットの 0〜15 番。 */
const ANSI_NAMES = [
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
const DEFAULT_THEME: Readonly<Required<Omit<Theme, "selectionBackground">>> = {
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

/** xterm.js 6.0.0 の選択範囲の既定の色（白の 30%）。 */
const DEFAULT_SELECTION = "#ffffff4d";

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

/** 256 色の RGB（768 バイト）を `#rrggbb` の 256 個の並びにする。 */
function paletteFromBytes(bytes: Uint8Array): string[] {
  const out: string[] = [];
  for (let i = 0; i < 256; i++) out.push(rgbHex(bytes, i * 3));
  return out;
}

/** テーマを本体に渡し、その色を返す。 */
export function themeColors(core: WasmTerminal, theme: Theme): Colors {
  const selection =
    theme.selectionBackground === undefined
      ? DEFAULT_SELECTION
      : parseSelectionColor(theme.selectionBackground);
  const t = { ...DEFAULT_THEME, ...stripUndefined(theme) };
  const ansi = new Uint8Array(48);
  ANSI_NAMES.forEach((name, i) => ansi.set(parseColor(t[name]), i * 3));
  core.set_theme(
    Uint8Array.from(parseColor(t.foreground)),
    Uint8Array.from(parseColor(t.background)),
    Uint8Array.from(parseColor(t.cursor)),
    ansi,
  );
  // 256 色の表は本体がテーマから作る。テーマの設定は描画の色にもう入っているので、「色が変わった」印は消す
  const table = paletteFromBytes(core.palette());
  core.colors_changed();
  return { theme: t, selection, configuredSelection: selection, table };
}

/**
 * プログラムが変えた色を本体から読む。`changed` は `colors_changed` の印（`WasmColorChange` のビットの和）。
 * 選択範囲の背景は、字が見えるように設定済みの色と同じ透明度（`4d`）にする。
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
      theme: {
        ...next.theme,
        foreground: rgbHex(b, 0),
        background: rgbHex(b, 3),
        cursor: rgbHex(b, 6),
      },
      selection: b[13] === 1 ? `${rgbHex(b, 14)}4d` : next.configuredSelection,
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

function stripUndefined<T extends object>(o: T): Partial<T> {
  return Object.fromEntries(
    Object.entries(o).filter(([, v]) => v !== undefined),
  ) as Partial<T>;
}
