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
  /** 左上のセルの列。ほかの配置を基準にした配置（`P=`・`Q=`）では、画面の外（左なら負）にもなる。 */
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
  /**
   * 画素で決めた描く大きさ（幅・高さ）。Unicode placeholder の配置と、`c` か `r` の片方だけで置いた配置
   * （縦横比を保つ）が使う。0 なら `native` と `cols` x `rows` で決める。
   */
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

/** 画素の並び（RGBA、1 画素 4 バイト、まっすぐなアルファ）とその大きさ。 */
interface Pixels {
  rgba: Uint8ClampedArray;
  width: number;
  height: number;
}

/** 1 色（0xRRGGBBAA）で塗った画素の並び。 */
function solid(width: number, height: number, color: number): Pixels {
  const rgba = new Uint8ClampedArray(width * height * 4);
  const r = (color >>> 24) & 0xff;
  const g = (color >>> 16) & 0xff;
  const b = (color >>> 8) & 0xff;
  const a = color & 0xff;
  if (r || g || b || a) {
    for (let i = 0; i < rgba.length; i += 4) {
      rgba[i] = r;
      rgba[i + 1] = g;
      rgba[i + 2] = b;
      rgba[i + 3] = a;
    }
  }
  return { rgba, width, height };
}

/**
 * `src` の四角（`sx`, `sy` から幅 `w`・高さ `h`）を、`dst` の `dx`, `dy` へ重ねる。
 * `overwrite` なら置き換え、そうでなければアルファ合成（`src` が上）。どちらかの画素の外に
 * はみ出す分は切る。
 */
function compose(
  dst: Pixels,
  src: Pixels,
  sx: number,
  sy: number,
  dx: number,
  dy: number,
  w: number,
  h: number,
  overwrite: boolean,
): void {
  // はみ出す分を切る
  const w2 = Math.min(w, src.width - sx, dst.width - dx);
  const h2 = Math.min(h, src.height - sy, dst.height - dy);
  for (let y = 0; y < h2; y++) {
    let s = ((sy + y) * src.width + sx) * 4;
    let d = ((dy + y) * dst.width + dx) * 4;
    for (let x = 0; x < w2; x++, s += 4, d += 4) {
      const sa = src.rgba[s + 3];
      if (overwrite || sa === 255) {
        dst.rgba[d] = src.rgba[s];
        dst.rgba[d + 1] = src.rgba[s + 1];
        dst.rgba[d + 2] = src.rgba[s + 2];
        dst.rgba[d + 3] = sa;
        continue;
      }
      if (sa === 0) continue;
      const da = dst.rgba[d + 3];
      // 上に重ねる（over）: 出力のアルファ = sa + da * (1 - sa)
      const wd = (da * (255 - sa)) / 255;
      const oa = sa + wd;
      for (let c = 0; c < 3; c++) {
        dst.rgba[d + c] = (src.rgba[s + c] * sa + dst.rgba[d + c] * wd) / oa;
      }
      dst.rgba[d + 3] = oa;
    }
  }
}

/** 画素の並びの写し。 */
function clone(p: Pixels): Pixels {
  return { rgba: p.rgba.slice(), width: p.width, height: p.height };
}

/** 生の RGB（1 画素 3 バイト）か RGBA（4 バイト）から、RGBA の画素の並びを作る。長さが合わなければ `undefined`。 */
function fromRaw(
  bytes: Uint8Array,
  bpp: 3 | 4,
  width: number,
  height: number,
): Pixels | undefined {
  if (!(width > 0) || !(height > 0) || bytes.length !== width * height * bpp) {
    return undefined;
  }
  if (bpp === 4) {
    return { rgba: new Uint8ClampedArray(bytes), width, height };
  }
  const rgba = new Uint8ClampedArray(width * height * 4);
  for (let i = 0, j = 0; i < bytes.length; i += 3, j += 4) {
    rgba[j] = bytes[i];
    rgba[j + 1] = bytes[i + 1];
    rgba[j + 2] = bytes[i + 2];
    rgba[j + 3] = 255;
  }
  return { rgba, width, height };
}

/** 圧縮した PNG（`o=z` の `f=100`）を戻すときの大きさの上限（バイト）。 */
const MAX_INFLATED_PNG = 64 * 1024 * 1024;

/**
 * `ImageCache` が読み解いた画素に使うメモリの上限。送られてくる画像は信じられないので、読み解いた
 * 後の大きさで数える（小さな PNG でも、読み解くと大きくなる）。
 */
export interface ImageLimits {
  /**
   * 画像 1 つ（アニメーションのコマ 1 つ、コマに置くデータ 1 つ）の画素の数。超える画像は描かない。
   * `maxBytes` に収まらない数（`maxBytes / 4` より多い）を渡しても、`maxBytes / 4` までにする。
   */
  maxPixels: number;
  /**
   * 読み解いた画素の合計（バイト。1 画素 4 バイト）。超えたら、長く使っていない画像から捨てる。
   * アニメーションは、コマと絵に使いうる大きさを、読み解く前に 1 回で予約して数える（`animationShare`）。
   */
  maxBytes: number;
  /**
   * アニメーション 1 つが、コマの画素と絵に使ってよいバイト数。絵は同時に持ちうる数（10 枚）の分を
   * 先に取り、残りをコマの画素に使う。コマが残りを超えたら、コマを捨てて根だけを描く。
   */
  maxAnimationBytes: number;
  /**
   * アニメーション 1 つの操作（コマを作る・合成する）が扱う画素の合計。操作 1 つは根の大きさの画素を
   * 扱うとして数える。超えたら、残りの操作は当てず、コマを捨てて根だけを描く。
   */
  maxAnimationWork: number;
}

/**
 * 既定の `ImageLimits`。画像 1 つは 4096 x 4096 画素（64 MiB）まで、アニメーションでない画像の合計は
 * 256 MiB まで、アニメーション 1 つのコマは 64 MiB まで、操作が扱う画素は 256 Mi 画素まで。
 */
export const DEFAULT_IMAGE_LIMITS: ImageLimits = {
  maxPixels: 4096 * 4096,
  maxBytes: 256 * 1024 * 1024,
  maxAnimationBytes: 64 * 1024 * 1024,
  maxAnimationWork: 256 * 1024 * 1024,
};

/** 操作を続けて当てる時間（ミリ秒）。超えたら、ほかの仕事（描画・入力）に一度ゆずる。 */
const ANIMATION_SLICE_MS = 8;

/** ほかの仕事に一度ゆずる（マクロタスクまで待つ）。 */
const yieldToEventLoop = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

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

/** `ImageCache` がターミナルから読むもの。 */
export interface ImageSource {
  /** 持っている画像の `[ID, 通し番号]` の並び。 */
  imageSerials(): ArrayLike<number>;
  /**
   * 画像の `[通し番号, 形式（0 RGB、1 RGBA、2 PNG）, 圧縮, 幅, 高さ, 初めの通し番号]`。無ければ空。
   * 初めの通し番号は、同じ ID で送り直しても変わらず、消してから送ると変わる。
   */
  imageInfo(id: number): ArrayLike<number>;
  /** 画像のバイト列（圧縮も PNG もそのまま）。 */
  imageData(id: number): Uint8Array;
  /** アニメーションの状態 `[コマの数, いまのコマ, 再生の状態（1 止まる、2・3 回す）, いまのコマの表示時間（ミリ秒）, 操作の数]`。無ければ空。 */
  animationInfo(id: number): ArrayLike<number>;
  /** いまのコマの表示時間が過ぎたと知らせる。次のコマへ進んだら `true`。 */
  animationStep(id: number): boolean;
  /** コマを作る `index` 番目の操作（`WasmTerminal.frame_op` の並び）。 */
  frameOp(id: number, index: number): ArrayLike<number>;
  /** 操作のバイト列。 */
  frameOpData(id: number, index: number): Uint8Array;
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
  /** 当てた操作が扱った画素の合計（`maxAnimationWork` と比べる）。 */
  work: number;
  /** コマごとの絵（描ける形）。作り終えたもの。 */
  bitmaps: Map<number, DrawableImage>;
  /** 絵を作っている最中のコマ。 */
  pending: Set<number>;
  /** いま見せている絵。次のコマの絵ができるまでは、これを見せ続ける。 */
  shown?: DrawableImage;
  /** 見せる絵が変わるたびに増える。描き直すかの判断に使う。 */
  version: number;
  /** コマの画素に使ってよいバイト数（`animationShare`）。超えたら、コマを捨てて根だけを描く。 */
  frameBudget: number;
  /** 合計に予約したバイト数（`Entry.bytes` に含む）。コマを捨てたら 0 に戻す。 */
  reserved: number;
  /**
   * 絵を作れなかった画素と、そのコマ。同じコマの同じ画素の絵は作り直さない（描き直すたびに試し続けないため）。
   * 画素は弱く持つので、コマが作り直されたら、ここからも消える。
   */
  failed: WeakMap<Pixels, Set<number>>;
  /**
   * 読み解きや絵づくりの途中で捨てたときに、終わるまで `ImageCache.inflight` に残しておく予約のバイト数。
   * 途中の処理はまだ画素を持っているので、終わるまでほかに使わせない。
   */
  held: number;
}

interface Entry {
  serial: number;
  /** 同じ ID で送り直された画像の、初めの通し番号（`ImageSource.imageInfo`）。 */
  firstSerial: number;
  /** 根の絵。送り直された画像を読み解き終えるまでは、前の画像の絵（`stale`）。 */
  image?: DrawableImage;
  /** いまの `serial` の根を、通常の画像として読み解き始めたか。 */
  started?: boolean;
  /** 根を読み解いている最中か（送り直される前の画像のこともある）。重ねて始めない。 */
  decoding?: boolean;
  anim?: AnimState;
  /**
   * 読み解いた画素に使っているバイト数（`recount`）と、アニメーションに予約したバイト数
   * （`AnimState.reserved`）の和。読み解いている間の見込みは、ここではなく `ImageCache.inflight` に数える。
   */
  bytes: number;
  /** 最後に使った描画の番号（`ImageCache.generation`）。 */
  usedIn?: number;
  /**
   * 合計の上限のために捨てた画像なら、読み解き直すのに要るバイト数。その場所を空けられるように
   * なるまで、読み解き直さない（読み解くたびにほかを捨てて、描くたびに読み解き直すのを防ぐ）。
   */
  evicted?: number;
}

/** `imageInfo` の画像の、まだ何も読み解いていない `Entry`。 */
function newEntry(c: ImageCache, info: ArrayLike<number>): Entry {
  return { serial: info[0], firstSerial: info[5], bytes: 0, usedIn: c.generation };
}

/** 見せている絵が、送り直される前の画像のものか。 */
function stale(e: Entry): boolean {
  return e.image !== undefined && (!e.started || e.decoding === true);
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

/**
 * アニメーション 1 つが同時に持ちうる絵の数。覚えておく絵（`BITMAP_LIMIT`）と、見せている絵と、
 * 作っている最中の絵 1 つ。
 */
const BITMAP_SLOTS = BITMAP_LIMIT + 2;

/** 1 つの画像が持てるコマの数の上限（コアの `animation::MAX_FRAMES` と同じ）。 */
const MAX_FRAMES = 1000;

/** コマの表示時間を数え始めた時刻。 */
interface Timer {
  current: number;
  since: number;
}

/**
 * 読み解いた画像を ID ごとに覚えておく入れ物（`createImageCache` で作る）。画像が消えたら捨て、同じ ID で
 * 送り直されたら、新しい画像を読み解き終えるまで前の絵を返す（`syncImageCache`）。読み解けない画像は描かない（エラーにしない）。読み解きは
 * 非同期なので、終わったら `onReady` を呼ぶ。
 *
 * コマを足した画像（アニメーション）は、コマを作る操作を順に当てて画素を作り、いまのコマの
 * 絵を返す（`getImage`）。コマを進める時刻は `tickImage` で決める。時計はこちらが持つ。
 */
export interface ImageCache {
  readonly source: ImageSource;
  readonly decoder: ImageDecoder;
  /** 読み解きが終わった（描き直してよい）ことを知らせる。 */
  readonly onReady: () => void;
  readonly limits: Readonly<ImageLimits>;
  /** 画像。並びは使った順（古いものが先）。 */
  readonly entries: Map<number, Entry>;
  readonly timers: Map<number, Timer>;
  /** `entries` の `bytes` の合計。 */
  used: number;
  /**
   * 読み解いている最中の画素の見込みのバイト数の合計。読み解きが終わる（成功しても失敗しても）まで
   * 減らさない（画像が捨てられても、読み解きそのものは止まらないため）。
   */
  inflight: number;
  /** 描画の番号。`syncImageCache`（描画ごとに 1 回）のたびに増える。 */
  generation: number;
  /** 次の描画で試すために描き直しを頼んだ描画の番号（同じ描画で何度も頼まない）。 */
  retryAsked: number;
}

/** 空の `ImageCache` を作る。`limits` で省いたものは `DEFAULT_IMAGE_LIMITS` の値。 */
export function createImageCache(
  source: ImageSource,
  decoder: ImageDecoder,
  onReady: () => void,
  limits: Partial<ImageLimits> = {},
): ImageCache {
  const merged = { ...DEFAULT_IMAGE_LIMITS, ...limits };
  // 画像 1 つの見込みが合計の上限を超えないようにする（超える画像は、どのみち描けない）
  merged.maxPixels = Math.min(merged.maxPixels, Math.floor(merged.maxBytes / 4));
  return {
    source,
    decoder,
    onReady,
    limits: merged,
    entries: new Map(),
    timers: new Map(),
    used: 0,
    inflight: 0,
    generation: 0,
    retryAsked: -1,
  };
}

/** 読み解いた画素と、読み解いている最中の画素の見込みに使っているバイト数の合計。 */
export function usedImageBytes(c: ImageCache): number {
  return c.used + c.inflight;
}

/*
 * 合計の上限の決まり（ここにまとめる）:
 * - 数えるもの: 画像の読み解いた画素（`entries` の `bytes`）と、読み解いている最中の見込み
 *   （`inflight`）。アニメーションは、コマと絵に使いうる大きさを、コマを作り始める前に 1 回で予約する
 *   （`startAnimation`）。予約を超えるコマは作らず、根だけを描く（`checkAnimation`）。途中で場所を
 *   取りに行かない。
 * - 場所を空けるときに捨ててよいのは、いまの描画でも 1 つ前の描画でも使っていない画像だけ
 *   （`evictable`）。見えている画像どうしは捨て合わない（捨て合うと、描くたびに読み解き直し続ける）。
 * - 空けられなければ、読み解きを始めない（次の描画で試す）。育って上限を超えた画像は、自分を捨てる。
 * - 捨てた画像は、場所を空けられるようになるまで読み解き直さない（`getImage`）。
 * - 送り直された画像の場所を空けられないのが、見せ続けている前の絵のせいなら、その絵を捨てる
 *   （`makeRoomFor`）。
 */

/** 画像 `id` のために場所を空けるとき、捨ててよい画像か。 */
function evictable(c: ImageCache, id: number, other: number, e: Entry): boolean {
  return other !== id && e.bytes > 0 && (e.usedIn ?? -Infinity) < c.generation - 1;
}

/**
 * 画像 `id` のために、合計に `bytes` を足せるだけの場所を空ける。捨ててよい画像を古いものから
 * 捨てる。空けられなければ何も捨てずに `false`。
 */
function makeRoom(c: ImageCache, id: number, bytes: number): boolean {
  let over = usedImageBytes(c) + bytes - c.limits.maxBytes;
  if (over <= 0) return true;
  const victims: [number, Entry][] = [];
  for (const [other, e] of c.entries) {
    if (over <= 0) break;
    if (!evictable(c, id, other, e)) continue;
    victims.push([other, e]);
    over -= freeable(e);
  }
  if (over > 0) {
    retryIfNextDrawCan(c);
    return false;
  }
  for (const [other, e] of victims) evict(c, other, e);
  return true;
}

/** `entry` のために `makeRoom` で場所を空ける。空かなければ、見せ続けている前の絵を捨てて、もう一度試す。 */
function makeRoomFor(c: ImageCache, id: number, entry: Entry, bytes: number): boolean {
  if (makeRoom(c, id, bytes)) return true;
  if (!stale(entry)) return false;
  setPicture(c, id, entry, undefined);
  return makeRoom(c, id, bytes);
}

/** 根の絵を `image` に替え、前の絵を閉じて、使うバイト数を数え直す。 */
function setPicture(
  c: ImageCache,
  id: number,
  entry: Entry,
  image: DrawableImage | undefined,
): void {
  entry.image?.close?.();
  entry.image = image;
  recount(c, id, entry);
}

/**
 * 画像 `e` を捨てたときに、すぐ空く バイト数。読み解きや絵づくりが途中のアニメーションの予約は、
 * 捨てても終わるまで数えたまま（`AnimState.held`）なので、空かない。
 */
function freeable(e: Entry): number {
  const a = e.anim;
  return a && (a.busy || a.pending.size > 0) ? e.bytes - a.reserved : e.bytes;
}

/**
 * 場所を空けられなかったとき、この描画が終わってから、1 つ前の描画で使い、この描画では使わなかった
 * 画像（スクロールで見えなくなった画像など）が場所をふさいでいるかを見る。あれば、次の描画では
 * それを捨てられるので、描き直しを 1 回頼む。この描画で使った画像だけなら頼まない（描き直し続ける）。
 */
function retryIfNextDrawCan(c: ImageCache): void {
  if (c.retryAsked === c.generation) return;
  const generation = (c.retryAsked = c.generation);
  queueMicrotask(() => {
    if (c.generation !== generation) return;
    for (const e of c.entries.values()) {
      if (e.bytes > 0 && e.usedIn === generation - 1) {
        c.onReady();
        return;
      }
    }
  });
}

/**
 * 画像 `entry` が使うバイト数を数え直す。合計が上限を超えたら、捨ててよい画像を捨てて場所を空け、
 * 空けられなければその画像を捨てる。
 */
function recount(c: ImageCache, id: number, entry: Entry): void {
  const bytes = bytesOf(entry.image) + (entry.anim?.reserved ?? 0);
  c.used += bytes - entry.bytes;
  entry.bytes = bytes;
  if (!makeRoom(c, id, 0)) evict(c, id, entry);
}

/**
 * 合計の上限のために、画像を捨てる。`needs`（バイト）の場所を空けられるようになるまで、読み解き直さない
 * （`getImage`）。
 */
function evict(c: ImageCache, id: number, entry: Entry, needs = entry.bytes): void {
  dropEntry(c, id, entry);
  const { serial, firstSerial, usedIn } = entry;
  c.entries.set(id, { serial, firstSerial, bytes: 0, evicted: needs, usedIn });
}

/**
 * 形式 `format` で幅 `width`・高さ `height` のデータを読み解いた後の、見込みのバイト数。圧縮した
 * PNG は、戻すまで大きさが分からないので、画素の数の上限で見込む。画素の数の上限を超える画像は
 * 読み解かないので、見込みは `maxBytes` を超えない。
 */
function estimate(c: ImageCache, format: number, compressed: boolean, width: number, height: number): number {
  const pixels =
    format === 2 && compressed
      ? c.limits.maxPixels
      : Math.min(Math.max(width * height, 0) || 0, c.limits.maxPixels);
  return pixels * 4;
}

/** 使った画像を、使った順の最後へ動かす。 */
function touchEntry(c: ImageCache, id: number, entry: Entry): void {
  c.entries.delete(id);
  c.entries.set(id, entry);
  entry.usedIn = c.generation;
}

/**
 * 持っている画像に合わせて、いらなくなったものを捨てる。描画ごとに 1 回呼ぶ。同じ ID で送り直された画像は、
 * 新しい画像を読み解き終えるまで見せる絵だけを残す（消してから送られた画像の絵は、残さない）。
 */
export function syncImageCache(c: ImageCache): void {
  c.generation++;
  if (c.entries.size === 0) return;
  const alive = new Map<number, number>();
  const flat = c.source.imageSerials();
  for (let i = 0; i + 1 < flat.length; i += 2) alive.set(flat[i], flat[i + 1]);
  for (const [id, entry] of c.entries) {
    const serial = alive.get(id);
    if (serial === entry.serial) continue;
    const resent =
      serial !== undefined && c.source.imageInfo(id)[5] === entry.firstSerial;
    if (resent && entry.evicted === undefined) renewEntry(c, id, entry, serial);
    else dropEntry(c, id, entry);
  }
  for (const id of c.timers.keys()) {
    if (!alive.has(id)) c.timers.delete(id);
  }
}

/** 同じ ID で送り直された画像に合わせる。見せていた絵だけを残し、ほかは初めから読み解き直す。 */
function renewEntry(c: ImageCache, id: number, entry: Entry, serial: number): void {
  const shown = entry.anim?.shown;
  dropAnimation(c, entry, shown);
  entry.serial = serial;
  entry.started = false;
  if (shown) setPicture(c, id, entry, shown);
  else recount(c, id, entry);
}

/** 画像 `id` の、コマを足してあれば、その状態。 */
function animationOf(c: ImageCache, id: number): ArrayLike<number> | undefined {
  const info = c.source.animationInfo(id);
  return info.length >= 5 && info[4] > 0 ? info : undefined;
}

/**
 * 時刻 `now`（ミリ秒）で、画像 `id` のコマを進める。表示時間が過ぎていたら次のコマへ。
 * 回し続けている（また呼ぶ必要がある）なら `true`。
 */
export function tickImage(c: ImageCache, id: number, now: number): boolean {
  // コマを使わなくなった画像（根だけを描く）は、回さない
  if (c.entries.get(id)?.anim?.dead) return false;
  const info = animationOf(c, id);
  if (!info) return false;
  const [frames, current, state, gap] = Array.from(info);
  if (frames < 2) return false;
  const timer = c.timers.get(id);
  if (!timer || timer.current !== current || state === 1) {
    c.timers.set(id, { current, since: now });
    return state !== 1;
  }
  if (now - timer.since >= Math.max(gap, 0)) {
    if (c.source.animationStep(id)) {
      const after = c.source.animationInfo(id);
      c.timers.set(id, { current: after[1] ?? current, since: now });
    } else {
      timer.since = now;
    }
  }
  return true;
}

/** 画像 `id` の絵が変わるたびに増える数（アニメーションでなければ 0）。 */
export function imageVersion(c: ImageCache, id: number): number {
  return c.entries.get(id)?.anim?.version ?? 0;
}

/** 読み解き終えた画像。まだ、または読み解けなかったら `undefined`（初めて頼まれたら読み解きを始める）。 */
export function getImage(c: ImageCache, id: number): DrawableImage | undefined {
  let entry = c.entries.get(id);
  if (entry?.evicted !== undefined) {
    // 捨てた画像は、いまの描画と 1 つ前の描画で使っていない画像を捨てて場所を空けられるときだけ読み解き直す
    entry.usedIn = c.generation;
    if (!makeRoom(c, id, entry.evicted)) return undefined;
    c.entries.delete(id);
    entry = undefined;
  }
  if (!entry) {
    const info = c.source.imageInfo(id);
    if (info.length < 5) return undefined;
    entry = newEntry(c, info);
  }
  touchEntry(c, id, entry);
  // コマを使えない画像は、根だけを通常の画像として描く
  const anim = entry.anim?.dead ? undefined : animationOf(c, id);
  if (anim) return getAnimated(c, id, entry, anim);
  startDecode(c, id, entry);
  // 始められず、覚えておくものも無ければ、次に頼まれたときに初めから試す
  if (!entry.started && !entry.decoding && !entry.anim) c.entries.delete(id);
  return entry.image;
}

/**
 * 画像そのもの（根）を、まだなら読み解き始める。送り直される前の画像を読み解いている最中か、場所を
 * 空けられないときは、始めない（次に頼まれたときに試す）。描けない画像なら、見せている前の絵を捨てる。
 */
function startDecode(c: ImageCache, id: number, entry: Entry): void {
  if (entry.started || entry.decoding) return;
  const info = c.source.imageInfo(id);
  if (info.length < 5) return;
  const [, format, compressed, width, height] = Array.from(info);
  const undrawable = () => {
    entry.started = true;
    setPicture(c, id, entry, undefined);
  };
  // 読み解く前に大きさが分かって上限を超える画像は、描けないので、場所を予約せずに断る
  // （描けない画像のために、ほかの画像を捨てない）。圧縮していない PNG は IHDR の幅と高さで
  // 確かめて見込む（`imageInfo` の幅と高さは 0 のことがある）。バイト列はそのときだけ先に読む
  let data: Uint8Array | undefined;
  let size = { width, height };
  if (format === 2 && compressed === 0) {
    data = c.source.imageData(id);
    const header = pngSize(data);
    if (!header) return undrawable();
    size = header;
  }
  const knownSize = format !== 2 || compressed === 0;
  if (knownSize && !fits(size.width, size.height, c.limits.maxPixels)) return undrawable();
  const reserved = estimate(c, format, compressed !== 0, size.width, size.height);
  if (!makeRoomFor(c, id, entry, reserved)) return;
  data ??= c.source.imageData(id);
  entry.started = entry.decoding = true;
  c.inflight += reserved;
  const done = (image: DrawableImage | undefined) => {
    // 見込みを返してから、実際の大きさで数える
    c.inflight -= reserved;
    entry.decoding = false;
    if (c.entries.get(id) !== entry) {
      image?.close?.();
    } else if (image || entry.started) {
      // 読み解けない画像は描かない。読み解く間に送り直されていたら（`started` が偽）、読み解けた絵は、その次の
      // 画像を読み解き終えるまで見せ、読み解けなければ、前の絵を見せ続ける
      setPicture(c, id, entry, image);
    }
    c.onReady();
  };
  void decodeImage(c, info, data).then(done, () => done(undefined));
}

function dropEntry(c: ImageCache, id: number, entry: Entry): void {
  c.entries.delete(id);
  entry.image?.close?.();
  entry.image = undefined;
  dropAnimation(c, entry);
  c.used -= entry.bytes;
  entry.bytes = 0;
}

/**
 * コマの画素と絵を、`keep` のほかは捨てて、アニメーションをやめる。予約の分の `entry.bytes` は、呼ぶ側が
 * 数え直す。
 */
function dropAnimation(c: ImageCache, entry: Entry, keep?: DrawableImage): void {
  const a = entry.anim;
  if (!a) return;
  entry.anim = undefined;
  dropFrames(a, keep);
  // 読み解きや絵づくりが途中なら、予約は終わるまで inflight に残す（releaseHeld）
  if (a.busy || a.pending.size > 0) {
    a.held += a.reserved;
    c.inflight += a.reserved;
  }
  // 途中の処理が後で終わっても、もう返さない
  a.reserved = 0;
}

/** 捨てたアニメーションの途中の処理が全部終わったら、残しておいた予約を返す。 */
function releaseHeld(c: ImageCache, a: AnimState): void {
  if (a.held > 0 && !a.busy && a.pending.size === 0) {
    c.inflight -= a.held;
    a.held = 0;
    // 場所が空いたので、入れなかった画像を描けるよう、描き直しを頼む
    c.onReady();
  }
}

/** アニメーションのコマの画素と絵を捨てる。`keep` の絵は閉じない。 */
function dropFrames(a: AnimState, keep?: DrawableImage): void {
  const all = new Set([...a.bitmaps.values(), a.shown]);
  for (const b of all) if (b !== keep) b?.close?.();
  a.bitmaps.clear();
  a.shown = undefined;
  a.frames = [];
}

async function decodeImage(
  c: ImageCache,
  info: ArrayLike<number>,
  data: Uint8Array,
): Promise<DrawableImage | undefined> {
  const [, format, compressed, width, height] = Array.from(info);
  if (format !== 2 && !fits(width, height, c.limits.maxPixels)) return undefined;
  let bytes = data;
  if (compressed) bytes = await c.decoder.inflate(bytes, inflateLimit(format, width, height));
  if (format === 2) {
    if (!pngFits(c, bytes)) return undefined;
    return c.decoder.fromPng(bytes);
  }
  const pixels = fromRaw(bytes, format === 0 ? 3 : 4, width, height);
  if (!pixels) return undefined;
  return c.decoder.fromRgba(pixels.rgba, width, height);
}

/**
 * 形式 `format`（0 RGB、1 RGBA、2 PNG）のデータを、画素の並びに読み解く。画素の数が `maxPixels`
 * （既定は画素の数の上限）を超えるものは読み解かない。
 */
async function toPixels(
  c: ImageCache,
  format: number,
  compressed: boolean,
  data: Uint8Array,
  width: number,
  height: number,
  maxPixels = c.limits.maxPixels,
): Promise<Pixels | undefined> {
  if (format !== 2 && !fits(width, height, maxPixels)) return undefined;
  const bytes = compressed
    ? await c.decoder.inflate(data, inflateLimit(format, width, height))
    : data;
  if (format === 2) {
    return pngFits(c, bytes, maxPixels) ? c.decoder.toRgba?.(bytes) : undefined;
  }
  return fromRaw(bytes, format === 0 ? 3 : 4, width, height);
}

/** PNG の幅と高さ（IHDR）が読めて、画素の数 `maxPixels` に収まるか。読み解く前に確かめる。 */
function pngFits(c: ImageCache, bytes: Uint8Array, maxPixels = c.limits.maxPixels): boolean {
  const size = pngSize(bytes);
  return size !== undefined && fits(size.width, size.height, maxPixels);
}

/**
 * アニメーション `a` のコマが上限を超えたら、コマを捨てて根だけを（通常の画像として）描くようにする。
 * 続けてよいなら `true`。
 */
function checkAnimation(c: ImageCache, entry: Entry, a: AnimState): boolean {
  if (frameBytes(a) <= a.frameBudget && a.work <= c.limits.maxAnimationWork) return true;
  a.dead = true;
  dropFrames(a);
  // 作っている途中の絵は、まだ画素を持っている。予約は終わるまで inflight に残す（releaseHeld）
  if (a.pending.size > 0) {
    a.held += a.reserved;
    c.inflight += a.reserved;
  }
  shrinkReservation(c, entry, a, 0);
  c.onReady(); // 根を通常の画像として描き直す
  return false;
}

/**
 * アニメーション `id` が、コマと絵に使いうるバイト数を、読み解く前に決める（`shareOf`）。根の大きさが
 * 読み解く前に分からない（圧縮した PNG）ときは `maxAnimationBytes` を取り、根を読み解いたら実際の
 * 大きさに縮める（縮めるだけで、増やさない）。根が画素の数の上限を超えるなら `undefined`。
 */
function animationShare(
  c: ImageCache,
  id: number,
): { frames: number; total: number; root?: number } | undefined {
  const info = c.source.imageInfo(id);
  if (info.length < 5) return undefined;
  const [, format, compressed, width, height] = Array.from(info);
  if (format === 2 && compressed !== 0) {
    return { frames: c.limits.maxAnimationBytes, total: c.limits.maxAnimationBytes };
  }
  const size = format === 2 ? pngSize(c.source.imageData(id)) : { width, height };
  if (!size || !fits(size.width, size.height, c.limits.maxPixels)) return undefined;
  const root = size.width * size.height * 4;
  return { ...shareOf(c, root), root };
}

/**
 * 根が `rootBytes` のアニメーションの、コマの画素に使ってよいバイト数（`frames`）と、予約するバイト数
 * （`total`）。コマはどれも根と同じ大きさなので、使いうるのは「根 × コマの数の上限」と「根 × 同時に
 * 持ちうる絵の数」の和。予約は `maxAnimationBytes` を超えない。絵の分を除いて根 1 つ分も残らないなら、
 * `frames` は根より小さくなり、コマは使えない。
 */
function shareOf(c: ImageCache, rootBytes: number): { frames: number; total: number } {
  const total = Math.min(c.limits.maxAnimationBytes, rootBytes * (MAX_FRAMES + BITMAP_SLOTS));
  return { frames: total - rootBytes * BITMAP_SLOTS, total };
}

/**
 * アニメーションのコマを作り始める前に、合計に場所を予約する。予約が合計の上限を超えるか、根が
 * 大きすぎるなら、コマを使わず根だけを描く。場所を空けられなければ、始めずに `undefined`（次に
 * 頼まれたときに試す）。
 */
function startAnimation(c: ImageCache, id: number, entry: Entry): AnimState | undefined {
  const share = animationShare(c, id);
  const a: AnimState = {
    frames: [],
    applied: 0,
    busy: false,
    // コマを使えないと分かっていれば、予約を取りに行かずに根だけを描く
    dead:
      share === undefined ||
      share.total > c.limits.maxBytes ||
      (share.root !== undefined && share.frames < share.root),
    bitmaps: new Map(),
    pending: new Set(),
    version: 0,
    frameBudget: share?.frames ?? 0,
    work: 0,
    reserved: 0,
    held: 0,
    failed: new WeakMap(),
  };
  if (!a.dead && share) {
    if (!makeRoomFor(c, id, entry, share.total)) return undefined;
    a.reserved = share.total;
    entry.bytes += share.total;
    c.used += share.total;
  }
  entry.anim = a;
  return a;
}

/** アニメーション `a` の予約を、`bytes` に変える（減らすだけ）。 */
function shrinkReservation(c: ImageCache, entry: Entry, a: AnimState, bytes: number): void {
  const freed = a.reserved - bytes;
  if (freed <= 0) return;
  a.reserved = bytes;
  entry.bytes -= freed;
  c.used -= freed;
}

function getAnimated(
  c: ImageCache,
  id: number,
  entry: Entry,
  info: ArrayLike<number>,
): DrawableImage | undefined {
  const a = entry.anim ?? startAnimation(c, id, entry);
  if (!a) {
    // 場所を空けられなかった。根だけの画像を読み解いていなければ、次に頼まれたときに初めから試す
    if (!entry.image && !entry.started && !entry.decoding) c.entries.delete(id);
    return entry.image;
  }
  if (a.dead) {
    // コマを使えない。根だけを通常の画像として描く
    startDecode(c, id, entry);
    return entry.image;
  }
  if (a.applied < info[4] && !a.busy && !a.dead) void pump(c, id, entry, a);
  const frame = info[1];
  const bitmap = a.bitmaps.get(frame);
  if (bitmap) {
    if (a.shown !== bitmap) {
      const old = a.shown;
      a.shown = bitmap;
      a.version++;
      // 前に見せていた絵が、もうどのコマの絵でもなければ（操作で作り直された）、閉じる
      if (old && ![...a.bitmaps.values()].includes(old)) old.close?.();
    }
    if (stale(entry)) setPicture(c, id, entry, undefined);
    return bitmap;
  }
  const pixels = a.frames[frame - 1];
  // 作っている最中の絵は 1 つまで（予約は、その 1 つ分を数えている）
  if (pixels && a.pending.size === 0 && !a.failed.get(pixels)?.has(frame)) {
    a.pending.add(frame);
    void c.decoder.fromRgba(pixels.rgba.slice(), pixels.width, pixels.height).then(
      (image) => {
        a.pending.delete(frame);
        if (entry.anim !== a || a.frames[frame - 1] !== pixels) {
          // 捨てられたか、操作でこのコマが変わった（古い絵なので使わない）
          image.close?.();
        } else {
          a.bitmaps.set(frame, image);
          trim(a);
        }
        releaseHeld(c, a);
        c.onReady();
      },
      () => {
        // 作れない絵は描かない（同じ画素では作り直さない）。待っていたほかのコマの絵を作れるよう、描き直しを頼む
        a.pending.delete(frame);
        a.failed.set(pixels, (a.failed.get(pixels) ?? new Set()).add(frame));
        if (entry.anim === a && stale(entry)) setPicture(c, id, entry, undefined);
        releaseHeld(c, a);
        c.onReady();
      },
    );
  }
  return a.shown ?? entry.image;
}

/** 覚えている絵が多すぎたら、見せていない古いものから閉じる。 */
function trim(a: AnimState): void {
  for (const [frame, image] of a.bitmaps) {
    if (a.bitmaps.size <= BITMAP_LIMIT) break;
    if (image === a.shown) continue;
    a.bitmaps.delete(frame);
    image.close?.();
  }
}

/** 届いている操作を、まだ当てていないぶん順に当てる。 */
async function pump(c: ImageCache, id: number, entry: Entry, a: AnimState): Promise<void> {
  a.busy = true;
  const alive = () => entry.anim === a;
  try {
    if (a.frames.length === 0) {
      const info = c.source.imageInfo(id);
      if (info.length < 5) return;
      const [, format, compressed, width, height] = Array.from(info);
      // 根は予約に収まる大きさまでしか読み解かない（圧縮した PNG は、読み解くまで大きさが分からない）
      const root = await toPixels(
        c,
        format,
        compressed !== 0,
        c.source.imageData(id),
        width,
        height,
        Math.min(c.limits.maxPixels, Math.floor(a.reserved / 4)),
      );
      if (!alive()) return;
      if (!root) {
        a.dead = true;
        shrinkReservation(c, entry, a, 0);
        return;
      }
      // 圧縮した PNG は、根の大きさが分かったので、予約を実際の大きさに縮める
      const share = shareOf(c, root.rgba.length);
      a.frameBudget = Math.min(a.frameBudget, share.frames);
      shrinkReservation(c, entry, a, share.total);
      a.frames.push(root);
      if (!checkAnimation(c, entry, a)) return;
    }
    let sliceStart = performance.now();
    for (;;) {
      const total = animationOf(c, id)?.[4] ?? 0;
      if (a.applied >= total || !alive()) break;
      const op = c.source.frameOp(id, a.applied);
      if (op.length === 0) break;
      // 操作は await しても待たずに続くことがあるので、時間で区切ってほかの仕事にゆずる
      if (performance.now() - sliceStart >= ANIMATION_SLICE_MS) {
        await yieldToEventLoop();
        if (!alive() || a.dead) return;
        sliceStart = performance.now();
        continue;
      }
      a.work += a.frames[0].width * a.frames[0].height;
      if (!checkAnimation(c, entry, a)) return;
      if (op[0] === 2) {
        deleteFrame(a, op[1]);
      } else {
        const touched = await applyFrameOp(c, id, a, op, a.applied);
        if (!alive()) return;
        // 変わったコマの絵は作り直す
        dropBitmap(a, touched);
      }
      a.applied++;
      if (!checkAnimation(c, entry, a)) return;
    }
  } catch {
    // 根が読めなければ、コマは使わない。操作が当てられないだけなら、飛ばして次へ
    if (a.frames.length === 0) {
      a.dead = true;
      shrinkReservation(c, entry, a, 0);
    }
  } finally {
    a.busy = false;
    releaseHeld(c, a);
    // 途中で終わったとき（根が読めずに予約を返したときなど）も、描き直しを頼む。場所が空いて、ほかの画像が
    // 描けるようになっていることがある
    if (alive()) c.onReady();
  }
}

/** コマ `frame`（1 始まり）の絵を捨てる。見せている絵は、次の絵ができるまで見せるので閉じない。 */
function dropBitmap(a: AnimState, frame: number): void {
  const old = a.bitmaps.get(frame);
  a.bitmaps.delete(frame);
  if (old && old !== a.shown) old.close?.();
}

/** コマ `frame`（1 始まり）を消し、後ろのコマの画素と絵の番号を 1 つずつ減らす。 */
function deleteFrame(a: AnimState, frame: number): void {
  dropBitmap(a, frame);
  a.frames.splice(frame - 1, 1);
  const kept = [...a.bitmaps];
  a.bitmaps.clear();
  for (const [n, image] of kept) a.bitmaps.set(n > frame ? n - 1 : n, image);
}

/** コマを作る・合成する操作 1 つを当てる。変わったコマの番号（1 始まり）を返す。 */
async function applyFrameOp(
  c: ImageCache,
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
  const data = c.source.frameOpData(id, index);
  try {
    // コマは根と同じ大きさなので、根より大きな差分は読み解かない（予約は根の大きさで数えている）
    const pixels = await toPixels(
      c,
      format,
      compressed !== 0,
      data,
      width,
      height,
      root.width * root.height,
    );
    if (pixels) compose(canvas, pixels, 0, 0, x, y, pixels.width, pixels.height, overwrite !== 0);
  } catch {
    // 下地のまま
  }
  if (target > a.frames.length) a.frames.push(canvas);
  else a.frames[target - 1] = canvas;
  return target;
}

/** 全部捨てる。 */
export function disposeImageCache(c: ImageCache): void {
  for (const [id, entry] of [...c.entries]) dropEntry(c, id, entry);
  c.timers.clear();
}
