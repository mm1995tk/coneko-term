import assert from "node:assert/strict";
import { test } from "node:test";
import { deflateSync } from "node:zlib";
import {
  browserImageDecoder,
  createImageCache,
  DEFAULT_IMAGE_LIMITS,
  disposeImageCache,
  getImage,
  syncImageCache,
  tickImage,
  usedImageBytes,
  type DrawableImage,
  type ImageDecoder,
  type ImageSource,
} from "../dist/images.js";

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

/**
 * `done` が true になるまで（長くても 2 秒）待つ。圧縮した画像の読み解きは本物の zlib で
 * 戻すので、CI のように混んでいると `settle` の 10 ミリ秒では終わらないことがある。
 */
const until = async (done: () => boolean) => {
  for (let i = 0; i < 400 && !done(); i++) {
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
};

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
  const cache = createImageCache(source, decoder, () => {}, { maxPixels: 100 });
  images.set(1, { ...rgba(1, 11, 10), compressed: true, data: deflateSync(Buffer.alloc(440)) });
  images.set(2, { ...rgba(1, 10, 11), format: 0, data: new Uint8Array(330) });
  images.set(3, rgba(1, 10, 10));
  getImage(cache, 1);
  getImage(cache, 2);
  getImage(cache, 3);
  await settle();
  assert.equal(getImage(cache, 1), undefined);
  assert.equal(getImage(cache, 2), undefined);
  assert.ok(getImage(cache, 3), "an image at the limit is drawn");
  assert.deepEqual(calls, { inflate: 0, fromPng: 0, fromRgba: 1, toRgba: 0 });
});

test("image limits: a PNG is checked by the size in its header before it is decoded", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls } = fakeDecoder();
  const cache = createImageCache(source, decoder, () => {}, { maxPixels: 100 });
  const big = { serial: 1, format: 2, compressed: false, width: 0, height: 0, data: png(11, 10) };
  images.set(1, big);
  images.set(2, { ...big, compressed: true, data: deflateSync(png(10, 11)) });
  images.set(3, { ...big, data: new Uint8Array(29) }); // ヘッダーが読めない
  images.set(4, { ...big, data: png(10, 10) });
  for (const id of [1, 2, 3, 4]) getImage(cache, id);
  await settle();
  assert.equal(getImage(cache, 1), undefined);
  assert.equal(getImage(cache, 2), undefined);
  assert.equal(getImage(cache, 3), undefined);
  assert.ok(getImage(cache, 4));
  assert.equal(calls.fromPng, 1);
});

test("image limits: over the total, the image used longest ago is dropped, but not one used in the same draw", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls, bitmaps } = fakeDecoder();
  // 10x10 の RGBA（400 バイト）が 2 つまで
  const cache = createImageCache(source, decoder, () => {}, { maxBytes: 800 });
  for (const id of [1, 2, 3]) images.set(id, rgba(1, 10, 10));
  /** 1 回の描画で、`ids` の画像を頼む。 */
  const draw = async (...ids: number[]) => {
    syncImageCache(cache);
    const out = ids.map((id) => getImage(cache, id));
    await settle();
    return out;
  };
  await draw(1);
  await draw(2);
  await draw(1);
  await draw(1, 3); // 2 はこの描画でも 1 つ前の描画でも使っていないので、捨てて 3 を読み解く
  assert.equal(usedImageBytes(cache), 800);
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
  assert.equal(usedImageBytes(cache), 800);
  disposeImageCache(cache);
  assert.equal(usedImageBytes(cache), 0);
});

test("image limits: images being decoded count toward the total, so no more than fits are decoded at once", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls } = fakeDecoder();
  const cache = createImageCache(source, decoder, () => {}, { maxBytes: 800 });
  for (let id = 1; id <= 100; id++) images.set(id, rgba(1, 10, 10));
  syncImageCache(cache);
  for (let id = 1; id <= 100; id++) getImage(cache, id);
  // 読み解きを始めた時点で、見込みの大きさを数えている
  assert.equal(usedImageBytes(cache), 800);
  await settle();
  assert.equal(calls.fromRgba, 2);
  assert.equal(usedImageBytes(cache), 800);
});

test("image limits: an image larger than the total by itself is not drawn, and not decoded", async () => {
  const { images, source } = fakeSource();
  const { decoder, bitmaps, calls } = fakeDecoder();
  const cache = createImageCache(source, decoder, () => {}, { maxBytes: 100 });
  images.set(1, rgba(1, 10, 10));
  syncImageCache(cache);
  getImage(cache, 1);
  await settle();
  assert.equal(getImage(cache, 1), undefined);
  assert.equal(usedImageBytes(cache), 0);
  assert.equal(calls.fromRgba, 0);
  assert.ok(bitmaps.every((b) => b.closed));
});

test("image limits: when the frame being shown is made again, the old picture is closed", async () => {
  const { images, source } = fakeSource();
  const { decoder, bitmaps } = fakeDecoder();
  const cache = createImageCache(source, decoder, () => {});
  // 操作: [種類 0, 作るコマ, 下地の種類 2（1 色）, 色, x, y, 幅, 高さ, 置き換え, 形式, 圧縮]
  const op = (target: number) => ({
    op: [0, target, 2, 0, 0, 0, 2, 2, 1, 1, 0],
    data: new Uint8Array(16),
  });
  const anim = { info: [2, 1, 1, 40, 1], ops: [op(2)] };
  images.set(1, { ...rgba(1, 2, 2), anim });
  const draw = async () => {
    syncImageCache(cache);
    getImage(cache, 1);
    await settle();
    getImage(cache, 1);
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
  // アニメーションは、コマと絵に使いうる大きさ（根 16 バイト x (コマ 1000 + 絵 10)）を予約して数える
  assert.equal(usedImageBytes(cache), 16 * 1010);
  disposeImageCache(cache);
  assert.ok(bitmaps.every((b) => b.closed));
});

test("image limits: an animation whose frames go over the limit keeps only its base image", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let ready = 0;
  // 2x2 の RGBA のコマ（16 バイト）が 2 つまで（絵 10 枚の分の 160 バイトを先に取る）
  const cache = createImageCache(source, decoder, () => ready++, { maxAnimationBytes: 192 });
  // 操作: [種類 0, 作るコマ, 下地の種類 2（1 色）, 色, x, y, 幅, 高さ, 置き換え, 形式, 圧縮]
  const op = (target: number) => ({
    op: [0, target, 2, 0, 0, 0, 2, 2, 1, 1, 0],
    data: new Uint8Array(16),
  });
  images.set(1, {
    ...rgba(1, 2, 2),
    anim: { info: [3, 1, 3, 40, 2], ops: [op(2), op(3)] },
  });
  getImage(cache, 1);
  await settle();
  // コマが 3 つ（48 バイト）になったので、コマを捨てた。根だけを通常の画像として描く
  assert.ok(ready > 0);
  getImage(cache, 1);
  await settle();
  const image = getImage(cache, 1);
  assert.ok(image);
  assert.equal(image.width, 2);
  assert.equal(usedImageBytes(cache), 16);
  // 絵はもう変わらないので、回し続けない（info の再生の状態は 3 のまま）
  assert.equal(tickImage(cache, 1, 0), false);
  assert.equal(tickImage(cache, 1, 1000), false);
});

test("image limits: when a decode fails, its share is given back and a redraw is asked for", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let ready = 0;
  const cache = createImageCache(source, decoder, () => ready++, { maxBytes: 16 });
  images.set(1, { ...rgba(1, 2, 2), data: new Uint8Array(3) }); // 長さが合わず、読み解けない
  images.set(2, rgba(1, 2, 2));
  syncImageCache(cache);
  getImage(cache, 1);
  getImage(cache, 2); // 場所が無いので、まだ読み解かない
  await settle();
  assert.ok(ready > 0);
  assert.equal(usedImageBytes(cache), 0);
  syncImageCache(cache);
  getImage(cache, 1);
  getImage(cache, 2);
  await settle();
  assert.ok(getImage(cache, 2));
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
  const cache = createImageCache(source, slow, () => {}, { maxBytes: 16 });
  for (let id = 1; id <= 20; id++) images.set(id, rgba(1, 2, 2));
  // 描画ごとに別の画像を頼む
  for (let id = 1; id <= 20; id++) {
    syncImageCache(cache);
    syncImageCache(cache);
    getImage(cache, id);
    await settle();
  }
  assert.equal(most, 1);
  assert.ok(usedImageBytes(cache) <= 16);
  for (const resolve of waiting.splice(0)) resolve();
  await settle();
});

test("image limits: when only images shown in the previous draw are in the way, a redraw is asked for", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let ready = 0;
  const cache = createImageCache(source, decoder, () => ready++, { maxBytes: 16 });
  images.set(1, rgba(1, 2, 2));
  images.set(2, rgba(1, 2, 2));
  syncImageCache(cache);
  getImage(cache, 1);
  await settle();
  assert.ok(getImage(cache, 1));
  // スクロールで 1 が見えなくなり、2 だけを描く。1 は 1 つ前の描画で使ったので、まだ捨てない
  ready = 0;
  syncImageCache(cache);
  assert.equal(getImage(cache, 2), undefined);
  getImage(cache, 2);
  await Promise.resolve(); // 描画が終わってから決める
  assert.equal(ready, 1, "a redraw is asked for once");
  // 頼まれた次の描画で、1 を捨てて 2 を読み解く
  syncImageCache(cache);
  getImage(cache, 2);
  await settle();
  assert.ok(getImage(cache, 2));
});

test("image limits: an image known to be too large is refused before it makes room, so no other image is dropped for it", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls } = fakeDecoder();
  // 2x2 の画像 1 つ（16 バイト）でいっぱい。画像 1 つは 4 画素まで
  const cache = createImageCache(source, decoder, () => {}, { maxBytes: 16 });
  images.set(1, rgba(1, 2, 2));
  images.set(2, rgba(2, 3, 3));
  syncImageCache(cache);
  getImage(cache, 1);
  await settle();
  // 画像 1 を使わない描画を 2 回はさむ（捨ててよい画像になる）
  syncImageCache(cache);
  syncImageCache(cache);
  getImage(cache, 2);
  await settle();
  assert.equal(getImage(cache, 2), undefined);
  assert.equal(usedImageBytes(cache), 16);
  assert.ok(getImage(cache, 1), "the image that fits is kept");
  assert.equal(calls.fromRgba, 1);
});

test("image limits: a PNG being decoded counts by the size in its header", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  const waiting: (() => void)[] = [];
  const slow: ImageDecoder = {
    ...decoder,
    async fromPng(bytes) {
      await new Promise<void>((resolve) => waiting.push(resolve));
      return decoder.fromPng(bytes);
    },
  };
  // 2x2 の PNG 1 つ（16 バイト）でいっぱい。`imageInfo` の幅と高さは 0
  const cache = createImageCache(source, slow, () => {}, { maxBytes: 16 });
  for (const id of [1, 2, 3]) {
    images.set(id, {
      serial: id,
      format: 2,
      compressed: false,
      width: 0,
      height: 0,
      data: png(2, 2),
    });
  }
  syncImageCache(cache);
  for (const id of [1, 2, 3]) getImage(cache, id);
  await settle();
  assert.equal(waiting.length, 1);
  assert.equal(usedImageBytes(cache), 16);
  for (const resolve of waiting.splice(0)) resolve();
  await settle();
});

test("image limits: an image sent again and again faster than it is decoded is decoded one at a time, and the newest wins", async () => {
  const { images, source } = fakeSource();
  const { decoder, bitmaps } = fakeDecoder();
  const waiting: (() => void)[] = [];
  const slow: ImageDecoder = {
    ...decoder,
    async fromRgba(pixels, width, height) {
      await new Promise<void>((resolve) => waiting.push(resolve));
      return decoder.fromRgba(pixels, width, height);
    },
  };
  const cache = createImageCache(source, slow, () => {}, { maxBytes: 100 });
  const draw = () => {
    syncImageCache(cache);
    return getImage(cache, 1);
  };
  const decodeOne = async () => {
    waiting.shift()!();
    await settle();
  };
  // 大きさで見分ける。1 つ目は 1x1、2 つ目は 1x2、…
  const send = (n: number) => images.set(1, rgba(n, 1, n));
  send(1);
  assert.equal(draw(), undefined);
  await decodeOne();
  for (const n of [2, 3, 4]) {
    send(n);
    assert.equal(draw()?.height, 1, "the last decoded picture is still drawn");
  }
  assert.equal(waiting.length, 1);
  // 読み解けた途中の画像を見せながら、次は、いちばん新しい画像を読み解く
  await decodeOne();
  assert.equal(draw()?.height, 2);
  await decodeOne();
  assert.equal(draw()?.height, 4);
  assert.equal(waiting.length, 0);
  assert.equal(usedImageBytes(cache), 16);
  assert.deepEqual(bitmaps.map((b) => b.closed), [true, true, false]);
  // 読み解く間に消えたら、残さない
  send(5);
  draw();
  images.clear();
  assert.equal(draw(), undefined);
  await decodeOne();
  assert.equal(usedImageBytes(cache), 0);
  assert.ok(bitmaps.every((b) => b.closed));
});

test("image limits: the picture kept for an image sent again is dropped when the new one cannot be drawn or needs its room", async () => {
  const { images, source } = fakeSource();
  const { decoder, bitmaps } = fakeDecoder();
  const cache = createImageCache(source, decoder, () => {}, { maxBytes: 16 });
  const draw = () => {
    syncImageCache(cache);
    return getImage(cache, 1);
  };
  images.set(1, rgba(1, 2, 2));
  draw();
  await settle();
  // 2 つは入らないので、前の絵を捨てて読み解く
  images.set(1, rgba(2, 2, 2));
  assert.equal(draw(), undefined);
  await settle();
  assert.equal(draw(), bitmaps[1]);
  // 描けない画像（大きすぎる）
  images.set(1, rgba(3, 9, 9));
  assert.equal(draw(), undefined);
  assert.equal(usedImageBytes(cache), 0);
  assert.ok(bitmaps.every((b) => b.closed));
});

/** 2x2 の RGBA の根に、1 色のコマを `frames - 1` 個足したアニメーション。 */
function animated(serial: number, frames: number): FakeImage {
  // 操作: [種類 0, 作るコマ, 下地の種類 2（1 色）, 色, x, y, 幅, 高さ, 置き換え, 形式, 圧縮]
  const ops = [];
  for (let t = 2; t <= frames; t++) {
    ops.push({ op: [0, t, 2, 0, 0, 0, 2, 2, 1, 1, 0], data: new Uint8Array(16) });
  }
  return { ...rgba(serial, 2, 2), anim: { info: [frames, 1, 3, 40, ops.length], ops } };
}

test("image limits: animations count toward the total, so many of them do not go over it", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  // アニメーション 1 つの予約は 16 x 1010 = 16160 バイト。合計は 2 つ分に少し足りない
  const cache = createImageCache(source, decoder, () => {}, { maxBytes: 30000 });
  for (let id = 1; id <= 10; id++) images.set(id, animated(1, 3));
  syncImageCache(cache);
  for (let id = 1; id <= 10; id++) getImage(cache, id);
  await settle();
  syncImageCache(cache);
  for (let id = 1; id <= 10; id++) getImage(cache, id);
  await settle();
  assert.ok(usedImageBytes(cache) <= 30000, `used ${usedImageBytes(cache)}`);
  assert.ok(getImage(cache, 1), "the first animation is drawn");
  assert.equal(getImage(cache, 2), undefined, "the second one waits for room");
  // 1 つ目を 2 回の描画で使わなければ、2 つ目のために捨てられる
  syncImageCache(cache);
  syncImageCache(cache);
  getImage(cache, 2);
  await settle();
  syncImageCache(cache);
  getImage(cache, 2);
  await settle();
  assert.ok(getImage(cache, 2));
  assert.ok(usedImageBytes(cache) <= 30000);
});

test("image limits: an animation with no room for frames besides its pictures draws only its base image", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls } = fakeDecoder();
  // 絵 10 枚の分（160 バイト）を取ると、コマ 1 つ（16 バイト）の分も残らない
  const cache = createImageCache(source, decoder, () => {}, { maxAnimationBytes: 170 });
  images.set(1, animated(1, 2));
  syncImageCache(cache);
  getImage(cache, 1);
  await settle();
  syncImageCache(cache);
  getImage(cache, 1);
  await settle();
  const image = getImage(cache, 1);
  assert.ok(image);
  assert.equal(image.width, 2);
  assert.equal(usedImageBytes(cache), 16);
  assert.equal(calls.toRgba, 0);
});

test("image limits: a compressed PNG animation holds the largest share until its base image is read, then the real one", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  const cache = createImageCache(source, decoder, () => {});
  // fakeDecoder の toRgba は 1x1（4 バイト）を返す
  images.set(1, {
    serial: 1,
    format: 2,
    compressed: true,
    width: 0,
    height: 0,
    data: new Uint8Array(deflateSync(png(1, 1))),
    anim: { info: [1, 1, 1, 40, 1], ops: [{ op: [1, 1, 1, 0, 0, 0, 0, 1, 1, 0], data: new Uint8Array() }] },
  });
  syncImageCache(cache);
  getImage(cache, 1);
  assert.equal(usedImageBytes(cache), DEFAULT_IMAGE_LIMITS.maxAnimationBytes);
  await until(() => usedImageBytes(cache) === 4 * 1010);
  assert.equal(usedImageBytes(cache), 4 * 1010);
});

test("image limits: an animation dropped while its base image is read gives its share back once", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let fail: (e: Error) => void = () => {};
  const failing: ImageDecoder = {
    ...decoder,
    inflate: () => new Promise((_, reject) => (fail = reject)),
  };
  const cache = createImageCache(source, failing, () => {});
  const anim = animated(1, 2);
  images.set(1, { ...anim, compressed: true, data: new Uint8Array(deflateSync(anim.data)) });
  syncImageCache(cache);
  getImage(cache, 1);
  assert.equal(usedImageBytes(cache), 16 * 1010);
  images.delete(1);
  syncImageCache(cache);
  // 読み解きが終わるまでは数えたまま
  assert.equal(usedImageBytes(cache), 16 * 1010);
  fail(new Error("broken"));
  await settle();
  assert.equal(usedImageBytes(cache), 0);
});

test("image limits: an animation that cannot have frames draws its base image without reserving room first", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  // 絵 10 枚の分（160 バイト）を取ると、コマ 1 つ分も残らない。合計は 180 バイト
  const cache = createImageCache(source, decoder, () => {}, { maxBytes: 180, maxAnimationBytes: 170 });
  images.set(1, rgba(1, 2, 2));
  images.set(2, animated(1, 2));
  for (let i = 0; i < 3; i++) {
    syncImageCache(cache);
    getImage(cache, 1);
    getImage(cache, 2);
    await settle();
  }
  assert.ok(getImage(cache, 1));
  assert.ok(getImage(cache, 2), "the base image of the animation is drawn");
  assert.equal(usedImageBytes(cache), 32);
});

test("image limits: an animation makes one picture at a time", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let running = 0;
  let most = 0;
  const waiting: (() => void)[] = [];
  const slow: ImageDecoder = {
    ...decoder,
    async fromRgba(px, width, height) {
      running++;
      most = Math.max(most, running);
      await new Promise<void>((resolve) => waiting.push(resolve));
      running--;
      return decoder.fromRgba(px, width, height);
    },
  };
  const cache = createImageCache(source, slow, () => {});
  const anim = animated(1, 12);
  images.set(1, anim);
  syncImageCache(cache);
  getImage(cache, 1);
  await settle();
  // 絵ができる前に、見せるコマを進めていく
  for (let frame = 1; frame <= 12; frame++) {
    anim.anim!.info[1] = frame;
    getImage(cache, 1);
    await settle();
  }
  assert.equal(most, 1);
  for (const resolve of waiting) resolve();
});

test("image limits: an animation whose base image cannot be read gives its share back and asks for a redraw", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  // toRgba が無いと、PNG の根は画素に読み解けない
  const noPixels: ImageDecoder = { ...decoder, toRgba: undefined };
  let redraws = 0;
  const cache = createImageCache(source, noPixels, () => redraws++);
  images.set(1, {
    serial: 1,
    format: 2,
    compressed: true,
    width: 0,
    height: 0,
    data: new Uint8Array(deflateSync(png(2, 2))),
    anim: { info: [2, 1, 1, 40, 1], ops: [{ op: [1, 1, 2, 0, 0, 0, 0, 1, 1, 0], data: new Uint8Array() }] },
  });
  syncImageCache(cache);
  getImage(cache, 1);
  assert.equal(usedImageBytes(cache), DEFAULT_IMAGE_LIMITS.maxAnimationBytes);
  const before = redraws;
  await until(() => usedImageBytes(cache) < DEFAULT_IMAGE_LIMITS.maxAnimationBytes && redraws > before);
  assert.ok(usedImageBytes(cache) < DEFAULT_IMAGE_LIMITS.maxAnimationBytes, `used ${usedImageBytes(cache)}`);
  assert.ok(redraws > before, "a redraw is asked for");
});

test("image limits: a frame's PNG larger than the base image is not decoded", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls } = fakeDecoder();
  const cache = createImageCache(source, decoder, () => {});
  // 根は 2 x 2。コマ 2 を、大きさを書かない 40 x 50 の PNG で作る
  const op = [0, 2, 2, 0, 0, 0, 0, 0, 1, 2, 1];
  images.set(1, {
    ...rgba(1, 2, 2),
    anim: { info: [2, 1, 3, 40, 1], ops: [{ op, data: new Uint8Array(deflateSync(png(40, 50))) }] },
  });
  for (let i = 0; i < 3; i++) {
    syncImageCache(cache);
    getImage(cache, 1);
    await settle();
  }
  assert.equal(calls.toRgba, 0);
});

test("image limits: an animation dropped while its base image is decoded keeps its share counted until the decode ends", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let finish: (() => void) | undefined;
  const slow: ImageDecoder = {
    ...decoder,
    toRgba: (bytes) =>
      new Promise((resolve) => (finish = () => resolve(decoder.toRgba!(bytes)))),
  };
  const cache = createImageCache(source, slow, () => {});
  images.set(1, {
    serial: 1,
    format: 2,
    compressed: true,
    width: 0,
    height: 0,
    data: new Uint8Array(deflateSync(png(1, 1))),
    anim: { info: [2, 1, 1, 40, 1], ops: [{ op: [1, 1, 2, 0, 0, 0, 0, 1, 1, 0], data: new Uint8Array() }] },
  });
  syncImageCache(cache);
  getImage(cache, 1);
  await until(() => finish !== undefined); // toRgba を待っている
  assert.ok(finish, "toRgba is called");
  const share = usedImageBytes(cache);
  images.delete(1);
  syncImageCache(cache);
  assert.equal(usedImageBytes(cache), share, "still counted while the decode runs");
  finish();
  await until(() => usedImageBytes(cache) === 0);
  assert.equal(usedImageBytes(cache), 0);
});

test("image limits: a compressed PNG base image larger than the animation's share is not decoded as pixels", async () => {
  const { images, source } = fakeSource();
  const { decoder, calls } = fakeDecoder();
  const cache = createImageCache(source, decoder, () => {}, { maxBytes: 8000, maxAnimationBytes: 16 });
  images.set(1, {
    serial: 1,
    format: 2,
    compressed: true,
    width: 0,
    height: 0,
    data: new Uint8Array(deflateSync(png(40, 50))),
    anim: { info: [2, 1, 1, 40, 1], ops: [{ op: [1, 1, 2, 0, 0, 0, 0, 1, 1, 0], data: new Uint8Array() }] },
  });
  for (let i = 0; i < 3; i++) {
    syncImageCache(cache);
    getImage(cache, 1);
    await settle();
  }
  assert.equal(calls.toRgba, 0);
});

test("image limits: when a frame's picture cannot be made, a redraw is asked for so another frame can be made", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let fail: () => void = () => {};
  let first = true;
  const flaky: ImageDecoder = {
    ...decoder,
    fromRgba(px, width, height) {
      if (first) {
        first = false;
        return new Promise((_, reject) => (fail = () => reject(new Error("broken"))));
      }
      return decoder.fromRgba(px, width, height);
    },
  };
  let redraws = 0;
  const cache = createImageCache(source, flaky, () => redraws++);
  const anim = animated(1, 2);
  images.set(1, anim);
  syncImageCache(cache);
  getImage(cache, 1);
  await settle();
  anim.anim!.info[1] = 2; // コマ 2 の絵を作り始める
  getImage(cache, 1);
  await settle();
  anim.anim!.info[1] = 1; // 絵を作っている間に、見せるコマを変える
  getImage(cache, 1);
  const before = redraws;
  fail();
  await settle();
  assert.ok(redraws > before, "a redraw is asked for");
  getImage(cache, 1);
  await settle();
  assert.ok(getImage(cache, 1), "the other frame is drawn");
});

test("image limits: an animation making a picture is not counted as freed room until the picture is made", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  // 1 つ目の絵づくりだけ、終わるのをこちらで決める
  const waiting: (() => void)[] = [];
  const slow: ImageDecoder = {
    ...decoder,
    async fromRgba(px, width, height) {
      if (waiting.length === 0 && !made) await new Promise<void>((resolve) => waiting.push(resolve));
      made = true;
      return decoder.fromRgba(px, width, height);
    },
  };
  let made = false;
  // アニメーション 1 つの予約は 16 x 1010 = 16160 バイト。合計は 2 つ分に少し足りない
  const cache = createImageCache(source, slow, () => {}, { maxBytes: 30000 });
  const first = animated(1, 2);
  images.set(1, first);
  images.set(2, animated(1, 2));
  syncImageCache(cache);
  getImage(cache, 1);
  await settle();
  first.anim!.info[1] = 2; // コマ 2 の絵を作り始める
  getImage(cache, 1);
  await settle();
  assert.equal(waiting.length, 1);
  // 1 つ目を 2 回の描画で使わずに、2 つ目を頼む。1 つ目の絵づくりが終わるまで、予約は空かない
  syncImageCache(cache);
  syncImageCache(cache);
  getImage(cache, 2);
  await settle();
  assert.ok(usedImageBytes(cache) <= 30000, `used ${usedImageBytes(cache)}`);
  assert.equal(getImage(cache, 2), undefined, "the second one waits for room");
  // 絵づくりが終わったら、1 つ目を捨てて 2 つ目を描ける
  for (const resolve of waiting.splice(0)) resolve();
  await settle();
  syncImageCache(cache);
  syncImageCache(cache);
  getImage(cache, 2);
  await settle();
  syncImageCache(cache);
  getImage(cache, 2);
  await settle();
  assert.ok(getImage(cache, 2), "the second animation is drawn once the room is free");
  assert.ok(usedImageBytes(cache) <= 30000, `used ${usedImageBytes(cache)}`);
});

test("image limits: an animation dropped while its base image is decoded asks for a redraw when its share is freed", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let finish: (() => void) | undefined;
  const slow: ImageDecoder = {
    ...decoder,
    toRgba: (bytes) =>
      new Promise((resolve) => (finish = () => resolve(decoder.toRgba!(bytes)))),
  };
  let redraws = 0;
  const cache = createImageCache(source, slow, () => redraws++);
  images.set(1, {
    serial: 1,
    format: 2,
    compressed: true,
    width: 0,
    height: 0,
    data: new Uint8Array(deflateSync(png(1, 1))),
    anim: { info: [2, 1, 1, 40, 1], ops: [{ op: [1, 1, 2, 0, 0, 0, 0, 1, 1, 0], data: new Uint8Array() }] },
  });
  syncImageCache(cache);
  getImage(cache, 1);
  await until(() => finish !== undefined); // toRgba を待っている
  assert.ok(finish, "toRgba is called");
  images.delete(1);
  syncImageCache(cache);
  const before = redraws;
  finish();
  await until(() => usedImageBytes(cache) === 0 && redraws > before);
  assert.equal(usedImageBytes(cache), 0);
  assert.ok(redraws > before, "a redraw is asked for");
});

test("image limits: a frame whose picture cannot be made is not tried again while it is unchanged", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  let tries = 0;
  const broken: ImageDecoder = {
    ...decoder,
    async fromRgba() {
      tries++;
      throw new Error("broken");
    },
  };
  const cache = createImageCache(source, broken, () => {});
  const anim = animated(1, 2);
  anim.anim!.info[2] = 1; // 止まっている
  images.set(1, anim);
  syncImageCache(cache);
  getImage(cache, 1);
  await settle();
  anim.anim!.info[1] = 2;
  for (let i = 0; i < 5; i++) {
    syncImageCache(cache);
    getImage(cache, 1);
    await settle();
  }
  assert.equal(tries, 1);
});

test("image limits: an animation that falls back to its base image keeps a picture being made counted until it is made", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  const waiting: (() => void)[] = [];
  const slow: ImageDecoder = {
    ...decoder,
    async fromRgba(px, width, height) {
      if (width === 2 && height === 2 && waiting.length === 0) {
        await new Promise<void>((resolve) => waiting.push(resolve));
      }
      return decoder.fromRgba(px, width, height);
    },
  };
  const cache = createImageCache(source, slow, () => {}, { maxBytes: 192, maxAnimationBytes: 192 });
  const anim = animated(1, 2);
  images.set(1, anim);
  syncImageCache(cache);
  getImage(cache, 1);
  await settle();
  anim.anim!.info[1] = 2; // コマ 2 の絵を作り始める
  getImage(cache, 1);
  await settle();
  assert.equal(waiting.length, 1);
  const used = usedImageBytes(cache);
  // コマを足して上限を超えさせ、根だけにする
  anim.anim!.ops.push({ op: [0, 3, 2, 0, 0, 0, 2, 2, 1, 1, 0], data: new Uint8Array(16) });
  anim.anim!.info[0] = 3;
  anim.anim!.info[4] = anim.anim!.ops.length;
  getImage(cache, 1);
  await settle();
  assert.ok(usedImageBytes(cache) >= used, `used ${usedImageBytes(cache)} < ${used}`);
  // 捨てても、絵ができるまでは数えたまま
  images.delete(1);
  syncImageCache(cache);
  assert.ok(usedImageBytes(cache) >= used, `used ${usedImageBytes(cache)} < ${used}`);
  for (const resolve of waiting.splice(0)) resolve();
  await settle();
  assert.equal(usedImageBytes(cache), 0);
});

test("image limits: an animation whose operations handle more pixels than the limit keeps only its base image", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  // 2x2 の根で、操作 1 つが 4 画素。2 つまで当てられる
  const cache = createImageCache(source, decoder, () => {}, { maxAnimationWork: 8 });
  const op = (target: number) => ({
    op: [0, target, 2, 0, 0, 0, 2, 2, 1, 1, 0],
    data: new Uint8Array(16),
  });
  images.set(1, {
    ...rgba(1, 2, 2),
    anim: { info: [2, 1, 2, 40, 3], ops: [op(2), op(2), op(2)] },
  });
  // コマをやめたあとに頼むと、根を読み解き始める
  await until(() => getImage(cache, 1) !== undefined && usedImageBytes(cache) === 16);
  const image = getImage(cache, 1);
  assert.ok(image);
  // コマを捨てたので、根だけ（16 バイト）を持つ
  assert.equal(usedImageBytes(cache), 16);
  assert.equal(tickImage(cache, 1, 1000), false);
});

test("image limits: an animation with many operations lets timers run while they are applied", async () => {
  const { images, source } = fakeSource();
  const { decoder } = fakeDecoder();
  const cache = createImageCache(source, decoder, () => {});
  const size = 256;
  const ops = [{ op: [0, 2, 2, 0, 0, 0, 1, 1, 1, 1, 0], data: new Uint8Array(4) }];
  // 全面の合成（コマ 2 をコマ 1 の上に）を繰り返す
  for (let i = 0; i < 400; i++) {
    ops.push({ op: [1, 2, 1, 0, 0, 0, 0, size, size, 0], data: new Uint8Array() });
  }
  images.set(1, { ...rgba(1, size, size), anim: { info: [2, 1, 2, 40, ops.length], ops } });
  const internal = cache as unknown as { entries: Map<number, { anim?: { busy: boolean } }> };
  const busy = () => internal.entries.get(1)?.anim?.busy ?? false;
  // 操作を当てている最中に回ったタイマーの数
  let ticks = 0;
  const timer = setInterval(() => {
    if (busy()) ticks++;
  }, 0);
  try {
    getImage(cache, 1);
    // 操作を当て終えるまで待つ
    for (let i = 0; i < 500 && busy(); i++) await settle();
  } finally {
    clearInterval(timer);
  }
  assert.ok(ticks > 0);
});

test("image limits: an animation sent again as a plain image keeps its last picture until the new image is decoded", async () => {
  const { images, source } = fakeSource();
  const { decoder, bitmaps } = fakeDecoder();
  const cache = createImageCache(source, decoder, () => {});
  const draw = () => {
    syncImageCache(cache);
    return getImage(cache, 1);
  };
  images.set(1, animated(1, 3));
  await until(() => draw() !== undefined);
  const last = draw();
  images.set(1, rgba(2, 2, 2));
  assert.equal(draw(), last);
  await until(() => draw() !== last);
  const image = draw();
  assert.ok(image);
  assert.deepEqual(bitmaps.filter((b) => !b.closed), [image]);
  assert.equal(usedImageBytes(cache), 16);
  // 逆に、コマのある画像で送り直しても同じ。前の絵は、コマの絵ができたら閉じる
  images.set(1, animated(3, 3));
  assert.equal(draw(), image);
  await until(() => draw() !== image);
  assert.ok(draw());
  assert.equal((image as Bitmap).closed, true);
  disposeImageCache(cache);
  assert.equal(usedImageBytes(cache), 0);
  assert.ok(bitmaps.every((b) => b.closed));
});
