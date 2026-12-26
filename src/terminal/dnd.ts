import {
  WasmDndKind,
  WasmDndOperation,
  WasmDragEntryForm,
  WasmDragImageFormat,
  WasmDropForm,
  WasmDropRequestKind,
  type WasmEvent,
} from "../wasm/coneko_term_wasm.js";

/** ドロップやドラッグの操作。 */
export type DndOperation = "copy" | "move";

/** 許す操作の組。 */
export interface DndOperations {
  copy?: boolean;
  move?: boolean;
}

/** 許す操作を、wasm に渡す `WasmDndOperation` のビットの和にする。 */
export function operationBits(ops: DndOperations): number {
  return (
    (ops.copy ? WasmDndOperation.Copy : 0) |
    (ops.move ? WasmDndOperation.Move : 0)
  );
}

// `dnd_ints` の操作（`WasmDndOperation`、無ければ 0）を読む。
function operationOf(code: number): DndOperation | null {
  return code === WasmDndOperation.Copy
    ? "copy"
    : code === WasmDndOperation.Move
      ? "move"
      : null;
}

/** 操作を、wasm（`drag_action`）に渡す値にする。null は `undefined`。 */
export function operationCode(
  operation: DndOperation | null,
): WasmDndOperation | undefined {
  return operation === "copy"
    ? WasmDndOperation.Copy
    : operation === "move"
      ? WasmDndOperation.Move
      : undefined;
}

/** ドラッグの位置（kitty の drag and drop protocol）。セルは左上が (0, 0)、画素は左上からのずれ。 */
export interface DndLocation {
  x: number;
  y: number;
  pixelX: number;
  pixelY: number;
}

/** ターミナルが答えるエラーの、POSIX の記号名。知らない値は `EIO`。 */
export type DndErrorName =
  | "ENOENT"
  | "EINVAL"
  | "EUNKNOWN"
  | "EPERM"
  | "EIO"
  | "EMFILE"
  | "ENOMEM"
  | "EFBIG";

/**
 * ドロップされたデータの頼み（`dropRequest` のイベント）。答え（`replyDropData`・`replyDropError`）には、受け取った
 * 頼みをそのまま渡す。鍵は仕様の `x`・`y`・`Y`。
 */
export type DropRequest = {
  /**
   * どのドロップの頼みか。ドロップのたびに変わる番号で、終わったドロップへの遅れた答えを、次のドロップの
   * 同じ頼みへの答えと取り違えないために使う。
   */
  drop: number;
} &
  /** `t=r:x=idx`: `dropDrop` に渡した一覧の `index` 番目（1 始まり）の MIME の種類のデータ。 */
  (
    | { type: "data"; index: number }
    /** `t=r:x=idx:y=subidx`: `text/uri-list`（`index` 番目の種類）の `subIndex` 番目の項目。遠くの機械からのドロップ。 */
    | { type: "entry"; index: number; subIndex: number }
    /** `t=r:Y=handle:x=num`: ディレクトリ（`handle`）の `index` 番目（1 始まり）の項目。 */
    | { type: "dirEntry"; handle: number; index: number }
    /** `t=r:Y=handle`: ディレクトリを読み終えた。`handle` を捨ててよい。答えは要らない。 */
    | { type: "dirClose"; handle: number }
  );

/** ドロップのデータの答えの形（`X` 鍵）。 */
export type DropDataForm =
  /** MIME の種類のデータ。`remote` は、送り元がプログラムとは別の機械か（`text/uri-list` の答えにだけ付ける）。 */
  | { kind: "mime"; remote?: boolean }
  /** 普通のファイルの中身。 */
  | { kind: "file" }
  /** シンボリックリンク。データはリンク先。 */
  | { kind: "symlink" }
  /** ディレクトリ。データは、中の項目を NUL で区切った一覧。`handle` は 2 から 2147483647 まで。ほかの値なら `EIO` で答える。 */
  | { kind: "directory"; handle: number };

/** ドラッグの画像（サムネイル）。 */
export interface DragImage {
  /** 形式。`text` は UTF-8 のテキストで、ターミナルが描く。 */
  format: "rgb" | "rgba" | "png" | "text";
  /** 幅（画素）。`text` では、文字の大きさの割合の分子（`基本の大きさ * width / height`）。 */
  width: number;
  /** 高さ（画素）。`text` では、同じ割合の分母。 */
  height: number;
  /** 背景の不透明度（0 から 1024）。`text` のときだけ意味がある。 */
  opacity: number;
  /** 画像のデータ（base64 を戻したあと）。 */
  data: Uint8Array;
}

/**
 * kitty の drag and drop protocol（OSC 72）のイベント。`onDnd` で受ける。
 *
 * ドロップを受ける側:
 * - `dropEnabled` / `dropDisabled`: プログラムがドロップを受け付ける・やめた。ドロップの途中でやめたら、先に `dropFinished`（`operation` が null）が来る。
 * - `dropResponse`: ドラッグが窓の上にある間のプログラムの答え。OS に、受けるか・どの操作かを伝える。
 * - `dropRequest`: ドロップされたデータの頼み。`replyDropData` か `replyDropError` で答える。
 * - `dropFinished`: プログラムがドロップを読み終えた。OS にドロップの完了を伝える。`operation` が null なら取り消し（ターミナルかホストが頼みをエラーで断って、ドロップが終わったときも）。
 *
 * ドラッグを始める側:
 * - `dragEnabled` / `dragDisabled`: プログラムがドラッグを始められると言った・やめた。
 * - `dragStart`: ドラッグを始める求め。OS のドラッグを始め、`dragStarted` か `dragError` で答える。`drag` は、ドラッグのたびに変わる番号。
 * - `dragImage`: ドラッグの画像を変える。`index` が null なら外す（範囲外の番号も null にそろえてある）。
 * - `dragData` / `dragDataError`: `requestDragData` で頼んだ MIME の種類（0 始まり）のデータ・エラー。分けて届いたデータは、終わり（空のパケット）でそろえて 1 回だけ来る。
 * - `dragEntry`: 遠くの機械へのドラッグで、`requestDragEntry` で頼んだ項目のデータ。
 * - `dragCanceled` / `dragAborted`: プログラムがドラッグを取り消した・エラーで止めた。
 */
export type DndEvent =
  | { type: "dropEnabled"; mimes: string[] }
  | { type: "dropDisabled" }
  | {
      type: "dropResponse";
      operation: DndOperation | null;
      /** 受けたい MIME の種類（好む順）。null は、一覧を変えない。 */
      mimes: string[] | null;
    }
  | { type: "dropRequest"; request: DropRequest }
  | { type: "dropFinished"; operation: DndOperation | null }
  | { type: "dragEnabled"; machineId: string | null }
  | { type: "dragDisabled" }
  | {
      type: "dragStart";
      /** どのドラッグか。答えと進み具合の知らせ（`dragStarted` など）の最後の引数に渡す。 */
      drag: number;
      /** プログラムが許す操作。 */
      operations: { copy: boolean; move: boolean };
      /** 申し出た MIME の種類（順番が番号になる）。 */
      mimes: string[];
      /** 先に送られたデータ。`mimes` と同じ並びで、送られていないものは null。 */
      data: (Uint8Array | null)[];
      images: DragImage[];
      /** 始めるときに使う画像の番号（0 始まり）。無ければ null。 */
      image: number | null;
      /** プログラムの機械の ID。 */
      machineId: string | null;
    }
  | { type: "dragImage"; index: number | null }
  | { type: "dragData"; index: number; data: Uint8Array }
  | {
      type: "dragDataError";
      index: number;
      error: string;
      description: string;
    }
  | {
      type: "dragEntry";
      /** `text/uri-list` の中の番号（1 始まり）。 */
      index: number;
      /** ディレクトリの中の番号（1 始まり）。トップの項目なら 0。 */
      subIndex: number;
      /** 親のディレクトリの handle。トップの項目なら 0。 */
      parent: number;
      form: "file" | "symlink" | "directory";
      /** `form` が `directory` のときの handle（0 と 1 のほかの 32 ビットの整数。負のこともある）。 */
      handle: number;
      data: Uint8Array;
    }
  | { type: "dragCanceled" }
  | { type: "dragAborted"; error: string; description: string };

/** 頼みを、wasm に渡す `[種類, a, b, どのドロップか]` にする（`dropRequestOf` の逆）。 */
export function dropRequestParts(
  r: DropRequest,
): [WasmDropRequestKind, number, number, number] {
  switch (r.type) {
    case "data":
      return [WasmDropRequestKind.Data, r.index, 0, r.drop];
    case "entry":
      return [WasmDropRequestKind.Entry, r.index, r.subIndex, r.drop];
    case "dirEntry":
      return [WasmDropRequestKind.DirEntry, r.handle, r.index, r.drop];
    case "dirClose":
      return [WasmDropRequestKind.DirClose, r.handle, 0, r.drop];
  }
}

// `dnd_ints` の `[種類, a, b, どのドロップか]` を、頼みにする。番号は符号の無い 32 ビット。
function dropRequestOf(
  kind: number,
  a: number,
  b: number,
  drop: number,
): DropRequest | undefined {
  switch (kind) {
    case WasmDropRequestKind.Data:
      return { drop, type: "data", index: a };
    case WasmDropRequestKind.Entry:
      return { drop, type: "entry", index: a, subIndex: b };
    case WasmDropRequestKind.DirEntry:
      return { drop, type: "dirEntry", handle: a, index: b };
    case WasmDropRequestKind.DirClose:
      return { drop, type: "dirClose", handle: a };
    default:
      return undefined;
  }
}

/** 答えの形を、wasm に渡す `[形, ディレクトリの handle, 遠くの機械か]` にする。 */
export function dropDataFormParts(
  form: DropDataForm,
): [WasmDropForm, number, boolean] {
  const code =
    form.kind === "mime"
      ? WasmDropForm.Mime
      : form.kind === "file"
        ? WasmDropForm.File
        : form.kind === "symlink"
          ? WasmDropForm.Symlink
          : WasmDropForm.Directory;
  return [
    code,
    form.kind === "directory" ? form.handle : 0,
    form.kind === "mime" && form.remote === true,
  ];
}

// `dnd_ints` の画像の形式（`WasmDragImageFormat`）を読む。
function imageFormatOf(code: number): DragImage["format"] {
  switch (code) {
    case WasmDragImageFormat.Rgb:
      return "rgb";
    case WasmDragImageFormat.Rgba:
      return "rgba";
    case WasmDragImageFormat.Text:
      return "text";
    default:
      return "png";
  }
}

// `dnd_ints` の項目の形（`WasmDragEntryForm`）を読む。
function entryFormOf(code: number): "file" | "symlink" | "directory" {
  switch (code) {
    case WasmDragEntryForm.Symlink:
      return "symlink";
    case WasmDragEntryForm.Directory:
      return "directory";
    default:
      return "file";
  }
}

// wasm の `dnd_ints` / `dnd_strings` / `dnd_blob` を、イベントにする。並びは wasm 側の `WasmDndKind` の説明のとおり。
export function dndEventOf(ev: WasmEvent): DndEvent | undefined {
  const ints = ev.dnd_ints;
  const strings = ev.dnd_strings;
  switch (ev.dnd_kind) {
    case WasmDndKind.DropEnabled:
      return { type: "dropEnabled", mimes: strings };
    case WasmDndKind.DropDisabled:
      return { type: "dropDisabled" };
    case WasmDndKind.DropResponse:
      return {
        type: "dropResponse",
        operation: operationOf(ints[0]),
        mimes: ints[1] ? strings : null,
      };
    case WasmDndKind.DropRequest: {
      const request = dropRequestOf(ints[0], ints[1], ints[2], ints[3] >>> 0);
      return request && { type: "dropRequest", request };
    }
    case WasmDndKind.DropFinished:
      return { type: "dropFinished", operation: operationOf(ints[0]) };
    case WasmDndKind.DragEnabled:
      return {
        type: "dragEnabled",
        machineId: ints[0] ? (strings[0] ?? null) : null,
      };
    case WasmDndKind.DragDisabled:
      return { type: "dragDisabled" };
    case WasmDndKind.DragStart: {
      const [ops, image, nMimes, nImages] = ints;
      const [hasMachine, drag] = ints.slice(4 + nMimes + nImages * 4);
      const data: (Uint8Array | null)[] = [];
      for (let i = 0; i < nMimes; i++) {
        data.push(ints[4 + i] ? ev.dnd_blob(i) : null);
      }
      const images: DragImage[] = [];
      for (let i = 0; i < nImages; i++) {
        const at = 4 + nMimes + i * 4;
        images.push({
          format: imageFormatOf(ints[at]),
          width: ints[at + 1],
          height: ints[at + 2],
          opacity: ints[at + 3],
          data: ev.dnd_blob(nMimes + i),
        });
      }
      return {
        type: "dragStart",
        drag: drag >>> 0,
        operations: {
          copy: (ops & WasmDndOperation.Copy) !== 0,
          move: (ops & WasmDndOperation.Move) !== 0,
        },
        mimes: strings.slice(0, nMimes),
        data,
        images,
        image: image < 0 ? null : image,
        machineId: hasMachine ? (strings[nMimes] ?? null) : null,
      };
    }
    case WasmDndKind.DragImage:
      return { type: "dragImage", index: ints[0] < 0 ? null : ints[0] };
    case WasmDndKind.DragData:
      return { type: "dragData", index: ints[0], data: ev.dnd_blob(0) };
    case WasmDndKind.DragDataError:
      return {
        type: "dragDataError",
        index: ints[0],
        error: strings[0] ?? "EUNKNOWN",
        description: strings[1] ?? "",
      };
    case WasmDndKind.DragEntry:
      return {
        type: "dragEntry",
        index: ints[0],
        subIndex: ints[1],
        parent: ints[2],
        form: entryFormOf(ints[3]),
        handle: ints[4],
        data: ev.dnd_blob(0),
      };
    case WasmDndKind.DragCanceled:
      return { type: "dragCanceled" };
    case WasmDndKind.DragAborted:
      return {
        type: "dragAborted",
        error: strings[0] ?? "EUNKNOWN",
        description: strings[1] ?? "",
      };
    default:
      return undefined;
  }
}
