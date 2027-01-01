import {
  compositionEnd,
  compositionStart,
  compositionUpdate,
  INPUT_TEXTAREA_SELECTION_CSS,
  inputTextareaStyle,
  keyDown,
  keyInput,
  keyPress,
  keyUp,
  leaveComposition,
  readNow,
  resetKeys,
  type Composition,
  type CompositionViewLike,
  type KeyHandler,
} from "../input.js";

/**
 * 見えない `textarea`（キー・変換・貼り付け・フォーカスを受ける）と、変換中の字を見せる要素を作り、
 * 欄の要素 `el` に足す。
 */
export function addInputElements(
  doc: Document,
  el: HTMLElement,
  macDesktop: boolean,
  colors: { background: string; foreground: string },
): { textarea: HTMLTextAreaElement; view: CompositionViewLike } {
  const textarea = createInputTextarea(doc, macDesktop);
  const { element: viewEl, view } = createCompositionView(
    doc,
    colors.background,
    colors.foreground,
  );
  el.append(textarea, viewEl);
  if (macDesktop) {
    // 欄の要素の中に置くので、Shadow DOM の中で開いたときにも効く
    const style = doc.createElement("style");
    style.textContent = INPUT_TEXTAREA_SELECTION_CSS;
    el.append(style);
  }
  return { textarea, view };
}

/**
 * `textarea` にフォーカスを当てる。`textarea` はカーソルの位置にあるので、カーソルが表示範囲の外にあるとき、
 * ページがそこまでスクロールしないようにする。
 */
export function focusTextarea(textarea: HTMLTextAreaElement | undefined): void {
  textarea?.focus({ preventScroll: true });
}

/** `bindTextarea` が呼ぶもの。 */
interface TextareaHost {
  /** `textarea` が画面の中で動いていたら、macOS の入力の表示（あ / A）の位置を求め直させる。 */
  checkMove(): void;
  /** 修飾キーではないキーを押した（利用者が操作した）。 */
  keyPressed(): void;
  /** 貼り付ける。 */
  paste(text: string): void;
  /** フォーカスを得た・失った。 */
  setFocused(focused: boolean): void;
}

/** `textarea` と欄の要素の、キー・変換・貼り付け・フォーカスのイベントを受ける。戻り値は後始末。 */
export function bindTextarea(
  textarea: HTMLTextAreaElement,
  el: HTMLElement,
  keys: KeyHandler,
  composition: Composition,
  host: TextareaHost,
): () => void {
  const removers: (() => void)[] = [];
  const on = <E extends Event>(
    target: EventTarget,
    type: string,
    f: (ev: E) => void,
    capture = false,
  ) => {
    const h = f as EventListener;
    target.addEventListener(type, h, capture);
    removers.push(() => target.removeEventListener(type, h, capture));
  };
  on<KeyboardEvent>(
    textarea,
    "keydown",
    (e) => {
      host.checkMove();
      // 修飾キーだけでは、利用者が操作したとは数えない
      if (!["Shift", "Control", "Alt", "Meta"].includes(e.key)) {
        host.keyPressed();
      }
      void keyDown(keys, e);
    },
    true,
  );
  on<KeyboardEvent>(
    textarea,
    "keyup",
    (e) => {
      host.checkMove();
      keyUp(keys, e);
    },
    true,
  );
  on<KeyboardEvent>(textarea, "keypress", (e) => void keyPress(keys, e), true);
  on<InputEvent>(textarea, "input", (e) => void keyInput(keys, e), true);
  on<CompositionEvent>(textarea, "compositionstart", () =>
    compositionStart(composition),
  );
  on<CompositionEvent>(textarea, "compositionupdate", (e) =>
    compositionUpdate(composition, e.data),
  );
  on<CompositionEvent>(textarea, "compositionend", () =>
    compositionEnd(composition),
  );
  const onPaste = (e: ClipboardEvent) => {
    e.stopPropagation();
    e.preventDefault();
    const text = e.clipboardData?.getData("text/plain");
    if (text) host.paste(text);
  };
  on<ClipboardEvent>(textarea, "paste", onPaste);
  on<ClipboardEvent>(el, "paste", onPaste);
  on<FocusEvent>(textarea, "focus", () => {
    host.checkMove();
    // フォーカスを失ったことの報告がまだなら、先に済ませる
    readNow(composition);
    host.setFocused(true);
  });
  on<FocusEvent>(textarea, "blur", () => {
    resetKeys(keys);
    leaveComposition(composition, () => host.setFocused(false));
  });
  // 欄を押したら、フォーカスは `textarea` へ（押した先に動かさない）。マウスの報告や選択は #10
  on<MouseEvent>(el, "mousedown", (e) => {
    if (e.target !== textarea) e.preventDefault();
    focusTextarea(textarea);
  });
  return () => {
    for (const remove of removers) remove();
  };
}

/** キーと変換を受ける、見えない `textarea`（見えなくする方法は `inputTextareaStyle` に書いた）。 */
function createInputTextarea(
  doc: Document,
  macDesktop: boolean,
): HTMLTextAreaElement {
  const textarea = doc.createElement("textarea");
  textarea.className = "coneko-term-input";
  textarea.setAttribute("aria-label", "Terminal input");
  textarea.setAttribute("autocorrect", "off");
  textarea.setAttribute("autocapitalize", "off");
  textarea.setAttribute("autocomplete", "off");
  textarea.setAttribute("spellcheck", "false");
  textarea.setAttribute("wrap", "off");
  textarea.tabIndex = 0;
  Object.assign(textarea.style, inputTextareaStyle(macDesktop));
  return textarea;
}

/** 変換中の字を見せる要素と、変換（`Composition`）が使う見え方。 */
function createCompositionView(
  doc: Document,
  background: string,
  color: string,
): { element: HTMLElement; view: CompositionViewLike } {
  const element = doc.createElement("div");
  element.className = "coneko-term-composition";
  Object.assign(element.style, {
    display: "none",
    position: "absolute",
    whiteSpace: "nowrap",
    zIndex: "1",
    background,
    color,
    // 変換中だと分かるように、字と同じ色の下線を引く。`text-decoration` の線は漢字の下の端に重なることがあり、`border` は
    // 要素を 1 セルより高くするので、セルの内側の一番下に影で引く（画面の一番下の行でも切れない）
    boxShadow: "inset 0 -1px currentColor",
  });
  const view: CompositionViewLike = {
    get textContent() {
      return element.textContent;
    },
    set textContent(v) {
      element.textContent = v;
    },
    style: element.style,
    getBoundingClientRect: () => element.getBoundingClientRect(),
    show: () => void (element.style.display = "inline-block"),
    hide: () => void (element.style.display = "none"),
  };
  return { element, view };
}
