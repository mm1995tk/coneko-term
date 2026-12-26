// キーボードと IME の入力を受ける部分。xterm.js 6.0.0 の `CoreBrowserTerminal` の
// `_keyDown`・`_keyPress`・`_inputEvent` と `CompositionHelper` の動きに合わせる。
// DOM の要素そのものではなく、使う部分だけの形（`TextareaLike` など）に頼るので、DOM の無い
// テストでも動かせる。

import {
  keyEventFromDom,
  KITTY_REPORT_EVENT_TYPES,
  type KeyEncoding,
  type KeyEvent,
  type KeyEventLike,
} from "./key-event.js";

/** 位置と大きさを決めるのに使う `style` の部分。 */
interface StyleLike {
  left: string;
  top: string;
  width: string;
  height: string;
  lineHeight: string;
  fontFamily: string;
  fontSize: string;
}

/** 見えない `textarea` のうち、ここで使う部分。 */
interface TextareaLike {
  value: string;
  readonly style: StyleLike;
  /** あれば、`nudge` で選択範囲を動かすのに使う（値の終わりの後ろへ動かし、値の終わりへ戻す）。 */
  setSelectionRange?(start: number, end: number): void;
  /**
   * あれば、`textarea` にフォーカスがあるかを、根（文書か Shadow DOM の根）の `activeElement` で見るのに使う
   * （無ければ、あるとみなす）。文書の `activeElement` は、Shadow DOM の中では外側の要素になる。
   */
  getRootNode?(): object;
}

/** 変換中の字を見せる要素のうち、ここで使う部分。 */
export interface CompositionViewLike {
  textContent: string | null;
  readonly style: StyleLike;
  getBoundingClientRect(): { width: number; height: number };
  show(): void;
  hide(): void;
}

/** 変換中の字を出す位置（欄の左上からの CSS ピクセル）。見せないなら `undefined`。 */
export interface CompositionAnchor {
  left: number;
  top: number;
  cellWidth: number;
  cellHeight: number;
}

/**
 * 変換（IME）の間は送らず、確定した字を送るための状態（`createComposition` で作る）。変換中の字は、
 * カーソルの位置に見せる。xterm.js の `CompositionHelper` と同じ流れ。
 */
export interface Composition {
  readonly textarea: TextareaLike;
  readonly view: CompositionViewLike;
  /** 確定した字を送る。 */
  readonly send: (data: string) => void;
  /** 変換中の字と `textarea` を置く位置。 */
  readonly anchor: () => CompositionAnchor | undefined;
  readonly font: () => { family: string; size: number };
  /** `textarea` の値が変わるのを待って `f` を呼ぶ（既定は `setTimeout(f, 0)`）。 */
  readonly schedule: (f: () => void) => void;
  /** 変換中か。 */
  composing: boolean;
  /** 確定した字を、`textarea` の値が変わるのを待って送るところか。 */
  sending: boolean;
  /** 変換中の字の、`textarea` の値の中の位置。 */
  readonly position: { start: number; end: number };
  /** `textarea` の値が変わるのを待っている読み取り（`readLater`）。古い順。 */
  readonly unread: (() => void)[];
  /** dead key を押して、組み合わせる字を待っているか。変換として確定したら下ろす。 */
  unprocessedDeadKey: boolean;
}

/** 変換の状態を作る。 */
export function createComposition(
  textarea: TextareaLike,
  view: CompositionViewLike,
  send: (data: string) => void,
  anchor: () => CompositionAnchor | undefined,
  font: () => { family: string; size: number },
  schedule: (f: () => void) => void = (f) => void setTimeout(f, 0),
): Composition {
  return {
    textarea,
    view,
    send,
    anchor,
    font,
    schedule,
    composing: false,
    sending: false,
    position: { start: 0, end: 0 },
    unread: [],
    unprocessedDeadKey: false,
  };
}

/**
 * `textarea` の値が変わるのを待って `read` を呼ぶ。待っている間は `textarea` の値を消さないこと
 * （`forgetCommitted` を使う）。
 */
function readLater(c: Composition, read: () => void): void {
  c.unread.push(read);
  c.schedule(() => {
    const i = c.unread.indexOf(read);
    if (i < 0) return; // `readNow` で済んでいる
    c.unread.splice(i, 1);
    read();
  });
}

/** 待っている読み取りを、古い順に今する。値がもう変わっているとき（次のキーが来たときなど）に呼ぶ。 */
export function readNow(c: Composition): void {
  for (let read = c.unread.shift(); read; read = c.unread.shift()) read();
}

/** `compositionstart`。 */
export function compositionStart(c: Composition): void {
  // 変換の前に打った字を先に送る。確定した字の読み取りは、次の変換が始まっても続けて待てる
  if (!c.sending) readNow(c);
  c.composing = true;
  c.position.start = c.textarea.value.length;
  c.position.end = c.position.start;
  c.view.textContent = "";
  c.view.show();
}

/** `compositionupdate`。 */
export function compositionUpdate(c: Composition, data: string): void {
  c.view.textContent = data;
  placeCompositionElements(c);
  c.schedule(() => {
    c.position.end = c.textarea.value.length;
  });
}

/** `compositionend`。 */
export function compositionEnd(c: Composition): void {
  finalizeComposition(c, true);
}

/**
 * キーが押されたとき、変換のためのキーなら `false`（呼ぶ側は何もしない）、
 * 普通のキーなら `true`。変換の途中で普通のキーが来たら、先に変換を確定する。
 */
function compositionKeyDown(c: Composition, ev: KeyDownLike): boolean {
  if (c.composing || c.sending) {
    // 20 は CapsLock、229 は変換中のキー
    if (ev.keyCode === 20 || ev.keyCode === 229) return false;
    // 修飾キーだけなら変換を続ける
    if (ev.keyCode === 16 || ev.keyCode === 17 || ev.keyCode === 18) {
      return false;
    }
  }
  if (c.composing) {
    // Cmd（Windows キー）だけなら変換を続ける。Cmd+Tab で離れて戻ると、変換の続きができるブラウザーがある（WebKit）。
    // ここで確定した字を送ると、戻って確定したときに同じ字をもう一度送ってしまう
    if (ev.key === "Meta") return false;
    // 変換中の字のキーを、本物の keyCode で知らせるブラウザーがある（macOS の Firefox で、dead key のあとの字）。
    // 打った字は、変換の字として来る
    if (ev.isComposing && isTextKey(ev)) return false;
  }
  // Enter などで、コマンドが走る前に、ここまでに打った字と変換の字を送る
  readNow(c);
  if (c.composing) finalizeComposition(c, false);
  if (ev.keyCode === 229) {
    // 変換の字ではない字（数字や記号）が、IME が有効なまま打たれた
    handleAnyTextareaChanges(c);
    return false;
  }
  return true;
}

/** 字を打つキーか（dead key も含む）。`key` の名前は、英字の大文字で始まる 2 字以上（`Enter`、`F1` など）。 */
function isTextKey(ev: KeyEventLike): boolean {
  if (ev.ctrlKey || ev.metaKey) return false;
  return ev.key === "Dead" || !/^[A-Z][A-Za-z0-9]+$/.test(ev.key);
}

function finalizeComposition(c: Composition, waitForPropagation: boolean): void {
  c.view.hide();
  c.composing = false;
  c.unprocessedDeadKey = false;
  if (!waitForPropagation) {
    const input = c.textarea.value.substring(c.position.start, c.position.end);
    // このあとに来る `compositionend` で、同じ字を二重に送らない
    c.position.start = c.position.end;
    c.send(input);
    return;
  }
  // 前に確定した字の読み取りがまだなら、それがここまでを一緒に読む
  if (c.sending) return;
  // 多くのブラウザーで、composition のイベントは `textarea` の値が変わる前に来る。
  // `compositionend` の `data` はあてにならないので、一度待って値を読む
  const { start } = c.position;
  c.sending = true;
  readLater(c, () => {
    c.sending = false;
    const input = c.composing
      ? c.textarea.value.substring(start, c.position.start)
      : c.textarea.value.substring(start);
    if (input.length > 0) c.send(input);
  });
}

/**
 * 送り終えて `textarea` に残っている字を消す。Cmd を押したキーの既定の動き（Cmd+← や Cmd+A）は、残った字の
 * 中でカーソルや選択範囲を動かす。そのまま変換すると、確定した字が終わりに足されず、違う字を送ってしまう。
 * 変換中の字と、まだ読んでいない字があれば、何もしない（消すと、変換が取り消されたり、字を送れなくなったりする）。
 */
export function forgetCommitted(c: Composition): void {
  if (!c.composing && c.unread.length === 0) c.textarea.value = "";
}

/**
 * `textarea` がフォーカスを失った。打ち終えた字を送ってから、`textarea` の字を消して `left` を呼ぶ（フォーカスを
 * 失ったことの報告を、字のあとに送る）。変換中の字は、`blur` の前に確定するブラウザーと、すぐ後に確定する
 * ブラウザーがあるので、どちらも値が変わるのを待つ。それでも変換が続いていれば、確定したときに送る。
 */
export function leaveComposition(c: Composition, left: () => void): void {
  const leave = () => {
    readNow(c);
    forgetCommitted(c);
    left();
  };
  if (c.composing || c.unread.length > 0) readLater(c, leave);
  else leave();
}

function handleAnyTextareaChanges(c: Composition): void {
  const oldValue = c.textarea.value;
  readLater(c, () => {
    const newValue = c.textarea.value;
    if (newValue.length > oldValue.length) c.send(newValue.replace(oldValue, ""));
    else if (newValue.length < oldValue.length) c.send("\x7f");
    else if (newValue !== oldValue) c.send(newValue);
  });
}

/**
 * `textarea` が画面の中で動いたとき、macOS が入力の表示（あ / A）を出す位置を求め直すように促す。
 * WebKit（WKWebView）は、選択範囲の矩形を UI プロセスへ送り直すのを、選択範囲・値・スタイルの
 * 適用が変わったときにしかしない。レイアウトで要素が動いただけでは送らず、同じ位置に選択範囲を
 * 置き直しても何もしない。そこで、値の終わりに字を 1 つ足して選択範囲を本当に動かし、すぐ元に戻す。
 * コードから値を変えても `input` イベントは来ないので、PTY には何も送らない。
 * フォーカスが無いときは何もしない（WebKit は送らず、フォーカスを得たときに自分で送り直す）。
 */
export function nudgeTextarea(c: Composition): void {
  // 変換中に値や選択範囲を変えると、変換中の字が確定や取り消しになるブラウザーがある
  if (c.composing) return;
  const ta = c.textarea;
  if (!ta.setSelectionRange) return;
  const root: { activeElement?: unknown } | undefined = ta.getRootNode?.();
  if (root && root.activeElement !== ta) return;
  const v = ta.value;
  ta.value = v + " ";
  ta.setSelectionRange(v.length + 1, v.length + 1);
  ta.value = v;
  ta.setSelectionRange(v.length, v.length);
}

/**
 * `textarea` を、いつもカーソルの位置に置く（macOS の入力の表示（あ / A）や IME の候補の窓が、
 * カーソルの近くに出る）。変換中は、変換の字もカーソルの位置へ動かす。
 * カーソルが見えないとき（さかのぼって見ているとき）は、動かさない。
 */
export function placeCompositionElements(
  c: Composition,
  dontRecurse = false,
): void {
  const a = c.anchor();
  if (!a) {
    if (c.composing && !dontRecurse) {
      c.schedule(() => placeCompositionElements(c, true));
    }
    return;
  }
  const ts = c.textarea.style;
  ts.left = `${a.left}px`;
  ts.top = `${a.top}px`;
  if (!c.composing) {
    // xterm.js と同じく 1 セルにする。0x0 だと動かない IME がある
    ts.width = `${Math.max(a.cellWidth, 1)}px`;
    ts.height = `${Math.max(a.cellHeight, 1)}px`;
    ts.lineHeight = `${a.cellHeight}px`;
    return;
  }
  const f = c.font();
  const vs = c.view.style;
  vs.left = `${a.left}px`;
  vs.top = `${a.top}px`;
  vs.height = `${a.cellHeight}px`;
  vs.lineHeight = `${a.cellHeight}px`;
  vs.fontFamily = f.family;
  vs.fontSize = `${f.size}px`;
  const b = c.view.getBoundingClientRect();
  // 1x1 より小さいと動かない IME がある
  ts.width = `${Math.max(b.width, 1)}px`;
  ts.height = `${Math.max(b.height, 1)}px`;
  ts.lineHeight = `${b.height}px`;
  if (!dontRecurse) c.schedule(() => placeCompositionElements(c, true));
}

/** 画面の中の位置（CSS ピクセル）。 */
interface Point {
  left: number;
  top: number;
}

/**
 * `textarea` の、画面の中の位置が変わったかを見るための状態（`createHostMoveWatcher` で作る）。変わったら
 * `onMoved` を呼ぶ（大きさだけの変化は数えない）。置いた要素ごと動いたときも、カーソルのセルへ `textarea` を
 * 動かしたときも数える。動いたことを知らせる決まったイベントが無いので、
 * キーやフォーカスや画面の更新のたびに `checkHostMove` を呼ぶ。
 */
export interface HostMoveWatcher {
  readonly position: () => Point;
  readonly onMoved: () => void;
  /** 前回の `checkHostMove` で読んだ位置。まだ読んでいなければ `undefined`。 */
  last: Point | undefined;
}

/** 位置を見る状態を作る。 */
export function createHostMoveWatcher(
  position: () => Point,
  onMoved: () => void,
): HostMoveWatcher {
  return { position, onMoved, last: undefined };
}

/**
 * `textarea` の今の位置を読み、前回の `checkHostMove` から変わっていれば `onMoved` を呼ぶ。
 * 最初の呼び出しでは位置を覚えるだけで、知らせない（作ったときに一度呼んでおくと、その後の動きを見逃さない）。
 */
export function checkHostMove(w: HostMoveWatcher): void {
  const p = w.position();
  const last = w.last;
  w.last = { left: p.left, top: p.top };
  if (last && (last.left !== p.left || last.top !== p.top)) w.onMoved();
}


/** `KeyHandler` が読む、プラットフォームと端末。 */
export interface KeyHandlerHost {
  /** PTY へ送る（ユーザーが打った入力として）。キーのバイト列は `Uint8Array`、字は文字列で渡す。 */
  send(data: string | Uint8Array): void;
  /**
   * キー入力を、端末のいまのモード（DECCKM と kitty のフラグ）に応じたバイト列にする。送りはしない。
   * `Terminal` を使うなら `(event) => terminal.encodeKey(event)`。
   */
  encodeKey(event: KeyEvent): KeyEncoding;
  /** kitty keyboard protocol のいまのフラグ。離したことを送るキーを覚えるかどうかに使う。 */
  keyboardFlags(): number;
  /** 表示位置を `n` ページ動かす（負で上）。 */
  scrollPages(n: number): void;
  /** 一番下へ戻す（`scrollOnUserInput` が true のとき）。 */
  scrollToBottom(): void;
  readonly isMac: boolean;
  readonly isWindows: boolean;
  readonly macOptionIsMeta: boolean;
  /** `false` を返すと、ターミナルはそのキーを処理しない（xterm.js の `attachCustomKeyEventHandler`）。 */
  customKeyHandler(): ((ev: KeyboardEvent) => boolean) | undefined;
}

/**
 * dead key のすぐ後に押した、字を打たないキー（Enter・Ctrl+C など）。dead key だけの字は、このキーの keypress で
 * 来る。`send` は、その字を待っている間だけあり、字のあとにキーを送る。送ったあとも、キー自身の字の keypress を
 * 送らないように残しておく。
 */
interface AfterDeadKey {
  readonly key: string;
  send?: () => void;
}

/** イベントのうち、ここで触る部分。 */
type KeyDownLike = KeyEventLike & {
  readonly type?: string;
  readonly isComposing?: boolean;
  readonly timeStamp?: number;
  preventDefault(): void;
  stopPropagation(): void;
};

const NOT_ENCODED: KeyEncoding = { form: "none", data: new Uint8Array(0) };

/**
 * `textarea` の `keydown`・`keypress`・`keyup`・`input` と変換のイベントを受けて、送るものを決めるための状態
 * （`createKeyHandler` で作る）。キーを送るバイト列は、端末（`KeyHandlerHost.encodeKey`）が決める。ここは DOM に
 * 固有の決まり（IME、dead key、字を打つ Option・AltGr、字を keydown と keypress のどちらで送るか、離したことを
 * 送るキーの記録、Shift+PageUp のスクロール）を受け持つ。xterm.js 6.0.0 の `CoreBrowserTerminal` と同じ流れ。
 */
export interface KeyHandler {
  readonly host: KeyHandlerHost;
  readonly textarea: TextareaLike;
  readonly composition: Composition;
  keyDownSeen: boolean;
  keyPressHandled: boolean;
  /** AltGr を押しているか。 */
  altGraphDown: boolean;
  /**
   * 押したことを送ったキー。離したことを端末に渡すのは、これに入っているキーだけ。変換の確定の Enter のように、
   * 押したのを送っていないキーの離すだけを送ってしまわないため。値は、字を打つキーとして覚えたか
   * （押したことを字のまま keydown・keypress・input で送ったキー。kitty は、この場合も離すを `CSI` の形で送る）
   */
  readonly pressed: Map<string, boolean>;
  /** dead key のすぐ後に押した、字を打たないキー。次の keydown まで残す。 */
  afterDeadKey: AfterDeadKey | undefined;
  /**
   * 変換の途中の keydown で送ったキー。macOS の Firefox は、変換を確定するキー（dead key のあとの Enter など）の
   * keydown を、確定の前と後に 1 回ずつ、同じ `timeStamp` で出す。2 回目を送らないように、次の keydown まで残す。
   */
  sentInComposition: Pick<KeyDownLike, "key" | "timeStamp"> | undefined;
  /** 直近の keydown のキー（keypress・input の字を、どのキーが打ったか結びつける）。変換のキーと、macOS の Cmd を押したキーでは null */
  lastDown: string | null;
}

/** キーの入力の状態を作る。 */
export function createKeyHandler(
  host: KeyHandlerHost,
  textarea: TextareaLike,
  composition: Composition,
): KeyHandler {
  return {
    host,
    textarea,
    composition,
    keyDownSeen: false,
    keyPressHandled: false,
    altGraphDown: false,
    pressed: new Map(),
    afterDeadKey: undefined,
    sentInComposition: undefined,
    lastDown: null,
  };
}

function cancel(ev: { preventDefault(): void; stopPropagation(): void }): void {
  ev.preventDefault();
  ev.stopPropagation();
}

/** macOS の Option（`macOptionIsMeta` が false のとき）と、Windows の AltGr は、字を打つキー。 */
function isThirdLevelShift(h: KeyHandlerHost, ev: KeyDownLike): boolean {
  const thirdLevel =
    (h.isMac && !h.macOptionIsMeta && ev.altKey && !ev.ctrlKey && !ev.metaKey) ||
    (h.isWindows && ev.altKey && ev.ctrlKey && !ev.metaKey) ||
    (h.isWindows && !!ev.getModifierState?.("AltGraph"));
  if (ev.type === "keypress") return thirdLevel;
  // 矢印や Backspace などは、keydown では三段目のシフトとして扱わない
  return thirdLevel && (!ev.keyCode || ev.keyCode > 47);
}

/** `keydown`。 */
export function keyDown(k: KeyHandler, ev: KeyDownLike): boolean | undefined {
  const sent = k.sentInComposition;
  k.sentInComposition = undefined;
  if (sent && !ev.isComposing && sent.key === ev.key && sent.timeStamp === ev.timeStamp) {
    cancel(ev);
    return false;
  }
  sendAfterDeadKey(k);
  k.afterDeadKey = undefined;
  k.keyDownSeen = true;
  k.lastDown = null;
  const h = k.host;
  if (h.isMac && ev.metaKey) forgetCommitted(k.composition);
  if (ev.key === "AltGraph") k.altGraphDown = true;
  const custom = h.customKeyHandler();
  if (custom && custom(ev as unknown as KeyboardEvent) === false) return false;
  // macOptionIsMeta のとき、Option の変換は使わない
  const ignoreComposition = h.isMac && h.macOptionIsMeta && ev.altKey;
  if (!ignoreComposition && !compositionKeyDown(k.composition, ev)) {
    // 変換のキー。変換中の字は一番下のカーソルの位置に出すので、さかのぼっていたら戻す（xterm.js と同じ）
    h.scrollToBottom();
    return false;
  }
  // Cmd を押したキーは送らない（アプリのショートカットに任せる）。変換の確定のあとで判断する
  if (h.isMac && ev.metaKey) return true;
  k.lastDown = keyId(ev);

  if (!ignoreComposition && ev.key === "Dead") k.composition.unprocessedDeadKey = true;

  const flags = h.keyboardFlags();
  const event = keyEventFromDom(ev, ev.repeat ? "repeat" : "press", h);
  const { form, data } = event ? h.encodeKey(event) : NOT_ENCODED;

  // Shift+PageUp・PageDown は、端末が送らないとき（テンキーの Page Up を kitty の形式で送るとき以外）、
  // 表示位置を 1 ページ動かす
  if (form === "none" && ev.shiftKey && (ev.keyCode === 33 || ev.keyCode === 34)) {
    h.scrollPages(ev.keyCode === 33 ? -1 : 1);
    cancel(ev);
    return false;
  }
  if (isThirdLevelShift(h, ev)) return true;
  const deadKey = k.composition.unprocessedDeadKey;
  const waitsDeadKey = deadKey && form !== "none" && canWaitDeadKey(ev);
  if (!waitsDeadKey && stopsDefault(ev, form, h.isMac)) cancel(ev);
  // macOS 以外で Alt を押した dead key は、Alt つきのキーとして扱い（送るものは無い）、変換の途中の印を下ろす。
  // 下ろさないと、既定の動きを止めて変換が始まらなかったとき、来ない字を次のキーで待ってしまう
  // （xterm.js と同じ扱い）
  if (form === "none" && !h.isMac && ev.altKey && !ev.metaKey && ev.key === "Dead") {
    k.composition.unprocessedDeadKey = false;
  }
  if (form === "none" || (form === "text" && !sendsTextOnKeyDown(ev))) return true;
  // dead key と組み合わせた字と、AltGr を押している間の字も、keypress・input に任せる（矢印や Esc など、
  // 字を打たないキーと、Ctrl・Alt を押したキーは送る）。kitty の `CSI` の形で送るキーは、ここで送る
  if (
    form !== "kitty" &&
    ((deadKey && form === "text") ||
      (k.altGraphDown && ev.key.length === 1 && !ev.ctrlKey && !ev.altKey))
  ) {
    k.composition.unprocessedDeadKey = false;
    return true;
  }
  const send = () => {
    // xterm.js と同じく、Ctrl+C と Enter のあとは `textarea` に字をためない
    if (
      (data.length === 1 && (data[0] === 0x03 || data[0] === 0x0d)) ||
      ev.keyCode === 13 ||
      (ev.ctrlKey && ev.keyCode === 67)
    ) {
      k.textarea.value = "";
    }
    rememberPress(k, ev, flags);
    h.send(data);
  };
  if (deadKey) endDeadKey(k, ev);
  if (waitsDeadKey && k.afterDeadKey) {
    holdForDeadKey(k, k.afterDeadKey, send);
    return true;
  }
  send();
  cancel(ev);
  if (ev.isComposing) k.sentInComposition = { key: ev.key, timeStamp: ev.timeStamp };
  return false;
}

/**
 * 送らないときも既定の動きを止めるキーか: kitty の形式で送るキー、従来の形式の Tab（Shift なし）・Enter・Esc、
 * macOS 以外の Alt+dead key（US 配列の Alt+N・E・U などが変換の途中の字になるのを止める。
 * https://github.com/xtermjs/xterm.js/issues/3725 ）
 */
function stopsDefault(ev: KeyEventLike, form: KeyEncoding["form"], isMac: boolean): boolean {
  return (
    form === "kitty" ||
    (form === "legacy" &&
      (ev.keyCode === 13 || ev.keyCode === 27 || (ev.keyCode === 9 && !ev.shiftKey))) ||
    isAltDeadKey(ev, isMac)
  );
}

/**
 * 字そのままを送るキーを、keydown で送るか。送るのは、1 字（UTF-16 の 1 単位）になるキーだけ。空白や、keyCode の
 * 無い字は keypress・input に任せる。大文字も keypress で処理する（CapsLock のとき小文字が打てない macOS の IME
 * への対策）。
 */
function sendsTextOnKeyDown(ev: KeyEventLike): boolean {
  const c = ev.key.charCodeAt(0);
  return ev.keyCode >= 48 && ev.key.length === 1 && !(c >= 65 && c <= 90);
}

/**
 * dead key のあとの、字を打たないキー。dead key だけの字がここで決まるキーなら、印を下ろす。矢印のように字の
 * keypress が無いキーのあとは、dead key が次の字を待ち続けるので、印を残す。
 */
function endDeadKey(k: KeyHandler, ev: KeyEventLike): void {
  if (ev.key.length !== 1 && ![8, 9, 13, 27].includes(ev.keyCode)) return;
  k.composition.unprocessedDeadKey = false;
  k.afterDeadKey = { key: ev.key };
}

/** `send` を、dead key だけの字の keypress のあとまで待たせる。その keypress が来ないブラウザーでも、キーは送る。 */
function holdForDeadKey(k: KeyHandler, after: AfterDeadKey, send: () => void): void {
  after.send = send;
  k.composition.schedule(() => {
    if (k.afterDeadKey?.send === send) sendAfterDeadKey(k);
  });
}

/**
 * dead key だけの字の keypress を、既定の動きを止めずに待てるキーか（Enter・Backspace・Esc・Ctrl+C）。
 * Tab のフォーカスの移動や、Ctrl+R の再読み込みのように、既定の動きがターミナルの外に及ぶキーは止める。
 */
function canWaitDeadKey(ev: KeyEventLike): boolean {
  return (
    [8, 13, 27].includes(ev.keyCode) ||
    (ev.keyCode === 67 && ev.ctrlKey && !ev.shiftKey && !ev.altKey && !ev.metaKey)
  );
}

/** dead key だけの字を待っていたキーを送る。 */
function sendAfterDeadKey(k: KeyHandler): void {
  const send = k.afterDeadKey?.send;
  if (!k.afterDeadKey || !send) return;
  k.afterDeadKey.send = undefined;
  send();
}

/** keydown で押したことを送ったキーを覚える（離したことを送るため）。 */
function rememberPress(k: KeyHandler, ev: KeyDownLike, flags: number): void {
  // 字を打つキー（小文字、Ctrl+a の `\x01`、Alt+a の `ESC a` など）は、押したときのフラグによらず覚える。
  // ほかのキー（矢印、Esc、修飾キーだけ…）は、押したときに離したことを報告するフラグ（2）が有効だったものだけ
  const text = !ev.metaKey && [...ev.key].length === 1;
  if (text || flags & KITTY_REPORT_EVENT_TYPES) k.pressed.set(keyId(ev), text);
}

/**
 * 押したままフォーカスを失うと keyup が来ないので、`textarea` の blur で呼ぶ。キーの途中の印を全部下ろす
 * （残すと、戻ったあとの最初のキーが来ない字を待ったり、キーを通らずに入った字が送られなかったりする）。
 */
export function resetKeys(k: KeyHandler): void {
  sendAfterDeadKey(k);
  k.afterDeadKey = undefined;
  k.pressed.clear();
  k.altGraphDown = false;
  k.keyDownSeen = false;
  k.keyPressHandled = false;
  k.lastDown = null;
  k.composition.unprocessedDeadKey = false;
}

/** `keyup`。 */
export function keyUp(k: KeyHandler, ev: KeyDownLike): void {
  sendAfterDeadKey(k);
  k.keyDownSeen = false;
  if (ev.key === "AltGraph") k.altGraphDown = false;
  const h = k.host;
  const custom = h.customKeyHandler();
  if (custom && custom(ev as unknown as KeyboardEvent) === false) return;
  k.keyPressHandled = false;
  // 離す（kitty のフラグ 2）。押したことを送ったキーだけ。どの形で送るか・送らないかは端末が決める
  const id = keyId(ev);
  const wasText = k.pressed.get(id);
  if (wasText === undefined) return;
  k.pressed.delete(id);
  if (!(h.keyboardFlags() & KITTY_REPORT_EVENT_TYPES)) return;
  // 変換の途中の keyup は送らない（変換の動きは変えない）
  if (k.composition.composing || ev.keyCode === 229) return;
  // 字を打つ修飾（macOS の Option・Windows の AltGr）。kitty は離すのとき、Option を Alt として
  // 送り、AltGr は修飾に出さない（Linux）。押すは字のまま送るので、ここは離すだけの扱い
  let source: KeyEventLike = ev;
  let isMac = h.isMac;
  if (wasText && isThirdLevelShift(h, ev)) {
    if (h.isWindows) {
      source = withValues(ev, { ctrlKey: false, altKey: false });
    } else {
      // Option で変わった字（å）ではなく、押したキー（a）で送る（kitty と同じ）。
      // `keyEventFromDom` は macOS の Option を字のキーとして除くので、離すに限って除かせない
      source = withValues(ev, { key: "" });
      isMac = false;
    }
  }
  const event = keyEventFromDom(source, "release", {
    isMac,
    macOptionIsMeta: h.macOptionIsMeta,
  });
  if (!event) return;
  const { data } = h.encodeKey(event);
  if (data.length > 0) h.send(data);
}

/** `keypress`。 */
export function keyPress(
  k: KeyHandler,
  ev: KeyDownLike & {
    readonly charCode: number;
    readonly which?: number | null;
  },
): boolean {
  k.keyPressHandled = false;
  const custom = k.host.customKeyHandler();
  if (custom && custom(ev as unknown as KeyboardEvent) === false) return false;
  // 送らないキー（Cmd を押したキーなど）は止めない。macOS の WKWebView は、keypress が止められると
  // キーを「ページが処理した」と見なし、メニューのキーの割り当て（Cmd+V の貼り付けなど）に送らない
  let key: number;
  if (ev.charCode) key = ev.charCode;
  else if (ev.which === null || ev.which === undefined) key = ev.keyCode;
  else if (ev.which !== 0 && ev.charCode !== 0) key = ev.which;
  else return false;
  const text = String.fromCharCode(key);
  const after = k.afterDeadKey;
  if (after && (key < 0x20 || key === 0x7f || text === after.key)) {
    // キー自身の字。キーは keydown の形で送る
    cancel(ev);
    sendAfterDeadKey(k);
    return true;
  }
  if (
    !key ||
    (!after &&
      (ev.altKey ||
        ev.ctrlKey ||
        ev.metaKey ||
        ev.getModifierState?.("Super") ||
        ev.getModifierState?.("Hyper")) &&
      !isThirdLevelShift(k.host, ev))
  ) {
    return false;
  }
  cancel(ev);
  // 変換の字をまだ読んでいなければ、先に送る
  if (!k.composition.composing) readNow(k.composition);
  k.host.send(text);
  if (after) sendAfterDeadKey(k);
  else if (k.lastDown) k.pressed.set(k.lastDown, true);
  k.keyPressHandled = true;
  k.composition.unprocessedDeadKey = false;
  return true;
}

/** `input` イベント。絵文字の IME など、keydown・keypress を通らない字を送る。 */
export function keyInput(
  k: KeyHandler,
  ev: {
    readonly data: string | null;
    readonly inputType: string;
    readonly composed: boolean;
    preventDefault(): void;
    stopPropagation(): void;
  },
): boolean {
  if (ev.data && ev.inputType === "insertText" && (!ev.composed || !k.keyDownSeen)) {
    if (k.keyPressHandled) return false;
    k.composition.unprocessedDeadKey = false;
    k.host.send(ev.data);
    if (k.keyDownSeen && k.lastDown) k.pressed.set(k.lastDown, true);
    cancel(ev);
    return true;
  }
  return false;
}


/** `ev` のうち `keyEventFromDom` が読む値を写し、一部を差し替える。 */
function withValues(ev: KeyEventLike, values: Partial<KeyEventLike>): KeyEventLike {
  return {
    keyCode: ev.keyCode,
    key: ev.key,
    code: ev.code,
    shiftKey: ev.shiftKey,
    altKey: ev.altKey,
    ctrlKey: ev.ctrlKey,
    metaKey: ev.metaKey,
    ...values,
  };
}

/** macOS 以外で、Alt を押した英字の位置のキーが dead key になったか（`keyCode` が英字のものは除く）。 */
function isAltDeadKey(ev: KeyEventLike, isMac: boolean): boolean {
  return (
    !isMac &&
    ev.key === "Dead" &&
    ev.altKey &&
    !ev.metaKey &&
    ev.code.startsWith("Key") &&
    !(ev.keyCode >= 65 && ev.keyCode <= 90)
  );
}

/** 押したキーと離したキーを結びつける印。 */
function keyId(ev: KeyEventLike): string {
  return ev.code || String(ev.keyCode);
}

/** `navigator` から、macOS か・Windows かを決める（xterm.js の `Browser.isMac`・`isWindows`）。 */
export function detectPlatform(): { isMac: boolean; isWindows: boolean } {
  const nav = (globalThis as { navigator?: Navigator }).navigator;
  const platform = nav?.platform ?? "";
  const ua = nav?.userAgent ?? "";
  return {
    isMac: ["Macintosh", "MacIntel", "MacPPC", "Mac68K"].includes(platform),
    isWindows: ["Windows", "Win16", "Win32", "WinCE"].includes(platform) || /Windows/.test(ua),
  };
}

/**
 * macOS のデスクトップか。iPadOS の Safari も `platform` が `MacIntel` になるので、触れる点が
 * 無いこと（`maxTouchPoints` が 0）も見る。
 */
export function detectMacDesktop(): boolean {
  const nav = (globalThis as { navigator?: Navigator }).navigator;
  return detectPlatform().isMac && (nav?.maxTouchPoints ?? 0) === 0;
}

/**
 * キーと変換を受ける、見えない `textarea` の `style`。
 *
 * macOS のデスクトップでは `opacity: 0` を使わない。WebKit（WKWebView・Safari）は、選択範囲を持つ
 * 要素が透明（親まで掛け合わせた `opacity` が 0.01 未満）か、見える矩形が空（幅か高さが 0）のとき、
 * 入力モードの表示（A / あ）などのカーソルの横の表示を隠す。そこで、字・背景・キャレット・枠を
 * 透明にして見えなくし、大きさは 1px にする。`textarea` は `z-index` が負なので、canvas
 * （`z-index: auto`）より先に描かれる。canvas は renderer が行ごとに背景の色で塗るので、カーソルの
 * セルに置いた `textarea` は（変換中の下線なども）canvas の下に隠れる。ホストが `.coneko-term` に
 * 重なりの基準（stacking context）を作っても、この順は変わらない。
 *
 * それ以外（iOS・iPadOS を含む）は `opacity: 0` のまま。iOS・iPadOS の WebKit は同じ判定で、
 * 隠した入力の要素のキャレットや選択のつまみを出さないようにしている。
 */
export function inputTextareaStyle(macDesktop: boolean): Record<string, string> {
  const common = {
    position: "absolute",
    left: "0",
    top: "0",
    padding: "0",
    border: "0",
    margin: "0",
    zIndex: "-5",
    whiteSpace: "nowrap",
    overflow: "hidden",
    resize: "none",
  };
  if (!macDesktop) return { ...common, width: "0", height: "0", opacity: "0" };
  return {
    ...common,
    width: "1px",
    height: "1px",
    color: "transparent",
    background: "transparent",
    caretColor: "transparent",
    outline: "none",
    appearance: "none",
  };
}

/**
 * macOS のデスクトップで、見えない `textarea` の選択範囲の色も透明にする CSS。
 * `style` 属性には `::selection` を書けないので、`<style>` で入れる。
 */
export const INPUT_TEXTAREA_SELECTION_CSS =
  ".coneko-term-input::selection { color: transparent; background: transparent; }";
