import {
  WasmNotificationWhen,
  type WasmEvent,
} from "../wasm/coneko_term_wasm.js";

/**
 * 組み立て終わった通知（kitty の desktop notifications、OSC 99）。
 * 仕様のキーを読んだ形で持つ。OS の通知につなぐのは呼ぶ側。
 */
export interface TerminalNotification {
  /** `i`。無ければ空文字列。 */
  id: string;
  /** 題名（`p=title`）。題名が無い通知では、本文が入る。 */
  title: string;
  /** 本文（`p=body`）。題名が無い通知では空文字列。 */
  body: string;
  /** 緊急度（`u`）。指定が無ければ `undefined`。 */
  urgency?: 0 | 1 | 2;
  /** 押されたときの動き（`a`）。既定は `{ focus: true, report: false }`。 */
  actions: { focus: boolean; report: boolean };
  /** いつ出すか（`o`）。 */
  when: "always" | "unfocused" | "invisible";
  /** 閉じられたときに知らせるか（`c=1`）。 */
  reportClose: boolean;
  /** アプリケーションの名前（`f`）。 */
  appName?: string;
  /** 通知の種類（`t`）。 */
  types: string[];
  /** 消えるまでの時間（`w`、ミリ秒。-1 は OS の既定、0 は消えない）。指定が無ければ `undefined`。 */
  timeout?: number;
  /** 音（`s`）。 */
  sound?: string;
  /** アイコンの名前（`n`）。 */
  iconNames: string[];
  /** アイコンの画像を指す ID（`g`）。画像そのものは読まない。 */
  iconCacheId?: string;
  /** ボタンの文字（`p=buttons`）。 */
  buttons: string[];
}

/** `p=?` への返事に書く、対応していることの一覧。省いた項目は既定（下記）。 */
export interface NotificationSupport {
  /** 対応する `a` の値。既定は `["focus", "report"]`。 */
  actions?: string[];
  /** 対応する `o` の値。既定は `["always", "unfocused", "invisible"]`。 */
  when?: string[];
  /** 対応する `p` の値。既定は `["title", "body", "?", "close", "alive"]`。 */
  payloads?: string[];
  /** 対応する `u` の値。既定は `[0, 1, 2]`。 */
  urgencies?: number[];
  /** `c=1` に対応するか。既定は `true`。 */
  closeReport?: boolean;
  /** `w` に対応するか。既定は `false`。 */
  timeout?: boolean;
  /** 対応する `s` の値。既定は無し。 */
  sounds?: string[];
  /** 対応する `t` の値。既定は無し。 */
  types?: string[];
}

// wasm の `notification_when` を読む。
function whenOf(code: WasmNotificationWhen): TerminalNotification["when"] {
  switch (code) {
    case WasmNotificationWhen.Unfocused:
      return "unfocused";
    case WasmNotificationWhen.Invisible:
      return "invisible";
    default:
      return "always";
  }
}

/** wasm の通知のイベント（`notification_*`）を、通知にする。 */
export function notificationOf(ev: WasmEvent): TerminalNotification {
  const urgency = ev.notification_urgency;
  const actions = ev.notification_actions;
  const timeout = ev.notification_timeout;
  return {
    id: ev.notification_id,
    title: ev.notification_title,
    body: ev.notification_body,
    urgency: urgency < 0 ? undefined : (urgency as 0 | 1 | 2),
    actions: { focus: (actions & 1) !== 0, report: (actions & 2) !== 0 },
    when: whenOf(ev.notification_when),
    reportClose: ev.notification_report_close,
    appName: ev.notification_app_name,
    types: ev.notification_types,
    timeout: timeout === -2 ? undefined : timeout,
    sound: ev.notification_sound,
    iconNames: ev.notification_icon_names,
    iconCacheId: ev.notification_icon_cache_id,
    buttons: ev.notification_buttons,
  };
}

/**
 * `p=?` への返事に書く一覧を、wasm（`notification_query_reply`）に渡す並び
 * `[a, o, p, u, c, w, s, t]` にする。省いた項目は既定。
 */
export function notificationQueryParts(
  support: NotificationSupport,
): [
  string[],
  string[],
  string[],
  Uint8Array,
  boolean,
  boolean,
  string[],
  string[],
] {
  return [
    support.actions ?? ["focus", "report"],
    support.when ?? ["always", "unfocused", "invisible"],
    support.payloads ?? ["title", "body", "?", "close", "alive"],
    Uint8Array.from(support.urgencies ?? [0, 1, 2]),
    support.closeReport ?? true,
    support.timeout ?? false,
    support.sounds ?? [],
    support.types ?? [],
  ];
}
