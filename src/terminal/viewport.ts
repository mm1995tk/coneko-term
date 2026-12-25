/** 主画面の表示位置。 */
export interface Viewport {
  /** さかのぼっている行数（0 なら一番下を見ている）。代替画面では使わない。 */
  offset: number;
  /** 前に見た {@link Scrollback} の `pushed`。書き込みで増えた行数を知るのに使う。 */
  pushed: number;
}

/** スクロールバックの行数。 */
export interface Scrollback {
  /** いまの行数。 */
  length: number;
  /** これまでに入った行数。上限を超えて捨てた行も数えるので、上限に着いたあとも、入った分だけ増える。 */
  pushed: number;
}

/** 本体に渡せる行数の上限（WASM の `usize`）。 */
const MAX_SCROLLBACK = 0xffff_ffff;

/**
 * 設定から、スクロールバックの行数の上限を決める。未指定・負の数・数でない値は既定（1000）、
 * `Infinity` などの大きな値は {@link MAX_SCROLLBACK}。
 */
export function resolveScrollback(scrollback: unknown): number {
  return typeof scrollback === "number" && scrollback >= 0
    ? Math.min(Math.trunc(scrollback), MAX_SCROLLBACK)
    : 1000;
}

/** 実際に使う、さかのぼっている行数。代替画面では常に 0。 */
export function visibleOffset(v: Viewport, altScreen: boolean): number {
  return altScreen ? 0 : v.offset;
}

/** さかのぼる行数を `offset` にする（0 から `scrollbackLength` に収める）。 */
export function scrollTo(
  v: Viewport,
  offset: number,
  scrollbackLength: number,
): Viewport {
  return { ...v, offset: Math.max(0, Math.min(offset, scrollbackLength)) };
}

/**
 * 書き込みでスクロールバックに行が入ったとき、さかのぼって見ているなら同じ内容を見続ける。
 * 見ていた行を捨てたら、残っている一番古い行を見る。
 */
export function followScrollback(v: Viewport, sb: Scrollback): Viewport {
  const grown = sb.pushed - v.pushed;
  const offset = v.offset > 0 && grown > 0 ? v.offset + grown : v.offset;
  return { offset: Math.min(offset, sb.length), pushed: sb.pushed };
}

/** 大きさを変えたあと。スクロールバックの行数を取り直し、さかのぼる行数をその中に収める。 */
export function resizedViewport(v: Viewport, sb: Scrollback): Viewport {
  return { offset: Math.min(v.offset, sb.length), pushed: sb.pushed };
}

/** ホイールのイベントがこれだけ（ミリ秒）空いたら、一続きの動きが終わったとみなす。 */
const WHEEL_GESTURE_GAP_MS = 150;
/** 反対の軸の量が今の軸の量のこの倍より大きいイベントを、「反対の軸がはっきり大きい」とみなす。 */
const WHEEL_SWITCH_RATIO = 2;
/** 「反対の軸がはっきり大きい」イベントがこの回数続けて来たら、軸を切り替える。 */
const WHEEL_SWITCH_COUNT = 3;

/** 一続きの動き（トラックパッドの 1 回の指の動きと、その慣性）。 */
export interface WheelGesture {
  /** 処理する軸。 */
  axis: "x" | "y";
  /** 最後のイベントの時刻（ミリ秒）。 */
  last: number;
  /** 「反対の軸がはっきり大きい」イベントが続けて来た回数。 */
  otherAxisStreak: number;
}

/** ホイールの状態。一続きの動きと、1 行（1 列）に満たない端数。 */
export interface Wheel {
  gesture?: WheelGesture;
  /** 縦の端数（行）。 */
  partialY: number;
  /** 横の端数（列）。 */
  partialX: number;
}

/** 動きの始まる前のホイール。 */
export const WHEEL_IDLE: Wheel = { partialY: 0, partialX: 0 };

/**
 * このイベントを処理する軸を決める（一続きの動きの最初なら決め直し、続きなら固定か切り替え）。
 * 決めた軸は、返す値の `gesture.axis`。軸が変わったら端数を捨てる。
 */
export function wheelAxis(
  w: Wheel,
  dx: number,
  dy: number,
  now: number,
): Wheel & { gesture: WheelGesture } {
  const g = w.gesture;
  if (!g || now - g.last >= WHEEL_GESTURE_GAP_MS || now < g.last) {
    // 一続きの動きの最初。軸を決め直す。軸が変わるときだけ、端数を持ち越さない。
    const axis = Math.abs(dx) > Math.abs(dy) ? "x" : "y";
    const gesture: WheelGesture = { axis, last: now, otherAxisStreak: 0 };
    return axis === g?.axis
      ? { ...w, gesture }
      : { gesture, partialY: 0, partialX: 0 };
  }
  // 反対の軸がはっきり大きいイベントが続けて来たら、軸を切り替える（このイベントから新しい軸）。
  // 間に 1 つでも違うイベントが入れば数え直す。斜めの動きに混ざる反対の軸は、切り替えない。
  const cur = g.axis === "x" ? Math.abs(dx) : Math.abs(dy);
  const opp = g.axis === "x" ? Math.abs(dy) : Math.abs(dx);
  const streak = opp > cur * WHEEL_SWITCH_RATIO ? g.otherAxisStreak + 1 : 0;
  if (streak >= WHEEL_SWITCH_COUNT) {
    const axis = g.axis === "x" ? "y" : "x";
    return {
      gesture: { axis, last: now, otherAxisStreak: 0 },
      partialY: 0,
      partialX: 0,
    };
  }
  return {
    ...w,
    gesture: { axis: g.axis, last: now, otherAxisStreak: streak },
  };
}

/**
 * ホイールが動かす行（列）の数（上・左が負）と、次に回す端数。xterm.js の `getLinesScrolled` と同じ式。
 * `deltaMode` が 0（ピクセル）ならセルの大きさ `cell` で割り、端数は次に回す。2（ページ）なら
 * `page`（行・列の数）を掛ける。
 */
export function wheelSteps(
  partial: number,
  delta: number,
  deltaMode: number | undefined,
  cell: number | undefined,
  page: number,
): { steps: number; partial: number } {
  let amount = delta;
  if (deltaMode === 0) {
    partial += delta / (cell || 1);
    amount = Math.trunc(partial);
    partial -= amount;
  } else if (deltaMode === 2) {
    amount *= page;
  }
  return { steps: Math.trunc(amount), partial };
}
