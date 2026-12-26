import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { before, test } from "node:test";
import { deflateSync } from "node:zlib";
import { createTerminal, init, type Terminal } from "../dist/index.js";
import { attachRenderer, renderOptions, renderSource, stateOf } from "../dist/terminal.js";
import {
  browserImageDecoder,
  type DrawableImage,
  type ImageDecoder,
} from "../dist/images.js";
import { createCanvasRenderer } from "../dist/renderer.js";
import { createPalette } from "../dist/palette.js";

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

type Call = [string, ...unknown[]];

/** 呼び出しを記録する Canvas 2D の代わり。 */
function fakeCanvas() {
  const calls: Call[] = [];
  const state: Record<string, unknown> = {};
  const ctx = new Proxy(
    {},
    {
      get(_t, prop: string) {
        if (prop === "measureText") {
          return (text: string) => ({
            width: text.length * 9,
            fontBoundingBoxAscent: 12,
            fontBoundingBoxDescent: 4,
          });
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
  return { canvas: canvas as unknown as HTMLCanvasElement, calls };
}

interface Bitmap extends DrawableImage {
  kind: string;
  closed: boolean;
}

/** 読み解いた結果を記録し、`Bitmap` を返す `ImageDecoder`。`inflate` は本物。 */
function fakeDecoder(opts: { failPng?: boolean } = {}) {
  const log: { kind: string; bytes: number[]; width?: number; height?: number }[] = [];
  const limits: number[] = [];
  const bitmaps: Bitmap[] = [];
  const make = (kind: string, width: number, height: number): Bitmap => {
    const b = {
      kind,
      width,
      height,
      closed: false,
      close() {
        this.closed = true;
      },
    };
    bitmaps.push(b);
    return b;
  };
  const decoder: ImageDecoder = {
    inflate: (bytes, limit) => {
      limits.push(limit);
      return browserImageDecoder.inflate(bytes, limit);
    },
    async fromPng(bytes) {
      log.push({ kind: "png", bytes: Array.from(bytes) });
      if (opts.failPng) throw new Error("bad png");
      return make("png", 3, 5);
    },
    async fromRgba(rgba, width, height) {
      log.push({ kind: "rgba", bytes: Array.from(rgba), width, height });
      return make("rgba", width, height);
    },
  };
  return { decoder, log, bitmaps, limits };
}

/** 1 つの文字が 9x16 画素のセルで描く。`now` を渡すと、時刻（アニメーションのコマ）を自分で進められる。 */
function setup(t: Terminal, decoder: ImageDecoder, now?: () => number) {
  const fake = fakeCanvas();
  const frames: (() => void)[] = [];
  const env = {
    devicePixelRatio: () => 1,
    requestFrame: (cb: () => void) => frames.push(cb),
    cancelFrame: () => {},
    imageDecoder: decoder,
    now,
  };
  // 16 色をすべて #111111 にした 256 色の表（16 番から先は本体の既定）
  const ansi = [...renderOptions(stateOf(t)).palette.ansi].fill("#111111", 0, 16);
  const palette = createPalette(ansi, "#ffffff", "#000000", "#00ff00", "#ffffff4d");
  const r = createCanvasRenderer(
    fake.canvas,
    renderSource(stateOf(t)),
    { fontFamily: "mono", fontSize: 16, lineHeight: 1, palette },
    env,
  );
  attachRenderer(stateOf(t), r);
  const flush = () => {
    fake.calls.length = 0;
    for (const f of frames.splice(0)) f();
    return fake.calls;
  };
  /** 画像の読み解きが終わって描き直しが頼まれるまで待ち、描く。 */
  const settle = async () => {
    flush();
    for (let i = 0; i < 200 && frames.length === 0; i++) {
      await new Promise((r) => setTimeout(r, 5));
    }
    return flush();
  };
  return { r, fake, frames, flush, settle };
}

const draws = (calls: Call[]) => calls.filter((c) => c[0] === "drawImage");

const b64 = (bytes: Uint8Array | number[]) => Buffer.from(bytes).toString("base64");
const apc = (keys: string, data: Uint8Array | number[] = []) =>
  `\x1b_G${keys}${data.length > 0 ? ";" + b64(data) : ""}\x1b\\`;

/** IHDR だけの PNG（3 x 5 画素）。 */
const PNG = [
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44,
  0x52, 0, 0, 0, 3, 0, 0, 0, 5, 8, 6, 0, 0, 0,
];

test("images: f=24 is turned into RGBA and drawn over the cells it is placed on", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { decoder, log } = fakeDecoder();
  const { settle } = setup(t, decoder);
  // 1x2 の RGB（赤、緑）を 2 列 x 2 行に引き伸ばす
  await write(t, apc("a=T,f=24,s=1,v=2,i=1,c=2,r=2", [255, 0, 0, 0, 255, 0]));
  const calls = await settle();
  assert.deepEqual(log, [
    { kind: "rgba", bytes: [255, 0, 0, 255, 0, 255, 0, 255], width: 1, height: 2 },
  ]);
  // セルは 9 x 16 画素。1 行ずつ、画像のその行の部分を描く
  assert.deepEqual(
    draws(calls).map((c) => c.slice(2)),
    [
      [0, 0, 1, 1, 0, 0, 18, 16],
      [0, 1, 1, 1, 0, 16, 18, 16],
    ],
  );
  t.dispose();
});

test("images: f=32 with no c and r is drawn at its own size, at the cursor, honoring x/y/w/h/X/Y", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { decoder } = fakeDecoder();
  const { settle } = setup(t, decoder);
  await write(t, "\r\n  ");
  // 4x2 の RGBA の右下 2x1 を、セルの中で (3, 4) ずらして置く
  const px = Array.from({ length: 4 * 2 * 4 }, (_, i) => i);
  await write(t, apc("a=T,f=32,s=4,v=2,i=1,x=2,y=1,w=2,h=1,X=3,Y=4", px));
  const calls = await settle();
  assert.deepEqual(
    draws(calls).map((c) => c.slice(2)),
    [[2, 1, 2, 1, 2 * 9 + 3, 16 + 4, 2, 1]],
  );
  t.dispose();
});

test("images: f=100 and o=z are decoded in the browser way, and decoded once", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { decoder, log } = fakeDecoder();
  const { settle, flush } = setup(t, decoder);
  const compressedPng = [...deflateSync(Buffer.from(PNG))];
  await write(t, apc("a=T,f=100,o=z,s=3,v=5,i=1,c=3,r=1", compressedPng));
  assert.equal(draws(await settle()).length, 1);
  assert.deepEqual(log, [{ kind: "png", bytes: PNG }]);
  // 描き直しても、読み解き直さない
  await write(t, "x");
  flush();
  await write(t, "y");
  assert.equal(draws(flush()).length, 1);
  assert.equal(log.length, 1);

  // 圧縮した RGB も戻す
  await write(t, "\x1b[2J\x1b[H");
  await write(t, apc("a=T,f=24,o=z,s=1,v=1,i=2", [...deflateSync(Buffer.from([1, 2, 3]))]));
  assert.equal(draws(await settle()).length, 1);
  assert.deepEqual(log[1], { kind: "rgba", bytes: [1, 2, 3, 255], width: 1, height: 1 });
  t.dispose();
});

test("images: a size that does not match the pixels, and undecodable data, are not drawn and do not throw", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { decoder, log } = fakeDecoder({ failPng: true });
  const { flush } = setup(t, decoder);
  // 圧縮されているので、コアは長さを確かめない。戻した長さが s x v x 3 と違う
  await write(t, apc("a=T,f=24,o=z,s=2,v=2,i=1", [...deflateSync(Buffer.from([1, 2, 3]))]));
  await write(t, apc("a=T,f=100,i=2", PNG));
  await write(t, apc("a=T,f=32,o=z,s=1,v=1,i=3", [1, 2, 3, 4])); // zlib ではないデータ
  flush();
  await new Promise((r) => setTimeout(r, 50));
  assert.equal(draws(flush()).length, 0);
  assert.equal(log.length, 1); // PNG だけが読み解きまで届いた
  t.dispose();
});

test("images: z < 0 is under the text, z >= 0 over it, z < -1073741824 under the cell backgrounds", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { decoder } = fakeDecoder();
  const { settle } = setup(t, decoder);
  // 背景が赤（パレットで #111111）の「X」の上に、4 枚の 1x1 を重ねる
  await write(t, "\x1b[41mX\x1b[0m");
  const px = [9, 9, 9, 255];
  for (const [id, z] of [
    [1, 1],
    [2, -1],
    [3, -1073741825],
    [4, 0],
  ]) {
    await write(t, `\x1b[1;1H${apc(`a=T,C=1,f=32,s=1,v=1,i=${id},c=1,r=1,z=${z}`, px)}`);
  }
  const calls = await settle();
  let fill = "";
  const order: string[] = [];
  for (const c of calls) {
    if (c[0] === "set fillStyle") fill = String(c[1]);
    if (c[0] === "fillRect" && c[2] === 0 && fill === "#111111") order.push("bg");
    if (c[0] === "fillText") order.push("text");
    if (c[0] === "drawImage") order.push("img");
  }
  // 行 0 を描いた部分だけを見る（最初の背景のあと）
  const row0 = order.slice(0, order.lastIndexOf("img") + 1);
  assert.deepEqual(row0, ["img", "bg", "img", "text", "img", "img"]);
  t.dispose();
});

test("images: deleting the placement stops drawing it; deleting the image too frees the decoded image", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { decoder, bitmaps } = fakeDecoder();
  const { settle, flush } = setup(t, decoder);
  await write(t, apc("a=T,f=32,s=1,v=1,i=1,C=1", [1, 2, 3, 4]));
  assert.equal(draws(await settle()).length, 1);
  await write(t, "\x1b_Ga=d,d=a\x1b\\");
  assert.equal(draws(flush()).length, 0);
  // 配置だけ消した（d=a）ので、画像のデータも読み解いた画像も残る
  assert.equal(bitmaps[0].closed, false);
  // 置き直すと、読み解き直さずにすぐ描く
  await write(t, "\x1b_Ga=p,i=1,C=1\x1b\\");
  assert.equal(draws(flush()).length, 1);
  assert.equal(bitmaps.length, 1);
  // 画像ごと消す（d=A）と、読み解いた画像も捨てる
  await write(t, "\x1b_Ga=d,d=A\x1b\\");
  assert.equal(draws(flush()).length, 0);
  assert.equal(bitmaps[0].closed, true);
  t.dispose();
});

test("images: sending the same id again draws the new image, and the old one until the new one is decoded", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { decoder, log, bitmaps } = fakeDecoder();
  const { flush, settle } = setup(t, decoder);
  await write(t, apc("a=T,f=32,s=1,v=1,i=1,C=1", [1, 2, 3, 4]));
  await settle();
  await write(t, apc("a=T,f=32,s=1,v=1,i=1,C=1", [5, 6, 7, 8]));
  assert.deepEqual(draws(flush()).map((c) => c[1]), [bitmaps[0]]);
  assert.deepEqual(draws(await settle()).map((c) => c[1]), [bitmaps[1]]);
  assert.deepEqual(
    log.map((l) => l.bytes),
    [
      [1, 2, 3, 4],
      [5, 6, 7, 8],
    ],
  );
  assert.equal(bitmaps[0].closed, true);
  // 消してから同じ ID で送った画像は、別の画像。読み解き終えるまで何も描かない
  await write(
    t,
    apc("a=d,d=I,i=1") + apc("a=T,f=32,s=1,v=1,i=1,C=1", [9, 9, 9, 9]),
  );
  assert.equal(draws(flush()).length, 0);
  assert.equal(bitmaps[1].closed, true);
  assert.deepEqual(draws(await settle()).map((c) => c[1]), [bitmaps[2]]);
  t.dispose();
});

test("images: scrolling moves the image with the text, and an image scrolled out of view is not drawn", async () => {
  const t = createTerminal({ cols: 10, rows: 3, scrollback: 10 });
  const { decoder } = fakeDecoder();
  const { settle, flush } = setup(t, decoder);
  // 1x2 の画像を 1 列 x 2 行で、行 0 に置く
  await write(t, apc("a=T,f=32,s=1,v=2,i=1,C=1,c=1,r=2", [1, 2, 3, 4, 5, 6, 7, 8]));
  const first = draws(await settle());
  assert.deepEqual(
    first.map((c) => [c[3], c[7]]),
    [
      [0, 0],
      [1, 16],
    ],
  );
  // 一番下の行で改行して 1 行スクロールすると、画像は 1 行上がり、下半分だけが見える
  await write(t, "\r\n\r\n\r\n");
  assert.deepEqual(
    draws(flush()).map((c) => [c[3], c[7]]),
    [[1, 0]],
  );
  await write(t, "\r\n");
  assert.equal(draws(flush()).length, 0, "scrolled into the scrollback");
  t.scrollToTop();
  assert.equal(draws(flush()).length, 2, "visible again when looking back");
  t.dispose();
});

test("images: the core is told the cell size in pixels", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { decoder } = fakeDecoder();
  setup(t, decoder);
  // 9 x 16 画素のセル。18 x 32 画素の画像は 2 列 2 行
  const px = Array.from({ length: 18 * 32 * 4 }, () => 0);
  await write(t, apc("a=T,f=32,s=18,v=32,i=1,C=1", px));
  const flat = t.readPlacements();
  assert.equal(flat[10], 2);
  assert.equal(flat[11], 2);
  t.dispose();
});

test("images: the browser inflate reads zlib data", async () => {
  const out = await browserImageDecoder.inflate(deflateSync(Buffer.from("hello")), 5);
  assert.equal(Buffer.from(out).toString(), "hello");
});

test("images: o=z data is inflated only up to the size of the image", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { decoder, limits } = fakeDecoder();
  const { settle } = setup(t, decoder);
  await write(t, apc("a=T,f=24,o=z,s=2,v=2,i=1", [...deflateSync(Buffer.alloc(12))]));
  await write(t, apc("a=T,f=32,o=z,s=2,v=2,i=2", [...deflateSync(Buffer.alloc(16))]));
  await write(t, apc("a=T,f=100,o=z,i=3", [...deflateSync(Buffer.from(PNG))]));
  await settle();
  assert.deepEqual(
    [...limits].sort((a, b) => a - b),
    [12, 16, 64 * 1024 * 1024],
  );
  t.dispose();
});

test("images: the browser inflate stops at the limit", async () => {
  const big = deflateSync(Buffer.alloc(4 * 1024 * 1024));
  await assert.rejects(browserImageDecoder.inflate(big, 1024 * 1024));
  // a limit that is not a number fails too
  await assert.rejects(browserImageDecoder.inflate(deflateSync(Buffer.from("x")), NaN));
});

test("images: Unicode placeholders draw the part of the image under each row, and not the placeholder glyph", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { decoder } = fakeDecoder();
  const { settle } = setup(t, decoder);
  // 1x2 の RGB を、2 列 x 2 行の仮の配置にする（セルは 9 x 16 画素）
  await write(t, apc("a=t,f=24,s=1,v=2,i=7,q=2", [255, 0, 0, 0, 255, 0]));
  await write(t, "\x1b_Ga=p,U=1,i=7,c=2,r=2,q=2\x1b\\");
  const P = "\u{10EEEE}";
  await write(
    t,
    `\x1b[38;5;7m${P}̅̅${P}̅̍\r\n${P}̍̅${P}̍̍`,
  );
  const calls = await settle();
  // 枠は 18 x 32 画素、画像は 1x2 なので 16 x 32 に収まり、左右に 1 画素ずつの余白
  assert.deepEqual(
    draws(calls).map((c) => c.slice(2)),
    [
      [0, 0, 1, 1, 1, 0, 16, 16],
      [0, 1, 1, 1, 1, 16, 16, 16],
    ],
  );
  assert.deepEqual(
    calls.filter((c) => c[0] === "fillText"),
    [],
  );
  t.dispose();
});

// ---- アニメーション（kitty graphics の a=f・a=a・a=c）

/** アニメーションの検査で、読み解いた画素をそのまま持つ画像。 */
interface Pixels extends DrawableImage {
  rgba: number[];
}

/**
 * 読み解いた画素を持つ `Pixels` を返す `ImageDecoder`。`inflate` は本物で、受け取った上限（バイト）を
 * `inflateLimits` に足す。PNG は 1x1 の赤。
 */
function pixelDecoder(inflateLimits: number[]): ImageDecoder {
  return {
    inflate: (bytes, limit) => {
      inflateLimits.push(limit);
      return browserImageDecoder.inflate(bytes, limit);
    },
    async fromPng() {
      throw new Error("no png here");
    },
    async fromRgba(rgba, width, height): Promise<Pixels> {
      return { rgba: Array.from(rgba), width, height };
    },
    async toRgba() {
      return { rgba: new Uint8ClampedArray([255, 0, 0, 255]), width: 1, height: 1 };
    },
  };
}

/** 画像を 1 つ置いて、時刻を自分で進めながら描く。いま見えている画像は、最後に描いた画像。 */
function playback(t: Terminal) {
  const clock = { now: 0 };
  const inflateLimits: number[] = [];
  const { r, fake, frames } = setup(t, pixelDecoder(inflateLimits), () => clock.now);
  const shown = () => draws(fake.calls).at(-1)?.[1] as Pixels | undefined;
  const flush = () => {
    for (const f of frames.splice(0)) f();
  };
  /** いま描かれている画像の画素が `expected` になるまで、描画を回す。 */
  const showing = async (expected: number[]) => {
    for (let i = 0; i < 200; i++) {
      flush();
      if (JSON.stringify(shown()?.rgba) === JSON.stringify(expected)) return;
      await new Promise((resolve) => setTimeout(resolve, 2));
    }
    assert.deepEqual(shown()?.rgba, expected);
  };
  /** 時刻を `ms` 進めて、描画を回す（画像の読み解きの終わりも待つ）。 */
  const advance = async (ms: number) => {
    clock.now += ms;
    flush();
    await new Promise((resolve) => setTimeout(resolve, 10));
    flush();
  };
  return { r, frames, clock, flush, showing, advance, inflateLimits };
}

const RED = [255, 0, 0, 255];
const GREEN = [0, 255, 0, 255];
const CLEAR = [0, 0, 0, 0];
const rep = (px: number[], n: number) => Array.from({ length: n }, () => px).flat();

/** 2x2 の赤い画像 `i=1` を、セルに置く。 */
async function sendRoot(t: Terminal): Promise<void> {
  await write(t, apc("a=T,f=32,s=2,v=2,i=1,c=2,r=1", rep(RED, 4)));
}

test("animation: frames are composed from the base frame and shown for their own gap, then it loops", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { showing, advance } = playback(t);
  await sendRoot(t);
  // コマ 2: 1 コマ目の上の (1, 1) だけ緑。コマ 3: 下地は透明な黒（c を省く）で、左上だけ赤。
  await write(t, apc("a=f,f=32,s=1,v=1,i=1,c=1,x=1,y=1,z=100", GREEN));
  await write(t, apc("a=f,f=32,s=1,v=1,i=1,z=200", RED));
  // 根の表示時間は a=a で決める。回し始める。
  await write(t, apc("a=a,i=1,r=1,z=50,s=3"));
  const frame1 = rep(RED, 4);
  const frame2 = [...RED, ...RED, ...RED, ...GREEN];
  const frame3 = [...RED, ...rep(CLEAR, 3)];
  await showing(frame1);
  await advance(49);
  await showing(frame1);
  await advance(1);
  await showing(frame2);
  await advance(99);
  await showing(frame2);
  await advance(1);
  await showing(frame3);
  await advance(200);
  // 最後のコマの次は、最初に戻る
  await showing(frame1);
  t.dispose();
});

test("animation: a=a stops, sets the current frame, and counts loops", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { showing, advance, flush, frames } = playback(t);
  await sendRoot(t);
  await write(t, apc("a=f,f=32,s=2,v=2,i=1,z=10", rep(GREEN, 4)));
  const red = rep(RED, 4);
  const green = rep(GREEN, 4);
  await write(t, apc("a=a,i=1,r=1,z=10"));
  await showing(red);
  // 止まっている間は、時間が過ぎても変わらず、次のフレームも頼まない
  await advance(1000);
  await showing(red);
  flush();
  assert.equal(frames.length, 0);
  // c= で今のコマを変える（止まったまま）
  await write(t, apc("a=a,i=1,c=2"));
  await showing(green);
  await advance(1000);
  await showing(green);
  // v=2 は 2 - 1 = 1 回。2 コマを 1 周すると止まる
  await write(t, apc("a=a,i=1,c=1,s=3,v=2"));
  await showing(red);
  await advance(10);
  await showing(green);
  await advance(10);
  await advance(10);
  await showing(green);
  assert.equal(renderSource(stateOf(t)).animationInfo(1)[2], 1);
  // v=1 は回し続ける
  await write(t, apc("a=a,i=1,c=1,s=3,v=1"));
  await showing(red);
  await advance(10);
  await showing(green);
  await advance(10);
  await showing(red);
  await advance(10);
  await showing(green);
  await write(t, apc("a=a,i=1,s=1"));
  await advance(500);
  await showing(green);
  t.dispose();
});

test("animation: a gapless frame is skipped, and z=0 keeps the earlier gap", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { showing, advance } = playback(t);
  await sendRoot(t);
  await write(t, apc("a=f,f=32,s=2,v=2,i=1,z=-1", rep(GREEN, 4)));
  await write(t, apc("a=f,f=32,s=2,v=2,i=1,z=20", rep(CLEAR, 4)));
  await write(t, apc("a=a,i=1,r=1,z=10,s=3"));
  // z=0 は、指定なしと同じ（20 のまま）
  await write(t, apc("a=a,i=1,r=3,z=0"));
  await showing(rep(RED, 4));
  await advance(10);
  // コマ 2 は見せずに、コマ 3 へ
  await showing(rep(CLEAR, 4));
  await advance(19);
  await showing(rep(CLEAR, 4));
  await advance(1);
  await showing(rep(RED, 4));
  t.dispose();
});

test("animation: r edits a frame, X=1 overwrites instead of blending, Y fills the background", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { showing, advance } = playback(t);
  await sendRoot(t);
  const half = [0, 0, 255, 128];
  // コマ 2: 背景は 0xff000080（半透明の赤）。そこへ左上に半透明の青をアルファ合成
  await write(t, apc("a=f,f=32,s=1,v=1,i=1,Y=4278190208,z=10", half));
  await write(t, apc("a=a,i=1,r=1,z=10,s=3"));
  await showing(rep(RED, 4));
  await advance(10);
  // 背景の赤（128 / 255）の上に青（128 / 255）を重ねる: 出力のアルファ 128 + 128 * 127 / 255 = 191.7
  const bg = [255, 0, 0, 128];
  const blended = [85, 0, 170, 192];
  await showing([...blended, ...bg, ...bg, ...bg]);
  // r=2 で同じコマを編集する（下地はそのコマ自身）。X=1 は置き換え
  await write(t, apc("a=f,f=32,s=1,v=1,i=1,r=2,x=1,y=1,X=1", half));
  await advance(0);
  await showing([...blended, ...bg, ...bg, ...half]);
  t.dispose();
});

test("animation: a=c composes a rectangle of one frame onto another", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { showing, advance } = playback(t);
  await sendRoot(t);
  await write(t, apc("a=f,f=32,s=2,v=2,i=1,z=10", rep(GREEN, 4)));
  await write(t, apc("a=a,i=1,r=1,z=10,s=3"));
  // 仕様の形: コマ 2 の (1, 0) の 1x2 の四角を、コマ 1 の (0, 0) へ（置き換え）
  await write(t, apc("a=c,i=1,r=2,c=1,w=1,h=2,X=1,Y=0,x=0,y=0,C=1"));
  await showing([...GREEN, ...RED, ...GREEN, ...RED]);
  await advance(10);
  await showing(rep(GREEN, 4));
  t.dispose();
});

test("animation: zlib frame data is inflated, and a frame that cannot be read leaves the base as it is", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { showing, advance, inflateLimits } = playback(t);
  await sendRoot(t);
  const z = deflateSync(Buffer.from(rep(GREEN, 4)));
  await write(t, apc("a=f,f=32,s=2,v=2,i=1,o=z,c=1,z=10", z));
  // 長さが合わない圧縮データ: 読めないので、コマは下地のまま
  await write(
    t,
    apc("a=f,f=32,s=2,v=2,i=1,o=z,c=1,z=10", deflateSync(Buffer.from([1, 2, 3]))),
  );
  await write(t, apc("a=a,i=1,r=1,z=10,s=3"));
  await showing(rep(RED, 4));
  await advance(10);
  await showing(rep(GREEN, 4));
  await advance(10);
  await showing(rep(RED, 4));
  // コマの幅×高さ（2x2、RGBA）の分だけ戻す
  assert.deepEqual(inflateLimits, [16, 16]);
  t.dispose();
});

test("animation: PNG frames are read with the decoder's toRgba", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { showing, advance } = playback(t);
  await write(t, apc("a=T,f=32,s=1,v=1,i=1,c=1,r=1", GREEN));
  // 1x1 の PNG（読み解きは pixelDecoder が赤を返す）。ヘッダーだけ本物に見えればよい
  const png = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44,
    0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0,
  ];
  await write(t, apc("a=f,f=100,i=1,z=10", png));
  await write(t, apc("a=a,i=1,r=1,z=10,s=3"));
  await showing(GREEN);
  await advance(10);
  await showing(RED);
  t.dispose();
});

test("animation: a=c within one frame composes rectangles that do not overlap", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { showing, advance } = playback(t);
  await sendRoot(t);
  await write(t, apc("a=f,f=32,s=2,v=2,i=1,z=10", [...GREEN, ...RED, ...RED, ...RED]));
  await write(t, apc("a=a,i=1,r=1,z=10,s=3"));
  await showing(rep(RED, 4));
  await advance(10);
  await showing([...GREEN, ...RED, ...RED, ...RED]);
  // コマ 2 の左の列を、同じコマの右の列へ
  await write(t, apc("a=c,i=1,r=2,c=2,w=1,h=2,X=0,Y=0,x=1,y=0,C=1"));
  await showing([...GREEN, ...GREEN, ...RED, ...RED]);
  t.dispose();
});

test("animation: a deleted frame is not shown, and the frames after it move up", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const { showing, advance } = playback(t);
  const BLUE = [0, 0, 255, 255];
  await sendRoot(t);
  await write(t, apc("a=f,f=32,s=2,v=2,i=1,z=10", rep(GREEN, 4)));
  await write(t, apc("a=f,f=32,s=2,v=2,i=1,z=10", rep(BLUE, 4)));
  await write(t, apc("a=a,i=1,r=1,z=10,s=3"));
  await showing(rep(RED, 4));
  await advance(10);
  await showing(rep(GREEN, 4));
  // 見せているコマ 2 を消すと、次のコマがその番号になる
  await write(t, apc("a=d,d=f,i=1,r=2"));
  await showing(rep(BLUE, 4));
  await advance(10);
  await showing(rep(RED, 4));
  // 根を消しても、残ったコマを見せる
  await write(t, apc("a=d,d=f,i=1,r=1"));
  await showing(rep(BLUE, 4));
  t.dispose();
});
