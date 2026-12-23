// 貼り付け（Terminal.paste）の検査。変換は Rust 本体の `Terminal::paste` がする。ここでは、onData に出る
// バイト列が Rust の単体テスト（crates/coneko-term/src/terminal/input/paste.rs）と同じ結果になること、
// Rust に移す前の TypeScript の実装と同じ結果になること、通常の input には変換がかからないことを確かめる。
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

/** Rust に移す前の TypeScript の実装（改行の変換と、囲みの印の除去）。結果を比べるために残す。 */
function reference(text: string, bracketed: boolean): string {
  const t = text.replace(/\r?\n/g, "\r");
  if (!bracketed) return t;
  const out: string[] = [];
  for (const ch of t) {
    out.push(ch);
    if (ch !== "~") continue;
    const n = out.length;
    if (
      n < 5 ||
      out[n - 4] !== "2" ||
      out[n - 3] !== "0" ||
      (out[n - 2] !== "0" && out[n - 2] !== "1")
    ) {
      continue;
    }
    if (out[n - 5] === "\x9b") out.length = n - 5;
    else if (n >= 6 && out[n - 6] === "\x1b" && out[n - 5] === "[")
      out.length = n - 6;
  }
  return `${ESC}[200~${out.join("")}${ESC}[201~`;
}

async function pasted(
  texts: string[],
  bracketed: boolean,
): Promise<string[]> {
  const t = createTerminal({ cols: 10, rows: 3 });
  if (bracketed) await new Promise<void>((r) => t.write("\x1b[?2004h", r));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  for (const text of texts) t.paste(text);
  t.dispose();
  return out;
}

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

test("Terminal.paste: the same cases as the Rust unit tests", async () => {
  assert.deepEqual(
    await pasted(
      [
        "a\nb\r\nc\rd",
        "\r\r\n\n\r",
        `a${ESC}[201~b`,
        "a\u009b201~b",
        "日本語\nテキスト",
      ],
      false,
    ),
    ["a\rb\rc\rd", "\r\r\r\r", `a${ESC}[201~b`, "a\u009b201~b", "日本語\rテキスト"],
  );
  const wrap = (s: string) => `${ESC}[200~${s}${ESC}[201~`;
  assert.deepEqual(
    await pasted(
      [
        "x",
        "日本語\nテキスト",
        `a${ESC}[201~b${ESC}[200~c`,
        "a\u009b201~b\u009b200~c",
        `${ESC}[202~${ESC}[2001~${ESC}[20~\u009b20~`,
        `${ESC}[20\n1~`,
        `a${ESC}[20${ESC}[201~1~b`,
        `${ESC}${ESC}[200~[201~`,
        "\u009b2\u009b200~01~",
      ],
      true,
    ),
    [
      wrap("x"),
      wrap("日本語\rテキスト"),
      wrap("abc"),
      wrap("abc"),
      wrap(`${ESC}[202~${ESC}[2001~${ESC}[20~\u009b20~`),
      wrap(`${ESC}[20\r1~`),
      wrap("ab"),
      wrap(""),
      wrap(""),
    ],
  );
});

test("Terminal.paste matches the former TypeScript implementation", async () => {
  // 印のかけらと改行と日本語を混ぜた文字列を、決まった種から作る
  const pieces = [ESC, "[", "2", "0", "1", "~", "\u009b", "\r", "\n", "a", "猫"];
  let seed = 1;
  const next = () => (seed = (seed * 1103515245 + 12345) % 2 ** 31);
  const texts: string[] = [];
  for (let i = 0; i < 500; i++) {
    let s = "";
    const len = next() % 40;
    for (let j = 0; j < len; j++) s += pieces[next() % pieces.length];
    texts.push(s);
  }
  for (const bracketed of [false, true]) {
    const want = texts
      .map((s) => reference(s, bracketed))
      .filter((s) => s.length > 0);
    assert.deepEqual(await pasted(texts, bracketed), want);
  }
});

test("Terminal.paste: long and nested input", async () => {
  const line = "0123456789abcdef日本語\r\n";
  const big = line.repeat(100_000);
  const [out] = await pasted([big], true);
  assert.equal(out, `${ESC}[200~${"0123456789abcdef日本語\r".repeat(100_000)}${ESC}[201~`);

  // 除いたあとにできる印も、1 回の走査で除く
  const nested = `${ESC}[20`.repeat(50_000) + "1~".repeat(50_000);
  const started = performance.now();
  assert.deepEqual(await pasted([nested], true), [`${ESC}[200~${ESC}[201~`]);
  assert.ok(performance.now() - started < 1000);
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
