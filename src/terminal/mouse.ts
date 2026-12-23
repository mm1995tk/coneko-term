import type { UrlClick } from "./urls.js";

/** `Terminal.handleMouse` に渡すポインターのイベント。 */
export interface MouseInput {
  /** 押した、離した、動かした、窓から出た（`leave`。kitty の拡張）。 */
  type: "down" | "up" | "move" | "leave";
  /** DOM の `MouseEvent.button` と同じ（0 左、1 真ん中、2 右、3 戻る、4 進む）。`down` だけが使う。 */
  button: number;
  /** 見えている画面の列（0 始まり）。範囲の外は端に寄せる。 */
  col: number;
  /** 見えている画面の行（0 始まり）。範囲の外は端に寄せる。 */
  row: number;
  /** 画面の左端からの CSS ピクセル（`CSI ? 1016 h` のときだけ使う）。 */
  x?: number;
  /**
   * `col` のセルの右半分にいるか。あれば、ドラッグで選ぶ範囲の端をセルの境目で決める
   * （左半分から右半分へ動かせば、その 1 字を選ぶ）。無ければ、押したセルから今のセルまでを
   * 両端を含めて選ぶ（同じセルの中では選ばない）。
   */
  rightHalf?: boolean;
  /** 画面の上端からの CSS ピクセル（`CSI ? 1016 h` のときだけ使う）。 */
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
  /** 画面の左端からの CSS ピクセル（`CSI ? 1016 h` の報告だけが使う）。 */
  x?: number;
  /** 画面の上端からの CSS ピクセル（`CSI ? 1016 h` の報告だけが使う）。 */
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
  /** PTY へ報告する。`button` は WASM のボタンの番号、`held` は DOM の `MouseEvent.button`。 */
  | { owner: "report"; button: number; held: number }
  /** 選択する（左ボタン）。`url` は URL の上で押したとき。 */
  | { owner: "select"; url?: UrlPress };

/**
 * 押したとき、どちらが受け持つか。マウスの報告が有効で Shift を押していなければ報告、
 * そうでなく左ボタンなら選択。どちらでもなければ `undefined`（受け持たない）。
 */
export function pressOf(ev: MouseInput, reporting: boolean): Press | undefined {
  if (reporting && ev.shiftKey !== true) {
    return { owner: "report", button: domButton(ev.button), held: ev.button };
  }
  return ev.button === 0 ? { owner: "select" } : undefined;
}

/**
 * `move` の `buttons` から、押したボタンがもう離れているか（離したイベントが届かなかった。
 * 右クリックのメニューが取った、など）。`buttons` が無ければ分からないので `false`。
 */
export function releasedWithoutUp(p: Press, ev: MouseInput): boolean {
  const held = p.owner === "report" ? p.held : 0;
  return ev.buttons !== undefined && (ev.buttons & buttonBit(held)) === 0;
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

/** 報告に使う、画面の端からの CSS ピクセル（0 以上の整数）。 */
export function pixelOf(v: number | undefined): number {
  return Math.max(0, Math.floor(v ?? 0));
}

/** 報告に使う修飾キーのビット（1 Shift、2 Alt、4 Ctrl）。 */
export function modifierBits(
  shift: boolean,
  ev: { altKey?: boolean; ctrlKey?: boolean },
): number {
  return (shift ? 1 : 0) | (ev.altKey ? 2 : 0) | (ev.ctrlKey ? 4 : 0);
}

/** ホイールのボタンの番号（6 上、7 下、8 左、9 右）。 */
export function wheelButton(axis: "x" | "y", dx: number, dy: number): number {
  return axis === "x" ? (dx < 0 ? 8 : 9) : dy < 0 ? 6 : 7;
}

/** DOM の `MouseEvent.button` の値が、`MouseEvent.buttons` のどのビットか。 */
function buttonBit(b: number): number {
  return b === 1 ? 4 : b === 2 ? 2 : 1 << b;
}

/** DOM の `MouseEvent.button` を、WASM のボタンの番号にする。 */
function domButton(b: number): number {
  return b === 3 ? 4 : b === 4 ? 5 : b >= 0 && b <= 2 ? b : 3;
}
