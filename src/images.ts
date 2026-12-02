import { clone, compose, fromRaw, solid, type Pixels } from "./animation.js";

/** `WasmTerminal.placements` の 1 つの配置が使う数。並びは `ImagePlacement` の順。 */
export const PLACEMENT_STRIDE = 16;

/** `z` がこれより小さい画像は、背景色の下に描く（kitty の仕様）。 */
export const Z_UNDER_BACKGROUND = -1_073_741_824;

/** 画面に置いてある画像の配置 1 つ。 */
export interface ImagePlacement {
  /** 左上のセルの行。見えている画面の一番上を 0 とする。スクロールバックの中は負。 */
  row: number;
  /** 画像の ID。 */
  imageId: number;
  /** 配置の番号（0 は無い）。 */
  placementId: number;
  /** 左上のセルの列。 */
  col: number;
  /** 元の画像の使う部分の左端・上端・幅・高さ（画素）。幅と高さが 0 なら端まで。 */
  srcX: number;
  srcY: number;
  srcW: number;
  srcH: number;
  /** 左上のセルの中でのずれ（画素）。 */
  offsetX: number;
  offsetY: number;
  /** 使うセルの列数・行数。 */
  cols: number;
  rows: number;
  /** 重ねる順。負なら字の下、0 以上なら字の上。 */
  z: number;
  /** 画素のまま置くか（そうでなければ `cols` x `rows` のセルいっぱいに引き伸ばす）。 */
  native: boolean;
  /** 画素で決めた描く大きさ（幅・高さ）。0 なら `native` と `cols` x `rows` で決める。 */
  destW: number;
  destH: number;
}

/** `WasmTerminal.placements` の並びを読む。 */
export function parsePlacements(flat: ArrayLike<number>): ImagePlacement[] {
  const out: ImagePlacement[] = [];
  for (let o = 0; o + PLACEMENT_STRIDE <= flat.length; o += PLACEMENT_STRIDE) {
    out.push({
      row: flat[o],
      imageId: flat[o + 1],
      placementId: flat[o + 2],
      col: flat[o + 3],
      srcX: flat[o + 4],
      srcY: flat[o + 5],
      srcW: flat[o + 6],
      srcH: flat[o + 7],
      offsetX: flat[o + 8],
      offsetY: flat[o + 9],
      cols: flat[o + 10],
      rows: flat[o + 11],
      z: flat[o + 12],
      native: flat[o + 13] !== 0,
      destW: flat[o + 14],
      destH: flat[o + 15],
    });
  }
  return out;
}

/** 描ける画像（`ImageBitmap` など）。 */
export interface DrawableImage {
  readonly width: number;
  readonly height: number;
  close?(): void;
}

/** 圧縮した PNG（`o=z` の `f=100`）を戻すときの大きさの上限（バイト）。 */
const MAX_INFLATED_PNG = 64 * 1024 * 1024;

/**
 * `ImageCache` が読み解いた画素に使うメモリの上限。送られてくる画像は信じられないので、読み解いた
 * 後の大きさで数える（小さな PNG でも、読み解くと大きくなる）。
 */
export interface ImageLimits {
  /** 画像 1 つ（アニメーションのコマ 1 つ、コマに置くデータ 1 つ）の画素の数。超える画像は描かない。 */
  maxPixels: number;
  /** 読み解いた画素の合計（バイト。1 画素 4 バイト）。超えたら、長く使っていない画像から捨てる。 */
  maxBytes: number;
  /** アニメーション 1 つのコマの画素の合計（バイト）。超えたら、コマを捨てて根だけを描く。 */
  maxAnimationBytes: number;
}

/**
 * 既定の `ImageLimits`。画像 1 つは 4096 x 4096 画素（64 MiB）まで、合計は 256 MiB まで。アニメーションの
 * コマは 64 MiB まで（覚えておく絵は、コマの画素と同じ大きさで、コマの数より多くはならないので、絵と
 * 合わせても合計の上限に収まる）。
 */
export const DEFAULT_IMAGE_LIMITS: ImageLimits = {
  maxPixels: 4096 * 4096,
  maxBytes: 256 * 1024 * 1024,
  maxAnimationBytes: 64 * 1024 * 1024,
};

/** 幅 `width`、高さ `height` が、画素の数の上限 `maxPixels` に収まるか。 */
function fits(width: number, height: number, maxPixels: number): boolean {
  return width > 0 && height > 0 && width * height <= maxPixels;
}

/** PNG の IHDR から幅と高さを読む。読めなければ `undefined`。 */
function pngSize(bytes: Uint8Array): { width: number; height: number } | undefined {
  const sig = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  if (bytes.length < 24 || sig.some((b, i) => bytes[i] !== b)) return undefined;
  // 長さ（4 バイト）のあとの "IHDR"
  if (String.fromCharCode(bytes[12], bytes[13], bytes[14], bytes[15]) !== "IHDR") return undefined;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  return { width: view.getUint32(16), height: view.getUint32(20) };
}

/**
 * 形式 `format`（0 RGB、1 RGBA、2 PNG）の圧縮したデータを戻すときの上限（バイト）。RGB と RGBA は、
 * 幅×高さの画素の分だけあれば足りる（それより大きいものは、どのみち読み解かない）。
 */
function inflateLimit(format: number, width: number, height: number): number {
  if (format === 2) return MAX_INFLATED_PNG;
  if (!(width > 0) || !(height > 0)) return 0;
  return width * height * (format === 0 ? 3 : 4);
}

/** 画像を読み解く道具。既定はブラウザーの機能で、テストでは入れ替える。 */
export interface ImageDecoder {
  /**
   * zlib（`o=z`）を戻す。実装は必ず `limit`（バイト）を守り、戻した大きさがそれを超えたら、そこで止めて失敗する
   * （送られたデータは信じられないので、上限が無いとメモリを使い切りうる）。
   */
  inflate(bytes: Uint8Array, limit: number): Promise<Uint8Array>;
  /** PNG を読み解く。 */
  fromPng(bytes: Uint8Array): Promise<DrawableImage>;
  /** RGBA（1 画素 4 バイト）の画素から作る。 */
  fromRgba(rgba: Uint8ClampedArray, width: number, height: number): Promise<DrawableImage>;
  /** PNG を RGBA の画素に読み解く。アニメーションのコマの合成に使う。無ければ、PNG の画像はアニメーションにせず、根だけを描く。 */
  toRgba?(bytes: Uint8Array): Promise<Pixels>;
}

/** `DecompressionStream`、`createImageBitmap`、`ImageData` を使う、既定の `ImageDecoder`。 */
export const browserImageDecoder: ImageDecoder = {
  async inflate(bytes, limit) {
    const reader = new Blob([bytes as BlobPart])
      .stream()
      .pipeThrough(new DecompressionStream("deflate"))
      .getReader();
    const chunks: Uint8Array[] = [];
    let total = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.length;
      if (!(total <= limit)) {
        await reader.cancel();
        throw new Error("the inflated image is too large");
      }
      chunks.push(value);
    }
    const out = new Uint8Array(total);
    let at = 0;
    for (const c of chunks) {
      out.set(c, at);
      at += c.length;
    }
    return out;
  },
  fromPng(bytes) {
    return createImageBitmap(new Blob([bytes as BlobPart], { type: "image/png" }));
  },
  fromRgba(rgba, width, height) {
    return createImageBitmap(new ImageData(rgba as ImageDataArray, width, height));
  },
  async toRgba(bytes) {
    const bitmap = await createImageBitmap(new Blob([bytes as BlobPart], { type: "image/png" }));
    try {
      const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
      const ctx = canvas.getContext("2d");
      if (!ctx) throw new Error("coneko-term: canvas 2d context is unavailable");
      ctx.drawImage(bitmap, 0, 0);
      const data = ctx.getImageData(0, 0, bitmap.width, bitmap.height);
      return { rgba: data.data, width: bitmap.width, height: bitmap.height };
    } finally {
      bitmap.close();
    }
  },
};

/** `ImageCache` が `Terminal` から読むもの。 */
export interface ImageSource {
  /** 持っている画像の `[ID, 通し番号]` の並び。 */
  imageSerials(): ArrayLike<number>;
  /** 画像の `[通し番号, 形式（0 RGB、1 RGBA、2 PNG）, 圧縮, 幅, 高さ]`。無ければ空。 */
  imageInfo(id: number): ArrayLike<number>;
  /** 画像のバイト列（圧縮も PNG もそのまま）。 */
  imageData(id: number): Uint8Array;
  /** アニメーションの状態 `[コマの数, いまのコマ, 再生の状態（1 止まる、2・3 回す）, いまのコマの表示時間（ミリ秒）, 操作の数]`。無ければ空。 */
  animationInfo?(id: number): ArrayLike<number>;
  /** いまのコマの表示時間が過ぎたと知らせる。次のコマへ進んだら `true`。 */
  animationStep?(id: number): boolean;
  /** コマを作る `index` 番目の操作（`WasmTerminal.frame_op` の並び）。 */
  frameOp?(id: number, index: number): ArrayLike<number>;
  /** 操作のバイト列。 */
  frameOpData?(id: number, index: number): Uint8Array;
}

/** アニメーションする画像の、コマごとの画素と、見せるコマの絵。 */
interface AnimState {
  /** コマごとの画素（0 番目が根）。操作を順に当てて作る。 */
  frames: Pixels[];
  /** 当て終えた操作の数。 */
  applied: number;
  /** 操作を当てている最中か（非同期なので、重ならないようにする）。 */
  busy: boolean;
  /** 根の画像が読み解けなかった。もう試さない。 */
  dead: boolean;
  /** コマごとの絵（描ける形）。作り終えたもの。 */
  bitmaps: Map<number, DrawableImage>;
  /** 絵を作っている最中のコマ。 */
  pending: Set<number>;
  /** いま見せている絵。次のコマの絵ができるまでは、これを見せ続ける。 */
  shown?: DrawableImage;
  /** 見せる絵が変わるたびに増える。描き直すかの判断に使う。 */
  version: number;
}

interface Entry {
  serial: number;
  image?: DrawableImage;
  /** 根を通常の画像として読み解き始めたか。 */
  started?: boolean;
  anim?: AnimState;
  /**
   * 読み解いた画素に使っているバイト数（`ImageCache.recount`）。読み解いている間は、読み解いた後の
   * 見込みのバイト数を先に数えておく（`ImageCache.reserve`）。
   */
  bytes: number;
  /** 最後に使った描画の番号（`ImageCache.generation`）。 */
  usedIn?: number;
  /**
   * 合計の上限のために捨てた画像なら、捨てたときのバイト数。上限に収まるようになるまで、
   * 読み解き直さない（読み解くたびにほかを捨てて、描くたびに読み解き直すのを防ぐ）。
   */
  evicted?: number;
}

/** 画素の数から、読み解いた画素のバイト数。 */
function bytesOf(image: { width: number; height: number } | undefined): number {
  return image ? image.width * image.height * 4 : 0;
}

/** アニメーションのコマの画素のバイト数。 */
function frameBytes(a: AnimState): number {
  let bytes = 0;
  for (const f of a.frames) bytes += f.rgba.length;
  return bytes;
}

/** 絵を覚えておくコマの数。これを超えたら古いものから閉じる。 */
const BITMAP_LIMIT = 8;

/** コマの表示時間を数え始めた時刻。 */
interface Timer {
  current: number;
  since: number;
}

/**
 * 読み解いた画像を ID ごとに覚えておく。画像が消えたり、同じ ID で別の画像に変わったら捨てる
 * （`sync`）。読み解けない画像は描かない（エラーにしない）。読み解きは非同期なので、
 * 終わったら `onReady` を呼ぶ。
 *
 * コマを足した画像（アニメーション）は、コマを作る操作を順に当てて画素を作り、いまのコマの
 * 絵を返す（`get`）。コマを進める時刻は `tick` で決める。時計はこちらが持つ。
 */
export class ImageCache {
  /** 画像。並びは使った順（古いものが先）。 */
  private entries = new Map<number, Entry>();
  private timers = new Map<number, Timer>();
  private limits: ImageLimits;
  /** `entries` の `bytes` の合計。 */
  private used = 0;
  /**
   * 読み解いている最中の画素の見込みのバイト数の合計。読み解きが終わる（成功しても失敗しても）まで
   * 減らさない（画像が捨てられても、読み解きそのものは止まらないため）。
   */
  private inflight = 0;
  /** 描画の番号。`sync`（描画ごとに 1 回）のたびに増える。 */
  private generation = 0;
  /** 次の描画で試すために描き直しを頼んだ描画の番号（同じ描画で何度も頼まない）。 */
  private retryAsked = -1;

  constructor(
    private source: ImageSource,
    private decoder: ImageDecoder,
    private onReady: () => void,
    limits: Partial<ImageLimits> = {},
  ) {
    this.limits = { ...DEFAULT_IMAGE_LIMITS, ...limits };
  }

  /** 読み解いた画素と、読み解いている最中の画素の見込みに使っているバイト数の合計。 */
  usedBytes(): number {
    return this.used + this.inflight;
  }

  /*
   * 合計の上限の決まり（ここにまとめる）:
   * - 数えるもの: 読み解いた画素（`entries` の `bytes`）と、読み解いている最中の見込み（`inflight`）。
   * - 場所を空けるときに捨ててよいのは、いまの描画でも 1 つ前の描画でも使っていない画像だけ
   *   （`evictable`）。見えている画像どうしは捨て合わない（捨て合うと、描くたびに読み解き直し続ける）。
   * - 空けられなければ、読み解きを始めない（次の描画で試す）。育って上限を超えた画像は、自分を捨てる。
   * - 捨てた画像は、場所を空けられるようになるまで読み解き直さない（`get`）。
   */

  /** 画像 `id` のために場所を空けるとき、捨ててよい画像か。 */
  private evictable(id: number, other: number, e: Entry): boolean {
    return other !== id && e.bytes > 0 && (e.usedIn ?? -Infinity) < this.generation - 1;
  }

  /**
   * 画像 `id` のために、合計に `bytes` を足せるだけの場所を空ける。捨ててよい画像を古いものから
   * 捨てる。空けられなければ何も捨てずに `false`。
   */
  private makeRoom(id: number, bytes: number): boolean {
    let over = this.usedBytes() + bytes - this.limits.maxBytes;
    if (over <= 0) return true;
    const victims: [number, Entry][] = [];
    for (const [other, e] of this.entries) {
      if (over <= 0) break;
      if (!this.evictable(id, other, e)) continue;
      victims.push([other, e]);
      over -= e.bytes;
    }
    if (over > 0) {
      this.retryIfNextDrawCan();
      return false;
    }
    for (const [other, e] of victims) this.evict(other, e);
    return true;
  }

  /**
   * 場所を空けられなかったとき、この描画が終わってから、1 つ前の描画で使い、この描画では使わなかった
   * 画像（スクロールで見えなくなった画像など）が場所をふさいでいるかを見る。あれば、次の描画では
   * それを捨てられるので、描き直しを 1 回頼む。この描画で使った画像だけなら頼まない（描き直し続ける）。
   */
  private retryIfNextDrawCan(): void {
    if (this.retryAsked === this.generation) return;
    const generation = (this.retryAsked = this.generation);
    queueMicrotask(() => {
      if (this.generation !== generation) return;
      for (const e of this.entries.values()) {
        if (e.bytes > 0 && e.usedIn === generation - 1) {
          this.onReady();
          return;
        }
      }
    });
  }

  /**
   * 画像 `entry` が使うバイト数を数え直す。合計が上限を超えたら、捨ててよい画像を捨てて場所を空け、
   * 空けられなければその画像を捨てる。
   */
  private recount(id: number, entry: Entry): void {
    let bytes = bytesOf(entry.image);
    const a = entry.anim;
    if (a) {
      bytes += frameBytes(a);
      for (const b of new Set([...a.bitmaps.values(), a.shown])) bytes += bytesOf(b);
    }
    this.used += bytes - entry.bytes;
    entry.bytes = bytes;
    if (!this.makeRoom(id, 0)) this.evict(id, entry);
  }

  /**
   * 合計の上限のために、画像を捨てる。`needs`（バイト）の場所を空けられるようになるまで、読み解き直さない
   * （`get`）。
   */
  private evict(id: number, entry: Entry, needs = entry.bytes): void {
    this.drop(id, entry);
    this.entries.set(id, { serial: entry.serial, bytes: 0, evicted: needs, usedIn: entry.usedIn });
  }

  /**
   * 形式 `format` で幅 `width`・高さ `height` のデータを読み解いた後の、見込みのバイト数。圧縮した
   * PNG は、戻すまで大きさが分からないので、画素の数の上限で見込む。
   */
  private estimate(format: number, compressed: boolean, width: number, height: number): number {
    const pixels =
      format === 2 && compressed
        ? this.limits.maxPixels
        : Math.min(Math.max(width * height, 0) || 0, this.limits.maxPixels);
    return Math.min(pixels * 4, this.limits.maxBytes);
  }

  /** 読み解きを始める前に、見込みのバイト数を `inflight` に数える。場所が空けられなければ `false`。 */
  private reserve(id: number, bytes: number): boolean {
    if (!this.makeRoom(id, bytes)) return false;
    this.inflight += bytes;
    return true;
  }

  /** 読み解きが終わったので、`reserve` した分を返す。場所が空いたので、描き直しを頼む。 */
  private release(bytes: number): void {
    if (bytes === 0) return;
    this.inflight -= bytes;
    this.onReady();
  }

  /** 使った画像を、使った順の最後へ動かす。 */
  private touch(id: number, entry: Entry): void {
    this.entries.delete(id);
    this.entries.set(id, entry);
    entry.usedIn = this.generation;
  }

  /** 持っている画像に合わせて、いらなくなったものを捨てる。描画ごとに 1 回呼ぶ。 */
  sync(): void {
    this.generation++;
    if (this.entries.size === 0) return;
    const alive = new Map<number, number>();
    const flat = this.source.imageSerials();
    for (let i = 0; i + 1 < flat.length; i += 2) alive.set(flat[i], flat[i + 1]);
    for (const [id, entry] of this.entries) {
      if (alive.get(id) !== entry.serial) this.drop(id, entry);
    }
    for (const id of this.timers.keys()) {
      if (!alive.has(id)) this.timers.delete(id);
    }
  }

  /** 画像 `id` の、コマを足してあれば、その状態。 */
  private animation(id: number): ArrayLike<number> | undefined {
    const info = this.source.animationInfo?.(id);
    return info && info.length >= 5 && info[4] > 0 ? info : undefined;
  }

  /**
   * 時刻 `now`（ミリ秒）で、画像 `id` のコマを進める。表示時間が過ぎていたら次のコマへ。
   * 回し続けている（また呼ぶ必要がある）なら `true`。
   */
  tick(id: number, now: number): boolean {
    const info = this.animation(id);
    if (!info) return false;
    const [frames, current, state, gap] = Array.from(info);
    if (frames < 2) return false;
    const timer = this.timers.get(id);
    if (!timer || timer.current !== current || state === 1) {
      this.timers.set(id, { current, since: now });
      return state !== 1;
    }
    if (now - timer.since >= Math.max(gap, 0)) {
      if (this.source.animationStep?.(id)) {
        const after = this.source.animationInfo?.(id);
        this.timers.set(id, { current: after?.[1] ?? current, since: now });
      } else {
        timer.since = now;
      }
    }
    return true;
  }

  /** 画像 `id` の絵が変わるたびに増える数（アニメーションでなければ 0）。 */
  version(id: number): number {
    return this.entries.get(id)?.anim?.version ?? 0;
  }

  /** 読み解き終えた画像。まだ、または読み解けなかったら `undefined`（初めて頼まれたら読み解きを始める）。 */
  get(id: number): DrawableImage | undefined {
    let entry = this.entries.get(id);
    if (entry?.evicted !== undefined) {
      // 捨てた画像は、いまの描画で使っていない画像を捨てて場所を空けられるときだけ読み解き直す
      entry.usedIn = this.generation;
      if (!this.makeRoom(id, entry.evicted)) return undefined;
      this.entries.delete(id);
      entry = undefined;
    }
    if (entry) this.touch(id, entry);
    const anim = entry?.anim?.dead ? undefined : this.animation(id);
    if (anim) {
      if (!entry) {
        const info = this.source.imageInfo(id);
        if (info.length < 5) return undefined;
        entry = { serial: info[0], bytes: 0, usedIn: this.generation };
        this.entries.set(id, entry);
      }
      return this.getAnimated(id, entry, anim);
    }
    if (entry) {
      // コマを使えない画像は、根だけを通常の画像として描く
      if (entry.anim?.dead && !entry.started) this.startDecode(id, entry);
      return entry.image;
    }
    const info = this.source.imageInfo(id);
    if (info.length < 5) return undefined;
    const fresh: Entry = { serial: info[0], bytes: 0, usedIn: this.generation };
    this.entries.set(id, fresh);
    if (!this.startDecode(id, fresh)) this.entries.delete(id); // 次に頼まれたときに試す
    return undefined;
  }

  /**
   * 画像そのもの（根）を読み解き始める。場所を空けられなければ、始めずに `false`（次に頼まれたときに
   * 試す）。
   */
  private startDecode(id: number, fresh: Entry): boolean {
    const info = this.source.imageInfo(id);
    if (info.length < 5) return false;
    const [, format, compressed, width, height] = Array.from(info);
    const reserved = this.estimate(format, compressed !== 0, width, height);
    if (!this.reserve(id, reserved)) return false;
    fresh.started = true;
    const data = this.source.imageData(id);
    const alive = () => this.entries.get(id) === fresh;
    void this.decode(info, data).then(
      (image) => {
        // 見込みを返してから、実際の大きさで数える
        this.inflight -= reserved;
        if (alive()) {
          fresh.image = image; // 読み解けなければ undefined（描かない）
          this.recount(id, fresh);
        } else {
          image?.close?.();
        }
        this.onReady();
      },
      () => this.release(reserved), // 読み解けない画像は描かない
    );
    return true;
  }

  private drop(id: number, entry: Entry): void {
    this.entries.delete(id);
    entry.image?.close?.();
    entry.image = undefined;
    if (entry.anim) this.dropFrames(entry.anim);
    this.used -= entry.bytes;
    entry.bytes = 0;
  }

  /** アニメーションのコマの画素と絵を捨てる。 */
  private dropFrames(a: AnimState): void {
    const all = new Set([...a.bitmaps.values(), a.shown]);
    for (const b of all) b?.close?.();
    a.bitmaps.clear();
    a.shown = undefined;
    a.frames = [];
  }

  private async decode(
    info: ArrayLike<number>,
    data: Uint8Array,
  ): Promise<DrawableImage | undefined> {
    const [, format, compressed, width, height] = Array.from(info);
    if (format !== 2 && !fits(width, height, this.limits.maxPixels)) return undefined;
    let bytes = data;
    if (compressed) bytes = await this.decoder.inflate(bytes, inflateLimit(format, width, height));
    if (format === 2) {
      if (!this.pngFits(bytes)) return undefined;
      return this.decoder.fromPng(bytes);
    }
    const pixels = fromRaw(bytes, format === 0 ? 3 : 4, width, height);
    if (!pixels) return undefined;
    return this.decoder.fromRgba(pixels.rgba, width, height);
  }

  /** 形式 `format`（0 RGB、1 RGBA、2 PNG）のデータを、画素の並びに読み解く。 */
  private async toPixels(
    format: number,
    compressed: boolean,
    data: Uint8Array,
    width: number,
    height: number,
  ): Promise<Pixels | undefined> {
    if (format !== 2 && !fits(width, height, this.limits.maxPixels)) return undefined;
    const bytes = compressed
      ? await this.decoder.inflate(data, inflateLimit(format, width, height))
      : data;
    if (format === 2) return this.pngFits(bytes) ? this.decoder.toRgba?.(bytes) : undefined;
    return fromRaw(bytes, format === 0 ? 3 : 4, width, height);
  }

  /** PNG の幅と高さ（IHDR）が読めて、画素の数の上限に収まるか。読み解く前に確かめる。 */
  private pngFits(bytes: Uint8Array): boolean {
    const size = pngSize(bytes);
    return size !== undefined && fits(size.width, size.height, this.limits.maxPixels);
  }

  /**
   * アニメーション `a` のコマが上限を超えたら、コマを捨てて根だけを描くようにする。超えていなければ
   * 数え直すだけ。続けてよいなら `true`。
   */
  private checkAnimation(id: number, entry: Entry, a: AnimState): boolean {
    if (frameBytes(a) > this.limits.maxAnimationBytes) {
      a.dead = true;
      this.dropFrames(a);
      this.recount(id, entry);
      this.onReady(); // 根を通常の画像として描き直す
      return false;
    }
    this.recount(id, entry);
    return this.entries.get(id) === entry;
  }

  private getAnimated(
    id: number,
    entry: Entry,
    info: ArrayLike<number>,
  ): DrawableImage | undefined {
    const a: AnimState = (entry.anim ??= {
      frames: [],
      applied: 0,
      busy: false,
      dead: false,
      bitmaps: new Map(),
      pending: new Set(),
      version: 0,
    });
    if (a.applied < info[4] && !a.busy && !a.dead) void this.pump(id, entry, a);
    const frame = info[1];
    const bitmap = a.bitmaps.get(frame);
    if (bitmap) {
      if (a.shown !== bitmap) {
        const old = a.shown;
        a.shown = bitmap;
        a.version++;
        // 前に見せていた絵が、もうどのコマの絵でもなければ（操作で作り直された）、閉じる
        if (old && ![...a.bitmaps.values()].includes(old)) old.close?.();
        this.recount(id, entry);
        if (this.entries.get(id) !== entry) return undefined;
      }
      return bitmap;
    }
    const pixels = a.frames[frame - 1];
    // 絵を作る間は、画素の写しと作る絵のぶんを数える。場所を空けられなければ、次の描画で試す
    const reserved = pixels ? pixels.rgba.length * 2 : 0;
    if (pixels && !a.pending.has(frame) && !this.reserve(id, reserved)) {
      // まだ何も見せられないなら、コマを持っていても描けないので、自分を捨てて場所を譲る。
      // 絵を作れるだけの場所が空くまで、読み解き直さない
      if (!a.shown && !entry.image) this.evict(id, entry, entry.bytes + reserved);
      return a.shown ?? entry.image;
    }
    if (pixels && !a.pending.has(frame)) {
      a.pending.add(frame);
      void this.decoder.fromRgba(pixels.rgba.slice(), pixels.width, pixels.height).then(
        (image) => {
          a.pending.delete(frame);
          this.inflight -= reserved;
          if (this.entries.get(id) !== entry || a.frames[frame - 1] !== pixels) {
            // 捨てられたか、操作でこのコマが変わった（古い絵なので使わない）
            image.close?.();
          } else {
            a.bitmaps.set(frame, image);
            this.trim(a);
            this.recount(id, entry);
          }
          this.onReady();
        },
        () => {
          a.pending.delete(frame); // 作れない絵は描かない
          this.release(reserved);
        },
      );
    }
    return a.shown ?? entry.image;
  }

  /** 覚えている絵が多すぎたら、見せていない古いものから閉じる。 */
  private trim(a: AnimState): void {
    for (const [frame, image] of a.bitmaps) {
      if (a.bitmaps.size <= BITMAP_LIMIT) break;
      if (image === a.shown) continue;
      a.bitmaps.delete(frame);
      image.close?.();
    }
  }

  /** 届いている操作を、まだ当てていないぶん順に当てる。 */
  private async pump(id: number, entry: Entry, a: AnimState): Promise<void> {
    a.busy = true;
    const alive = () => this.entries.get(id) === entry;
    // 何も進まなかった（場所が無くて待っている）なら、描き直しを頼まない（頼み続けてしまう）
    let progressed = false;
    try {
      if (a.frames.length === 0) {
        const info = this.source.imageInfo(id);
        if (info.length < 5) return;
        const [, format, compressed, width, height] = Array.from(info);
        // 場所を空けられなければ、次に頼まれたときに試す
        const reserved = this.estimate(format, compressed !== 0, width, height);
        if (!this.reserve(id, reserved)) return;
        let root: Pixels | undefined;
        try {
          root = await this.toPixels(
            format,
            compressed !== 0,
            this.source.imageData(id),
            width,
            height,
          );
        } finally {
          this.release(reserved);
        }
        if (!alive()) return;
        if (!root) {
          a.dead = true;
          return;
        }
        a.frames.push(root);
        progressed = true;
        if (!this.checkAnimation(id, entry, a)) return;
      }
      for (;;) {
        const total = this.animation(id)?.[4] ?? 0;
        if (a.applied >= total || !alive()) break;
        const op = this.source.frameOp?.(id, a.applied);
        if (!op || op.length === 0) break;
        // 操作は新しいコマ（根と同じ大きさ）を作る。データを置く操作は、読み解く画素の見込みも数える。
        // 場所を空けられなければ、次に頼まれたときに試す
        const reserved =
          a.frames[0].rgba.length +
          (op[0] === 1 ? 0 : this.estimate(op[9], op[10] !== 0, op[6], op[7]));
        if (!this.reserve(id, reserved)) break;
        let touched: number;
        try {
          touched = await this.apply(id, a, op, a.applied);
        } finally {
          this.release(reserved);
        }
        if (!alive()) return;
        a.applied++;
        progressed = true;
        // 変わったコマの絵は作り直す
        const old = a.bitmaps.get(touched);
        a.bitmaps.delete(touched);
        if (old && old !== a.shown) old.close?.();
        if (!this.checkAnimation(id, entry, a)) return;
      }
    } catch {
      // 根が読めなければ、コマは使わない。操作が当てられないだけなら、飛ばして次へ
      if (a.frames.length === 0) a.dead = true;
      progressed = true;
    } finally {
      a.busy = false;
    }
    if (alive() && progressed) this.onReady();
  }

  /** 操作 1 つを当てる。変わったコマの番号（1 始まり）を返す。 */
  private async apply(
    id: number,
    a: AnimState,
    op: ArrayLike<number>,
    index: number,
  ): Promise<number> {
    const root = a.frames[0];
    if (op[0] === 1) {
      const [, srcFrame, dstFrame, sx, sy, dx, dy, w, h, overwrite] = Array.from(op);
      const src = a.frames[srcFrame - 1];
      const dst = a.frames[dstFrame - 1];
      if (src && dst) {
        // 絵を作っている途中の写しと取り違えないよう、新しい画素に差し替える
        const next = clone(dst);
        compose(next, src, sx, sy, dx, dy, w, h, overwrite !== 0);
        a.frames[dstFrame - 1] = next;
      }
      return dstFrame;
    }
    const [, target, baseKind, baseValue, x, y, width, height, overwrite, format, compressed] =
      Array.from(op);
    const base =
      baseKind === 0
        ? a.frames[target - 1]
        : baseKind === 1
          ? a.frames[baseValue - 1]
          : undefined;
    // 差し替えるので、元の画素は書き換えない
    const canvas = base
      ? clone(base)
      : solid(root.width, root.height, baseKind === 2 ? baseValue : 0);
    // 読み解けないデータでも、コマは作る（下地のまま）
    const data = this.source.frameOpData?.(id, index) ?? new Uint8Array();
    try {
      const pixels = await this.toPixels(format, compressed !== 0, data, width, height);
      if (pixels) compose(canvas, pixels, 0, 0, x, y, pixels.width, pixels.height, overwrite !== 0);
    } catch {
      // 下地のまま
    }
    if (target > a.frames.length) a.frames.push(canvas);
    else a.frames[target - 1] = canvas;
    return target;
  }

  /** 全部捨てる。 */
  dispose(): void {
    for (const [id, entry] of [...this.entries]) this.drop(id, entry);
    this.timers.clear();
  }
}
