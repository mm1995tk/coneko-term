import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { before, test } from "node:test";
import {
  createTerminal,
  init,
  keyEventFromDom,
  type KeyEvent,
  type KeyEventLike,
  type Terminal,
} from "../dist/index.js";
import {
  checkHostMove,
  compositionEnd,
  compositionStart,
  compositionUpdate,
  createComposition,
  createHostMoveWatcher,
  createKeyHandler,
  keyDown,
  keyInput,
  keyPress,
  keyUp,
  nudgeTextarea,
  placeCompositionElements,
  leaveComposition,
  resetKeys,
  type CompositionAnchor,
} from "../dist/input.js";
import { stateOf } from "../dist/terminal.js";
import { bindTextarea } from "../dist/terminal/textarea.js";

// DOM のキーボードイベントから PTY へ送るバイト列までの検査。イベントを `keyEventFromDom` でキー入力に直し、
// 本物の端末（WASM）の `Terminal.encodeKey` に通す。端末のモードとキー入力の組み合わせの表は
// test/key-report.test.ts（Rust の結合テストと同じ表）にある。

const dec = new TextDecoder();

/** 端末に `setup` を書き終えるまで待つ。 */
async function terminalWith(setup: string): Promise<Terminal> {
  const t = createTerminal({ cols: 20, rows: 5 });
  if (setup) await new Promise<void>((done) => t.write(setup, done));
  return t;
}

const setupOf = (app: boolean, flags: number) =>
  (app ? "\x1b[?1h" : "") + (flags ? `\x1b[>${flags}u` : "");

// [アプリケーションカーソルキーか][kitty のフラグ] の端末
const terms: Terminal[][] = [[], []];

before(async () => {
  await init(
    await readFile(
      new URL("../dist/wasm/coneko_term_wasm_bg.wasm", import.meta.url),
    ),
  );
  for (const app of [false, true]) {
    for (let flags = 0; flags < 32; flags++) {
      terms[Number(app)][flags] = await terminalWith(setupOf(app, flags));
    }
  }
});

/** キーボードイベントを、端末のモードに応じた文字列にする。何も送らなければ `undefined`。 */
function encode(
  e: KeyEventLike,
  o: {
    app?: boolean;
    isMac?: boolean;
    optMeta?: boolean;
    flags?: number;
    kind?: KeyEvent["kind"];
  } = {},
): string | undefined {
  const event = keyEventFromDom(e, o.kind ?? (e.repeat ? "repeat" : "press"), {
    isMac: o.isMac ?? false,
    macOptionIsMeta: o.optMeta ?? false,
  });
  if (!event) return undefined;
  const r = terms[Number(o.app ?? false)][o.flags ?? 0].encodeKey(event);
  assert.equal(r.form === "none", r.data.length === 0);
  return r.form === "none" ? undefined : dec.decode(r.data);
}

function ev(keyCode: number, extra: Partial<KeyEventLike> = {}): KeyEventLike {
  return {
    keyCode,
    key: "",
    code: "",
    shiftKey: false,
    altKey: false,
    ctrlKey: false,
    metaKey: false,
    ...extra,
  };
}

const ESC = "\x1b";
const key = (
  e: KeyEventLike,
  app = false,
  isMac = false,
  optMeta = false,
) => encode(e, { app, isMac, optMeta });

test("keys: Enter, Backspace, Tab, Esc", async () => {
  assert.equal(key(ev(13)), "\r");
  assert.equal(key(ev(13, { altKey: true })), ESC + "\r");
  assert.equal(key(ev(8)), "\x7f");
  assert.equal(key(ev(8, { ctrlKey: true })), "\b");
  assert.equal(key(ev(8, { altKey: true })), ESC + "\x7f");
  assert.equal(key(ev(9)), "\t");
  assert.equal(key(ev(9, { shiftKey: true })), ESC + "[Z");
  assert.equal(key(ev(27)), ESC);
  assert.equal(key(ev(27, { altKey: true })), ESC + ESC);
});

test("keys: arrows switch between CSI and SS3 with the cursor key mode", async () => {
  const codes: [number, string][] = [
    [38, "A"],
    [40, "B"],
    [39, "C"],
    [37, "D"],
  ];
  for (const [code, l] of codes) {
    assert.equal(key(ev(code)), `${ESC}[${l}`);
    assert.equal(key(ev(code), true), `${ESC}O${l}`);
    // 修飾キーつきは、モードに関係なく CSI 1;m X
    assert.equal(key(ev(code, { shiftKey: true }), true), `${ESC}[1;2${l}`);
    assert.equal(key(ev(code, { altKey: true })), `${ESC}[1;3${l}`);
    assert.equal(key(ev(code, { ctrlKey: true })), `${ESC}[1;5${l}`);
    assert.equal(
      key(ev(code, { shiftKey: true, ctrlKey: true })),
      `${ESC}[1;6${l}`,
    );
    assert.equal(key(ev(code, { metaKey: true })), undefined);
  }
});

test("keys: Home, End, Insert, Delete, PageUp, PageDown", async () => {
  assert.equal(key(ev(36)), `${ESC}[H`);
  assert.equal(key(ev(36), true), `${ESC}OH`);
  assert.equal(key(ev(36, { ctrlKey: true })), `${ESC}[1;5H`);
  assert.equal(key(ev(35)), `${ESC}[F`);
  assert.equal(key(ev(35), true), `${ESC}OF`);
  assert.equal(key(ev(35, { shiftKey: true })), `${ESC}[1;2F`);
  assert.equal(key(ev(45)), `${ESC}[2~`);
  assert.equal(key(ev(45, { shiftKey: true })), undefined);
  assert.equal(key(ev(45, { ctrlKey: true })), undefined);
  assert.equal(key(ev(46)), `${ESC}[3~`);
  assert.equal(key(ev(46, { altKey: true })), `${ESC}[3;3~`);
  assert.equal(key(ev(33)), `${ESC}[5~`);
  assert.equal(key(ev(34)), `${ESC}[6~`);
  assert.equal(key(ev(33, { ctrlKey: true })), `${ESC}[5;5~`);
  assert.equal(key(ev(34, { ctrlKey: true })), `${ESC}[6;5~`);
  // Shift+PageUp・PageDown は送らない（`KeyHandler` が表示位置を動かす）
  assert.equal(key(ev(33, { shiftKey: true })), undefined);
  assert.equal(key(ev(34, { shiftKey: true })), undefined);
});

test("keys: F1 to F12, with and without modifiers", async () => {
  const plain = [
    "OP", "OQ", "OR", "OS", "[15~", "[17~", "[18~", "[19~", "[20~", "[21~", "[23~", "[24~",
  ];
  plain.forEach((s, i) => assert.equal(key(ev(112 + i)), ESC + s));
  const shifted = [
    "[1;2P", "[1;2Q", "[1;2R", "[1;2S", "[15;2~", "[17;2~", "[18;2~", "[19;2~", "[20;2~", "[21;2~", "[23;2~", "[24;2~",
  ];
  shifted.forEach((s, i) =>
    assert.equal(key(ev(112 + i, { shiftKey: true })), ESC + s),
  );
  assert.equal(key(ev(112, { ctrlKey: true, altKey: true })), `${ESC}[1;7P`);
  assert.equal(key(ev(116, { ctrlKey: true })), `${ESC}[15;5~`);
});

test("keys: Ctrl + letter, Alt as an ESC prefix, plain characters", async () => {
  assert.equal(key(ev(65, { ctrlKey: true })), "\x01");
  assert.equal(key(ev(67, { ctrlKey: true })), "\x03");
  assert.equal(key(ev(90, { ctrlKey: true })), "\x1a");
  assert.equal(key(ev(32, { ctrlKey: true })), "\0");
  assert.equal(key(ev(51, { ctrlKey: true })), ESC);
  assert.equal(key(ev(52, { ctrlKey: true })), "\x1c");
  assert.equal(key(ev(53, { ctrlKey: true })), "\x1d");
  assert.equal(key(ev(54, { ctrlKey: true })), "\x1e");
  assert.equal(key(ev(55, { ctrlKey: true })), "\x1f");
  assert.equal(key(ev(56, { ctrlKey: true })), "\x7f");
  assert.equal(key(ev(219, { ctrlKey: true })), ESC);
  assert.equal(key(ev(220, { ctrlKey: true })), "\x1c");
  assert.equal(key(ev(221, { ctrlKey: true })), "\x1d");
  assert.equal(key(ev(50, { ctrlKey: true, shiftKey: true, key: "@" })), "\0");
  assert.equal(key(ev(189, { ctrlKey: true, shiftKey: true, key: "_" })), "\x1f");
  assert.equal(key(ev(65, { altKey: true })), ESC + "a");
  assert.equal(key(ev(65, { altKey: true, shiftKey: true })), ESC + "A");
  assert.equal(key(ev(65, { altKey: true, ctrlKey: true })), ESC + "\x01");
  assert.equal(key(ev(32, { altKey: true })), ESC + " ");
  assert.equal(key(ev(49, { altKey: true })), ESC + "1");
  assert.equal(key(ev(49, { altKey: true, shiftKey: true })), ESC + "!");
  assert.equal(key(ev(190, { altKey: true })), ESC + ".");
  assert.equal(key(ev(65, { key: "a" })), "a");
  assert.equal(key(ev(65, { key: "A", shiftKey: true })), "A");
  assert.equal(key(ev(49, { key: "1" })), "1");
  // 1 字にならないキー（NumLock など）は送らない
  assert.equal(key(ev(144, { key: "NumLock" })), undefined);
  assert.equal(key(ev(16, { key: "Shift", shiftKey: true })), undefined);
});

test("keys: on macOS, Option types a character unless macOptionIsMeta; Cmd is not sent", async () => {
  // 既定: Option は字を打つキー。ESC の前置きにしない
  assert.equal(key(ev(65, { altKey: true }), false, true, false), undefined);
  // macOptionIsMeta: ESC の前置き
  assert.equal(key(ev(65, { altKey: true }), false, true, true), ESC + "a");
  assert.equal(key(ev(65, { metaKey: true, key: "a" }), false, true), undefined);
  assert.equal(key(ev(67, { metaKey: true, key: "c" }), false, true), undefined);
  assert.equal(key(ev(37, { metaKey: true }), false, true), undefined);
  // Alt+N などの dead key は、キー入力にしない（`KeyHandler` が既定の動きだけ止める）
  assert.equal(
    keyEventFromDom(ev(229, { altKey: true, key: "Dead", code: "KeyN" }), "press", {
      isMac: false,
      macOptionIsMeta: false,
    }),
    undefined,
  );
});

test("keys: iOS arrows are the same keys as the other arrows, without modifiers", async () => {
  const up = ev(0, { key: "UIKeyInputUpArrow" });
  assert.equal(key(up), `${ESC}[A`);
  assert.equal(key(ev(0, { key: "UIKeyInputLeftArrow" }), true), `${ESC}OD`);
  assert.equal(key({ ...up, shiftKey: true }), `${ESC}[A`);
  // kitty のフラグがあれば、ほかの矢印と同じく、フラグ 8 で `CSI A`、フラグ 2 で繰り返しと解放を送る
  assert.equal(encode(up, { app: true, flags: 8 }), `${ESC}[A`);
  assert.equal(encode(up, { app: true, flags: 2 }), `${ESC}OA`);
  assert.equal(encode({ ...up, repeat: true }, { flags: 2 }), `${ESC}[1;1:2A`);
  assert.equal(encode(up, { flags: 2, kind: "release" }), `${ESC}[1;1:3A`);
});

// ---- US 配列でない配列（Windows の Chrome が出す keyCode・key・code） ----

test("keys: symbols of non-US layouts keep their character with Alt; Control alone sends nothing", async () => {
  const alt = (keyCode: number, k: string, code: string) => key(ev(keyCode, { key: k, code, altKey: true }));
  const ctrl = (keyCode: number, k: string, code: string) => key(ev(keyCode, { key: k, code, ctrlKey: true }));
  // ドイツ語配列の `#`・`+`
  assert.equal(alt(191, "#", "Backslash"), `${ESC}#`);
  assert.equal(ctrl(191, "#", "Backslash"), undefined);
  assert.equal(alt(187, "+", "BracketRight"), `${ESC}+`);
  assert.equal(ctrl(187, "+", "BracketRight"), undefined);
  // 日本語（JIS）配列の `@`・`:`・`[`
  assert.equal(alt(192, "@", "BracketLeft"), `${ESC}@`);
  assert.equal(ctrl(192, "@", "BracketLeft"), undefined);
  assert.equal(alt(186, ":", "Quote"), `${ESC}:`);
  assert.equal(ctrl(186, ":", "Quote"), undefined);
  assert.equal(ctrl(219, "[", "BracketRight"), ESC);
  // AZERTY の `)`・`!`・`,` と、数字の段の `&`（数字の段は US 配列の数字で決める）
  assert.equal(alt(219, ")", "Minus"), `${ESC})`);
  assert.equal(ctrl(219, ")", "Minus"), undefined);
  assert.equal(alt(223, "!", "Slash"), `${ESC}!`);
  assert.equal(alt(188, ",", "KeyM"), `${ESC},`);
  assert.equal(ctrl(188, ",", "KeyM"), undefined);
  assert.equal(alt(49, "&", "Digit1"), `${ESC}1`);
  assert.equal(ctrl(49, "&", "Digit1"), undefined);
  // Shift つきは、Shift を押して出た字（ドイツ語配列の Shift+# は `'`、Shift+, は `;`、Shift+- は `_`）
  const shifted = (keyCode: number, k: string, code: string, mods: Partial<KeyEventLike>) =>
    key(ev(keyCode, { key: k, code, shiftKey: true, ...mods }));
  assert.equal(shifted(191, "'", "Backslash", { altKey: true }), `${ESC}'`);
  assert.equal(shifted(188, ";", "Comma", { altKey: true }), `${ESC};`);
  assert.equal(shifted(189, "_", "Slash", { ctrlKey: true }), "\x1f");
});

test("keys: non-ASCII letters of Latin layouts are sent after ESC with Alt; Control alone sends nothing", async () => {
  // ドイツ語配列の `ü`・`ö`・`ß`、スウェーデン語配列の `å`
  for (const [keyCode, k, code] of [
    [186, "ü", "BracketLeft"],
    [192, "ö", "Semicolon"],
    [219, "ß", "Minus"],
    [221, "å", "BracketLeft"],
  ] as const) {
    assert.equal(key(ev(keyCode, { key: k, code, ctrlKey: true })), undefined, k);
    assert.equal(key(ev(keyCode, { key: k, code, altKey: true })), ESC + k, k);
    assert.equal(key(ev(keyCode, { key: k, code })), k, k);
  }
  assert.equal(key(ev(186, { key: "Ü", code: "BracketLeft", altKey: true, shiftKey: true })), `${ESC}Ü`);
  // ラテン文字でない配列（ロシア語配列の `с`・`х`）は、US 配列の同じ位置の字で決める
  assert.equal(key(ev(67, { key: "с", code: "KeyC", ctrlKey: true })), "\x03");
  assert.equal(key(ev(67, { key: "с", code: "KeyC", altKey: true })), `${ESC}c`);
  assert.equal(key(ev(219, { key: "х", code: "BracketLeft", ctrlKey: true })), ESC);
});

test("keyEventFromDom reads media keys, Hyper and Super", async () => {
  const platform = { isMac: false, macOptionIsMeta: false };
  const read = (e: KeyEventLike) => {
    const event = keyEventFromDom(e, "press", platform);
    return event && [event.key, event.modifiers];
  };
  assert.deepEqual(read(ev(179, { key: "MediaPlayPause", code: "MediaPlayPause" })), [
    { type: "media", key: "playPause" },
    0,
  ]);
  assert.deepEqual(read(ev(174, { key: "AudioVolumeDown", code: "VolumeDown" })), [
    { type: "media", key: "lowerVolume" },
    0,
  ]);
  // Caps Lock の位置を Hyper にした配列
  assert.deepEqual(read(ev(20, { key: "Hyper", code: "CapsLock" })), [
    { type: "modifier", key: "leftHyper" },
    0,
  ]);
  assert.deepEqual(read(ev(92, { key: "Hyper", code: "MetaRight" })), [
    { type: "modifier", key: "rightHyper" },
    0,
  ]);
  const held = (held: string) => ({
    ...ev(65, { key: "a", code: "KeyA" }),
    getModifierState: (name: string) => name === held,
  });
  assert.deepEqual(read(held("Hyper")), [{ type: "char", char: "a" }, 16]);
  assert.deepEqual(read(held("Super")), [{ type: "char", char: "a" }, 8]);
});

test("KeyHandler does not type a letter pressed with Hyper or Super", async () => {
  for (const held of ["Hyper", "Super"]) {
    const h = await makeHandler();
    const e = {
      ...domEvent(65, { key: "a", code: "KeyA" }),
      getModifierState: (name: string) => name === held,
    };
    keyDown(h.handler, e);
    keyPress(h.handler, { ...e, charCode: 97 });
    assert.deepEqual(h.sent, [], held);
  }
});

test("keyEventFromDom puts Caps Lock and Num Lock into the modifiers", async () => {
  const locked = {
    ...ev(65, { key: "A", code: "KeyA", ctrlKey: true }),
    getModifierState: (name: string) => name === "CapsLock" || name === "NumLock",
  };
  const event = keyEventFromDom(locked, "press", { isMac: false, macOptionIsMeta: false });
  assert.deepEqual(event, {
    key: { type: "char", char: "a" },
    kind: "press",
    modifiers: 4 + 64 + 128,
    shifted: undefined,
    baseLayout: undefined,
    text: "A",
  });
  assert.equal(kkey(locked, 1), `${ESC}[97;5u`);
  assert.equal(kkey({ ...locked, ctrlKey: false }, 8), `${ESC}[97;193u`);
});

// ---- KeyHandler と CompositionHelper（DOM の代わりに偽物を使う）

async function makeHandler(opts: { isMac?: boolean; isWindows?: boolean; macOptionIsMeta?: boolean; app?: boolean; flags?: number; anchor?: () => CompositionAnchor | undefined } = {}) {
  // 本物の端末につなぐ。送ったものは `Terminal.input` から出口（`take_output`）を通って `onData` に出るので、
  // `sent` の 1 つの要素が `onData` の 1 回の呼び出しになる（回数と順序を見られる）
  const term = await terminalWith(setupOf(opts.app ?? false, opts.flags ?? 0));
  const sent: string[] = [];
  term.onData((d) => sent.push(dec.decode(d)));
  const send = (d: string | Uint8Array) => {
    if (d.length > 0) term.input(d);
  };
  const pages: number[] = [];
  const timers: (() => void)[] = [];
  const textarea = Object.assign(new EventTarget(), {
    value: "",
    style: {} as Record<string, string> as never,
  });
  const viewStyle = {} as Record<string, string>;
  const view = {
    textContent: "" as string | null,
    style: viewStyle as never,
    shown: false,
    getBoundingClientRect: () => ({ width: 30, height: 20 }),
    show() {
      this.shown = true;
    },
    hide() {
      this.shown = false;
    },
  };
  const composition = createComposition(
    textarea,
    view,
    send,
    opts.anchor ?? (() => ({ left: 16, top: 40, cellWidth: 9, cellHeight: 20 })),
    () => ({ family: "monospace", size: 15 }),
    (f) => timers.push(f),
  );
  const handler = createKeyHandler(
    {
      send,
      encodeKey: (event) => term.encodeKey(event),
      keyboardFlags: () => term.keyboardFlags(),
      scrollPages: (n) => pages.push(n),
      scrollToBottom: () => {},
      isMac: opts.isMac ?? false,
      isWindows: opts.isWindows ?? false,
      macOptionIsMeta: opts.macOptionIsMeta ?? false,
      customKeyHandler: () => undefined,
    },
    textarea,
    composition,
  );
  const run = () => {
    while (timers.length) timers.shift()!();
  };
  return { handler, composition, sent, pages, textarea, view, run, term };
}

function domEvent(keyCode: number, extra: Partial<KeyEventLike> = {}) {
  const e = {
    ...ev(keyCode, extra),
    prevented: false,
    preventDefault() {
      this.prevented = true;
    },
    stopPropagation() {},
  };
  return e;
}

test("KeyHandler sends the key and cancels the event; Shift+PageUp scrolls", async () => {
  const h = await makeHandler();
  const e = domEvent(13);
  keyDown(h.handler, e);
  assert.deepEqual(h.sent, ["\r"]);
  assert.equal(e.prevented, true);
  keyDown(h.handler, domEvent(65, { key: "a" }));
  assert.deepEqual(h.sent, ["\r", "a"]);
  keyDown(h.handler, domEvent(33, { shiftKey: true }));
  assert.deepEqual(h.pages, [-1]);
  assert.equal(h.sent.length, 2);
});

test("KeyHandler.keyPress does not cancel Cmd keys (macOS menu shortcuts) but cancels plain letters", async () => {
  const h = await makeHandler({ isMac: true });
  const cmdV = {
    ...domEvent(86, { key: "v", code: "KeyV", metaKey: true }),
    charCode: 118,
  };
  assert.equal(keyPress(h.handler, cmdV), false);
  assert.equal(cmdV.prevented, false);
  assert.deepEqual(h.sent, []);
  const a = { ...domEvent(97, { key: "a", code: "KeyA" }), charCode: 97 };
  assert.equal(keyPress(h.handler, a), true);
  assert.equal(a.prevented, true);
  assert.deepEqual(h.sent, ["a"]);
});

test("KeyHandler.keyPress cancels and sends a third-level shift key (macOS Option+a)", async () => {
  const h = await makeHandler({ isMac: true });
  const opt = {
    ...domEvent(229, { key: "å", code: "KeyA", altKey: true }),
    type: "keypress",
    charCode: 229,
  };
  assert.equal(keyPress(h.handler, opt), true);
  assert.equal(opt.prevented, true);
  assert.deepEqual(h.sent, ["å"]);
});

test("KeyHandler leaves capital letters to keypress, and Cmd keys to the app", async () => {
  const h = await makeHandler({ isMac: true });
  keyDown(h.handler, domEvent(65, { key: "A", shiftKey: true }));
  assert.deepEqual(h.sent, []);
  keyPress(h.handler, { ...domEvent(65, { key: "A" }), charCode: 65 });
  assert.deepEqual(h.sent, ["A"]);
  const cmdC = domEvent(67, { key: "c", metaKey: true });
  assert.equal(keyDown(h.handler, cmdC), true);
  assert.equal(cmdC.prevented, false);
  assert.deepEqual(h.sent, ["A"]);
  keyUp(h.handler, domEvent(65));
  // Option は字を打つキー。keydown では送らず、字は input で来る
  const opt = domEvent(65, { key: "å", altKey: true });
  keyDown(h.handler, opt);
  assert.deepEqual(h.sent, ["A"]);
  keyInput(h.handler, {
    data: "å",
    inputType: "insertText",
    composed: false,
    preventDefault() {},
    stopPropagation() {},
  });
  assert.deepEqual(h.sent, ["A", "å"]);
});

test("composition: nothing is sent while converting, the confirmed text is sent once", async () => {
  const h = await makeHandler();
  compositionStart(h.composition);
  assert.equal(h.view.shown, true);
  // 変換中のキー（keyCode 229）は何も送らない
  assert.equal(keyDown(h.handler, domEvent(229, { key: "Process" })), false);
  h.textarea.value = "に";
  compositionUpdate(h.composition, "に");
  assert.equal(h.view.textContent, "に");
  assert.equal(h.view.style["left"], "16px");
  assert.equal(h.view.style["top"], "40px");
  assert.equal(h.textarea.style["left"], "16px");
  assert.equal(h.textarea.style["width"], "30px");
  h.run();
  keyDown(h.handler, domEvent(229, { key: "Process" }));
  h.textarea.value = "日本語";
  compositionUpdate(h.composition, "日本語");
  h.run();
  assert.deepEqual(h.sent, []);
  compositionEnd(h.composition);
  assert.equal(h.view.shown, false);
  assert.deepEqual(h.sent, []);
  h.run();
  assert.deepEqual(h.sent, ["日本語"]);
  assert.equal(h.composition.composing, false);
});

test("composition: Enter while converting confirms the text first", async () => {
  const h = await makeHandler();
  compositionStart(h.composition);
  h.textarea.value = "かな";
  compositionUpdate(h.composition, "かな");
  h.run();
  keyDown(h.handler, domEvent(13));
  // 確定した字が先、Enter が後
  assert.deepEqual(h.sent, ["かな", "\r"]);
  h.run();
  assert.deepEqual(h.sent, ["かな", "\r"]);
  // `textarea` を空にしないキーで確定しても、あとから来る compositionend で二重に送らない
  h.sent.length = 0;
  compositionStart(h.composition);
  h.textarea.value = "かな";
  compositionUpdate(h.composition, "かな");
  h.run();
  keyDown(h.handler, domEvent(27));
  compositionEnd(h.composition);
  h.run();
  assert.deepEqual(h.sent, ["かな", ESC]);
});

test("composition: text being converted when the focus leaves is sent once, before the focus report", async () => {
  /** 変換中の字がある所から始めて、`steps` の順にイベントを起こす。 */
  const leave = async (...steps: ("end" | "cancel" | "blur" | "focus" | "timers")[]) => {
    const h = await makeHandler();
    await new Promise<void>((done) => h.term.write(`${ESC}[?1004h`, done));
    const unbind = bindTextarea(
      h.textarea as unknown as HTMLTextAreaElement,
      new EventTarget() as HTMLElement,
      h.handler,
      h.composition,
      {
        checkMove() {},
        keyPressed() {},
        paste() {},
        setFocused: (focused) => h.term.setFocused(focused),
      },
    );
    const fire = (type: string) => h.textarea.dispatchEvent(new Event(type));
    h.textarea.value = "前";
    fire("compositionstart");
    h.textarea.value = "前にほんご";
    fire("compositionupdate");
    h.run();
    for (const step of steps) {
      if (step === "timers") h.run();
      else if (step === "end") fire("compositionend");
      else if (step === "cancel") {
        // 値が変わる前に compositionend が来る
        fire("compositionend");
        h.textarea.value = "前";
      } else fire(step);
    }
    h.run();
    unbind();
    return [h.sent, h.textarea.value];
  };
  const [OUT, IN] = [`${ESC}[O`, `${ESC}[I`];
  assert.deepEqual(await leave("end", "blur"), [["にほんご", OUT], ""]);
  assert.deepEqual(await leave("blur", "end"), [["にほんご", OUT], ""]);
  assert.deepEqual(await leave("cancel", "blur"), [[OUT], ""]);
  assert.deepEqual(await leave("blur", "cancel"), [[OUT], ""]);
  // すぐに戻っても、失った・得たの順に報告する
  assert.deepEqual((await leave("end", "blur", "focus"))[0], ["にほんご", OUT, IN]);
  // フォーカスを失っても変換が続くなら、確定したときに送る
  assert.deepEqual((await leave("blur", "timers", "end"))[0], [OUT, "にほんご"]);
});

test("Terminal.paste keeps the text that is being converted or not read yet", async () => {
  const h = await makeHandler();
  stateOf(h.term).composition = h.composition;
  compositionStart(h.composition);
  h.textarea.value = "かな";
  compositionUpdate(h.composition, "かな");
  h.term.paste("x");
  compositionEnd(h.composition);
  h.term.paste("y");
  h.run();
  assert.deepEqual(h.sent, ["x", "y", "かな"]);
  h.term.paste("z");
  assert.equal(h.textarea.value, "");
});

test("composition: a Cmd key while converting confirms the text, then is left to the app", async () => {
  const h = await makeHandler({ isMac: true });
  compositionStart(h.composition);
  h.textarea.value = "かな";
  compositionUpdate(h.composition, "かな");
  h.run();
  const e = domEvent(67, { key: "c", metaKey: true });
  assert.equal(keyDown(h.handler, e), true);
  assert.deepEqual(h.sent, ["かな"]);
  assert.equal(e.prevented, false);
});

// ---- kitty keyboard protocol: フラグ 1（disambiguate escape codes） ----

const kkey = (e: KeyEventLike, flags = 1, isMac = false, optMeta = false) =>
  encode(e, { flags, isMac, optMeta });

test("kitty flag 1: Esc and modified Esc", async () => {
  assert.equal(kkey(ev(27)), `${ESC}[27u`);
  assert.equal(kkey(ev(27, { shiftKey: true })), `${ESC}[27;2u`);
  assert.equal(kkey(ev(27, { altKey: true })), `${ESC}[27;3u`);
});

test("kitty flag 1: Ctrl/Alt/Super with text keys use the unshifted code", async () => {
  assert.equal(kkey(ev(65, { ctrlKey: true })), `${ESC}[97;5u`); // Ctrl+A
  assert.equal(kkey(ev(65, { altKey: true })), `${ESC}[97;3u`);
  assert.equal(kkey(ev(65, { altKey: true, shiftKey: true })), `${ESC}[97;4u`);
  assert.equal(kkey(ev(65, { ctrlKey: true, altKey: true })), `${ESC}[97;7u`);
  assert.equal(kkey(ev(65, { metaKey: true })), `${ESC}[97;9u`);
  assert.equal(kkey(ev(32, { ctrlKey: true })), `${ESC}[32;5u`);
  assert.equal(kkey(ev(49, { ctrlKey: true })), `${ESC}[49;5u`); // Ctrl+1
  assert.equal(kkey(ev(49, { altKey: true, shiftKey: true })), `${ESC}[49;4u`); // Alt+Shift+1
  assert.equal(kkey(ev(219, { ctrlKey: true })), `${ESC}[91;5u`); // Ctrl+[
});

test("kitty flag 1: plain and Shift-only text keys stay text", async () => {
  assert.equal(kkey(ev(65, { key: "a" })), "a");
  assert.equal(kkey(ev(65, { key: "A", shiftKey: true })), "A");
  assert.equal(kkey(ev(32, { key: " " })), kkey(ev(32, { key: " " }), 0));
});

test("kitty flag 1: Enter, Tab, Backspace stay legacy unless modified", async () => {
  assert.equal(kkey(ev(13)), "\r");
  assert.equal(kkey(ev(9)), "\t");
  assert.equal(kkey(ev(8)), "\x7f");
  assert.equal(kkey(ev(13, { ctrlKey: true })), `${ESC}[13;5u`);
  assert.equal(kkey(ev(13, { altKey: true })), `${ESC}[13;3u`);
  assert.equal(kkey(ev(9, { shiftKey: true })), `${ESC}[9;2u`);
  assert.equal(kkey(ev(8, { ctrlKey: true })), `${ESC}[127;5u`);
});

test("kitty flag 1: F3 avoids CSI R; other functional keys are unchanged", async () => {
  assert.equal(kkey(ev(114)), `${ESC}[13~`);
  assert.equal(kkey(ev(114, { shiftKey: true })), `${ESC}[13;2~`);
  for (const k of [ev(37), ev(38, { ctrlKey: true }), ev(36), ev(46), ev(112), ev(115), ev(116), ev(45)]) {
    assert.equal(kkey(k), kkey(k, 0));
  }
});

test("kitty flag 1: macOS Option without macOptionIsMeta stays a text key", async () => {
  assert.equal(kkey(ev(65, { altKey: true }), 1, true, false), undefined);
  assert.equal(kkey(ev(65, { altKey: true }), 1, true, true), `${ESC}[97;3u`);
});

test("kitty flag 1: macOptionIsMeta sends the pressed key's US-layout letter with Alt, not the Option character", async () => {
  // Ctrl+Option+D（ev.key は ∂）
  assert.equal(kkey(ev(68, { ctrlKey: true, altKey: true, key: "∂", code: "KeyD" }), 1, true, true), `${ESC}[100;7u`);
  // Option+B（ev.key は ∫）
  assert.equal(kkey(ev(66, { altKey: true, key: "∫", code: "KeyB" }), 1, true, true), `${ESC}[98;3u`);
  // Option+Shift+B（ev.key は ı）。Shift は修飾に残る
  assert.equal(kkey(ev(66, { altKey: true, shiftKey: true, key: "ı", code: "KeyB" }), 1, true, true), `${ESC}[98;4u`);
  // dead key（Option+E）
  assert.equal(kkey(ev(229, { altKey: true, key: "Dead", code: "KeyE" }), 1, true, true), `${ESC}[101;3u`);
  // 数字
  assert.equal(kkey(ev(49, { altKey: true, key: "¡", code: "Digit1" }), 1, true, true), `${ESC}[49;3u`);
  // macOptionIsMeta が false のとき: Option だけは字を打つキー。Ctrl つきは今までどおり ev.key の字
  assert.equal(kkey(ev(66, { altKey: true, key: "∫", code: "KeyB" }), 1, true, false), undefined);
  assert.equal(kkey(ev(68, { ctrlKey: true, altKey: true, key: "∂", code: "KeyD" }), 1, true, false), `${ESC}[8706;7u`);
  // macOS 以外の Alt は今までどおり
  assert.equal(kkey(ev(66, { altKey: true, key: "b", code: "KeyB" }), 1, false, true), `${ESC}[98;3u`);
});

test("kitty flag 4/8: macOptionIsMeta Option letter keeps the alternate keys of the US layout", async () => {
  assert.equal(kkey(ev(66, { altKey: true, key: "∫", code: "KeyB" }), 1 | 4 | 8, true, true), `${ESC}[98;3u`);
  assert.equal(kkey(ev(66, { altKey: true, shiftKey: true, key: "ı", code: "KeyB" }), 1 | 4 | 8, true, true), `${ESC}[98:66;4u`);
});

test("kitty flag 1/4: macOptionIsMeta letters follow the layout (Dvorak), the US letter is the base layout key", async () => {
  // Dvorak で `e` のキー（code は KeyD、keyCode は 69）
  const dv = { altKey: true, key: "´", code: "KeyD" };
  assert.equal(kkey(ev(69, dv), 1, true, true), `${ESC}[101;3u`);
  assert.equal(kkey(ev(69, dv), 1 | 4, true, true), `${ESC}[101::100;3u`);
});

test("flag 0 leaves the legacy bytes unchanged", async () => {
  assert.equal(kkey(ev(27), 0), ESC);
  assert.equal(kkey(ev(65, { ctrlKey: true }), 0), "\x01");
  assert.equal(kkey(ev(114), 0), `${ESC}OR`);
  // 対応していないフラグだけが立っていても変わらない
  assert.equal(kkey(ev(27), 2), ESC);
});

test("KeyHandler sends the kitty form when the terminal's flag is 1", async () => {
  const h = await makeHandler({ flags: 1 });
  keyDown(h.handler, domEvent(27));
  keyDown(h.handler, domEvent(65, { ctrlKey: true }));
  assert.deepEqual(h.sent, [`${ESC}[27u`, `${ESC}[97;5u`]);
});

// ---- kitty keyboard protocol: フラグ 2・4・8・16 ----
// 期待値は仕様（https://sw.kovidgoyal.net/kitty/keyboard-protocol/ ）の形。
// フラグ: 1 disambiguate、2 event types、4 alternate keys、8 all keys、16 text

const F1 = 1;
const F2 = 2;
const F4 = 4;
const F8 = 8;
const F16 = 16;
const PRESS = 1;
const REPEAT = 2;
const RELEASE = 3;

const ek = (
  e: KeyEventLike,
  flags: number,
  type: 1 | 2 | 3 = PRESS,
  app = false,
) => encode(e, { flags, app, kind: (["press", "repeat", "release"] as const)[type - 1] });

// ブラウザーが出す形のイベント（key・code つき）
const letter = (ch: string, extra: Partial<KeyEventLike> = {}) =>
  ev(ch.toUpperCase().charCodeAt(0), {
    key: extra.shiftKey ? ch.toUpperCase() : ch,
    code: `Key${ch.toUpperCase()}`,
    ...extra,
  });
const ENTER = ev(13, { key: "Enter", code: "Enter" });
const TAB = ev(9, { key: "Tab", code: "Tab" });
const BACKSPACE = ev(8, { key: "Backspace", code: "Backspace" });
const ESCAPE = ev(27, { key: "Escape", code: "Escape" });
const UP = ev(38, { key: "ArrowUp", code: "ArrowUp" });
const SHIFT_L = ev(16, { key: "Shift", code: "ShiftLeft", shiftKey: true });

test("kitty flag 2: event types on keys that are already escape codes", async () => {
  // 押す・繰り返し・離す。押すは `1` を省く
  assert.equal(ek(UP, F2, PRESS), `${ESC}[A`);
  assert.equal(ek(UP, F2, REPEAT), `${ESC}[1;1:2A`);
  assert.equal(ek(UP, F2, RELEASE), `${ESC}[1;1:3A`);
  assert.equal(ek({ ...UP, ctrlKey: true }, F2, RELEASE), `${ESC}[1;5:3A`);
  assert.equal(ek(ev(46, { key: "Delete", code: "Delete" }), F2, REPEAT), `${ESC}[3;1:2~`);
  assert.equal(ek(ev(112, { key: "F1", code: "F1" }), F2, RELEASE), `${ESC}[1;1:3P`);
  assert.equal(ek(ev(116, { key: "F5", code: "F5" }, ), F2, RELEASE), `${ESC}[15;1:3~`);
  assert.equal(ek(ev(114, { key: "F3", code: "F3" }), F2, REPEAT), `${ESC}[13;1:2~`);
  // 押すは、フラグ 8 が無ければ今までの送り方のまま（SS3 も使う）
  assert.equal(ek(ev(112), F2, PRESS), `${ESC}OP`);
  assert.equal(ek(UP, F2, PRESS, true), `${ESC}OA`);
  // フラグ 1 のときの Esc・Ctrl+字は、繰り返し・離すも `CSI u`
  assert.equal(ek(ESCAPE, F1 | F2, REPEAT), `${ESC}[27;1:2u`);
  assert.equal(ek(ESCAPE, F1 | F2, RELEASE), `${ESC}[27;1:3u`);
  assert.equal(ek(letter("a", { ctrlKey: true }), F1 | F2, RELEASE), `${ESC}[97;5:3u`);
  assert.equal(ek(letter("a", { ctrlKey: true }), F1 | F2, REPEAT), `${ESC}[97;5:2u`);
});

test("kitty flag 2: text keys are released as escape codes; Enter, Tab and Backspace are not released without flag 8", async () => {
  assert.equal(ek(letter("a"), F2, PRESS), "a");
  assert.equal(ek(letter("a"), F2, REPEAT), "a");
  // 字のキーの解放は、押したときに字のまま送っていても `CSI` の形（kitty と同じ）
  assert.equal(ek(letter("a"), F2, RELEASE), `${ESC}[97;1:3u`);
  assert.equal(ek(letter("a", { shiftKey: true }), F1 | F2, RELEASE), `${ESC}[97;2:3u`);
  // 修飾キーを先に離した字のキー（押下は `CSI 97 ; 9 u`）も、解放を送る
  assert.equal(ek(letter("a", { metaKey: true }), F1 | F2, PRESS), `${ESC}[97;9u`);
  assert.equal(ek(letter("a"), F1 | F2, RELEASE), `${ESC}[97;1:3u`);
  for (const k of [ENTER, TAB, BACKSPACE]) {
    assert.equal(ek(k, F1 | F2, RELEASE), undefined);
    assert.equal(ek({ ...k, ctrlKey: true }, F1 | F2, RELEASE), undefined);
  }
  assert.equal(ek(ENTER, F1 | F2, REPEAT), "\r");
  // 修飾キーだけは、フラグ 8 が無ければ何も送らない
  assert.equal(ek(SHIFT_L, F1 | F2, PRESS), undefined);
  assert.equal(ek(SHIFT_L, F1 | F2, RELEASE), undefined);
  // フラグ 2 が無いと、離すは何も送らず、繰り返しは押すと同じ
  assert.equal(ek(UP, F1, RELEASE), undefined);
  assert.equal(ek(UP, 0, REPEAT), `${ESC}[A`);
});

test("kitty flag 2: keys the terminal keeps for itself are not reported", async () => {
  const shiftPageUp = ev(33, { key: "PageUp", code: "PageUp", shiftKey: true });
  assert.equal(ek(shiftPageUp, F2, RELEASE), undefined);
  assert.equal(ek(shiftPageUp, F2, REPEAT), undefined);
  assert.equal(ek(ev(45, { ctrlKey: true, code: "Insert" }), F2, RELEASE), undefined);
  assert.equal(ek({ ...UP, metaKey: true }, F2, RELEASE), undefined);
});

test("kitty flag 8: every key is an escape code", async () => {
  assert.equal(ek(letter("a"), F8), `${ESC}[97u`);
  assert.equal(ek(letter("a", { shiftKey: true }), F8), `${ESC}[97;2u`);
  assert.equal(ek(letter("a", { ctrlKey: true }), F8), `${ESC}[97;5u`);
  assert.equal(ek(ev(32, { key: " ", code: "Space" }), F8), `${ESC}[32u`);
  assert.equal(ek(ev(49, { key: "1", code: "Digit1" }), F8), `${ESC}[49u`);
  assert.equal(ek(ev(49, { key: "!", code: "Digit1", shiftKey: true }), F8), `${ESC}[49;2u`);
  assert.equal(ek(ENTER, F8), `${ESC}[13u`);
  assert.equal(ek(TAB, F8), `${ESC}[9u`);
  assert.equal(ek({ ...TAB, shiftKey: true }, F8), `${ESC}[9;2u`);
  assert.equal(ek(BACKSPACE, F8), `${ESC}[127u`);
  assert.equal(ek(ESCAPE, F8), `${ESC}[27u`);
  // CapsLock は、押した字ではなくキーそのもの
  assert.equal(ek(letter("a", { key: "A" }), F8), `${ESC}[97u`);
  // 機能キーは今までの終端。アプリケーションカーソルキーでも `CSI`、F1〜F4 も `CSI`
  assert.equal(ek(UP, F8, PRESS, true), `${ESC}[A`);
  assert.equal(ek({ ...UP, shiftKey: true }, F8), `${ESC}[1;2A`);
  assert.equal(ek(ev(112, { key: "F1", code: "F1" }), F8), `${ESC}[P`);
  assert.equal(ek(ev(114, { key: "F3", code: "F3" }), F8), `${ESC}[13~`);
  assert.equal(ek(ev(116, { key: "F5", code: "F5" }), F8), `${ESC}[15~`);
  assert.equal(ek(ev(124, { key: "F13", code: "F13" }), F8), `${ESC}[57376u`);
  assert.equal(ek(ev(20, { key: "CapsLock", code: "CapsLock" }), F8), `${ESC}[57358u`);
  assert.equal(ek(ev(19, { key: "Pause", code: "Pause" }), F8), `${ESC}[57362u`);
});

test("kitty flag 8: modifier keys alone and the keypad", async () => {
  assert.equal(ek(SHIFT_L, F8), `${ESC}[57441;2u`);
  assert.equal(ek(SHIFT_L, F8 | F2, REPEAT), `${ESC}[57441;2:2u`);
  assert.equal(ek({ ...SHIFT_L, shiftKey: false }, F8 | F2, RELEASE), `${ESC}[57441;1:3u`);
  assert.equal(
    ek(ev(17, { key: "Control", code: "ControlLeft", ctrlKey: true }), F8),
    `${ESC}[57442;5u`,
  );
  assert.equal(
    ek(ev(18, { key: "Alt", code: "AltRight", altKey: true }), F8),
    `${ESC}[57449;3u`,
  );
  assert.equal(
    ek(ev(91, { key: "Meta", code: "MetaLeft", metaKey: true }), F8),
    `${ESC}[57444;9u`,
  );
  assert.equal(ek(ev(13, { key: "Enter", code: "NumpadEnter" }), F8), `${ESC}[57414u`);
  assert.equal(ek(ev(101, { key: "5", code: "Numpad5" }), F8), `${ESC}[57404u`);
  assert.equal(ek(ev(107, { key: "+", code: "NumpadAdd" }), F8), `${ESC}[57413u`);
  // NumLock が切れたテンキーの矢印
  assert.equal(ek(ev(37, { key: "ArrowLeft", code: "Numpad4" }), F8), `${ESC}[57417u`);
  // フラグ 8 が無ければ、修飾キーだけは送らない。テンキーの Enter と矢印は、フラグ 1 でも別のキーとして送る
  assert.equal(ek(SHIFT_L, F1), undefined);
  assert.equal(ek(ev(13, { key: "Enter", code: "NumpadEnter" }), F1), `${ESC}[57414u`);
  assert.equal(ek(ev(37, { key: "ArrowLeft", code: "Numpad4" }), F1), `${ESC}[57417u`);
  assert.equal(ek(ev(101, { key: "5", code: "Numpad5" }), F1), "5");
  assert.equal(ek(ev(107, { key: "+", code: "NumpadAdd", ctrlKey: true }), F1), `${ESC}[57413;5u`);
  assert.equal(ek(ev(124, { key: "F13", code: "F13" }), F1), `${ESC}[57376u`);
  assert.equal(ek(ev(13, { key: "Enter", code: "NumpadEnter" }), F2), "\r");
});

test("kitty flag 8: flag 1 or 2 without 8 does not escape plain text", async () => {
  assert.equal(ek(letter("a"), F1 | F2 | F4 | F16), "a");
  assert.equal(ek(letter("a", { shiftKey: true }), F1 | F2 | F4 | F16), "A");
});

test("kitty flag 16: the text the key makes", async () => {
  const all = F8 | F16;
  assert.equal(ek(letter("a"), all), `${ESC}[97;;97u`);
  assert.equal(ek(letter("a", { shiftKey: true }), all), `${ESC}[97;2;65u`);
  assert.equal(ek(ev(32, { key: " ", code: "Space" }), all), `${ESC}[32;;32u`);
  assert.equal(ek(ev(49, { key: "!", code: "Digit1", shiftKey: true }), all), `${ESC}[49;2;33u`);
  // 現在の配列の字。キーの番号はその字、ベースのレイアウトの字は別
  assert.equal(ek(ev(50, { key: "é", code: "Digit2" }), all), `${ESC}[233;;233u`);
  // 絵文字などの 1 コードポイント
  assert.equal(ek(ev(0, { key: "😀", code: "" }), all), `${ESC}[0;;128512u`);
  // 繰り返しは字つき、離すは字なし
  assert.equal(ek(letter("a"), all | F2, REPEAT), `${ESC}[97;1:2;97u`);
  assert.equal(ek(letter("a"), all | F2, RELEASE), `${ESC}[97;1:3u`);
  // 字を作らないキーには添えない
  assert.equal(ek(ENTER, all), `${ESC}[13u`);
  assert.equal(ek(ESCAPE, all), `${ESC}[27u`);
  assert.equal(ek(UP, all), `${ESC}[A`);
  assert.equal(ek(SHIFT_L, all), `${ESC}[57441;2u`);
  assert.equal(ek(letter("a", { ctrlKey: true }), all), `${ESC}[97;5u`);
  assert.equal(ek(letter("a", { altKey: true }), all), `${ESC}[97;3u`);
  assert.equal(ek(ev(101, { key: "5", code: "Numpad5" }), all), `${ESC}[57404;;53u`);
  // フラグ 8 が無ければ、字は今まで通りそのまま
  assert.equal(ek(letter("a"), F16), "a");
  assert.equal(ek(letter("a", { ctrlKey: true }), F1 | F16), `${ESC}[97;5u`);
});

test("kitty flag 4: shifted key and base layout key", async () => {
  assert.equal(ek(letter("a", { shiftKey: true }), F8 | F4), `${ESC}[97:65;2u`);
  assert.equal(ek(letter("a"), F8 | F4), `${ESC}[97u`);
  assert.equal(ek(letter("a", { ctrlKey: true, shiftKey: true }), F1 | F4), `${ESC}[97:65;6u`);
  assert.equal(
    ek(ev(49, { key: "!", code: "Digit1", shiftKey: true, ctrlKey: true }), F1 | F4),
    `${ESC}[49:33;6u`,
  );
  // ロシア語配列の Ctrl+с（US 配列の C の位置）: 番号は с(1089)、ベースは c(99)
  assert.equal(
    ek(ev(67, { key: "с", code: "KeyC", ctrlKey: true }), F1 | F4),
    `${ESC}[1089::99;5u`,
  );
  // Shift つきなら、Shift をかけた字(С = 1057)も入る
  assert.equal(
    ek(ev(67, { key: "С", code: "KeyC", ctrlKey: true, shiftKey: true }), F1 | F4),
    `${ESC}[1089:1057:99;6u`,
  );
  // フラグ 4 が無ければ入らない。番号は同じ
  assert.equal(ek(ev(67, { key: "с", code: "KeyC", ctrlKey: true }), F1), `${ESC}[1089;5u`);
  // 機能キーとフラグ 4 だけでは変わらない
  assert.equal(ek(UP, F4), `${ESC}[A`);
  assert.equal(ek(letter("a", { shiftKey: true }), F4), "A");
});

test("kitty flags 2|4|8|16 together", async () => {
  const all = F2 | F4 | F8 | F16;
  const shiftA = letter("a", { shiftKey: true });
  assert.equal(ek(shiftA, all, PRESS), `${ESC}[97:65;2;65u`);
  assert.equal(ek(shiftA, all, REPEAT), `${ESC}[97:65;2:2;65u`);
  assert.equal(ek(shiftA, all, RELEASE), `${ESC}[97:65;2:3u`);
  assert.equal(ek(letter("a"), all, RELEASE), `${ESC}[97;1:3u`);
  assert.equal(ek(ENTER, all, RELEASE), `${ESC}[13;1:3u`);
  assert.equal(ek(BACKSPACE, all, REPEAT), `${ESC}[127;1:2u`);
  assert.equal(ek(UP, all, RELEASE), `${ESC}[1;1:3A`);
  assert.equal(ek(ev(0, { key: "Unidentified" }), all, PRESS), undefined);
  assert.equal(ek(ev(0, { key: "Unidentified" }), all, RELEASE), undefined);
});

test("kitty flags: without flag 2 a repeat is a press and a release sends nothing", async () => {
  assert.equal(ek(letter("a"), F8, REPEAT), `${ESC}[97u`);
  assert.equal(ek(letter("a"), F8, RELEASE), undefined);
});

// ---- KeyHandler（keyup と IME） ----

test("KeyHandler sends repeat and release with flag 2, only for keys it reported", async () => {
  const h = await makeHandler({ flags: F1 | F2 | F8 | F16 });
  keyDown(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  keyDown(h.handler, domEvent(65, { key: "a", code: "KeyA", repeat: true }));
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.deepEqual(h.sent, [`${ESC}[97;;97u`, `${ESC}[97;1:2;97u`, `${ESC}[97;1:3u`]);
  // 押したのを送っていないキーの離すは送らない
  keyUp(h.handler, domEvent(66, { key: "b", code: "KeyB" }));
  assert.equal(h.sent.length, 3);
  // 大文字（Shift）も keypress を待たずに送る。キーを離したときに Shift は付かない
  h.sent.length = 0;
  keyDown(h.handler, domEvent(65, { key: "A", code: "KeyA", shiftKey: true }));
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.deepEqual(h.sent, [`${ESC}[97;2;65u`, `${ESC}[97;1:3u`]);
});

test("KeyHandler: flag 2 without flag 8 sends the release of a text key (press stays a plain character)", async () => {
  const h = await makeHandler({ flags: F2 });
  // 小文字や記号: 字は keydown が送る
  keyDown(h.handler, domEvent(220, { key: "\\", code: "Backslash" }));
  keyUp(h.handler, domEvent(220, { key: "\\", code: "Backslash" }));
  assert.deepEqual(h.sent, ["\\", `${ESC}[92;1:3u`]);
  // 大文字（Shift）は keypress が送る。離したときの key は小文字でも、押したキーの離すを送る
  h.sent.length = 0;
  keyDown(h.handler, domEvent(65, { key: "A", code: "KeyA", shiftKey: true }));
  keyPress(h.handler, { ...domEvent(65, { key: "A", code: "KeyA" }), charCode: 65 });
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.deepEqual(h.sent, ["A", `${ESC}[97;1:3u`]);
  // 離すは 1 回だけ
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.equal(h.sent.length, 2);
});

test("KeyHandler: flag 2 release of a text key typed through input", async () => {
  // デッドキーのあとの字は keydown では送らず、input で来る
  const h = await makeHandler({ flags: F2 });
  keyDown(h.handler, domEvent(69, { key: "Dead", code: "KeyE" }));
  keyUp(h.handler, domEvent(69, { key: "Dead", code: "KeyE" }));
  keyDown(h.handler, domEvent(69, { key: "é", code: "KeyE" }));
  keyInput(h.handler, {
    data: "é",
    inputType: "insertText",
    composed: false,
    preventDefault() {},
    stopPropagation() {},
  });
  keyUp(h.handler, domEvent(69, { key: "é", code: "KeyE" }));
  assert.deepEqual(h.sent, ["é", `${ESC}[233;1:3u`]);
});

test("KeyHandler: a dead key finished through composition does not hold the next key", async () => {
  for (const isMac of [true, false]) {
    const h = await makeHandler({ isMac });
    // keydown（keyCode は本物）のあとに、変換のイベントが来るブラウザー（Firefox）
    keyDown(h.handler, domEvent(192, { key: "Dead", code: "Backquote", altKey: isMac }));
    compositionStart(h.composition);
    keyDown(h.handler, domEvent(229, { key: "Process", code: "KeyA" }));
    h.textarea.value = "à";
    compositionUpdate(h.composition, "à");
    compositionEnd(h.composition);
    h.run();
    keyDown(h.handler, domEvent(13, { key: "Enter", code: "Enter" }));
    assert.deepEqual(h.sent, ["à", "\r"]);
  }
});

test("KeyHandler: a dead key that does not combine is sent before the key that ends it, each once", async () => {
  const chars = (h: Awaited<ReturnType<typeof makeHandler>>, key: KeyEventLike, codes: number[]) => {
    for (const charCode of codes) {
      const e = { ...domEvent(charCode, key), charCode };
      keyPress(h.handler, e);
      assert.equal(e.prevented, true);
    }
  };
  // Windows の Chrome: dead key の keydown は 222 で、変換のイベントは来ない
  const dead = domEvent(222, { key: "Dead", code: "Quote", shiftKey: true });
  const ctrlC = { ...letter("c", { ctrlKey: true }) };
  for (const [flags, key, control, want] of [
    [0, ENTER, 13, "\r"],
    [0, ESCAPE, 27, ESC],
    [0, BACKSPACE, 8, "\x7f"],
    [0, ctrlC, 3, "\x03"],
    [F8, ENTER, 13, `${ESC}[13u`],
    [F1, ctrlC, 3, `${ESC}[99;5u`],
  ] as const) {
    // キーの後の keypress: 両方、dead key の字だけ、キーの字だけ、無し
    for (const [codes, sent] of [
      [[34, control], ['"', want]],
      [[34], ['"', want]],
      [[control], [want]],
      [[], [want]],
    ] as const) {
      const h = await makeHandler({ isWindows: true, flags });
      keyDown(h.handler, dead);
      keyUp(h.handler, dead);
      const down = domEvent(key.keyCode, key);
      keyDown(h.handler, down);
      assert.equal(down.prevented, false);
      chars(h, key, [...codes]);
      h.run();
      assert.deepEqual(h.sent, sent);
      // 押し続けた分は、いつもどおり
      const repeat = domEvent(key.keyCode, { ...key, repeat: true });
      keyDown(h.handler, repeat);
      assert.equal(repeat.prevented, true);
      assert.deepEqual(h.sent, [...sent, want]);
    }
  }
  // 次のキーやフォーカスの移動が先に来たら、そこで送る
  for (const next of ["key", "blur"]) {
    const h = await makeHandler();
    keyDown(h.handler, dead);
    keyDown(h.handler, domEvent(13, ENTER));
    if (next === "key") keyDown(h.handler, domEvent(65, letter("a")));
    else resetKeys(h.handler);
    h.run();
    assert.deepEqual(h.sent, next === "key" ? ["\r", "a"] : ["\r"]);
  }
});

test("KeyHandler: a key whose default action leaves the terminal is sent at once after a dead key", async () => {
  const h = await makeHandler({ isWindows: true });
  const dead = domEvent(222, { key: "Dead", code: "Quote" });
  keyDown(h.handler, dead);
  const tab = domEvent(9, TAB);
  keyDown(h.handler, tab);
  assert.equal(tab.prevented, true);
  // 止めても来た Tab 自身の keypress は送らない
  keyPress(h.handler, { ...domEvent(9, TAB), charCode: 9 });
  assert.deepEqual(h.sent, ["\t"]);
  // 矢印のあとも dead key は次の字を待っているので、字は keypress に任せる
  h.sent.length = 0;
  keyDown(h.handler, dead);
  keyDown(h.handler, domEvent(38, UP));
  keyDown(h.handler, domEvent(65, letter("a")));
  keyPress(h.handler, { ...domEvent(225, letter("a")), charCode: 225 });
  assert.deepEqual(h.sent, [`${ESC}[A`, "á"]);
});

test("KeyHandler: with flag 8, the letter after a dead key is sent as an escape code", async () => {
  for (const [flags, want] of [
    [F8, `${ESC}[225u`],
    [F8 | F16, `${ESC}[225;;225u`],
  ] as const) {
    const h = await makeHandler({ flags });
    keyDown(h.handler, domEvent(69, { key: "Dead", code: "KeyE" }));
    assert.deepEqual(h.sent, []);
    // 送って、字が input からも入らないように止める
    assert.equal(keyDown(h.handler, domEvent(65, { key: "á", code: "KeyA" })), false);
    assert.deepEqual(h.sent, [want]);
  }
});

test("KeyHandler: flag 2 without flag 8 releases Ctrl and Alt text keys like kitty", async () => {
  const h = await makeHandler({ flags: F2 });
  keyDown(h.handler, domEvent(65, { key: "a", code: "KeyA", ctrlKey: true }));
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA", ctrlKey: true }));
  assert.deepEqual(h.sent, ["\x01", `${ESC}[97;5:3u`]);
  h.sent.length = 0;
  keyDown(h.handler, domEvent(65, { key: "a", code: "KeyA", altKey: true }));
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA", altKey: true }));
  assert.deepEqual(h.sent, [`${ESC}a`, `${ESC}[97;3:3u`]);
});

test("KeyHandler: flag 2 without flag 8 releases a macOS Option text key", async () => {
  const press = (h: Awaited<ReturnType<typeof makeHandler>>) => {
    keyDown(h.handler, domEvent(65, { key: "å", code: "KeyA", altKey: true }));
    keyPress(h.handler, { ...domEvent(65, { key: "å", code: "KeyA", altKey: true }), charCode: 229 });
  };
  // Option を押したまま離す
  const a = await makeHandler({ flags: F2, isMac: true });
  press(a);
  keyUp(a.handler, domEvent(65, { key: "å", code: "KeyA", altKey: true }));
  assert.deepEqual(a.sent, ["å", `${ESC}[97;3:3u`]);
  // Option を先に離す
  const b = await makeHandler({ flags: F2, isMac: true });
  press(b);
  keyUp(b.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.deepEqual(b.sent, ["å", `${ESC}[97;1:3u`]);
});

test("KeyHandler: flag 2 without flag 8 releases a Windows AltGr text key without Ctrl+Alt", async () => {
  const h = await makeHandler({ flags: F2, isWindows: true });
  const e = { key: "@", code: "KeyQ", ctrlKey: true, altKey: true };
  keyDown(h.handler, domEvent(81, e));
  keyPress(h.handler, { ...domEvent(81, e), charCode: 64 });
  keyUp(h.handler, domEvent(81, e));
  assert.deepEqual(h.sent, ["@", `${ESC}[64;1:3u`]);
});

test("KeyHandler: AltGr alone does not swallow the next key; its characters still come from keypress", async () => {
  const altGr = domEvent(18, { key: "AltGraph", code: "AltRight", ctrlKey: true, altKey: true });
  const h = await makeHandler({ isWindows: true });
  keyDown(h.handler, altGr);
  keyUp(h.handler, altGr);
  keyDown(h.handler, domEvent(38, { key: "ArrowUp", code: "ArrowUp" }));
  keyDown(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.deepEqual(h.sent, [`${ESC}[A`, "a"]);
  h.sent.length = 0;
  // 押している間に続けて打つ字は、1 回ずつ
  keyDown(h.handler, altGr);
  for (const [code, key] of [["KeyQ", "@"], ["KeyE", "€"]]) {
    const e = domEvent(81, { key, code, ctrlKey: true, altKey: true });
    keyDown(h.handler, e);
    keyPress(h.handler, { ...e, charCode: key.charCodeAt(0) });
    keyUp(h.handler, e);
  }
  assert.deepEqual(h.sent, ["@", "€"]);
  // Linux のように Ctrl・Alt が立たない AltGr でも同じ
  const l = await makeHandler();
  keyDown(l.handler, domEvent(225, { key: "AltGraph", code: "AltRight" }));
  for (const key of ["@", "€"]) {
    const e = domEvent(81, { key, code: "KeyQ" });
    keyDown(l.handler, e);
    keyPress(l.handler, { ...e, charCode: key.charCodeAt(0) });
    keyUp(l.handler, e);
  }
  keyDown(l.handler, domEvent(27, { key: "Escape", code: "Escape" }));
  assert.deepEqual(l.sent, ["@", "€", ESC]);
  // 離したことが届かなくても、Ctrl・Alt を押したキーは送る
  l.sent.length = 0;
  keyDown(l.handler, domEvent(67, { key: "c", code: "KeyC", ctrlKey: true }));
  keyDown(l.handler, domEvent(66, { key: "b", code: "KeyB", altKey: true }));
  assert.deepEqual(l.sent, ["\x03", `${ESC}b`]);
});

test("KeyHandler: flag 2 without flag 8 does not release keys whose press was not sent", async () => {
  // Enter・Tab・Backspace は、フラグ 8 が無ければ離すを送らない
  const h = await makeHandler({ flags: F2 });
  for (const [kc, key, code] of [
    [13, "Enter", "Enter"],
    [9, "Tab", "Tab"],
    [8, "Backspace", "Backspace"],
  ] as const) {
    keyDown(h.handler, domEvent(kc, { key, code }));
    keyUp(h.handler, domEvent(kc, { key, code }));
  }
  assert.deepEqual(h.sent, ["\r", "\t", "\x7f"]);
  // 押すを送っていないキー（keydown が来ていない）
  h.sent.length = 0;
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.deepEqual(h.sent, []);
  // Cmd（macOS）を押したキー
  const m = await makeHandler({ flags: F2, isMac: true });
  keyDown(m.handler, domEvent(67, { key: "c", code: "KeyC", metaKey: true }));
  keyPress(m.handler, { ...domEvent(67, { key: "c", code: "KeyC", metaKey: true }), charCode: 99 });
  keyUp(m.handler, domEvent(67, { key: "c", code: "KeyC", metaKey: true }));
  assert.deepEqual(m.sent, []);
  // 変換の途中の keyup（keyCode 229）
  const i = await makeHandler({ flags: F2 });
  compositionStart(i.composition);
  keyDown(i.handler, domEvent(229, { key: "Process", code: "KeyN" }));
  keyUp(i.handler, domEvent(229, { key: "Process", code: "KeyN" }));
  assert.deepEqual(i.sent, []);
});

test("KeyHandler: flags 1 and 2 release a text key whose modifier was released first", async () => {
  // Super+a。押下は `CSI 97 ; 9 u`。Super を先に離してから a を離す
  const h = await makeHandler({ flags: F1 | F2 });
  keyDown(h.handler, domEvent(65, { key: "a", code: "KeyA", metaKey: true }));
  keyUp(h.handler, domEvent(91, { key: "Meta", code: "MetaLeft" }));
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.deepEqual(h.sent, [`${ESC}[97;9u`, `${ESC}[97;1:3u`]);
  // macOS で Option を Alt として使うときの Option+n（`key` は Dead）
  const m = await makeHandler({ flags: F1 | F2, isMac: true, macOptionIsMeta: true });
  keyDown(m.handler, domEvent(78, { key: "Dead", code: "KeyN", altKey: true }));
  keyUp(m.handler, domEvent(18, { key: "Alt", code: "AltLeft" }));
  keyUp(m.handler, domEvent(78, { key: "n", code: "KeyN" }));
  assert.deepEqual(m.sent, [`${ESC}[110;3u`, `${ESC}[110;1:3u`]);
});

test("KeyHandler: the release of a character whose key is unknown is not sent", async () => {
  const h = await makeHandler({ flags: F2 | F8 | F16 });
  keyDown(h.handler, domEvent(0, { key: "😀", code: "" }));
  keyUp(h.handler, domEvent(0, { key: "😀", code: "" }));
  assert.deepEqual(h.sent, [`${ESC}[0;;128512u`]);
});

test("KeyHandler: Alt + dead key outside macOS is cancelled and nothing is sent", async () => {
  const h = await makeHandler();
  // keyCode 229 のものは変換のキーとして先に除かれるので、ここへは来ない
  const e = domEvent(0, { key: "Dead", code: "KeyN", altKey: true });
  assert.equal(keyDown(h.handler, e), true);
  assert.equal(e.prevented, true);
  assert.deepEqual(h.sent, []);
  // 変換は始まらないので、次の Enter は送られる
  keyDown(h.handler, domEvent(13, { key: "Enter", code: "Enter" }));
  assert.deepEqual(h.sent, ["\r"]);
});

test("KeyHandler: Alt + dead key with a letter keyCode outside macOS is not cancelled and does not hold the next key", async () => {
  const h = await makeHandler();
  // `keyCode` が英字のものは既定の動きを止めない。送らないのは Alt なしの dead key と同じだが、
  // 変換の途中の印は残さない
  const e = domEvent(78, { key: "Dead", code: "KeyN", altKey: true });
  assert.equal(keyDown(h.handler, e), true);
  assert.equal(e.prevented, false);
  assert.deepEqual(h.sent, []);
  keyDown(h.handler, domEvent(27, { key: "Escape", code: "Escape" }));
  assert.deepEqual(h.sent, [ESC]);
});

test("KeyHandler: each key is one onData call, in order with the terminal's replies", async () => {
  const h = await makeHandler({ flags: F1 });
  keyDown(h.handler, domEvent(27, { key: "Escape", code: "Escape" }));
  // 端末の返事（DSR への答え）は、キーの間に、書いた順に出る
  await new Promise<void>((done) => h.term.write("\x1b[5n", done));
  keyDown(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  keyDown(h.handler, domEvent(38, { key: "ArrowUp", code: "ArrowUp", ctrlKey: true }));
  assert.deepEqual(h.sent, [`${ESC}[27u`, `${ESC}[0n`, "a", `${ESC}[1;5A`]);
  // 送らないキー（修飾キーだけ、離す）は onData を呼ばない
  keyDown(h.handler, domEvent(16, { key: "Shift", code: "ShiftLeft", shiftKey: true }));
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.equal(h.sent.length, 4);
});

test("KeyHandler: a custom handler that returns false keeps the key from the terminal", async () => {
  const sent: string[] = [];
  const term = await terminalWith("");
  term.onData((d) => sent.push(dec.decode(d)));
  let allow = false;
  const textarea = { value: "", style: {} as never };
  const view = { textContent: "", style: {} as never, getBoundingClientRect: () => ({ width: 1, height: 1 }), show() {}, hide() {} };
  const composition = createComposition(textarea, view, () => {}, () => undefined, () => ({ family: "m", size: 1 }), () => {});
  const handler = createKeyHandler(
    {
      send: (d) => term.input(d),
      encodeKey: (event) => term.encodeKey(event),
      keyboardFlags: () => term.keyboardFlags(),
      scrollPages: () => {},
      scrollToBottom: () => {},
      isMac: false,
      isWindows: false,
      macOptionIsMeta: false,
      customKeyHandler: () => () => allow,
    },
    textarea,
    composition,
  );
  const e = domEvent(13, { key: "Enter", code: "Enter" });
  assert.equal(keyDown(handler, e), false);
  assert.equal(e.prevented, false);
  assert.deepEqual(sent, []);
  allow = true;
  keyDown(handler, domEvent(13, { key: "Enter", code: "Enter" }));
  assert.deepEqual(sent, ["\r"]);
});

test("KeyHandler: a text key pressed before blur does not release after reset", async () => {
  const h = await makeHandler({ flags: F2 });
  keyDown(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  resetKeys(h.handler);
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.deepEqual(h.sent, ["a"]);
});

test("KeyHandler releases arrows pressed as SS3 (application cursor keys)", async () => {
  const h = await makeHandler({ app: true, flags: F2 });
  keyDown(h.handler, domEvent(38, { key: "ArrowUp", code: "ArrowUp" }));
  keyDown(h.handler, domEvent(38, { key: "ArrowUp", code: "ArrowUp", repeat: true }));
  keyUp(h.handler, domEvent(38, { key: "ArrowUp", code: "ArrowUp" }));
  assert.deepEqual(h.sent, [`${ESC}OA`, `${ESC}[1;1:2A`, `${ESC}[1;1:3A`]);
});

test("KeyHandler does not send a stale release after reset (blur)", async () => {
  const h = await makeHandler({ flags: F2 | F8 });
  keyDown(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  resetKeys(h.handler);
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.deepEqual(h.sent, [`${ESC}[97u`]);
});

test("KeyHandler: keys left half done at blur do not hold what is typed after coming back", async () => {
  const h = await makeHandler();
  keyDown(h.handler, domEvent(222, { key: "Dead", code: "Quote" }));
  resetKeys(h.handler);
  keyDown(h.handler, domEvent(27, { key: "Escape", code: "Escape" }));
  assert.deepEqual(h.sent, [ESC]);
  // 押したまま離れたキーの後に、キーを通らずに入る字（絵文字の一覧など）
  h.sent.length = 0;
  keyDown(h.handler, domEvent(65, { key: "A", code: "KeyA", shiftKey: true }));
  keyPress(h.handler, { ...domEvent(65, { key: "A", code: "KeyA" }), charCode: 65 });
  resetKeys(h.handler);
  keyInput(h.handler, {
    data: "😀",
    inputType: "insertText",
    composed: true,
    preventDefault() {},
    stopPropagation() {},
  });
  assert.deepEqual(h.sent, ["A", "😀"]);
});

test("kitty flag 8: a dead key is not a key event", async () => {
  assert.equal(ek(ev(69, { key: "Dead", code: "KeyE" }), F8), undefined);
});

test("KeyHandler reports modifier keys alone with flag 8", async () => {
  const h = await makeHandler({ flags: F2 | F8 });
  keyDown(h.handler, domEvent(16, { key: "Shift", code: "ShiftLeft", shiftKey: true }));
  keyUp(h.handler, domEvent(16, { key: "Shift", code: "ShiftLeft" }));
  assert.deepEqual(h.sent, [`${ESC}[57441;2u`, `${ESC}[57441;1:3u`]);
});

test("KeyHandler: without flag 2 a release sends nothing; flag 0 is unchanged", async () => {
  const h = await makeHandler({ flags: F8 });
  keyDown(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  keyUp(h.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.deepEqual(h.sent, [`${ESC}[97u`]);
  const z = await makeHandler();
  keyDown(z.handler, domEvent(65, { key: "a", code: "KeyA" }));
  keyUp(z.handler, domEvent(65, { key: "a", code: "KeyA" }));
  assert.deepEqual(z.sent, ["a"]);
});

for (const flags of [F8, F1 | F2 | F4 | F8 | F16]) {
  test(`IME: converting and confirming is not changed by kitty flags (${flags})`, async () => {
    const h = await makeHandler({ flags });
    compositionStart(h.composition);
    // 変換中のキー（keyCode 229）は何も送らず、離しも送らない
    assert.equal(keyDown(h.handler, domEvent(229, { key: "Process", code: "KeyN" })), false);
    keyUp(h.handler, domEvent(229, { key: "Process", code: "KeyN" }));
    h.textarea.value = "に";
    compositionUpdate(h.composition, "に");
    h.run();
    keyDown(h.handler, domEvent(229, { key: "Process", code: "KeyH" }));
    h.textarea.value = "日本語";
    compositionUpdate(h.composition, "日本語");
    h.run();
    // 変換中は修飾キーだけも送らない
    keyDown(h.handler, domEvent(16, { key: "Shift", code: "ShiftLeft", shiftKey: true }));
    assert.deepEqual(h.sent, []);
    compositionEnd(h.composition);
    assert.deepEqual(h.sent, []);
    h.run();
    // 確定した字は、そのままの文字で 1 回だけ（CSI u にしない）
    assert.deepEqual(h.sent, ["日本語"]);
    // 確定の Enter の keyup は、押したのを送っていないので何も送らない
    keyUp(h.handler, domEvent(13, { key: "Enter", code: "Enter" }));
    assert.deepEqual(h.sent, ["日本語"]);
  });

  test(`IME: Enter while converting confirms first, then Enter is the escape code (${flags})`, async () => {
    const h = await makeHandler({ flags });
    compositionStart(h.composition);
    h.textarea.value = "かな";
    compositionUpdate(h.composition, "かな");
    h.run();
    keyDown(h.handler, domEvent(13, { key: "Enter", code: "Enter" }));
    assert.deepEqual(h.sent, ["かな", `${ESC}[13u`]);
    h.run();
    assert.deepEqual(h.sent, ["かな", `${ESC}[13u`]);
  });
}

test("変換していないときも、textarea はカーソルの位置に置く（1 セルの大きさ）", async () => {
  const h = await makeHandler();
  placeCompositionElements(h.composition, true);
  assert.equal(h.textarea.style["left"], "16px");
  assert.equal(h.textarea.style["top"], "40px");
  assert.equal(h.textarea.style["width"], "9px");
  assert.equal(h.textarea.style["height"], "20px");
});

test("カーソルが見えない（アンカーが無い）ときは、textarea を最後の位置のまま動かさない", async () => {
  let anchor: CompositionAnchor | undefined = {
    left: 16,
    top: 40,
    cellWidth: 9,
    cellHeight: 20,
  };
  const h = await makeHandler({ anchor: () => anchor });
  placeCompositionElements(h.composition, true);
  anchor = undefined;
  placeCompositionElements(h.composition, true);
  assert.equal(h.textarea.style["left"], "16px");
  assert.equal(h.textarea.style["top"], "40px");
});

test("HostMoveWatcher は、位置が変わったときだけ知らせる（最初の呼び出しと、同じ位置のままでは知らせない）", async () => {
  let pos = { left: 10, top: 20 };
  let moved = 0;
  const w = createHostMoveWatcher(() => pos, () => moved++);
  checkHostMove(w);
  checkHostMove(w);
  assert.equal(moved, 0);
  pos = { left: 30, top: 20 };
  checkHostMove(w);
  assert.equal(moved, 1);
  checkHostMove(w);
  assert.equal(moved, 1);
  pos = { left: 30, top: 25 };
  checkHostMove(w);
  assert.equal(moved, 2);
});

/** 値と選択範囲の変化を、順に記録する `textarea` にする（WebKit が選択範囲の変化として見る操作）。 */
function recordTextarea(textarea: { value: string }): string[] {
  const log: string[] = [];
  let value = textarea.value;
  Object.defineProperty(textarea, "value", {
    get: () => value,
    set: (v: string) => {
      value = v;
      log.push(`value=${JSON.stringify(v)}`);
    },
  });
  (textarea as { setSelectionRange?: (a: number, b: number) => void }).setSelectionRange = (a, b) => {
    log.push(`select=${a},${b}`);
  };
  return log;
}

test("nudge は、値の終わりに字を 1 つ足して選択範囲を動かし、すぐ元の値と位置に戻す（WebKit に選択範囲の矩形を送り直させる）", async () => {
  const h = await makeHandler();
  h.textarea.value = "ab";
  const log = recordTextarea(h.textarea);
  placeCompositionElements(h.composition, true);
  nudgeTextarea(h.composition);
  assert.deepEqual(log, ['value="ab "', "select=3,3", 'value="ab"', "select=2,2"]);
  assert.equal(h.textarea.value, "ab");
  // 置き場所はずらさない（カーソルのセルのまま）
  assert.equal(h.textarea.style["left"], "16px");
  assert.equal(h.textarea.style["top"], "40px");
});

test("nudge は、PTY に何も送らない（値が空でも、続けて呼んでも）", async () => {
  const h = await makeHandler();
  recordTextarea(h.textarea);
  nudgeTextarea(h.composition);
  h.textarea.value = "x";
  nudgeTextarea(h.composition);
  nudgeTextarea(h.composition);
  h.run();
  assert.deepEqual(h.sent, []);
  assert.equal(h.textarea.value, "x");
});

test("nudge のあとの変換は、確定した字だけを送る（足した字が混ざらない）", async () => {
  const h = await makeHandler();
  h.textarea.value = "ab";
  recordTextarea(h.textarea);
  nudgeTextarea(h.composition);
  compositionStart(h.composition);
  h.textarea.value = "ab日本";
  compositionUpdate(h.composition, "日本");
  h.run();
  compositionEnd(h.composition);
  h.run();
  assert.deepEqual(h.sent, ["日本"]);
});

// macOS の Cmd+← は、止めなければ textarea の中のカーソルを左端へ動かし、Cmd+A は全部を選ぶ。そこから変換すると、
// 確定した字は終わりではなく、そこに入る
test("Cmd を押したキーのあとの変換も、確定した字だけを送る", async () => {
  for (const key of ["ArrowLeft", "a"]) {
    const h = await makeHandler({ isMac: true });
    let caret = 0;
    const convert = (text: string) => {
      compositionStart(h.composition);
      const v = h.textarea.value;
      h.textarea.value = v.slice(0, caret) + text + v.slice(key === "a" && caret === 0 ? v.length : caret);
      caret += text.length;
      compositionUpdate(h.composition, text);
      h.run();
      compositionEnd(h.composition);
      h.run();
    };
    convert("日本語");
    keyDown(h.handler, domEvent(91, { key: "Meta", code: "MetaLeft", metaKey: true }));
    keyDown(h.handler, domEvent(key === "a" ? 65 : 37, { key, metaKey: true }));
    caret = 0;
    convert("あ");
    convert("い");
    assert.deepEqual(h.sent, ["日本語", "あ", "い"], key);
  }
});

// Cmd+Tab で離れて戻ると、変換の続きができるブラウザーがある（WebKit）。離れるときに確定するブラウザーもある
test("変換の途中で Cmd を押しても、変換を続け、確定した字を 1 回だけ送る", async () => {
  for (const [keyCode, blurEnds] of [[91, false], [224, true]] as const) {
    const h = await makeHandler({ isMac: true });
    const log: string[] = [];
    compositionStart(h.composition);
    h.textarea.value = "ねこ";
    compositionUpdate(h.composition, "ねこ");
    h.run();
    keyDown(h.handler, domEvent(keyCode, { key: "Meta", code: "MetaLeft", metaKey: true }));
    assert.deepEqual(h.sent, []);
    assert.equal(h.textarea.value, "ねこ");
    if (blurEnds) compositionEnd(h.composition);
    resetKeys(h.handler);
    leaveComposition(h.composition, () => log.push(h.sent.join()));
    h.run();
    assert.deepEqual(log, [blurEnds ? "ねこ" : ""]);
    if (!blurEnds) {
      h.textarea.value = "ねこと犬";
      compositionUpdate(h.composition, "ねこと犬");
      compositionEnd(h.composition);
      keyDown(h.handler, domEvent(229, { key: "Enter", code: "Enter" }));
      h.run();
    }
    keyDown(h.handler, domEvent(13, ENTER));
    assert.deepEqual(h.sent, [blurEnds ? "ねこ" : "ねこと犬", "\r"]);
  }
});

test("KeyHandler: a key that ends a dead key composition is sent once in Firefox on macOS", async () => {
  // 確定するキーの keydown が、確定の前（isComposing）と後に、同じ timeStamp で来る
  const key = (e: KeyEventLike, isComposing: boolean, timeStamp: number) => ({
    ...domEvent(e.keyCode, e),
    isComposing,
    timeStamp,
  });
  const start = async () => {
    const h = await makeHandler({ isMac: true });
    keyDown(h.handler, domEvent(69, { key: "Dead", code: "KeyE", altKey: true }));
    compositionStart(h.composition);
    h.textarea.value = "´";
    compositionUpdate(h.composition, "´");
    h.run();
    return h;
  };
  for (const [e, want] of [[ENTER, "\r"], [ESCAPE, ESC], [BACKSPACE, "\x7f"]] as const) {
    const h = await start();
    keyDown(h.handler, key(e, true, 100));
    compositionEnd(h.composition);
    const again = key(e, false, 100);
    keyDown(h.handler, again);
    assert.equal(again.prevented, true);
    h.run();
    keyUp(h.handler, domEvent(e.keyCode, e));
    assert.deepEqual(h.sent, ["´", want]);
    // 続けて押した同じキーは送る
    keyDown(h.handler, key(e, false, 200));
    assert.deepEqual(h.sent, ["´", want, want]);
  }
  // Ctrl+C の keydown は、確定の前の 1 回だけ
  const c = await start();
  keyDown(c.handler, key(letter("c", { ctrlKey: true }), true, 100));
  compositionEnd(c.composition);
  c.run();
  assert.deepEqual(c.sent, ["´", "\x03"]);
  // 組み合わせた字は、変換の字として来る
  for (const [name, text] of [["é", "é"], ["´x", "´x"], ["x", "´x"]] as const) {
    const h = await start();
    const e = key(domEvent(69, { key: name, code: "KeyE" }), true, 100);
    keyDown(h.handler, e);
    assert.equal(e.prevented, false);
    h.textarea.value = text;
    compositionUpdate(h.composition, text);
    compositionEnd(h.composition);
    keyDown(h.handler, domEvent(13, ENTER));
    h.run();
    assert.deepEqual(h.sent, [text, "\r"]);
  }
});

test("KeyHandler.keyPress sends the text confirmed just before it first", async () => {
  const h = await makeHandler({ isMac: true });
  compositionStart(h.composition);
  h.textarea.value = "´";
  compositionUpdate(h.composition, "´");
  compositionEnd(h.composition);
  keyPress(h.handler, { ...domEvent(120, { key: "x", code: "KeyX" }), charCode: 120 });
  h.run();
  assert.deepEqual(h.sent, ["´", "x"]);
});

test("IME が有効なまま打った数字を読む前に Cmd を押しても、その字を送る", async () => {
  const h = await makeHandler({ isMac: true });
  h.textarea.value = "日本";
  keyDown(h.handler, domEvent(229, { key: "1", code: "Digit1" }));
  h.textarea.value = "日本1";
  keyDown(h.handler, domEvent(91, { key: "Meta", code: "MetaLeft", metaKey: true }));
  h.run();
  assert.deepEqual(h.sent, ["1"]);
});

test("IME が有効なまま続けて打った字は、値を読む前に次のキーが来ても、1 回ずつ送る", async () => {
  const h = await makeHandler();
  keyDown(h.handler, domEvent(229, { key: "Process", code: "Digit1" }));
  h.textarea.value = "1";
  keyDown(h.handler, domEvent(229, { key: "Process", code: "Digit2" }));
  h.textarea.value = "12";
  // 変換を始めるキー。変換の字は、そのあとに入る
  keyDown(h.handler, domEvent(229, { key: "Process", code: "KeyK" }));
  compositionStart(h.composition);
  h.textarea.value = "12か";
  compositionUpdate(h.composition, "か");
  compositionEnd(h.composition);
  keyDown(h.handler, domEvent(13, ENTER));
  h.run();
  assert.deepEqual(h.sent, ["1", "2", "か", "\r"]);
});

test("変換中の nudge は、textarea の値も選択範囲も触らない", async () => {
  const h = await makeHandler();
  h.textarea.value = "か";
  const log = recordTextarea(h.textarea);
  compositionStart(h.composition);
  nudgeTextarea(h.composition);
  assert.deepEqual(log, []);
  assert.deepEqual(h.sent, []);
});

test("フォーカスの無い textarea では、nudge は値も選択範囲も触らない（フォーカスがあれば動かす）", async () => {
  const h = await makeHandler();
  h.textarea.value = "ab";
  // Shadow DOM の中では、文書の activeElement は外側の要素になる。根のものを見る
  const root = { activeElement: null as unknown };
  Object.defineProperties(h.textarea, {
    ownerDocument: { value: { activeElement: {} } },
    getRootNode: { value: () => root },
  });
  const log = recordTextarea(h.textarea);
  nudgeTextarea(h.composition);
  assert.deepEqual(log, []);
  root.activeElement = h.textarea;
  nudgeTextarea(h.composition);
  assert.deepEqual(log, ['value="ab "', "select=3,3", 'value="ab"', "select=2,2"]);
});
