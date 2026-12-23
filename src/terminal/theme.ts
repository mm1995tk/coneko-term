import type { WasmTerminal } from "../wasm/coneko_term_wasm.js";
import {
  ANSI_NAMES,
  DEFAULT_THEME,
  paletteFromBytes,
  parseColor,
  rgbHex,
} from "../color.js";
import { createPalette, type Palette } from "../renderer/palette.js";
import { DEFAULT_SELECTION, parseSelectionColor } from "./selection.js";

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
 * プログラムが変えた色を本体から読む。`changed` は `colors_changed` の印（ビット 1: 256 色の表のほかの色、
 * ビット 2: 256 色の表）。選択範囲の背景は、字が見えるように設定済みの色と同じ透明度（`4d`）にする。
 */
export function changedColors(
  core: WasmTerminal,
  colors: Colors,
  changed: number,
): Colors {
  let next = colors;
  if (changed & 1) {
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
  if (changed & 2) next = { ...next, table: paletteFromBytes(core.palette()) };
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
