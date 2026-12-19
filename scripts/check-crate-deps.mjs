// crate どうしの依存の向きを検査する（WASM → 本体 → コーデック → 外部規格の定義）。
// nix flake check の crate-deps で回す（flake-packages.nix）。
//
// 使い方: node scripts/check-crate-deps.mjs [ワークスペースのルート]
// ルートを省くとこのリポジトリを見る。違反をすべて標準エラーに 1 行ずつ出して 1 で終わる。違反が無ければ 0 で終わる。
//
// `cargo metadata --no-deps` の出力だけを使う。依存を解決しないので、ネットワークも vendoring も要らない。
//
// 依存の種類は区別しない。通常・開発用（dev）・ビルド用（build）・条件付き（[target.'cfg(...)'.dependencies]）・
// feature で入るもの（optional）は、どれも禁止の対象にする。
//   - 開発用: cargo は開発用の依存の循環を許すので、逆向きの依存がビルドを通ったまま入り込める。
//     本体のテストが規格定義の定数を使うと、固定のバイト列で規格値を確かめるテストが誤りを検出できなくなる。
//   - ビルド用: build.rs を通して、依存先から生成したコードが入る。
//   - 条件付き・optional: どれかの target や feature ではビルドに入る。
//
// 依存先は package の本当の名前（メタデータの name）で見て、別名（rename）は見ない。出どころ（path・crates.io・git）も区別しない。
import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

// forbid: "any" はどの crate への依存も禁止する（ワークスペースの crate も外部の crate も）。
// transitive: true なら、ワークスペースの crate を経由した間接の依存も見る。
//   1 段目はどの種類の依存も辿り、2 段目からは開発用の依存を辿らない（間にある crate の開発用の依存は、依存元のビルドに入らない）。
//   外部の crate を間に挟む経路は辿らない（--no-deps では外部の crate の依存が出ない）。
const RULES = [
  // 外部規格の定義: no_std で、ほかの crate に依存しない
  { from: "terminal-control-functions", forbid: "any", transitive: true },
  // コーデック: 端末本体・WASM に依存しない
  { from: "coneko-term-codec", forbid: ["coneko-term", "coneko-term-wasm"], transitive: true },
  // 端末本体: 規格定義はコーデックが再公開したものを使い、直接は依存しない（コーデック経由は許す）
  { from: "coneko-term", forbid: ["terminal-control-functions"], transitive: false },
];

function metadata(root) {
  const out = execFileSync("cargo", ["metadata", "--no-deps", "--offline", "--format-version", "1"], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  return JSON.parse(out);
}

function describe(dep) {
  const notes = [];
  if (dep.kind) notes.push(dep.kind);
  if (dep.target) notes.push(`target ${dep.target}`);
  if (dep.optional) notes.push("optional");
  if (dep.rename) notes.push(`as ${dep.rename}`);
  return notes.length ? ` (${notes.join(", ")})` : "";
}

/**
 * `cargo metadata --format-version 1`（--no-deps でよい）の出力を RULES と突き合わせ、違反を説明する文字列の配列を返す。
 * 違反が無ければ空の配列。規則に出てくる crate がワークスペースに無いときも、1 件の違反として返す。
 * 各文字列は経路と最後の依存の種類（例: `coneko-term-codec -> coneko-term (dev): 禁止した依存`）。
 * @param {{ packages: Array<{ name: string, manifest_path: string, dependencies: Array<{ name: string, path?: string | null, kind: string | null, target: string | null, optional: boolean, rename: string | null }> }> }} meta
 *   JSON を読んだもの。dependencies の各要素は cargo metadata の依存の項目
 * @returns {string[]}
 */
export function check(meta) {
  const errors = [];
  // ワークスペースの crate は、名前ではなく場所（Cargo.toml のあるディレクトリ）で引く。
  // crates.io の同じ名前の crate と取り違えないため
  const byDir = new Map(meta.packages.map((p) => [path.dirname(p.manifest_path), p]));
  const byName = new Map(meta.packages.map((p) => [p.name, p]));

  for (const rule of RULES) {
    const root = byName.get(rule.from);
    if (!root) {
      // crate の名前を変えたときに、検査が黙って空振りしないようにする
      errors.push(`${rule.from}: ワークスペースに無い（scripts/check-crate-deps.mjs の規則を直す）`);
      continue;
    }
    const forbidden = (name) => rule.forbid === "any" || rule.forbid.includes(name);
    const seen = new Set([root.manifest_path]);
    // 幅優先で辿る。queue の各要素は、そこまでの経路（package の名前の並び）と、辿り着いた package
    const queue = [{ trail: [root.name], pkg: root, first: true }];
    while (queue.length > 0) {
      const { trail, pkg, first } = queue.shift();
      for (const dep of pkg.dependencies) {
        if (!first && dep.kind === "dev") continue;
        if (forbidden(dep.name)) {
          // 違反した依存の先は辿らない（同じ原因の違反が重ねて出るだけなので）
          errors.push(`${[...trail, dep.name].join(" -> ")}${describe(dep)}: 禁止した依存`);
          continue;
        }
        if (!rule.transitive || dep.path == null) continue;
        const next = byDir.get(dep.path);
        if (!next || seen.has(next.manifest_path)) continue;
        seen.add(next.manifest_path);
        queue.push({ trail: [...trail, dep.name], pkg: next, first: false });
      }
    }
  }
  return errors;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = path.resolve(process.argv[2] ?? path.join(path.dirname(fileURLToPath(import.meta.url)), ".."));
  const errors = check(metadata(root));
  for (const e of errors) console.error(`error: ${e}`);
  if (errors.length > 0) process.exit(1);
  console.log("crate の依存の向き: 違反なし");
}
