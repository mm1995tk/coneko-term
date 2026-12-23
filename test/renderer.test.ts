import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { before, test } from "node:test";
import { CELL_STRIDE, createTerminal, init, proposeDimensions, type Terminal } from "../dist/index.js";
import {
  pointerInput,
  renderOptions,
  renderSource,
  stateOf,
  watchDevicePixelRatio,
} from "../dist/terminal.js";
import {
  cellWidthFor,
  createCanvasRenderer,
  WIDE_GLYPH_SCALE,
  wideGlyphScale,
  widestAsciiAdvance,
  type CanvasRenderer,
} from "../dist/renderer.js";
import {
  createPalette,
  paletteColor,
  resolveColor,
} from "../dist/palette.js";
import {
  createScrollbar,
  resolveScrollbarWidth,
  SCROLLBAR_WIDTH,
} from "../dist/terminal/scrollbar.js";
import { pixelSnapOffset } from "../dist/terminal/canvas.js";

/** 描画が読むもの（内部。`open` が描画に渡すのと同じ）。 */
const source = (t: Terminal) => renderSource(stateOf(t));

before(async () => {
  await init(
    await readFile(
      new URL("../dist/wasm/coneko_term_wasm_bg.wasm", import.meta.url),
    ),
  );
});

function write(t: Terminal, data: string): Promise<void> {
  return new Promise((resolve) => t.write(data, resolve));
}

// ---- fit

test("fit: cols and rows come from the size, minus the scrollbar", () => {
  assert.deepEqual(
    proposeDimensions({
      width: 814,
      height: 480,
      cellWidth: 9,
      cellHeight: 20,
      scrollbarWidth: SCROLLBAR_WIDTH,
    }),
    // (814 - 14) / 9 = 88.88 -> 88, 480 / 20 = 24
    { cols: 88, rows: 24 },
  );
});

test("fit: rounds down, and does not subtract the scrollbar when there is none", () => {
  assert.deepEqual(
    proposeDimensions({
      width: 100,
      height: 59,
      cellWidth: 10,
      cellHeight: 20,
      scrollbarWidth: 0,
    }),
    { cols: 10, rows: 2 },
  );
});

test("fit: at least 2 columns and 1 row, as FitAddon does", () => {
  assert.deepEqual(
    proposeDimensions({
      width: 15,
      height: 5,
      cellWidth: 10,
      cellHeight: 20,
      scrollbarWidth: SCROLLBAR_WIDTH,
    }),
    { cols: 2, rows: 1 },
  );
});

test("fit: undefined when the size is unknown or the pane is hidden", () => {
  const base = {
    width: 800,
    height: 400,
    cellWidth: 8,
    cellHeight: 16,
    scrollbarWidth: SCROLLBAR_WIDTH,
  };
  assert.equal(proposeDimensions({ ...base, cellWidth: 0 }), undefined);
  assert.equal(proposeDimensions({ ...base, cellHeight: 0 }), undefined);
  assert.equal(proposeDimensions({ ...base, width: 0 }), undefined);
  assert.equal(proposeDimensions({ ...base, height: 0 }), undefined);
});

test("fit before open leaves the size as it is", () => {
  const t = createTerminal({ cols: 30, rows: 7 });
  assert.deepEqual(t.fit(), { cols: 30, rows: 7 });
  t.dispose();
});

// ---- palette

test("palette: resolves color words, bold 0-7 become 8-15", () => {
  // 0〜15 番を #000000〜#0000f0 にした 256 色の表（16 番から先は本体の既定）
  const t = createTerminal();
  const ansi = [...renderOptions(stateOf(t)).palette.ansi];
  for (let i = 0; i < 16; i++) ansi[i] = `#0000${i.toString(16)}0`;
  t.dispose();
  const p = createPalette(ansi, "#fff", "#000", "#abc");
  assert.equal(paletteColor(p, 1), "#000010");
  assert.equal(paletteColor(p, 196), "#ff0000");
  const word = (kind: number, v: number) => ((kind << 24) | v) >>> 0;
  assert.equal(resolveColor(p, 0, false), "#fff");
  assert.equal(resolveColor(p, 0, true), "#000");
  assert.equal(resolveColor(p, word(2, 0x123456), false), "#123456");
  assert.equal(resolveColor(p, word(2, 0x000056), false), "#000056");
  assert.equal(resolveColor(p, word(1, 2), false), paletteColor(p, 2));
  assert.equal(resolveColor(p, word(1, 200), false), paletteColor(p, 200));
  // 太字の 0 から 7 は明るい色
  assert.equal(resolveColor(p, word(1, 2), false, true), paletteColor(p, 10));
  assert.equal(resolveColor(p, word(1, 12), false, true), paletteColor(p, 12));
});

// ---- viewport

test("viewport: stays at the bottom and follows new output", async () => {
  const t = createTerminal({ cols: 5, rows: 3, scrollback: 100 });
  await write(t, "1\r\n2\r\n3\r\n4\r\n5\r\n");
  assert.equal(t.isAtBottom(), true);
  assert.equal(t.viewportY(), t.scrollbackLength());
  await write(t, "6\r\n7\r\n");
  assert.equal(t.isAtBottom(), true);
  assert.equal(t.viewportY(), t.scrollbackLength());
  t.dispose();
});

test("viewport: keeps looking at the same lines when new output comes", async () => {
  const t = createTerminal({ cols: 5, rows: 3, scrollback: 100 });
  const lines = Array.from({ length: 10 }, (_, i) => `L${i}`).join("\r\n");
  await write(t, lines);
  t.scrollToTop();
  assert.equal(t.viewportY(), 0);
  assert.equal(source(t).readViewportRow(0).cells[0], "L".codePointAt(0));
  const seen = t.viewportY();
  await write(t, "\r\nL10\r\nL11");
  assert.equal(t.viewportY(), seen);
  assert.equal(t.isAtBottom(), false);
  // 一番上の行はいまも L0
  const row = source(t).readViewportRow(0);
  assert.equal(String.fromCodePoint(row.cells[0], row.cells[CELL_STRIDE]), "L0");
  t.scrollToBottom();
  assert.equal(t.isAtBottom(), true);
  t.dispose();
});

test("viewport: scrollLines is clamped, and onScroll reports changes", async () => {
  const t = createTerminal({ cols: 5, rows: 3, scrollback: 100 });
  await write(t, Array.from({ length: 10 }, (_, i) => `${i}`).join("\r\n"));
  const sb = t.scrollbackLength();
  const seen: number[] = [];
  t.onScroll((y) => seen.push(y));
  t.scrollLines(-2);
  assert.equal(t.viewportY(), sb - 2);
  t.scrollLines(-1000);
  assert.equal(t.viewportY(), 0);
  t.scrollLines(-1); // 変わらない
  t.scrollLines(1);
  assert.equal(t.viewportY(), 1);
  t.scrollToLine(5);
  assert.equal(t.viewportY(), 5);
  t.scrollLines(1000);
  assert.equal(t.viewportY(), sb);
  assert.deepEqual(seen, [sb - 2, 0, 1, 5, sb]);
  t.dispose();
});

// ---- 描画

type Call = [string, ...unknown[]];

/**
 * 呼び出しを記録する Canvas 2D の代わり。`advance` は 1 字の送り幅（既定はどの字も 9）。
 */
function fakeCanvas(
  scaleMetrics = false,
  advance: (ch: string) => number = () => 9,
) {
  const calls: Call[] = [];
  const state: Record<string, unknown> = {};
  const ctx = new Proxy(
    {},
    {
      get(_t, prop: string) {
        if (prop === "measureText") {
          return (text: string) => {
            const scale = scaleMetrics
              ? Number.parseFloat(String(state.font)) / 16
              : 1;
            return {
              width:
                text.split("").reduce((sum, ch) => sum + advance(ch), 0) * scale,
              fontBoundingBoxAscent: 12 * scale,
              fontBoundingBoxDescent: 4 * scale,
            };
          };
        }
        if (prop in state) return state[prop];
        return (...args: unknown[]) => calls.push([prop, ...args]);
      },
      set(_t, prop: string, value) {
        state[prop] = value;
        calls.push([`set ${prop}`, value]);
        return true;
      },
    },
  );
  const canvas = {
    width: 0,
    height: 0,
    style: {} as Record<string, string>,
    getContext: () => ctx,
  };
  return { canvas: canvas as unknown as HTMLCanvasElement, calls, raw: canvas };
}

function setup(
  t: Terminal,
  dpr: number | (() => number) = 1,
  scaleMetrics = false,
  advance?: (ch: string) => number,
) {
  const fake = fakeCanvas(scaleMetrics, advance);
  const frames: (() => void)[] = [];
  const env = {
    devicePixelRatio: () => (typeof dpr === "function" ? dpr() : dpr),
    requestFrame: (cb: () => void) => frames.push(cb),
    cancelFrame: () => {},
  };
  // 16 色をすべて #111111 にした 256 色の表（16 番から先は本体の既定）
  const ansi = [...renderOptions(stateOf(t)).palette.ansi].fill("#111111", 0, 16);
  const palette = createPalette(ansi, "#ffffff", "#000000", "#00ff00");
  const r = createCanvasRenderer(
    fake.canvas,
    renderSource(stateOf(t)),
    { fontFamily: "mono", fontSize: 16, lineHeight: 1, palette },
    env,
  );
  // DOM を使う `open` の代わりに、描画を直接つなぐ
  stateOf(t).renderer = r;
  const flush = () => {
    fake.calls.length = 0;
    const fs = frames.splice(0);
    for (const f of fs) f();
    return fake.calls.filter((c) => c[0] === "fillText").map((c) => c[1]);
  };
  return { r, fake, frames, flush };
}

test("renderer: measures the cell and sizes the canvas in device pixels", () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { r, fake } = setup(t, 2);
  // 幅は ASCII の字の送り幅の最大値 9、高さは 12 + 4
  assert.deepEqual(r.cellSize(), { width: 4.5, height: 8 });
  assert.equal(fake.raw.width, 90);
  assert.equal(fake.raw.height, 64);
  assert.equal(fake.raw.style.width, "45px");
  assert.equal(fake.raw.style.height, "32px");
  t.dispose();
});

/** 倍率だけを変え、resize や resolution の通知を出さないウィンドウ。 */
function watchDpr(t: Terminal, renderer: CanvasRenderer, dpr: () => number) {
  let id = 0;
  const frames = new Map<number, FrameRequestCallback>();
  const win = {
    // WebKit の resolution 通知が来ない条件。購読しても通知を発生させない。
    matchMedia: () => ({ addEventListener() {}, removeEventListener() {} }),
    get devicePixelRatio() {
      return dpr();
    },
    requestAnimationFrame(cb: FrameRequestCallback) {
      frames.set(++id, cb);
      return id;
    },
    cancelAnimationFrame(id: number) {
      frames.delete(id);
    },
  };
  const state = stateOf(t);
  const stop = watchDevicePixelRatio(
    state,
    { defaultView: win } as unknown as Document,
    renderer,
  );
  state.cleanups.push(stop);
  return {
    frames,
    tick() {
      const pending = [...frames.values()];
      frames.clear();
      for (const cb of pending) cb(0);
    },
  };
}

/** 欄に合わせて fit する、通知の無い倍率変更の共通セットアップ。 */
async function setupZoom() {
  let dpr = 1;
  const t = createTerminal({ cols: 20, rows: 4, scrollback: 0 });
  const { r, fake, flush } = setup(t, () => dpr, true);
  const host = {
    get clientWidth() {
      return 180 / dpr;
    },
    get clientHeight() {
      return 64 / dpr;
    },
    ownerDocument: { defaultView: { getComputedStyle: () => ({}) } },
  };
  stateOf(t).host = host as unknown as HTMLElement;
  const watcher = watchDpr(t, r, () => dpr);
  r.onCellSizeChange(() => t.fit());
  await write(t, "ab\x1b[2 q");
  t.setFocused(true);
  flush();
  return {
    t,
    r,
    fake,
    host,
    watcher,
    zoomTo(ratio: number) {
      dpr = ratio;
      fake.calls.length = 0;
      watcher.tick();
    },
  };
}

test("zoom: silent DPR changes update density and fit before the frame ends", async (context) => {
  const { t, r, fake, host, watcher, zoomTo } = await setupZoom();
  context.after(() => t.dispose());
  t.fit();
  for (const ratio of [1, 1.25, 2, 1]) {
    zoomTo(ratio);
    // 画面の点の境目にそろえるぶん（点 1 つ）を残して数える
    assert.deepEqual(
      { cols: t.cols(), rows: t.rows() },
      proposeDimensions({
        width: host.clientWidth - 1 / ratio,
        height: host.clientHeight - 1 / ratio,
        cellWidth: r.cellSize().width,
        cellHeight: r.cellSize().height,
        scrollbarWidth: 0,
      }),
    );
    assert.equal(
      fake.raw.width / (Number.parseFloat(fake.raw.style.width) * ratio),
      1,
    );
    assert.equal(
      fake.raw.height / (Number.parseFloat(fake.raw.style.height) * ratio),
      1,
    );
    if (ratio !== 1 || fake.calls.length) {
      assert.ok(
        fake.calls.some((c) => c[0] === "fillText" && c[1] === "a"),
        "redraw before the frame ends",
      );
    }
  }
  fake.calls.length = 0;
  watcher.tick();
  assert.equal(fake.calls.length, 0, "unchanged DPR does not measure or draw");
});

test("zoom: glyphs, cursor and selection use the same device cells", async (context) => {
  const { t, r, fake, zoomTo } = await setupZoom();
  context.after(() => t.dispose());
  for (const ratio of [1, 1.25, 2, 1]) {
    zoomTo(ratio);
    t.selectAll();
    fake.calls.length = 0;
    r.render();
    const { width: w, height: h } = r.deviceCellSize();
    assert.ok(
      fake.calls.some(
        (c) => c[0] === "set font" && c[1] === `${16 * ratio}px mono`,
      ),
    );
    assert.ok(
      fake.calls.some((c) => c[0] === "fillText" && c[1] === "b" && c[2] === w),
    );
    let color: unknown;
    const rects = fake.calls.filter((c) => {
      if (c[0] === "set fillStyle") color = c[1];
      return (
        c[0] === "fillRect" && (color === "#00ff00" || color === "#ffffff4d")
      );
    });
    assert.ok(
      rects.some(
        (c) => c[1] === 2 * w && c[2] === 0 && c[3] === w && c[4] === h,
      ),
      "cursor uses device cells",
    );
    const span = source(t).selectionSpan(0)!;
    assert.ok(
      rects.some(
        (c) => c[1] === span[0] * w && c[3] === (span[1] - span[0]) * w,
      ),
      "selection uses device cells",
    );
  }
});

test("zoom: pointer coordinates follow CSS cells after silent DPR changes", async (context) => {
  const { t, r, zoomTo } = await setupZoom();
  context.after(() => t.dispose());
  for (const ratio of [1, 1.25, 2, 1]) {
    zoomTo(ratio);
    const pointer = pointerInput(
      stateOf(t),
      {
        getBoundingClientRect: () => ({ left: 10, top: 20 }),
      } as unknown as HTMLCanvasElement,
      {
        clientX: 10 + 2.5 * r.cellSize().width,
        clientY: 20 + 1.5 * r.cellSize().height,
      } as MouseEvent,
      "move",
    );
    assert.deepEqual(
      { col: pointer.col, row: pointer.row },
      { col: 2, row: 1 },
    );
  }
});

test("pixel grid: shifts to the next device pixel, and not at all when already on one", () => {
  assert.equal(pixelSnapOffset(100, 2), 0);
  assert.equal(pixelSnapOffset(100.5, 2), 0);
  // 100.3 CSS px = 200.6 点。次の点 201 まで 0.4 点 = 0.2 CSS px
  assert.ok(Math.abs(pixelSnapOffset(100.3, 2) - 0.2) < 1e-9);
  // 小数の誤差（50.00001）では動かさない
  assert.equal(pixelSnapOffset(50.00001, 2), 0);
  assert.ok(Math.abs(pixelSnapOffset(10.1, 1) - 0.9) < 1e-9);
  assert.equal(pixelSnapOffset(Number.NaN, 2), 0);
  assert.equal(pixelSnapOffset(10.3, 0), 0);
});

test("pixel grid: a pane placed between device pixels gets its canvas moved onto the grid", () => {
  const dpr = 2;
  const t = createTerminal({ cols: 10, rows: 4 });
  const { r, fake } = setup(t, dpr);
  let rect = { left: 100.3, top: 40 };
  stateOf(t).element = {
    getBoundingClientRect: () => rect,
  } as unknown as HTMLElement;
  const watcher = watchDpr(t, r, () => dpr);
  watcher.tick();
  assert.ok(Math.abs(Number.parseFloat(fake.raw.style.left) - 0.2) < 1e-9);
  assert.equal(fake.raw.style.top, "0px");
  // 欄が点の境目に来たら、ずらすのをやめる
  rect = { left: 120, top: 40.25 };
  watcher.tick();
  assert.equal(fake.raw.style.left, "0px");
  assert.equal(fake.raw.style.top, "0.25px");
  t.dispose();
});

test("zoom: dispose cancels the monitor and queued callbacks cannot restart it", () => {
  let dpr = 1;
  const t = createTerminal({ cols: 10, rows: 4 });
  const { r } = setup(t, () => dpr, true);
  const watcher = watchDpr(t, r, () => dpr);
  const queued = [...watcher.frames.values()];
  t.dispose();
  assert.equal(watcher.frames.size, 0, "dispose cancels the monitor");
  dpr = 2;
  for (const cb of queued) cb(0);
  assert.equal(
    watcher.frames.size,
    0,
    "a queued callback cannot restart a disposed monitor",
  );
});

test("zoom: saved zoom and silent display density changes use the current DPR", () => {
  let dpr = 2;
  const t = createTerminal({ cols: 10, rows: 4 });
  const { r, fake } = setup(t, () => dpr, true);
  const watcher = watchDpr(t, r, () => dpr);
  assert.equal(fake.raw.width, 180);
  assert.equal(fake.raw.style.width, "90px");
  for (const ratio of [1, 2, 1.5]) {
    dpr = ratio;
    watcher.tick();
    assert.equal(fake.raw.width, t.cols() * r.deviceCellSize().width);
    assert.equal(
      fake.raw.width / Number.parseFloat(fake.raw.style.width),
      ratio,
    );
  }
  t.dispose();
});

test("zoom: CSS cell size changes notify listeners even when device cells round to the same size", () => {
  let dpr = 1;
  const t = createTerminal({ cols: 10, rows: 4 });
  // 固定のデバイス寸法で、DPR だけが変わる場合を再現する。
  const { r } = setup(t, () => dpr);
  const sizes: unknown[] = [];
  r.onCellSizeChange((size) => sizes.push(size));
  dpr = 1.01;
  r.measure();
  assert.deepEqual(sizes, [{ width: 9 / dpr, height: 16 / dpr }]);
  t.dispose();
});

test("zoom: disposal during a cell size callback does not restart the monitor", () => {
  let dpr = 1;
  const t = createTerminal({ cols: 10, rows: 4 });
  const { r } = setup(t, () => dpr, true);
  const watcher = watchDpr(t, r, () => dpr);
  r.onCellSizeChange(() => t.dispose());
  dpr = 2;
  watcher.tick();
  assert.equal(watcher.frames.size, 0);
});

test("renderer: draws once per frame, and only the changed rows afterwards", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { frames, flush } = setup(t);
  assert.equal(frames.length, 1);
  assert.deepEqual(flush(), []); // 最初は全部を描く（空）
  await write(t, "ab");
  await write(t, "cd");
  assert.equal(frames.length, 1, "writes in one frame draw once");
  const drawn = flush();
  assert.deepEqual(drawn, ["a", "b", "c", "d"]);
  // 2 行目へ動くと、カーソルがいた 1 行目と 2 行目を描く
  await write(t, "\r\nxy");
  assert.deepEqual(flush(), ["a", "b", "c", "d", "x", "y"]);
  // 2 行目の続きだけを書くと、1 行目は描き直さない
  await write(t, "z");
  assert.deepEqual(flush(), ["x", "y", "z"]);
  t.dispose();
});

test("renderer: resize redraws everything at once, not at the next frame", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { fake, flush } = setup(t);
  await write(t, "ab");
  flush();
  fake.calls.length = 0;
  t.resize(8, 4);
  // フレームを回す前に、もう描いている（canvas が空のまま見える間を作らない）
  const drawn = fake.calls.filter((c) => c[0] === "fillText").map((c) => c[1]);
  assert.deepEqual(drawn, ["a", "b"]);
  assert.equal(fake.raw.width, 72);
  t.dispose();
});

test("renderer: wide characters and clusters are drawn once, at the head cell", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  const { flush } = setup(t);
  flush();
  await write(t, "あaé");
  const drawn = flush();
  assert.equal(drawn[0], "あ");
  assert.equal(drawn.length, 3);
  t.dispose();
});

test("wide glyph scale: grows by WIDE_GLYPH_SCALE, but never past the cells nor below 1", () => {
  assert.equal(WIDE_GLYPH_SCALE, 1.08);
  // 2 セル 14px に 11px の字: 1.08 倍
  assert.equal(wideGlyphScale(11, 14), 1.08);
  // 1.08 倍ではみ出す字は、収まる倍率まで
  assert.equal(wideGlyphScale(13.5, 14), 14 / 13.5);
  // もともとはみ出す字・幅の測れない字は 1 倍
  assert.equal(wideGlyphScale(16, 14), 1);
  assert.equal(wideGlyphScale(0, 14), 1);
  assert.equal(wideGlyphScale(Number.NaN, 14), 1);
});

test("renderer: a wide character is scaled up and centered in its cells (#131)", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  // セル幅 9（2 セル 18）、「あ」の幅は字の大きさと同じ 16
  const { fake, flush } = setup(t, 1, false, (ch) => (ch === "あ" ? 16 : 9));
  flush();
  await write(t, "あa");
  flush();
  const texts = fake.calls.filter((c) => c[0] === "fillText");
  const [, text, x, y] = texts[0] as [string, string, number, number];
  assert.equal(text, "あ");
  // 幅 16 * 1.08 = 17.28 を 18 の中央に: (18 - 17.28) / 2
  assert.ok(Math.abs(x - 0.36) < 1e-9, `x = ${x}`);
  // ベースライン 12 から、0.08 * 0.38 * 16 下げる
  assert.ok(Math.abs(y - (12 + 0.08 * 0.38 * 16)) < 1e-9, `y = ${y}`);
  const fonts = fake.calls.filter((c) => c[0] === "set font").map((c) => String(c[1]));
  assert.ok(fonts.some((f) => f.startsWith(`${16 * 1.08}px `)));
  // 1 セルの字は今のまま、左端・元の大きさ
  assert.deepEqual(texts[1], ["fillText", "a", 18, 12]);
  assert.equal(fonts.at(-1), "16px mono");
  t.dispose();
});

test("renderer: a wide character that already fills its cells is only centered", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  const { fake, flush } = setup(t, 1, false, (ch) => (ch === "あ" ? 20 : 9));
  flush();
  await write(t, "あ");
  flush();
  const texts = fake.calls.filter((c) => c[0] === "fillText");
  // 1 倍のまま、はみ出しを左右に半分ずつ
  assert.deepEqual(texts[0], ["fillText", "あ", -1, 12]);
  t.dispose();
});

test("renderer: bold and italic change the font; invisible text is not drawn", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  const { fake, flush } = setup(t);
  flush();
  await write(t, "\x1b[1mB\x1b[0m\x1b[3mI\x1b[0m\x1b[8mH\x1b[0m");
  const drawn = flush();
  assert.deepEqual(drawn, ["B", "I"]);
  const fonts = fake.calls.filter((c) => c[0] === "set font").map((c) => c[1]);
  assert.ok(fonts.some((f) => String(f).startsWith("bold ")));
  assert.ok(fonts.some((f) => String(f).startsWith("italic ")));
  t.dispose();
});

test("renderer: reverse video swaps the colors; underline and strikethrough draw lines", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  const { fake, flush } = setup(t);
  flush();
  await write(t, "\x1b[7mR\x1b[0m");
  flush();
  // 反転: 背景が前景色（白）、字が背景色（黒）
  const styles = fake.calls
    .filter((c) => c[0] === "set fillStyle")
    .map((c) => c[1]);
  assert.ok(styles.includes("#ffffff"));
  await write(t, "\x1b[4:3mU\x1b[0m\x1b[9mS\x1b[0m");
  fake.calls.length = 0;
  flush();
  assert.ok(fake.calls.some((c) => c[0] === "stroke"), "curly underline");
  assert.ok(fake.calls.some((c) => c[0] === "fillRect"), "strikethrough");
  t.dispose();
});

test("renderer: the cursor is drawn as a block, an outline without focus, a bar or underline", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  const { fake, flush } = setup(t);
  flush();
  // フォーカスあり・ブロック: カーソルの色で塗る
  t.setFocused(true);
  flush();
  let filled = fake.calls.filter(
    (c) => c[0] === "set fillStyle" && c[1] === "#00ff00",
  );
  assert.ok(filled.length > 0, "block");
  // フォーカスなし: 中抜き
  t.setFocused(false);
  flush();
  assert.ok(fake.calls.some((c) => c[0] === "strokeRect"), "hollow block");
  // 縦棒
  t.setFocused(true);
  await write(t, "\x1b[6 q");
  flush();
  assert.ok(
    fake.calls.some((c) => c[0] === "fillRect" && c[3] === 1 && c[4] === 16),
    "bar",
  );
  // 下線
  await write(t, "\x1b[4 q");
  flush();
  assert.ok(
    fake.calls.some((c) => c[0] === "fillRect" && c[3] === 9 && c[4] === 1),
    "underline",
  );
  // 非表示
  await write(t, "\x1b[?25l");
  flush();
  filled = fake.calls.filter(
    (c) => c[0] === "set fillStyle" && c[1] === "#00ff00",
  );
  assert.equal(filled.length, 0);
  t.dispose();
});

test("renderer: scrolled back, the old lines are drawn and the cursor is hidden", async () => {
  const t = createTerminal({ cols: 5, rows: 2, scrollback: 100 });
  const { flush } = setup(t);
  await write(t, "A\r\nB\r\nC\r\nD");
  flush();
  t.scrollToTop();
  const drawn = flush();
  assert.deepEqual(drawn, ["A", "B"]);
  t.dispose();
});

// ---- OSC 66（kitty の text sizing）

test("sized text: the cells carry the block, and the row text has the characters once", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  await write(t, "\x1b]66;s=2;Hi\x07x");
  const row0 = t.readRow(0);
  // 左上のセルは字が空で、幅 1。印に「番号 + 1」・右へ 0・下へ 0
  assert.equal(row0.cells[0], 0);
  assert.equal(row0.cells[1], 1);
  const mark = row0.cells[6];
  assert.equal(mark & 0xffff, 1);
  assert.equal(row0.sized(0).text, "H");
  assert.deepEqual(
    {
      cols: row0.sized(0).cols,
      scale: row0.sized(0).scale,
      denominator: row0.sized(0).denominator,
    },
    { cols: 2, scale: 2, denominator: 0 },
  );
  // 2 行目の 2 セル目は、右へ 1・下へ 1
  const mark11 = t.readRow(1).cells[CELL_STRIDE + 6];
  assert.equal(mark11 >>> 16, 1 | (1 << 8));
  assert.equal(t.getRowText(0), "Hix     ");
  assert.equal(t.getRowText(1).trim(), "");
  t.dispose();
});

test("sized text: each row draws its own slice of the block, scaled by s", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  const { fake, flush } = setup(t);
  flush();
  await write(t, "\x1b]66;s=2;H\x07");
  flush();
  const texts = fake.calls.filter((c) => c[0] === "fillText");
  // 1 行目と 2 行目の両方で、同じ位置に大きく描く（2 行目は 1 行目の帯の続きを見せるために切り抜く）
  assert.equal(texts.length, 2);
  assert.deepEqual(texts[0], ["fillText", "H", 0, 24]);
  assert.deepEqual(texts[1], ["fillText", "H", 0, 24]);
  const fonts = fake.calls.filter((c) => c[0] === "set font").map((c) => c[1]);
  assert.ok(fonts.some((f) => String(f).startsWith("32px ")));
  // 切り抜きは行ごとの帯（幅 2 セル、高さ 1 セル）
  const rects = fake.calls.filter((c) => c[0] === "rect");
  assert.deepEqual(rects[0], ["rect", 0, 0, 18, 16]);
  assert.deepEqual(rects[1], ["rect", 0, 16, 18, 16]);
  t.dispose();
});

test("sized text: a fractional scale shrinks the font and the alignment places it in the block", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  const { fake, flush } = setup(t);
  flush();
  // 2 セルの四角に半分の大きさで、下・右に寄せる
  await write(t, "\x1b]66;n=1:d=2:w=2:v=1:h=1;a\x07");
  flush();
  const texts = fake.calls.filter((c) => c[0] === "fillText");
  // 幅 18 - 字の幅 9 = 9、高さ 16 - 8 = 8、ベースライン 8 + 12 * 0.5
  assert.deepEqual(texts[0], ["fillText", "a", 9, 14]);
  assert.ok(
    fake.calls.some((c) => c[0] === "set font" && String(c[1]).startsWith("8px ")),
  );
  t.dispose();
});

test("renderer: extra cursors are drawn at their cells in their shapes, even when the main cursor is hidden", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  const { fake, flush } = setup(t);
  flush();
  t.setFocused(true);
  await write(t, "\x1b[?25l");
  flush();
  // ブロック: カーソルの色で、そのセルを塗る
  await write(t, "\x1b[>1;2:2:3 q");
  flush();
  assert.ok(
    fake.calls.some((c) => c[0] === "set fillStyle" && c[1] === "#00ff00"),
    "block",
  );
  assert.ok(
    fake.calls.some(
      (c) => c[0] === "fillRect" && c[1] === 18 && c[2] === 16 && c[3] === 9,
    ),
    "block at x=2, y=1",
  );
  // 縦棒と下線
  await write(t, "\x1b[>0;4 q\x1b[>2;2:1:1 q\x1b[>3;2:3:2 q");
  flush();
  assert.ok(
    fake.calls.some(
      (c) => c[0] === "fillRect" && c[1] === 0 && c[2] === 0 && c[3] === 1 && c[4] === 16,
    ),
    "bar at the first cell",
  );
  assert.ok(
    fake.calls.some(
      (c) => c[0] === "fillRect" && c[1] === 9 && c[2] === 47 && c[3] === 9 && c[4] === 1,
    ),
    "underline at x=1, y=2",
  );
  // 消すと、描き直されて消える
  await write(t, "\x1b[>0;4 q");
  flush();
  assert.ok(
    !fake.calls.some((c) => c[0] === "fillRect" && c[3] === 1 && c[4] === 16),
  );
  t.dispose();
});

test("renderer: extra cursors use the extra color and follow the main shape", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  const { fake, flush } = setup(t);
  flush();
  t.setFocused(true);
  await write(t, "\x1b[>40;2:255:0:0 q\x1b[4 q\x1b[>29;2:2:2 q");
  flush();
  assert.ok(
    fake.calls.some((c) => c[0] === "set fillStyle" && c[1] === "#ff0000"),
    "color",
  );
  assert.ok(
    fake.calls.some(
      (c) => c[0] === "fillRect" && c[1] === 9 && c[2] === 31 && c[3] === 9 && c[4] === 1,
    ),
    "underline, like the main cursor",
  );
  // 主のカーソルが縦棒に変わると、追従するカーソルも変わる
  fake.calls.length = 0;
  await write(t, "\x1b[6 q");
  flush();
  assert.ok(
    fake.calls.some(
      (c) => c[0] === "fillRect" && c[1] === 9 && c[2] === 16 && c[3] === 1 && c[4] === 16,
    ),
    "bar",
  );
  t.dispose();
});

// ---- scrollbar width


// Scrollbar が使う DOM の部分だけの偽物。
function fakeElement(): any {
  const el: any = {
    style: {},
    className: "",
    children: [] as unknown[],
    appendChild(c: unknown) {
      el.children.push(c);
    },
    addEventListener() {},
    removeEventListener() {},
    remove() {},
  };
  return el;
}

function scrollbarWith(width: number) {
  const host: any = fakeElement();
  host.ownerDocument = { createElement: () => fakeElement() };
  const bar = createScrollbar(host, {
    width,
    total: () => 100,
    rows: () => 10,
    viewportY: () => 0,
    scrollToLine() {},
    scrollLines() {},
  });
  return bar;
}

test("scrollbar: drawn with the width it is given", () => {
  const bar = scrollbarWith(6);
  assert.equal(bar.track.style.width, "6px");
  bar.update(200, true);
  assert.equal(bar.track.style.display, "block");
});

test("scrollbar: width 0 hides it", () => {
  const bar = scrollbarWith(0);
  bar.update(200, true);
  assert.equal(bar.track.style.display, "none");
});

test("scrollbar width: defaults, 0, invalid values and scrollback 0", () => {
  assert.equal(resolveScrollbarWidth({}), SCROLLBAR_WIDTH);
  assert.equal(resolveScrollbarWidth({ scrollbarWidth: 8 }), 8);
  assert.equal(resolveScrollbarWidth({ scrollbarWidth: 0 }), 0);
  for (const bad of [-1, Number.NaN, Infinity, "8"]) {
    assert.equal(resolveScrollbarWidth({ scrollbarWidth: bad }), SCROLLBAR_WIDTH);
  }
  assert.equal(resolveScrollbarWidth({ scrollback: 0, scrollbarWidth: 8 }), 0);
});

test("fit: subtracts the chosen scrollbar width", () => {
  const base = { width: 814, height: 480, cellWidth: 9, cellHeight: 20 };
  assert.deepEqual(
    proposeDimensions({ ...base, scrollbarWidth: resolveScrollbarWidth({ scrollbarWidth: 4 }) }),
    // (814 - 4) / 9 = 90
    { cols: 90, rows: 24 },
  );
  assert.deepEqual(
    proposeDimensions({ ...base, scrollbarWidth: resolveScrollbarWidth({}) }),
    { cols: 88, rows: 24 },
  );
});

test("cell width: rounds the measured glyph width up, so letters do not crowd", () => {
  assert.equal(cellWidthFor(13.2, 22), 14);
  assert.equal(cellWidthFor(13, 22), 13);
  assert.equal(cellWidthFor(13.0000001, 22), 13);
  assert.equal(cellWidthFor(0.3, 1), 1);
});

test("cell width: takes the widest ASCII advance, as kitty does", () => {
  const seen: string[] = [];
  const widest = widestAsciiAdvance((text) => {
    seen.push(text);
    return text === "m" ? 13.6 : text === "i" ? 5 : 13.2;
  });
  assert.equal(widest, 13.6);
  assert.equal(cellWidthFor(widest, 22), 14);
  // 0x20（空白）から 0x7e（~）まで。0x7f（DEL）は字が無いので測らない
  assert.equal(seen.length, 95);
  assert.equal(seen[0], " ");
  assert.equal(seen.at(-1), "~");
});

test("cell width: the renderer sizes cells by the widest ASCII glyph", () => {
  // W は 13.2、m だけ 14.4 の送り幅を返す Canvas。W だけを測ると 14、m まで測ると 15
  const t = createTerminal({ cols: 4, rows: 2 });
  const { r } = setup(t, 2, false, (ch) => (ch === "m" ? 14.4 : 13.2));
  assert.equal(r.deviceCellSize().width, 15);
  t.dispose();
});

test("cell width: falls back to 0.6 em when the width cannot be measured", () => {
  assert.equal(cellWidthFor(0, 20), 12);
  assert.equal(cellWidthFor(NaN, 20), 12);
  assert.equal(cellWidthFor(0, 0), 1);
});

test("renderer: a wrapped row keeps its own glyphs while URL underlines are on", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  t.setUnderlineUrls(true);
  const { fake, frames } = setup(t);
  await write(t, "docker-com" + "XYZW1234");
  // マウスを乗せた URL にだけ波線を引く。引くときに行を読み直しても、字は変わらない
  t.handleMouse({ type: "move", button: 0, col: 3, row: 0 });
  fake.calls.length = 0;
  for (const f of frames.splice(0)) f();
  // 行ごとに、fillText の字を並べる（字を置く y は、行の上端 + アセント 12）
  const byRow = new Map<number, string>();
  for (const c of fake.calls) {
    if (c[0] !== "fillText") continue;
    const y = Math.round(((c[3] as number) - 12) / 16);
    byRow.set(y, (byRow.get(y) ?? "") + (c[1] as string));
  }
  assert.equal(byRow.get(0), "docker-com");
  assert.equal(byRow.get(1), "XYZW1234");
  t.dispose();
});

function spyRows(r: CanvasRenderer): number[][] {
  const calls: number[][] = [];
  const orig = r.invalidateRows.bind(r);
  r.invalidateRows = (ys: Iterable<number>) => {
    const a = [...ys];
    calls.push(a);
    orig(a);
  };
  return calls;
}

test("renderer: scrolling under a still mouse, then leaving, redraws the row that was underlined", async () => {
  const t = createTerminal({ cols: 30, rows: 2 });
  const { r } = setup(t);
  await write(t, "https://a.example\r\nhttps://b.example\r\nhttps://c.example");
  t.handleMouse({ type: "move", button: 0, col: 3, row: 0 });
  assert.equal(source(t).urlSpans(0).length, 1);
  t.scrollLines(-1); // 1 行上へ。マウスの下に別の URL が来る
  assert.equal(source(t).urlSpans(0).length, 1);
  const calls = spyRows(r);
  t.handleMouse({ type: "leave", button: 0, col: 3, row: 0 });
  assert.ok(calls.flat().includes(0), "row 0 is redrawn after the mouse leaves");
  assert.equal(source(t).urlSpans(0).length, 0);
  t.dispose();
});

test("renderer: a URL written under a still mouse is redrawn after the mouse leaves", async () => {
  const t = createTerminal({ cols: 30, rows: 3 });
  const { r } = setup(t);
  await write(t, "\r\n\r\n");
  t.handleMouse({ type: "move", button: 0, col: 3, row: 0 });
  await write(t, "\x1b[1;1Hhttps://new.example");
  assert.equal(source(t).urlSpans(0).length, 1);
  const calls = spyRows(r);
  t.handleMouse({ type: "leave", button: 0, col: 3, row: 0 });
  assert.ok(calls.flat().includes(0), "row 0 is redrawn after the mouse leaves");
  assert.equal(source(t).urlSpans(0).length, 0);
  t.dispose();
});
