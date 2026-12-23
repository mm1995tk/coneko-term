import type { WasmEvent } from "../wasm/coneko_term_wasm.js";

/** ファイル転送のセッションの始まり（`send` と `receive`）。 */
export interface FileTransferStart {
  /** セッションの `id`。答えに渡す。 */
  id: string;
  /** `pw` を戻した文字列（仕様では `sha256:<hash>`）。比べるのは呼ぶ側。無ければ `null`。 */
  bypass: string | null;
  /** `q`。0 は全部返す、1 はエラーだけ、2 は何も返さない。省くのは coneko-term がする。 */
  quiet: 0 | 1 | 2;
  /** `sz`。`receive` が頼むパスの数。 */
  paths: number | null;
}

/** ファイルの種類。 */
export type FileTransferFileType = "regular" | "directory" | "symlink" | "link";

/** ファイル転送のエラーの記号名。知らない値は `EIO`。 */
export type FileTransferErrorName =
  | "EPERM"
  | "ENOENT"
  | "EEXIST"
  | "EISDIR"
  | "ENOTDIR"
  | "EACCES"
  | "EINVAL"
  | "EIO"
  | "EFBIG"
  | "ENOSPC";

/**
 * kitty の file transfer protocol（OSC 5113）で、クライアントが送った命令。`onFileTransfer` で受ける。
 * データの圧縮（`compression: "zlib"`）と rsync の署名・差分は読み解かず、バイト列のまま渡す。
 */
export type FileTransferEvent =
  /** `ac=send`: ファイルを送りたい。`replyFileTransferOk` か `refuseFileTransfer` で答える。 */
  | ({ type: "send" } & FileTransferStart)
  /** `ac=receive`: ファイルを受け取りたい。答え方は `send` と同じ。 */
  | ({ type: "receive" } & FileTransferStart)
  /** `ac=file`: 送るファイルの情報、または受け取るパスの頼み。 */
  | {
      type: "file";
      id: string;
      fileId: string;
      /** 戻したパス（UTF-8。`~/` はホームからの相対）。coneko-term は検査しない。 */
      name: string;
      fileType: FileTransferFileType;
      compression: "none" | "zlib";
      transmission: "simple" | "rsync";
      /** 更新時刻（ナノ秒）。指定なしは `null`。 */
      mtime: bigint | null;
      permissions: number | null;
      size: number | null;
      parent: string | null;
    }
  /** `ac=data` と `ac=end_data`（`end` が真）。 */
  | { type: "data"; id: string; fileId: string; data: Uint8Array; end: boolean }
  /** `ac=finish`: クライアントがセッションを閉じた。 */
  | { type: "finish"; id: string }
  /** `ac=cancel`: クライアントが取り消した。`replyFileTransferCanceled` で答える。 */
  | { type: "cancel"; id: string };

/** 受け取りの一覧の 1 項目。 */
export interface FileTransferListing {
  /** クライアントの頼み（`file`）の `fileId`。ディレクトリを広げた項目も、頼みと同じ値。 */
  // `requestId` と `entryId`、`parent` は safe_string（`[0-9A-Za-z_:./@-]`）の字だけにすること。
  requestId: string;
  /** この項目自身の `fid`。 */
  entryId: string;
  /** 絶対パス。 */
  name: string;
  fileType: FileTransferFileType;
  mtime?: bigint;
  permissions?: number;
  size?: number;
  /** 入っているディレクトリの `entryId`。 */
  parent?: string;
  /** リンクの先（一覧にある先なら、その `entryId` の UTF-8。シンボリックリンクで一覧に無ければ、先のパス）。 */
  data?: Uint8Array;
}

const FILE_TYPES = ["regular", "directory", "symlink", "link"] as const;

/** ファイルの種類の、wasm 側の番号。 */
function fileTypeCode(fileType: FileTransferFileType): number {
  return Math.max(0, FILE_TYPES.indexOf(fileType));
}

/**
 * 受け取りの一覧の項目を、wasm（`file_transfer_listing`）に渡す並び
 * `[頼みの fileId, fid, 名前, 種類の番号, 更新時刻, 許可, 大きさ, 親, データ]` にする。
 */
export function fileTransferListingParts(
  entry: FileTransferListing,
): [
  string,
  string,
  string,
  number,
  bigint | undefined,
  number | undefined,
  number | undefined,
  string | undefined,
  Uint8Array | undefined,
] {
  return [
    entry.requestId,
    entry.entryId,
    entry.name,
    fileTypeCode(entry.fileType),
    entry.mtime,
    entry.permissions,
    entry.size,
    entry.parent,
    entry.data,
  ];
}

export function fileTransferEventOf(
  ev: WasmEvent,
): FileTransferEvent | undefined {
  const id = ev.ft_id;
  switch (ev.ft_action) {
    case 0:
    case 1: {
      const q = ev.ft_quiet;
      const size = ev.ft_size;
      return {
        type: ev.ft_action === 0 ? "send" : "receive",
        id,
        bypass: ev.ft_bypass ?? null,
        quiet: q === 1 ? 1 : q === 2 ? 2 : 0,
        paths: size ?? null,
      };
    }
    case 2:
      return {
        type: "file",
        id,
        fileId: ev.ft_file_id,
        name: ev.ft_name,
        fileType: FILE_TYPES[ev.ft_file_type] ?? "regular",
        compression: ev.ft_compression === 1 ? "zlib" : "none",
        transmission: ev.ft_transmission === 1 ? "rsync" : "simple",
        mtime: ev.ft_mtime ?? null,
        permissions: ev.ft_permissions ?? null,
        size: ev.ft_size ?? null,
        parent: ev.ft_parent ?? null,
      };
    case 3:
    case 4:
      return {
        type: "data",
        id,
        fileId: ev.ft_file_id,
        data: ev.ft_data(),
        end: ev.ft_action === 4,
      };
    case 5:
      return { type: "finish", id };
    case 6:
      return { type: "cancel", id };
    default:
      return undefined;
  }
}
