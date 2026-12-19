// scripts/publish-crates.mjs のテスト。nix flake check の publish-crates で回す（node --test）。
// crates.io を見る部分（ネットワークが要る）は回さない。それは CI の公開の予行（check.yml の publish-dry-run）で回る。
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { cratesToPublish, publishPlan, removePublishFalse, unlock } from "./publish-crates.mjs";

const repo = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");

function pkg(name, publish, version = "1.0.0") {
  return { name, version, publish, manifest_path: `/workspace/crates/${name}/Cargo.toml` };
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

test("[package] の publish = false だけを消し、直前のコメントも残す", () => {
  const before = '[package]\nname = "example"\n# 公開は保留\npublish = false\n\n[dependencies]\n';
  const after = '[package]\nname = "example"\n# 公開は保留\n\n[dependencies]\n';
  assert.equal(removePublishFalse(before), after);
});

test("publish = false が無ければ null を返す", () => {
  assert.equal(removePublishFalse('[package]\nname = "example"\npublish = true\n'), null);
});

for (const table of ["package.metadata.foo", "dependencies"]) {
  test(`[${table}] の publish = false は消さない`, () => {
    const text = `[package]\nname = "example"\n\n[${table}]\npublish = false\n`;
    assert.equal(removePublishFalse(text), null);
  });
}

test("publish = false の末尾にコメントがあっても行ごと消す", () => {
  assert.equal(removePublishFalse('[package]\npublish = false # x\nname = "example"\n'), '[package]\nname = "example"\n');
});

// 実際のワークスペースもオフラインで調べる。
test("実際の公開対象に本体・コーデック・外部規格の定義が含まれ、WASM は含まれない", () => {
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
  for (const name of ["coneko-term", "coneko-term-codec", "terminal-control-functions"]) {
    assert.ok(result.some((c) => c.name === name), name);
  }
  assert.ok(!result.some((c) => c.name === "coneko-term-wasm"));
});

// 一時ディレクトリに、このリポジトリのルートと各 crate の Cargo.toml を写し、空の src/lib.rs を置いたワークスペースを作る
function workspace() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "publish-crates-"));
  fs.copyFileSync(path.join(repo, "Cargo.toml"), path.join(dir, "Cargo.toml"));
  for (const name of fs.readdirSync(path.join(repo, "crates"))) {
    const manifest = path.join(repo, "crates", name, "Cargo.toml");
    if (!fs.existsSync(manifest)) continue;
    fs.mkdirSync(path.join(dir, "crates", name, "src"), { recursive: true });
    fs.copyFileSync(manifest, path.join(dir, "crates", name, "Cargo.toml"));
    fs.writeFileSync(path.join(dir, "crates", name, "src", "lib.rs"), "");
  }
  return dir;
}

function publishOf(dir) {
  const meta = JSON.parse(
    execFileSync("cargo", ["metadata", "--no-deps", "--offline", "--format-version", "1"], { cwd: dir, encoding: "utf8" }),
  );
  return new Map(meta.packages.map((p) => [p.name, p.publish]));
}

// CI の「公開する状態の予行」が外すのは、WASM バインディング以外の crate の publish = false だけ
test("unlock は WASM バインディング以外の publish = false を外し、WASM バインディングには触らない", () => {
  const dir = workspace();
  try {
    const wasmManifest = path.join(dir, "crates", "coneko-term-wasm", "Cargo.toml");
    const wasmBefore = fs.readFileSync(wasmManifest, "utf8");
    unlock(dir);
    const publish = publishOf(dir);
    for (const [name, value] of publish) {
      if (name === "coneko-term-wasm") assert.deepEqual(value, [], name);
      else assert.equal(value, null, name);
    }
    assert.equal(fs.readFileSync(wasmManifest, "utf8"), wasmBefore);
    // 外した後も、公開する crate の決め方は通る（WASM バインディングは入らない）
    const names = cratesToPublish({ packages: [...publish].map(([name, p]) => ({ name, version: "0.0.0", publish: p })) }).map(
      (c) => c.name,
    );
    assert.ok(!names.includes("coneko-term-wasm"));
    assert.ok(names.includes("coneko-term"));
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
