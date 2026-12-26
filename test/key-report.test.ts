// キー入力の報告を、Rust と同じ表で照合する。crates/coneko-term/tests/key_report_cases.tsv の 1 行ごとに、
// 端末へ命令を書いてから `Terminal.encodeKey` を呼び、形とバイト列が表のとおりになることを確かめる。
// 同じ表を Rust の結合テスト（crates/coneko-term/tests/key_report.rs）が `Terminal::report_key` で確かめるので、
// ブラウザーが使う WASM の入口とネイティブの入口が同じ結果になる。
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { before, test } from "node:test";
import {
  createTerminal,
  init,
  KEY_MODIFIER_ALT,
  KEY_MODIFIER_CAPS_LOCK,
  KEY_MODIFIER_CTRL,
  KEY_MODIFIER_HYPER,
  KEY_MODIFIER_META,
  KEY_MODIFIER_NUM_LOCK,
  KEY_MODIFIER_SHIFT,
  KEY_MODIFIER_SUPER,
  type Key,
  type KeyEvent,
} from "../dist/index.js";

before(async () => {
  await init(
    await readFile(
      new URL("../dist/wasm/coneko_term_wasm_bg.wasm", import.meta.url),
    ),
  );
});

const ESCAPES: Record<string, number> = { e: 0x1b, s: 0x20, r: 0x0d, t: 0x09, "0": 0, "\\": 0x5c };

/** 欄の書き方（`-` は空、`\e`・`\s`・`\xHH` など）を戻す。 */
function unescape(field: string): Uint8Array {
  if (field === "-") return new Uint8Array(0);
  const src = new TextEncoder().encode(field);
  const out: number[] = [];
  for (let i = 0; i < src.length; i++) {
    if (src[i] !== 0x5c) {
      out.push(src[i]);
      continue;
    }
    const c = String.fromCharCode(src[++i]);
    if (c === "x") {
      out.push(parseInt(String.fromCharCode(src[i + 1], src[i + 2]), 16));
      i += 2;
    } else {
      assert.ok(c in ESCAPES, `unknown escape \\${c}`);
      out.push(ESCAPES[c]);
    }
  }
  return Uint8Array.from(out);
}

const text = (field: string) => new TextDecoder().decode(unescape(field));

function key(field: string): Key {
  const at = field.indexOf(":");
  const name = at < 0 ? field : field.slice(0, at);
  const value = at < 0 ? "" : field.slice(at + 1);
  switch (name) {
    case "char":
      return { type: "char", char: text(value) };
    case "f":
      return { type: "function", number: Number(value) };
    case "keypad":
      return { type: "keypad", key: value } as Key;
    case "media":
      return { type: "media", key: value } as Key;
    case "modifier":
      return { type: "modifier", key: value } as Key;
    default:
      return { type: name } as Key;
  }
}

const MODIFIERS: Record<string, number> = {
  shift: KEY_MODIFIER_SHIFT,
  alt: KEY_MODIFIER_ALT,
  ctrl: KEY_MODIFIER_CTRL,
  super: KEY_MODIFIER_SUPER,
  hyper: KEY_MODIFIER_HYPER,
  meta: KEY_MODIFIER_META,
  capsLock: KEY_MODIFIER_CAPS_LOCK,
  numLock: KEY_MODIFIER_NUM_LOCK,
};

function modifiers(field: string): number {
  if (field === "-") return 0;
  return field.split("+").reduce((all, name) => {
    assert.ok(name in MODIFIERS, `unknown modifier ${name}`);
    return all | MODIFIERS[name];
  }, 0);
}

test("Terminal.encodeKey gives the same bytes as the Rust core for every row of the shared table", async () => {
  const table = await readFile(
    new URL("../crates/coneko-term/tests/key_report_cases.tsv", import.meta.url),
    "utf8",
  );
  let checked = 0;
  for (const [index, line] of table.split("\n").entries()) {
    if (line === "" || line.startsWith("#")) continue;
    const at = `key_report_cases.tsv:${index + 1}: ${line}`;
    const fields = line.split("\t");
    assert.equal(fields.length, 9, at);
    const [setup, kind, keyName, mods, shifted, base, typed, form, bytes] = fields;
    const event: KeyEvent = {
      key: key(keyName),
      kind: kind as KeyEvent["kind"],
      modifiers: modifiers(mods),
      shifted: text(shifted) || undefined,
      baseLayout: text(base) || undefined,
      text: text(typed),
    };
    const t = createTerminal({ cols: 80, rows: 24 });
    const out: Uint8Array[] = [];
    t.onData((d) => out.push(d));
    if (setup !== "-") await new Promise<void>((done) => t.write(unescape(setup), done));
    const encoded = t.encodeKey(event);
    assert.equal(encoded.form, form, at);
    assert.deepEqual(Array.from(encoded.data), Array.from(unescape(bytes)), at);
    // encodeKey は出口に入れない。送るのは input で、1 回の input が onData の 1 回になる
    assert.equal(out.length, 0, at);
    if (encoded.data.length > 0) {
      t.input(encoded.data);
      assert.equal(out.length, 1, at);
      assert.deepEqual(Array.from(out[0]), Array.from(unescape(bytes)), at);
    }
    t.dispose();
    checked++;
  }
  assert.ok(checked > 200, String(checked));
});
