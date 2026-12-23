import type { WasmTerminal } from "../wasm/coneko_term_wasm.js";
import { getMemory } from "../memory.js";

/** セル 1 つが使う `u32` の数。`RowView.cells` の並びは README を参照。 */
export const CELL_STRIDE = 7;

/** セルの字（並びの 0 番目）にこのビットが立っていたら、残りのビットが `RowView.cluster` の番号。 */
export const CLUSTER_FLAG = 0x8000_0000;

/**
 * 1 行ぶんのセル。`cells` は WASM のメモリの上の見え方で、次に `readRow` などを呼ぶか
 * 書き込みで画面が変わるまでしか使えない。行を読む呼び出しは、`urlSpans` のように
 * 内部で別の行を読むものも含む（読むたびに同じバッファを上書きする）。セルの並びは `CELL_STRIDE` 個ずつ:
 * 字、幅、前景色、背景色、属性と下線の形、下線の色、複数のセルにまたがる字の印。
 * 複数のセルにまたがる字のセルは、字が 0、幅が 1。印は、下位 16 ビットが `sized` の番号 + 1
 * （0 ならそうではない）、ビット 16 から 23 が四角の左上から右へ何セル目か、ビット 24 から 31 が
 * 下へ何セル目か。
 */
export interface RowView {
  /** セルの数。 */
  readonly length: number;
  /** `length * CELL_STRIDE` 個の値。 */
  readonly cells: Uint32Array;
  /** 次の行へ折り返されているか。 */
  readonly wrapped: boolean;
  /** シェルが入力を受けている行（OSC 133 の `A`・`B` から `C`・`D` まで。プロンプトと打っている途中のコマンド）か。シェルが OSC 133 を送らなければ、いつも false。 */
  readonly input: boolean;
  /** `CLUSTER_FLAG` つきの字の番号から、書記素を引く。 */
  cluster(index: number): string;
  /**
   * 複数のセルにまたがる字（OSC 66）の四角。番号は、セルの並びの 6 番目の下位 16 ビットから 1 を引いたもの。
   */
  sized(index: number): SizedInfo;
}

/** 複数のセルにまたがる字（kitty の text sizing、OSC 66）の四角。 */
export interface SizedInfo {
  /** 字。 */
  readonly text: string;
  /** 四角の幅（セルの数）。 */
  readonly cols: number;
  /** 大きさ `s`。四角の高さ（セルの数）でもある。 */
  readonly scale: number;
  /** 分数の大きさの分子。 */
  readonly numerator: number;
  /** 分数の大きさの分母（0 なら分数の大きさは無い）。 */
  readonly denominator: number;
  /** 縦の寄せ方（0 上、1 下、2 中央）。分数の大きさのときだけ効く。 */
  readonly vertical: number;
  /** 横の寄せ方（0 左、1 右、2 中央）。分数の大きさのときだけ効く。 */
  readonly horizontal: number;
}

/** 本体がいま読んだ `length` セルの行（`read_row` などのあと）を、WASM のメモリの上で見る。 */
export function rowView(core: WasmTerminal, length: number): RowView {
  const wrapped = core.row_wrapped();
  const input = core.row_input();
  const cells = new Uint32Array(
    getMemory().buffer,
    core.cells_ptr() as unknown as number,
    length * CELL_STRIDE,
  );
  return {
    length,
    cells,
    wrapped,
    input,
    cluster: (i) => core.cluster(i),
    sized: (i) => {
      const [cols, scale, numerator, denominator, vertical, horizontal] =
        core.sized_info(i);
      return {
        text: core.sized_text(i),
        cols,
        scale,
        numerator,
        denominator,
        vertical,
        horizontal,
      };
    },
  };
}

/** 行の字（空のセルは空白）。末尾の空白は残す。 */
export function rowText(row: RowView): string {
  let s = "";
  for (let x = 0; x < row.length; x++) {
    const cp = row.cells[x * CELL_STRIDE];
    const width = row.cells[x * CELL_STRIDE + 1];
    if (width === 0) continue;
    const mark = row.cells[x * CELL_STRIDE + 6];
    if (mark & 0xffff) {
      // 四角の左上だけが字を持つ
      if (mark >>> 16 === 0) s += row.sized((mark & 0xffff) - 1).text;
      continue;
    }
    if (cp === 0) s += " ";
    else if (cp & CLUSTER_FLAG) s += row.cluster(cp & ~CLUSTER_FLAG);
    else s += String.fromCodePoint(cp);
  }
  return s;
}
