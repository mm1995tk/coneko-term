// scripts/check-crate-deps.mjs のテスト。nix flake check の crate-deps で回す（node --test）。
//
// 一時ディレクトリに、このリポジトリのルートと各 crate の Cargo.toml を写し、空の src/lib.rs を置いたワークスペースを作る。
// 写しただけのもの（正常な構成）で検査が通ること、禁止した依存を足したもので検査が失敗し、その依存が違反として出ることを確かめる。
// 実物の Cargo.toml を写すので、cargo が開発用・ビルド用・条件付きの依存を実際にどう表すかも一緒に確かめられる。
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { check } from "./check-crate-deps.mjs";

const repo = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
const script = path.join(repo, "scripts", "check-crate-deps.mjs");

const SPEC = "crates/terminal-control-functions";
const CODEC = "crates/coneko-term-codec";
const CORE = "crates/coneko-term";
const FOO = "crates/coneko-term-foo";

function workspace() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "crate-deps-"));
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

// crate の Cargo.toml の table に 1 行足す。table がすでにあればその見出しの直後に、無ければ末尾に見出しごと足す
function addDep(dir, crate, table, line) {
  const file = path.join(dir, crate, "Cargo.toml");
  const lines = fs.readFileSync(file, "utf8").split("\n");
  const at = lines.indexOf(`[${table}]`);
  if (at >= 0) lines.splice(at + 1, 0, line);
  else lines.push("", `[${table}]`, line);
  fs.writeFileSync(file, lines.join("\n"));
}

// 規則に無い crate（coneko-term-foo）をワークスペースに足す
function addFoo(dir) {
  const root = path.join(dir, "Cargo.toml");
  const text = fs.readFileSync(root, "utf8");
  assert.ok(text.includes("members = ["));
  fs.writeFileSync(root, text.replace("members = [", `members = [\n  "${FOO}",`));
  fs.mkdirSync(path.join(dir, FOO, "src"), { recursive: true });
  fs.writeFileSync(
    path.join(dir, FOO, "Cargo.toml"),
    '[package]\nname = "coneko-term-foo"\nversion = "0.0.0"\nedition = "2021"\n\n[dependencies]\n',
  );
  fs.writeFileSync(path.join(dir, FOO, "src", "lib.rs"), "");
}

function run(dir) {
  const r = spawnSync("node", [script, dir], { encoding: "utf8" });
  fs.rmSync(dir, { recursive: true, force: true });
  return r;
}

function assertPasses(dir) {
  const r = run(dir);
  assert.equal(r.status, 0, r.stderr);
}

// 失敗し、violation を含む行が出ること。ほかの違反は出ないこと（足した依存だけが理由で落ちていること）
function assertFails(dir, violation) {
  const r = run(dir);
  assert.equal(r.status, 1, `通ってしまった:\n${r.stdout}${r.stderr}`);
  const errors = r.stderr.split("\n").filter((l) => l.startsWith("error: "));
  assert.deepEqual(errors, [`error: ${violation}: 禁止した依存`], r.stderr);
}

test("正常な構成（このリポジトリの Cargo.toml を写しただけ）は通る", () => {
  assertPasses(workspace());
});

test("このリポジトリそのものも通る", () => {
  const r = spawnSync("node", [script, repo], { encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
});

test("規則に出てくる crate がワークスペースに無ければ失敗する", () => {
  assert.equal(check({ packages: [] }).length, 3);
});

// 規格定義: どの crate にも、どの種類でも依存しない
test("規格定義 → 外部の crate（通常）", () => {
  const dir = workspace();
  addDep(dir, SPEC, "dependencies", 'memchr = "2"');
  assertFails(dir, "terminal-control-functions -> memchr");
});

test("規格定義 → 外部の crate（開発用）", () => {
  const dir = workspace();
  addDep(dir, SPEC, "dev-dependencies", 'memchr = "2"');
  assertFails(dir, "terminal-control-functions -> memchr (dev)");
});

test("規格定義 → 外部の crate（ビルド用）", () => {
  const dir = workspace();
  addDep(dir, SPEC, "build-dependencies", 'memchr = "2"');
  assertFails(dir, "terminal-control-functions -> memchr (build)");
});

test("規格定義 → 外部の crate（条件付き）", () => {
  const dir = workspace();
  addDep(dir, SPEC, "target.'cfg(unix)'.dependencies", 'memchr = "2"');
  assertFails(dir, "terminal-control-functions -> memchr (target cfg(unix))");
});

test("規格定義 → コーデック", () => {
  const dir = workspace();
  addDep(dir, SPEC, "dependencies", 'coneko-term-codec = { path = "../coneko-term-codec" }');
  assertFails(dir, "terminal-control-functions -> coneko-term-codec");
});

// コーデック: 本体・WASM に依存しない（ワークスペースの crate を経由した間接の依存も）
test("コーデック → 本体（開発用）", () => {
  const dir = workspace();
  addDep(dir, CODEC, "dev-dependencies", 'coneko-term = { path = "../coneko-term" }');
  assertFails(dir, "coneko-term-codec -> coneko-term (dev)");
});

test("コーデック → WASM（通常）", () => {
  const dir = workspace();
  addDep(dir, CODEC, "dependencies", 'coneko-term-wasm = { path = "../coneko-term-wasm" }');
  assertFails(dir, "coneko-term-codec -> coneko-term-wasm");
});

test("コーデック → crates.io の本体（同じ名前）", () => {
  const dir = workspace();
  addDep(dir, CODEC, "dependencies", 'coneko-term = "0.2"');
  assertFails(dir, "coneko-term-codec -> coneko-term");
});

test("コーデック → 規則に無い crate → 本体", () => {
  const dir = workspace();
  addFoo(dir);
  addDep(dir, FOO, "dependencies", 'coneko-term = { path = "../coneko-term" }');
  addDep(dir, CODEC, "dependencies", 'coneko-term-foo = { path = "../coneko-term-foo" }');
  assertFails(dir, "coneko-term-codec -> coneko-term-foo -> coneko-term");
});

test("コーデック →（開発用）規則に無い crate → 本体", () => {
  const dir = workspace();
  addFoo(dir);
  addDep(dir, FOO, "dependencies", 'coneko-term = { path = "../coneko-term" }');
  addDep(dir, CODEC, "dev-dependencies", 'coneko-term-foo = { path = "../coneko-term-foo" }');
  assertFails(dir, "coneko-term-codec -> coneko-term-foo -> coneko-term");
});

test("コーデック → 規則に無い crate →（開発用）本体 は通る（間の crate の開発用の依存はビルドに入らない）", () => {
  const dir = workspace();
  addFoo(dir);
  addDep(dir, FOO, "dev-dependencies", 'coneko-term = { path = "../coneko-term" }');
  addDep(dir, CODEC, "dependencies", 'coneko-term-foo = { path = "../coneko-term-foo" }');
  assertPasses(dir);
});

// 本体: 規格定義に直接依存しない（コーデック経由は許す）
test("本体 → 規格定義（通常）", () => {
  const dir = workspace();
  addDep(dir, CORE, "dependencies", 'terminal-control-functions = { path = "../terminal-control-functions" }');
  assertFails(dir, "coneko-term -> terminal-control-functions");
});

test("本体 → 規格定義（ビルド用）", () => {
  const dir = workspace();
  addDep(dir, CORE, "build-dependencies", 'terminal-control-functions = { path = "../terminal-control-functions" }');
  assertFails(dir, "coneko-term -> terminal-control-functions (build)");
});

test("本体 → 規格定義（optional）", () => {
  const dir = workspace();
  addDep(dir, CORE, "dependencies", 'terminal-control-functions = { path = "../terminal-control-functions", optional = true }');
  assertFails(dir, "coneko-term -> terminal-control-functions (optional)");
});

test("本体 → 規格定義（別名）", () => {
  const dir = workspace();
  addDep(dir, CORE, "dependencies", 'spec = { package = "terminal-control-functions", path = "../terminal-control-functions" }');
  assertFails(dir, "coneko-term -> terminal-control-functions (as spec)");
});

test("本体 → コーデック（→ 規格定義）は通る", () => {
  const dir = workspace();
  // 本体はコーデックに依存している（写したワークスペースにも、その依存がそのまま入っている）
  const core = fs.readFileSync(path.join(dir, CORE, "Cargo.toml"), "utf8");
  assert.match(core, /^coneko-term-codec\.workspace = true$/m);
  assertPasses(dir);
});
