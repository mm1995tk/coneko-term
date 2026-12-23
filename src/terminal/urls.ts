import type { WasmUrls } from "../wasm/coneko_term_wasm.js";

/** URL の上でのクリック。`Terminal.onUrlClick` の聞き手が受け取る。 */
export interface UrlClick {
  /** クリックされた URL。 */
  url: string;
  /** 押していた修飾キー。 */
  shiftKey: boolean;
  altKey: boolean;
  ctrlKey: boolean;
  /** cmd（macOS）/ Windows キー。`MouseInput.metaKey` を渡したときだけ立つ。 */
  metaKey: boolean;
}

/** いま見えている URL。`Terminal.getVisibleUrls` が返す。 */
export interface VisibleUrl {
  url: string;
  /** 見えている画面での区間。折り返した URL は行ごとに分かれ、画面の外の行は含まない。 */
  segments: { row: number; startCol: number; endCol: number }[];
}

/**
 * WASM が返した URL の一覧を読み、`free` する。行は WASM が返したまま（通し番号）。
 * `segments()` の並びは `[URL の番号, 行, 開始の列, 終わりの列]` の 4 つずつ。
 */
export function readUrls(found: WasmUrls): VisibleUrl[] {
  try {
    const out: VisibleUrl[] = [];
    for (let i = 0; i < found.count; i++)
      out.push({ url: found.url(i), segments: [] });
    const segs = found.segments;
    for (let o = 0; o < segs.length; o += 4) {
      out[segs[o]].segments.push({
        row: segs[o + 1],
        startCol: segs[o + 2],
        endCol: segs[o + 3],
      });
    }
    return out;
  } finally {
    found.free();
  }
}
