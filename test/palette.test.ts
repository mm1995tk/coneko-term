// 256 色の表: 既定の色は Rust の本体が決め、OSC 4 の返事と描画の色の表（`Palette`）が同じ値を使うこと。
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { before, test } from "node:test";
import { createTerminal, init, type Terminal, type Theme } from "../dist/index.js";
import { renderOptions, stateOf, syncColors } from "../dist/terminal.js";
import { createPalette, paletteColor } from "../dist/palette.js";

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

const hex = (r: number, g: number, b: number) =>
  `#${[r, g, b].map((n) => n.toString(16).padStart(2, "0")).join("")}`;

/** xterm の `256colres.pl` の式で計算した 16〜255 番の色。 */
function xtermColor(i: number): string {
  if (i >= 232) {
    const v = 8 + 10 * (i - 232);
    return hex(v, v, v);
  }
  const n = i - 16;
  const level = (s: number) => (s === 0 ? 0 : 55 + 40 * s);
  return hex(level(Math.floor(n / 36)), level(Math.floor(n / 6) % 6), level(n % 6));
}

/** 256 色すべてを OSC 4 で問い合わせ、返事の色を番号の順に `#rrggbb` で返す。 */
async function queryPalette(t: Terminal): Promise<string[]> {
  const out: string[] = [];
  const sub = t.onData((d) => out.push(new TextDecoder().decode(d)));
  let q = "\x1b]4";
  for (let i = 0; i < 256; i++) q += `;${i};?`;
  await write(t, `${q}\x07`);
  sub.dispose();
  const replies = out.join("").split("\x07").filter((r) => r !== "");
  return replies.map((r, i) => {
    const m = new RegExp(
      `^\\x1b\\]4;${i};rgb:([0-9a-f]{2})[0-9a-f]{2}/([0-9a-f]{2})[0-9a-f]{2}/([0-9a-f]{2})[0-9a-f]{2}$`,
    ).exec(r);
    assert.ok(m, `reply ${i}: ${JSON.stringify(r)}`);
    return `#${m[1]}${m[2]}${m[3]}`;
  });
}

/** `Terminal` が描画に渡す色の表。 */
function drawnPalette(t: Terminal): string[] {
  const opts = renderOptions(stateOf(t));
  return Array.from({ length: 256 }, (_, i) => paletteColor(opts.palette, i));
}

/** 変わった色を描画に反映させる（描画の前に `Terminal` がすること）。 */
function sync(t: Terminal): void {
  syncColors(stateOf(t));
}

const DEFAULT_ANSI = [
  "#2e3436", "#cc0000", "#4e9a06", "#c4a000", "#3465a4", "#75507b", "#06989a", "#d3d7cf",
  "#555753", "#ef2929", "#8ae234", "#fce94f", "#729fcf", "#ad7fa8", "#34e2e2", "#eeeeec",
];

/** テーマの 16 色の名前。並びはパレットの 0〜15 番。 */
const ANSI_NAMES = [
  "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
  "brightBlack", "brightRed", "brightGreen", "brightYellow", "brightBlue", "brightMagenta", "brightCyan", "brightWhite",
] as const;

/** 16 色（パレットの 0〜15 番の順）のテーマ。 */
function ansiTheme(colors: readonly string[]): Theme {
  return Object.fromEntries(ANSI_NAMES.map((n, i) => [n, colors[i]]));
}

/** 既定のテーマの 256 色の表（16 色と、xterm の立方体と灰色）。 */
const DEFAULT_TABLE = [
  ...DEFAULT_ANSI,
  ...Array.from({ length: 240 }, (_, i) => xtermColor(16 + i)),
];

/** テーマ `theme` のターミナルが描画に渡す 256 色の表。 */
function tableOf(theme?: Theme): string[] {
  const t = createTerminal({ theme });
  const p = drawnPalette(t);
  t.dispose();
  return p;
}

test("the drawn palette: the 16 theme colors, then the xterm cube and grays", () => {
  const p = tableOf();
  assert.equal(p.length, 256);
  assert.deepEqual(p.slice(0, 16), DEFAULT_ANSI);
  for (let i = 16; i < 256; i++) assert.equal(p[i], xtermColor(i), `${i}`);
  // 境目
  assert.equal(p[15], "#eeeeec");
  assert.equal(p[16], "#000000");
  assert.equal(p[231], "#ffffff");
  assert.equal(p[232], "#080808");
  assert.equal(p[255], "#eeeeee");
  // テーマの 16 色は 0〜15 番だけを変える（#rgb も読む）
  const themed = tableOf(ansiTheme(Array.from({ length: 16 }, (_, i) => (i === 3 ? "#abc" : "#102030"))));
  assert.equal(themed[3], "#aabbcc");
  assert.equal(themed[15], "#102030");
  assert.deepEqual(themed.slice(16), p.slice(16));
});

test("the drawn palette agrees with the OSC 4 replies of a terminal with the same theme", async () => {
  const t = createTerminal({ theme: { red: "#123456", brightWhite: "#fedcba" } });
  const expected = [...DEFAULT_TABLE];
  expected[1] = "#123456";
  expected[15] = "#fedcba";
  assert.deepEqual(await queryPalette(t), expected);
  assert.deepEqual(drawnPalette(t), expected);
  t.dispose();
});

test("Terminal: the drawn palette follows OSC 4 and OSC 104", async () => {
  const t = createTerminal();
  await write(t, "\x1b]4;15;#010203;16;#040506;231;#070809;232;#0a0b0c;255;#0d0e0f\x07");
  sync(t);
  const changed = await queryPalette(t);
  assert.equal(changed[16], "#040506");
  assert.equal(changed[255], "#0d0e0f");
  assert.deepEqual(drawnPalette(t), changed);
  await write(t, "\x1b]104;16\x07");
  sync(t);
  const one = await queryPalette(t);
  assert.equal(one[16], "#000000");
  assert.equal(one[15], "#010203");
  assert.deepEqual(drawnPalette(t), one);
  await write(t, "\x1b]104\x07");
  sync(t);
  assert.deepEqual(await queryPalette(t), DEFAULT_TABLE);
  assert.deepEqual(drawnPalette(t), DEFAULT_TABLE);
  t.dispose();
});

test("Terminal: OSC 10 alone does not read the palette again", async () => {
  const t = createTerminal();
  const core = stateOf(t).wasm;
  let reads = 0;
  const original = core.palette.bind(core);
  core.palette = () => {
    reads++;
    return original();
  };
  await write(t, "\x1b]10;#010203\x07");
  sync(t);
  assert.equal(reads, 0);
  const opts = renderOptions(stateOf(t));
  assert.equal(opts.palette.foreground, "#010203");
  await write(t, "\x1b]4;20;#010203\x07");
  sync(t);
  assert.equal(reads, 1);
  assert.equal(drawnPalette(t)[20], "#010203");
  t.dispose();
});

test("Palette needs all 256 colors", () => {
  for (const n of [16, 255, 257, 0]) {
    assert.throws(
      () => createPalette(Array.from({ length: n }, () => "#000000"), "#fff", "#000", "#fff"),
      /needs all 256 colors, got/,
      `${n} colors`,
    );
  }
  assert.doesNotThrow(() => createPalette(tableOf(), "#fff", "#000", "#fff"));
});

test("createTerminal rejects a theme color in another format", () => {
  for (const bad of ["red", "#12345", "#1234567", ""]) {
    const colors = [...DEFAULT_ANSI];
    colors[4] = bad;
    assert.throws(() => createTerminal({ theme: ansiTheme(colors) }), /unsupported color/, bad);
  }
  // 失敗の後も WebAssembly は使える
  assert.equal(tableOf().length, 256);
});
