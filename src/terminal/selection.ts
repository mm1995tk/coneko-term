import { WasmCellSide, WasmSelectionKind } from "../wasm/coneko_term_wasm.js";

/** 行の並び（0 がスクロールバックの一番古い行。代替画面では画面の 0 行目）の中の位置。 */
export interface BufferPosition {
  /** 行。 */
  row: number;
  /** 列（0 始まり）。 */
  col: number;
}

/** 選択の範囲。`end` は含まない。 */
export interface SelectionRange {
  start: BufferPosition;
  end: BufferPosition;
}

/** 選択のしかた。 */
export type SelectionKind = "cell" | "word" | "line";

/** 選択の単位（`WasmSelection.start` の `kind`）。 */
export const SELECTION_KIND: Record<SelectionKind, WasmSelectionKind> = {
  cell: WasmSelectionKind.Cell,
  word: WasmSelectionKind.Word,
  line: WasmSelectionKind.Line,
};

/** セルの左右どちらの半分か（`WasmSelection` の `side`。`undefined` は指定なし）。 */
export function cellSide(
  rightHalf: boolean | undefined,
): WasmCellSide | undefined {
  return rightHalf === undefined
    ? undefined
    : rightHalf
      ? WasmCellSide.Right
      : WasmCellSide.Left;
}

/** 行・列の番号を、WASM に渡せる 0 以上の整数にする（上限は Rust の側で画面に合わせる）。 */
export function cellIndex(n: number): number {
  return Math.max(0, Math.min(0xffff_ffff, Math.trunc(n))) || 0;
}

/** 連続して押した回数（1 回目から数える）で選ぶ単位。1 は範囲、2 は単語、3 は行で、4 回目からは繰り返す。 */
export function clickKind(clickCount: number | undefined): SelectionKind {
  const n = ((Math.max(1, clickCount ?? 1) - 1) % 3) + 1;
  return n === 1 ? "cell" : n === 2 ? "word" : "line";
}

/** `WasmSelection.range` の並び（`[開始の行, 開始の列, 終わりの行, 終わりの列]`。選択が無ければ空）を読む。 */
export function selectionRangeOf(
  r: ArrayLike<number>,
): SelectionRange | undefined {
  if (r.length < 4) return undefined;
  return {
    start: { row: r[0], col: r[1] },
    end: { row: r[2], col: r[3] },
  };
}

/** `WasmSelection.columns_in_row` の並び（`[開始の列, 終わりの列]`。選択が無ければ空）を読む。 */
export function selectionSpanOf(
  span: ArrayLike<number>,
): [number, number] | undefined {
  return span.length < 2 ? undefined : [span[0], span[1]];
}

/** 前に知らせた選択。範囲が変わったか、範囲のまま行がずれたかを比べるのに使う。 */
export interface SelectionMark {
  /** 範囲を表す文字列。選択が無ければ空。 */
  key: string;
  /** スクロールバックから捨てた行の数（`scrollback_trimmed`）。 */
  trimmed: number;
}

/** いまの範囲と、スクロールバックから捨てた行の数から印を作る。 */
export function selectionMark(
  range: SelectionRange | undefined,
  trimmed: number,
): SelectionMark {
  const key = range
    ? `${range.start.row}:${range.start.col}-${range.end.row}:${range.end.col}`
    : "";
  return { key, trimmed };
}

/**
 * 聞き手に知らせるほど選択が変わったか。範囲が変わったときと、選択があるまま
 * スクロールバックの行が捨てられた（同じ番号でも中身がずれた）とき。
 */
export function selectionChanged(
  before: SelectionMark,
  after: SelectionMark,
): boolean {
  return (
    after.key !== before.key ||
    (after.trimmed !== before.trimmed && after.key !== "")
  );
}

/**
 * `copy` を受け、`copy`（`Terminal.copySelection`）が選択した字を入れたら、ブラウザーの既定の動きを止める。
 * ブラウザーは `copy` を、編集できる要素か選択の始点か `body` に送り、欄の要素には送らないことがあるので、
 * document で受けて、フォーカスが欄の中にあるときだけ扱う（別の入力欄でのコピーは邪魔しない）。
 * 戻り値は後始末。
 */
export function bindCopy(
  el: HTMLElement,
  copy: (data: DataTransfer) => boolean,
): () => void {
  const doc = el.ownerDocument;
  const onCopy = (e: ClipboardEvent) => {
    // Shadow DOM の中で開いたときは、`doc.activeElement` は外側の要素になるので、欄がある木に聞く
    const active = (el.getRootNode() as Document | ShadowRoot).activeElement;
    if (!active || !el.contains(active)) return;
    if (e.clipboardData && copy(e.clipboardData)) {
      e.preventDefault();
    }
  };
  doc.addEventListener("copy", onCopy);
  return () => doc.removeEventListener("copy", onCopy);
}
