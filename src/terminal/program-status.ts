/** プログラムの状態（kitty の OSC 7501）。 */
export type ProgramState = "idle" | "working" | "done" | "blocked" | "error";

/** `blocked` の理由。 */
export type ProgramKind = "permission" | "question" | "auth";

/** プログラムが報告した状態の記録 1 つ。 */
export interface ProgramStatus {
  /** 記録の id。根の記録は空の文字列。 */
  id: string;
  state: ProgramState;
  /** `blocked` のときの理由。 */
  kind?: ProgramKind;
  /** 0 から 100。無ければ、動いているが割合は分からない。 */
  progress?: number;
  /** プログラムの識別子。報告に無ければ、いちばん近い親の記録のもの。 */
  app?: string;
  /** 短い名札。 */
  title?: string;
  /** 1 行の説明。 */
  msg?: string;
}

/** `onProgramStatus` に渡す、記録の変化。 */
export interface ProgramStatusChange {
  /** 変わった記録の id（根の記録は空）。 */
  id: string;
  /** 新しい中身。記録が消えたときは `undefined`。 */
  status?: ProgramStatus;
}

/** wasm が `\0` で区切って渡す記録を読む。並びは Rust 側の `program_status_fields` を参照。 */
export function programStatusOf(fields: string): ProgramStatusChange {
  const [removed, id, state, kind, progress, app, title, msg] =
    fields.split("\0");
  if (removed === "1") return { id };
  const status: ProgramStatus = { id, state: state as ProgramState };
  if (kind) status.kind = kind as ProgramKind;
  if (progress) status.progress = Number(progress);
  if (app) status.app = app;
  if (title !== "") status.title = title;
  if (msg !== "") status.msg = msg;
  return { id, status };
}

/** wasm が `\u0001` で区切って渡す記録の一覧（`program_status_records`）を読む。古い順。 */
export function programStatusRecords(text: string): ProgramStatus[] {
  if (text === "") return [];
  return text
    .split("\u0001")
    .map((r) => programStatusOf(r).status)
    .filter((st): st is ProgramStatus => st !== undefined);
}
