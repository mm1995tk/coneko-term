// 分割した kitty graphics の画像を読み込む時間を測る。
// npm run build のあとに node scripts/measure-image.mjs [dist のパス] [塊の文字数]。
// 版を比べるときは、同じスクリプトで各版の dist を指定し、毎回別のプロセスで実行する。
import { strict as assert } from "node:assert";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const dir = resolve(process.argv[2] ?? "dist", "wasm");
const chunkSize = Number(process.argv[3] ?? 4096);
assert(Number.isSafeInteger(chunkSize) && chunkSize > 0);
const wasm = await import(pathToFileURL(resolve(dir, "coneko_term_wasm.js")).href);
await wasm.default({ module_or_path: await readFile(resolve(dir, "coneko_term_wasm_bg.wasm")) });

// 同じ 4096 × 2048 の RGB 画像を毎回作る。単色だと base64 の字が偏る。
const pixels = Buffer.alloc(4096 * 2048 * 3);
let seed = 12;
for (let i = 0; i < pixels.length; i++) {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  pixels[i] = seed >>> 24;
}
const encoded = pixels.toString("base64");
const chunks = [];
for (let i = 0; i < encoded.length; i += chunkSize) {
  const head = i === 0 ? "\x1b_Ga=t,f=24,s=4096,v=2048,i=1,q=2,m=1;" : "\x1b_Gm=1;";
  chunks.push(head + encoded.slice(i, i + chunkSize) + "\x1b\\");
}
chunks.push("\x1b_Gm=0;\x1b\\");
const input = Buffer.from(chunks.join(""));

// 端末への書き込みだけを計測する。画像の生成、検証、描画の時間は含めない。
function measure() {
  const term = new wasm.WasmTerminal(24, 80, 10_000);
  const budget = 16 * 1024;
  let total = 0;
  let max = 0;
  let offset = 0;
  while (offset < input.length || term.write_pending()) {
    const data = input.subarray(offset, offset + budget);
    const start = performance.now();
    offset += term.write_budgeted(data, budget);
    const elapsed = performance.now() - start;
    total += elapsed;
    max = Math.max(max, elapsed);
    while (term.next_event() !== undefined);
  }
  assert(pixels.equals(term.image_data(1)), "decoded pixels differ from input");
  term.free();
  return { total, max };
}

measure();
const { total, max } = measure();
console.log(`chunk=${chunkSize} total=${total.toFixed(2)} ms max=${max.toFixed(2)} ms`);
