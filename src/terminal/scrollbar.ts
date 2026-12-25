// スクロールバー。DOM で作る。見た目は xterm.js 6.0.0（VS Code のスクロールバー）に近づける。

import { resolveScrollback } from "./viewport.js";

/** スクロールバーの幅の既定（CSS ピクセル）。xterm.js 6.0.0 と同じ。`TerminalOptions.scrollbarWidth` で変えられる。 */
export const SCROLLBAR_WIDTH = 14;

/**
 * 設定から使うスクロールバーの幅（CSS ピクセル）を決める。
 * 未指定・負の数・数でない値は既定（`SCROLLBAR_WIDTH`）、スクロールバックが 0 行のときは 0。
 */
export function resolveScrollbarWidth(options: {
  scrollback?: number;
  scrollbarWidth?: unknown;
}): number {
  if (resolveScrollback(options.scrollback) === 0) return 0;
  const w = options.scrollbarWidth;
  return typeof w === "number" && Number.isFinite(w) && w >= 0
    ? w
    : SCROLLBAR_WIDTH;
}

/** スクロールバーが読む表示位置と、動かす先。 */
interface ScrollbarHost {
  /** 幅（CSS ピクセル）。0 なら出さない。 */
  width: number;
  /** 全部の行の数（スクロールバック + 画面）。 */
  total(): number;
  /** 画面の行の数。 */
  rows(): number;
  /** 一番上に見えている行（0 が一番古い）。 */
  viewportY(): number;
  scrollToLine(line: number): void;
  scrollLines(n: number): void;
}

/** `createScrollbar` が作ったスクロールバー。 */
export interface Scrollbar {
  /** 溝の要素。 */
  readonly track: HTMLElement;
  /** 高さ（CSS ピクセル）と中身に合わせて、つまみの位置と大きさを決める。 */
  update(heightPx: number, enabled: boolean): void;
  /** 後始末。DOM から外し、ドラッグ中なら終える。 */
  dispose(): void;
}

const SLIDER_IDLE = "rgba(121, 121, 121, 0.4)";
const SLIDER_HOVER = "rgba(100, 100, 100, 0.7)";
const SLIDER_DRAG = "rgba(121, 121, 121, 0.6)";

/** スクロールバーを作って `host` に置く。 */
export function createScrollbar(
  host: HTMLElement,
  api: ScrollbarHost,
): Scrollbar {
  const doc = host.ownerDocument;
  const track = doc.createElement("div");
  track.className = "coneko-term-scrollbar";
  Object.assign(track.style, {
    position: "absolute",
    top: "0",
    right: "0",
    width: `${api.width}px`,
    display: "none",
    userSelect: "none",
  });
  const slider = doc.createElement("div");
  slider.className = "coneko-term-scrollbar-slider";
  Object.assign(slider.style, {
    position: "absolute",
    left: "0",
    width: "100%",
    background: SLIDER_IDLE,
  });
  track.appendChild(slider);
  host.appendChild(track);

  let dragging = false;
  /** いまのドラッグを終える関数。 */
  let endDrag: (() => void) | undefined;

  const startDrag = (e: PointerEvent): void => {
    dragging = true;
    slider.style.background = SLIDER_DRAG;
    const startY = e.clientY;
    const startLine = api.viewportY();
    const trackH = track.clientHeight;
    const sliderH = slider.offsetHeight;
    const maxLine = api.total() - api.rows();
    const range = Math.max(1, trackH - sliderH);
    const doc = track.ownerDocument;
    const move = (ev: PointerEvent) => {
      const dy = ev.clientY - startY;
      api.scrollToLine(Math.round(startLine + (dy / range) * maxLine));
    };
    const up = () => {
      endDrag = undefined;
      dragging = false;
      slider.style.background = SLIDER_IDLE;
      doc.removeEventListener("pointermove", move);
      doc.removeEventListener("pointerup", up);
      doc.removeEventListener("pointercancel", up);
    };
    doc.addEventListener("pointermove", move);
    doc.addEventListener("pointerup", up);
    doc.addEventListener("pointercancel", up);
    endDrag = up;
  };

  const setBg = (v: string) => (slider.style.background = v);
  const onEnter = () => !dragging && setBg(SLIDER_HOVER);
  const onLeave = () => !dragging && setBg(SLIDER_IDLE);
  const onDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    if (e.target === slider) {
      startDrag(e);
    } else {
      // トラックを押したら、その向きに 1 画面ぶん動く
      const rect = slider.getBoundingClientRect();
      api.scrollLines(e.clientY < rect.top ? -api.rows() : api.rows());
    }
  };
  slider.addEventListener("pointerenter", onEnter);
  slider.addEventListener("pointerleave", onLeave);
  track.addEventListener("pointerdown", onDown);

  return {
    track,
    update(heightPx, enabled) {
      const total = api.total();
      const rows = api.rows();
      const scrollable = total - rows;
      if (!enabled || api.width <= 0 || scrollable <= 0 || heightPx <= 0) {
        track.style.display = "none";
        return;
      }
      track.style.display = "block";
      track.style.height = `${heightPx}px`;
      const sliderH = Math.min(
        heightPx,
        Math.max(20, Math.round((heightPx * rows) / total)),
      );
      const pos = Math.round(
        ((heightPx - sliderH) * api.viewportY()) / scrollable,
      );
      slider.style.height = `${sliderH}px`;
      slider.style.top = `${pos}px`;
    },
    dispose() {
      endDrag?.();
      slider.removeEventListener("pointerenter", onEnter);
      slider.removeEventListener("pointerleave", onLeave);
      track.removeEventListener("pointerdown", onDown);
      track.remove();
    },
  };
}
