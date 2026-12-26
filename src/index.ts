import wasmInit, { version as wasmVersion } from "./wasm/coneko_term_wasm.js";
import { setMemory } from "./memory.js";

/**
 * `init()` に渡せる .wasm。
 * .wasm のバイト列（`BufferSource`）か、コンパイル済みの `WebAssembly.Module`。
 */
export type WasmSource = BufferSource | WebAssembly.Module;

/**
 * WebAssembly を読み込む。ほかの関数や `createTerminal` を使う前に呼ぶ。2 回目以降は何もしない。
 * 引数を省くと、パッケージ内の .wasm を fetch で読む。
 * Node.js などで fetch できないときは、.wasm のバイト列かモジュールを渡す。
 */
export async function init(source?: WasmSource): Promise<void> {
  const out = await wasmInit(
    source === undefined ? undefined : { module_or_path: source },
  );
  setMemory(out.memory);
}

/** coneko-term の版。`init()` のあとに呼ぶ。 */
export function version(): string {
  return wasmVersion();
}

export {
  createTerminal,
  type CursorState,
  type ExtraCursorState,
  type Disposable,
  type Terminal,
  type TerminalOptions,
} from "./terminal.js";

export {
  CELL_STRIDE,
  CLUSTER_FLAG,
  type RowView,
  type SizedInfo,
} from "./rows.js";

export { type Theme } from "./terminal/theme.js";

export {
  type ClipboardItem,
  type ClipboardLocation,
  type ClipboardReadError,
  type ClipboardReadRequest,
  type ClipboardWriteRequest,
  type ClipboardWriteStatus,
} from "./terminal/clipboard.js";

export {
  type DndErrorName,
  type DndEvent,
  type DndLocation,
  type DndOperation,
  type DndOperations,
  type DragImage,
  type DropDataForm,
  type DropRequest,
} from "./terminal/dnd.js";

export {
  type FileTransferErrorName,
  type FileTransferEvent,
  type FileTransferFileType,
  type FileTransferListing,
  type FileTransferStart,
} from "./terminal/file-transfer.js";

export { type MouseInput, type WheelInput } from "./terminal/mouse.js";

export {
  type NotificationSupport,
  type TerminalNotification,
} from "./terminal/notification.js";

export {
  type ProgramKind,
  type ProgramState,
  type ProgramStatus,
  type ProgramStatusChange,
} from "./terminal/program-status.js";

export { type UrlClick, type VisibleUrl } from "./terminal/urls.js";

export {
  proposeDimensions,
  type CellSize,
  type FitInput,
} from "./renderer.js";

export { PLACEMENT_STRIDE, type ImagePlacement } from "./images.js";

export {
  type BufferPosition,
  type SelectionKind,
  type SelectionRange,
} from "./terminal/selection.js";

export {
  KEY_MODIFIER_ALT,
  KEY_MODIFIER_CAPS_LOCK,
  KEY_MODIFIER_CTRL,
  KEY_MODIFIER_HYPER,
  KEY_MODIFIER_META,
  KEY_MODIFIER_NUM_LOCK,
  KEY_MODIFIER_SHIFT,
  KEY_MODIFIER_SUPER,
  keyEventFromDom,
  KITTY_DISAMBIGUATE,
  KITTY_REPORT_ALL_KEYS,
  KITTY_REPORT_ALTERNATE_KEYS,
  KITTY_REPORT_EVENT_TYPES,
  KITTY_REPORT_TEXT,
  type Key,
  type KeyEncoding,
  type KeyEvent,
  type KeyEventLike,
  type KeyPlatform,
  type KeypadKey,
  type MediaKey,
  type ModifierKey,
} from "./key-event.js";
