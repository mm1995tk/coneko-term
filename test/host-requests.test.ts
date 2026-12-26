// アプリがホスト（coneko-term を使う側）に頼むもの: プログラムの状態（OSC 7501）、通知（OSC 99）、
// クリップボード（OSC 5522・OSC 52）、ドラッグ&ドロップ（OSC 72）、ファイル転送（OSC 5113）。
// 頼みが聞き手（on…）に届くこと、ホストの答えが onData に出ること、聞き手がいないときの既定の答えを確かめる。
// 頼みの中身の読み書きは Rust 本体が確かめる。
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { before, test } from "node:test";
import {
  createTerminal,
  init,
  type FileTransferEvent,
  type ProgramStatusChange,
  type Terminal,
} from "../dist/index.js";

before(async () => {
  await init(
    await readFile(
      new URL("../dist/wasm/coneko_term_wasm_bg.wasm", import.meta.url),
    ),
  );
});

/** `write` して、処理し終えるまで待つ。 */
function write(t: Terminal, data: string | Uint8Array): Promise<void> {
  return new Promise((resolve) => t.write(data, resolve));
}

const dec = new TextDecoder();

test("program status (OSC 7501) becomes events and records", async () => {
  const t = createTerminal({ cols: 20, rows: 3 });
  const changes: ProgramStatusChange[] = [];
  t.onProgramStatus((c) => changes.push(c));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(t, "\x1b]7501;state=working:app=rsync:progress=40\x1b\\");
  assert.equal(changes.length, 1);
  assert.deepEqual(changes[0], {
    id: "",
    status: { id: "", state: "working", progress: 40, app: "rsync" },
  });
  assert.deepEqual(t.programStatus(), [changes[0].status]);

  // 仕様の例（詰め物つきの base64）
  await write(
    t,
    "\x1b]7501;state=blocked:kind=permission:app=terraform:msg=QXBwbHkgMyB0byBhZGQsIDEgdG8gY2hhbmdlLCAwIHRvIGRlc3Ryb3k/\x1b\\",
  );
  assert.equal(
    t.programStatus()[0].msg,
    "Apply 3 to add, 1 to change, 0 to destroy?",
  );
  assert.equal(t.programStatus()[0].kind, "permission");

  // done は、フォーカスで消える
  await write(t, "\x1b]7501;state=done:id=job\x1b\\");
  assert.equal(t.programStatus().length, 2);
  changes.length = 0;
  t.setFocused(true);
  assert.deepEqual(changes, [{ id: "job" }]);
  assert.equal(t.programStatus().length, 1);

  // プロセスの終了で、blocked が消える
  t.programStatusProcessExited();
  assert.deepEqual(t.programStatus(), []);

  // 問い合わせ
  await write(t, "\x1b]7501;?\x1b\\");
  assert.deepEqual(out, [
    "\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\",
  ]);
  t.dispose();
});

test("program status: clear and RIS remove records", async () => {
  const t = createTerminal({ cols: 20, rows: 3 });
  const changes: ProgramStatusChange[] = [];
  t.onProgramStatus((c) => changes.push(c));
  await write(t, "\x1b]7501;state=working:id=a\x1b\\\x1b]7501;state=working:id=a/b\x1b\\");
  changes.length = 0;
  await write(t, "\x1b]7501;state=clear:id=a\x1b\\");
  assert.deepEqual(changes, [{ id: "a" }, { id: "a/b" }]);
  await write(t, "\x1b]7501;state=working\x1b\\");
  changes.length = 0;
  await write(t, "\x1bc");
  assert.deepEqual(changes, [{ id: "" }]);
  assert.deepEqual(t.programStatus(), []);
  t.dispose();
});

test("notifications (OSC 99): chunks make one event, replies go to onData", async () => {
  const t = createTerminal();
  const got: unknown[] = [];
  t.onNotification((n) => got.push(n));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  const closes: string[] = [];
  t.onNotificationClose((id) => closes.push(id));
  const queries: string[] = [];
  t.onNotificationQuery((id) => queries.push(id));
  const alive: string[] = [];
  t.onNotificationAlive((id) => alive.push(id));

  await write(
    t,
    "\x1b]99;i=1:d=0:u=2:a=report:c=1;Hello\x1b\\\x1b]99;i=1:p=body;This is a body\x1b\\",
  );
  assert.deepEqual(got, [
    {
      id: "1",
      title: "Hello",
      body: "This is a body",
      urgency: 2,
      actions: { focus: true, report: true },
      when: "always",
      reportClose: true,
      appName: undefined,
      types: [],
      timeout: undefined,
      sound: undefined,
      iconNames: [],
      iconCacheId: undefined,
      buttons: [],
    },
  ]);

  await write(t, "\x1b]99;i=1:p=close;\x1b\\\x1b]99;i=q:p=?;\x1b\\\x1b]99;p=alive;\x1b\\");
  assert.deepEqual([closes, queries, alive], [["1"], ["q"], [""]]);

  t.notificationActivated("1");
  t.notificationActivated("1", 2);
  t.notificationClosed("1");
  t.replyNotificationQuery("q");
  t.replyNotificationAlive("", ["1", "2"]);
  assert.deepEqual(out, [
    "\x1b]99;i=1;\x1b\\",
    "\x1b]99;i=1;2\x1b\\",
    "\x1b]99;i=1:p=close;\x1b\\",
    "\x1b]99;i=q:p=?;a=focus,report:c=1:o=always,unfocused,invisible:p=title,body,?,close,alive:u=0,1,2\x1b\\",
    "\x1b]99;p=alive;1,2\x1b\\",
  ]);
  t.dispose();
});

test("notifications without a listener do nothing", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(t, "\x1b]99;;hi\x1b\\\x1b]99;i=q:p=?;\x1b\\");
  assert.deepEqual(out, []);
  t.dispose();
});

const b64 = (s: string | Uint8Array) =>
  Buffer.from(typeof s === "string" ? s : s).toString("base64");

test("clipboard (OSC 5522): a write becomes one event, the answer goes to onData", async () => {
  const t = createTerminal();
  const writes: unknown[] = [];
  t.onClipboardWrite((w) => writes.push(w));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));

  await write(
    t,
    `\x1b]5522;type=write:id=w1\x1b\\` +
      `\x1b]5522;type=wdata:mime=${b64("text/plain")};${b64("hel")}\x1b\\` +
      `\x1b]5522;type=wdata:mime=${b64("text/plain")};${b64("lo")}\x1b\\` +
      `\x1b]5522;type=wdata:mime=${b64("image/png")};${b64(new Uint8Array([137, 80, 78, 71]))}\x1b\\`,
  );
  assert.deepEqual(writes, []);
  await write(t, "\x1b]5522;type=wdata\x1b\\");
  assert.deepEqual(writes, [
    {
      id: "w1",
      location: "clipboard",
      items: [
        { mime: "text/plain", data: new TextEncoder().encode("hello") },
        { mime: "image/png", data: new Uint8Array([137, 80, 78, 71]) },
      ],
    },
  ]);
  assert.deepEqual(out, []);
  t.replyClipboardWrite("w1");
  // 答えは、1 つの書き込みに 1 度だけ
  t.replyClipboardWrite("w1", "EPERM");
  assert.deepEqual(out, ["\x1b]5522;type=write:status=DONE:id=w1\x1b\\"]);
  t.dispose();
});

test("clipboard (OSC 5522): primary selection and invalid base64", async () => {
  const t = createTerminal();
  const writes: { location: string }[] = [];
  t.onClipboardWrite((w) => writes.push(w));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(
    t,
    `\x1b]5522;type=write:loc=primary\x1b\\\x1b]5522;type=wdata\x1b\\` +
      `\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime=${b64("a/b")};!!!!\x1b\\\x1b]5522;type=wdata\x1b\\`,
  );
  assert.deepEqual(writes.map((w) => w.location), ["primary"]);
  assert.deepEqual(out, ["\x1b]5522;type=write:status=EINVAL\x1b\\"]);
  t.dispose();
});

test("clipboard (OSC 5522): read requests and answers", async () => {
  const t = createTerminal();
  const reads: unknown[] = [];
  t.onClipboardRead((r) => reads.push(r));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(
    t,
    `\x1b]5522;type=read:id=r1;${b64("text/plain image/png")}\x1b\\` +
      `\x1b]5522;type=read:loc=primary;${b64(".")}\x1b\\` +
      `\x1b]5522;type=read:id=r2;${b64("a/b")}\x1b\\` +
      `\x1b]5522;type=read:id=r3;${b64("a/b")}\x1b\\`,
  );
  assert.deepEqual(reads.slice(0, 2), [
    { id: "r1", location: "clipboard", list: false, mimes: ["text/plain", "image/png"] },
    { id: "", location: "primary", list: true, mimes: [] },
  ]);
  t.replyClipboardReadData("r1", [
    { mime: "text/plain", data: new TextEncoder().encode("hi") },
  ]);
  t.replyClipboardReadTypes("", ["text/plain", "image/png"]);
  t.replyClipboardReadError("r2", "EPERM");
  t.replyClipboardReadData("r3", []);
  // 答え終わった頼みと、頼まれていない `id` には答えない
  t.replyClipboardReadData("r1", []);
  t.replyClipboardReadError("r4", "EPERM");
  assert.deepEqual(out, [
    `\x1b]5522;type=read:status=OK:id=r1\x1b\\` +
      `\x1b]5522;type=read:status=DATA:mime=${b64("text/plain")}:id=r1;aGk=\x1b\\` +
      `\x1b]5522;type=read:status=DONE:id=r1\x1b\\`,
    `\x1b]5522;type=read:status=OK\x1b\\` +
      `\x1b]5522;type=read:status=DATA:mime=${b64(".")};${b64("text/plain image/png")}\x1b\\` +
      `\x1b]5522;type=read:status=DONE\x1b\\`,
    "\x1b]5522;type=read:status=EPERM:id=r2\x1b\\",
    "\x1b]5522;type=read:status=OK:id=r3\x1b\\\x1b]5522;type=read:status=DONE:id=r3\x1b\\",
  ]);
  t.dispose();
});

test("clipboard (OSC 5522): without a listener, reads and writes are refused", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(
    t,
    `\x1b]5522;type=read:id=r;${b64("text/plain")}\x1b\\` +
      `\x1b]5522;type=write:id=w\x1b\\\x1b]5522;type=wdata\x1b\\`,
  );
  assert.equal(
    out.join(""),
    "\x1b]5522;type=read:status=EPERM:id=r\x1b\\\x1b]5522;type=write:status=EPERM:id=w\x1b\\",
  );
  t.dispose();
});

test("clipboard (OSC 52): a write goes to onClipboardWrite with no reply", async () => {
  const t = createTerminal();
  const writes: { id: string; location: string; items: unknown }[] = [];
  t.onClipboardWrite((w) => writes.push(w));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(t, `\x1b]52;c;${b64("hello 日本")}\x07`);
  assert.equal(writes.length, 1);
  assert.equal(writes[0]!.location, "clipboard");
  assert.deepEqual(writes[0]!.items, [
    { mime: "text/plain", data: new TextEncoder().encode("hello 日本") },
  ]);
  t.replyClipboardWrite(writes[0]!.id);
  assert.deepEqual(out, []);
  t.dispose();
});

test("clipboard (OSC 52): a read goes to onClipboardRead and is answered as OSC 52", async () => {
  const t = createTerminal();
  const reads: { id: string; location: string; list: boolean; mimes: string[] }[] = [];
  t.onClipboardRead((r) => reads.push(r));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(t, "\x1b]52;c;?\x1b\\\x1b]52;c;?\x07");
  assert.deepEqual(
    reads.map(({ location, list, mimes }) => ({ location, list, mimes })),
    [
      { location: "clipboard", list: false, mimes: ["text/plain"] },
      { location: "clipboard", list: false, mimes: ["text/plain"] },
    ],
  );
  t.replyClipboardReadData(reads[0]!.id, [
    { mime: "text/plain", data: new TextEncoder().encode("hi") },
  ]);
  t.replyClipboardReadError(reads[1]!.id, "EPERM");
  assert.deepEqual(out, ["\x1b]52;c;aGk=\x1b\\", "\x1b]52;c;\x07"]);
  t.dispose();
});

test("clipboard (OSC 52): without a listener, a read gets an empty reply", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(t, `\x1b]52;c;?\x07\x1b]52;c;${b64("x")}\x07`);
  assert.equal(out.join(""), "\x1b]52;c;\x07");
  t.dispose();
});

const osc72 = (meta: string, payload = "") =>
  `\x1b]72;${meta}${payload ? ";" + payload : ""}\x1b\\`;

test("drag and drop (OSC 72): support query is answered before DA1", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(t, osc72("t=q:i=3") + "\x1b[c");
  assert.equal(out.join(""), "\x1b]72;t=q:i=3\x1b\\\x1b[?1;2c");
  t.dispose();
});

test("drag and drop (OSC 72): accepting a drop and reading its data", async () => {
  const t = createTerminal();
  const events: unknown[] = [];
  t.onDnd((e) => events.push(e));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));

  assert.equal(t.dropAccepting(), false);
  assert.equal(t.dropMove({ x: 1, y: 1, pixelX: 8, pixelY: 16 }, ["text/plain"]), false);
  await write(t, osc72("t=a", "text/plain"));
  assert.equal(t.dropAccepting(), true);
  assert.deepEqual(t.dropAcceptedMimes(), ["text/plain"]);

  const loc = { x: 2, y: 3, pixelX: 20, pixelY: 60 };
  assert.equal(t.dropMove(loc, ["text/plain", "text/uri-list"]), true);
  await write(t, osc72("t=m:o=1", "text/plain"));
  assert.equal(t.dropDrop(loc, ["text/plain", "text/uri-list"], { copy: true }), true);
  assert.deepEqual(out, [
    "\x1b]72;t=m:x=2:y=3:X=20:Y=60:o=3;text/plain text/uri-list\x1b\\",
    "\x1b]72;t=M:x=2:y=3:X=20:Y=60:o=1;text/plain text/uri-list\x1b\\",
  ]);
  out.length = 0;

  await write(t, osc72("t=r:x=1"));
  assert.deepEqual(events.slice(0, 3), [
    { type: "dropEnabled", mimes: ["text/plain"] },
    { type: "dropResponse", operation: "copy", mimes: ["text/plain"] },
    { type: "dropRequest", request: { drop: 1, type: "data", index: 1 } },
  ]);
  t.replyDropData(
    { drop: 1, type: "data", index: 1 },
    { kind: "mime" },
    new TextEncoder().encode("hi"),
  );
  assert.deepEqual(out, [
    `\x1b]72;t=r:x=1:m=1;${b64("hi")}\x1b\\\x1b]72;t=r:x=1:m=0\x1b\\`,
  ]);
  out.length = 0;
  // 答え終わった頼みには、もう答えない
  t.replyDropError({ drop: 1, type: "data", index: 1 }, "EIO", "oops");
  assert.deepEqual(out, []);
  await write(t, osc72("t=r:x=1"));
  t.replyDropError({ drop: 1, type: "data", index: 1 }, "EIO", "oops");
  assert.deepEqual(out, ["\x1b]72;t=R:x=1;EIO:oops\x1b\\"]);

  // エラーで答えると、ドロップは終わる
  assert.deepEqual(events[4], { type: "dropFinished", operation: null });

  t.dropDrop(loc, ["text/plain"]);
  await write(t, osc72("t=r:o=2"));
  assert.deepEqual(events[5], { type: "dropFinished", operation: "move" });

  // 次のドロップが同じ番号のデータを頼んでいても、終わったドロップの頼みへの答えは送らない
  t.dropDrop(loc, ["text/plain"]);
  await write(t, osc72("t=r:x=1"));
  const next = { drop: 3, type: "data", index: 1 } as const;
  assert.deepEqual(events[6], { type: "dropRequest", request: next });
  out.length = 0;
  t.replyDropError({ ...next, drop: 1 }, "EIO", "late");
  assert.deepEqual(out, []);
  t.replyDropError(next, "EIO", "oops");
  assert.deepEqual(out, ["\x1b]72;t=R:x=1;EIO:oops\x1b\\"]);
  await write(t, osc72("t=A"));
  assert.equal(t.dropAccepting(), false);
  t.dispose();
});

test("drag and drop (OSC 72): a data request with no listener is refused", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(t, osc72("t=a"));
  const loc = { x: 0, y: 0, pixelX: 0, pixelY: 0 };
  t.dropMove(loc, ["text/plain"]);
  t.dropDrop(loc, ["text/plain"]);
  out.length = 0;
  await write(t, osc72("t=r:x=1"));
  assert.deepEqual(out, ["\x1b]72;t=R:x=1;EPERM\x1b\\"]);
  t.dispose();
});

test("drag and drop (OSC 72): starting a drag", async () => {
  const t = createTerminal();
  const events: any[] = [];
  t.onDnd((e) => events.push(e));
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));

  await write(t, osc72("t=o:x=1", "1:abc"));
  assert.equal(t.dragOffersEnabled(), true);
  assert.equal(t.dragMachineId(), "1:abc");
  assert.equal(t.dragGesture({ x: 4, y: 5, pixelX: 40, pixelY: 100 }), true);
  await write(
    t,
    osc72("t=o:o=3", "text/plain text/uri-list") +
      osc72("t=p:x=0", b64("hello")) +
      osc72("t=p:x=-1:y=32:X=1:Y=1", b64(new Uint8Array([1, 2, 3, 4]))) +
      osc72("t=P:x=-1"),
  );
  assert.deepEqual(out, ["\x1b]72;t=o:x=4:y=5:X=40:Y=100\x1b\\"]);
  out.length = 0;
  const start = events.at(-1);
  assert.equal(start.type, "dragStart");
  assert.equal(start.drag, 1);
  assert.deepEqual(start.operations, { copy: true, move: true });
  assert.deepEqual(start.mimes, ["text/plain", "text/uri-list"]);
  assert.deepEqual(start.data, [new TextEncoder().encode("hello"), null]);
  assert.deepEqual(start.images, [
    { format: "rgba", width: 1, height: 1, opacity: 0, data: new Uint8Array([1, 2, 3, 4]) },
  ]);
  assert.equal(start.image, 0);
  assert.equal(start.machineId, "1:abc");

  // ほかのドラッグの知らせは受けない。番号を省くと、いまのドラッグの知らせになる
  assert.equal(t.dragStarted(0), false);
  assert.equal(t.dragError("EIO", "late", 2), false);
  assert.equal(t.dragStarted(), true);
  t.dragAccepted(0, start.drag);
  t.dragAction("move", start.drag);
  t.dragDropped(start.drag);
  t.requestDragData(1);
  assert.equal(t.dragAccepted(0, 2), false);
  assert.equal(t.dragAction(null, 2), false);
  assert.equal(t.dragDropped(2), false);
  assert.equal(t.requestDragData(1, 2), false);
  assert.equal(t.requestDragEntry(1, 2), false);
  assert.equal(t.dragFinished(true, 2), false);
  assert.deepEqual(out, [
    "\x1b]72;t=E;OK\x1b\\",
    "\x1b]72;t=e:x=1:y=0\x1b\\",
    "\x1b]72;t=e:x=2:o=2\x1b\\",
    "\x1b]72;t=e:x=3\x1b\\",
    "\x1b]72;t=e:x=5:y=1\x1b\\",
  ]);
  await write(t, osc72("t=e:y=1:m=1", b64("ab")) + osc72("t=e:y=1:m=0"));
  assert.deepEqual(events.at(-1), {
    type: "dragData",
    index: 1,
    data: new TextEncoder().encode("ab"),
  });
  await write(t, osc72("t=E:y=-1"));
  assert.deepEqual(events.at(-1), { type: "dragCanceled" });
  assert.equal(t.dragFinished(), false);
  t.dispose();
});

test("drag and drop (OSC 72): a drag start with no listener is refused", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(t, osc72("t=o:x=1"));
  t.dragGesture({ x: 0, y: 0, pixelX: 0, pixelY: 0 });
  out.length = 0;
  await write(t, osc72("t=o:o=1", "text/plain") + osc72("t=P:x=-1"));
  assert.deepEqual(out, ["\x1b]72;t=E;EPERM\x1b\\"]);
  assert.equal(t.dragStarted(), false);
  t.dispose();
});

const osc5113 = (body: string) => `\x1b]5113;${body}\x1b\\`;

test("file transfer (OSC 5113): a send session runs from start to finish", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  const events: FileTransferEvent[] = [];
  t.onFileTransfer((e) => events.push(e));
  await write(
    t,
    osc5113("ac=send;id=s1") +
      osc5113(`ac=file;id=s1;fid=f1;n=${b64("/tmp/a")};mod=1700000000000000000;prm=420;zip=zlib`) +
      osc5113("ac=end_data;id=s1;fid=f1;d=AQID") +
      osc5113("ac=finish;id=s1"),
  );
  assert.deepEqual(events, [
    { type: "send", id: "s1", bypass: null, quiet: 0, paths: null },
    {
      type: "file",
      id: "s1",
      fileId: "f1",
      name: "/tmp/a",
      fileType: "regular",
      compression: "zlib",
      transmission: "simple",
      mtime: 1700000000000000000n,
      permissions: 420,
      size: null,
      parent: null,
    },
    { type: "data", id: "s1", fileId: "f1", data: new Uint8Array([1, 2, 3]), end: true },
    { type: "finish", id: "s1" },
  ]);
  t.replyFileTransferOk("s1");
  t.replyFileTransferStarted("s1", "f1");
  t.replyFileTransferOk("s1", { fileId: "f1", size: 3 });
  t.replyFileTransferError("s1", "EIO", { fileId: "f1", message: "bad" });
  assert.equal(
    out.join(""),
    osc5113(`ac=status;id=s1;st=${b64("OK")}`) +
      osc5113(`ac=status;id=s1;fid=f1;st=${b64("STARTED")}`) +
      osc5113(`ac=status;id=s1;fid=f1;st=${b64("OK")};sz=3`) +
      osc5113(`ac=status;id=s1;fid=f1;st=${b64("EIO:bad")}`),
  );
  t.dispose();
});

test("file transfer (OSC 5113): a receive session sends the listing and the data", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  const events: FileTransferEvent[] = [];
  t.onFileTransfer((e) => events.push(e));
  await write(
    t,
    osc5113("ac=receive;id=r1;sz=1") + osc5113(`ac=file;id=r1;fid=f1;n=${b64("/d")}`),
  );
  assert.equal(events[0].type, "receive");
  t.replyFileTransferOk("r1");
  t.replyFileTransferListing("r1", {
    requestId: "f1",
    entryId: "e1",
    name: "/d/a",
    fileType: "regular",
    size: 5,
  });
  t.replyFileTransferOk("r1", { name: "/home/u" });
  t.replyFileTransferData("r1", "e1", new TextEncoder().encode("hello"), true);
  assert.equal(
    out.join(""),
    osc5113(`ac=status;id=r1;st=${b64("OK")}`) +
      osc5113(`ac=file;id=r1;fid=f1;st=${b64("e1")};n=${b64("/d/a")};ft=regular;sz=5`) +
      osc5113(`ac=status;id=r1;st=${b64("OK")};n=${b64("/home/u")}`) +
      osc5113(`ac=end_data;id=r1;fid=e1;d=${b64("hello")}`),
  );
  t.dispose();
});

test("file transfer (OSC 5113): cancel, and without a listener sessions are refused", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(
    t,
    osc5113("ac=send;id=a") + osc5113("ac=receive;id=b") + osc5113("ac=cancel;id=c"),
  );
  assert.equal(
    out.join(""),
    osc5113(`ac=status;id=a;st=${b64("EPERM:User refused the transfer")}`) +
      osc5113(`ac=status;id=b;st=${b64("EPERM:User refused the transfer")}`) +
      osc5113(`ac=status;id=c;st=${b64("CANCELED")}`),
  );
  t.dispose();
});

test("with a listener, requests are not answered until the host answers", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  const reads: { id: string }[] = [];
  const transfers: FileTransferEvent[] = [];
  t.onClipboardRead((r) => reads.push(r));
  t.onFileTransfer((e) => transfers.push(e));
  await write(
    t,
    `\x1b]5522;type=read:id=r;${b64("text/plain")}\x1b\\` +
      osc5113("ac=send;id=a") +
      osc5113("ac=cancel;id=c"),
  );
  // 聞き手がいれば、既定の応答は出さない（あとで答えるときに二重にしない）。
  assert.deepEqual(out, []);
  assert.equal(reads.length, 1);
  assert.equal(transfers.length, 2);
  t.replyClipboardReadError(reads[0]!.id, "EPERM");
  t.refuseFileTransfer("a");
  assert.equal(
    out.join(""),
    "\x1b]5522;type=read:status=EPERM:id=r\x1b\\" +
      osc5113(`ac=status;id=a;st=${b64("EPERM:User refused the transfer")}`),
  );
  t.dispose();
});

test("answers come out in the order of the requests, before replies to what follows in the same write", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  t.onNotificationAlive((id) => t.replyNotificationAlive(id, ["7"]));
  t.onClipboardRead((r) => t.replyClipboardReadError(r.id, "EPERM"));
  t.registerOscHandler(777, (data) => t.input(`<${data}>`));
  const da1 = "\x1b[?1;2c";
  await write(
    t,
    // 聞き手がその場で答える頼み（通知・クリップボード・登録した OSC）と、聞き手がいない頼み（ファイル転送）
    "\x1b]99;i=1:p=alive;\x1b\\\x1b[c\x1b]52;c;?\x07\x1b[c\x1b]777;q\x07\x1b[c" +
      osc5113("ac=cancel;id=c") +
      "\x1b[c",
  );
  assert.equal(
    out.join(""),
    `\x1b]99;i=1:p=alive;7\x1b\\${da1}\x1b]52;c;\x07${da1}<q>${da1}` +
      osc5113(`ac=status;id=c;st=${b64("CANCELED")}`) +
      da1,
  );
  t.dispose();
});

test("many requests in one write are all answered, and other tasks run in between", async () => {
  const t = createTerminal();
  let asked = 0;
  t.onNotificationQuery((id) => {
    asked++;
    t.replyNotificationQuery(id);
  });
  let ticks = 0;
  const timer = setInterval(() => ticks++, 0);
  await write(t, "\x1b]99;i=1:p=?;\x1b\\".repeat(50_000));
  clearInterval(timer);
  assert.equal(asked, 50_000);
  assert.ok(ticks > 0);
  t.dispose();
});

test("file transfer (OSC 5113): without a listener, replies follow quiet", async () => {
  const t = createTerminal();
  const out: string[] = [];
  t.onData((d) => out.push(dec.decode(d)));
  await write(
    t,
    osc5113("ac=send;id=a;q=1") +
      osc5113("ac=send;id=b;q=2") +
      osc5113("ac=cancel;id=a"),
  );
  assert.equal(
    out.join(""),
    osc5113(`ac=status;id=a;st=${b64("EPERM:User refused the transfer")}`),
  );
  t.dispose();
});

test("answers without a listener stay within 16 times the asking sequence", async () => {
  const enc = new TextEncoder();
  const loc = { x: 0, y: 0, pixelX: 0, pixelY: 0 };
  const none = async () => {};
  const cases: [string, (t: Terminal) => Promise<void>, string][] = [
    ["clipboard read", none, `\x1b]5522;type=read;${b64("text/plain")}\x1b\\`],
    [
      "clipboard write",
      (t) => write(t, "\x1b]5522;type=write\x1b\\"),
      "\x1b]5522;type=wdata\x1b\\",
    ],
    [
      "drop data request",
      async (t) => {
        await write(t, osc72("t=a"));
        t.dropMove(loc, ["text/plain"]);
        t.dropDrop(loc, ["text/plain"]);
      },
      osc72("t=r:x=1"),
    ],
    [
      "drag start",
      async (t) => {
        await write(t, osc72("t=o:x=1"));
        t.dragGesture(loc);
        await write(t, osc72("t=o:o=1", "text/plain"));
      },
      osc72("t=P:x=-1"),
    ],
    ["file send", none, osc5113("ac=send;id=a")],
    ["file receive", none, osc5113("ac=receive;id=b")],
    ["file cancel", none, osc5113("ac=cancel;id=c")],
  ];
  for (const [name, setup, trigger] of cases) {
    const t = createTerminal();
    let out = 0;
    t.onData((d) => (out += d.length));
    await setup(t);
    out = 0;
    await write(t, trigger);
    const input = enc.encode(trigger).length;
    assert.ok(out > 0, name);
    assert.ok(out <= 16 * input, `${name}: ${out} > 16 * ${input}`);
    t.dispose();
  }
});
