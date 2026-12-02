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

test("image limits: over the total, the image used longest ago is dropped, but not one used in the same draw", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls, bitmaps } = fakeDecoder();
  // 10x10 の RGBA（400 バイト）が 2 つまで
  const cache = new ImageCache(source, decoder, () => {}, { maxBytes: 800 });
  for (const id of [1, 2, 3]) images.set(id, rgba(1, 10, 10));
  /** 1 回の描画で、`ids` の画像を頼む。 */
  const draw = async (...ids: number[]) => {
    cache.sync();
    const out = ids.map((id) => cache.get(id));
    await settle();
    return out;
  };
  await draw(1);
  await draw(2);
  await draw(1);
  await draw(1, 3); // 2 はこの描画でも 1 つ前の描画でも使っていないので、捨てて 3 を読み解く
  assert.equal(cache.usedBytes(), 800);
  assert.deepEqual(
    bitmaps.map((b) => b.closed),
    [false, true, false],
    "2 is dropped",
  );
  // 同じ描画で使った 1 と 3 は捨てない（捨て合って、描くたびに読み解き直し続けない）
  for (let i = 0; i < 5; i++) {
    const [one, three, two] = await draw(1, 3, 2);
    assert.ok(one && three);
    assert.equal(two, undefined);
  }
  assert.equal(calls.fromRgba, 3);
  // 2 だけを描き続けるなら、使わなくなった 1 を捨てて、2 を読み解き直す
  await draw(2);
  await draw(2);
  const [two] = await draw(2);
  assert.ok(two);
  assert.equal(calls.fromRgba, 4);
  assert.equal(bitmaps[0].closed, true);
  assert.equal(cache.usedBytes(), 800);
  cache.dispose();
  assert.equal(cache.usedBytes(), 0);
});

test("image limits: images being decoded count toward the total, so no more than fits are decoded at once", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls } = fakeDecoder();
  const cache = new ImageCache(source, decoder, () => {}, { maxBytes: 800 });
  for (let id = 1; id <= 100; id++) images.set(id, rgba(1, 10, 10));
  cache.sync();
  for (let id = 1; id <= 100; id++) cache.get(id);
  // 読み解きを始めた時点で、見込みの大きさを数えている
  assert.equal(cache.usedBytes(), 800);
  await settle();
  assert.equal(calls.fromRgba, 2);
  assert.equal(cache.usedBytes(), 800);
});

test("image limits: an image larger than the total by itself is not drawn", async () => {
  const { images, source } = fakeSource();
  const { decoder, bitmaps } = fakeDecoder();
  const cache = new ImageCache(source, decoder, () => {}, { maxBytes: 100 });
  images.set(1, rgba(1, 10, 10));
  cache.sync();
  cache.get(1);
  await settle();
  assert.equal(cache.get(1), undefined);
  assert.equal(cache.usedBytes(), 0);
  assert.ok(bitmaps.every((b) => b.closed));
});

test("image limits: when the frame being shown is made again, the old picture is closed and not counted", async () => {
  const { images, source } = fakeSource();
  const { decoder, bitmaps } = fakeDecoder();
  const cache = new ImageCache(source, decoder, () => {});
  // 操作: [種類 0, 作るコマ, 下地の種類 2（1 色）, 色, x, y, 幅, 高さ, 置き換え, 形式, 圧縮]
  const op = (target: number) => ({
    op: [0, target, 2, 0, 0, 0, 2, 2, 1, 1, 0],
    data: new Uint8Array(16),
  });
  const anim = { info: [2, 1, 1, 40, 1], ops: [op(2)] };
  images.set(1, { ...rgba(1, 2, 2), anim });
  const draw = async () => {
    cache.sync();
    cache.get(1);
    await settle();
    cache.get(1);
    await settle();
  };
  await draw();
  // 見せているコマ 1 を、操作で作り直し続ける
  for (let i = 0; i < 5; i++) {
    anim.ops.push(op(1));
    anim.info[4] = anim.ops.length;
    await draw();
  }
  // 新しい絵ができたあと、もう一度描くと、新しい絵に差し替わる
  await draw();
  const open = bitmaps.filter((b) => !b.closed);
  assert.equal(open.length, 1, "only the picture being shown is open");
  // コマ 2 つ（16 バイトずつ）と、見せている絵（16 バイト）
  assert.equal(cache.usedBytes(), 48);
  cache.dispose();
  assert.ok(bitmaps.every((b) => b.closed));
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

test("image limits: two animations shown together that do not fit are not dropped and decoded again over and over", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls } = fakeDecoder();
  let ready = 0;
  // 2x2 のコマ 2 つと絵（48 バイト）のアニメーションが 1 つだけ収まる
  const cache = new ImageCache(source, decoder, () => ready++, { maxBytes: 80 });
  const op = { op: [0, 2, 2, 0, 0, 0, 2, 2, 1, 1, 0], data: new Uint8Array(16) };
  for (const id of [1, 2]) {
    images.set(id, { ...rgba(1, 2, 2), anim: { info: [2, 1, 1, 40, 1], ops: [op] } });
  }
  const draw = async () => {
    cache.sync();
    const out = [cache.get(1), cache.get(2)];
    await settle();
    return out;
  };
  for (let i = 0; i < 10; i++) await draw();
  const decoded = calls.fromRgba;
  const before = ready;
  for (let i = 0; i < 30; i++) await draw();
  // 落ち着いたら、もう読み解かず、描き直しも頼まない
  assert.equal(calls.fromRgba, decoded);
  assert.equal(ready, before);
  const [one, two] = await draw();
  assert.ok(one || two, "one of them is drawn");
  assert.ok(cache.usedBytes() <= 80);
});

test("image limits: when a decode fails, its share is given back and a redraw is asked for", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let ready = 0;
  const cache = new ImageCache(source, decoder, () => ready++, { maxBytes: 16 });
  images.set(1, { ...rgba(1, 2, 2), data: new Uint8Array(3) }); // 長さが合わず、読み解けない
  images.set(2, rgba(1, 2, 2));
  cache.sync();
  cache.get(1);
  cache.get(2); // 場所が無いので、まだ読み解かない
  await settle();
  assert.ok(ready > 0);
  assert.equal(cache.usedBytes(), 0);
  cache.sync();
  cache.get(1);
  cache.get(2);
  await settle();
  assert.ok(cache.get(2));
});

test("image limits: a decode still running counts toward the total even after its image is dropped", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  // 読み解きが終わるのを、こちらで決める
  const waiting: (() => void)[] = [];
  let running = 0;
  let most = 0;
  const slow: ImageDecoder = {
    ...decoder,
    async fromRgba(rgba, width, height) {
      running++;
      most = Math.max(most, running);
      await new Promise<void>((resolve) => waiting.push(resolve));
      running--;
      return decoder.fromRgba(rgba, width, height);
    },
  };
  const cache = new ImageCache(source, slow, () => {}, { maxBytes: 16 });
  for (let id = 1; id <= 20; id++) images.set(id, rgba(1, 2, 2));
  // 描画ごとに別の画像を頼む
  for (let id = 1; id <= 20; id++) {
    cache.sync();
    cache.sync();
    cache.get(id);
    await settle();
  }
  assert.equal(most, 1);
  assert.ok(cache.usedBytes() <= 16);
  for (const resolve of waiting.splice(0)) resolve();
  await settle();
});

test("image limits: when only images shown in the previous draw are in the way, a redraw is asked for", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let ready = 0;
  const cache = new ImageCache(source, decoder, () => ready++, { maxBytes: 16 });
  images.set(1, rgba(1, 2, 2));
  images.set(2, rgba(1, 2, 2));
  cache.sync();
  cache.get(1);
  await settle();
  assert.ok(cache.get(1));
  // スクロールで 1 が見えなくなり、2 だけを描く。1 は 1 つ前の描画で使ったので、まだ捨てない
  ready = 0;
  cache.sync();
  assert.equal(cache.get(2), undefined);
  cache.get(2);
  await Promise.resolve(); // 描画が終わってから決める
  assert.equal(ready, 1, "a redraw is asked for once");
  // 頼まれた次の描画で、1 を捨てて 2 を読み解く
  cache.sync();
  cache.get(2);
  await settle();
  assert.ok(cache.get(2));
});

test("image limits: making the picture of an animation frame counts toward the total until it is done", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  const waiting: (() => void)[] = [];
  let running = 0;
  let most = 0;
  let slowFrames = false;
  const slow: ImageDecoder = {
    ...decoder,
    async fromRgba(rgba, width, height) {
      if (slowFrames) {
        running++;
        most = Math.max(most, running);
        await new Promise<void>((resolve) => waiting.push(resolve));
        running--;
      }
      return decoder.fromRgba(rgba, width, height);
    },
  };
  // 2x2 のコマ 2 つ（32 バイト）と、絵を作る間の 32 バイト
  const cache = new ImageCache(source, slow, () => {}, { maxBytes: 64 });
  const op = { op: [0, 2, 2, 0, 0, 0, 2, 2, 1, 1, 0], data: new Uint8Array(16) };
  slowFrames = true;
  for (let id = 1; id <= 10; id++) {
    images.set(id, { ...rgba(1, 2, 2), anim: { info: [2, 1, 1, 40, 1], ops: [op] } });
    cache.sync();
    cache.get(id);
    await settle();
    cache.get(id);
    await settle();
    images.delete(id); // 前のアニメーションを消す
  }
  assert.ok(most <= 1, `at most one picture is made at once (${most})`);
  assert.ok(cache.usedBytes() <= 64);
  for (const resolve of waiting.splice(0)) resolve();
  await settle();
});

test("image limits: an animation waiting for room does not ask for redraws over and over", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let ready = 0;
  // 2x2 のコマ 2 つと絵 1 つ（48 バイト）に、絵にする間の見込み（16 バイト）を足した大きさ
  const cache = new ImageCache(source, decoder, () => ready++, { maxBytes: 64 });
  const op = (target: number) => ({
    op: [0, target, 2, 0, 0, 0, 2, 2, 1, 1, 0],
    data: new Uint8Array(16),
  });
  const anim = { info: [2, 1, 1, 40, 1], ops: [op(2)] };
  images.set(1, { ...rgba(1, 2, 2), anim });
  const draw = async () => {
    cache.sync();
    cache.get(1);
    await settle();
  };
  for (let i = 0; i < 5; i++) await draw();
  assert.ok(cache.get(1));
  // コマを編集する操作を足しても、場所が無いので当てられない。描き直しを頼み続けない
  anim.ops.push(op(1));
  anim.info[4] = anim.ops.length;
  await draw();
  await draw();
  const before = ready;
  for (let i = 0; i < 10; i++) await draw();
  assert.equal(ready, before);
  assert.ok(cache.usedBytes() <= 64);
});

test("image limits: an animation frame op counts the new frame it makes while it runs", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  const waiting: (() => void)[] = [];
  let hold = false;
  const slow: ImageDecoder = {
    ...decoder,
    async toRgba(bitmap) {
      if (hold) await new Promise<void>((resolve) => waiting.push(resolve));
      return decoder.toRgba!(bitmap);
    },
  };
  const cache = new ImageCache(source, slow, () => {}, { maxBytes: 1024 });
  // 2x2 の PNG を置いて、2 つ目のコマを作る操作
  const op = { op: [0, 2, 2, 0, 0, 0, 2, 2, 1, 2, 0], data: png(2, 2) };
  images.set(1, { ...rgba(1, 2, 2), anim: { info: [2, 1, 1, 40, 1], ops: [op] } });
  hold = true;
  cache.sync();
  cache.get(1);
  await settle();
  // 根（16）と、作るコマ（16）と、読み解く PNG（16）
  assert.equal(waiting.length, 1);
  assert.equal(cache.usedBytes(), 48);
  hold = false;
  for (const resolve of waiting.splice(0)) resolve();
  await settle();
});
