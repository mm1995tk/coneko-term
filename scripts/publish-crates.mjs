// ワークスペースの crate を、依存の順に crates.io へ公開する（公開済みの版は飛ばす）。
// release.yml の crates-io ジョブと、check.yml の公開の予行（publish-dry-run）が使う。
//
// 使い方: node scripts/publish-crates.mjs <pending|publish|dry-run|unlock>
//   pending : 公開する crate のうち、今の版が crates.io にまだ無いものの名前を 1 行ずつ標準出力に出す（無ければ何も出さない）
//   publish : 今の版が crates.io にまだ無い crate を公開する（cargo publish --workspace）。全部公開済みなら何もしない
//   dry-run : publish と同じ crate を、公開せずに検証する（--dry-run --allow-dirty。版を仮の版にした作業ツリーで回す）
//   unlock  : NEVER_PUBLISH 以外の crate の `publish = false` を Cargo.toml から消す。CI の「公開する状態の予行」専用で、
//             作業ツリーを書き換えるだけでコミットしない（未公開の crate がそのまま公開できる形かを、外す前から確かめるため）
//
// 公開する crate は Cargo.toml の `publish` で決まる（`publish = false` でないもの）。名前は並べない。
// 依存の順（外部規格の定義 → コーデック → 本体）と、前の crate が crates.io の index に載るまでの待ちは cargo に任せる。
// cargo publish --workspace は、まとめて出す crate を一時的なローカルの registry に置いて検証するので、
// 依存先が crates.io にまだ無くても検証できる。途中で落ちたら、もう一度回せば公開済みのものを除いて続きから出る。
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// crate として公開しない crate。WASM バインディングは npm のパッケージに入れて配る。
// 公開できる形（`publish = false` でない）になっていたら止める。unlock もこれには触らない
export const NEVER_PUBLISH = ["coneko-term-wasm"];

const USER_AGENT = "coneko-term-release (https://github.com/mm1995tk/coneko-term)";

function metadata(root) {
  const out = execFileSync("cargo", ["metadata", "--no-deps", "--offline", "--format-version", "1"], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  return JSON.parse(out);
}

// crates.io に公開する crate か。`publish = false` は []、書いていなければ null になる。
// crates.io 以外の registry だけを並べた crate は、この仕組みでは扱わない
function publishable(pkg) {
  if (pkg.publish == null) return true;
  if (pkg.publish.length === 0) return false;
  if (pkg.publish.includes("crates-io")) return true;
  throw new Error(`${pkg.name}: publish に crates.io 以外の registry だけがある（${pkg.publish.join(", ")}）。この仕組みでは扱わない`);
}

/**
 * ワークスペースのメタデータ（`cargo metadata --no-deps`）から、crates.io に公開する crate を決める。
 * NEVER_PUBLISH の crate がワークスペースに無いとき（名前を変えたときに歯止めが空振りしないように）と、
 * NEVER_PUBLISH の crate が公開できる形になっているときは、例外を投げる。
 * @param {{ packages: { name: string, version: string, publish: string[] | null }[] }} meta
 * @returns {{ name: string, version: string }[]} 公開する crate（メタデータの並びのまま。順序は cargo が決める）
 */
export function cratesToPublish(meta) {
  const byName = new Map(meta.packages.map((p) => [p.name, p]));
  for (const name of NEVER_PUBLISH) {
    const pkg = byName.get(name);
    if (!pkg) throw new Error(`${name}: ワークスペースに無い（scripts/publish-crates.mjs の NEVER_PUBLISH を直す）`);
    if (publishable(pkg)) throw new Error(`${name}: crate として公開しない（Cargo.toml に publish = false が要る）`);
  }
  return meta.packages.filter(publishable).map((p) => ({ name: p.name, version: p.version }));
}

/**
 * 公開する crate と、crates.io にある版の有無から、cargo publish に渡す引数を作る。
 * @param {{ name: string, version: string }[]} crates cratesToPublish の結果
 * @param {Set<string>} published 今の版が crates.io にある crate の名前
 * @param {{ dryRun: boolean }} options
 * @returns {{ pending: string[], args: string[] | null }} pending は未公開の crate。args は cargo の引数（公開するものが無ければ null）
 */
export function publishPlan(crates, published, { dryRun }) {
  const pending = crates.filter((c) => !published.has(c.name)).map((c) => c.name);
  if (pending.length === 0) return { pending, args: null };
  const args = ["publish", "--workspace", "--locked"];
  // 公開済みの crate は除く。除いた crate に依存する crate は、それを crates.io から解決する
  for (const c of crates) if (published.has(c.name)) args.push("--exclude", c.name);
  if (dryRun) args.push("--allow-dirty", "--dry-run");
  return { pending, args };
}

// 今の版が crates.io にあるか。200 ならある、404 なら無い。それ以外（ネットワークの失敗・429・5xx など）は例外を投げる。
// 失敗を「ある」と読むと、何も公開せずに成功で終わってしまうため
async function isPublished({ name, version }) {
  const url = `https://crates.io/api/v1/crates/${encodeURIComponent(name)}/${encodeURIComponent(version)}`;
  const res = await fetch(url, { headers: { "User-Agent": USER_AGENT } });
  if (res.status === 200) return true;
  if (res.status === 404) return false;
  throw new Error(`${name}@${version}: crates.io の応答が ${res.status}（${url}）`);
}

async function publishedSet(crates) {
  const published = new Set();
  for (const c of crates) if (await isPublished(c)) published.add(c.name);
  return published;
}

/**
 * crate の Cargo.toml の [package] から `publish = false` の行を消した文字列を返す。消す行が無ければ null。
 * @param {string} text Cargo.toml の中身
 * @returns {string | null}
 */
export function removePublishFalse(text) {
  const lines = text.split("\n");
  let table = null;
  let removed = false;
  const kept = lines.filter((line) => {
    const header = line.match(/^\s*\[([^\]]+)\]\s*(#.*)?$/);
    if (header) table = header[1].trim();
    if (table === "package" && /^\s*publish\s*=\s*false\s*(#.*)?$/.test(line)) {
      removed = true;
      return false;
    }
    return true;
  });
  return removed ? kept.join("\n") : null;
}

/**
 * NEVER_PUBLISH 以外のワークスペースの crate から `publish = false` を消す（Cargo.toml を書き換える）。
 * 消した後に、NEVER_PUBLISH 以外が全部公開できる形で、NEVER_PUBLISH は公開できない形のままであることを確かめる。
 * @param {string} root ワークスペースのルート
 */
export function unlock(root) {
  const meta = metadata(root);
  for (const pkg of meta.packages) {
    if (NEVER_PUBLISH.includes(pkg.name) || publishable(pkg)) continue;
    const text = fs.readFileSync(pkg.manifest_path, "utf8");
    const next = removePublishFalse(text);
    if (next == null) throw new Error(`${pkg.name}: ${pkg.manifest_path} の [package] に publish = false の行が無い`);
    fs.writeFileSync(pkg.manifest_path, next);
    console.error(`${pkg.name}: publish = false を外した（作業ツリーだけ）`);
  }
  // 外した結果、NEVER_PUBLISH 以外が全部公開できる形になったことを確かめる
  const after = metadata(root);
  const locked = after.packages.filter((p) => !NEVER_PUBLISH.includes(p.name) && !publishable(p));
  if (locked.length > 0) throw new Error(`publish = false を外せなかった: ${locked.map((p) => p.name).join(", ")}`);
  cratesToPublish(after);
}

async function main(command) {
  const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "..");
  if (command === "unlock") return unlock(root);
  if (!["pending", "publish", "dry-run"].includes(command)) {
    throw new Error("使い方: node scripts/publish-crates.mjs <pending|publish|dry-run|unlock>");
  }
  const crates = cratesToPublish(metadata(root));
  const published = await publishedSet(crates);
  const { pending, args } = publishPlan(crates, published, { dryRun: command === "dry-run" });
  if (command === "pending") {
    for (const name of pending) console.log(name);
    return;
  }
  for (const c of crates) {
    console.error(`${c.name}@${c.version}: ${published.has(c.name) ? "crates.io に公開済み。飛ばす" : "公開する"}`);
  }
  if (args == null) {
    console.error("公開する crate は全部 crates.io に公開済み");
    return;
  }
  console.error(`cargo ${args.join(" ")}`);
  const r = spawnSync("cargo", args, { cwd: root, stdio: "inherit" });
  if (r.error) throw r.error;
  if (r.status !== 0) process.exit(r.status ?? 1);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main(process.argv[2]).catch((e) => {
    console.error(`error: ${e.message}`);
    process.exit(1);
  });
}
