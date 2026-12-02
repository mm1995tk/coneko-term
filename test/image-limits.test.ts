import assert from "node:assert/strict";
import { test } from "node:test";
import { deflateSync } from "node:zlib";
import {
  browserImageDecoder,
  DEFAULT_IMAGE_LIMITS,
  ImageCache,
  type DrawableImage,
  type ImageDecoder,
  type ImageSource,
} from "../dist/index.js";

interface Bitmap extends DrawableImage {
  closed: boolean;
}

interface FakeImage {
  serial: number;
  format: number;
  compressed: boolean;
  width: number;
  height: number;
  data: Uint8Array;
  /** アニメーションの状態（`ImageSource.animationInfo`）と、コマを作る操作。 */
  anim?: { info: number[]; ops: { op: number[]; data: Uint8Array }[] };
}

/** `Terminal` の代わりに、画像を直に渡す `ImageSource`。 */
function fakeSource() {
  const images = new Map<number, FakeImage>();
  const source: ImageSource = {
    imageSerials: () => [...images].flatMap(([id, img]) => [id, img.serial]),
    imageInfo: (id) => {
      const img = images.get(id);
      return img ? [img.serial, img.format, img.compressed ? 1 : 0, img.width, img.height] : [];
    },
    imageData: (id) => images.get(id)?.data ?? new Uint8Array(),
    animationInfo: (id) => images.get(id)?.anim?.info ?? [],
    animationStep: () => false,
    frameOp: (id, i) => images.get(id)?.anim?.ops[i]?.op ?? [],
    frameOpData: (id, i) => images.get(id)?.anim?.ops[i]?.data ?? new Uint8Array(),
  };
  return { images, source };
}

/** 呼ばれた読み解きを数え、`Bitmap` を返す `ImageDecoder`。`inflate` は本物。 */
function fakeDecoder() {
  const calls = { inflate: 0, fromPng: 0, fromRgba: 0, toRgba: 0 };
  const bitmaps: Bitmap[] = [];
  const make = (width: number, height: number): Bitmap => {
    const b = {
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
      calls.inflate++;
      return browserImageDecoder.inflate(bytes, limit);
    },
    async fromPng() {
      calls.fromPng++;
      return make(1, 1);
    },
    async fromRgba(_rgba, width, height) {
      calls.fromRgba++;
      return make(width, height);
    },
    async toRgba() {
      calls.toRgba++;
      return { rgba: new Uint8ClampedArray(4), width: 1, height: 1 };
    },
  };
  return { decoder, calls, bitmaps };
}

/** 読み解きが終わるのを待つ。 */
const settle = () => new Promise((resolve) => setTimeout(resolve, 10));

/** 幅 `width`、高さ `height` の RGBA の画像。 */
function rgba(serial: number, width: number, height: number): FakeImage {
  return {
    serial,
    format: 1,
    compressed: false,
    width,
    height,
    data: new Uint8Array(width * height * 4),
  };
}

/** IHDR だけの PNG。 */
function png(width: number, height: number): Uint8Array {
  const b = new Uint8Array(29);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  const view = new DataView(b.buffer);
  view.setUint32(16, width);
  view.setUint32(20, height);
  return b;
}

test("image limits: the defaults are 4096 x 4096 pixels per image and 256 MiB in all", () => {
  assert.equal(DEFAULT_IMAGE_LIMITS.maxPixels, 4096 * 4096);
  assert.equal(DEFAULT_IMAGE_LIMITS.maxBytes, 256 * 1024 * 1024);
  assert.equal(DEFAULT_IMAGE_LIMITS.maxAnimationBytes, 64 * 1024 * 1024);
});

test("image limits: an RGB or RGBA image with more pixels than the limit is not drawn, and not inflated", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls } = fakeDecoder();
  const cache = new ImageCache(source, decoder, () => {}, { maxPixels: 100 });
  images.set(1, { ...rgba(1, 11, 10), compressed: true, data: deflateSync(Buffer.alloc(440)) });
  images.set(2, { ...rgba(1, 10, 11), format: 0, data: new Uint8Array(330) });
  images.set(3, rgba(1, 10, 10));
  cache.get(1);
  cache.get(2);
  cache.get(3);
  await settle();
  assert.equal(cache.get(1), undefined);
  assert.equal(cache.get(2), undefined);
  assert.ok(cache.get(3), "an image at the limit is drawn");
  assert.deepEqual(calls, { inflate: 0, fromPng: 0, fromRgba: 1, toRgba: 0 });
});

test("image limits: a PNG is checked by the size in its header before it is decoded", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls } = fakeDecoder();
  const cache = new ImageCache(source, decoder, () => {}, { maxPixels: 100 });
  const big = { serial: 1, format: 2, compressed: false, width: 0, height: 0, data: png(11, 10) };
  images.set(1, big);
  images.set(2, { ...big, compressed: true, data: deflateSync(png(10, 11)) });
  images.set(3, { ...big, data: new Uint8Array(29) }); // ヘッダーが読めない
  images.set(4, { ...big, data: png(10, 10) });
  for (const id of [1, 2, 3, 4]) cache.get(id);
  await settle();
  assert.equal(cache.get(1), undefined);
  assert.equal(cache.get(2), undefined);
  assert.equal(cache.get(3), undefined);
  assert.ok(cache.get(4));
  assert.equal(calls.fromPng, 1);
});

test("image limits: over the total, the image used longest ago is dropped and not decoded again until it fits", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls, bitmaps } = fakeDecoder();
  // 10x10 の RGBA（400 バイト）が 2 つまで
  const cache = new ImageCache(source, decoder, () => {}, { maxBytes: 800 });
  for (const id of [1, 2, 3]) images.set(id, rgba(1, 10, 10));
  cache.get(1);
  await settle();
  cache.get(2);
  await settle();
  cache.get(1); // 1 を使ったので、いちばん長く使っていないのは 2
  cache.get(3);
  await settle();
  assert.equal(cache.usedBytes(), 800);
  assert.deepEqual(
    bitmaps.map((b) => b.closed),
    [false, true, false],
    "2 is dropped",
  );
  // 2 を読み解き直すと上限を超えるので、読み解き直さない（描くたびにほかを捨て合わない）
  assert.equal(cache.get(2), undefined);
  await settle();
  assert.equal(calls.fromRgba, 3);
  // 3 が消えれば、2 は収まるので読み解き直す
  images.delete(3);
  cache.sync();
  assert.equal(cache.usedBytes(), 400);
  cache.get(2);
  await settle();
  assert.ok(cache.get(2));
  assert.equal(calls.fromRgba, 4);
  assert.equal(cache.usedBytes(), 800);
  cache.dispose();
  assert.equal(cache.usedBytes(), 0);
});

test("image limits: an animation whose frames go over the limit keeps only its base image", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let ready = 0;
  // 2x2 の RGBA のコマ（16 バイト）が 2 つまで
  const cache = new ImageCache(source, decoder, () => ready++, { maxAnimationBytes: 32 });
  // 操作: [種類 0, 作るコマ, 下地の種類 2（1 色）, 色, x, y, 幅, 高さ, 置き換え, 形式, 圧縮]
  const op = (target: number) => ({
    op: [0, target, 2, 0, 0, 0, 2, 2, 1, 1, 0],
    data: new Uint8Array(16),
  });
  images.set(1, {
    ...rgba(1, 2, 2),
    anim: { info: [3, 1, 3, 40, 2], ops: [op(2), op(3)] },
  });
  cache.get(1);
  await settle();
  // コマが 3 つ（48 バイト）になったので、コマを捨てた。根だけを通常の画像として描く
  assert.ok(ready > 0);
  cache.get(1);
  await settle();
  const image = cache.get(1);
  assert.ok(image);
  assert.equal(image.width, 2);
  assert.equal(cache.usedBytes(), 16);
});
