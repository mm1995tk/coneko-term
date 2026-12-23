/** `open` が欄に足す要素と、その中の画面を描く canvas を作る。 */
export function createScreenElement(
  doc: Document,
  background: string,
): { element: HTMLElement; canvas: HTMLCanvasElement } {
  const element = doc.createElement("div");
  element.className = "coneko-term";
  Object.assign(element.style, {
    position: "relative",
    width: "100%",
    height: "100%",
    overflow: "hidden",
    outline: "none",
    background,
  });
  const canvas = doc.createElement("canvas");
  canvas.className = "coneko-term-screen";
  Object.assign(canvas.style, { position: "absolute", left: "0", top: "0" });
  element.appendChild(canvas);
  return { element, canvas };
}

/**
 * フォントを読み終えたら `remeasure` を呼ぶ（読む前は代わりのフォントの大きさになる）。
 * `spec` は CSS の `font` の値。戻り値は後始末。
 */
export function watchFonts(
  doc: Document,
  spec: string,
  remeasure: () => void,
): () => void {
  const fonts = doc.fonts;
  if (!fonts) return () => {};
  void fonts.load(spec).then(remeasure, () => {});
  void fonts.ready.then(remeasure, () => {});
  fonts.addEventListener("loadingdone", remeasure);
  return () => fonts.removeEventListener("loadingdone", remeasure);
}

/** `watchPixelRatio` が呼ぶもの。 */
interface PixelRatioHost {
  /** もう見なくてよいか（ターミナルを後始末した）。 */
  disposed(): boolean;
  /** 倍率が変わった。測り直す。 */
  measure(): void;
  /** 測り直したあと、このフレームの中で描き直す（測り直すと canvas が空になることがある）。 */
  render(): void;
  /** 描くフレームごとに呼ぶ。canvas を画面の点の境目にそろえる。 */
  snap(dpr: number): void;
}

/**
 * `devicePixelRatio` が変わったら（別のディスプレイへ動かした、ズームした）測り直して描き直す。
 * あわせて、フレームごとに `snap` を呼ぶ。戻り値は後始末。
 */
export function watchPixelRatio(
  doc: Document,
  host: PixelRatioHost,
): () => void {
  const win = doc.defaultView;
  if (!win) return () => {};
  let dpr = win.devicePixelRatio || 1;
  let stopped = false;
  // WebKit はページの拡大で DPR が変わっても resolution の change を出さないことがある。
  // 通知には頼らず、描画前に値を比べる。背景タブでは rAF と一緒に監視も休む。
  const check = () => {
    if (stopped || host.disposed()) return;
    const next = win.devicePixelRatio || 1;
    if (next !== dpr) {
      dpr = next;
      host.measure();
      if (stopped || host.disposed()) return;
      host.render();
    }
    host.snap(dpr);
    if (!stopped && !host.disposed()) frame = win.requestAnimationFrame(check);
  };
  let frame = win.requestAnimationFrame(check);
  return () => {
    stopped = true;
    win.cancelAnimationFrame(frame);
  };
}

/** canvas をずらした量（CSS ピクセル）。 */
export interface CanvasShift {
  readonly left: number;
  readonly top: number;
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
 * 欄の要素の左上が画面の点の途中にあれば、canvas を点の境目までずらす（{@link pixelSnapOffset}）。
 * 描くフレームごとに呼ぶ（欄は大きさを変えずに動くこともあるので、大きさの変化だけでは見逃す）。
 * `before` は直前にずらした量。変わったときだけ canvas に書き、新しい量を返す。
 */
export function snapToPixelGrid(
  element: HTMLElement,
  canvas: HTMLCanvasElement,
  dpr: number,
  before: CanvasShift,
): CanvasShift {
  const r = element.getBoundingClientRect();
  const left = pixelSnapOffset(r.left, dpr);
  const top = pixelSnapOffset(r.top, dpr);
  if (left === before.left && top === before.top) return before;
  canvas.style.left = `${left}px`;
  canvas.style.top = `${top}px`;
  return { left, top };
}
