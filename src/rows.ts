import { WasmAlign, type WasmTerminal } from "./wasm/coneko_term_wasm.js";
import { getMemory } from "./memory.js";

/** セル 1 つが使う `u32` の数。`RowView.cells` の並びは `RowView` を参照。 */
export const CELL_STRIDE = 7;

/** セルの字（並びの 0 番目）にこのビットが立っていたら、残りのビットが `RowView.cluster` の番号。 */
export const CLUSTER_FLAG = 0x8000_0000;

/**
 * 1 行ぶんのセル。`cells` は WASM のメモリの上の見え方で、次に行を読む（`readRow`・`readScrollbackRow`・
 * `getRowText`）か、書き込みで画面が変わるまでしか使えない（読むたびに同じバッファを上書きする）。
 * その間は、`cluster`・`sized` やカーソルなどを読んでもよい。大きな値を返す関数（`getSelection` など）は、WASM の
 * メモリを広げて `cells` を空にすることがあるので、呼んだあとは行を読み直す。
 * セルの並びは `CELL_STRIDE` 個ずつで、セルの中は次の順:
 *
 * 0. 字。0 は空、`CLUSTER_FLAG` つきは `cluster(番号)`、それ以外は Unicode のコードポイント。
 * 1. 字が使うセルの数（全角の右半分は 0）。
 * 2. 前景色。3. 背景色。色は上位 8 ビットが種類（0 既定、1 パレット、2 RGB）、下位 24 ビットが値。
 * 4. ビット 0 から 6 が属性（太字、薄字、斜体、点滅、反転、不可視、取り消し線）、ビット 8 から 10 が
 *    下線の形（0 なし、1 1 本、2 2 本、3 波、4 点、5 破）。
 * 5. 下線の色（色の書き方は前景色と同じ。種類が 0 なら字の色）。
 * 6. 複数のセルにまたがる字（OSC 66）の印。下位 16 ビットが `sized` の番号 + 1（0 ならそうではない）、
 *    ビット 16 から 23 が四角の左上から右へ何セル目か、ビット 24 から 31 が下へ何セル目か。
 *    この字のセルは、字が 0、幅が 1。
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
  /** 縦の寄せ方。分数の大きさのときだけ効く。 */
  readonly vertical: "top" | "bottom" | "center";
  /** 横の寄せ方。分数の大きさのときだけ効く。 */
  readonly horizontal: "left" | "right" | "center";
}

const VERTICAL: Record<WasmAlign, SizedInfo["vertical"]> = {
  [WasmAlign.Start]: "top",
  [WasmAlign.End]: "bottom",
  [WasmAlign.Center]: "center",
};
const HORIZONTAL: Record<WasmAlign, SizedInfo["horizontal"]> = {
  [WasmAlign.Start]: "left",
  [WasmAlign.End]: "right",
  [WasmAlign.Center]: "center",
};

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
        vertical: VERTICAL[vertical as WasmAlign] ?? "top",
        horizontal: HORIZONTAL[horizontal as WasmAlign] ?? "left",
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
