import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { before, test } from "node:test";
import { createTerminal, init, type Terminal } from "../dist/index.js";
import { renderSource, stateOf } from "../dist/terminal.js";
import type { CanvasRenderer } from "../dist/renderer.js";
import { bindPointer } from "../dist/terminal/mouse.js";
import { bindCopy } from "../dist/terminal/selection.js";

/** 描画が読むもの（内部。`open` が描画に渡すのと同じ）。 */
const source = (t: Terminal) => renderSource(stateOf(t));

before(async () => {
  await init(
    await readFile(
      new URL("../dist/wasm/coneko_term_wasm_bg.wasm", import.meta.url),
    ),
  );
});

function write(t: Terminal, data: string | Uint8Array): Promise<void> {
  return new Promise((resolve) => t.write(data, resolve));
}

/** `onData` に出たバイト列を文字列（1 バイト 1 字）で集める。 */
function collect(t: Terminal): { out: string[] } {
  const box = { out: [] as string[] };
  t.onData((d) => box.out.push(String.fromCharCode(...d)));
  return box;
}

const mouse = (
  type: "down" | "up" | "move" | "leave",
  col: number,
  row: number,
  extra: object = {},
) => ({ type, button: 0, col, row, ...extra });

// ---- マウスの報告

test("mouse: no report unless the app asked for one", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  assert.equal(t.mouseReporting(), false);
  t.handleMouse(mouse("down", 1, 1));
  t.handleMouse(mouse("up", 1, 1));
  assert.deepEqual(box.out, []);
  t.dispose();
});

test("mouse: SGR press, drag and release (1002 + 1006)", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1002h\x1b[?1006h");
  assert.equal(t.mouseReporting(), true);
  assert.equal(t.handleMouse(mouse("down", 2, 1)), true);
  t.handleMouse(mouse("move", 3, 1));
  t.handleMouse(mouse("move", 3, 1)); // 同じ位置は続けて報告しない
  t.handleMouse(mouse("up", 4, 1));
  assert.deepEqual(box.out, [
    "\x1b[<0;3;2M",
    "\x1b[<32;4;2M",
    "\x1b[<0;5;2m",
  ]);
  // 押さずに動かしても 1002 は報告しない
  box.out.length = 0;
  t.handleMouse(mouse("move", 0, 0));
  assert.deepEqual(box.out, []);
  t.dispose();
});

test("mouse: a move with the button already up is reported as the release", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1002h\x1b[?1006h");
  // 右クリックのメニューが離したイベントを取った
  t.handleMouse(mouse("down", 2, 1, { button: 2 }));
  t.handleMouse(mouse("move", 3, 1, { buttons: 0 }));
  t.handleMouse(mouse("move", 4, 1, { buttons: 0 }));
  assert.deepEqual(box.out, ["\x1b[<2;3;2M", "\x1b[<2;4;2m"]);
  // 右を押したまま（buttons の 2）なら、ドラッグとして報告する
  box.out.length = 0;
  t.handleMouse(mouse("down", 2, 1, { button: 2 }));
  t.handleMouse(mouse("move", 3, 1, { buttons: 2 }));
  t.handleMouse(mouse("up", 3, 1, { button: 2 }));
  assert.deepEqual(box.out, ["\x1b[<2;3;2M", "\x1b[<34;4;2M", "\x1b[<2;4;2m"]);
  t.dispose();
});

test("mouse: a second button is reported on its own, and the first stays held", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1002h\x1b[?1006h");
  assert.equal(t.handleMouse(mouse("down", 2, 1)), true);
  assert.equal(t.handleMouse(mouse("down", 2, 1, { button: 2 })), true);
  // 2 つ押している間のドラッグは、左として報告する
  t.handleMouse(mouse("move", 3, 1, { buttons: 3 }));
  t.handleMouse(mouse("up", 3, 1, { button: 2 }));
  t.handleMouse(mouse("move", 4, 1, { buttons: 1 }));
  t.handleMouse(mouse("up", 4, 1));
  assert.deepEqual(box.out, [
    "\x1b[<0;3;2M",
    "\x1b[<2;3;2M",
    "\x1b[<32;4;2M",
    "\x1b[<2;4;2m",
    "\x1b[<32;5;2M",
    "\x1b[<0;5;2m",
  ]);
  // 離したイベントが 2 つとも届かなければ、どちらも離したことにする
  box.out.length = 0;
  t.handleMouse(mouse("down", 2, 1));
  t.handleMouse(mouse("down", 2, 1, { button: 2 }));
  t.handleMouse(mouse("move", 3, 1, { buttons: 0 }));
  t.handleMouse(mouse("move", 4, 1, { buttons: 0 }));
  assert.deepEqual(box.out.slice(2), ["\x1b[<0;4;2m", "\x1b[<2;4;2m"]);
  t.dispose();
});

test("mouse: the document listeners stay until every button is up", () => {
  /** 聞き手を覚えて、呼ぶだけの要素。 */
  const target = () => {
    const on = new Map<string, (e: unknown) => void>();
    return {
      on,
      addEventListener: (type: string, f: (e: unknown) => void) => on.set(type, f),
      removeEventListener: (type: string) => on.delete(type),
    };
  };
  const doc = target();
  const canvas = { ...target(), ownerDocument: doc };
  const held = new Set<number>();
  const unbind = bindPointer(canvas as unknown as HTMLCanvasElement, {
    input: (e, type) => ({ type, button: e.button, col: 0, row: 0, outside: 0 }),
    handle: (i) => (i.type === "down" ? (held.add(i.button), true) : held.delete(i.button)),
    pressing: () => held.size > 0,
    selecting: () => false,
    focus: () => {},
    scrollLines: () => {},
    setHoverModifiers: () => {},
  });
  const event = (button: number) => ({ button, preventDefault: () => {} });
  canvas.on.get("mousedown")!(event(0));
  canvas.on.get("mousedown")!(event(2));
  doc.on.get("mouseup")!(event(2));
  assert.equal(doc.on.has("mouseup"), true);
  assert.equal(doc.on.has("mousemove"), true);
  doc.on.get("mouseup")!(event(0));
  assert.equal(doc.on.has("mouseup"), false);
  assert.equal(doc.on.has("mousemove"), false);
  unbind();
});

test("mouse: 1003 reports motion without a button", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1003h\x1b[?1006h");
  t.handleMouse(mouse("move", 5, 2));
  assert.deepEqual(box.out, ["\x1b[<35;6;3M"]);
  t.dispose();
});

test("mouse: default encoding, modifiers and the right button", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1000h");
  t.handleMouse({ ...mouse("down", 0, 0), button: 2, ctrlKey: true });
  t.handleMouse({ ...mouse("up", 0, 0), button: 2, ctrlKey: true });
  // ボタン 2 + Ctrl(16) + 32、離したときは 3 + 16 + 32
  assert.deepEqual(box.out, ["\x1b[M2!!", "\x1b[M3!!"]);
  t.dispose();
});

test("mouse: X10 (mode 9) reports presses only", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?9h");
  t.handleMouse(mouse("down", 0, 0));
  t.handleMouse(mouse("up", 0, 0));
  assert.deepEqual(box.out, ["\x1b[M !!"]);
  t.dispose();
});

test("mouse: SGR pixel encoding (1016) reports pixels", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1000h\x1b[?1016h");
  t.handleMouse(mouse("down", 1, 1, { x: 17.9, y: 33 }));
  assert.deepEqual(box.out, ["\x1b[<0;17;33M"]);
  t.dispose();
});

test("mouse: positions outside the screen are clamped to its edge", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  const box = collect(t);
  await write(t, "\x1b[?1000h\x1b[?1006h");
  t.handleMouse(mouse("down", 99, -5));
  assert.deepEqual(box.out, ["\x1b[<0;10;1M"]);
  t.dispose();
});

test("mouse: SGR pixels outside the screen are clamped to its last pixel, for the wheel too", async () => {
  const t = createTerminal({ cols: 10, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1003h\x1b[?1016h");
  // セルが 8.5x16 CSS ピクセルなので、画面は 85x80
  stateOf(t).renderer = { cellSize: () => ({ width: 8.5, height: 16 }) } as CanvasRenderer;
  t.handleMouse(mouse("down", 9, 4, { x: 84.9, y: 79.9 }));
  t.handleMouse(mouse("move", 40, 30, { x: 400.5, y: 900, buttons: 1 }));
  t.handleMouse(mouse("move", -1, -1, { x: -3, y: -0.5, buttons: 1 }));
  t.handleWheel({ deltaY: 1, deltaMode: 1, col: 10, row: 5, x: 85, y: 80 });
  stateOf(t).renderer = undefined;
  assert.deepEqual(box.out, [
    "\x1b[<0;84;79M",
    "\x1b[<32;84;79M",
    "\x1b[<32;0;0M",
    "\x1b[<65;84;79M",
  ]);
  t.dispose();
});

test("mouse: default encoding drops positions that do not fit in a byte", async () => {
  const t = createTerminal({ cols: 300, rows: 4 });
  const box = collect(t);
  await write(t, "\x1b[?1000h");
  t.handleMouse(mouse("down", 250, 0));
  t.handleMouse(mouse("up", 250, 0));
  assert.deepEqual(box.out, []);
  t.handleMouse(mouse("down", 10, 0));
  assert.equal(box.out.length, 1);
  t.dispose();
});

test("mouse: Shift forces selection even while the app is listening", async () => {
  const t = createTerminal({ cols: 20, rows: 3 });
  const box = collect(t);
  await write(t, "hello world\x1b[?1000h\x1b[?1006h");
  t.handleMouse(mouse("down", 0, 0, { shiftKey: true }));
  t.handleMouse(mouse("move", 4, 0, { shiftKey: true }));
  t.handleMouse(mouse("up", 4, 0, { shiftKey: true }));
  assert.deepEqual(box.out, []);
  assert.equal(t.getSelection(), "hello");
  t.dispose();
});

test("mouse: a press the app owns keeps going to the app after Shift changes", async () => {
  const t = createTerminal({ cols: 20, rows: 3 });
  const box = collect(t);
  await write(t, "\x1b[?1002h\x1b[?1006h");
  t.handleMouse(mouse("down", 0, 0));
  t.handleMouse(mouse("move", 1, 0, { shiftKey: true }));
  t.handleMouse(mouse("up", 1, 0));
  assert.equal(box.out.length, 3);
  assert.equal(t.hasSelection(), false);
  t.dispose();
});

// ---- ホイール

test("wheel: reported as a wheel event when the app listens", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1000h\x1b[?1006h");
  assert.equal(t.handleWheel({ deltaY: -1, deltaMode: 1, col: 3, row: 2 }), true);
  assert.equal(t.handleWheel({ deltaY: 1, deltaMode: 1, col: 3, row: 2 }), true);
  assert.deepEqual(box.out, ["\x1b[<64;4;3M", "\x1b[<65;4;3M"]);
  t.dispose();
});

test("wheel: reports once per line, and small pixel deltas add up", async () => {
  // 描画が無いので、行の高さは 1 ピクセルとして数える
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1000h\x1b[?1006h");
  // 1 行に満たない間は報告しない
  for (let i = 0; i < 3; i++) {
    assert.equal(t.handleWheel({ deltaY: 0.3, deltaMode: 0, col: 0, row: 0 }), true);
  }
  assert.deepEqual(box.out, []);
  // 合計が 1 行に届いたら 1 つ。端数（0.2）は次に回る
  t.handleWheel({ deltaY: 0.3, deltaMode: 0, col: 0, row: 0 });
  assert.deepEqual(box.out, ["\x1b[<65;1;1M"]);
  box.out.length = 0;
  // 行単位: 3 行で 3 つ
  t.handleWheel({ deltaY: -3, deltaMode: 1, col: 0, row: 0 });
  assert.equal(box.out.join(""), "\x1b[<64;1;1M".repeat(3));
  box.out.length = 0;
  // ページ単位: 画面の行数（5）だけ
  t.handleWheel({ deltaY: 1, deltaMode: 2, col: 0, row: 0 });
  assert.equal(box.out.join(""), "\x1b[<65;1;1M".repeat(5));
  box.out.length = 0;
  // Shift つきでも報告する
  t.handleWheel({ deltaY: 2, deltaMode: 1, col: 0, row: 0, shiftKey: true });
  assert.equal(box.out.join(""), "\x1b[<69;1;1M".repeat(2));
  t.dispose();
});

test("wheel: moves the viewport on the normal screen", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  await write(t, Array.from({ length: 10 }, (_, i) => `l${i}`).join("\r\n"));
  assert.equal(t.isAtBottom(), true);
  const bottom = t.viewportY();
  assert.equal(t.handleWheel({ deltaY: -3, deltaMode: 1 }), true);
  assert.equal(t.viewportY(), bottom - 3);
  t.handleWheel({ deltaY: 1, deltaMode: 1 });
  assert.equal(t.viewportY(), bottom - 2);
  // Shift つきは動かさない
  t.handleWheel({ deltaY: -3, deltaMode: 1, shiftKey: true });
  assert.equal(t.viewportY(), bottom - 2);
  // ページ単位
  t.handleWheel({ deltaY: 1, deltaMode: 2 });
  assert.equal(t.viewportY(), bottom);
  t.dispose();
});

test("wheel: no scrollback means the page may scroll", () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  assert.equal(t.handleWheel({ deltaY: 5, deltaMode: 1 }), false);
  t.dispose();
});

test("wheel: arrow keys on the alternate screen without mouse reporting", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  const box = collect(t);
  await write(t, "\x1b[?1049h");
  t.handleWheel({ deltaY: -2, deltaMode: 1 });
  t.handleWheel({ deltaY: 1, deltaMode: 1 });
  assert.deepEqual(box.out, ["\x1b[A\x1b[A", "\x1b[B"]);
  box.out.length = 0;
  await write(t, "\x1b[?1h");
  t.handleWheel({ deltaY: -1, deltaMode: 1 });
  assert.deepEqual(box.out, ["\x1bOA"]);
  t.dispose();
});

test("wheel: on the alternate screen, mouse reporting wins over arrow keys", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  const box = collect(t);
  await write(t, "\x1b[?1049h\x1b[?1000h\x1b[?1006h");
  t.handleWheel({ deltaY: -1, deltaMode: 1 });
  assert.deepEqual(box.out, ["\x1b[<64;1;1M"]);
  t.dispose();
});

test("wheel: mouse reporting wins in every direction, on both screens", async () => {
  for (const setup of ["\x1b[?1000h\x1b[?1006h", "\x1b[?1049h\x1b[?1000h\x1b[?1006h"]) {
    const t = createTerminal({ cols: 20, rows: 5 });
    const box = collect(t);
    await write(t, setup);
    // 時刻はどれも与える（与えないと `performance.now()` になり、テストの進み具合で 2 つ目と同じ一続きの動きに入ることがある）
    assert.equal(t.handleWheel({ deltaY: -2, deltaMode: 1, col: 3, row: 2, time: 0 }), true);
    assert.equal(t.handleWheel({ deltaY: 0, deltaX: 1, deltaMode: 1, col: 3, row: 2, time: 1000 }), true);
    // 横の動きは一続きの動きの間、軸を固定するので、間を空けて左へ
    assert.equal(t.handleWheel({ deltaY: 0, deltaX: -1, deltaMode: 1, col: 3, row: 2, time: 2000 }), true);
    // 1 つのイベントが 1 回の onData になる
    assert.deepEqual(box.out, [
      "\x1b[<64;4;3M\x1b[<64;4;3M",
      "\x1b[<67;4;3M",
      "\x1b[<66;4;3M",
    ]);
    t.dispose();
  }
});

test("wheel: kitty keyboard flags do not change the arrow keys on the alternate screen", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  const box = collect(t);
  await write(t, "\x1b[?1049h\x1b[>31u");
  assert.equal(t.handleWheel({ deltaY: -2, deltaMode: 1 }), true);
  await write(t, "\x1b[?1h");
  assert.equal(t.handleWheel({ deltaY: 1, deltaMode: 1 }), true);
  assert.deepEqual(box.out, ["\x1b[A\x1b[A", "\x1bOB"]);
  t.dispose();
});

test("wheel: on the alternate screen without reporting, Shift, sideways and zero lines are left to the page", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  const box = collect(t);
  await write(t, "\x1b[?1049h");
  assert.equal(t.handleWheel({ deltaY: -2, deltaMode: 1, shiftKey: true }), false);
  assert.equal(t.handleWheel({ deltaY: 0, deltaX: 3, deltaMode: 1, time: 1000 }), false);
  // 1 行に満たない（描画が無いので 1 行は 1 ピクセル）
  assert.equal(t.handleWheel({ deltaY: 0.4, deltaMode: 0, time: 2000 }), false);
  assert.deepEqual(box.out, []);
  // 端数は次に回る（0.4 + 0.7 で 1 行）
  assert.equal(t.handleWheel({ deltaY: 0.7, deltaMode: 0, time: 2010 }), true);
  assert.deepEqual(box.out, ["\x1b[B"]);
  t.dispose();
});

test("wheel: the normal screen does not send anything, and leaves sideways to the page", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  const box = collect(t);
  await write(t, Array.from({ length: 10 }, (_, i) => `l${i}`).join("\r\n"));
  const bottom = t.viewportY();
  assert.equal(t.handleWheel({ deltaY: 0, deltaX: 3, deltaMode: 1, time: 1000 }), false);
  // Shift つきは動かさないが、ページには渡さない
  assert.equal(t.handleWheel({ deltaY: -2, deltaMode: 1, shiftKey: true, time: 2000 }), true);
  assert.equal(t.viewportY(), bottom);
  // 1 行に満たない動きは動かさない
  assert.equal(t.handleWheel({ deltaY: -0.5, deltaMode: 0, time: 2010 }), true);
  assert.equal(t.viewportY(), bottom);
  assert.deepEqual(box.out, []);
  t.dispose();
});

// ---- 選択

/** 左ボタンで `(c0, r0)` から `(c1, r1)` までドラッグする。 */
function drag(t: Terminal, c0: number, r0: number, c1: number, r1: number) {
  t.handleMouse(mouse("down", c0, r0));
  t.handleMouse(mouse("move", c1, r1));
  t.handleMouse(mouse("up", c1, r1));
}

test("selection: drag selects the range, both ends included", async () => {
  const t = createTerminal({ cols: 20, rows: 3 });
  await write(t, "hello world\r\nsecond line");
  assert.equal(t.hasSelection(), false);
  drag(t, 6, 0, 10, 0);
  assert.equal(t.getSelection(), "world");
  assert.deepEqual(t.getSelectionRange(), {
    start: { row: 0, col: 6 },
    end: { row: 0, col: 11 },
  });
  // 逆向きでも同じ
  drag(t, 10, 0, 6, 0);
  assert.equal(t.getSelection(), "world");
  // 複数行
  drag(t, 6, 0, 5, 1);
  assert.equal(t.getSelection(), "world\nsecond");
  t.dispose();
});

test("selection: with rightHalf, the ends are the borders between cells", async () => {
  const t = createTerminal({ cols: 20, rows: 3 });
  await write(t, "shj platform\r\nnext");
  const half = (type: "down" | "move" | "up", col: number, rightHalf: boolean, row = 0) =>
    t.handleMouse(mouse(type, col, row, { rightHalf }));
  // 1 字の左半分から右半分へ: その 1 字
  half("down", 0, false);
  half("move", 0, true);
  half("up", 0, true);
  assert.equal(t.getSelection(), "s");
  assert.deepEqual(t.getSelectionRange(), {
    start: { row: 0, col: 0 },
    end: { row: 0, col: 1 },
  });
  // 同じ半分の中で動かしただけ: 選ばない
  half("down", 1, false);
  half("move", 1, false);
  half("up", 1, false);
  assert.equal(t.hasSelection(), false);
  // 右半分から左向きに、隣の字の左半分まで: 2 字
  half("down", 2, true);
  half("move", 1, false);
  half("up", 1, false);
  assert.equal(t.getSelection(), "hj");
  // 右半分から、次の字の左半分まで: 境目が同じなので選ばない
  half("down", 0, true);
  half("move", 1, false);
  half("up", 1, false);
  assert.equal(t.hasSelection(), false);
  // 列が画面の外: 右の外は右半分、左の外は左半分
  half("down", 4, false);
  half("move", 99, false);
  half("up", 99, false);
  assert.equal(t.getSelection(), "platform");
  half("down", 3, false);
  half("move", -5, true);
  half("up", -5, true);
  assert.equal(t.getSelection(), "shj");
  // 次の行の左端の左半分まで: その行の終わりまで
  half("down", 4, false);
  half("move", 0, false, 1);
  half("up", 0, false, 1);
  assert.equal(t.getSelection(), "platform\n");
  t.dispose();
});

test("selection: with rightHalf, a wide character is selected whole", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  await write(t, "aあいb");
  const half = (type: "down" | "move" | "up", col: number, rightHalf: boolean) =>
    t.handleMouse(mouse(type, col, 0, { rightHalf }));
  // 「あ」の左のセルの右半分から、右のセルの左半分へ
  half("down", 1, true);
  half("move", 2, false);
  half("up", 2, false);
  assert.equal(t.getSelection(), "あ");
  assert.deepEqual(t.getSelectionRange(), {
    start: { row: 0, col: 1 },
    end: { row: 0, col: 3 },
  });
  // 全角の字は、左のセルが字の左半分、右のセルが字の右半分
  half("down", 1, true);
  half("move", 3, true);
  half("up", 3, true);
  assert.equal(t.getSelection(), "あ");
  half("down", 1, true);
  half("move", 4, false);
  half("up", 4, false);
  assert.equal(t.getSelection(), "あい");
  t.dispose();
});

test("selection: Shift+click with rightHalf extends from the far end", async () => {
  const t = createTerminal({ cols: 20, rows: 2 });
  await write(t, "0123456789");
  t.handleMouse(mouse("down", 2, 0, { rightHalf: false }));
  t.handleMouse(mouse("move", 4, 0, { rightHalf: true }));
  t.handleMouse(mouse("up", 4, 0, { rightHalf: true }));
  assert.equal(t.getSelection(), "234");
  t.handleMouse(mouse("down", 7, 0, { rightHalf: true, shiftKey: true }));
  t.handleMouse(mouse("up", 7, 0, { rightHalf: true, shiftKey: true }));
  assert.equal(t.getSelection(), "234567");
  t.handleMouse(mouse("down", 0, 0, { rightHalf: false, shiftKey: true }));
  t.handleMouse(mouse("up", 0, 0, { rightHalf: false, shiftKey: true }));
  assert.equal(t.getSelection(), "01234567");
  t.dispose();
});

test("selection: a click without moving selects nothing and clears the old one", async () => {
  const t = createTerminal({ cols: 20, rows: 3 });
  await write(t, "hello world");
  drag(t, 0, 0, 4, 0);
  assert.equal(t.getSelection(), "hello");
  t.handleMouse(mouse("down", 2, 0));
  t.handleMouse(mouse("up", 2, 0));
  assert.equal(t.hasSelection(), false);
  assert.equal(t.getSelection(), "");
  t.dispose();
});

test("selection: a move with the button already up ends the drag (the release was lost)", async () => {
  const t = createTerminal({ cols: 20, rows: 3 });
  await write(t, "hello world\r\nsecond line");
  // Control+クリックで右クリックのメニューが出ると、離したイベントが届かない
  t.handleMouse(mouse("down", 0, 0, { ctrlKey: true }));
  t.handleMouse(mouse("move", 4, 0, { buttons: 0 }));
  assert.equal(t.hasSelection(), false);
  // そのあと押さずに動かしても、選択は伸びない
  t.handleMouse(mouse("move", 5, 1, { buttons: 0 }));
  assert.equal(t.hasSelection(), false);
  // 押したままなら、今までどおり伸びる
  t.handleMouse(mouse("down", 0, 0));
  t.handleMouse(mouse("move", 4, 0, { buttons: 1 }));
  assert.equal(t.getSelection(), "hello");
  t.handleMouse(mouse("up", 4, 0));
  t.dispose();
});

test("selection: another button during the drag does not end it", async () => {
  const t = createTerminal({ cols: 20, rows: 3 });
  await write(t, "hello world");
  t.handleMouse(mouse("down", 0, 0));
  t.handleMouse(mouse("move", 2, 0));
  t.handleMouse(mouse("down", 2, 0, { button: 2 }));
  t.handleMouse(mouse("up", 2, 0, { button: 2 }));
  t.handleMouse(mouse("move", 4, 0));
  assert.equal(t.getSelection(), "hello");
  t.handleMouse(mouse("up", 4, 0));
  // 左を離したら終わり
  t.handleMouse(mouse("move", 8, 0));
  assert.equal(t.getSelection(), "hello");
  t.dispose();
});

test("selection: a lost release on a URL does not open it", async () => {
  const t = createTerminal({ cols: 30, rows: 3 });
  await write(t, "see https://example.com/ ok");
  const opened: string[] = [];
  t.onUrlClick((c) => opened.push(c.url));
  t.handleMouse(mouse("down", 6, 0));
  t.handleMouse(mouse("move", 6, 0, { buttons: 0 }));
  assert.deepEqual(opened, []);
  t.dispose();
});

test("selection: double click selects a word, drag extends by words", async () => {
  const t = createTerminal({ cols: 30, rows: 3 });
  await write(t, "foo bar baz");
  t.handleMouse(mouse("down", 5, 0, { clickCount: 2 }));
  assert.equal(t.getSelection(), "bar");
  t.handleMouse(mouse("move", 9, 0));
  assert.equal(t.getSelection(), "bar baz");
  t.handleMouse(mouse("up", 9, 0));
  assert.equal(t.getSelection(), "bar baz");
  t.handleMouse(mouse("down", 1, 0, { clickCount: 2 }));
  t.handleMouse(mouse("move", 5, 0));
  t.handleMouse(mouse("up", 5, 0));
  assert.equal(t.getSelection(), "foo bar");
  t.dispose();
});

test("selection: wordSeparator option changes the word boundaries", async () => {
  const t = createTerminal({ cols: 30, rows: 3, wordSeparator: " /" });
  await write(t, "ls /usr/local/bin");
  t.handleMouse(mouse("down", 7, 0, { clickCount: 2 }));
  assert.equal(t.getSelection(), "/");
  t.handleMouse(mouse("up", 7, 0));
  t.handleMouse(mouse("down", 5, 0, { clickCount: 2 }));
  assert.equal(t.getSelection(), "usr");
  t.dispose();
});

test("selection: triple click selects the line, wrapped lines included", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  await write(t, "abcdefghijklmno\r\nsecond");
  // 1 行目は 2 行に折り返している
  t.handleMouse(mouse("down", 2, 1, { clickCount: 3 }));
  t.handleMouse(mouse("up", 2, 1));
  assert.equal(t.getSelection(), "abcdefghijklmno");
  t.handleMouse(mouse("down", 2, 2, { clickCount: 3 }));
  assert.equal(t.getSelection(), "second");
  // 続けてドラッグすると行ごとに広がる
  t.handleMouse(mouse("move", 2, 0));
  assert.equal(t.getSelection(), "abcdefghijklmno\nsecond");
  t.dispose();
});

test("selection: a wrapped line is joined without a newline", async () => {
  const t = createTerminal({ cols: 10, rows: 4 });
  await write(t, "abcdefghijklmno\r\nsecond");
  drag(t, 8, 0, 3, 1);
  assert.equal(t.getSelection(), "ijklmn");
  t.dispose();
});

test("selection: Shift+click extends the selection", async () => {
  const t = createTerminal({ cols: 30, rows: 3 });
  await write(t, "0123456789");
  drag(t, 2, 0, 4, 0);
  assert.equal(t.getSelection(), "234");
  t.handleMouse(mouse("down", 7, 0, { shiftKey: true }));
  t.handleMouse(mouse("up", 7, 0, { shiftKey: true }));
  assert.equal(t.getSelection(), "234567");
  t.handleMouse(mouse("down", 0, 0, { shiftKey: true }));
  t.handleMouse(mouse("up", 0, 0, { shiftKey: true }));
  assert.equal(t.getSelection(), "01234567");
  t.dispose();
});

test("selection: scrollback is selectable and follows the lines as they scroll", async () => {
  const t = createTerminal({ cols: 10, rows: 3, scrollback: 100 });
  await write(t, Array.from({ length: 8 }, (_, i) => `row${i}`).join("\r\n"));
  t.scrollToTop();
  drag(t, 0, 0, 3, 1);
  assert.equal(t.getSelection(), "row0\nrow1");
  t.scrollToBottom();
  assert.equal(t.getSelection(), "row0\nrow1");
  // 新しい行でスクロールバックが増えても、同じ字を選んだまま
  await write(t, "\r\nrow8\r\nrow9");
  assert.equal(t.getSelection(), "row0\nrow1");
  t.dispose();
});

test("selection: lines dropped from the scrollback shrink the selection", async () => {
  const t = createTerminal({ cols: 10, rows: 2, scrollback: 3 });
  await write(t, Array.from({ length: 6 }, (_, i) => `r${i}`).join("\r\n"));
  // スクロールバックは r1 r2 r3、画面は r4 r5
  t.scrollToTop();
  drag(t, 0, 0, 1, 1); // r1 r2
  assert.equal(t.getSelection(), "r1\nr2");
  await write(t, "\r\nr6"); // r1 を捨てる
  assert.equal(t.getSelection(), "r2");
  await write(t, "\r\nr7"); // r2 も捨てる
  assert.equal(t.hasSelection(), false);
  t.dispose();
});

test("selection: selectAll and clearSelection, with change events", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  await write(t, "ab\r\ncd");
  let changes = 0;
  t.onSelectionChange(() => changes++);
  t.selectAll();
  assert.equal(t.getSelection(), "ab\ncd\n");
  assert.equal(changes, 1);
  t.selectAll();
  assert.equal(changes, 1);
  t.clearSelection();
  assert.equal(t.hasSelection(), false);
  assert.equal(changes, 2);
  t.dispose();
});

test("selection: cleared by resize, reset and a switch of screens", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  await write(t, "hello");
  drag(t, 0, 0, 3, 0);
  t.resize(12, 3);
  assert.equal(t.hasSelection(), false);
  drag(t, 0, 0, 3, 0);
  await write(t, "\x1b[?1049h");
  assert.equal(t.hasSelection(), false);
  await write(t, "\x1b[Halt");
  drag(t, 0, 0, 2, 0);
  assert.equal(t.getSelection(), "alt");
  await write(t, "\x1b[?1049l");
  assert.equal(t.hasSelection(), false);
  drag(t, 0, 0, 3, 0);
  t.reset();
  assert.equal(t.hasSelection(), false);
  t.dispose();
});

test("selection: cleared when the program erases the whole screen", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  await write(t, "hello");
  drag(t, 0, 0, 3, 0);
  let changes = 0;
  t.onSelectionChange(() => changes++);
  await write(t, "\x1b[H\x1b[2J\x1b[3J$ next");
  assert.equal(t.hasSelection(), false);
  assert.equal(changes, 1);
  t.dispose();
});

test("selection: resizing back to the old size does not bring the selection back", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  await write(t, "hello world, this wraps");
  let changes = 0;
  t.onSelectionChange(() => changes++);
  drag(t, 0, 0, 3, 0);
  assert.equal(changes, 1);
  t.resize(12, 3);
  assert.equal(t.hasSelection(), false);
  assert.equal(changes, 2);
  // 元の大きさに戻しても、選択は戻らず、知らせも出ない
  t.resize(10, 3);
  assert.equal(t.hasSelection(), false);
  assert.equal(t.getSelectionRange(), undefined);
  assert.equal(t.getSelection(), "");
  assert.equal(source(t).selectionSpan(0), undefined);
  assert.equal(changes, 2);
  await write(t, "!");
  assert.equal(t.hasSelection(), false);
  assert.equal(changes, 2);
  // 同じ大きさへの変更でも消える
  drag(t, 0, 0, 3, 0);
  assert.equal(changes, 3);
  t.resize(10, 3);
  assert.equal(t.hasSelection(), false);
  assert.equal(changes, 4);
  t.dispose();
});

test("selection: each Terminal keeps its own selection", async () => {
  const a = createTerminal({ cols: 10, rows: 2 });
  const b = createTerminal({ cols: 10, rows: 2, wordSeparator: " -" });
  await write(a, "foo-bar");
  await write(b, "foo-bar");
  a.handleMouse(mouse("down", 1, 0, { clickCount: 2 }));
  a.handleMouse(mouse("up", 1, 0, { clickCount: 2 }));
  assert.equal(a.getSelection(), "foo-bar");
  assert.equal(b.hasSelection(), false);
  b.handleMouse(mouse("down", 1, 0, { clickCount: 2 }));
  b.handleMouse(mouse("up", 1, 0, { clickCount: 2 }));
  assert.equal(b.getSelection(), "foo");
  a.clearSelection();
  assert.equal(b.getSelection(), "foo");
  a.dispose();
  // 捨てたあとに消しても、例外にならない
  a.clearSelection();
  b.dispose();
});

test("selection: wide characters", async () => {
  const t = createTerminal({ cols: 10, rows: 2 });
  await write(t, "あいう えお");
  t.handleMouse(mouse("down", 1, 0, { clickCount: 2 }));
  assert.equal(t.getSelection(), "あいう");
  t.dispose();
});

test("selection: copySelection puts the text in the clipboard data", async () => {
  const t = createTerminal({ cols: 20, rows: 2 });
  await write(t, "copy me");
  const got: [string, string][] = [];
  const data = { setData: (f: string, d: string) => void got.push([f, d]) };
  assert.equal(t.copySelection(data), false);
  assert.deepEqual(got, []);
  drag(t, 0, 0, 3, 0);
  assert.equal(t.copySelection(data), true);
  assert.deepEqual(got, [["text/plain", "copy"]]);
  t.dispose();
});

test("selection: the copy event is taken only while the focus is inside the terminal, in a shadow root too", () => {
  let onCopy = (_: object) => {};
  // Shadow DOM の中では、文書の activeElement は外側の要素になる
  const doc = {
    activeElement: {},
    addEventListener: (_: string, f: typeof onCopy) => (onCopy = f),
  };
  const textarea = {};
  const root = { activeElement: textarea as object | null };
  const el = {
    ownerDocument: doc,
    getRootNode: () => root,
    contains: (n: unknown) => n === textarea,
  };
  let copies = 0;
  bindCopy(el as unknown as HTMLElement, () => ++copies > 0);
  let prevented = 0;
  const event = { clipboardData: {}, preventDefault: () => prevented++ };
  onCopy(event);
  assert.deepEqual([copies, prevented], [1, 1]);
  for (const other of [{}, null]) {
    root.activeElement = other;
    onCopy(event);
  }
  assert.deepEqual([copies, prevented], [1, 1]);
});

test("selection: selectionSpan gives the columns to paint on each visible row", async () => {
  const t = createTerminal({ cols: 10, rows: 3 });
  await write(t, "one\r\ntwo\r\nthree");
  drag(t, 1, 0, 2, 2);
  assert.deepEqual(source(t).selectionSpan(0), [1, 10]);
  assert.deepEqual(source(t).selectionSpan(1), [0, 10]);
  assert.deepEqual(source(t).selectionSpan(2), [0, 3]);
  t.clearSelection();
  assert.equal(source(t).selectionSpan(0), undefined);
  t.dispose();
});

test("selection: selectionBackground is validated", () => {
  assert.throws(
    () => createTerminal({ theme: { selectionBackground: "red" } }),
    /selectionBackground/,
  );
  createTerminal({ theme: { selectionBackground: "#11223344" } }).dispose();
  createTerminal({ theme: { selectionBackground: "#abc" } }).dispose();
});

// ---- ポインターの形（OSC 22）

test("pointer shape: set, push, pop and query follow OSC 22", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  assert.equal(t.pointerShape(), undefined);
  await write(t, "\x1b]22;pointer\x1b\\");
  assert.equal(t.pointerShape(), "pointer");
  await write(t, "\x1b]22;>wait\x1b\\");
  assert.equal(t.pointerShape(), "wait");
  await write(t, "\x1b]22;<\x1b\\");
  assert.equal(t.pointerShape(), "pointer");
  await write(t, "\x1b]22;?__current__\x1b\\\x1b]22;?pointer,nope\x1b\\");
  assert.equal(box.out.join(""), "\x1b]22;pointer\x1b\\\x1b]22;1,0\x1b\\");
  await write(t, "\x1b]22;bogus\x1b\\");
  assert.equal(t.pointerShape(), "pointer");
  // マウスの報告が有効でも無効でも効く
  await write(t, "\x1b[?1000h\x1b]22;crosshair\x1b\\");
  assert.equal(t.mouseReporting(), true);
  assert.equal(t.pointerShape(), "crosshair");
  t.reset();
  assert.equal(t.pointerShape(), undefined);
  t.dispose();
});

// ---- kitty: マウスが窓から出たこと

test("mouse: leaving the window is reported with SGR pixels and 1003", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1003h\x1b[?1016h");
  t.handleMouse(mouse("leave", 0, 0));
  assert.deepEqual(box.out, ["\x1b[<163;0;0M"]);
  t.dispose();
});

test("mouse: leaving is not reported in other modes", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  t.handleMouse(mouse("leave", 0, 0));
  await write(t, "\x1b[?1003h\x1b[?1006h");
  t.handleMouse(mouse("leave", 0, 0));
  await write(t, "\x1b[?1000h\x1b[?1016h");
  t.handleMouse(mouse("leave", 0, 0));
  assert.deepEqual(box.out, []);
  t.dispose();
});

test("mouse: leaving while a button is held is not reported", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1003h\x1b[?1016h");
  t.handleMouse(mouse("down", 1, 1));
  box.out.length = 0;
  t.handleMouse(mouse("leave", 0, 0));
  assert.deepEqual(box.out, []);
  t.dispose();
});

// ---- 横のホイールと、一続きの動きの間の軸の固定

test("wheel: horizontal delta is reported as wheel left / right", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1000h\x1b[?1006h");
  assert.equal(t.handleWheel({ deltaX: -1, deltaY: 0, deltaMode: 1, col: 3, row: 2, time: 0 }), true);
  assert.equal(t.handleWheel({ deltaX: 2, deltaY: 0, deltaMode: 1, col: 3, row: 2, time: 1000 }), true);
  assert.equal(box.out.join(""), "\x1b[<66;4;3M" + "\x1b[<67;4;3M".repeat(2));
  t.dispose();
});

test("wheel: small horizontal pixel deltas add up by cell width", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1000h\x1b[?1006h");
  for (let i = 0; i < 3; i++) t.handleWheel({ deltaX: 0.3, deltaY: 0, deltaMode: 0, time: i });
  assert.deepEqual(box.out, []);
  t.handleWheel({ deltaX: 0.3, deltaY: 0, deltaMode: 0, time: 3 });
  assert.deepEqual(box.out, ["\x1b[<67;1;1M"]);
  t.dispose();
});

test("wheel: the axis stays fixed until a 150ms gap (a little of the other axis does not switch it)", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1000h\x1b[?1006h");
  // 横が大きい動き: 混ざった縦は捨てる
  t.handleWheel({ deltaX: 3, deltaY: 1, deltaMode: 1, time: 0 });
  t.handleWheel({ deltaX: 0, deltaY: 2, deltaMode: 1, time: 50 });
  // 縦が 2 倍ちょうどなので、切り替えの数に入らない（ここで数え直す）
  t.handleWheel({ deltaX: 1, deltaY: 2, deltaMode: 1, time: 100 });
  assert.equal(box.out.join(""), "\x1b[<67;1;1M".repeat(4));
  box.out.length = 0;
  // 149ms 空いただけなら、まだ同じ動き
  t.handleWheel({ deltaX: 0, deltaY: 3, deltaMode: 1, time: 249 });
  assert.deepEqual(box.out, []);
  // 150ms 空いたら終わり。縦がすぐ効き、混ざった横は捨てる
  t.handleWheel({ deltaX: 1, deltaY: 2, deltaMode: 1, time: 399 });
  assert.equal(box.out.join(""), "\x1b[<65;1;1M".repeat(2));
  box.out.length = 0;
  // 同じ大きさなら縦
  t.handleWheel({ deltaX: 2, deltaY: 2, deltaMode: 1, time: 1000 });
  assert.equal(box.out.join(""), "\x1b[<65;1;1M".repeat(2));
  t.dispose();
});

test("wheel: the axis switches when the other axis stays clearly larger", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1000h\x1b[?1006h");
  // 横の動き。そのあと間を空けずに縦へ。縦がはっきり大きい（2 倍より大きい）イベントが 3 回続くまで捨てる
  t.handleWheel({ deltaX: 4, deltaY: 0, deltaMode: 1, time: 0 });
  t.handleWheel({ deltaX: 1, deltaY: 3, deltaMode: 1, time: 10 });
  t.handleWheel({ deltaX: 1, deltaY: 3, deltaMode: 1, time: 20 });
  // 縦は捨てて、横の分（4 + 1 + 1）だけ出る
  assert.equal(box.out.join(""), "\x1b[<67;1;1M".repeat(6));
  box.out.length = 0;
  t.handleWheel({ deltaX: 0, deltaY: 3, deltaMode: 1, time: 30 });
  assert.equal(box.out.join(""), "\x1b[<65;1;1M".repeat(3));
  box.out.length = 0;
  // 切り替わったあとは、縦の動きの中の横は捨てる。縦から横へも同じ
  t.handleWheel({ deltaX: 1, deltaY: 3, deltaMode: 1, time: 40 });
  assert.equal(box.out.join(""), "\x1b[<65;1;1M".repeat(3));
  box.out.length = 0;
  for (let i = 0; i < 3; i++) t.handleWheel({ deltaX: 5, deltaY: 1, deltaMode: 1, time: 50 + i });
  // 最初の 2 回は横を捨てて縦の分（1 + 1）、3 回目で切り替わって横の 5
  assert.equal(box.out.join(""), "\x1b[<65;1;1M".repeat(2) + "\x1b[<67;1;1M".repeat(5));
  t.dispose();
});

test("wheel: the axis does not switch for a little of the other axis", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1000h\x1b[?1006h");
  // 縦の動きに横が混ざる。横が続けて 3 回はっきり大きくならない（2 倍ちょうども数えない）ので、切り替えない
  t.handleWheel({ deltaX: 0, deltaY: 3, deltaMode: 1, time: 0 });
  box.out.length = 0;
  const seq: Array<[number, number]> = [
    [4, 1],
    [4, 1],
    [1, 1],
    [4, 1],
    [4, 1],
    [2, 1],
    [4, 1],
    [4, 1],
    [1, 3],
  ];
  seq.forEach(([dx, dy], i) => t.handleWheel({ deltaX: dx, deltaY: dy, deltaMode: 1, time: 10 + i }));
  const lines = seq.reduce((n, [, dy]) => n + dy, 0);
  assert.equal(box.out.join(""), "\x1b[<65;1;1M".repeat(lines));
  t.dispose();
});

test("wheel: horizontal delta is ignored when the app does not listen", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  assert.equal(t.handleWheel({ deltaX: 3, deltaY: 0, deltaMode: 1, time: 0 }), false);
  // 縦が大きい動きの横は捨て、縦は今まで通り
  await write(t, "\x1b[?1049h");
  assert.equal(t.handleWheel({ deltaX: 3, deltaY: 1, deltaMode: 1, time: 1000 }), false);
  assert.equal(t.handleWheel({ deltaX: 1, deltaY: 2, deltaMode: 1, time: 2000 }), true);
  assert.deepEqual(box.out, ["\x1b[B\x1b[B"]);
  t.dispose();
});

test("wheel: a fraction carries over between gestures on the same axis", async () => {
  const t = createTerminal({ cols: 20, rows: 5 });
  const box = collect(t);
  await write(t, "\x1b[?1000h\x1b[?1006h");
  t.handleWheel({ deltaY: 0.6, deltaMode: 0, time: 0 });
  t.handleWheel({ deltaY: 0.6, deltaMode: 0, time: 1000 });
  assert.deepEqual(box.out, ["\x1b[<65;1;1M"]);
  t.dispose();
});
