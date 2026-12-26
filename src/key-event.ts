import {
  WasmKeyEncoding,
  WasmKeyEventKind,
  WasmKeyKind,
  WasmKeypadKey,
  WasmMediaKey,
  WasmModifierKey,
} from "./wasm/coneko_term_wasm.js";

// DOM のキーボードイベントを、端末に渡すキー入力（`KeyEvent`）に直す。
//
// ここが決めるのは「どのキーが、どの修飾キーと一緒に、どう動いたか」と「そのキーで確定した字」だけ。
// PTY へ送るバイト列の形（従来の形式か kitty の形式か）は、端末（Rust の `coneko_term::keyboard::encode`）が
// DECCKM と kitty のフラグを読んで決める（`Terminal.encodeKey`）。

/** `keyEventFromDom` が読むキーボードイベントの部分。`KeyboardEvent` がそのまま入る。 */
export interface KeyEventLike {
  readonly keyCode: number;
  readonly key: string;
  readonly code: string;
  readonly shiftKey: boolean;
  readonly altKey: boolean;
  readonly ctrlKey: boolean;
  readonly metaKey: boolean;
  /** 押しっぱなしの繰り返しか（`KeyboardEvent.repeat`）。 */
  readonly repeat?: boolean;
  /**
   * Caps Lock・Num Lock の状態と、Super・Hyper を押しているかを調べる（DOM の `KeyboardEvent.getModifierState`）。
   * 無ければ、どれも切れているとみなす。
   */
  getModifierState?(key: string): boolean;
}

/** kitty keyboard protocol のフラグ 1。disambiguate escape codes。 */
export const KITTY_DISAMBIGUATE = 1;
/** フラグ 2。report event types（押す・繰り返し・離す）。 */
export const KITTY_REPORT_EVENT_TYPES = 2;
/** フラグ 4。report alternate keys（shift を押したときのキーと、ベースのレイアウトのキー）。 */
export const KITTY_REPORT_ALTERNATE_KEYS = 4;
/** フラグ 8。report all keys as escape codes。 */
export const KITTY_REPORT_ALL_KEYS = 8;
/** フラグ 16。report associated text。 */
export const KITTY_REPORT_TEXT = 16;

/** `KeyEvent.modifiers` のビット。Shift。値は kitty keyboard protocol の修飾キーのビットと同じ。 */
export const KEY_MODIFIER_SHIFT = 1;
/** `KeyEvent.modifiers` のビット。Alt（macOS の Option）。 */
export const KEY_MODIFIER_ALT = 2;
/** `KeyEvent.modifiers` のビット。Control。 */
export const KEY_MODIFIER_CTRL = 4;
/** `KeyEvent.modifiers` のビット。Super（Windows キー、macOS の Command。DOM の `metaKey`）。 */
export const KEY_MODIFIER_SUPER = 8;
/** `KeyEvent.modifiers` のビット。Hyper。 */
export const KEY_MODIFIER_HYPER = 16;
/** `KeyEvent.modifiers` のビット。Meta。 */
export const KEY_MODIFIER_META = 32;
/** `KeyEvent.modifiers` のビット。Caps Lock が入っている。 */
export const KEY_MODIFIER_CAPS_LOCK = 64;
/** `KeyEvent.modifiers` のビット。Num Lock が入っている。 */
export const KEY_MODIFIER_NUM_LOCK = 128;

/**
 * テンキーのキー。数字と記号のほかに、Num Lock が切れているときの移動のキー（`left` など）と
 * 真ん中のキー（`begin`）を分けて持つ。
 */
export type KeypadKey =
  | "0"
  | "1"
  | "2"
  | "3"
  | "4"
  | "5"
  | "6"
  | "7"
  | "8"
  | "9"
  | "decimal"
  | "divide"
  | "multiply"
  | "subtract"
  | "add"
  | "enter"
  | "equal"
  | "separator"
  | "left"
  | "right"
  | "up"
  | "down"
  | "pageUp"
  | "pageDown"
  | "home"
  | "end"
  | "insert"
  | "delete"
  | "begin";

/** テンキーのキーの、WASM の `encode_key` に渡す値。 */
const KEYPAD_KEYS: Record<KeypadKey, WasmKeypadKey> = {
  "0": WasmKeypadKey.Digit0,
  "1": WasmKeypadKey.Digit1,
  "2": WasmKeypadKey.Digit2,
  "3": WasmKeypadKey.Digit3,
  "4": WasmKeypadKey.Digit4,
  "5": WasmKeypadKey.Digit5,
  "6": WasmKeypadKey.Digit6,
  "7": WasmKeypadKey.Digit7,
  "8": WasmKeypadKey.Digit8,
  "9": WasmKeypadKey.Digit9,
  decimal: WasmKeypadKey.Decimal,
  divide: WasmKeypadKey.Divide,
  multiply: WasmKeypadKey.Multiply,
  subtract: WasmKeypadKey.Subtract,
  add: WasmKeypadKey.Add,
  enter: WasmKeypadKey.Enter,
  equal: WasmKeypadKey.Equal,
  separator: WasmKeypadKey.Separator,
  left: WasmKeypadKey.Left,
  right: WasmKeypadKey.Right,
  up: WasmKeypadKey.Up,
  down: WasmKeypadKey.Down,
  pageUp: WasmKeypadKey.PageUp,
  pageDown: WasmKeypadKey.PageDown,
  home: WasmKeypadKey.Home,
  end: WasmKeypadKey.End,
  insert: WasmKeypadKey.Insert,
  delete: WasmKeypadKey.Delete,
  begin: WasmKeypadKey.Begin,
};

/** 修飾キーそのもの（修飾キーだけを押した・離したことを表す）。 */
export type ModifierKey =
  | "leftShift"
  | "leftControl"
  | "leftAlt"
  | "leftSuper"
  | "leftHyper"
  | "leftMeta"
  | "rightShift"
  | "rightControl"
  | "rightAlt"
  | "rightSuper"
  | "rightHyper"
  | "rightMeta"
  | "isoLevel3Shift"
  | "isoLevel5Shift";

/** 修飾キーそのものの、WASM の `encode_key` に渡す値。 */
const MODIFIER_KEYS: Record<ModifierKey, WasmModifierKey> = {
  leftShift: WasmModifierKey.LeftShift,
  leftControl: WasmModifierKey.LeftControl,
  leftAlt: WasmModifierKey.LeftAlt,
  leftSuper: WasmModifierKey.LeftSuper,
  leftHyper: WasmModifierKey.LeftHyper,
  leftMeta: WasmModifierKey.LeftMeta,
  rightShift: WasmModifierKey.RightShift,
  rightControl: WasmModifierKey.RightControl,
  rightAlt: WasmModifierKey.RightAlt,
  rightSuper: WasmModifierKey.RightSuper,
  rightHyper: WasmModifierKey.RightHyper,
  rightMeta: WasmModifierKey.RightMeta,
  isoLevel3Shift: WasmModifierKey.IsoLevel3Shift,
  isoLevel5Shift: WasmModifierKey.IsoLevel5Shift,
};

/** メディアキー。 */
export type MediaKey =
  | "play"
  | "pause"
  | "playPause"
  | "reverse"
  | "stop"
  | "fastForward"
  | "rewind"
  | "trackNext"
  | "trackPrevious"
  | "record"
  | "lowerVolume"
  | "raiseVolume"
  | "muteVolume";

/** メディアキーの、WASM の `encode_key` に渡す値。 */
const MEDIA_KEYS: Record<MediaKey, WasmMediaKey> = {
  play: WasmMediaKey.Play,
  pause: WasmMediaKey.Pause,
  playPause: WasmMediaKey.PlayPause,
  reverse: WasmMediaKey.Reverse,
  stop: WasmMediaKey.Stop,
  fastForward: WasmMediaKey.FastForward,
  rewind: WasmMediaKey.Rewind,
  trackNext: WasmMediaKey.TrackNext,
  trackPrevious: WasmMediaKey.TrackPrevious,
  record: WasmMediaKey.Record,
  lowerVolume: WasmMediaKey.LowerVolume,
  raiseVolume: WasmMediaKey.RaiseVolume,
  muteVolume: WasmMediaKey.MuteVolume,
};

// 値を持たないキー
type NamedKey =
  | "escape"
  | "enter"
  | "tab"
  | "backspace"
  | "insert"
  | "delete"
  | "left"
  | "right"
  | "up"
  | "down"
  | "pageUp"
  | "pageDown"
  | "home"
  | "end"
  | "capsLock"
  | "scrollLock"
  | "numLock"
  | "printScreen"
  | "pause"
  | "menu";

// 値を持たないキーの、WASM の `encode_key` に渡すキーの種類
const NAMED_KEYS: Record<NamedKey, WasmKeyKind> = {
  escape: WasmKeyKind.Escape,
  enter: WasmKeyKind.Enter,
  tab: WasmKeyKind.Tab,
  backspace: WasmKeyKind.Backspace,
  insert: WasmKeyKind.Insert,
  delete: WasmKeyKind.Delete,
  left: WasmKeyKind.Left,
  right: WasmKeyKind.Right,
  up: WasmKeyKind.Up,
  down: WasmKeyKind.Down,
  pageUp: WasmKeyKind.PageUp,
  pageDown: WasmKeyKind.PageDown,
  home: WasmKeyKind.Home,
  end: WasmKeyKind.End,
  capsLock: WasmKeyKind.CapsLock,
  scrollLock: WasmKeyKind.ScrollLock,
  numLock: WasmKeyKind.NumLock,
  printScreen: WasmKeyKind.PrintScreen,
  pause: WasmKeyKind.Pause,
  menu: WasmKeyKind.Menu,
};

/** どのキーか（論理キー）。Rust の `coneko_term::keyboard::Key` と同じ分け方。 */
export type Key =
  /** 字を打つキー。いまの配列で、修飾キーなしで出る字（Shift+a でも `"a"`）。 */
  | { readonly type: "char"; readonly char: string }
  /** ファンクションキー（F1〜F35）。 */
  | { readonly type: "function"; readonly number: number }
  /** テンキー。 */
  | { readonly type: "keypad"; readonly key: KeypadKey }
  /** メディアキー（再生・音量など）。 */
  | { readonly type: "media"; readonly key: MediaKey }
  /** 修飾キーだけを押した・離した。 */
  | { readonly type: "modifier"; readonly key: ModifierKey }
  /** `unidentified` は、どのキーか分からない入力（確定した字だけが届いたとき）。 */
  | { readonly type: NamedKey | "unidentified" };

/** キー入力 1 つ。Rust の `coneko_term::keyboard::KeyEvent` と同じ内容。 */
export interface KeyEvent {
  readonly key: Key;
  /** 押した・繰り返した・離した。 */
  readonly kind: "press" | "repeat" | "release";
  /** 押している修飾キー。`KEY_MODIFIER_SHIFT` などのビットの和。 */
  readonly modifiers: number;
  /** いまの配列で、このキーに Shift をかけた字（Shift を押しているときに出た字）。字のキーのときだけ意味を持つ。 */
  readonly shifted?: string;
  /** US 配列で同じ位置にあるキーが、修飾キーなしで出す字。字のキーのときだけ意味を持つ。 */
  readonly baseLayout?: string;
  /** このキーで確定した字（Shift+a なら `"A"`）。無ければ `""`。 */
  readonly text: string;
}

/**
 * `Terminal.encodeKey` の結果。`form` は送る形で、`none` は何も送らない、`text` は確定した字そのまま
 * （修飾キーが無いか Shift だけの字）、`legacy` は従来の形式のほか（制御文字、ESC つきの字、CSI・SS3 の列）、
 * `kitty` は kitty keyboard protocol の形式（フラグが無くても、Ctrl+Shift+英字のように従来の形式に書き方が無い字のキーで
 * 使う）。`data` は PTY へ送るバイト列（`none` なら空）。
 */
export interface KeyEncoding {
  readonly form: "none" | "text" | "legacy" | "kitty";
  readonly data: Uint8Array;
}

/** `keyEventFromDom` が読む、プラットフォームと設定。 */
export interface KeyPlatform {
  /** macOS か。 */
  readonly isMac: boolean;
  /** macOS の Option を、字を打つキーではなく Alt として使うか。 */
  readonly macOptionIsMeta: boolean;
}

// ---- 字を打つキー ----

// `KeyboardEvent.code` から、ベースのレイアウト（PC-101 の US 配列）の字。[そのまま, Shift つき]
const BASE_LAYOUT: Record<string, [string, string]> = {
  Minus: ["-", "_"],
  Equal: ["=", "+"],
  BracketLeft: ["[", "{"],
  BracketRight: ["]", "}"],
  Backslash: ["\\", "|"],
  Semicolon: [";", ":"],
  Quote: ["'", '"'],
  Backquote: ["`", "~"],
  Comma: [",", "<"],
  Period: [".", ">"],
  Slash: ["/", "?"],
  Space: [" ", " "],
};
for (let i = 0; i < 26; i++) {
  const c = String.fromCharCode(97 + i);
  BASE_LAYOUT[`Key${c.toUpperCase()}`] = [c, c.toUpperCase()];
}
")!@#$%^&*(".split("").forEach((s, i) => {
  BASE_LAYOUT[`Digit${i}`] = [String(i), s];
});

// `code` が空のとき（古いブラウザーやテスト）の代わりに、`keyCode` から `code` を決める
const CODE_BY_KEYCODE: Record<number, string> = {
  32: "Space",
  186: "Semicolon",
  187: "Equal",
  188: "Comma",
  189: "Minus",
  190: "Period",
  191: "Slash",
  192: "Backquote",
  219: "BracketLeft",
  220: "Backslash",
  221: "BracketRight",
  222: "Quote",
};

function baseLayoutOf(ev: KeyEventLike): [string, string] | undefined {
  let code = ev.code;
  if (!code) {
    const kc = ev.keyCode;
    if (kc >= 65 && kc <= 90) code = `Key${String.fromCharCode(kc)}`;
    else if (kc >= 48 && kc <= 57) code = `Digit${kc - 48}`;
    else code = CODE_BY_KEYCODE[kc] ?? "";
  }
  return BASE_LAYOUT[code];
}

/** 印字できる 1 コードポイントならその字。キーの名前（"Enter" など）や制御文字は `undefined`。 */
function singleChar(key: string): string | undefined {
  if (!key) return undefined;
  const cps = Array.from(key);
  if (cps.length !== 1) return undefined;
  const cp = cps[0].codePointAt(0)!;
  return cp < 0x20 || cp === 0x7f ? undefined : cps[0];
}

function lowerSingle(s: string): string {
  const l = s.toLowerCase();
  return Array.from(l).length === 1 ? l : s;
}

function upperSingle(s: string): string {
  const u = s.toUpperCase();
  return Array.from(u).length === 1 ? u : s;
}

/** Shift なしの字。Shift の英字は小文字、記号は US 配列で戻し、戻せなければそのまま。 */
function unshiftedOf(
  k: string,
  lower: string,
  shift: boolean,
  us: [string, string] | undefined,
): string {
  if (!shift) return lower;
  if (lower !== k) return lower;
  if (us && us[1] === k) return us[0];
  return k;
}

interface TextKey {
  /** Shift なしの字。 */
  char: string;
  /** Shift を押しているとき、Shift をかけた字。 */
  shifted?: string;
  /** ベースのレイアウトの字。Shift なしの字と違うときだけ。 */
  baseLayout?: string;
}

/**
 * 字を打つキーの字と、配列による字の差。`undefined` なら字を打つキーではない。
 *
 * キーの字は、いまの配列でそのキーが Shift なしで出す字。ブラウザーは Shift をかけた字を `key` に
 * 入れるので、英字は小文字にし、それ以外は US 配列の対応（`code` から決める）で戻す。US 配列と
 * 違う配列の記号は戻せないので、`key` そのままになる。
 *
 * `optionAsAlt`（macOS で `macOptionIsMeta` が true のときの Option）は、`key` が Option で変わった
 * 字（`∂`・`∫`）や dead key になっているので使わず、押したキーの字にする。英字は `keyCode`
 * （いまの配列に従う）、それ以外は US 配列の字（`code` から決める）。US 配列に無い位置のキーだけは、
 * ほかに手掛かりが無いので `key` の字にする。
 */
function textKey(ev: KeyEventLike, optionAsAlt: boolean): TextKey | undefined {
  const shift = ev.shiftKey;
  const us = baseLayoutOf(ev);
  // dead key の途中は、合成を止めないように渡さない
  if (ev.key === "Dead" && !optionAsAlt) return undefined;
  const letter =
    optionAsAlt && ev.keyCode >= 65 && ev.keyCode <= 90
      ? String.fromCharCode(ev.keyCode + (shift ? 0 : 32))
      : undefined;
  const typed = singleChar(ev.key);
  const k =
    letter ??
    (optionAsAlt ? undefined : typed) ??
    us?.[shift ? 1 : 0] ??
    typed;
  if (k === undefined) return undefined;
  const lower = lowerSingle(k);
  const unshifted = unshiftedOf(k, lower, shift, us);
  const out: TextKey = { char: unshifted };
  // Shift なしの字へ戻せなかったとき（US 配列と違う配列の記号）も、Shift を押して出た字を入れる。
  // 端末は、Alt+Shift や Control+Shift の字を、US 配列の Shift の字ではなくこの字で決められる
  if (shift) out.shifted = k !== unshifted ? k : upperSingle(unshifted);
  if (us && us[0] !== unshifted) out.baseLayout = us[0];
  return out;
}

// ---- 字を打たないキー ----

// `keyCode` から決まるキー
const KEY_BY_KEYCODE: Record<number, NamedKey> = {
  8: "backspace",
  9: "tab",
  13: "enter",
  27: "escape",
  33: "pageUp",
  34: "pageDown",
  35: "end",
  36: "home",
  37: "left",
  38: "up",
  39: "right",
  40: "down",
  45: "insert",
  46: "delete",
  20: "capsLock",
  145: "scrollLock",
  144: "numLock",
  44: "printScreen",
  19: "pause",
  93: "menu",
};

// iOS の矢印（`keyCode` が 0 で届く）
const IOS_ARROWS: Record<string, NamedKey> = {
  UIKeyInputUpArrow: "up",
  UIKeyInputDownArrow: "down",
  UIKeyInputRightArrow: "right",
  UIKeyInputLeftArrow: "left",
};

// 修飾キーそのもの。`code` から
const MODIFIER_BY_CODE: Record<string, ModifierKey> = {
  ShiftLeft: "leftShift",
  ControlLeft: "leftControl",
  AltLeft: "leftAlt",
  MetaLeft: "leftSuper",
  OSLeft: "leftSuper",
  ShiftRight: "rightShift",
  ControlRight: "rightControl",
  AltRight: "rightAlt",
  MetaRight: "rightSuper",
  OSRight: "rightSuper",
};
// `code` が空のときの代わり（92 のほかは左側として扱う）
const MODIFIER_BY_KEYCODE: Record<number, ModifierKey> = {
  16: "leftShift",
  17: "leftControl",
  18: "leftAlt",
  91: "leftSuper",
  224: "leftSuper",
  92: "rightSuper",
};

// メディアキー。`key` から。逆再生は、DOM に名前が無い
const MEDIA_BY_KEY: Record<string, MediaKey> = {
  MediaPlay: "play",
  MediaPause: "pause",
  MediaPlayPause: "playPause",
  MediaStop: "stop",
  MediaFastForward: "fastForward",
  MediaRewind: "rewind",
  MediaTrackNext: "trackNext",
  MediaTrackPrevious: "trackPrevious",
  MediaRecord: "record",
  AudioVolumeDown: "lowerVolume",
  AudioVolumeUp: "raiseVolume",
  AudioVolumeMute: "muteVolume",
};

// テンキーの記号。`code` から
const KEYPAD_BY_CODE: Record<string, KeypadKey> = {
  NumpadDecimal: "decimal",
  NumpadDivide: "divide",
  NumpadMultiply: "multiply",
  NumpadSubtract: "subtract",
  NumpadAdd: "add",
  NumpadEnter: "enter",
  NumpadEqual: "equal",
  NumpadComma: "separator",
};
// Num Lock が切れているとき、テンキーは矢印などの keyCode になる
const KEYPAD_NAV_BY_KEYCODE: Record<number, KeypadKey> = {
  37: "left",
  39: "right",
  38: "up",
  40: "down",
  33: "pageUp",
  34: "pageDown",
  36: "home",
  35: "end",
  45: "insert",
  46: "delete",
  12: "begin",
};

function keypadKey(ev: KeyEventLike): KeypadKey | undefined {
  if (!ev.code.startsWith("Numpad")) return undefined;
  if (ev.code === "NumpadEnter") return "enter";
  const nav = KEYPAD_NAV_BY_KEYCODE[ev.keyCode];
  if (nav !== undefined) return nav;
  const digit = /^Numpad(\d)$/.exec(ev.code);
  if (digit) return digit[1] as KeypadKey;
  return KEYPAD_BY_CODE[ev.code];
}

/**
 * DOM のキーボードイベントを、端末に渡すキー入力に直す。`kind` は、keydown なら `press`
 * （`ev.repeat` が true なら `repeat`）、keyup なら `release`。結果を `Terminal.encodeKey` に渡すと、
 * 端末のいまのモードに応じたバイト列になる。
 *
 * 渡すキーが無いときは `undefined`: dead key の途中、字を作る macOS の Option（`macOptionIsMeta` が
 * false のときの Option だけを押した字のキー）、どのキーか決められないイベント。
 *
 * - キーは `keyCode` と `code` から決める。字のキーは、いまの配列で Shift なしで出す字。US 配列での位置
 *   （`baseLayout`）は `KeyboardEvent.code` から決める。
 * - 修飾キーは Shift・Alt・Control・Super（`metaKey`）と、`getModifierState` で分かる Super・Hyper・Caps Lock・
 *   Num Lock の状態を入れる。DOM は Windows キーと Command を Meta と呼ぶので、kitty の Meta は見分けられず、
 *   Super になる。
 * - iOS の矢印（`keyCode` が 0 で `key` が `UIKeyInputUpArrow` など）は、修飾キーなしの矢印にする。
 * - 確定した字（`text`）は、印字できる 1 コードポイントの `ev.key`。離したときと、Option を Alt として
 *   使うときは空。
 * - IME の変換中のキー、Windows の AltGr、アプリのショートカットを除くのは、呼ぶ側（`KeyHandler`）。
 */
export function keyEventFromDom(
  ev: KeyEventLike,
  kind: KeyEvent["kind"],
  platform: KeyPlatform,
): KeyEvent | undefined {
  const modifiers =
    (ev.shiftKey ? KEY_MODIFIER_SHIFT : 0) |
    (ev.altKey ? KEY_MODIFIER_ALT : 0) |
    (ev.ctrlKey ? KEY_MODIFIER_CTRL : 0) |
    (ev.metaKey || ev.getModifierState?.("Super") ? KEY_MODIFIER_SUPER : 0) |
    (ev.getModifierState?.("Hyper") ? KEY_MODIFIER_HYPER : 0) |
    (ev.getModifierState?.("CapsLock") ? KEY_MODIFIER_CAPS_LOCK : 0) |
    (ev.getModifierState?.("NumLock") ? KEY_MODIFIER_NUM_LOCK : 0);
  const of = (key: Key): KeyEvent => ({ key, kind, modifiers, text: "" });

  // 修飾キーそのもの
  if (ev.key === "AltGraph") return of({ type: "modifier", key: "isoLevel3Shift" });
  // 配列の設定で決まるキーなので、位置（`code`）は左右を決めるのにだけ使う
  if (ev.key === "Hyper") {
    return of({ type: "modifier", key: ev.code.endsWith("Right") ? "rightHyper" : "leftHyper" });
  }
  const modifier =
    MODIFIER_BY_CODE[ev.code] ?? (ev.code ? undefined : MODIFIER_BY_KEYCODE[ev.keyCode]);
  if (modifier !== undefined) return of({ type: "modifier", key: modifier });
  if (ev.code === "ContextMenu") return of({ type: "menu" });

  const media = MEDIA_BY_KEY[ev.key];
  if (media !== undefined) return of({ type: "media", key: media });

  // テンキー
  const keypad = keypadKey(ev);
  if (keypad !== undefined) {
    const text = kind === "release" ? undefined : singleChar(ev.key);
    return { ...of({ type: "keypad", key: keypad }), text: text ?? "" };
  }

  const named = KEY_BY_KEYCODE[ev.keyCode];
  if (named !== undefined) return of({ type: named });
  // F1〜F24
  if (ev.keyCode >= 112 && ev.keyCode <= 135) {
    return of({ type: "function", number: ev.keyCode - 111 });
  }
  if (ev.keyCode === 0) {
    const arrow = IOS_ARROWS[ev.key];
    if (arrow !== undefined) return { ...of({ type: arrow }), modifiers: 0 };
  }

  // 字を打つキー
  const option = platform.isMac && ev.altKey;
  if (option && !platform.macOptionIsMeta && !ev.ctrlKey && !ev.metaKey) return undefined;
  const optionAsAlt = option && platform.macOptionIsMeta;
  const tk = textKey(ev, optionAsAlt);
  if (!tk) return undefined;
  const typed = kind === "release" || optionAsAlt ? undefined : singleChar(ev.key);
  // どのキーか分からない字だけのイベント（keyCode 0 で code が空）
  if (ev.code === "" && ev.keyCode === 0) {
    return { ...of({ type: "unidentified" }), text: typed ?? "" };
  }
  return {
    key: { type: "char", char: tk.char },
    kind,
    modifiers,
    shifted: tk.shifted,
    baseLayout: tk.baseLayout,
    text: typed ?? "",
  };
}

const KINDS: Record<KeyEvent["kind"], WasmKeyEventKind> = {
  press: WasmKeyEventKind.Press,
  repeat: WasmKeyEventKind.Repeat,
  release: WasmKeyEventKind.Release,
};
const FORMS: Record<WasmKeyEncoding, KeyEncoding["form"]> = {
  [WasmKeyEncoding.None]: "none",
  [WasmKeyEncoding.Text]: "text",
  [WasmKeyEncoding.Legacy]: "legacy",
  [WasmKeyEncoding.Kitty]: "kitty",
};

/** WASM の `encode_key` に渡すキーの種類と、その中の値・テンキー・修飾キー・メディアキー。 */
function keyArgs(
  key: Key,
): [
  WasmKeyKind,
  number,
  WasmKeypadKey | undefined,
  WasmModifierKey | undefined,
  WasmMediaKey | undefined,
] {
  switch (key.type) {
    case "char":
      return [
        WasmKeyKind.Char,
        key.char.codePointAt(0) ?? 0,
        undefined,
        undefined,
        undefined,
      ];
    case "unidentified":
      return [WasmKeyKind.Unidentified, 0, undefined, undefined, undefined];
    case "function":
      return [WasmKeyKind.Function, key.number, undefined, undefined, undefined];
    case "keypad":
      return [WasmKeyKind.Keypad, 0, KEYPAD_KEYS[key.key], undefined, undefined];
    case "modifier":
      return [WasmKeyKind.Modifier, 0, undefined, MODIFIER_KEYS[key.key], undefined];
    case "media":
      return [WasmKeyKind.Media, 0, undefined, undefined, MEDIA_KEYS[key.key]];
    default:
      return [NAMED_KEYS[key.type], 0, undefined, undefined, undefined];
  }
}

/** WASM の `WasmTerminal` のうち、キー入力をバイト列にする入口。 */
interface KeyEncoder {
  encode_key(
    kind: WasmKeyEventKind,
    key: WasmKeyKind,
    value: number,
    keypad: WasmKeypadKey | undefined,
    modifier: WasmModifierKey | undefined,
    media: WasmMediaKey | undefined,
    modifiers: number,
    shifted: number,
    baseLayout: number,
    text: string,
  ): Uint8Array;
}

/** `Terminal.encodeKey` の中身。WASM の `encode_key` に数と文字列で渡し、結果を形とバイト列に分ける。 */
export function encodeKeyWith(core: KeyEncoder, event: KeyEvent): KeyEncoding {
  const out = core.encode_key(
    KINDS[event.kind],
    ...keyArgs(event.key),
    event.modifiers & 0xff,
    event.shifted?.codePointAt(0) ?? 0,
    event.baseLayout?.codePointAt(0) ?? 0,
    event.text,
  );
  // `subarray` は、作ったばかりの小さな配列に対しては写すより 10 倍ほど遅い（バッファーを外に出すため）
  return {
    form: FORMS[out[0] as WasmKeyEncoding] ?? "none",
    data: out.slice(1),
  };
}
