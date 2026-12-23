import type { WasmEvent } from "../wasm/coneko_term_wasm.js";

/** どちらのクリップボードか。 */
export type ClipboardLocation = "clipboard" | "primary";

// wasm 側の場所の番号（0 が主のクリップボード、1 が primary selection）。
function clipboardLocationOf(code: number): ClipboardLocation {
  return code === 1 ? "primary" : "clipboard";
}

/** クリップボードの、ある MIME の種類のデータ。 */
export interface ClipboardItem {
  /** MIME の種類（`text/plain` など）。 */
  mime: string;
  /** データ（base64 を戻したあとのバイト列）。 */
  data: Uint8Array;
}

/**
 * クリップボードへの書き込み（kitty の clipboard protocol、OSC 5522、または xterm の OSC 52）。
 * OSC 52 の書き込みは `text/plain` の項目 1 つで、`replyClipboardWrite` の答えは何も送らない（OSC 52 に返事は無い）。
 */
export interface ClipboardWriteRequest {
  /** `id`。無ければ空文字列。`replyClipboardWrite` に渡す。 */
  id: string;
  /** 書き込み先。 */
  location: ClipboardLocation;
  /** MIME の種類ごとのデータ。別名（`walias`）は、別名ごとの項目に広げてある。 */
  items: ClipboardItem[];
}

/**
 * クリップボードの読み取りの頼み（OSC 5522 の `type=read`、または OSC 52 の `?`）。
 * OSC 52 の頼みは `mimes` が `["text/plain"]` で、答えは OSC 52 の形で送る。断る・失敗を知らせる・データが無いときは中身の無い返事になる。
 */
export interface ClipboardReadRequest {
  /** `id`。無ければ空文字列。答えに渡す。 */
  id: string;
  /** 読む先。 */
  location: ClipboardLocation;
  /** 真なら、あるデータの種類の一覧がほしい（`mimes` は空）。許可を求めなくてよい（仕様）。 */
  list: boolean;
  /** 頼まれた MIME の種類（先に書いたものほど優先）。 */
  mimes: string[];
}

/** 書き込みの答え。`DONE` は成功。 */
export type ClipboardWriteStatus =
  | "DONE"
  | "EIO"
  | "EINVAL"
  | "ENOSYS"
  | "EPERM"
  | "EBUSY"
  | "EFBIG";

/** 読み取りを断る・失敗を知らせる答え。 */
export type ClipboardReadError = "ENOSYS" | "EPERM" | "EBUSY";

/** wasm の書き込みのイベントを、頼みにする。`id` は読んだイベントのデータ。 */
export function clipboardWriteRequestOf(
  ev: WasmEvent,
  id: string,
): ClipboardWriteRequest {
  return {
    id,
    location: clipboardLocationOf(ev.clipboard_location),
    items: ev.clipboard_mimes.map((mime, i) => ({
      mime,
      data: ev.clipboard_item_data(i),
    })),
  };
}

/** wasm の読み取りのイベントを、頼みにする。`id` は読んだイベントのデータ。 */
export function clipboardReadRequestOf(
  ev: WasmEvent,
  id: string,
): ClipboardReadRequest {
  return {
    id,
    location: clipboardLocationOf(ev.clipboard_location),
    list: ev.clipboard_list,
    mimes: ev.clipboard_mimes,
  };
}
