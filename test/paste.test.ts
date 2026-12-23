// 貼り付け（Terminal.paste）の検査。変換（改行・囲み・印の除去）は Rust 本体がし、その場合分けは
// crates/coneko-term/src/protocols/input/paste.rs の単体テストが確かめる。ここでは、貼り付けが onData に出ること、
// 大きな文字列もそのまま渡ること、通常の input には変換がかからないこと、表示位置との関わりを確かめる。
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { before, test } from "node:test";
import { createTerminal, init } from "../dist/index.js";

before(async () => {
  await init(
    await readFile(
      new URL("../dist/wasm/coneko_term_wasm_bg.wasm", import.meta.url),
    ),
  );
});

const ESC = "\x1b";
const dec = new TextDecoder();

test("Terminal.paste goes out through onData, bracketed when 2004 is on", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  t.paste("a\nb");
  await new Promise<void>((r) => t.write("\x1b[?2004h", r));
  t.paste("one\r\ntwo\nthree");
  t.paste("");
  await new Promise<void>((r) => t.write("\x1b[?2004l", r));
  t.paste("x\ny");
  t.paste("");
  assert.deepEqual(out, [
    "a\rb",
    `${ESC}[200~one\rtwo\rthree${ESC}[201~`,
    `${ESC}[200~${ESC}[201~`,
    "x\ry",
  ]);
  t.dispose();
});

test("Terminal.paste: a long text goes out whole", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  await new Promise<void>((r) => t.write("\x1b[?2004h", r));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  t.paste("0123456789abcdef日本語\r\n".repeat(100_000));
  assert.equal(out[0], `${ESC}[200~${"0123456789abcdef日本語\r".repeat(100_000)}${ESC}[201~`);
  t.dispose();
});

test("Terminal.input is sent as is, even with bracketed paste on", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  await new Promise<void>((r) => t.write("\x1b[?2004h", r));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  t.input(`a\n${ESC}[201~`);
  assert.deepEqual(out, [`a\n${ESC}[201~`]);
  t.dispose();
});

test("Terminal.paste returns to the bottom when scrolled back", async () => {
  const t = createTerminal({ cols: 5, rows: 2, scrollback: 10 });
  await new Promise<void>((r) => t.write("a\r\nb\r\nc\r\nd", r));
  t.scrollToTop();
  assert.equal(t.isAtBottom(), false);
  t.paste("x");
  assert.equal(t.isAtBottom(), true);
  t.dispose();
});

test("Terminal.paste does not throw when an onScroll listener disposes the terminal", async () => {
  const t = createTerminal({ cols: 5, rows: 2, scrollback: 10 });
  await new Promise<void>((r) => t.write("a\r\nb\r\nc\r\nd", r));
  t.scrollToTop();
  let scrolled = false;
  t.onScroll(() => {
    scrolled = true;
    t.dispose();
  });
  assert.doesNotThrow(() => t.paste("x"));
  assert.equal(scrolled, true);
});
