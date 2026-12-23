// キー入力 1 つを PTY へ送るバイト列にするまでの時間を測る（`npm run build` のあとに
// `node scripts/measure-keys.mjs [dist のパス]`）。
//
// DOM のキーボードイベントの形の値を `keyEventFromDom` でキー入力に直し、`Terminal.encodeKey`（WASM）で
// バイト列にするまでを、kitty keyboard protocol のフラグ 0 と 31 で測る。`evaluateKeyboardEvent` を公開している
// 版（キー入力の判断を Rust に移す前の版）の dist を渡すと、そちらを同じキーの列で測るので、前後を比べられる。
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const dist = resolve(process.argv[2] ?? "dist");
const lib = await import(pathToFileURL(`${dist}/index.js`).href);
await lib.init(await readFile(`${dist}/wasm/coneko_term_wasm_bg.wasm`));

const ev = (keyCode, key, code, mods = {}) => ({
  keyCode,
  key,
  code,
  shiftKey: false,
  altKey: false,
  ctrlKey: false,
  metaKey: false,
  ...mods,
});
// 字・矢印・修飾キーつき
const events = [
  ev(65, "a", "KeyA"),
  ev(65, "A", "KeyA", { shiftKey: true }),
  ev(32, " ", "Space"),
  ev(67, "c", "KeyC", { ctrlKey: true }),
  ev(66, "b", "KeyB", { altKey: true }),
  ev(67, "с", "KeyC", { ctrlKey: true }),
  ev(13, "Enter", "Enter"),
  ev(38, "ArrowUp", "ArrowUp"),
  ev(39, "ArrowRight", "ArrowRight", { ctrlKey: true }),
  ev(116, "F5", "F5", { shiftKey: true }),
];

const ROUNDS = 100_000;

/** 1 キーあたりのナノ秒（5 回のうち最も速い回）と、作ったバイト数（前後で同じ仕事をしたかの目安）。 */
function measure(encode) {
  let best = Infinity;
  let bytes = 0;
  for (let run = 0; run < 6; run++) {
    bytes = 0;
    const start = process.hrtime.bigint();
    for (let i = 0; i < ROUNDS; i++) {
      for (const e of events) bytes += encode(e);
    }
    const ns = Number(process.hrtime.bigint() - start) / (ROUNDS * events.length);
    // 1 回目は慣らし
    if (run > 0) best = Math.min(best, ns);
  }
  return { ns: best, bytes: bytes / ROUNDS };
}

for (const flags of [0, 31]) {
  let encode;
  let name;
  if (lib.evaluateKeyboardEvent) {
    name = "evaluateKeyboardEvent";
    encode = (e) => lib.evaluateKeyboardEvent(e, false, false, false, flags, 1).key?.length ?? 0;
  } else {
    name = "keyEventFromDom + Terminal.encodeKey";
    const options = { rows: 24, cols: 80 };
    // v0.4 までの dist はクラスの `Terminal`
    const term = lib.createTerminal ? lib.createTerminal(options) : new lib.Terminal(options);
    if (flags) await new Promise((done) => term.write(`\x1b[>${flags}u`, done));
    const platform = { isMac: false, macOptionIsMeta: false };
    encode = (e) => {
      const event = lib.keyEventFromDom(e, "press", platform);
      return event ? term.encodeKey(event).data.length : 0;
    };
  }
  const { ns, bytes } = measure(encode);
  console.log(
    `${name}  flags ${String(flags).padStart(2)}: ${ns.toFixed(0).padStart(5)} ns/key  (${bytes} bytes per round)`,
  );
}
