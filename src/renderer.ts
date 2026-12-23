import {
  CELL_STRIDE,
  CLUSTER_FLAG,
  type RowView,
  type SizedInfo,
} from "./terminal/rows.js";
import {
  Z_UNDER_BACKGROUND,
  browserImageDecoder,
  createImageCache,
  disposeImageCache,
  getImage,
  imageVersion,
  parsePlacements,
  syncImageCache,
  tickImage,
  type DrawableImage,
  type ImageCache,
  type ImageDecoder,
  type ImageLimits,
  type ImagePlacement,
  type ImageSource,
} from "./images.js";
import { resolveColor, type Palette } from "./renderer/palette.js";

/** カーソルが点滅する間隔（ミリ秒）。xterm.js 6.0.0 と同じ。 */
const BLINK_MS = 600;

/** `fit` の計算に使う値。長さはすべて CSS ピクセル。 */
export interface FitInput {
  /** 欄の中身の幅（padding を引いたもの）。 */
  width: number;
  /** 欄の中身の高さ（padding を引いたもの）。 */
  height: number;
  /** セルの幅。 */
  cellWidth: number;
  /** セルの高さ。 */
  cellHeight: number;
  /** スクロールバーの幅。`scrollback` が 0 なら 0。 */
  scrollbarWidth: number;
}

/**
 * 欄の大きさから列と行の数を出す。xterm.js 6.0.0 の FitAddon（`proposeDimensions`）と同じ式:
 * 幅からスクロールバーの幅を引いてセルの幅で割り、切り捨てる。列は 2 以上、行は 1 以上。
 * セルの大きさが分からない（0 以下）、または欄が見えていない（幅か高さが 0 以下）ときは
 * `undefined`。
 */
export function proposeDimensions(
  input: FitInput,
): { cols: number; rows: number } | undefined {
  const { width, height, cellWidth, cellHeight, scrollbarWidth } = input;
  if (!(cellWidth > 0) || !(cellHeight > 0)) return undefined;
  if (!(width > 0) || !(height > 0)) return undefined;
  return {
    cols: Math.max(2, Math.floor((width - scrollbarWidth) / cellWidth)),
    rows: Math.max(1, Math.floor(height / cellHeight)),
  };
}

/** ASCII の印字できる字（0x20〜0x7e）。 */
const PRINTABLE_ASCII = Array.from({ length: 0x7f - 0x20 }, (_, i) =>
  String.fromCharCode(0x20 + i),
);

/**
 * セルの幅を決めるための字の幅（デバイスピクセル）。ASCII の印字できる字（0x20〜0x7e）の
 * 送り幅のうち、いちばん広いもの。kitty の `calc_cell_width`（kitty/freetype.c）と
 * `cell_metrics`（kitty/core_text.m）と同じ字の範囲にそろえている。kitty は 0x7f まで
 * 回すが、0x7f（DEL）には字が無く、kitty は字の無いものを飛ばす。Canvas では字の有無を
 * 判定できず、無い字は別のフォントで測られてしまうので、ここでは 0x7e で止める。
 */
export function widestAsciiAdvance(advance: (text: string) => number): number {
  // 測れない字（NaN）は飛ばす
  return Math.max(0, ...PRINTABLE_ASCII.map(advance).filter(Number.isFinite));
}

/**
 * セルの幅（デバイスピクセル）。字の幅の実測値を切り上げる。丸めると、たとえば
 * 13.2px が 13px になって字が詰まる。kitty も字の送り幅を切り上げて整数のセル幅にする。
 * 実測できないとき（0 や NaN）は文字の大きさの 0.6 倍。
 */
export function cellWidthFor(measured: number, fontSize: number): number {
  const w = Math.ceil(measured - 1e-6) || Math.round(fontSize * 0.6);
  return Math.max(1, w);
}

/**
 * 欄の左上（`at`、CSS ピクセル）が画面の点（デバイスピクセル）の途中にあるとき、canvas を次の点の境目まで
 * 右か下へずらす量（CSS ピクセル。0 以上、点 1 つ未満）。canvas は点 1 つに 1 つずつ描くので、
 * 点の途中に置くと WebKit が引き伸ばして貼り、全体がぼやける。並べた欄は割合で置くので、右や下の欄はよくずれる。
 */
export function pixelSnapOffset(at: number, dpr: number): number {
  if (!Number.isFinite(at) || !(dpr > 0)) return 0;
  const device = at * dpr;
  const shift = Math.ceil(device - 1e-3) - device;
  return shift > 1e-3 ? shift / dpr : 0;
}

/**
 * 2 セル以上を使う字（日本語など）を描く倍率の上限。等幅フォントのセル 2 つは字の大きさの
 * 約 1.2 倍の幅になるが、日本語の字は字の大きさと同じ幅しかなく、そのまま置くと隙間が目立つ。
 * 1.2 倍まで大きくすると英数字より字が大きく見え、行の上下も詰まるので、1.08 倍にとどめる（#131）。
 */
export const WIDE_GLYPH_SCALE = 1.08;

/**
 * 2 セル以上を使う字の倍率。`natural` は字の大きさのままの幅、`span` は使うセルの幅。
 * {@link WIDE_GLYPH_SCALE} 倍にするが、セルの幅を超えるなら収まる倍率まで下げる（1 倍より小さくはしない）。
 */
export function wideGlyphScale(natural: number, span: number): number {
  if (!(natural > 0)) return 1;
  return Math.max(1, Math.min(WIDE_GLYPH_SCALE, span / natural));
}

/** 字の中ほどの高さ（ベースラインからの、字の大きさに対する比）。大きくした字は、ここが動かないよう下げる。 */
const GLYPH_MIDDLE = 0.38;

/** 描画が読むカーソルの状態。 */
interface RenderCursor {
  x: number;
  y: number;
  visible: boolean;
  blinking: boolean;
  shape: "block" | "underline" | "bar";
}

/** 描画が `Terminal` から読むもの。画像を描くには、`ImageSource` の 3 つと `readPlacements` も要る。 */
export interface RenderSource extends Partial<ImageSource> {
  /** 列の数。 */
  cols(): number;
  /** 行の数。 */
  rows(): number;
  /** スクロールバックの行数。 */
  scrollbackLength(): number;
  /** カーソルの状態。 */
  cursor(): RenderCursor;
  /** フォーカスがあるか。 */
  isFocused(): boolean;
  /** 画面の一番下から何行さかのぼって見ているか。 */
  viewportOffset(): number;
  /** 変わった行を返し、印を消す。 */
  takeDirtyRows(): number[];
  /** 表示位置を考えた、いま見えている `y` 行目の選択範囲 `[開始の列, 終わりの列)`。選択が無ければ `undefined`。 */
  selectionSpan?(y: number): [number, number] | undefined;
  /** いま見えている `y` 行目の URL の区間 `[開始の列, 終わりの列)`。波線を引く。 */
  urlSpans?(y: number): [number, number][];
  /**
   * 表示位置を考えた、いま見えている `y` 行目。返す `RowView` は、次に行を読む呼び出し
   * （`readViewportRow` のほか、`urlSpans` なども内部で行を読む）までしか正しくない。
   * 行を取ってから別の呼び出しをはさむ処理は、先にその呼び出しを済ませること。
   */
  readViewportRow(y: number): RowView;
  /** 画像の配置の並び（`WasmTerminal.placements` と同じ）。 */
  readPlacements?(): ArrayLike<number>;
  /** 追加のカーソルの `[x, y, 形]` の並び（`WasmTerminal.extra_cursors` と同じ）。 */
  readExtraCursors?(): ArrayLike<number>;
  /** 追加のカーソルの色の語 `[字の色, カーソルの色]`（`WasmTerminal.extra_cursor_colors` と同じ）。 */
  readExtraCursorColors?(): ArrayLike<number>;
}

/** 描画の設定。 */
export interface RenderOptions {
  /** CSS の `font-family`。 */
  fontFamily: string;
  /** CSS ピクセル。 */
  fontSize: number;
  /** 字の高さに掛ける倍率。 */
  lineHeight: number;
  /** 色の表。 */
  palette: Palette;
}

/** `CanvasRenderer` が使う Canvas 2D の道具。テストでは入れ替える。 */
export interface RenderEnv {
  /** 画面の `devicePixelRatio`。 */
  devicePixelRatio(): number;
  /** 次のフレームで `cb` を呼ぶよう頼む（`requestAnimationFrame`）。 */
  requestFrame(cb: () => void): number;
  /** `requestFrame` を取り消す。 */
  cancelFrame(id: number): void;
  /** 画像を読み解く道具。省くとブラウザーの機能を使う。 */
  imageDecoder?: ImageDecoder;
  /** 読み解いた画像の画素に使うメモリの上限。省いたものは `DEFAULT_IMAGE_LIMITS` の値。 */
  imageLimits?: Partial<ImageLimits>;
  /** いまの時刻（ミリ秒）。アニメーションのコマを進めるのに使う。省くと `performance.now()`。 */
  now?(): number;
}

/** ブラウザーの `devicePixelRatio` と `requestAnimationFrame` を使う、既定の `RenderEnv`。 */
export const browserEnv: RenderEnv = {
  devicePixelRatio: () => globalThis.devicePixelRatio || 1,
  requestFrame: (cb) => requestAnimationFrame(cb),
  cancelFrame: (id) => cancelAnimationFrame(id),
};

/** 描く画像と、その読み解き済みの中身。 */
interface PlacedBitmap {
  p: ImagePlacement;
  image: DrawableImage;
}

/** 画像を重ねる層。背景色の下、字の下（背景色の上）、字の上。 */
interface ImageLayers {
  under: PlacedBitmap[];
  below: PlacedBitmap[];
  above: PlacedBitmap[];
}

/** セルの大きさ。単位は CSS ピクセル。 */
export interface CellSize {
  width: number;
  height: number;
}

/** カーソルの形。 */
type CursorShape = RenderCursor["shape"];

/** 追加のカーソル 1 つ（列と、`WasmTerminal.extra_cursors` の形の番号）。 */
interface ExtraCursor {
  x: number;
  shape: number;
}

/** 追加のカーソルの形（主のカーソルに従うものは、いまの主の形 `main` にする）。 */
function extraShape(shape: number, main: CursorShape): CursorShape {
  return (["block", "underline", "bar"] as const)[shape] ?? main;
}

/**
 * 追加のカーソルのブロックの、字の色と背景色。`fg`・`bg` はそのセルの色、`extraColors` は追加のカーソルの
 * 色の語 `[字の色, カーソルの色]`。
 */
function extraBlockColors(
  palette: Palette,
  extraColors: ArrayLike<number>,
  fg: string,
  bg: string,
): [string, string] {
  const textWord = extraColors[0];
  const cursorWord = extraColors[1];
  const cursorKind = cursorWord >>> 24;
  const textKind = textWord >>> 24;
  // カーソルの色が反転のときは、字の色の指定を使わない
  if (cursorKind === 3) return [bg, fg];
  const cursorBg =
    cursorKind === 0 ? palette.cursor : resolveColor(palette, cursorWord, true);
  let text = palette.cursorText;
  if (textKind === 3) text = bg;
  else if (textKind !== 0) text = resolveColor(palette, textWord, false);
  return [text, cursorBg];
}

/**
 * 行のセルごとの前景色・背景色・属性を決める（反転を適用し、太字なら明るい色にする）。
 * `blockX` 列は、ブロックカーソルの色にする（なければ -1）。`extraBlocks` の列は、
 * 追加のカーソルのブロックの色（`extraColors` の色の語で決める）にする。
 */
function resolveRowColors(
  palette: Palette,
  extraColors: ArrayLike<number>,
  cells: Uint32Array,
  n: number,
  blockX: number,
  extraBlocks: ReadonlySet<number> = new Set(),
): { fg: string; bg: string; flags: number }[] {
  const colors: { fg: string; bg: string; flags: number }[] = new Array(n);
  for (let x = 0; x < n; x++) {
    const o = x * CELL_STRIDE;
    const flags = cells[o + 4];
    let fg = resolveColor(palette, cells[o + 2], false, (flags & 1) !== 0);
    let bg = resolveColor(palette, cells[o + 3], true);
    if (flags & 16) [fg, bg] = [bg, fg];
    if (x === blockX) {
      bg = palette.cursor;
      fg = palette.cursorText;
    } else if (extraBlocks.has(x)) {
      [fg, bg] = extraBlockColors(palette, extraColors, fg, bg);
    }
    colors[x] = { fg, bg, flags };
  }
  return colors;
}

/** 追加のカーソルを、いま見える行ごとに集める。さかのぼって見ているときは出さない。 */
function collectExtraCursors(
  src: RenderSource,
  offset: number,
): Map<number, ExtraCursor[]> {
  const extra = new Map<number, ExtraCursor[]>();
  const flat = offset === 0 ? src.readExtraCursors?.() : undefined;
  if (!flat) return extra;
  for (let i = 0; i + 2 < flat.length; i += 3) {
    const x = flat[i];
    const y = flat[i + 1];
    if (x >= src.cols() || y >= src.rows()) continue;
    const list = extra.get(y);
    if (list) list.push({ x, shape: flat[i + 2] });
    else extra.set(y, [{ x, shape: flat[i + 2] }]);
  }
  return extra;
}

/** `createCanvasRenderer` が作った描画。 */
export interface CanvasRenderer {
  /** 描いている canvas。 */
  readonly canvas: HTMLCanvasElement;
  /** セルの大きさ（CSS ピクセル）。 */
  cellSize(): CellSize;
  /** デバイスピクセルでのセルの大きさ。 */
  deviceCellSize(): CellSize;
  /** セルの大きさが変わった（フォントの読み込みや `devicePixelRatio` の変化のあと）。 */
  onCellSizeChange(listener: (size: CellSize) => void): { dispose(): void };
  /** 設定を入れ替えて測り直す。 */
  setOptions(options: RenderOptions): void;
  /**
   * 字の幅と高さを測る。フォントを読み終える前に測ると代わりのフォントの値になるので、
   * 読み終えたら呼び直す（`Terminal.open` がそうする）。
   */
  measure(): void;
  /**
   * 列と行の数が変わった。canvas は大きさを変えた瞬間に中身が消えるので、
   * 次のフレームを待たずに、ここで全部を描き直す（待つと、空の canvas が 1 フレーム見えて点滅する）。
   */
  resize(): void;
  /** 全部を描き直す。 */
  invalidate(): void;
  /** 行 `ys`（見えている画面の行番号）を次のフレームで描き直す。 */
  invalidateRows(ys: Iterable<number>): void;
  /** 次のフレームで描く。何回呼んでも 1 回にまとめる。 */
  requestRender(): void;
  /** 画面に何か起きた（書き込みなど）。カーソルの点滅を最初に戻して描く。 */
  touch(): void;
  /** いま描く。通常は `requestRender` で足りる。 */
  render(): void;
  /** 後始末。 */
  dispose(): void;
}

/**
 * Canvas 2D でターミナルの画面を描く。
 *
 * - 座標はすべてデバイスピクセルの整数で扱い、canvas の実際の大きさを
 *   `devicePixelRatio` 倍にする。にじまない。
 * - 描くのは `requestAnimationFrame` でまとめる。変わった行（と、カーソルが動いた行）だけを描く。
 *   表示位置が動いたり、大きさ・フォント・色が変わったときは全部を描く。
 */
export function createCanvasRenderer(
  canvas: HTMLCanvasElement,
  source: RenderSource,
  initialOptions: RenderOptions,
  env: RenderEnv = browserEnv,
): CanvasRenderer {
  // alpha: false の canvas は、macOS の WebKit で字が太く描かれる（見立て。実機では未確認）。背景は行ごとに
  // 不透明に塗るので、透明を許す canvas でも背景の見た目は変わらない。
  const context = canvas.getContext("2d");
  if (!context) throw new Error("coneko-term: canvas 2d context is unavailable");
  const ctx: CanvasRenderingContext2D = context;
  let options = initialOptions;
  let dpr = 1;
  /** デバイスピクセルでのセルの大きさ。 */
  let cellW = 1;
  let cellH = 1;
  /** セルの上端から、ベースラインまでの距離（デバイスピクセル）。 */
  let baseline = 1;
  /** 2 セル以上の字の、字の大きさのままの幅（キーは font と字）。`measure` で空にする。 */
  const advances = new Map<string, number>();
  let descent = 0;
  let frame: number | undefined;
  let needsFull = true;
  const extraRows = new Set<number>();
  let lastCursor: { x: number; y: number } | undefined;
  /** いま描く追加のカーソル。行ごと。 */
  let extra = new Map<number, ExtraCursor[]>();
  /** 追加のカーソルの色の語 `[字の色, カーソルの色]`。 */
  let extraColors: ArrayLike<number> = [0, 0];
  /** 直前の描画で追加のカーソルがあった行。消えたときに描き直す。 */
  let lastExtraRows = new Set<number>();
  let blinkOn = true;
  let blinkTimer: ReturnType<typeof setInterval> | undefined;
  let disposed = false;
  const cellSizeListeners = new Set<(size: CellSize) => void>();
  /** 直前の描画で、スクロールバックを見ていたか。 */
  let lastOffset = 0;
  let imageCache: ImageCache | undefined;
  /** 今のフレームで描く画像（読み解き済みのもの）。層ごと、`z` と ID の順。 */
  let layers: ImageLayers = { under: [], below: [], above: [] };
  /** 直前のフレームで描いた画像の印。変わったら全部を描き直す。 */
  let lastImageKey = "";
  /** 直前のフレームで、回している画像があったか（あれば次のフレームも描く）。 */
  let animating = false;

  const cellSize = (): CellSize => ({ width: cellW / dpr, height: cellH / dpr });

  const font = (bold: boolean, italic: boolean, scale = 1): string => {
    const { fontFamily, fontSize } = options;
    return `${italic ? "italic " : ""}${bold ? "bold " : ""}${fontSize * dpr * scale}px ${fontFamily}`;
  };

  const lineThickness = (): number => Math.max(1, Math.round(dpr));

  const measure = (): void => {
    advances.clear();
    const previousDpr = dpr;
    dpr = env.devicePixelRatio();
    const size = options.fontSize * dpr;
    ctx.font = font(false, false);
    ctx.textBaseline = "alphabetic";
    const m = ctx.measureText("Mg");
    const width = cellWidthFor(
      widestAsciiAdvance((text) => ctx.measureText(text).width),
      size,
    );
    const ascent = m.fontBoundingBoxAscent ?? m.actualBoundingBoxAscent ?? size * 0.8;
    const fontDescent = m.fontBoundingBoxDescent ?? m.actualBoundingBoxDescent ?? size * 0.2;
    const charH = Math.max(1, Math.ceil(ascent + fontDescent));
    const height = Math.max(1, Math.floor(charH * options.lineHeight));
    const changed = previousDpr !== dpr || width !== cellW || height !== cellH;
    cellW = width;
    cellH = height;
    descent = Math.ceil(fontDescent);
    // 字の高さより行が高いぶんは、上下に半分ずつ余白にする
    baseline = Math.floor((height - charH) / 2) + Math.ceil(ascent);
    applySize();
    needsFull = true;
    requestRender();
    if (changed) {
      const size = cellSize();
      for (const l of [...cellSizeListeners]) l(size);
    }
  };

  /** 列と行の数に合わせて canvas の大きさを決める。 */
  const applySize = (): void => {
    const w = source.cols() * cellW;
    const h = source.rows() * cellH;
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
    canvas.style.width = `${w / dpr}px`;
    canvas.style.height = `${h / dpr}px`;
    // canvas の大きさを変えると、2D の状態（font など）が初期に戻る
    ctx.textBaseline = "alphabetic";
  };

  const invalidate = (): void => {
    needsFull = true;
    requestRender();
  };

  const requestRender = (): void => {
    if (frame !== undefined || disposed) return;
    frame = env.requestFrame(() => {
      frame = undefined;
      render();
    });
  };

  const stopBlink = (): void => {
    if (blinkTimer !== undefined) clearInterval(blinkTimer);
    blinkTimer = undefined;
  };

  const restartBlink = (): void => {
    stopBlink();
    blinkTimer = setInterval(() => {
      blinkOn = !blinkOn;
      requestRender();
    }, BLINK_MS);
  };

  const updateBlink = (): void => {
    const cursor = source.cursor();
    const focused = source.isFocused();
    // 追加のカーソルは、主のカーソルが見えなくても、同じ点滅に従う
    const want = cursor.blinking && (cursor.visible || extra.size > 0) && focused;
    if (want && blinkTimer === undefined) restartBlink();
    if (!want && blinkTimer !== undefined) {
      stopBlink();
      blinkOn = true;
    }
  };

  const render = (): void => {
    if (disposed) return;
    const src = source;
    const dirty = src.takeDirtyRows();
    const offset = src.viewportOffset();
    extraColors = src.readExtraCursorColors?.() ?? [0, 0];
    extra = collectExtraCursors(src, offset);
    updateBlink();
    const cursor = src.cursor();
    const showCursor = cursor.visible && offset === 0;
    const rows = new Set<number>();
    let full = needsFull || offset !== lastOffset;
    // 画像の置き場所や中身が変わったら、全部を描き直す
    animating = false;
    if (collectImages(offset)) full = true;
    // 過去の行を見ているときは、書き込みでずれる行を全部描き直す
    if (offset > 0 && dirty.length > 0) full = true;
    if (!full) {
      for (const y of dirty) rows.add(y);
      for (const y of extraRows) rows.add(y);
      if (lastCursor) rows.add(lastCursor.y);
      if (showCursor || lastCursor) rows.add(cursor.y);
      // 追加のカーソルは、点滅と主の形に従うので、いる行を毎回描く
      for (const y of extra.keys()) rows.add(y);
      for (const y of lastExtraRows) rows.add(y);
    }
    extraRows.clear();
    needsFull = false;
    lastOffset = offset;
    lastCursor = showCursor ? { x: cursor.x, y: cursor.y } : undefined;
    lastExtraRows = new Set(extra.keys());
    if (full) {
      for (let y = 0; y < src.rows(); y++) drawRow(y, offset);
    } else {
      for (const y of [...rows].sort((a, b) => a - b)) {
        if (y < src.rows()) drawRow(y, offset);
      }
    }
    // アニメーションを回している間は、止まるまで毎フレーム時刻を確かめる
    if (animating) requestRender();
  };

  /**
   * 見えている画像の配置を集めて層に分ける。前のフレームから変わったら `true`。
   * 読み解きが終わっていない画像は、終わるまで描かない（終わったら描き直す）。
   */
  const collectImages = (offset: number): boolean => {
    const src = source;
    const flat = src.readPlacements?.();
    const next: ImageLayers = { under: [], below: [], above: [] };
    let key = "";
    if (flat && flat.length > 0) {
      const cache = (imageCache ??= createImageCache(
        src as ImageSource,
        env.imageDecoder ?? browserImageDecoder,
        () => invalidate(),
        env.imageLimits,
      ));
      syncImageCache(cache);
      const placed = parsePlacements(flat)
        .filter((p) => p.row + offset < src.rows() && p.row + offset + p.rows > 0)
        .sort((a, b) => a.z - b.z || a.imageId - b.imageId);
      const ticked = new Set<number>();
      const now = (env.now ?? (() => performance.now()))();
      for (const p of placed) {
        if (!ticked.has(p.imageId)) {
          ticked.add(p.imageId);
          if (tickImage(cache, p.imageId, now)) animating = true;
        }
        const image = getImage(cache, p.imageId);
        if (!image) continue;
        const layer =
          p.z < Z_UNDER_BACKGROUND ? next.under : p.z < 0 ? next.below : next.above;
        layer.push({ p, image });
        key += `${p.imageId}:${p.row}:${p.col}:${p.srcX}:${p.srcY}:${p.srcW}:${p.srcH}:${p.offsetX}:${p.offsetY}:${p.cols}:${p.rows}:${p.z}:${p.native}:${p.destW}:${p.destH}@${imageVersion(cache, p.imageId)};`;
      }
    } else if (imageCache) {
      syncImageCache(imageCache);
    }
    layers = next;
    const changed = key !== lastImageKey;
    lastImageKey = key;
    return changed;
  };

  /** 行 `y` にかかる画像を、`top` から始まる 1 行ぶんだけ描く。 */
  const drawImages = (list: PlacedBitmap[], y: number, offset: number): void => {
    if (list.length === 0) return;
    const top = y * cellH;
    const bottom = top + cellH;
    const limit = source.cols() * cellW;
    ctx.globalAlpha = 1;
    for (const { p, image } of list) {
      const srcX = p.srcX;
      const srcY = p.srcY;
      const srcW = p.srcW > 0 ? p.srcW : image.width - srcX;
      const srcH = p.srcH > 0 ? p.srcH : image.height - srcY;
      if (srcW <= 0 || srcH <= 0) continue;
      // 隣の行と継ぎ目が出ないよう、置く場所は整数のデバイスピクセルにする
      const dx = Math.round(p.col * cellW + p.offsetX);
      const dy = Math.round((p.row + offset) * cellH + p.offsetY);
      const dw = Math.round(p.destW > 0 ? p.destW : p.native ? srcW : p.cols * cellW);
      const dh = Math.round(p.destH > 0 ? p.destH : p.native ? srcH : p.rows * cellH);
      if (dw <= 0 || dh <= 0) continue;
      const x0 = Math.max(dx, 0);
      const x1 = Math.min(dx + dw, limit);
      const y0 = Math.max(dy, top);
      const y1 = Math.min(dy + dh, bottom);
      if (x1 <= x0 || y1 <= y0) continue;
      ctx.drawImage(
        image as unknown as CanvasImageSource,
        srcX + ((x0 - dx) * srcW) / dw,
        srcY + ((y0 - dy) * srcH) / dh,
        ((x1 - x0) * srcW) / dw,
        ((y1 - y0) * srcH) / dh,
        x0,
        y0,
        x1 - x0,
        y1 - y0,
      );
    }
  };

  const drawRow = (y: number, offset: number): void => {
    const { palette } = options;
    const src = source;
    // URL を探すと、折り返しでつながった行を読み、`row.cells` が別の行に変わる。
    // `row` は、行を読む呼び出しをすべて済ませてから取る。
    const urls = src.urlSpans?.(y);
    const row = src.readViewportRow(y);
    const top = y * cellH;
    const cols = src.cols();

    const cursor = src.cursor();
    const cursorOn = offset === 0 && cursor.visible && cursor.y === y && cursor.x < cols;
    const blinkVisible = !cursor.blinking || !src.isFocused() || blinkOn;
    // フォーカスが無いときは、点滅せず中抜きのブロックにする
    const solidBlock =
      cursorOn && cursor.shape === "block" && src.isFocused() && blinkVisible;
    // 追加のカーソル。主のカーソルの点滅に従う（主が見えなくても出る）
    const extras = blinkVisible ? extra.get(y) : undefined;
    const solidExtra = new Set<number>();
    if (extras && src.isFocused()) {
      for (const e of extras) {
        if (extraShape(e.shape, cursor.shape) === "block") solidExtra.add(e.x);
      }
    }

    ctx.globalAlpha = 1;
    ctx.fillStyle = palette.background;
    ctx.fillRect(0, top, cols * cellW, cellH);

    // 下から順に: 背景色の下の画像、背景色、字の下の画像、選択範囲、字、字の上の画像
    drawImages(layers.under, y, offset);
    const n = Math.min(row.length, cols);
    const colors = resolveRowColors(
      palette,
      extraColors,
      row.cells,
      n,
      solidBlock ? cursor.x : -1,
      solidExtra,
    );
    fillBackgroundRuns(row.cells, colors, n, top);
    drawImages(layers.below, y, offset);
    fillSelection(y, top);
    drawGlyphsAndLines(row, colors, n, top, urls);
    ctx.globalAlpha = 1;
    drawImages(layers.above, y, offset);

    if (cursorOn && blinkVisible) drawCursorShape(cursor, row.cells, top);
    if (extras) {
      for (const e of extras) {
        if (e.x >= cols || solidExtra.has(e.x)) continue;
        drawExtraCursorShape(e, row.cells, colors, top);
      }
    }
  };

  /** 追加のカーソルのうち、ブロックで塗らないもの（中抜き・下線・縦棒）を描く。 */
  const drawExtraCursorShape = (
    e: ExtraCursor,
    cells: Uint32Array,
    colors: { fg: string }[],
    top: number,
  ): void => {
    const { palette } = options;
    const word = extraColors[1];
    const kind = word >>> 24;
    const color =
      kind === 0
        ? palette.cursor
        : kind === 3
          ? (colors[e.x]?.fg ?? palette.cursor)
          : resolveColor(palette, word, true);
    const width = Math.max(1, cells[e.x * CELL_STRIDE + 1] || 1);
    const left = e.x * cellW;
    const w = width * cellW;
    const t = lineThickness();
    const shape = extraShape(e.shape, source.cursor().shape);
    ctx.fillStyle = color;
    ctx.strokeStyle = color;
    if (!source.isFocused()) {
      // 中抜きのブロック
      ctx.lineWidth = t;
      ctx.strokeRect(left + t / 2, top + t / 2, w - t, cellH - t);
    } else if (shape === "underline") {
      ctx.fillRect(left, top + cellH - t, w, t);
    } else if (shape === "bar") {
      ctx.fillRect(left, top, t, cellH);
    }
  };

  /** 背景を塗る。同じ色が続くところは 1 回で塗る。 */
  const fillBackgroundRuns = (
    cells: Uint32Array,
    colors: { bg: string }[],
    n: number,
    top: number,
  ): void => {
    const defaultBg = options.palette.background;
    let runStart = 0;
    let runColor: string | undefined;
    const flush = (end: number) => {
      if (runColor !== undefined && runColor !== defaultBg) {
        ctx.fillStyle = runColor;
        ctx.fillRect(runStart * cellW, top, (end - runStart) * cellW, cellH);
      }
    };
    for (let x = 0; x < n; x++) {
      // 全角の右半分（幅 0）は、左半分と一緒に塗る
      if (cells[x * CELL_STRIDE + 1] === 0) continue;
      const bg = colors[x].bg;
      if (bg !== runColor) {
        flush(x);
        runColor = bg;
        runStart = x;
      }
    }
    flush(n);
  };

  /** 選択範囲を、背景の上に半透明で重ねる。字はこの上に描く。 */
  const fillSelection = (y: number, top: number): void => {
    const span = source.selectionSpan?.(y);
    if (!span) return;
    const [c0, c1] = span;
    const end = Math.min(c1, source.cols());
    if (end <= c0) return;
    ctx.fillStyle = options.palette.selection;
    ctx.fillRect(c0 * cellW, top, (end - c0) * cellW, cellH);
  };

  /** `font` で描いた `text` の幅。`ctx.font` が `font` のときに呼ぶ。 */
  const advanceOf = (font: string, text: string): number => {
    const key = `${font}\n${text}`;
    let w = advances.get(key);
    if (w === undefined) {
      w = ctx.measureText(text).width;
      if (advances.size > 4096) advances.clear();
      advances.set(key, w);
    }
    return w;
  };

  /** 字と、下線・取り消し線を描く。 */
  const drawGlyphsAndLines = (
    row: RowView,
    colors: { fg: string; flags: number }[],
    n: number,
    top: number,
    urls?: [number, number][],
  ): void => {
    const cells = row.cells;
    let lastFont = "";
    for (let x = 0; x < n; x++) {
      const o = x * CELL_STRIDE;
      const width = cells[o + 1];
      if (width === 0) continue;
      const { fg, flags } = colors[x];
      if (flags & 32) continue; // 不可視
      const mark = cells[o + 6];
      // 複数のセルにまたがる字は、この行にかかる四角の一番左のセルで、四角ごと描く
      if ((mark & 0xffff) !== 0 && ((mark >>> 16) & 0xff) === 0) {
        ctx.globalAlpha = flags & 2 ? 0.5 : 1;
        drawSized(row.sized((mark & 0xffff) - 1), mark >>> 24, x, top, fg);
      }
      const cp = cells[o];
      let ul = (flags >>> 8) & 7;
      // URL には波線を引く（下線の指定があるセルはそのまま）
      if (ul === 0 && urls?.some(([a, b]) => x >= a && x < b)) ul = 3;
      const strike = (flags & 64) !== 0;
      const hasText = cp !== 0 && cp !== 0x20;
      if (!hasText && ul === 0 && !strike) continue;
      const left = x * cellW;
      ctx.globalAlpha = flags & 2 ? 0.5 : 1;
      if (hasText) {
        const f = font((flags & 1) !== 0, (flags & 4) !== 0);
        if (f !== lastFont) {
          ctx.font = f;
          lastFont = f;
        }
        ctx.fillStyle = fg;
        const text =
          cp & CLUSTER_FLAG ? row.cluster(cp & ~CLUSTER_FLAG) : String.fromCodePoint(cp);
        // Unicode placeholder の字は描かない（画像が代わりに描かれる）
        if (text.codePointAt(0) === 0x10eeee) {
          // 描かない
        } else if (width >= 2) {
          // 2 セル以上の字は、少し大きくして、使うセルの中央に置く（#131）
          const span = width * cellW;
          const natural = advanceOf(f, text);
          const k = wideGlyphScale(natural, span);
          if (k !== 1) {
            lastFont = font((flags & 1) !== 0, (flags & 4) !== 0, k);
            ctx.font = lastFont;
          }
          const dy = (k - 1) * GLYPH_MIDDLE * options.fontSize * dpr;
          ctx.fillText(text, left + (span - natural * k) / 2, top + baseline + dy);
        } else {
          ctx.fillText(text, left, top + baseline);
        }
      }
      const spanW = width * cellW;
      if (ul !== 0) {
        const word = cells[o + 5];
        const color = word >>> 24 === 0 ? fg : resolveColor(options.palette, word, false);
        drawUnderline(ul, color, left, top, spanW);
      }
      if (strike) {
        ctx.fillStyle = fg;
        ctx.fillRect(
          left,
          top + baseline - Math.round(baseline * 0.35),
          spanW,
          lineThickness(),
        );
      }
    }
  };

  /**
   * 複数のセルにまたがる字（OSC 66）を描く。`dy` は、いまの行が四角の上から何行目か。
   * 描くのは四角のうち、いまの行にかかる横長の帯だけ（行ごとに描き直すため）。
   * 分数の大きさのときだけ、`v`・`h` の寄せ方で四角の中に置く。
   */
  const drawSized = (
    info: SizedInfo,
    dy: number,
    x: number,
    top: number,
    fill: string,
  ): void => {
    const frac =
      info.denominator > info.numerator ? info.numerator / info.denominator : 1;
    const k = info.scale * frac;
    if (k <= 0) return;
    const left = x * cellW;
    const blockW = info.cols * cellW;
    const blockH = info.scale * cellH;
    const blockTop = top - dy * cellH;
    ctx.save();
    ctx.beginPath();
    ctx.rect(left, top, blockW, cellH);
    ctx.clip();
    ctx.font = font(false, false, k);
    ctx.fillStyle = fill;
    const align = (a: number, space: number, size: number): number =>
      a === 1 ? space - size : a === 2 ? (space - size) / 2 : 0;
    const textW = ctx.measureText(info.text).width;
    const x0 = left + (frac < 1 ? align(info.horizontal, blockW, textW) : 0);
    const y0 = blockTop + (frac < 1 ? align(info.vertical, blockH, cellH * k) : 0);
    ctx.fillText(info.text, x0, y0 + baseline * k);
    ctx.restore();
  };

  const drawUnderline = (
    style: number,
    color: string,
    left: number,
    top: number,
    width: number,
  ): void => {
    const t = lineThickness();
    ctx.fillStyle = color;
    const bottom = top + cellH;
    // ベースラインの少し下。セルに収まるようにする
    const y = Math.min(bottom - t, top + baseline + Math.max(1, Math.round(descent / 3)));
    switch (style) {
      case 1:
        ctx.fillRect(left, y, width, t);
        break;
      case 2: {
        const y1 = Math.max(top, y - t - 1);
        ctx.fillRect(left, y1, width, t);
        ctx.fillRect(left, Math.min(bottom - t, y1 + t + 1), width, t);
        break;
      }
      case 3: {
        // 波線: 1 セルで 1 周期
        ctx.strokeStyle = color;
        ctx.lineWidth = t;
        const amp = Math.max(1, Math.min(descent / 2, (bottom - y) / 2));
        const mid = Math.min(bottom - t - amp, y);
        ctx.beginPath();
        const step = Math.max(2, width / 8);
        for (let px = 0; px <= width; px += step) {
          const py = mid + amp * Math.sin((px / cellW) * Math.PI * 2);
          if (px === 0) ctx.moveTo(left + px, py);
          else ctx.lineTo(left + px, py);
        }
        ctx.stroke();
        break;
      }
      case 4: {
        // 点線
        const dot = t;
        for (let px = 0; px < width; px += dot * 2) {
          ctx.fillRect(left + px, y, Math.min(dot, width - px), t);
        }
        break;
      }
      case 5: {
        // 破線
        const dash = Math.max(2, Math.round(cellW / 2));
        for (let px = 0; px < width; px += dash * 2) {
          ctx.fillRect(left + px, y, Math.min(dash, width - px), t);
        }
        break;
      }
      default:
        ctx.fillRect(left, y, width, t);
    }
  };

  /** ブロックで塗る場合は字ごと `drawRow` が塗るので、ここは中抜きと下線・縦棒。 */
  const drawCursorShape = (
    cursor: RenderCursor,
    cells: Uint32Array,
    top: number,
  ): void => {
    const focused = source.isFocused();
    const color = options.palette.cursor;
    const x = cursor.x;
    const width = Math.max(1, cells[x * CELL_STRIDE + 1] || 1);
    const left = x * cellW;
    const w = width * cellW;
    const t = lineThickness();
    ctx.fillStyle = color;
    ctx.strokeStyle = color;
    if (!focused) {
      // 中抜きのブロック
      ctx.lineWidth = t;
      ctx.strokeRect(left + t / 2, top + t / 2, w - t, cellH - t);
    } else if (cursor.shape === "underline") {
      ctx.fillRect(left, top + cellH - t, w, t);
    } else if (cursor.shape === "bar") {
      ctx.fillRect(left, top, t, cellH);
    }
    // フォーカスがあるブロックは drawRow で塗り済み
  };

  measure();

  return {
    canvas,
    cellSize,
    deviceCellSize: () => ({ width: cellW, height: cellH }),
    onCellSizeChange(listener) {
      cellSizeListeners.add(listener);
      return { dispose: () => void cellSizeListeners.delete(listener) };
    },
    setOptions(next) {
      options = next;
      measure();
    },
    measure,
    resize() {
      applySize();
      needsFull = true;
      render();
    },
    invalidate,
    invalidateRows(ys) {
      for (const y of ys) extraRows.add(y);
      requestRender();
    },
    requestRender,
    touch() {
      blinkOn = true;
      if (blinkTimer !== undefined) restartBlink();
      requestRender();
    },
    render,
    dispose() {
      disposed = true;
      stopBlink();
      if (frame !== undefined) env.cancelFrame(frame);
      frame = undefined;
      cellSizeListeners.clear();
      if (imageCache) disposeImageCache(imageCache);
      imageCache = undefined;
    },
  };
}
