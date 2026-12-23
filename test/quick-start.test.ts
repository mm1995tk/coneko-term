// 初期化から入力と表示までを通す最小の例（docs/migration.md と docs/migration.ja.md の「初期化手順」に
// 載せている例と同じ流れ）。新しい利用者と、旧版から移る利用者が最初に書くコードが動くことを確かめる。
//
// 1. `await init()` で WebAssembly を読み込む（ここより前に `createTerminal` などは使えない）。
// 2. `createTerminal()` でターミナルを作り、`onData` で PTY へ送るバイト列を受け取る。
// 3. キー入力は `encodeKey` → `input`、貼り付けは `paste` で渡す。形は端末がいまのモードから決める。
// 4. PTY から読んだバイト列を `write` に渡し、画面を読む。
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { createTerminal, init, type KeyEvent } from "../dist/index.js";
import { renderOptions, stateOf } from "../dist/terminal.js";

const dec = new TextDecoder();

test("init, then input goes out through onData and output shows on the screen", async () => {
  // ブラウザーでは引数なしの `await init()`。Node.js は fetch で読めないので .wasm のバイト列を渡す。
  await init(
    await readFile(
      new URL("../dist/wasm/coneko_term_wasm_bg.wasm", import.meta.url),
    ),
  );

  const term = createTerminal({ cols: 20, rows: 3 });
  const toPty: string[] = [];
  term.onData((bytes) => toPty.push(dec.decode(bytes)));

  // キー入力。上矢印は、既定では CSI A、プログラムが DECCKM を有効にすると SS3 A になる。
  const up: KeyEvent = { key: { type: "up" }, kind: "press", modifiers: 0, text: "" };
  const before = term.encodeKey(up);
  term.input(before.data);
  await new Promise<void>((done) => term.write("\x1b[?1h", done));
  const after = term.encodeKey(up);
  term.input(after.data);
  assert.deepEqual(toPty, ["\x1b[A", "\x1bOA"]);

  // 貼り付け。改行は CR にそろえ、bracketed paste が有効なら囲みの印を付ける。
  toPty.length = 0;
  term.paste("a\nb");
  await new Promise<void>((done) => term.write("\x1b[?2004h", done));
  term.paste("a\nb");
  assert.deepEqual(toPty, ["a\rb", "\x1b[200~a\rb\x1b[201~"]);

  // 表示。PTY から読んだバイト列を書くと、処理が済んだところで画面に反映される。
  await new Promise<void>((done) =>
    term.write("Hello, \x1b[32mconeko-term\x1b[0m!", done),
  );
  assert.equal(term.getRowText(0).trimEnd(), "Hello, coneko-term!");

  // 描画に使う 256 色の表（内部）も、`init()` の後に本体から受け取れている。
  assert.equal(renderOptions(stateOf(term)).palette.ansi.length, 256);
  term.dispose();
});
