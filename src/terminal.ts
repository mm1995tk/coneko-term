import {
  WasmColorChange,
  WasmCursorShape,
  WasmEventKind,
  WasmMouseAction,
  WasmMouseButton,
  WasmSelection,
  WasmTerminal,
  WasmWheelAction,
} from "./wasm/coneko_term_wasm.js";
import { getMemory } from "./memory.js";
import { encodeKeyWith, type KeyEncoding, type KeyEvent } from "./key-event.js";
import {
  checkHostMove,
  createComposition,
  createHostMoveWatcher,
  createKeyHandler,
  detectMacDesktop,
  detectPlatform,
  forgetCommitted,
  nudgeTextarea,
  placeCompositionElements,
  type Composition,
  type CompositionAnchor,
  type HostMoveWatcher,
  type KeyHandlerHost,
} from "./input.js";
import {
  createCanvasRenderer,
  proposeDimensions as proposeFit,
  type CanvasRenderer,
  type CellSize,
  type RenderOptions,
  type RenderSource,
} from "./renderer.js";
import { rowText, rowView, type RowView } from "./rows.js";
import {
  createScreenElement,
  snapToPixelGrid,
  watchFonts,
  watchPixelRatio,
  type CanvasShift,
} from "./terminal/canvas.js";
import {
  clipboardReadRequestOf,
  clipboardWriteRequestOf,
  type ClipboardItem,
  type ClipboardReadError,
  type ClipboardReadRequest,
  type ClipboardWriteRequest,
  type ClipboardWriteStatus,
} from "./terminal/clipboard.js";
import {
  dndEventOf,
  dropDataFormParts,
  dropRequestParts,
  operationBits,
  operationCode,
  type DndErrorName,
  type DndEvent,
  type DndLocation,
  type DndOperation,
  type DndOperations,
  type DropDataForm,
  type DropRequest,
} from "./terminal/dnd.js";
import {
  fileTransferEventOf,
  fileTransferListingParts,
  type FileTransferErrorName,
  type FileTransferEvent,
  type FileTransferListing,
} from "./terminal/file-transfer.js";
import {
  bindPointer,
  bindWheel,
  clampCell,
  clampedRightHalf,
  domButton,
  dragButton,
  heldButtons,
  hoverOf,
  modifierBits,
  pixelOf,
  pointerInput as pointerInputOf,
  pressOf,
  releasedWithoutUp,
  urlPressOf,
  wheelButton,
  type Hover,
  type MouseInput,
  type PointerInput,
  type Press,
  type WheelInput,
} from "./terminal/mouse.js";
import {
  notificationOf,
  notificationQueryParts,
  type NotificationSupport,
  type TerminalNotification,
} from "./terminal/notification.js";
import {
  programStatusOf,
  programStatusRecords,
  type ProgramStatus,
  type ProgramStatusChange,
} from "./terminal/program-status.js";
import {
  createScrollbar,
  resolveScrollbarWidth,
  type Scrollbar,
} from "./terminal/scrollbar.js";
import {
  bindCopy,
  cellIndex,
  cellSide,
  clickKind,
  SELECTION_KIND,
  selectionChanged,
  selectionMark,
  selectionRangeOf,
  selectionSpanOf,
  type SelectionMark,
  type SelectionRange,
} from "./terminal/selection.js";
import { addInputElements, bindTextarea, focusTextarea } from "./terminal/textarea.js";
import {
  changedColors,
  paletteOf,
  themeColors,
  type Colors,
  type Theme,
} from "./terminal/theme.js";
import { readUrls, type UrlClick, type VisibleUrl } from "./terminal/urls.js";
import {
  followScrollback,
  resizedViewport,
  resolveScrollback,
  scrollTo,
  visibleOffset,
  wheelAxis,
  wheelSteps,
  WHEEL_IDLE,
  type Scrollback,
  type Viewport,
  type Wheel,
} from "./terminal/viewport.js";

/** 後始末ができるもの。 */
export interface Disposable {
  dispose(): void;
}

/** `createTerminal` に渡す設定。 */
export interface TerminalOptions {
  /**
   * 画面の `http://`・`https://` の URL に、マウスを乗せている間だけ波線を引くか。既定は true。
   * false なら引かない。あとから `setUnderlineUrls` で変えられる。
   */
  underlineUrls?: boolean;
  /** 列の数。既定は 80。 */
  cols?: number;
  /** 行の数。既定は 24。 */
  rows?: number;
  /** 描画に使うフォント（CSS の `font-family`）。既定は `monospace`。 */
  fontFamily?: string;
  /** 字の大きさ（CSS ピクセル）。既定は 15（xterm.js と同じ）。 */
  fontSize?: number;
  /** 行の高さ。字の高さに掛ける倍率（xterm.js と同じ）。既定は 1。 */
  lineHeight?: number;
  /**
   * カーソルを点滅させるか。既定は false。プログラムは `CSI Ps SP q` で変えられ、`CSI 0 SP q`・DECSTR・RIS と
   * `reset()` でこの値に戻る。
   */
  cursorBlink?: boolean;
  /**
   * スクロールバックの行数の上限。既定は 1000。0 なら残さない。`Infinity` などの大きな値なら、メモリの許すかぎり
   * 残す。負の数や数でない値は既定に戻す。
   */
  scrollback?: number;
  /**
   * スクロールバーの幅（CSS ピクセル）。既定は `SCROLLBAR_WIDTH`（14）。
   * 0 を渡すとスクロールバーを出さず、`fit()` も幅を引かない。負の数や数でない値は既定に戻す。
   */
  scrollbarWidth?: number;
  /** テーマ。 */
  theme?: Theme;
  /** ダブルクリックで単語を選ぶときの区切りの字。既定は xterm.js と同じ（空白と ``()[]{}',"`` ）。 */
  wordSeparator?: string;
  /**
   * macOS で Option を Meta（ESC の前置き）として送るか。既定は false（xterm.js と同じ。
   * Option は字を打つキーとして扱う）。
   */
  macOptionIsMeta?: boolean;
  /** キーを打ったとき、さかのぼって見ていたら一番下へ戻すか。既定は true（xterm.js と同じ）。 */
  scrollOnUserInput?: boolean;
}

/** カーソルの状態。 */
export interface CursorState {
  x: number;
  y: number;
  visible: boolean;
  blinking: boolean;
  shape: "block" | "underline" | "bar";
}

/** 追加のカーソル（位置と形）。 */
export interface ExtraCursorState {
  x: number;
  y: number;
  shape: "block" | "underline" | "bar";
}

/**
 * ターミナル（`createTerminal` が作る）。VT のバイト列を `write` で受け、画面の中身を持つ。DOM を使わないので
 * Node.js でも動く（`open` を呼ぶまで DOM に触らない）。`open` すると Canvas 2D で描く。
 * 状態を読むものも関数で、呼んだときの値を返す（`t.cols()` など）。
 */
export interface Terminal {
  /** 作るときに渡した設定（写し）。 */
  readonly options: Readonly<TerminalOptions>;

  /** 列の数。 */
  cols(): number;

  /** 行の数。 */
  rows(): number;

  /** スクロールバックに入っている行の数。 */
  scrollbackLength(): number;

  /** カーソルの状態。 */
  cursor(): CursorState;

  /**
   * 追加のカーソル（kitty の multiple cursors protocol）。上の行から、左の列の順。
   * `shape` は、主のカーソルに従うものも、いまの主のカーソルの形にしてある。
   */
  extraCursors(): ExtraCursorState[];

  /** 代替画面にいるか。 */
  isAlternateScreen(): boolean;

  /**
   * kitty keyboard protocol のいまのフラグ（アプリが `CSI > u` などで決める）。
   * ビットは 1 disambiguate、2 report event types、4 report alternate keys、
   * 8 report all keys as escape codes、16 report associated text。
   */
  keyboardFlags(): number;

  /**
   * データを書く。文字列は UTF-8 にする。データは仕事量で小分けにして処理し、間でブラウザーに
   * 制御を返す。処理は呼んだ順に行い、このデータを処理し終えたら `done` を呼ぶ。
   * `write` から戻った時点では、まだ画面に反映されていない。
   */
  write(data: string | Uint8Array, done?: () => void): void;

  /**
   * キーボードやマウスなどの入力を、返事と同じ出口（`onData`）から出す。
   * 文字列は UTF-8 にする。
   */
  input(data: string | Uint8Array): void;

  /**
   * キー入力を、端末のいまのモードに応じて PTY へ送るバイト列にする。送りはしない（送るときは
   * `data` を `input` に渡す）。形は Rust 本体（`Terminal::encode_key`）が、いまの DECCKM と、いまの画面
   * （主画面・代替画面）の kitty keyboard protocol のフラグを読んで選ぶ。キー入力は `keyEventFromDom` で
   * DOM のイベントから作れる。IME で確定した字は、キー入力ではないので、字のまま `input` に渡す。
   */
  encodeKey(event: KeyEvent): KeyEncoding;

  /**
   * 貼り付ける。改行は `\r` にそろえ（xterm.js と同じ）、bracketed paste（2004）が有効なら
   * `ESC [200~` と `ESC [201~` で囲んで、出口から出す。囲むときは、中身にある囲みの印を除く。
   * 変換は Rust 本体（`Terminal::paste`）がする。`paste` イベントも、これを呼ぶ。
   */
  paste(text: string): void;

  /**
   * キーのイベントを、ターミナルより先に見るハンドラー（xterm.js の `attachCustomKeyEventHandler`）。
   * `false` を返したキーは、ターミナルが処理しない。外すには `undefined`。
   */
  attachCustomKeyEventHandler(
    handler: ((ev: KeyboardEvent) => boolean) | undefined,
  ): void;

  /**
   * PTY へ送るバイト列の出口。問い合わせへの返事（DSR など）と、`input` に渡したものが出る。
   * 渡す `Uint8Array` は聞き手のもの（コピー済み）。
   */
  onData(listener: (data: Uint8Array) => void): Disposable;

  /** 題名が変わった（OSC 0、OSC 2）。 */
  onTitleChange(listener: (title: string) => void): Disposable;

  /** BEL が来た。 */
  onBell(listener: () => void): Disposable;

  /**
   * 通知（kitty の desktop notifications、OSC 99）がそろった。分けて送られた通知は、
   * そろった時点で 1 回だけ呼ぶ。OS の通知を出すのは呼ぶ側。聞き手がいなければ何もしない。
   */
  onNotification(listener: (n: TerminalNotification) => void): Disposable;

  /**
   * プログラムが自分の状態（kitty の Program Status Protocol、OSC 7501）を報告し、記録が変わった、または
   * 消えた。何をどう見せるかは呼ぶ側が決める。消えるのは、`state=clear`、RIS、新しいシェルのプロンプト
   * （OSC 133 の `A`。working・blocked・idle）、窓がフォーカスを得たこととキーを押したこと（done・error）、
   * 記録の数の上限（256）のとき。プロセスの終了は端末の外のことなので、`programStatusProcessExited` で知らせる。
   */
  onProgramStatus(listener: (c: ProgramStatusChange) => void): Disposable;

  /** いま持っている状態の記録。更新が古い順。 */
  programStatus(): ProgramStatus[];

  /** 端末につないだプロセスが終わったことを知らせる。動いている・待っている状態の記録（working・blocked・idle）を消す。 */
  programStatusProcessExited(): void;

  /** アプリケーションが通知を閉じるよう求めた（`p=close`）。`id` は `i`。 */
  onNotificationClose(listener: (id: string) => void): Disposable;

  /**
   * アプリケーションが対応を尋ねた（`p=?`）。`replyNotificationQuery` で答える。
   * `id` は `i`（無ければ空文字列）。
   */
  onNotificationQuery(listener: (id: string) => void): Disposable;

  /**
   * アプリケーションが生きている通知を尋ねた（`p=alive`）。`replyNotificationAlive` で答える。
   */
  onNotificationAlive(listener: (id: string) => void): Disposable;

  /**
   * 通知が押されたことをアプリケーションへ返す（`onData` から出る）。通知の `actions.report` が
   * 真のときだけ呼ぶ。`button` はボタンを押したときの番号（1 始まり）。`id` が空なら `i=0` で送る（仕様）。
   */
  notificationActivated(id: string, button?: number): void;

  /** 通知が閉じられたことを返す。通知の `reportClose` が真のときだけ呼ぶ。 */
  notificationClosed(id: string): void;

  /** `p=?` の問い合わせ（`onNotificationQuery`）に答える。 */
  replyNotificationQuery(id: string, support?: NotificationSupport): void;

  /** `p=alive` の問い合わせ（`onNotificationAlive`）に答える。`ids` はまだ生きている通知の `i`。 */
  replyNotificationAlive(id: string, ids: string[]): void;

  /**
   * クリップボードへの書き込み（kitty の clipboard protocol、OSC 5522、または OSC 52）がそろった。分けて
   * 送られたデータは、そろった時点で 1 回だけ呼ぶ。OS のクリップボードに書くかどうかは呼ぶ側が決め、
   * どちらにしても `replyClipboardWrite` で答える。聞き手がいなければ、`EPERM` で答える。
   */
  onClipboardWrite(listener: (r: ClipboardWriteRequest) => void): Disposable;

  /**
   * クリップボードの読み取りの頼み（OSC 5522 の `type=read`、または OSC 52 の `?`）が来た。読ませるかどうかは呼ぶ側が決め、
   * `replyClipboardReadTypes`・`replyClipboardReadData`・`replyClipboardReadError` のどれかで答える。
   * 聞き手がいなければ、`EPERM`（許されない）で答える。
   */
  onClipboardRead(listener: (r: ClipboardReadRequest) => void): Disposable;

  /**
   * 書き込み（`onClipboardWrite`）に答える。`status` の既定は成功（`DONE`）。
   *
   * クリップボードの頼みへの答えは、どれも 1 つの頼みに 1 度だけ送る。リセットの前の頼みと、答え終わった頼みには、
   * 何も送らない。
   */
  replyClipboardWrite(id: string, status?: ClipboardWriteStatus): void;

  /** 種類の一覧の頼み（`list` が真）に答える。`mimes` が空なら、データの無い OK と DONE だけを返す。 */
  replyClipboardReadTypes(id: string, mimes: string[]): void;

  /**
   * データの頼みに答える。`items` は、頼まれた種類のうち渡せるもの。空なら、データの無い OK と DONE だけを返す。
   * 4096 バイトごとのパケットに分けて送る。
   */
  replyClipboardReadData(id: string, items: ClipboardItem[]): void;

  /** 読み取りの頼みを断る・失敗を知らせる。読ませないなら `EPERM`。 */
  replyClipboardReadError(id: string, error: ClipboardReadError): void;

  /**
   * kitty の drag and drop protocol（OSC 72）のイベントを受ける。種類は `DndEvent` を見ること。
   * OS のドラッグとドロップにつなぐのは呼ぶ側の仕事。聞き手がいないとき、ドロップされたデータの
   * 頼みには `EPERM` で、ドラッグを始める求めにも `EPERM` で答える。
   */
  onDnd(listener: (e: DndEvent) => void): Disposable;

  /**
   * kitty の file transfer protocol（OSC 5113）の、クライアントからの命令を受ける。種類は
   * `FileTransferEvent` を見ること。許すかどうかと、OS のファイルの読み書きは呼ぶ側の仕事で、
   * `replyFileTransfer*`・`refuseFileTransfer` で答える。聞き手がいないとき、`send` と `receive` には
   * `EPERM`（断る）で、`cancel` には `CANCELED` で答える。
   */
  onFileTransfer(listener: (e: FileTransferEvent) => void): Disposable;

  /**
   * 成功の知らせ（`status=OK`）。セッションの始まり（`send`・`receive`）を許すときは `id` だけ。
   * ディレクトリの受け付けと、`end_data` のあとの完了は `fileId`（完了には `size` に書いたバイト数）。
   * 受け取りの一覧を並べ終えたら、`name` にホームディレクトリを付ける。`q` に従って省くことがある。
   */
  replyFileTransferOk(
    id: string,
    opts?: { fileId?: string; size?: number; name?: string },
  ): void;

  /** ファイルを受け付けた（`status=STARTED`）。`rsync` は、署名を送れるとき。 */
  replyFileTransferStarted(id: string, fileId: string, rsync?: boolean): void;

  /** データを書いた（`status=PROGRESS`）。`written` はここまでに書いたバイト数。 */
  replyFileTransferProgress(id: string, fileId: string, written: number): void;

  /** エラーで答える。`fileId` を省くと、セッション全体のエラー。 */
  replyFileTransferError(
    id: string,
    error: FileTransferErrorName,
    opts?: { fileId?: string; message?: string },
  ): void;

  /** セッションの始まりを断る（`EPERM`）。 */
  refuseFileTransfer(id: string): void;

  /** 取り消し（`cancel`）に答える（`status=CANCELED`）。 */
  replyFileTransferCanceled(id: string): void;

  /** 受け取りの一覧に項目を足す。全部並べたら `replyFileTransferOk(id, { name: ホーム })` で終える。 */
  replyFileTransferListing(id: string, entry: FileTransferListing): void;

  /**
   * 受け取るファイルのデータを送る。4096 バイトごとのパケットに分ける。`end` が真なら最後を
   * `end_data` にする（`data` が空でも送る）。圧縮や rsync の差分は、作ったバイト列をそのまま渡す。
   */
  replyFileTransferData(
    id: string,
    fileId: string,
    data: Uint8Array,
    end?: boolean,
  ): void;

  /** プログラムがドロップを受け付けると言っているか。偽の間、`dropMove` などは何もしない。 */
  dropAccepting(): boolean;

  /** プログラムが受け付けると言った MIME の種類（空でもよい）。 */
  dropAcceptedMimes(): string[];

  /**
   * プログラムが渡した機械の ID（ドロップ側）。自分の機械の ID と比べて別の機械なら、
   * `text/uri-list` の答えに `remote: true` を付ける。知らない版の ID は別の機械として扱う。
   */
  dropMachineId(): string | null;

  /**
   * ドラッグが窓の上を動いた。`mimes` はドラッグされているものの MIME の種類。MIME の一覧は、
   * 最初の移動と変わったときだけ PTY へ付ける。空白か制御文字を含む種類・255 字を超える種類・256 個を超えた分は、
   * プログラムに伝えない。受け付けていないとき・位置が負のときは何もせず、false を返す。
   */
  dropMove(
    location: DndLocation,
    mimes: string[],
    allowed?: DndOperations,
  ): boolean;

  /** ドラッグが窓から出た（位置が -1 の移動を送る）。窓の上に無かったときは何もせず、false を返す。 */
  dropLeave(): boolean;

  /**
   * ドロップされた。`mimes` は落とされたものの MIME の種類で、伝えない種類は `dropMove` と同じ。伝えるものが
   * 1 つも無ければ何もせず、false を返す。データの頼みの番号は、この `mimes` の中のものになる。`fromThisWindow` は、
   * ドラッグがこの窓から始まったか（真なら、遠くの機械向けのファイルの読み取りを `EPERM` で断る）。
   */
  dropDrop(
    location: DndLocation,
    mimes: string[],
    allowed?: DndOperations,
    fromThisWindow?: boolean,
  ): boolean;

  /**
   * `dropRequest` に、データで答える。`request` は、受け取ったものをそのまま渡す。終わったドロップの頼みと、
   * 答え終わった頼みには、何も送らない。データは全部を一度に渡す。4096 バイトのパケットに分け、
   * 終わりの空のパケットまで送る。
   */
  replyDropData(
    request: DropRequest,
    form: DropDataForm,
    data: Uint8Array,
  ): void;

  /**
   * `dropRequest` に、エラーで答える。`request` は、受け取ったものをそのまま渡す。`error` は POSIX の記号名。
   * ドロップはここで終わり、`operation` が null の `dropFinished` が来る。答えを待っていたほかの頼みにも、もう
   * 答えられない。
   */
  replyDropError(
    request: DropRequest,
    error: DndErrorName,
    description?: string,
  ): void;

  /** プログラムがドラッグを始められると言っているか。 */
  dragOffersEnabled(): boolean;

  /** プログラムが渡した機械の ID（ドラッグ側）。 */
  dragMachineId(): string | null;

  /**
   * ドラッグの身振りを見つけた。プログラムへ位置を送り、続く申し出を 1 回だけ受ける。申し出ていない
   * とき・ドラッグの途中のときは何もせず、false を返す。
   */
  dragGesture(location: DndLocation): boolean;

  /**
   * `dragStart` に答える: OS のドラッグが始まった。
   *
   * `drag` は、どのドラッグの知らせか（`dragStart` の `drag`）。ここから `requestDragEntry` までの、どの知らせにも
   * 付けられる。終わったドラッグのものなら何もせず、false を返す。省くと、いまのドラッグの知らせになり、
   * 遅れた知らせを次のドラッグのものと取り違えることがある。
   */
  dragStarted(drag?: number): boolean;

  /**
   * `dragStart` に失敗で答える、またはドラッグを止める。すでにユーザーが取り消していたら
   * `EPERM`、画像が大きすぎれば `EFBIG`。ドラッグの状態は捨てる。
   */
  dragError(
    error: DndErrorName,
    description?: string,
    drag?: number,
  ): boolean;

  /** ドラッグが受け入れられた。`index` は、相手が欲しがりそうな MIME の種類（0 始まり）。 */
  dragAccepted(index: number, drag?: number): boolean;

  /** 相手が行いそうな操作が変わった。null は受け付けない。 */
  dragAction(operation: DndOperation | null, drag?: number): boolean;

  /** ドラッグが相手に落とされた。このあと `requestDragData` で、データを頼む。 */
  dragDropped(drag?: number): boolean;

  /** ドラッグが終わった。`canceled` が真ならユーザーが取り消した。ドラッグの状態は捨てる。 */
  dragFinished(canceled?: boolean, drag?: number): boolean;

  /** MIME の種類 `index`（0 始まり）のデータをプログラムに頼む。答えは `dragData` か `dragDataError`。 */
  requestDragData(index: number, drag?: number): boolean;

  /** 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目を頼む。答えは `dragEntry`。 */
  requestDragEntry(index: number, drag?: number): boolean;

  /**
   * OSC の番号 `ident` のハンドラーを登録する（xterm.js の `parser.registerOscHandler` に当たる）。
   * `data` は `OSC ident ;` のあとの文字列（UTF-8）。登録した番号は、ターミナルの内蔵の処理の
   * 代わりにハンドラーが受ける。同じ番号に複数登録できる。
   */
  registerOscHandler(
    ident: number,
    handler: (data: string) => void,
  ): Disposable;

  /** 初期状態に戻す。書き込み待ちのデータは捨てる（`done` は呼ばない）。 */
  reset(): void;

  /** 大きさを変える。 */
  resize(cols: number, rows: number): void;

  /**
   * 欄（`open` に渡した要素）の大きさに合わせて列と行の数を決め、大きさを変える
   * （xterm.js の FitAddon の `fit()` と同じ式。スクロールバーの幅を引く）。
   * 返すのは変えたあとの大きさ。`open` の前や、欄が見えていない（大きさが 0）ときや、
   * フォントの大きさがまだ測れていないときは、何もせず、いまの大きさを返す。
   */
  fit(): { cols: number; rows: number };

  /** `fit()` が使う列と行の数を、変えずに出す。 */
  proposeDimensions(): { cols: number; rows: number } | undefined;

  /** フォーカスがあるか（`setFocused` か、要素のフォーカスで決まる）。 */
  isFocused(): boolean;

  /** ウィンドウの代わりに、フォーカスを得た・失ったことを知らせる。 */
  setFocused(focused: boolean): void;

  /**
   * 欄の要素に付ける。canvas・スクロールバー・見えない `textarea`（フォーカスを受ける）を持つ要素を作り、
   * Canvas 2D で描き始める。字の幅と高さは、フォントを読み終えてから測り直す。
   * 欄の大きさに合わせるには `fit()` を呼ぶ。
   */
  open(host: HTMLElement): void;

  /** セルの大きさ（CSS ピクセル）。`open` の前は `undefined`。 */
  cellSize(): CellSize | undefined;

  /** セルの大きさが変わった（フォントを読み終えた、`devicePixelRatio` が変わった）。`fit()` を呼び直す目印に使う。 */
  onCellSizeChange(listener: (size: CellSize) => void): Disposable;

  /** 実際に使う、さかのぼっている行数。代替画面では常に 0。 */
  viewportOffset(): number;

  /** 一番上に見えている行の番号。0 がスクロールバックの一番古い行で、一番下を見ているときは `scrollbackLength`。 */
  viewportY(): number;

  /** 一番下を見ているか（新しい出力に付いていく状態）。 */
  isAtBottom(): boolean;

  /** `n` 行ぶん動かす。負の数で上（古い方）、正の数で下。 */
  scrollLines(n: number): void;

  /** 一番上に見える行を `line`（0 がスクロールバックの一番古い行）にする。 */
  scrollToLine(line: number): void;

  /** 一番古い行へ。 */
  scrollToTop(): void;

  /** 一番下へ。 */
  scrollToBottom(): void;

  /** 表示位置が変わった。引数は新しい `viewportY`。 */
  onScroll(listener: (viewportY: number) => void): Disposable;

  /**
   * プログラムが OSC 22（kitty の mouse pointer shapes）で決めた、ポインターの形。CSS の `cursor` の値で、
   * 決まっていなければ `undefined`。マウスの報告が有効かどうかには関わらない。
   * `open` した要素の `cursor` には、これが自動で反映される。
   */
  pointerShape(): string | undefined;

  /**
   * cmd（macOS）/ Windows キーを押しながら、クリックで開ける URL の上にマウスがあるか。
   * 真の間、`open` した要素の `cursor` は `pointer`（指の形）になる（OSC 22 で決めた形より優先）。
   * `handleMouse` に渡した最後の位置と修飾キー（`open` した要素なら、キーの押し離しも）で決まる。
   * マウスの報告が有効なときは、クリックが URL にならない（Shift を押したときだけ URL になる）ので、同じ条件にする。
   */
  hoveringUrl(): boolean;

  /** `open` で作った要素。`open` の前は `undefined`。 */
  hostElement(): HTMLElement | undefined;

  /** 見えない `textarea` にフォーカスを当てる（ページはスクロールしない）。`open` の前は何もしない。 */
  focus(): void;

  /** フォーカスを外す。`open` の前は何もしない。 */
  blur(): void;

  /** 画像の配置の並び。`PLACEMENT_STRIDE` 個ずつで、1 つの並びは `ImagePlacement` の順。 */
  readPlacements(): Float64Array;

  /** 変わった行（見えている画面の行番号）を返し、「変わった」の印を消す。 */
  takeDirtyRows(): number[];

  /** 見えている画面の `y` 行目のセル。 */
  readRow(y: number): RowView;

  /** スクロールバックの `i` 行目（0 が一番古い）のセル。 */
  readScrollbackRow(i: number): RowView;

  /** 見えている画面の `y` 行目の字（空のセルは空白）。末尾の空白は残す。 */
  getRowText(y: number): string;

  /** 選択範囲が変わった（広げた、消えた、書き込みで行がずれた）。 */
  onSelectionChange(listener: () => void): Disposable;

  /** 選択があるか。 */
  hasSelection(): boolean;

  /**
   * 選択範囲。位置は、スクロールバックの一番古い行を 0 とした行と列で、`end` は含まない
   * （代替画面では画面の 0 行目が 0）。選択が無ければ `undefined`。
   */
  getSelectionRange(): SelectionRange | undefined;

  /**
   * 選択した字。折り返しでつながった行は改行を入れずにつなぎ、行末の空のセルは捨てる。
   * 選択が無ければ空文字列。
   */
  getSelection(): string;

  /** 全部（スクロールバックも）を選ぶ。 */
  selectAll(): void;

  /** 選択を消す。 */
  clearSelection(): void;

  /**
   * 選択した字をクリップボードのデータに入れる（`copy` イベントの `clipboardData` を渡す）。
   * 選択が無ければ何もせず `false`。`open` した要素は、自分で `copy` イベントを受けて
   * これを呼ぶ（xterm.js と同じ）ので、ふつうは呼ばなくてよい。
   */
  copySelection(data: { setData(format: string, data: string): void }): boolean;

  /**
   * マウスを乗せている URL に波線を引くか。既定は true。マウスを乗せていない URL と、
   * シェルが入力を受けている行（プロンプトとコマンド）の URL には、いつも引かない。
   */
  underlineUrls(): boolean;

  /** マウスを乗せている URL に波線を引くかを変える（`underlineUrls`）。 */
  setUnderlineUrls(on: boolean): void;

  /**
   * いま見えている画面の URL と位置の一覧。`http://` と `https://` で始まるものだけ。
   * 折り返した URL は 1 つにまとめ、行ごとの区間（`segments`）に分ける。
   */
  getVisibleUrls(): VisibleUrl[];

  /**
   * URL の上で左ボタンを押して、動かさずに離したときに知らせる。URL と、押していた修飾キーを渡す。
   * URL を開く処理はしない（聞き手がする）。マウスの報告が有効でも、Shift を押していれば届く。
   */
  onUrlClick(listener: (e: UrlClick) => void): Disposable;

  /** マウスの報告が有効か（アプリが `CSI ? 1000 h` などで頼んだ）。 */
  mouseReporting(): boolean;

  /**
   * ポインターのイベントを渡す。`open` した要素は、自分で DOM のイベントを受けて、これを呼ぶ。
   *
   * - マウスの報告が有効なら、押した・離した・動かした（ボタンを押したまま、または何も押さずに。
   *   モードによる）を PTY へ送るバイト列にして、`onData` の出口から出す。Shift を押して押した
   *   ときは報告せず、選択になる（xterm.js と同じ）。
   * - そうでなければ、左ボタンのドラッグで範囲、ダブルクリックで単語、トリプルクリックで行を選ぶ。
   *   Shift を押してクリックすると、いまの選択を広げる。
   *
   * 押してから離すまでは、押したときに決めた側が受け持つ。受け持った（ブラウザーの既定の動きを
   * 止めてよい）ときは `true`。`move` の `buttons` で押したボタンが離れていれば、そこで離したことにする。
   * 報告している間に別のボタンも押したら、ボタンごとに押した・離したを報告し、全部離すまで受け持つ。
   * 選択している間は、左ボタンを離すまで受け持ち、ほかのボタンは無視する。離したボタンは `up` の `button` で見分ける。
   */
  handleMouse(ev: MouseInput): boolean;

  /**
   * ホイールのイベントを渡す。`open` した要素は、自分で DOM のイベントを受けて、これを呼ぶ。
   *
   * 報告するか矢印キーにするか（端末のモードによる判断）とバイト列は、Rust 本体（`Terminal::report_wheel`）が
   * 決める。ここは、ピクセルから行・列の数への換算と端数、軸の固定、履歴の表示位置を受け持つ。
   *
   * - マウスの報告が有効なら、動かした行の数だけホイールとして報告する（1 行に満たない動きは
   *   次に回す。Shift つきでも報告する）。
   * - 代替画面でマウスの報告が無効なら、動かした行の数だけ上下の矢印キーを送る
   *   （アプリケーションカーソルキーなら `ESC O A`、そうでなければ `ESC [ A`。kitty keyboard protocol の
   *   フラグがあっても変わらない）。
   * - 通常の画面なら、表示位置を動かす。
   *
   * 何もしないのは、報告が無効で軸が横のとき、軸が縦で `deltaY` が 0 のとき、報告が無効で Shift つきの縦のとき。ブラウザーの既定の動きを
   * 止めてよいときは `true`。
   *
   * 横の動き（`deltaX`）は、マウスの報告が有効なときだけ、横のホイール（SGR の 66 / 67）として報告する
   * （報告が無効なときは使わない）。一続きの動き（トラックパッドの 1 回の指の動きと、その慣性）の
   * 最初のイベントで `|deltaX|` と `|deltaY|` の大きい方（同じなら縦）を軸に決め、
   * {@link WHEEL_GESTURE_GAP_MS} 以上イベントが空くまで、反対の軸は捨てる。ただし、反対の軸の量が今の軸の
   * {@link WHEEL_SWITCH_RATIO} 倍より大きいイベントが {@link WHEEL_SWITCH_COUNT} 回続けて来たら、軸を切り替える
   * （横から間を空けず縦へ動かしたとき、固定が外れないままになるのを防ぐ）。
   */
  handleWheel(ev: WheelInput): boolean;

  /** 後始末をする。書き込み待ちのデータは捨てる（`done` は呼ばない）。 */
  dispose(): void;
}

const DEFAULT_FONT_FAMILY = "monospace";
const DEFAULT_FONT_SIZE = 15;

/**
 * コアを 1 回呼ぶときの仕事量の予算（`write_budgeted`）。仕事量は、読んだバイト数ではなく、動かした
 * セルや行の数などで数えるので、短いシーケンスで長くかかる入力でも、1 回の呼び出しは短い時間で戻る。
 * 1 回に渡すバイト数もこの値まで（1 バイトは仕事量 1 以上）。値は、`scripts/measure-write.mjs` で
 * 測って決めた: 1 回の呼び出しが、ふつうの入力で 1 ミリ秒より短い。`crates/coneko-term` の
 * `budget_bench` の `BUDGET` と同じ値にしておく。
 */
const WORK_BUDGET = 16 * 1024;
/** 続けて処理する時間（ミリ秒）。これを超えたらブラウザーに制御を返す。 */
const SLICE_MS = 8;

interface WriteJob {
  bytes: Uint8Array;
  offset: number;
  done?: () => void;
}

const sleep0 = () => new Promise<void>((r) => setTimeout(r, 0));

const decoder = new TextDecoder();
const encoder = new TextEncoder();

/** 聞き手の集まり。`on*` で足し、返した `Disposable` で外す。 */
interface Listeners {
  data: Set<(data: Uint8Array) => void>;
  title: Set<(title: string) => void>;
  bell: Set<() => void>;
  notification: Set<(n: TerminalNotification) => void>;
  notificationClose: Set<(id: string) => void>;
  notificationQuery: Set<(id: string) => void>;
  notificationAlive: Set<(id: string) => void>;
  clipboardWrite: Set<(r: ClipboardWriteRequest) => void>;
  clipboardRead: Set<(r: ClipboardReadRequest) => void>;
  dnd: Set<(e: DndEvent) => void>;
  fileTransfer: Set<(e: FileTransferEvent) => void>;
  programStatus: Set<(c: ProgramStatusChange) => void>;
  scroll: Set<(viewportY: number) => void>;
  cellSize: Set<(size: CellSize) => void>;
  selection: Set<() => void>;
  urlClick: Set<(e: UrlClick) => void>;
}

/**
 * `createTerminal` が作ったターミナルの状態。ターミナルの関数は、どれもこれを読み書きする。
 * 公開しない（テストは `stateOf` で読む）。
 */
interface TerminalState {
  readonly options: Readonly<TerminalOptions>;
  /** 本体。`dispose` のあとは `core` で触らない。 */
  readonly wasm: WasmTerminal;
  /** 選択の状態（Rust の `coneko_term::screen::selection::Selection`）。このターミナルの表示が 1 つ持つ。 */
  readonly selection: WasmSelection;
  readonly listeners: Listeners;
  /** 番号ごとの OSC のハンドラー（`registerOscHandler`）。 */
  readonly oscHandlers: Map<number, Set<(data: string) => void>>;
  /** 書き込み待ちのデータ。 */
  readonly queue: WriteJob[];
  /** 後始末（`open` で足す）。 */
  readonly cleanups: (() => void)[];
  /** 書き込み待ちのデータを処理している間か。 */
  pumping: boolean;
  disposed: boolean;
  /** いまの色。プログラムが OSC で変えた色も入る。 */
  colors: Colors;
  focused: boolean;
  /** 主画面の表示位置。 */
  viewport: Viewport;
  /** ホイールの一続きの動きと端数。 */
  wheel: Wheel;
  /** 押してから離すまで、マウスのイベントを受け持つもの。 */
  press?: Press;
  /** マウスが最後にいた位置と、そのときの cmd・Shift。cmd を押して URL の上にいる間、ポインターを指の形にするのに使う。 */
  hoverAt?: Hover;
  /** 前に聞き手に知らせた選択。 */
  lastSelection: SelectionMark;
  /** マウスを乗せている URL に波線を引くか（`underlineUrls`）。 */
  urlUnderline: boolean;
  /** いま波線を引いている URL の目印。変わったら描き直す。 */
  hoverUnderlineKey?: string;
  /** 同じ URL がかかる行（通し番号）。 */
  hoverUnderlineRows: number[];
  customKeyHandler?: (ev: KeyboardEvent) => boolean;
  /** 欄の要素（`open` に渡したもの）。 */
  host?: HTMLElement;
  /** `open` で作った要素。 */
  element?: HTMLElement;
  renderer?: CanvasRenderer;
  scrollbar?: Scrollbar;
  textarea?: HTMLTextAreaElement;
  composition?: Composition;
  hostMove?: HostMoveWatcher;
  hostMoveScheduled: boolean;
  /** 直前に canvas をずらした量（CSS ピクセル）。変わったときだけ書く。 */
  snapped: CanvasShift;
}

/** 作ったターミナルの状態。テストが中を読むのに使う。 */
const states = new WeakMap<Terminal, TerminalState>();

/** `createTerminal` で作ったターミナルの状態（テストが使う。公開しない）。 */
export function stateOf(t: Terminal): TerminalState {
  const s = states.get(t);
  if (!s) throw new Error("coneko-term: not a terminal made by createTerminal");
  return s;
}

/**
 * ターミナルを作る。VT のバイト列を `write` で受け、画面の中身を持つ。DOM を使わないので
 * Node.js でも動く（`open` を呼ぶまで DOM に触らない）。`open` すると Canvas 2D で描く。
 *
 * 使う前に `init()` を呼ぶこと。
 */
export function createTerminal(options: TerminalOptions = {}): Terminal {
  const s = createState(options);
  const t: Terminal = {
    options: s.options,
    cols: () => cols(s),
    rows: () => rows(s),
    scrollbackLength: () => scrollbackLength(s),
    cursor: () => cursor(s),
    extraCursors: () => extraCursors(s),
    isAlternateScreen: () => core(s).is_alt_screen(),
    keyboardFlags: () => core(s).keyboard_flags(),
    write: (data, done) => write(s, data, done),
    input: (data) => input(s, data),
    encodeKey: (event) => encodeKeyWith(core(s), event),
    paste: (text) => paste(s, text),
    attachCustomKeyEventHandler: (handler) => {
      s.customKeyHandler = handler;
    },
    onData: (l) => addListener(s.listeners.data, l),
    onTitleChange: (l) => addListener(s.listeners.title, l),
    onBell: (l) => addListener(s.listeners.bell, l),
    onNotification: (l) => addListener(s.listeners.notification, l),
    onProgramStatus: (l) => addListener(s.listeners.programStatus, l),
    programStatus: () => programStatus(s),
    programStatusProcessExited: () => {
      core(s).program_status_drop_running();
      flush(s);
    },
    onNotificationClose: (l) => addListener(s.listeners.notificationClose, l),
    onNotificationQuery: (l) => addListener(s.listeners.notificationQuery, l),
    onNotificationAlive: (l) => addListener(s.listeners.notificationAlive, l),
    notificationActivated: (id, button) =>
      answer(s, (c) =>
        c.notification_activated(id, button && button > 0 ? button : 0),
      ),
    notificationClosed: (id) => answer(s, (c) => c.notification_closed(id)),
    replyNotificationQuery: (id, support = {}) =>
      answer(s, (c) =>
        c.notification_query_reply(id, ...notificationQueryParts(support)),
      ),
    replyNotificationAlive: (id, ids) =>
      answer(s, (c) => c.notification_alive_reply(id, ids)),
    onClipboardWrite: (l) => addListener(s.listeners.clipboardWrite, l),
    onClipboardRead: (l) => addListener(s.listeners.clipboardRead, l),
    replyClipboardWrite: (id, status = "DONE") =>
      answer(s, (c) => c.clipboard_write_reply(id, status)),
    replyClipboardReadTypes: (id, mimes) =>
      answer(s, (c) => c.clipboard_read_reply_types(id, mimes)),
    replyClipboardReadData: (id, items) =>
      answer(s, (c) => {
        for (const item of items) c.clipboard_reply_item(item.mime, item.data);
        c.clipboard_read_reply_data(id);
      }),
    replyClipboardReadError: (id, error) =>
      answer(s, (c) => c.clipboard_read_reply_error(id, error)),
    onDnd: (l) => addListener(s.listeners.dnd, l),
    onFileTransfer: (l) => addListener(s.listeners.fileTransfer, l),
    replyFileTransferOk: (id, opts = {}) =>
      answer(s, (c) =>
        c.file_transfer_ok(id, opts.fileId ?? "", opts.size, opts.name),
      ),
    replyFileTransferStarted: (id, fileId, rsync = false) =>
      answer(s, (c) => c.file_transfer_started(id, fileId, rsync)),
    replyFileTransferProgress: (id, fileId, written) =>
      answer(s, (c) => c.file_transfer_progress(id, fileId, written)),
    replyFileTransferError: (id, error, opts = {}) =>
      answer(s, (c) =>
        c.file_transfer_error(id, opts.fileId ?? "", error, opts.message ?? ""),
      ),
    refuseFileTransfer: (id) => answer(s, (c) => c.file_transfer_refuse(id)),
    replyFileTransferCanceled: (id) =>
      answer(s, (c) => c.file_transfer_canceled(id)),
    replyFileTransferListing: (id, entry) =>
      answer(s, (c) =>
        c.file_transfer_listing(id, ...fileTransferListingParts(entry)),
      ),
    replyFileTransferData: (id, fileId, data, end = false) =>
      answer(s, (c) => c.file_transfer_data(id, fileId, data, end)),
    dropAccepting: () => core(s).drop_accepting(),
    dropAcceptedMimes: () => core(s).drop_accepted_mimes(),
    dropMachineId: () => core(s).drop_machine_id() ?? null,
    dropMove: (location, mimes, allowed = { copy: true, move: true }) =>
      ask(s, (c) =>
        c.drop_move(
          location.x,
          location.y,
          location.pixelX,
          location.pixelY,
          mimes,
          operationBits(allowed),
        ),
      ),
    dropLeave: () => ask(s, (c) => c.drop_leave()),
    dropDrop: (
      location,
      mimes,
      allowed = { copy: true, move: true },
      fromThisWindow = false,
    ) =>
      ask(s, (c) =>
        c.drop_drop(
          location.x,
          location.y,
          location.pixelX,
          location.pixelY,
          mimes,
          operationBits(allowed),
          fromThisWindow,
        ),
      ),
    replyDropData: (request, form, data) =>
      answer(s, (c) => {
        const [kind, a, b, drop] = dropRequestParts(request);
        const [code, handle, remote] = dropDataFormParts(form);
        c.drop_data_reply(kind, a, b, drop, code, handle, remote, data);
      }),
    replyDropError: (request, error, description = "") =>
      answer(s, (c) => {
        const [kind, a, b, drop] = dropRequestParts(request);
        c.drop_error_reply(kind, a, b, drop, error, description);
      }),
    dragOffersEnabled: () => core(s).drag_offers_enabled(),
    dragMachineId: () => core(s).drag_machine_id() ?? null,
    dragGesture: (location) =>
      ask(s, (c) =>
        c.drag_gesture(
          location.x,
          location.y,
          location.pixelX,
          location.pixelY,
        ),
      ),
    dragStarted: (drag) => ask(s, (c) => c.drag_started(drag)),
    dragError: (error, description = "", drag) =>
      ask(s, (c) => c.drag_error(error, description, drag)),
    dragAccepted: (index, drag) =>
      ask(s, (c) => c.drag_accepted(index, drag)),
    dragAction: (operation, drag) =>
      ask(s, (c) => c.drag_action(operationCode(operation), drag)),
    dragDropped: (drag) => ask(s, (c) => c.drag_dropped(drag)),
    dragFinished: (canceled = false, drag) =>
      ask(s, (c) => c.drag_finished(canceled, drag)),
    requestDragData: (index, drag) =>
      ask(s, (c) => c.drag_data_request(index, drag)),
    requestDragEntry: (index, drag) =>
      ask(s, (c) => c.drag_entry_request(index, drag)),
    registerOscHandler: (ident, handler) =>
      registerOscHandler(s, ident, handler),
    reset: () => reset(s),
    resize: (c, r) => resize(s, c, r),
    fit: () => fit(s),
    proposeDimensions: () => proposeDimensions(s),
    isFocused: () => s.focused,
    setFocused: (focused) => setFocused(s, focused),
    open: (host) => open(s, host),
    cellSize: () => s.renderer?.cellSize(),
    onCellSizeChange: (l) => addListener(s.listeners.cellSize, l),
    viewportOffset: () => viewportOffset(s),
    viewportY: () => viewportY(s),
    isAtBottom: () => viewportOffset(s) === 0,
    scrollLines: (n) => scrollLines(s, n),
    scrollToLine: (line) => scrollToLine(s, line),
    scrollToTop: () => setViewOffset(s, scrollbackLength(s)),
    scrollToBottom: () => setViewOffset(s, 0),
    onScroll: (l) => addListener(s.listeners.scroll, l),
    pointerShape: () => pointerShape(s),
    hoveringUrl: () => hoveringUrl(s),
    hostElement: () => s.element,
    focus: () => focusTextarea(s.textarea),
    blur: () => s.textarea?.blur(),
    readPlacements: () => core(s).placements(),
    takeDirtyRows: () => takeDirtyRows(s),
    readRow: (y) => readRow(s, y),
    readScrollbackRow: (i) => readScrollbackRow(s, i),
    getRowText: (y) => rowText(readRow(s, y)),
    onSelectionChange: (l) => addListener(s.listeners.selection, l),
    hasSelection: () => hasSelection(s),
    getSelectionRange: () => getSelectionRange(s),
    getSelection: () => s.selection.text(core(s)),
    selectAll: () => {
      s.selection.select_all(core(s));
      syncSelection(s);
    },
    clearSelection: () => {
      if (s.disposed) return;
      s.selection.clear();
      syncSelection(s);
    },
    copySelection: (data) => copySelection(s, data),
    underlineUrls: () => s.urlUnderline,
    setUnderlineUrls: (on) => {
      if (s.urlUnderline === on) return;
      s.urlUnderline = on;
      s.renderer?.invalidate();
    },
    getVisibleUrls: () => getVisibleUrls(s),
    onUrlClick: (l) => addListener(s.listeners.urlClick, l),
    mouseReporting: () => core(s).mouse_reporting(),
    handleMouse: (ev) => handleMouse(s, ev),
    handleWheel: (ev) => handleWheel(s, ev),
    dispose: () => dispose(s),
  };
  states.set(t, s);
  return t;
}

function createState(options: TerminalOptions): TerminalState {
  getMemory();
  const urlUnderline = options.underlineUrls ?? true;
  const cols = Math.max(1, options.cols ?? 80);
  const rows = Math.max(1, options.rows ?? 24);
  const wasm = new WasmTerminal(rows, cols, resolveScrollback(options.scrollback));
  wasm.set_cursor_blink(options.cursorBlink ?? false);
  const colors = themeColors(wasm, options.theme ?? {});
  const selection = new WasmSelection();
  // 既定の区切り（xterm.js 6.0.0 の `wordSeparator` の既定）は Rust の本体が持つ
  if (options.wordSeparator !== undefined) {
    selection.set_word_separators(options.wordSeparator);
  }
  return {
    options: { ...options },
    wasm,
    selection,
    listeners: {
      data: new Set(),
      title: new Set(),
      bell: new Set(),
      notification: new Set(),
      notificationClose: new Set(),
      notificationQuery: new Set(),
      notificationAlive: new Set(),
      clipboardWrite: new Set(),
      clipboardRead: new Set(),
      dnd: new Set(),
      fileTransfer: new Set(),
      programStatus: new Set(),
      scroll: new Set(),
      cellSize: new Set(),
      selection: new Set(),
      urlClick: new Set(),
    },
    oscHandlers: new Map(),
    queue: [],
    cleanups: [],
    pumping: false,
    disposed: false,
    colors,
    focused: false,
    viewport: { offset: 0, pushed: 0 },
    wheel: WHEEL_IDLE,
    lastSelection: selectionMark(undefined, wasm.scrollback_trimmed()),
    urlUnderline,
    hoverUnderlineRows: [],
    hostMoveScheduled: false,
    snapped: { left: 0, top: 0 },
  };
}

/** 本体。`dispose` のあとに触ると、分かりやすい例外にする。 */
function core(s: TerminalState): WasmTerminal {
  if (s.disposed) throw new Error("coneko-term: terminal is disposed");
  return s.wasm;
}

function cols(s: TerminalState): number {
  return core(s).cols();
}

function rows(s: TerminalState): number {
  return core(s).rows();
}

function scrollbackLength(s: TerminalState): number {
  return core(s).scrollback_len();
}

/** 本体のカーソルの形（`WasmTerminal.cursor`・`extra_cursors`）。`Main` は主のカーソルの形にする。 */
const CURSOR_SHAPES: Partial<Record<WasmCursorShape, CursorState["shape"]>> = {
  [WasmCursorShape.Block]: "block",
  [WasmCursorShape.Underline]: "underline",
  [WasmCursorShape.Bar]: "bar",
};

function cursor(s: TerminalState): CursorState {
  const [x, y, visible, blinking, shape] = core(s).cursor();
  return {
    x,
    y,
    visible: visible === 1,
    blinking: blinking === 1,
    shape: CURSOR_SHAPES[shape as WasmCursorShape] ?? "block",
  };
}

/**
 * 追加のカーソル。本体の `[x, y, 形]` の並びを読むのはここだけ（描画もこれを読む）。
 * 形が `Main`（主のカーソルに従う）なら、いまの主のカーソルの形にする。
 */
function extraCursors(s: TerminalState): ExtraCursorState[] {
  const flat = core(s).extra_cursors();
  if (flat.length === 0) return [];
  const main = cursor(s).shape;
  const out: ExtraCursorState[] = [];
  for (let i = 0; i + 2 < flat.length; i += 3) {
    out.push({
      x: flat[i],
      y: flat[i + 1],
      shape: CURSOR_SHAPES[flat[i + 2] as WasmCursorShape] ?? main,
    });
  }
  return out;
}

function addListener<T>(set: Set<T>, listener: T): Disposable {
  set.add(listener);
  return { dispose: () => void set.delete(listener) };
}

/** 聞き手や `done` の例外で残りの処理を止めない。投げ直して報告する。 */
function guard(f: () => void): void {
  try {
    f();
  } catch (e) {
    queueMicrotask(() => {
      throw e;
    });
  }
}

/**
 * 聞き手を 1 つずつ、`call` で呼ぶ。聞き手の例外は `guard` が報告し、残りの聞き手と呼ぶ側の処理は続ける。
 * 聞き手がターミナルを `dispose` したら、残りの聞き手は呼ばない。
 */
function emit<F>(
  s: TerminalState,
  listeners: Iterable<F>,
  call: (listener: F) => void,
): void {
  for (const l of [...listeners]) {
    if (s.disposed) return;
    guard(() => call(l));
  }
}

// ---- 書き込みと、出たものの受け渡し

function write(
  s: TerminalState,
  data: string | Uint8Array,
  done?: () => void,
): void {
  if (s.disposed) return;
  // 非同期に処理するので、呼ぶ側がバッファーを使い回しても壊れないようにコピーする
  // （Node の `Buffer` の `slice` はコピーしないので、使わない）
  const bytes = typeof data === "string" ? encoder.encode(data) : new Uint8Array(data);
  s.queue.push({ bytes, offset: 0, done });
  if (!s.pumping) {
    s.pumping = true;
    queueMicrotask(() => void pump(s));
  }
}

async function pump(s: TerminalState): Promise<void> {
  try {
    let sliceStart = performance.now();
    while (!s.disposed && s.queue.length > 0) {
      const job = s.queue[0];
      // コアを、仕事量の予算ごとに区切って呼ぶ。データを書き終えるか、時間を使い切るまで続ける。
      // 読み終えたシーケンスが書く字が残っている間（`write_pending`）は、データを渡し終えていても
      // 書き終えていない。イベントが出たら、続きを書く前に聞き手に渡す（要求への答えが、続くデータへの自動の
      // 返事より先に並ぶ）
      let finished: boolean;
      do {
        const end = Math.min(job.offset + WORK_BUDGET, job.bytes.length);
        job.offset += core(s).write_budgeted(
          job.bytes.subarray(job.offset, end),
          WORK_BUDGET,
        );
        finished = job.offset >= job.bytes.length && !core(s).write_pending();
      } while (
        !finished &&
        !core(s).has_event() &&
        performance.now() - sliceStart < SLICE_MS
      );
      syncViewport(s);
      syncSelection(s);
      afterChange(s);
      guard(() => flush(s));
      if (s.disposed) break;
      // 聞き手が reset したら、この job はもう待ち行列に無い（先頭は、そのあとに書かれた別の job）
      if (finished && s.queue[0] === job) {
        s.queue.shift();
        if (job.done) guard(job.done);
      }
      if (performance.now() - sliceStart >= SLICE_MS && s.queue.length > 0) {
        await sleep0();
        sliceStart = performance.now();
      }
    }
  } finally {
    s.pumping = false;
  }
}

/** PTY へ送るバイト列とイベントを、聞き手に渡す。聞き手が `dispose` したら、そこで終える。 */
function flush(s: TerminalState): void {
  const l = s.listeners;
  while (!s.disposed) {
    const ev = core(s).next_event();
    if (!ev) break;
    try {
      switch (ev.kind) {
        case WasmEventKind.Bell:
          emit(s, l.bell, (f) => f());
          break;
        case WasmEventKind.Title: {
          const title = decoder.decode(ev.data);
          emit(s, l.title, (f) => f(title));
          break;
        }
        case WasmEventKind.Notification: {
          if (l.notification.size === 0) break;
          const n = notificationOf(ev);
          emit(s, l.notification, (f) => f(n));
          break;
        }
        case WasmEventKind.NotificationClose:
        case WasmEventKind.NotificationQuery:
        case WasmEventKind.NotificationAlive: {
          const id = ev.notification_id;
          const set =
            ev.kind === WasmEventKind.NotificationClose
              ? l.notificationClose
              : ev.kind === WasmEventKind.NotificationQuery
                ? l.notificationQuery
                : l.notificationAlive;
          emit(s, set, (f) => f(id));
          break;
        }
        case WasmEventKind.ClipboardWrite: {
          // 頼みに答える聞き手がいなければ、既定の応答（断る・取り消しを認める）を Rust に任せる。
          // クリップボード・ドラッグとドロップ・ファイル転送で同じ。
          if (l.clipboardWrite.size === 0) {
            core(s).decline(ev);
            break;
          }
          const request = clipboardWriteRequestOf(ev);
          // 聞き手ごとに別の値を渡す（`items` の配列は共有する）
          emit(s, l.clipboardWrite, (f) => f({ ...request }));
          break;
        }
        case WasmEventKind.ClipboardRead: {
          if (l.clipboardRead.size === 0) {
            core(s).decline(ev);
            break;
          }
          const request = clipboardReadRequestOf(ev);
          emit(s, l.clipboardRead, (f) => f(request));
          break;
        }
        case WasmEventKind.Dnd: {
          if (l.dnd.size === 0) {
            core(s).decline(ev);
            break;
          }
          const e = dndEventOf(ev);
          if (!e) break;
          emit(s, l.dnd, (f) => f(e));
          break;
        }
        case WasmEventKind.FileTransfer: {
          if (l.fileTransfer.size === 0) {
            core(s).decline(ev);
            break;
          }
          const e = fileTransferEventOf(ev);
          if (!e) break;
          emit(s, l.fileTransfer, (f) => f(e));
          break;
        }
        case WasmEventKind.ProgramStatus: {
          const change = programStatusOf(ev.program_status);
          emit(s, l.programStatus, (f) => f(change));
          break;
        }
        case WasmEventKind.Osc: {
          const text = decoder.decode(ev.data);
          emit(s, s.oscHandlers.get(ev.ident) ?? [], (f) => f(text));
          break;
        }
      }
    } finally {
      ev.free();
    }
  }
  if (s.disposed) return;
  const out = core(s).take_output();
  if (out.length > 0) emit(s, l.data, (f) => f(out));
  if (!s.disposed) syncColors(s);
}

/** ホストの答えを本体に渡し、出たものを聞き手に渡す。`dispose` のあとは何もしない。 */
function answer(s: TerminalState, f: (core: WasmTerminal) => void): void {
  if (s.disposed) return;
  f(core(s));
  flush(s);
}

/** `answer` と同じで、本体の答え（したかどうか）を返す。`dispose` のあとは false。 */
function ask(s: TerminalState, f: (core: WasmTerminal) => boolean): boolean {
  if (s.disposed) return false;
  const ok = f(core(s));
  flush(s);
  return ok;
}

function input(s: TerminalState, data: string | Uint8Array): void {
  if (s.disposed) return;
  core(s).queue_output(typeof data === "string" ? encoder.encode(data) : data);
  flush(s);
}

/**
 * ユーザーの入力（キー・変換の確定・貼り付け）を出口から出す。`scrollOnUserInput` が false でなく、
 * さかのぼって見ていたら、一番下へ戻す。
 */
function sendUserInput(s: TerminalState, data: string | Uint8Array): void {
  if (s.disposed || data.length === 0) return;
  if (s.options.scrollOnUserInput !== false) setViewOffset(s, 0);
  input(s, data);
}

function paste(s: TerminalState, text: string): void {
  if (s.disposed) return;
  if (core(s).paste(encoder.encode(text))) {
    if (s.options.scrollOnUserInput !== false) setViewOffset(s, 0);
    // 一番下へ戻すと onScroll の聞き手をその場で呼ぶ。聞き手が dispose したら、ここで止める。
    if (s.disposed) return;
    flush(s);
  }
  if (s.composition) forgetCommitted(s.composition);
}

function programStatus(s: TerminalState): ProgramStatus[] {
  return programStatusRecords(core(s).program_status_records());
}

function registerOscHandler(
  s: TerminalState,
  ident: number,
  handler: (data: string) => void,
): Disposable {
  let set = s.oscHandlers.get(ident);
  if (!set) {
    set = new Set();
    s.oscHandlers.set(ident, set);
    core(s).register_osc(ident);
  }
  set.add(handler);
  return {
    dispose: () => {
      const h = s.oscHandlers.get(ident);
      if (!h?.delete(handler) || h.size > 0) return;
      s.oscHandlers.delete(ident);
      if (!s.disposed) core(s).unregister_osc(ident);
    },
  };
}

// ---- 色

/** プログラムが OSC 4・10・11・12・21 などで色を変えていたら、描画の色の表を作り直す。 */
export function syncColors(s: TerminalState): void {
  const c = core(s);
  const changed = c.colors_changed();
  if (changed === 0) return;
  s.colors = changedColors(c, s.colors, changed);
  if (changed & WasmColorChange.Colors && s.element) {
    s.element.style.background = s.colors.theme.background;
  }
  s.renderer?.setOptions(renderOptions(s));
}

/** 描画の設定。 */
export function renderOptions(s: TerminalState): RenderOptions {
  return {
    fontFamily: fontFamily(s),
    fontSize: fontSize(s),
    lineHeight: s.options.lineHeight ?? 1,
    palette: paletteOf(s.colors),
  };
}

function fontFamily(s: TerminalState): string {
  return s.options.fontFamily ?? DEFAULT_FONT_FAMILY;
}

function fontSize(s: TerminalState): number {
  return s.options.fontSize ?? DEFAULT_FONT_SIZE;
}

// ---- 大きさ

function reset(s: TerminalState): void {
  s.queue.length = 0;
  core(s).reset();
  s.selection.clear();
  syncSelection(s);
  s.viewport = { offset: 0, pushed: scrollbackOf(s).pushed };
  afterChange(s);
  // 色が初めの値に戻ったことと、消えた分のイベントを、次の書き込みを待たずに伝える
  flush(s);
}

function resize(s: TerminalState, cols: number, rows: number): void {
  core(s).resize(Math.max(1, rows), Math.max(1, cols));
  // 折り返しの組み直しで行の位置が変わるので、選択は消す。同じ大きさでも消す（Rust の
  // `Selection::sync` は大きさが変わったときだけ消すので、ここは自分で消す）
  s.selection.clear();
  syncSelection(s);
  s.viewport = resizedViewport(s.viewport, scrollbackOf(s));
  s.renderer?.resize();
  afterChange(s);
}

function fit(s: TerminalState): { cols: number; rows: number } {
  const dims = proposeDimensions(s);
  if (dims && (dims.cols !== cols(s) || dims.rows !== rows(s))) {
    resize(s, dims.cols, dims.rows);
  }
  return { cols: cols(s), rows: rows(s) };
}

function proposeDimensions(
  s: TerminalState,
): { cols: number; rows: number } | undefined {
  const host = s.host;
  const cell = s.renderer?.cellSize();
  if (!host || !cell) return undefined;
  const style = host.ownerDocument.defaultView?.getComputedStyle(host);
  const px = (v: string | undefined) => Number.parseFloat(v ?? "") || 0;
  // canvas は画面の点の境目にそろえるため、右と下へ 1 点未満ずれることがある（snapToPixelGrid）。
  // ずれても最後の行と列が欠けないよう、点 1 つぶんを残して数える
  const device = s.renderer?.deviceCellSize();
  const snap = device && device.width > 0 ? cell.width / device.width : 1;
  const width =
    host.clientWidth - px(style?.paddingLeft) - px(style?.paddingRight) - snap;
  const height =
    host.clientHeight - px(style?.paddingTop) - px(style?.paddingBottom) - snap;
  return proposeFit({
    width,
    height,
    cellWidth: cell.width,
    cellHeight: cell.height,
    scrollbarWidth: resolveScrollbarWidth(s.options),
  });
}

function setFocused(s: TerminalState, focused: boolean): void {
  s.focused = focused;
  core(s).set_focus(focused);
  flush(s);
  s.renderer?.touch();
}

/**
 * 描画をつなぐ（`open` が作った描画も、テストの偽の canvas の描画も、ここでつなぐ）。セルの画素の大きさも
 * コアに教える。
 */
export function attachRenderer(
  s: TerminalState,
  renderer: CanvasRenderer,
): void {
  s.renderer = renderer;
  syncCellSize(s);
}

/** セルの画素の大きさをコアに教える（`c`・`r` が無い画像の置く大きさを決めるのに使う）。 */
function syncCellSize(s: TerminalState): void {
  const cell = s.renderer?.deviceCellSize();
  if (cell) core(s).set_cell_size(cell.width, cell.height);
}

// ---- 欄の要素

function open(s: TerminalState, host: HTMLElement): void {
  if (s.element) throw new Error("coneko-term: already opened");
  const doc = host.ownerDocument;
  const { element: el, canvas } = createScreenElement(
    doc,
    s.colors.theme.background,
  );
  s.cleanups.push(() => el.remove());
  host.appendChild(el);
  s.element = el;
  s.host = host;
  syncPointerShape(s);

  s.scrollbar = createScrollbar(el, {
    width: resolveScrollbarWidth(s.options),
    total: () => scrollbackLength(s) + rows(s),
    rows: () => rows(s),
    viewportY: () => viewportY(s),
    scrollToLine: (n) => scrollToLine(s, n),
    scrollLines: (n) => scrollLines(s, n),
  });
  s.cleanups.push(() => s.scrollbar?.dispose());

  const renderer = createCanvasRenderer(
    canvas,
    renderSource(s),
    renderOptions(s),
  );
  attachRenderer(s, renderer);
  renderer.onCellSizeChange((size) => {
    syncCellSize(s);
    emit(s, s.listeners.cellSize, (l) => l(size));
  });
  s.cleanups.push(() => renderer.dispose());
  s.cleanups.push(
    bindPointer(canvas, {
      input: (e, type) => pointerInput(s, canvas, e, type),
      handle: (i) => handleMouse(s, i),
      pressing: () => s.press !== undefined,
      selecting: () => s.press?.owner === "select",
      focus: () => focusTextarea(s.textarea),
      scrollLines: (n) => scrollLines(s, n),
      setHoverModifiers: (meta, shift) => setHoverModifiers(s, meta, shift),
    }),
    bindWheel(
      el,
      (e) => pointerInput(s, canvas, e, "move"),
      (i) => handleWheel(s, i),
    ),
    bindCopy(el, (data) => copySelection(s, data)),
  );
  setupInput(s, doc, el);
  afterChange(s);

  s.cleanups.push(
    watchFonts(doc, `${fontSize(s)}px ${fontFamily(s)}`, () => {
      if (!s.disposed) renderer.measure();
    }),
  );
  s.cleanups.push(watchDevicePixelRatio(s, doc, renderer));
}

/** 描画が読むもの。`open` が作って描画に渡す（テストも、描画を直接つなぐときに使う）。 */
export function renderSource(s: TerminalState): RenderSource {
  return {
    cols: () => cols(s),
    rows: () => rows(s),
    cursor: () => cursor(s),
    isFocused: () => s.focused,
    viewportOffset: () => viewportOffset(s),
    takeDirtyRows: () => takeDirtyRows(s),
    selectionSpan: (y) => selectionSpan(s, y),
    urlSpans: (y) => urlSpans(s, y),
    readViewportRow: (y) => readViewportRow(s, y),
    readPlacements: (offset) => core(s).visible_placements(offset),
    extraCursors: () => extraCursors(s),
    readExtraCursorColors: () => core(s).extra_cursor_colors(),
    imageSerials: () => core(s).image_serials(),
    imageInfo: (id) => core(s).image_info(id),
    imageData: (id) => core(s).image_data(id),
    animationInfo: (id) => core(s).animation_info(id),
    animationStep: (id) => core(s).animation_step(id),
    frameOp: (id, index) => core(s).frame_op(id, index),
    frameOpData: (id, index) => core(s).frame_op_data(id, index),
  };
}

/**
 * 見えない `textarea` を置いて、キー・変換・貼り付け・フォーカスを受ける。
 * `textarea` はいつもカーソルの位置に置く。変換中の字は、カーソルの位置に重ねて見せる。
 */
function setupInput(s: TerminalState, doc: Document, el: HTMLElement): void {
  const macDesktop = detectMacDesktop();
  const { textarea, view } = addInputElements(
    doc,
    el,
    macDesktop,
    s.colors.theme,
  );
  const composition = createComposition(
    textarea,
    view,
    (data) => sendUserInput(s, data),
    () => compositionAnchor(s),
    () => ({ family: fontFamily(s), size: fontSize(s) }),
  );
  s.composition = composition;
  s.textarea = textarea;
  // `textarea` が画面の中で動いたら（置いた要素ごと動いたときも、カーソルのセルへ動かしたときも）、
  // macOS の入力の表示（あ / A）の位置を求め直させる
  s.hostMove = createHostMoveWatcher(
    () => {
      const r = textarea.getBoundingClientRect();
      return { left: r.left, top: r.top };
    },
    () => nudgeTextarea(composition),
  );
  checkHostMove(s.hostMove);
  const keys = createKeyHandler(keyHandlerHost(s), textarea, composition);
  s.cleanups.push(
    bindTextarea(textarea, el, keys, composition, {
      checkMove: () => {
        if (s.hostMove) checkHostMove(s.hostMove);
      },
      keyPressed: () => {
        core(s).program_status_key_pressed();
        flush(s);
      },
      paste: (text) => paste(s, text),
      setFocused: (focused) => {
        if (!s.disposed) setFocused(s, focused);
      },
    }),
  );
}

/** `textarea` と変換中の字を置く位置（カーソルのセル）。さかのぼって見ていて、カーソルが見えないときは `undefined`。 */
function compositionAnchor(s: TerminalState): CompositionAnchor | undefined {
  const cell = s.renderer?.cellSize();
  if (!cell || viewportOffset(s) !== 0) return undefined;
  const c = cursor(s);
  return {
    left: Math.min(c.x, cols(s) - 1) * cell.width,
    top: c.y * cell.height,
    cellWidth: cell.width,
    cellHeight: cell.height,
  };
}

/** キーの入力が読む、プラットフォームと端末。 */
function keyHandlerHost(s: TerminalState): KeyHandlerHost {
  const platform = detectPlatform();
  return {
    send: (data) => sendUserInput(s, data),
    encodeKey: (event) => encodeKeyWith(core(s), event),
    keyboardFlags: () => core(s).keyboard_flags(),
    scrollPages: (n) => scrollLines(s, n * (rows(s) - 1)),
    scrollToBottom: () => {
      if (s.options.scrollOnUserInput !== false) setViewOffset(s, 0);
    },
    isMac: platform.isMac,
    isWindows: platform.isWindows,
    macOptionIsMeta: s.options.macOptionIsMeta ?? false,
    customKeyHandler: () => s.customKeyHandler,
  };
}

/**
 * `devicePixelRatio` が変わったら（別のディスプレイへ動かした、ズームした）測り直す。
 * あわせて、canvas を画面の点の境目にそろえる。戻り値は後始末。
 */
export function watchDevicePixelRatio(
  s: TerminalState,
  doc: Document,
  renderer: CanvasRenderer,
): () => void {
  return watchPixelRatio(doc, {
    disposed: () => s.disposed,
    measure: () => renderer.measure(),
    render: () => renderer.render(),
    snap: (dpr) => {
      const el = s.element;
      const canvas = s.renderer?.canvas;
      if (el && canvas) s.snapped = snapToPixelGrid(el, canvas, dpr, s.snapped);
    },
  });
}

/** DOM のマウスのイベントを `MouseInput` にする。 */
export function pointerInput(
  s: TerminalState,
  canvas: HTMLCanvasElement,
  e: MouseEvent,
  type: MouseInput["type"],
): PointerInput {
  return pointerInputOf(canvas, e, type, {
    cellSize: () => s.renderer?.cellSize(),
    rows: () => rows(s),
  });
}

// ---- 表示位置（viewport）

function viewportOffset(s: TerminalState): number {
  return visibleOffset(s.viewport, core(s).is_alt_screen());
}

function viewportY(s: TerminalState): number {
  return scrollbackLength(s) - viewportOffset(s);
}

function scrollLines(s: TerminalState, n: number): void {
  setViewOffset(s, s.viewport.offset - Math.trunc(n));
}

function scrollToLine(s: TerminalState, line: number): void {
  setViewOffset(s, scrollbackLength(s) - Math.trunc(line));
}

function setViewOffset(s: TerminalState, offset: number): void {
  if (s.disposed) return;
  const before = viewportY(s);
  s.viewport = scrollTo(s.viewport, offset, scrollbackLength(s));
  if (viewportY(s) === before) return;
  s.renderer?.invalidate();
  afterChange(s);
  emit(s, s.listeners.scroll, (l) => l(viewportY(s)));
}

/** 書き込みでスクロールバックに行が入ったとき、さかのぼって見ているなら同じ内容を見続ける。 */
function syncViewport(s: TerminalState): void {
  s.viewport = followScrollback(s.viewport, scrollbackOf(s));
}

function scrollbackOf(s: TerminalState): Scrollback {
  const length = core(s).scrollback_len();
  return { length, pushed: length + core(s).scrollback_trimmed() };
}

/** 画面の更新のたびにレイアウトを確定させないよう、`textarea` の位置を見るのは描画のフレームに 1 回にする。 */
function scheduleHostMoveCheck(s: TerminalState): void {
  if (s.hostMoveScheduled) return;
  const win = s.textarea?.ownerDocument.defaultView;
  const raf = win?.requestAnimationFrame;
  if (!raf) {
    if (s.hostMove) checkHostMove(s.hostMove);
    return;
  }
  s.hostMoveScheduled = true;
  raf.call(win, () => {
    s.hostMoveScheduled = false;
    if (s.hostMove) checkHostMove(s.hostMove);
  });
}

/** 描画とスクロールバーに、画面が変わったことを知らせる。 */
function afterChange(s: TerminalState): void {
  syncPointerShape(s);
  // マウスを動かさなくても、スクロールや書き込みでマウスの下の URL は変わる
  syncHoverUnderline(s);
  const r = s.renderer;
  if (!r) return;
  r.touch();
  scheduleHostMoveCheck(s);
  if (s.composition) placeCompositionElements(s.composition, true);
  // 字の大きさは、スクロールバーがあるときだけ読む（前と同じく、無ければ何も読まない）
  s.scrollbar?.update(rows(s) * r.cellSize().height, !core(s).is_alt_screen());
}

// ---- 行

function takeDirtyRows(s: TerminalState): number[] {
  return Array.from(core(s).take_dirty_rows());
}

function readRow(s: TerminalState, y: number): RowView {
  const c = core(s);
  return rowView(c, c.read_row(y));
}

function readScrollbackRow(s: TerminalState, i: number): RowView {
  const c = core(s);
  return rowView(c, c.read_scrollback_row(i));
}

/** 通し番号 `i`（0 がスクロールバックの一番古い行）の行。 */
function readAbsRow(s: TerminalState, i: number): RowView {
  const sb = scrollbackLength(s);
  return i < sb ? readScrollbackRow(s, i) : readRow(s, i - sb);
}

function readViewportRow(s: TerminalState, y: number): RowView {
  return readAbsRow(s, viewportY(s) + y);
}

// ---- 選択

function getSelectionRange(s: TerminalState): SelectionRange | undefined {
  return selectionRangeOf(s.selection.range(core(s)));
}

function hasSelection(s: TerminalState): boolean {
  return getSelectionRange(s) !== undefined;
}

function copySelection(
  s: TerminalState,
  data: { setData(format: string, data: string): void },
): boolean {
  if (!hasSelection(s)) return false;
  data.setData("text/plain", s.selection.text(core(s)));
  return true;
}

/** 表示位置を考えた、いま見えている `y` 行目の選択範囲 `[開始の列, 終わりの列)`。 */
function selectionSpan(
  s: TerminalState,
  y: number,
): [number, number] | undefined {
  return selectionSpanOf(
    s.selection.columns_in_row(core(s), cellIndex(viewportY(s) + y)),
  );
}

/** 選択範囲が変わっていたら、描き直して、聞き手に知らせる。書き込みのあとにも呼ぶ。 */
function syncSelection(s: TerminalState): void {
  if (s.disposed) return;
  const trimmed = core(s).scrollback_trimmed();
  // 主画面と代替画面は別の行の並びなので、切り替わっていたら選択は消える
  s.selection.sync(core(s));
  const mark = selectionMark(getSelectionRange(s), trimmed);
  const changed = selectionChanged(s.lastSelection, mark);
  s.lastSelection = mark;
  if (!changed) return;
  s.renderer?.invalidate();
  emit(s, s.listeners.selection, (l) => l());
}

// ---- URL とポインターの形

function pointerShape(s: TerminalState): string | undefined {
  return core(s).pointer_shape() ?? undefined;
}

function hoveringUrl(s: TerminalState): boolean {
  return s.hoverAt?.meta === true && hoveredUrl(s) !== undefined;
}

/** 波線を引く URL が変わったら、描き直す。 */
function syncHoverUnderline(s: TerminalState): void {
  if (s.disposed) return;
  const u = s.urlUnderline ? hoveredUrl(s) : undefined;
  const seg = u?.segments[0];
  const key = u && seg ? `${seg.row}:${seg.startCol}:${u.url}` : undefined;
  if (key === s.hoverUnderlineKey) return;
  const urlRows = u ? u.segments.map((g) => g.row) : [];
  const before = s.hoverUnderlineRows;
  s.hoverUnderlineKey = key;
  s.hoverUnderlineRows = urlRows;
  // 前の URL と新しい URL がかかる行だけを描き直す
  const ys = new Set<number>();
  for (const r of [...before, ...urlRows]) {
    const y = r - viewportY(s);
    if (y >= 0 && y < rows(s)) ys.add(y);
  }
  s.renderer?.invalidateRows(ys);
}

function syncPointerShape(s: TerminalState): void {
  const el = s.element;
  if (!el || s.disposed) return;
  const shape = hoveringUrl(s) ? "pointer" : (pointerShape(s) ?? "");
  if (el.style.cursor !== shape) el.style.cursor = shape;
}

/** 見えている画面の `(col, row)` にある URL（区間は通し番号の行で持つ）。無ければ `undefined`。 */
function foundUrlAt(
  s: TerminalState,
  col: number,
  row: number,
): VisibleUrl | undefined {
  return readUrls(core(s).url_at(viewportY(s) + row, col))[0];
}

function urlAt(s: TerminalState, col: number, row: number): string | undefined {
  return foundUrlAt(s, col, row)?.url;
}

/**
 * マウスを乗せている URL（波線を引く URL。cmd を押していれば、クリックで開ける URL）。クリックが URL にならないとき
 * （マウスの報告が有効で Shift を押していない、ボタンを押して選択などをしている最中）は無い。
 */
function hoveredUrl(s: TerminalState): VisibleUrl | undefined {
  const h = s.hoverAt;
  if (!h || s.press) return undefined;
  if (core(s).mouse_reporting() && !h.shift) return undefined;
  return foundUrlAt(s, h.col, h.row);
}

function getVisibleUrls(s: TerminalState): VisibleUrl[] {
  const base = viewportY(s);
  return readUrls(core(s).urls_in_rows(base, base + rows(s))).map((u) => ({
    url: u.url,
    segments: u.segments.map((g) => ({ ...g, row: g.row - base })),
  }));
}

/**
 * 見えている `y` 行目の波線の区間 `[開始の列, 終わりの列)`。マウスを乗せている URL だけ
 * （折り返した URL は、どの行に乗せても全体）。
 */
function urlSpans(s: TerminalState, y: number): [number, number][] {
  if (!s.urlUnderline || !s.hoverAt) return [];
  const u = hoveredUrl(s);
  if (!u) return [];
  const abs = viewportY(s) + y;
  const out: [number, number][] = [];
  for (const g of u.segments) {
    if (g.row === abs) out.push([g.startCol, g.endCol]);
  }
  return out;
}

// ---- マウス

function handleMouse(s: TerminalState, ev: MouseInput): boolean {
  if (s.disposed) return false;
  s.hoverAt = hoverOf(ev, cols(s), rows(s));
  try {
    return dispatchMouse(s, ev);
  } finally {
    syncPointerShape(s);
    syncHoverUnderline(s);
  }
}

/** 報告に使う `[x, y]`（CSS ピクセル）。まだ描いていなければ、画面の大きさは分からない。 */
function pixelsOf(
  s: TerminalState,
  ev: { x?: number; y?: number },
): [number, number] {
  const cell = s.renderer?.cellSize();
  return [
    pixelOf(ev.x, cell ? cols(s) * cell.width : Infinity),
    pixelOf(ev.y, cell ? rows(s) * cell.height : Infinity),
  ];
}

function dispatchMouse(s: TerminalState, ev: MouseInput): boolean {
  const col = clampCell(ev.col, cols(s));
  const row = clampCell(ev.row, rows(s));
  const rightHalf = clampedRightHalf(ev, cols(s));
  const shift = ev.shiftKey === true;
  const report = (button: WasmMouseButton, action: WasmMouseAction): boolean =>
    core(s).report_mouse(
      button,
      action,
      col,
      row,
      ...pixelsOf(s, ev),
      modifierBits(shift, ev),
    );
  const flushReport = (sent: boolean) => {
    if (sent) flush(s);
  };

  if (ev.type === "down") {
    const held = s.press;
    // 選択している間のほかのボタンと、もう押しているボタンは数えない
    if (held && (held.owner === "select" || held.held.includes(ev.button))) {
      return true;
    }
    const press = held
      ? { ...held, held: [...held.held, ev.button] }
      : pressOf(ev, core(s).mouse_reporting());
    if (!press) return false;
    s.press = press;
    if (press.owner === "report") {
      flushReport(report(domButton(ev.button), WasmMouseAction.Press));
      return true;
    }
    const url = (ev.clickCount ?? 1) > 1 ? undefined : urlAt(s, col, row);
    if (url !== undefined) {
      s.press = { owner: "select", url: urlPressOf(col, row, url, ev) };
    }
    const atRow = cellIndex(viewportY(s) + row);
    const atCol = cellIndex(col);
    const side = cellSide(rightHalf);
    if (shift && hasSelection(s)) {
      s.selection.extend_to(core(s), atRow, atCol, side);
    } else {
      s.selection.start(
        core(s),
        SELECTION_KIND[clickKind(ev.clickCount)],
        atRow,
        atCol,
        side,
      );
    }
    syncSelection(s);
    return true;
  }

  if (ev.type === "leave") {
    // 押している間は、窓の外へ出てもボタンの報告が続くので、出たことは報告しない
    if (!s.press) flushReport(core(s).report_mouse_leave());
    return false;
  }

  if (ev.type === "move") {
    const press = s.press;
    // 離したイベントが届かなかった（右クリックのメニューが取った、など）。ここで離したことにする。
    // URL を押していても、離した所はわからないので開かない
    const lost = press ? releasedWithoutUp(press, ev) : [];
    if (lost.length > 0) {
      if (press?.owner === "select") s.press = { owner: "select" };
      for (const button of lost) {
        // 報告を受けた聞き手が dispose したら、そこで終える
        if (!s.disposed) dispatchMouse(s, { ...ev, type: "up", button });
      }
      return true;
    }
    if (press?.owner === "report") {
      const button = domButton(dragButton(press.held));
      flushReport(report(button, WasmMouseAction.Move));
      return true;
    }
    if (press?.owner === "select") {
      s.selection.extend(
        core(s),
        cellIndex(viewportY(s) + row),
        cellIndex(col),
        cellSide(rightHalf),
      );
      // ドラッグで選んだら URL のクリックではない（同じセルの中で 1 字を選んだときも）
      if (hasSelection(s)) s.press = { owner: "select" };
      syncSelection(s);
      return true;
    }
    if (core(s).mouse_reporting() && !shift) {
      flushReport(report(WasmMouseButton.NoButton, WasmMouseAction.Move));
      return true;
    }
    return false;
  }

  // up
  const press = s.press;
  if (!press) return false;
  // 受け持っていないボタン（選択している間の右ボタンなど）を離しても、押しているボタンはそのまま
  if (!heldButtons(press).includes(ev.button)) return true;
  if (press.owner === "report") {
    const held = press.held.filter((b) => b !== ev.button);
    s.press = held.length > 0 ? { ...press, held } : undefined;
    flushReport(report(domButton(ev.button), WasmMouseAction.Release));
    return true;
  }
  s.press = undefined;
  const down = press.url;
  if (
    down &&
    down.col === col &&
    down.row === row &&
    urlAt(s, col, row) === down.click.url
  ) {
    emit(s, s.listeners.urlClick, (l) => l(down.click));
  }
  return true;
}

function setHoverModifiers(
  s: TerminalState,
  meta: boolean,
  shift: boolean,
): void {
  const h = s.hoverAt;
  if (!h || s.disposed || (h.meta === meta && h.shift === shift)) return;
  s.hoverAt = { ...h, meta, shift };
  syncPointerShape(s);
  syncHoverUnderline(s);
}

function handleWheel(s: TerminalState, ev: WheelInput): boolean {
  if (s.disposed) return false;
  const dx = ev.deltaX ?? 0;
  if (ev.deltaY === 0 && dx === 0) return false;
  const wheel = wheelAxis(s.wheel, dx, ev.deltaY, ev.time ?? performance.now());
  s.wheel = wheel;
  const axis = wheel.gesture.axis;
  if (axis === "y" && ev.deltaY === 0) return false;
  const button = wheelButton(axis, dx, ev.deltaY);
  // 行（列）の数を数える前に扱いを聞く。扱わない操作で端数を持ち越さないため。
  const action = core(s).wheel_action(button, ev.shiftKey === true);
  if (action === WasmWheelAction.None) return false;
  if (action === WasmWheelAction.Scrollback) {
    const lines = ev.shiftKey ? 0 : wheelLines(s, ev);
    if (scrollbackLength(s) === 0) return false;
    if (lines !== 0) scrollLines(s, lines);
    return true;
  }
  // 報告は Shift つきでもするので、Shift は数に影響させない。
  const n = Math.abs(axis === "x" ? wheelCols(s, ev, dx) : wheelLines(s, ev));
  const col = clampCell(ev.col ?? 0, cols(s));
  const row = clampCell(ev.row ?? 0, rows(s));
  const mods = modifierBits(Boolean(ev.shiftKey), ev);
  const done = core(s).report_wheel(
    button,
    n,
    col,
    row,
    ...pixelsOf(s, ev),
    mods,
  );
  flush(s);
  return done !== WasmWheelAction.None;
}

/** 横のホイールが動かす列の数（左が負）。`wheelLines` と同じ式で、セルの幅を使う。 */
function wheelCols(s: TerminalState, ev: WheelInput, dx: number): number {
  const r = wheelSteps(
    s.wheel.partialX,
    dx,
    ev.deltaMode,
    s.renderer?.cellSize().width,
    cols(s),
  );
  s.wheel = { ...s.wheel, partialX: r.partial };
  return r.steps;
}

/** ホイールが動かす行の数（上が負）。Shift は見ない（呼ぶ側が決める）。 */
function wheelLines(s: TerminalState, ev: WheelInput): number {
  const r = wheelSteps(
    s.wheel.partialY,
    ev.deltaY,
    ev.deltaMode,
    s.renderer?.cellSize().height,
    rows(s),
  );
  s.wheel = { ...s.wheel, partialY: r.partial };
  return r.steps;
}

// ---- 後始末

function dispose(s: TerminalState): void {
  if (s.disposed) return;
  s.disposed = true;
  s.queue.length = 0;
  for (const c of s.cleanups) c();
  s.cleanups.length = 0;
  s.element = undefined;
  s.textarea = undefined;
  s.composition = undefined;
  s.hostMove = undefined;
  s.host = undefined;
  s.renderer = undefined;
  s.scrollbar = undefined;
  for (const set of Object.values(s.listeners)) set.clear();
  s.oscHandlers.clear();
  s.selection.free();
  s.wasm.free();
}
