import { WasmMouseButton } from "../wasm/coneko_term_wasm.js";
import type { UrlClick } from "./urls.js";

/** `Terminal.handleMouse` に渡すポインターのイベント。 */
export interface MouseInput {
  /** 押した、離した、動かした、窓から出た（`leave`。kitty の拡張）。 */
  type: "down" | "up" | "move" | "leave";
  /** DOM の `MouseEvent.button` と同じ（0 左、1 真ん中、2 右、3 戻る、4 進む）。`down` と `up` が使う。 */
  button: number;
  /** 見えている画面の列（0 始まり）。範囲の外は端に寄せる。 */
  col: number;
  /** 見えている画面の行（0 始まり）。範囲の外は端に寄せる。 */
  row: number;
  /**
   * 画面の左端からの CSS ピクセル（`CSI ? 1016 h` のときだけ使う）。範囲の外は端に寄せる（`open` していなければ、
   * セルの大きさが分からないので、右と下は寄せない）。
   */
  x?: number;
  /**
   * `col` のセルの右半分にいるか。あれば、ドラッグで選ぶ範囲の端をセルの境目で決める
   * （左半分から右半分へ動かせば、その 1 字を選ぶ）。無ければ、押したセルから今のセルまでを
   * 両端を含めて選ぶ（同じセルの中では選ばない）。
   */
  rightHalf?: boolean;
  /** 画面の上端からの CSS ピクセル（`CSI ? 1016 h` のときだけ使う）。範囲の外は `x` と同じ。 */
  y?: number;
  /** Shift を押している。 */
  shiftKey?: boolean;
  /** Alt（Option）を押している。 */
  altKey?: boolean;
  /** Ctrl を押している。 */
  ctrlKey?: boolean;
  /** cmd（macOS）/ Windows キーを押している。`onUrlClick` に伝わるだけで、PTY への報告には使わない。 */
  metaKey?: boolean;
  /** 連続して押した回数（DOM の `MouseEvent.detail`）。1 は範囲、2 は単語、3 は行。`down` だけが使う。 */
  clickCount?: number;
  /**
   * 今押しているボタン（DOM の `MouseEvent.buttons`）。`move` だけが使う。
   * あれば、押したボタンがもう離れている `move` を、離した（`up`）として扱う。
   * 右クリックのメニューなどが離したイベントを取ったとき、押したままの扱いが残らないようにするため。
   */
  buttons?: number;
}

/** `Terminal.handleWheel` に渡すホイールのイベント。 */
export interface WheelInput {
  /** 縦の量（DOM の `WheelEvent.deltaY`）。負が上。 */
  deltaY: number;
  /** 横の量（DOM の `WheelEvent.deltaX`）。負が左。無ければ 0。マウスの報告が有効なときだけ使う。 */
  deltaX?: number;
  /** イベントの時刻（ミリ秒。DOM の `WheelEvent.timeStamp`）。一続きの動きの区切りに使う（無ければ `performance.now()`）。 */
  time?: number;
  /** 0 がピクセル、1 が行、2 がページ（DOM の `WheelEvent.deltaMode`）。 */
  deltaMode?: number;
  /** 見えている画面の列（0 始まり）。報告が有効なときだけ使う（無ければ 0）。 */
  col?: number;
  /** 見えている画面の行（0 始まり）。報告が有効なときだけ使う（無ければ 0）。 */
  row?: number;
  /** 画面の左端からの CSS ピクセル（`CSI ? 1016 h` の報告だけが使う）。範囲の外は `MouseInput.x` と同じ。 */
  x?: number;
  /** 画面の上端からの CSS ピクセル（`CSI ? 1016 h` の報告だけが使う）。範囲の外は `MouseInput.x` と同じ。 */
  y?: number;
  /** Shift を押している。押していると縦に動かさない。 */
  shiftKey?: boolean;
  /** Alt（Option）を押している。 */
  altKey?: boolean;
  /** Ctrl を押している。 */
  ctrlKey?: boolean;
}

/** URL の上で押したこと。同じセルで離して、そこにまだ同じ URL があればクリックになる。 */
export interface UrlPress {
  col: number;
  row: number;
  click: UrlClick;
}

/** 押してから離すまで、押したボタンを受け持つ側。 */
export type Press =
  /** PTY へ報告する。`held` は押しているボタン（DOM の `MouseEvent.button`。1 つ以上）。 */
  | { owner: "report"; held: readonly number[] }
  /** 選択する（左ボタン）。`url` は URL の上で押したとき。 */
  | { owner: "select"; url?: UrlPress };

/**
 * 押したとき、どちらが受け持つか。マウスの報告が有効で Shift を押していなければ報告、
 * そうでなく左ボタンなら選択。どちらでもなければ `undefined`（受け持たない）。
 */
export function pressOf(ev: MouseInput, reporting: boolean): Press | undefined {
  if (reporting && ev.shiftKey !== true) {
    return { owner: "report", held: [ev.button] };
  }
  return ev.button === 0 ? { owner: "select" } : undefined;
}

/** 受け持っているボタン（DOM の `MouseEvent.button`）。 */
export function heldButtons(p: Press): readonly number[] {
  return p.owner === "report" ? p.held : [0];
}

/** ドラッグとして報告するボタン。2 つ以上押していたら、左・真ん中・右の順に選ぶ（xterm.js と同じ）。 */
export function dragButton(held: readonly number[]): number {
  return Math.min(...held);
}

/**
 * `move` の `buttons` から、受け持っているボタンのうち、もう離れているもの（離したイベントが届かなかった。
 * 右クリックのメニューが取った、など）。`buttons` が無ければ分からないので、無いことにする。
 */
export function releasedWithoutUp(p: Press, ev: MouseInput): number[] {
  const { buttons } = ev;
  if (buttons === undefined) return [];
  return heldButtons(p).filter((b) => (buttons & buttonBit(b)) === 0);
}

/** URL の上で押したことを覚える。 */
export function urlPressOf(
  col: number,
  row: number,
  url: string,
  ev: MouseInput,
): UrlPress {
  return {
    col,
    row,
    click: {
      url,
      shiftKey: ev.shiftKey === true,
      altKey: ev.altKey === true,
      ctrlKey: ev.ctrlKey === true,
      metaKey: ev.metaKey === true,
    },
  };
}

/** マウスを乗せている所と修飾キー（URL の波線とポインターの形に使う）。 */
export interface Hover {
  col: number;
  row: number;
  meta: boolean;
  shift: boolean;
}

/** ポインターのイベントから、マウスを乗せている所を決める。窓から出たら `undefined`。 */
export function hoverOf(
  ev: MouseInput,
  cols: number,
  rows: number,
): Hover | undefined {
  if (ev.type === "leave") return undefined;
  return {
    col: clampCell(ev.col, cols),
    row: clampCell(ev.row, rows),
    meta: ev.metaKey === true,
    shift: ev.shiftKey === true,
  };
}

/** 列・行の番号を整数にし、`0` から `size - 1` に寄せる。 */
export function clampCell(n: number, size: number): number {
  return Math.max(0, Math.min(size - 1, Math.trunc(n)));
}

/** 列を端に寄せたときの、セルの左右どちらの半分か。左の外は左半分、右の外は右半分。 */
export function clampedRightHalf(
  ev: MouseInput,
  cols: number,
): boolean | undefined {
  if (ev.rightHalf === undefined) return undefined;
  return ev.col < 0 ? false : ev.col > cols - 1 ? true : ev.rightHalf;
}

/**
 * 報告に使う、画面の端からの CSS ピクセル（整数）。`0` から、`size`（画面の大きさ）の最後のピクセルに寄せる
 * （xterm.js と同じ）。`size` が分からなければ `Infinity`。
 */
export function pixelOf(v: number | undefined, size: number): number {
  return Math.max(0, Math.floor(Math.min(v ?? 0, size - 1)));
}

/** 報告に使う修飾キーのビット（1 Shift、2 Alt、4 Ctrl）。 */
export function modifierBits(
  shift: boolean,
  ev: { altKey?: boolean; ctrlKey?: boolean },
): number {
  return (shift ? 1 : 0) | (ev.altKey ? 2 : 0) | (ev.ctrlKey ? 4 : 0);
}

/** ホイールのボタン。 */
export function wheelButton(
  axis: "x" | "y",
  dx: number,
  dy: number,
): WasmMouseButton {
  if (axis === "x") {
    return dx < 0 ? WasmMouseButton.WheelLeft : WasmMouseButton.WheelRight;
  }
  return dy < 0 ? WasmMouseButton.WheelUp : WasmMouseButton.WheelDown;
}

/** DOM の `MouseEvent.button` の値が、`MouseEvent.buttons` のどのビットか。 */
function buttonBit(b: number): number {
  return b === 1 ? 4 : b === 2 ? 2 : 1 << b;
}

/** DOM の `MouseEvent.button` の値ごとの、WASM のボタン。ほかの値は `NoButton`。 */
const DOM_BUTTONS: readonly WasmMouseButton[] = [
  WasmMouseButton.Left,
  WasmMouseButton.Middle,
  WasmMouseButton.Right,
  WasmMouseButton.Back,
  WasmMouseButton.Forward,
];

/** DOM の `MouseEvent.button` を、WASM のボタンにする。 */
export function domButton(b: number): WasmMouseButton {
  return DOM_BUTTONS[b] ?? WasmMouseButton.NoButton;
}

/** ポインターのイベントと、画面の上か外か（-1 上の外、0 画面の上、1 下の外）。 */
export type PointerInput = MouseInput & { outside: -1 | 0 | 1 };

/** `pointerInput` が読む、セルの大きさと行の数。 */
export interface PointerGrid {
  /** セルの大きさ（CSS ピクセル）。まだ描いていなければ `undefined`（1 ピクセルとして数える）。 */
  cellSize(): { width: number; height: number } | undefined;
  /** 行の数。 */
  rows(): number;
}

/** DOM のマウスのイベントを `MouseInput` にする。 */
export function pointerInput(
  canvas: HTMLCanvasElement,
  e: MouseEvent,
  type: MouseInput["type"],
  grid: PointerGrid,
): PointerInput {
  const rect = canvas.getBoundingClientRect();
  const cell = grid.cellSize() ?? { width: 1, height: 1 };
  const x = e.clientX - rect.left;
  const y = e.clientY - rect.top;
  const col = Math.floor(x / cell.width);
  return {
    type,
    button: e.button,
    col,
    row: Math.floor(y / cell.height),
    x,
    y,
    rightHalf: x - col * cell.width >= cell.width / 2,
    shiftKey: e.shiftKey,
    altKey: e.altKey,
    ctrlKey: e.ctrlKey,
    metaKey: e.metaKey,
    clickCount: e.detail,
    buttons: e.buttons,
    outside: y < 0 ? -1 : y >= grid.rows() * cell.height ? 1 : 0,
  };
}

/** `bindPointer` が呼ぶもの。 */
interface PointerHost {
  /** DOM のイベントを `MouseInput` にする（{@link pointerInput}）。 */
  input(e: MouseEvent, type: MouseInput["type"]): PointerInput;
  /** ポインターのイベントを渡す（`Terminal.handleMouse`）。 */
  handle(input: MouseInput): boolean;
  /** ボタンを押している間か。 */
  pressing(): boolean;
  /** 押したボタンで選択している間か。 */
  selecting(): boolean;
  /** フォーカスを当てる。 */
  focus(): void;
  /** `n` 行ぶん動かす。 */
  scrollLines(n: number): void;
  /** マウスを動かさずに修飾キーを押した・離した。 */
  setHoverModifiers(meta: boolean, shift: boolean): void;
}

/** canvas の、押す・動かす・離すを受ける。戻り値は後始末。 */
export function bindPointer(
  canvas: HTMLCanvasElement,
  host: PointerHost,
): () => void {
  const doc = canvas.ownerDocument;
  const auto = autoScroller(host);
  const detach = () => {
    auto.stop();
    doc.removeEventListener("mousemove", onMove);
    doc.removeEventListener("mouseup", onUp);
  };
  const onMove = (e: MouseEvent) => {
    host.handle(host.input(e, "move"));
    // ボタンがもう離れていて、handle が離したことにした
    if (!host.pressing()) return detach();
    auto.move(e);
  };
  const onUp = (e: MouseEvent) => {
    host.handle(host.input(e, "up"));
    // ほかのボタンを押している間は、動きと離したことを受け続ける
    if (!host.pressing()) detach();
  };
  const onDown = (e: MouseEvent) => {
    if (host.handle(host.input(e, "down"))) {
      // ブラウザーの既定の選択やドラッグを止め、代わりにフォーカスを当てる
      e.preventDefault();
      host.focus();
      doc.addEventListener("mousemove", onMove);
      doc.addEventListener("mouseup", onUp);
    }
  };
  // ボタンを押していない動きは、canvas の上のものだけ報告する
  const onHover = (e: MouseEvent) => {
    if (!host.pressing()) host.handle(host.input(e, "move"));
  };
  canvas.addEventListener("mousedown", onDown);
  canvas.addEventListener("mousemove", onHover);
  // 窓から出たことは、kitty の拡張（ピクセル単位の SGR）で報告する
  const onLeave = (e: MouseEvent) => {
    host.handle(host.input(e, "leave"));
  };
  canvas.addEventListener("mouseleave", onLeave);
  // マウスを動かさずに cmd を押したり離したりしても、ポインターの形を変える
  const onKey = (e: KeyboardEvent) =>
    host.setHoverModifiers(e.metaKey, e.shiftKey);
  const onBlur = () => host.setHoverModifiers(false, false);
  doc.addEventListener("keydown", onKey);
  doc.addEventListener("keyup", onKey);
  doc.defaultView?.addEventListener("blur", onBlur);
  return () => {
    auto.stop();
    doc.removeEventListener("keydown", onKey);
    doc.removeEventListener("keyup", onKey);
    doc.defaultView?.removeEventListener("blur", onBlur);
    canvas.removeEventListener("mousedown", onDown);
    canvas.removeEventListener("mousemove", onHover);
    canvas.removeEventListener("mouseleave", onLeave);
    doc.removeEventListener("mousemove", onMove);
    doc.removeEventListener("mouseup", onUp);
  };
}

/** 選択中に画面の外へ出たとき、その向きにスクロールし続ける。`move` を渡し続け、`stop` で止める。 */
function autoScroller(host: PointerHost): {
  move(e: MouseEvent): void;
  stop(): void;
} {
  let timer: ReturnType<typeof setInterval> | undefined;
  let last: MouseEvent | undefined;
  const stop = () => {
    if (timer !== undefined) clearInterval(timer);
    timer = undefined;
  };
  return {
    stop,
    move: (e) => {
      last = e;
      const outside = host.input(e, "move").outside;
      if (!host.selecting() || outside === 0) return stop();
      timer ??= setInterval(() => {
        const i = last && host.input(last, "move");
        if (!i || !host.selecting() || i.outside === 0) return stop();
        host.scrollLines(i.outside);
        host.handle(i);
      }, 50);
    },
  };
}

/**
 * 欄の要素のホイールを受け、`wheel`（`Terminal.handleWheel`）に渡す。位置は canvas の上で数える。
 * 戻り値は後始末。
 */
export function bindWheel(
  el: HTMLElement,
  input: (e: MouseEvent) => MouseInput,
  wheel: (input: WheelInput) => boolean,
): () => void {
  const onWheel = (e: WheelEvent) => {
    const i = input(e);
    const consumed = wheel({
      deltaY: e.deltaY,
      deltaX: e.deltaX,
      time: e.timeStamp,
      deltaMode: e.deltaMode,
      col: i.col,
      row: i.row,
      x: i.x,
      y: i.y,
      shiftKey: e.shiftKey,
      altKey: e.altKey,
      ctrlKey: e.ctrlKey,
    });
    if (consumed) e.preventDefault();
  };
  el.addEventListener("wheel", onWheel, { passive: false });
  return () => el.removeEventListener("wheel", onWheel);
}
