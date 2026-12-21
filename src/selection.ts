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
