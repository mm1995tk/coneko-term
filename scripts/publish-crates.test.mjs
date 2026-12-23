// scripts/publish-crates.mjs のテスト。nix flake check の publish-crates で回す（node --test）。
// crates.io を見る部分（ネットワークが要る）は回さない。それは CI の公開の予行（check.yml の publish-dry-run）で回る。
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { cratesToPublish, publishPlan } from "./publish-crates.mjs";

const repo = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");

function pkg(name, publish, version = "1.0.0") {
  return { name, version, publish };
}

test("公開できる crate の名前と版だけを入力順に返す", () => {
  const packages = [
    pkg("zeta", null, "2.0.0"),
    pkg("coneko-term-wasm", []),
    pkg("private", []),
    pkg("alpha", ["crates-io"]),
  ];
  assert.deepEqual(cratesToPublish({ packages }), [
    { name: "zeta", version: "2.0.0" },
    { name: "alpha", version: "1.0.0" },
  ]);
});

test("WASM がワークスペースに無ければ NEVER_PUBLISH の見直しを求める", () => {
  assert.throws(() => cratesToPublish({ packages: [pkg("example", null)] }), /NEVER_PUBLISH/);
});

test("WASM が公開できる形なら失敗する", () => {
  assert.throws(() => cratesToPublish({ packages: [pkg("coneko-term-wasm", null)] }), /coneko-term-wasm: .*publish = false が要る/);
});

test("crates.io 以外の registry だけを指定した crate は失敗する", () => {
  const packages = [pkg("coneko-term-wasm", []), pkg("example", ["other-registry"])];
  assert.throws(() => cratesToPublish({ packages }), /example.*other-registry/);
});

const crates = ["first", "second", "third"].map((name) => ({ name, version: "1.0.0" }));

test("全て未公開ならワークスペース全体を公開する", () => {
  assert.deepEqual(publishPlan(crates, new Set(), { dryRun: false }), {
    pending: ["first", "second", "third"],
    args: ["publish", "--workspace", "--locked"],
  });
});

test("予行では引数の末尾に --allow-dirty と --dry-run を付ける", () => {
  assert.deepEqual(publishPlan(crates, new Set(), { dryRun: true }).args, [
    "publish",
    "--workspace",
    "--locked",
    "--allow-dirty",
    "--dry-run",
  ]);
});

test("公開済みの crate は pending から外し --exclude で除く", () => {
  assert.deepEqual(publishPlan(crates, new Set(["first", "third"]), { dryRun: false }), {
    pending: ["second"],
    args: ["publish", "--workspace", "--locked", "--exclude", "first", "--exclude", "third"],
  });
});

test("全て公開済みなら何もしない", () => {
  assert.deepEqual(publishPlan(crates, new Set(crates.map((c) => c.name)), { dryRun: false }), {
    pending: [],
    args: null,
  });
});

// 実際のワークスペースもオフラインで調べる。
test("実際の公開対象に本体・外部規格の定義が含まれ、WASM は含まれない", () => {
  const meta = JSON.parse(
    execFileSync("cargo", ["metadata", "--no-deps", "--offline", "--format-version", "1"], {
      cwd: repo,
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
    }),
  );
  let result;
  assert.doesNotThrow(() => {
    result = cratesToPublish(meta);
  });
  for (const name of ["coneko-term", "terminal-control-functions"]) {
    assert.ok(result.some((c) => c.name === name), name);
  }
  assert.ok(!result.some((c) => c.name === "coneko-term-wasm"));
});
