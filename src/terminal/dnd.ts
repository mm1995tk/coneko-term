import type { WasmEvent } from "../wasm/coneko_term_wasm.js";

/** ドロップやドラッグの操作。 */
export type DndOperation = "copy" | "move";

/** 許す操作の組。 */
export interface DndOperations {
  copy?: boolean;
  move?: boolean;
}

export function operationBits(ops: DndOperations): number {
  return (ops.copy ? 1 : 0) | (ops.move ? 2 : 0);
}

function operationOf(code: number): DndOperation | null {
  return code === 1 ? "copy" : code === 2 ? "move" : null;
}

/** `operationOf` の逆。null は 0。 */
export function operationCode(operation: DndOperation | null): number {
  return operation === "copy" ? 1 : operation === "move" ? 2 : 0;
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

/** ドロップされたデータの頼み（`DropRequestEvent`）。鍵は仕様の `x`・`y`・`Y`。 */
export type DropRequest =
  /** `t=r:x=idx`: 落とされた一覧の `index` 番目（1 始まり）の MIME の種類のデータ。 */
  | { type: "data"; index: number }
  /** `t=r:x=idx:y=subidx`: `text/uri-list`（`index` 番目の種類）の `subIndex` 番目の項目。遠くの機械からのドロップ。 */
  | { type: "entry"; index: number; subIndex: number }
  /** `t=r:Y=handle:x=num`: ディレクトリ（`handle`）の `index` 番目（1 始まり）の項目。 */
  | { type: "dirEntry"; handle: number; index: number }
  /** `t=r:Y=handle`: ディレクトリを読み終えた。`handle` を捨ててよい。答えは要らない。 */
  | { type: "dirClose"; handle: number };

/** ドロップのデータの答えの形（`X` 鍵）。 */
export type DropDataForm =
  /** MIME の種類のデータ。`remote` は、送り元がプログラムとは別の機械か（`text/uri-list` の答えにだけ付ける）。 */
  | { kind: "mime"; remote?: boolean }
  /** 普通のファイルの中身。 */
  | { kind: "file" }
  /** シンボリックリンク。データはリンク先。 */
  | { kind: "symlink" }
  /** ディレクトリ。データは、中の項目を NUL で区切った一覧。`handle` は 0 と 1 以外。 */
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
 * - `dropFinished`: プログラムがドロップを読み終えた。OS にドロップの完了を伝える。`operation` が null なら取り消し。
 *
 * ドラッグを始める側:
 * - `dragEnabled` / `dragDisabled`: プログラムがドラッグを始められると言った・やめた。
 * - `dragStart`: ドラッグを始める求め。OS のドラッグを始め、`dragStarted` か `dragError` で答える。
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
      /** `form` が `directory` のときの handle。 */
      handle: number;
      data: Uint8Array;
    }
  | { type: "dragCanceled" }
  | { type: "dragAborted"; error: string; description: string };

const DROP_REQUEST_KINDS = { data: 0, entry: 1, dirEntry: 2, dirClose: 3 };

export function dropRequestParts(r: DropRequest): [number, number, number] {
  switch (r.type) {
    case "data":
      return [DROP_REQUEST_KINDS.data, r.index, 0];
    case "entry":
      return [DROP_REQUEST_KINDS.entry, r.index, r.subIndex];
    case "dirEntry":
      return [DROP_REQUEST_KINDS.dirEntry, r.handle, r.index];
    case "dirClose":
      return [DROP_REQUEST_KINDS.dirClose, r.handle, 0];
  }
}

/** 答えの形を、wasm に渡す `[形の番号, ディレクトリの handle, 遠くの機械か]` にする。 */
export function dropDataFormParts(
  form: DropDataForm,
): [number, number, boolean] {
  const code =
    form.kind === "mime"
      ? 0
      : form.kind === "file"
        ? 1
        : form.kind === "symlink"
          ? 2
          : 3;
  return [
    code,
    form.kind === "directory" ? form.handle : 0,
    form.kind === "mime" && form.remote === true,
  ];
}

// wasm の `dnd_ints` / `dnd_strings` / `dnd_blob` を、イベントにする。並びは wasm 側の説明のとおり。
export function dndEventOf(ev: WasmEvent): DndEvent | undefined {
  const ints = ev.dnd_ints;
  const strings = ev.dnd_strings;
  switch (ev.dnd_kind) {
    case 0:
      return { type: "dropEnabled", mimes: strings };
    case 1:
      return { type: "dropDisabled" };
    case 2:
      return {
        type: "dropResponse",
        operation: operationOf(ints[0]),
        mimes: ints[1] ? strings : null,
      };
    case 3: {
      const [kind, a, b] = ints;
      const request: DropRequest | undefined =
        kind === 0
          ? { type: "data", index: a }
          : kind === 1
            ? { type: "entry", index: a, subIndex: b }
            : kind === 2
              ? { type: "dirEntry", handle: a, index: b }
              : kind === 3
                ? { type: "dirClose", handle: a }
                : undefined;
      return request && { type: "dropRequest", request };
    }
    case 4:
      return { type: "dropFinished", operation: operationOf(ints[0]) };
    case 5:
      return {
        type: "dragEnabled",
        machineId: ints[0] ? (strings[0] ?? null) : null,
      };
    case 6:
      return { type: "dragDisabled" };
    case 7: {
      const [ops, image, nMimes, nImages] = ints;
      const hasMachine = ints[4 + nMimes + nImages * 4] !== 0;
      const data: (Uint8Array | null)[] = [];
      for (let i = 0; i < nMimes; i++) {
        data.push(ints[4 + i] ? ev.dnd_blob(i) : null);
      }
      const images: DragImage[] = [];
      for (let i = 0; i < nImages; i++) {
        const at = 4 + nMimes + i * 4;
        images.push({
          format: (["rgb", "rgba", "png", "text"] as const)[ints[at]] ?? "png",
          width: ints[at + 1],
          height: ints[at + 2],
          opacity: ints[at + 3],
          data: ev.dnd_blob(nMimes + i),
        });
      }
      return {
        type: "dragStart",
        operations: { copy: (ops & 1) !== 0, move: (ops & 2) !== 0 },
        mimes: strings.slice(0, nMimes),
        data,
        images,
        image: image < 0 ? null : image,
        machineId: hasMachine ? (strings[nMimes] ?? null) : null,
      };
    }
    case 8:
      return { type: "dragImage", index: ints[0] < 0 ? null : ints[0] };
    case 9:
      return { type: "dragData", index: ints[0], data: ev.dnd_blob(0) };
    case 10:
      return {
        type: "dragDataError",
        index: ints[0],
        error: strings[0] ?? "EUNKNOWN",
        description: strings[1] ?? "",
      };
    case 11:
      return {
        type: "dragEntry",
        index: ints[0],
        subIndex: ints[1],
        parent: ints[2],
        form: (["file", "symlink", "directory"] as const)[ints[3]] ?? "file",
        handle: ints[4],
        data: ev.dnd_blob(0),
      };
    case 12:
      return { type: "dragCanceled" };
    case 13:
      return {
        type: "dragAborted",
        error: strings[0] ?? "EUNKNOWN",
        description: strings[1] ?? "",
      };
    default:
      return undefined;
  }
}
