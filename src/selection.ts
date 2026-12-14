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

/** 選択が、画面の中身を読むために使うもの。`Terminal` が渡す。 */
export interface SelectionHost {
  /** 列の数。 */
  readonly cols: number;
  /** 行の数（スクロールバック + 画面）。 */
  totalRows(): number;
  /** スクロールバックの上から捨てた行の数の合計。 */
  trimmed(): number;
  /** `[開始の行, 開始の列, 終わりの行, 終わりの列]`（終わりは含まない）。 */
  wordRange(row: number, col: number): number[];
  /** 折り返しでつながった行全体。並びは `wordRange` と同じ。 */
  lineRange(row: number): number[];
  /**
   * `row` 行 `col` 列のセルを含む字が占める列 `[開始の列, 終わりの列)`（全角の字なら 2 列）。
   * 無ければ、どのセルも 1 字として扱う。
   */
  charSpan?(row: number, col: number): number[];
}

/** 選択のしかた。 */
export type SelectionKind = "cell" | "word" | "line";

function cmp(a: BufferPosition, b: BufferPosition): number {
  return a.row - b.row || a.col - b.col;
}

function pos(row: number, col: number): BufferPosition {
  return { row, col };
}

/**
 * 選択の状態。ドラッグで範囲、ダブルクリックで単語、トリプルクリックで行を選ぶ。
 *
 * ドラッグの範囲の端は、押した場所・今の場所が字の左右どちらの半分か（`right`）が分かれば、
 * 字の切れ目で決める（xterm や Terminal.app と同じ）。字の左半分から右半分へ動かせば、その
 * 1 字を選ぶ。分からなければ、押したセルから今のセルまでを、両端を含めて選ぶ（同じセルなら
 * 選ばない）。
 *
 * 位置は、スクロールバックから行が捨てられても同じ行を指すように、`trimmed()` を足した
 * 通し番号の行で覚える。範囲を返すときに、いまの行の番号に直す。
 */
export class SelectionModel {
  private kind: SelectionKind = "cell";
  /** 最初に押した場所。単語・行のときは、その単語・行の `[a, b)`。 */
  private a?: BufferPosition;
  private b?: BufferPosition;
  /** ドラッグしている場所。単語・行のときは、その場所の単語・行の `[ca, cb)`。 */
  private cur?: BufferPosition;
  private curEnd?: BufferPosition;
  /** ドラッグの範囲で、`a`・`cur` がセルではなく字の切れ目（列は 0 から列の数まで）か。 */
  private edges = false;

  constructor(private host: SelectionHost) {}

  private stable(p: BufferPosition): BufferPosition {
    return pos(p.row + this.host.trimmed(), p.col);
  }

  private current(p: BufferPosition): BufferPosition {
    return pos(p.row - this.host.trimmed(), p.col);
  }

  private unit(kind: SelectionKind, p: BufferPosition): [BufferPosition, BufferPosition] {
    const [r0, c0, r1, c1] =
      kind === "word"
        ? this.host.wordRange(p.row, p.col)
        : this.host.lineRange(p.row);
    return [pos(r0, c0), pos(r1, c1)];
  }

  /**
   * `p` のセルを、セルの右半分なら `right` として、近いほうの字の切れ目。全角の字なら、左の
   * セルは字の左端、右のセルは字の右端。
   */
  private edge(p: BufferPosition, right: boolean): BufferPosition {
    const [s, e] = this.host.charSpan?.(p.row, p.col) ?? [p.col, p.col + 1];
    const at = (p.col - s + (right ? 0.75 : 0.25)) / Math.max(1, e - s);
    return pos(p.row, at >= 0.5 ? e : s);
  }

  /**
   * 押した場所から選び始める。`kind` が `word` か `line` なら、その単語・行をすぐ選ぶ。
   * `right` は、押した場所がセルの右半分か（`cell` のときだけ使う）。
   */
  start(kind: SelectionKind, at: BufferPosition, right?: boolean): void {
    const p = this.clamp(at);
    this.kind = kind;
    this.edges = kind === "cell" && right !== undefined;
    if (kind === "cell") {
      this.a = this.stable(right === undefined ? p : this.edge(p, right));
      this.b = undefined;
      this.cur = this.a;
      this.curEnd = undefined;
    } else {
      const [s, e] = this.unit(kind, p);
      this.a = this.stable(s);
      this.b = this.stable(e);
      this.cur = this.a;
      this.curEnd = this.b;
    }
  }

  /**
   * ドラッグして `at` まで広げる（広げ始めていなければ何もしない）。`right` は、`at` がセルの
   * 右半分か。
   */
  extend(at: BufferPosition, right?: boolean): void {
    if (!this.a) return;
    const p = this.clamp(at);
    if (this.kind === "cell") {
      this.cur = this.stable(this.edges ? this.edge(p, right ?? false) : p);
    } else {
      const [s, e] = this.unit(this.kind, p);
      this.cur = this.stable(s);
      this.curEnd = this.stable(e);
    }
  }

  /**
   * Shift を押してクリックしたとき、いまの選択を `at` まで広げる。選択が無ければ、`at` から
   * 選び始める。`right` は、`at` がセルの右半分か。
   */
  extendSelection(at: BufferPosition, right?: boolean): void {
    const r = this.range();
    if (!r) {
      this.start("cell", at, right);
      return;
    }
    const p = this.clamp(at);
    this.kind = "cell";
    this.b = undefined;
    this.curEnd = undefined;
    this.edges = right !== undefined;
    if (right !== undefined) {
      // 動かさない側を、押した場所から遠いほうの端にする
      const e = this.edge(p, right);
      this.a = this.stable(cmp(e, r.start) < 0 ? r.end : r.start);
      this.cur = this.stable(e);
      return;
    }
    // 動かさない側を、最初に押した場所にする
    const last = pos(r.end.row, r.end.col - 1);
    const anchor = cmp(p, r.start) < 0 ? last : r.start;
    this.a = this.stable(anchor);
    this.cur = this.stable(p);
  }

  /** 全部を選ぶ。 */
  selectAll(): void {
    const total = this.host.totalRows();
    if (total === 0) return;
    this.kind = "cell";
    this.edges = false;
    this.a = this.stable(pos(0, 0));
    this.b = undefined;
    this.cur = this.stable(pos(total - 1, this.host.cols - 1));
    this.curEnd = undefined;
  }

  /** 選択を消す。 */
  clear(): void {
    this.a = this.b = this.cur = this.curEnd = undefined;
  }

  /** 選択が空でないか。 */
  get active(): boolean {
    return this.range() !== undefined;
  }

  private clamp(p: BufferPosition): BufferPosition {
    const rows = Math.max(1, this.host.totalRows());
    return pos(
      Math.max(0, Math.min(rows - 1, Math.trunc(p.row))),
      Math.max(0, Math.min(this.host.cols - 1, Math.trunc(p.col))),
    );
  }

  /**
   * いまの範囲（`end` は含まない）。空のとき（まだ動かしていない、捨てられた行だけ）は `undefined`。
   */
  range(): SelectionRange | undefined {
    if (!this.a || !this.cur) return undefined;
    let start: BufferPosition;
    let end: BufferPosition;
    if (this.kind === "cell" && this.edges) {
      // 字の切れ目どうしの範囲
      const a = this.current(this.a);
      const c = this.current(this.cur);
      if (cmp(a, c) === 0) return undefined;
      [start, end] = cmp(a, c) < 0 ? [a, c] : [c, a];
    } else if (this.kind === "cell") {
      const a = this.current(this.a);
      const c = this.current(this.cur);
      if (cmp(a, c) === 0) return undefined;
      const [lo, hi] = cmp(a, c) < 0 ? [a, c] : [c, a];
      start = lo;
      end = pos(hi.row, hi.col + 1);
    } else {
      const a = this.current(this.a);
      const b = this.current(this.b ?? this.a);
      const ca = this.current(this.cur);
      const cb = this.current(this.curEnd ?? this.cur);
      start = cmp(a, ca) <= 0 ? a : ca;
      end = cmp(b, cb) >= 0 ? b : cb;
    }
    // 捨てられた行にかかった分は切る
    if (end.row < 0) return undefined;
    if (start.row < 0) start = pos(0, 0);
    if (cmp(start, end) >= 0) return undefined;
    return { start, end };
  }
}
