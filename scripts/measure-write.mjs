// 書き込みの速さを測る（`npm run build` のあとに `node scripts/measure-write.mjs [dist のパス]`）。
//
// 1. ふつうの出力を `Terminal.write` で書き切るまでの時間（変更の前後を比べるのに使う）。
// 2. 重い入力で、コアの 1 回の呼び出し（`write_budgeted`）にかかる時間の最大。`src/terminal.ts` の
//    `WORK_BUDGET` を決めるのに使う。予算を引数で変えて比べられる:
//    `node scripts/measure-write.mjs dist 4096 16384 65536`
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const dist = resolve(process.argv[2] ?? "dist");
const budgets = process.argv.slice(3).map(Number);
if (budgets.length === 0) budgets.push(16 * 1024);

const lib = await import(pathToFileURL(`${dist}/index.js`).href);
const { init } = lib;
// 古い dist（v0.4 まで）と比べるときは、クラスの `Terminal` で作る
const createTerminal = lib.createTerminal ?? ((options) => new lib.Terminal(options));
const wasm = await import(pathToFileURL(`${dist}/wasm/coneko_term_wasm.js`).href);
await init(await readFile(`${dist}/wasm/coneko_term_wasm_bg.wasm`));

const enc = new TextEncoder();
const sizes = [
  [24, 80],
  [60, 200],
  [200, 500],
];

// ---- 1. ふつうの出力 ----

const plain = (cols) => enc.encode(("x".repeat(cols - 1) + "\r\n").repeat(Math.ceil((4 << 20) / (cols + 1))));
const colored = (cols) => {
  const cell = (i) => `\x1b[38;5;${i % 256}m${String.fromCharCode(97 + (i % 26))}`;
  let line = "";
  for (let i = 0; i < cols - 1; i++) line += cell(i);
  line += "\x1b[m\r\n";
  return enc.encode(line.repeat(Math.ceil((4 << 20) / line.length)));
};

async function throughput(rows, cols, data) {
  let best = Infinity;
  for (let run = 0; run < 5; run++) {
    const t = createTerminal({ rows, cols });
    const start = performance.now();
    await new Promise((done) => t.write(data, done));
    best = Math.min(best, performance.now() - start);
    t.dispose();
  }
  return best;
}

console.log("ordinary output through Terminal.write (best of 5, ms)");
for (const [rows, cols] of sizes) {
  for (const [name, make] of [
    ["plain", plain],
    ["colored", colored],
  ]) {
    const data = make(cols);
    const ms = await throughput(rows, cols, data);
    console.log(`  ${rows}x${cols} ${name}: ${ms.toFixed(1)} ms for ${(data.length / (1 << 20)).toFixed(1)} MiB`);
  }
}

// ---- 2. 重い入力での、1 回の呼び出しの時間 ----

if (typeof wasm.WasmTerminal.prototype.write_budgeted !== "function") process.exit(0);

const SCROLLBACK = 10_000;
/** [名前, 準備（先に 1 度で書く）, 測る入力] */
const cases = (rows, cols) => {
  const fill = ("x".repeat(cols) + "\r\n").repeat(SCROLLBACK + rows);
  return [
    ["plain text", "", ("x".repeat(cols - 1) + "\r\n").repeat(4000)],
    ["line feeds", "", "\n".repeat(200_000)],
    ["REP", "", "a\x1b[65535b".repeat(40)],
    ["REP wide", "", "あ\x1b[65535b".repeat(40)],
    ["sized text s=7", "", `\x1b]66;s=7;${"a".repeat(4000)}\x07`.repeat(4)],
    ["sized text s=1 w=7", "", `\x1b]66;w=7;${"a".repeat(4000)}\x07`.repeat(8)],
    ["scroll in a region", fill, "\x1b[2;" + (rows - 1) + "r\x1b[" + (rows - 1) + ";1H" + "\x1b[65535S\x1b[65535T\n".repeat(2000)],
    ["insert and delete lines", fill, "\x1b[65535L\x1b[65535M".repeat(4000)],
    ["insert and delete cells", fill, "\x1b[65535@\x1b[65535P".repeat(4000)],
    ["erase display", fill, "\x1b[2J\x1b[J\x1b[1J".repeat(4000)],
    ["erase to scrollback", fill, ("x".repeat(cols) + "\x1b[2J").repeat(2000)],
    ["clear scrollback", fill, (fill.slice(0, (cols + 2) * 50) + "\x1b[3J").repeat(20)],
    ["full reset", fill, (fill + "\x1bc").repeat(2)],
    ["alternate screen", fill, "\x1b[?1049h\x1b[?1049l".repeat(4000)],
    ["tabs", "", "\x1b[3g" + "\t\x1b[65535Z".repeat(20_000)],
    ["long title", "", `\x1b]2;${"t".repeat(1 << 20)}\x07`.repeat(2)],
  ];
};

for (const budget of budgets) {
  console.log(`one call of write_budgeted, budget ${budget} (ms: max / 99.9% / calls)`);
  for (const [rows, cols] of sizes) {
    for (const [name, setup, input] of cases(rows, cols)) {
      const data = enc.encode(input);
      let best = null;
      for (let run = 0; run < 3; run++) {
        const t = new wasm.WasmTerminal(rows, cols, SCROLLBACK);
        t.write(enc.encode(setup));
        const times = [];
        let offset = 0;
        while (offset < data.length || t.write_pending()) {
          const end = Math.min(offset + budget, data.length);
          const start = performance.now();
          offset += t.write_budgeted(data.subarray(offset, end), budget);
          times.push(performance.now() - start);
          while (t.next_event() !== undefined);
        }
        t.free();
        times.sort((a, b) => a - b);
        const r = { max: times.at(-1), p999: times[Math.floor(times.length * 0.999)], calls: times.length };
        if (best === null || r.max < best.max) best = r;
      }
      console.log(
        `  ${rows}x${cols} ${name}: ${best.max.toFixed(2)} / ${best.p999.toFixed(2)} / ${best.calls}`,
      );
    }
  }
}
