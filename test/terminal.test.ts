import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { before, test } from "node:test";
import { CELL_STRIDE, createTerminal, init, proposeDimensions, type Terminal } from "../dist/index.js";
import { renderSource, stateOf } from "../dist/terminal.js";
import {
  createScrollbar,
  resolveScrollbarWidth,
  SCROLLBAR_WIDTH,
} from "../dist/terminal/scrollbar.js";

before(async () => {
  await init(
    await readFile(
      new URL("../dist/wasm/coneko_term_wasm_bg.wasm", import.meta.url),
    ),
  );
});

/** `write` して、処理し終えるまで待つ。 */
function write(t: Terminal, data: string | Uint8Array): Promise<void> {
  return new Promise((resolve) => t.write(data, resolve));
}

const dec = new TextDecoder();

/** 描画が読むもの（内部。`open` が描画に渡すのと同じ）。 */
const source = (t: Terminal) => renderSource(stateOf(t));

test("write reaches the screen", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  await write(t, "hello\r\nworld");
  assert.equal(t.getRowText(0), "hello     ");
  assert.equal(t.getRowText(1), "world     ");
  assert.deepEqual(
    { x: t.cursor().x, y: t.cursor().y },
    { x: 5, y: 1 },
  );
  assert.equal(t.cols(), 10);
  assert.equal(t.rows(), 3);
  t.dispose();
});

test("the cursorBlink option is what the cursor returns to", async () => {
  for (const cursorBlink of [true, false]) {
    const t = createTerminal({ cols: 10, rows: 1, cursorBlink });
    const blinking = () => source(t).cursor().blinking;
    assert.equal(blinking(), cursorBlink);
    const other = cursorBlink ? "\x1b[2 q" : "\x1b[1 q";
    await write(t, other);
    assert.equal(blinking(), !cursorBlink);
    await write(t, "\x1b[0 q");
    assert.equal(blinking(), cursorBlink);
    await write(t, other + "\x1b[!p");
    assert.equal(blinking(), cursorBlink);
    await write(t, other + "\x1bc");
    assert.equal(blinking(), cursorBlink);
    await write(t, other);
    t.reset();
    assert.equal(blinking(), cursorBlink);
    t.dispose();
  }
});

test("write copies the bytes, a Node Buffer too", async () => {
  const t = createTerminal({ cols: 10, rows: 1 });
  const b = Buffer.from("abc");
  const done = write(t, b);
  b.fill("x");
  await done;
  assert.equal(t.getRowText(0).trimEnd(), "abc");
  t.dispose();
});

test("write accepts bytes, and a character split across writes", async () => {
  const t = createTerminal({ cols: 4, rows: 1 });
  const bytes = new TextEncoder().encode("あ");
  t.write(bytes.subarray(0, 1));
  await write(t, bytes.subarray(1));
  assert.equal(t.getRowText(0), "あ  ");
  const row = t.readRow(0);
  assert.equal(row.cells[0], "あ".codePointAt(0));
  assert.equal(row.cells[1], 2);
  t.dispose();
});

test("done is called after the data is processed, in order", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  const seen: string[] = [];
  const p1 = new Promise<void>((r) =>
    t.write("one", () => {
      seen.push("1:" + t.getRowText(0).trim());
      r();
    }),
  );
  const p2 = new Promise<void>((r) =>
    t.write("two", () => {
      seen.push("2:" + t.getRowText(0).trim());
      r();
    }),
  );
  assert.deepEqual(seen, []);
  await Promise.all([p1, p2]);
  assert.deepEqual(seen, ["1:one", "2:onetwo"]);
  t.dispose();
});

test("a large write is split so other tasks can run", async () => {
  const t = createTerminal({ cols: 80, rows: 24, scrollback: 100 });
  const line = "x".repeat(79) + "\r\n";
  const data = line.repeat(60_000); // 約 4.8 MB
  let finished = false;
  let ticks = 0;
  const done = new Promise<void>((r) =>
    t.write(data, () => {
      finished = true;
      r();
    }),
  );
  const timer = setInterval(() => {
    if (!finished) ticks++;
  }, 0);
  await done;
  clearInterval(timer);
  assert.ok(ticks > 0, "timers should run while the write is being processed");
  assert.equal(t.getRowText(0), "x".repeat(79) + " ");
  t.dispose();
});

test("a short write that takes long to process is split too", async () => {
  const t = createTerminal({ cols: 80, rows: 24, scrollback: 100 });
  // 1 文字を 4000 回繰り返す（REP）。短いが処理に時間がかかる
  const data = "a\x1b[4000b".repeat(1800); // 約 16 KB
  let finished = false;
  let ticks = 0;
  const done = new Promise<void>((r) =>
    t.write(data, () => {
      finished = true;
      r();
    }),
  );
  const timer = setInterval(() => {
    if (!finished) ticks++;
  }, 0);
  await done;
  clearInterval(timer);
  assert.ok(ticks > 0, "timers should run while the write is being processed");
  assert.equal(t.getRowText(23).trimEnd().replace(/a/g, ""), "");
  t.dispose();
});

/** コアの呼び出しを記録する。1 回ごとの、渡したバイト数と処理したバイト数。 */
function recordCoreWrites(t: Terminal): { given: number; read: number }[] {
  const core = stateOf(t).wasm;
  const original = core.write_budgeted.bind(core);
  const calls: { given: number; read: number }[] = [];
  core.write_budgeted = (bytes, budget) => {
    const read = original(bytes, budget);
    calls.push({ given: bytes.length, read });
    return read;
  };
  return calls;
}

/** 1 字を 65535 回繰り返す（REP）。10 バイトで、画面の 819 行ぶんを書く。 */
const HEAVY = "a\x1b[65535b";

test("heavy sequences at the start of a write are processed in many small steps", async () => {
  const t = createTerminal({ cols: 80, rows: 24, scrollback: 100 });
  const calls = recordCoreWrites(t);
  // 6 KB で、約 4000 万字を書く
  await write(t, HEAVY.repeat(600));
  // コアの 1 回の呼び出しが書く字の数は限られるので、呼び出しは多くなる
  assert.ok(calls.length >= 500, `only ${calls.length} calls`);
  // 1 回が読むバイト数は、入力の全体より十分に小さい（1 回で何個ものシーケンスを処理しない）
  assert.ok(Math.max(...calls.map((c) => c.read)) <= HEAVY.length);
  assert.equal(t.getRowText(23).trimEnd().replace(/a/g, ""), "");
  t.dispose();
});

test("heavy sequences after a lot of light output are processed in many small steps too", async () => {
  const t = createTerminal({ cols: 80, rows: 24, scrollback: 100 });
  const calls = recordCoreWrites(t);
  const light = ("x".repeat(79) + "\r\n").repeat(20_000); // 約 1.6 MB
  await write(t, light);
  const before = calls.length;
  let finished = false;
  let ticks = 0;
  const timer = setInterval(() => {
    if (!finished) ticks++;
  }, 0);
  await write(t, HEAVY.repeat(600));
  finished = true;
  clearInterval(timer);
  assert.ok(
    calls.length - before >= 500,
    `only ${calls.length - before} calls`,
  );
  assert.ok(ticks > 0, "timers should run while the write is being processed");
  t.dispose();
});

test("write: done is called after everything the data writes is on the screen", async () => {
  const t = createTerminal({ cols: 80, rows: 24, scrollback: 100 });
  const calls = recordCoreWrites(t);
  const seen: string[] = [];
  // 65536 字は 819 行と 16 字。最後のシーケンスを読み終えても、字を書き終えるまで done を呼ばない
  const p1 = new Promise<void>((r) =>
    t.write(HEAVY, () => {
      seen.push(`1:${t.getRowText(23).trimEnd()}`);
      r();
    }),
  );
  const p2 = new Promise<void>((r) =>
    t.write("Z", () => {
      seen.push(`2:${t.getRowText(23).trimEnd()}`);
      r();
    }),
  );
  await Promise.all([p1, p2]);
  assert.deepEqual(seen, [`1:${"a".repeat(16)}`, `2:${"a".repeat(16)}Z`]);
  // データを渡し終えたあとも、残りの字を書くためにコアを呼んでいる
  assert.ok(calls.filter((c) => c.given === 0).length > 0);
  t.dispose();
});

test("write: a core call is never given more bytes than it can process in one step budget", async () => {
  const t = createTerminal({ cols: 80, rows: 24, scrollback: 100 });
  const calls = recordCoreWrites(t);
  const data = ("x".repeat(79) + "\r\n").repeat(5_000);
  await write(t, data);
  const most = Math.max(...calls.map((c) => c.given));
  // 1 バイトは仕事量 1 以上なので、予算より多くのバイトは 1 回で処理できない
  assert.ok(most <= 64 * 1024, `a call was given ${most} bytes`);
  assert.equal(
    calls.reduce((sum, c) => sum + c.read, 0),
    data.length,
  );
  t.dispose();
});

test("DSR 6 is answered through onData", async () => {
  const t = createTerminal({ cols: 10, rows: 5 });
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(t, "\r\n\r\nab\x1b[6n");
  assert.deepEqual(out, ["\x1b[3;3R"]);
  t.dispose();
});

test("input goes out through the same onData", () => {
  const t = createTerminal();
  const out: Uint8Array[] = [];
  t.onData((d) => out.push(d));
  t.input("ls\r");
  t.input(Uint8Array.of(1, 2, 3));
  assert.deepEqual(out.map((d) => [...d]), [[108, 115, 13], [1, 2, 3]]);
  t.dispose();
});

test("OSC handlers get registered numbers only", async () => {
  const t = createTerminal();
  const got: string[] = [];
  const titles: string[] = [];
  t.onTitleChange((s) => titles.push(s));
  const d = t.registerOscHandler(133, (s) => got.push(s));
  await write(t, "\x1b]133;A;日本\x07\x1b]2;title\x07\x1b]999;x\x07");
  assert.deepEqual(got, ["A;日本"]);
  assert.deepEqual(titles, ["title"]);
  d.dispose();
  await write(t, "\x1b]133;B\x07");
  assert.deepEqual(got, ["A;日本"]);
  t.dispose();
});

test("bell and focus reports", async () => {
  const t = createTerminal();
  let bells = 0;
  t.onBell(() => bells++);
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(t, "\x07");
  assert.equal(bells, 1);
  t.setFocused(true);
  assert.deepEqual(out, []);
  await write(t, "\x1b[?1004h");
  t.setFocused(false);
  assert.deepEqual(out, ["\x1b[O"]);
  t.dispose();
});

test("dirty rows are reported once, and cells carry attributes", async () => {
  const t = createTerminal({ cols: 5, rows: 3 });
  t.takeDirtyRows();
  await write(t, "\x1b[2;1H\x1b[1;38;2;1;2;3mA\x1b[0mé");
  assert.deepEqual(t.takeDirtyRows(), [1]);
  assert.deepEqual(t.takeDirtyRows(), []);
  const row = t.readRow(1);
  assert.equal(row.cells[0], "A".codePointAt(0));
  assert.equal(row.cells[2], (2 << 24) | 0x010203);
  assert.equal(row.cells[4] & 1, 1);
  assert.equal(t.getRowText(1), "Aé   ");
  t.dispose();
});

test("cells carry bold and faint as the bits RowView documents (SGR 221 and 222 clear one each)", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  await write(t, "\x1b[1;2m\x1b[221mA\x1b[1;2m\x1b[222mB\x1b[1;2m\x1b[22mC\x1b[1;2mD");
  const BOLD = 1 << 0;
  const FAINT = 1 << 1;
  const attrs = (x: number) => t.readRow(0).cells[x * CELL_STRIDE + 4] & (BOLD | FAINT);
  assert.deepEqual([0, 1, 2, 3].map(attrs), [FAINT, BOLD, 0, BOLD | FAINT]);
  t.dispose();
});

test("scrollback, reset and resize", async () => {
  const t = createTerminal({ cols: 5, rows: 2, scrollback: 10 });
  await write(t, "a\r\nb\r\nc");
  assert.equal(t.scrollbackLength(), 1);
  assert.equal(dec.decode(Uint8Array.of(t.readScrollbackRow(0).cells[0])), "a");
  t.resize(8, 4);
  assert.equal(t.cols(), 8);
  assert.equal(t.rows(), 4);
  t.reset();
  assert.equal(t.getRowText(0).trim(), "");
  t.dispose();
});

test("the scrollback option: huge values keep every line, negative values and NaN are the default", async () => {
  const lines = "x\r\n".repeat(1100);
  for (const [scrollback, want] of [
    [Infinity, 1099],
    [Number.MAX_SAFE_INTEGER, 1099],
    [2 ** 32 - 1, 1099],
    [10.9, 10],
    [0, 0],
    [-1, 1000],
    [Number.NaN, 1000],
  ]) {
    const t = createTerminal({ cols: 5, rows: 2, scrollback });
    await write(t, lines);
    assert.equal(t.scrollbackLength(), want, String(scrollback));
    t.dispose();
  }
});

test("viewport: stays at the bottom and follows new output", async () => {
  const t = createTerminal({ cols: 5, rows: 3, scrollback: 100 });
  await write(t, "1\r\n2\r\n3\r\n4\r\n5\r\n");
  assert.equal(t.isAtBottom(), true);
  assert.equal(t.viewportY(), t.scrollbackLength());
  await write(t, "6\r\n7\r\n");
  assert.equal(t.isAtBottom(), true);
  assert.equal(t.viewportY(), t.scrollbackLength());
  t.dispose();
});

test("viewport: keeps looking at the same lines when new output comes", async () => {
  const t = createTerminal({ cols: 5, rows: 3, scrollback: 100 });
  const lines = Array.from({ length: 10 }, (_, i) => `L${i}`).join("\r\n");
  await write(t, lines);
  t.scrollToTop();
  assert.equal(t.viewportY(), 0);
  assert.equal(source(t).readViewportRow(0).cells[0], "L".codePointAt(0));
  const seen = t.viewportY();
  await write(t, "\r\nL10\r\nL11");
  assert.equal(t.viewportY(), seen);
  assert.equal(t.isAtBottom(), false);
  // 一番上の行はいまも L0
  const row = source(t).readViewportRow(0);
  assert.equal(String.fromCodePoint(row.cells[0], row.cells[CELL_STRIDE]), "L0");
  t.scrollToBottom();
  assert.equal(t.isAtBottom(), true);
  t.dispose();
});

test("viewport: keeps looking at the same lines after the scrollback is full", async () => {
  const t = createTerminal({ cols: 5, rows: 3, scrollback: 10 });
  const topRow = () => {
    const row = source(t).readViewportRow(0);
    return String.fromCodePoint(...[0, 1, 2].map((x) => row.cells[x * CELL_STRIDE]));
  };
  await write(t, Array.from({ length: 30 }, (_, i) => `L${i}`).join("\r\n"));
  assert.equal(t.scrollbackLength(), 10);
  t.scrollLines(-5);
  assert.equal(topRow(), "L22");
  await write(t, "\r\nL30\r\nL31");
  assert.equal(topRow(), "L22");
  // 見ていた行を捨てたら、残っている一番古い行を見る
  await write(t, "\r\nL32\r\nL33\r\nL34\r\nL35");
  assert.equal(t.viewportY(), 0);
  assert.equal(topRow(), "L23");
  // 一番下を見ていれば、新しい行を追う
  t.scrollToBottom();
  await write(t, "\r\nL36");
  assert.equal(t.isAtBottom(), true);
  t.dispose();
});

test("viewport: scrollLines is clamped, and onScroll reports changes", async () => {
  const t = createTerminal({ cols: 5, rows: 3, scrollback: 100 });
  await write(t, Array.from({ length: 10 }, (_, i) => `${i}`).join("\r\n"));
  const sb = t.scrollbackLength();
  const seen: number[] = [];
  t.onScroll((y) => seen.push(y));
  t.scrollLines(-2);
  assert.equal(t.viewportY(), sb - 2);
  t.scrollLines(-1000);
  assert.equal(t.viewportY(), 0);
  t.scrollLines(-1); // 変わらない
  t.scrollLines(1);
  assert.equal(t.viewportY(), 1);
  t.scrollToLine(5);
  assert.equal(t.viewportY(), 5);
  t.scrollLines(1000);
  assert.equal(t.viewportY(), sb);
  assert.deepEqual(seen, [sb - 2, 0, 1, 5, sb]);
  t.dispose();
});

// Scrollbar が使う DOM の部分だけの偽物。
function fakeElement(): any {
  const el: any = {
    style: {},
    className: "",
    children: [] as unknown[],
    appendChild(c: unknown) {
      el.children.push(c);
    },
    addEventListener() {},
    removeEventListener() {},
    remove() {},
  };
  return el;
}

function scrollbarWith(width: number) {
  const host: any = fakeElement();
  host.ownerDocument = { createElement: () => fakeElement() };
  const bar = createScrollbar(host, {
    width,
    total: () => 100,
    rows: () => 10,
    viewportY: () => 0,
    scrollToLine() {},
    scrollLines() {},
  });
  return bar;
}

test("scrollbar: drawn with the width it is given", () => {
  const bar = scrollbarWith(6);
  assert.equal(bar.track.style.width, "6px");
  bar.update(200, true);
  assert.equal(bar.track.style.display, "block");
});

test("scrollbar: width 0 hides it", () => {
  const bar = scrollbarWith(0);
  bar.update(200, true);
  assert.equal(bar.track.style.display, "none");
});

test("scrollbar width: defaults, 0, invalid values and scrollback 0", () => {
  assert.equal(resolveScrollbarWidth({}), SCROLLBAR_WIDTH);
  assert.equal(resolveScrollbarWidth({ scrollbarWidth: 8 }), 8);
  assert.equal(resolveScrollbarWidth({ scrollbarWidth: 0 }), 0);
  for (const bad of [-1, Number.NaN, Infinity, "8"]) {
    assert.equal(resolveScrollbarWidth({ scrollbarWidth: bad }), SCROLLBAR_WIDTH);
  }
  assert.equal(resolveScrollbarWidth({ scrollback: 0, scrollbarWidth: 8 }), 0);
  assert.equal(resolveScrollbarWidth({ scrollback: -1, scrollbarWidth: 8 }), 8);
});

test("fit: subtracts the chosen scrollbar width", () => {
  const base = { width: 814, height: 480, cellWidth: 9, cellHeight: 20 };
  assert.deepEqual(
    proposeDimensions({ ...base, scrollbarWidth: resolveScrollbarWidth({ scrollbarWidth: 4 }) }),
    // (814 - 4) / 9 = 90
    { cols: 90, rows: 24 },
  );
  assert.deepEqual(
    proposeDimensions({ ...base, scrollbarWidth: resolveScrollbarWidth({}) }),
    { cols: 88, rows: 24 },
  );
});

test("write after dispose is ignored", async () => {
  const t = createTerminal();
  t.dispose();
  let called = false;
  t.write("x", () => (called = true));
  await new Promise((r) => setTimeout(r, 5));
  assert.equal(called, false);
});

/**
 * 聞き手や `done` の例外は、microtask の中で投げ直して報告される。それを集める（`restore` で元に戻す）。
 */
function captureReportedErrors(): { errors: unknown[]; restore: () => void } {
  const errors: unknown[] = [];
  const orig = globalThis.queueMicrotask;
  globalThis.queueMicrotask = (f) =>
    orig(() => {
      try {
        f();
      } catch (e) {
        errors.push(e);
      }
    });
  return { errors, restore: () => void (globalThis.queueMicrotask = orig) };
}

const settle = () => new Promise((r) => setTimeout(r, 5));

test("an exception in done does not stop later writes", async () => {
  const t = createTerminal({ cols: 4, rows: 1 });
  const { errors, restore } = captureReportedErrors();
  t.write("a", () => {
    throw new Error("boom");
  });
  await write(t, "b");
  await settle();
  restore();
  assert.equal(t.getRowText(0), "ab  ");
  assert.equal(errors.length, 1);
  t.dispose();
});

test("an exception in a listener does not hold back other listeners, later events or replies", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  const { errors, restore } = captureReportedErrors();
  const got: string[] = [];
  t.onBell(() => {
    throw new Error("bell");
  });
  t.onBell(() => got.push("bell"));
  t.onTitleChange((s) => got.push(s));
  t.onData(() => {
    throw new Error("data");
  });
  t.onData((d) => got.push(dec.decode(d)));
  await write(t, "\x07\x1b]2;title\x07\x1b[6n");
  assert.deepEqual(got, ["bell", "title", "\x1b[1;1R"]);
  // `input` も同じ。例外は呼ぶ側に投げず、報告する
  t.input("x");
  await settle();
  restore();
  assert.deepEqual(got.slice(3), ["x"]);
  assert.deepEqual(
    errors.map((e) => (e as Error).message),
    ["bell", "data", "data"],
  );
  t.dispose();
});

test("a listener may dispose the terminal while events and replies are handed out", async () => {
  const { errors, restore } = captureReportedErrors();
  const got: string[] = [];
  const a = createTerminal({ cols: 10, rows: 2 });
  a.onBell(() => a.dispose());
  a.onBell(() => got.push("bell after dispose"));
  a.onTitleChange((s) => got.push(s));
  a.onData(() => got.push("reply after dispose"));
  a.write("\x07\x1b]2;title\x07\x1b[6n", () => got.push("done"));
  await settle();
  const b = createTerminal();
  b.onData(() => b.dispose());
  b.input("x");
  await settle();
  restore();
  assert.deepEqual(got, []);
  assert.deepEqual(errors, []);
});

test("reset inside a listener drops the waiting data, but not what is written after it", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  const done: string[] = [];
  let finished = () => {};
  const last = new Promise<void>((r) => (finished = r));
  t.onBell(() => {
    t.reset();
    t.write("new", () => {
      done.push("new");
      finished();
    });
  });
  t.write("old\x07", () => done.push("old"));
  t.write("waiting", () => done.push("waiting"));
  await Promise.race([last, settle()]);
  assert.equal(t.getRowText(0).trimEnd(), "new");
  assert.deepEqual(done, ["new"]);
  t.dispose();
});

test("reset inside a listener drops the data being written, so its done is not called", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  let called = false;
  t.onBell(() => t.reset());
  t.write("old\x07", () => (called = true));
  await settle();
  assert.equal(called, false);
  await write(t, "next");
  assert.equal(t.getRowText(0).trimEnd(), "next");
  t.dispose();
});

test("write copies the buffer, and a disposed terminal throws clearly", async () => {
  const t = createTerminal({ cols: 4, rows: 1 });
  const buf = new TextEncoder().encode("ab");
  const p = write(t, buf);
  buf.fill(0x7a);
  await p;
  assert.equal(t.getRowText(0), "ab  ");
  t.dispose();
  assert.throws(() => t.readRow(0), /disposed/);
});

test("multiple cursors: set, query and clear through the Terminal", async () => {
  const t = createTerminal({ cols: 20, rows: 10 });
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  // 仕様の例: 主のカーソルの形に従う
  await write(t, "\x1b[6 q\x1b[>29;2:4:5 q");
  assert.deepEqual(t.extraCursors(), [{ x: 4, y: 3, shape: "bar" }]);
  // 仕様の例: 7 行目に、いろいろな形
  await write(t, "\x1b[>0;4 q\x1b[>1;2:7:1 q\x1b[>2;2:7:3 q\x1b[>3;2:7:5;2:7:7 q");
  assert.deepEqual(
    t.extraCursors().map((c) => [c.x, c.y, c.shape]),
    [
      [0, 6, "block"],
      [2, 6, "bar"],
      [4, 6, "underline"],
      [6, 6, "underline"],
    ],
  );
  await write(t, "\x1b[>100 q\x1b[> q");
  assert.equal(
    out.join(""),
    "\x1b[>100;1:2:7:1;2:2:7:3;3:2:7:5;3:2:7:7 q" +
      "\x1b[>1;2;3;29;30;40;100;101 q",
  );
  // 画面を消すと、全部消える
  await write(t, "\x1b[2J");
  assert.deepEqual(t.extraCursors(), []);
  t.dispose();
});
