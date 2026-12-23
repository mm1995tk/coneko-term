// 依存の向きを検査する。crate どうしの向きと、本体の crate（coneko-term）の中のモジュールどうしの向きを見る。
// あわせて、各 crate の src のファイルの置き方（1 つだけのフォルダー・層の名前・テストだけのファイル）も見る。
// nix flake check の crate-deps で回す（flake-packages.nix）。
//
// 使い方: node scripts/check-crate-deps.mjs [ワークスペースのルート]
// ルートを省くとこのリポジトリを見る。違反をすべて標準エラーに 1 行ずつ出して 1 で終わる。違反が無ければ 0 で終わる。
//
// crate どうしの向きは `cargo metadata --no-deps` の出力だけを使う。依存を解決しないので、ネットワークも vendoring も要らない。
// 依存の種類は区別しない。通常・開発用（dev）・ビルド用（build）・条件付き（[target.'cfg(...)'.dependencies]）・
// feature で入るもの（optional）は、どれも禁止の対象にする。
//   - 開発用: cargo は開発用の依存の循環を許すので、逆向きの依存がビルドを通ったまま入り込める。
//   - ビルド用: build.rs を通して、依存先から生成したコードが入る。
//   - 条件付き・optional: どれかの target や feature ではビルドに入る。
// 依存先は package の本当の名前（メタデータの name）で見て、別名（rename）は見ない。出どころ（path・crates.io・git）も区別しない。
//
// モジュールどうしの向きは、本体の crate のソースを読んで見る（Issue #318）。crate を分けていたころは crate の境界が守っていた
// 「VT の構文は端末を知らない」「変換は端末の状態を知らない」を、ここで守る。コメントと文字列の中は見ない。
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// forbid: "any" はどの crate への依存も禁止する（ワークスペースの crate も外部の crate も）。
// transitive: true なら、ワークスペースの crate を経由した間接の依存も見る。
//   1 段目はどの種類の依存も辿り、2 段目からは開発用の依存を辿らない（間にある crate の開発用の依存は、依存元のビルドに入らない）。
//   外部の crate を間に挟む経路は辿らない（--no-deps では外部の crate の依存が出ない）。
const RULES = [
  // 外部規格の定義: no_std で、ほかの crate に依存しない
  { from: "terminal-control-functions", forbid: "any", transitive: true },
];

// 本体の crate の場所（ワークスペースのルートから）
const CORE = "crates/coneko-term";

// src の直下のモジュール（Issue #332 と、その後の apply の形の計画）。
// - support: 端末に限らず使える道具（base64・仕事量の数え方と計器）。
// - vt: 端末の線の上の形（VT の構文: パーサー・OSC と CSI の共通処理）。
// - screen: 画面（公開）。
// - protocols: プロトコルごとの部品（公開しない。使う側に見せる型は terminal が選んで出す）。
// - terminal: 端末の本体（命令を振り分け、副作用を受け持つ）。
// 本体の中のモジュールの規則。module は src の直下のモジュールの名前。
// そのモジュール（src/<module>.rs と src/<module>/ の下）が `crate::` で使ってよいのは、mayUse に挙げた直下のモジュールだけにする
// （mayUse が "any" ならどれでもよい）。
// `super::` で src の直下まで上がる書き方と、`crate::{...}` のまとめた書き方も違反にする（どのモジュールを使うかが読めないため）。
// #[cfg(test)] の mod の中と、#[cfg(test)] の mod で読み込むファイルは、tests: true の規則のときだけ見る
// （ほかの規則では、テストは端末を使ってよい）。testsMayUse に挙げた名前は、テストの中でだけ mayUse に足す。
// src の直下のモジュールは、どれもここに規則が要る。規則の無いモジュールは違反にする（src の直下に置けるのは、下の 5 つだけ）。
// 依存の向きは support ← vt・screen ← protocols ← terminal。vt と screen は使い合わない。
// protocols の中のプロトコルどうしは使い合わない（例外なし）。
const MODULE_RULES = [
  // 道具（base64・仕事量の数え方と計器）: 端末に限らず使えるもの。ほかのモジュールを使わない。外部規格の定義は使ってよい。
  // テストの中でも使わない（Terminal の振る舞いを確かめるテストは terminal の側に置く）
  { module: "support", mayUse: ["support"], allowed: "support だけ", tests: true },
  // VT の構文（パーサー・OSC と CSI の共通処理）: 線の上の形だけを扱い、画面・プロトコル・端末の本体を使わない。
  // テストの中でも使わない
  { module: "vt", mayUse: ["support", "vt"], allowed: "support・vt だけ", tests: true },
  // 画面: 全部のプロトコルが共有する状態。VT の構文と端末の本体は使わない
  { module: "screen", mayUse: ["support", "screen"], allowed: "support・screen だけ" },
  // プロトコル: 自分の状態と命令を受け取り、自分の出力を返す。端末の本体（Terminal・Event・出口・State）は使わない。
  // crate::protocols は自分のプロトコルを指すときだけ使える（ほかのプロトコルを使わないことは、下の検査で見る）。
  // テストの中も見る。テストは自分の読み取りの関数（from_*）・書き出しの関数（write_*）・apply を直接呼び、
  // 命令をまとめる所（crate::terminal::decode）などの端末の中身は使わない。ただし、根が公開する端末
  // （crate::Terminal・crate::Event）を書き込みから動かすテストは、いまはまだプロトコルのファイルに残っているので許す
  // （置き場所は未決。決まったら testsMayUse を消す）
  {
    module: "protocols",
    mayUse: ["support", "vt", "screen", "protocols"],
    allowed: "support・vt・screen・protocols だけ",
    tests: true,
    testsMayUse: ["Terminal", "Event"],
  },
  // 端末の本体: 機能を組み合わせ、副作用（出口への書き込み・Event への変換）を受け持つ
  { module: "terminal", mayUse: "any" },
];

// プロトコル（src/protocols/<名前>.rs と src/protocols/<名前>/ の下）は、ほかのプロトコルを使わない。
// あるプロトコルの出力をほかのプロトコルの命令に変えるのは、端末の本体（terminal）だけがする（Elm で親が子の Msg を包む形）。
// `crate::protocols::<名前>` と、`super::` で src/protocols まで上がってほかのプロトコルを指す書き方を見る。
// src/protocols まで上がって `{...}` でまとめる書き方も違反にする（どのプロトコルを使うかが読めないため）。
// #[cfg(test)] の mod の中と、#[cfg(test)] の mod で読み込むファイルも見る（テストもほかのプロトコルを使わない）。
// 例外は置かない。

// 変換の関数（from_*・write_*）が引数に取ってはいけない、端末の状態の型。
// 変換はバイト列と命令の型だけで書く。メソッドの self と、#[cfg(test)] の mod の中は見ない
const STATE_TYPES = ["State", "Screen", "Terminal", "Buffer"];

// 結合テスト（tests/）は外部規格の定義を使わない。規格の値は固定のバイト列で書く
// （規格の定義の定数を使うと、規格の値を確かめるテストが定義の誤りを見つけられない）。
// 例外は置かない（src の #[cfg(test)] の mod の中の単体テストは、この検査の対象外）。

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
 * 各文字列は経路と最後の依存の種類（例: `terminal-control-functions -> memchr (dev): 禁止した依存`）。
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

/**
 * Rust のソースから、コメントと文字列・文字のリテラルの中身を空白に置き換えたものを返す。改行は残すので、行の番号は変わらない。
 * ライフタイム（`'a`）は文字のリテラルと見なさない。
 * @param {string} src
 * @returns {string}
 */
export function stripCommentsAndStrings(src) {
  let out = "";
  let i = 0;
  const blank = (s) => s.replace(/[^\n]/g, " ");
  while (i < src.length) {
    const c = src[i];
    const head = src.slice(i, i + 64);
    const raw = /^(b?r)(#*)"/.exec(head);
    if (head.startsWith("//")) {
      const end = src.indexOf("\n", i);
      const stop = end < 0 ? src.length : end;
      out += blank(src.slice(i, stop));
      i = stop;
    } else if (head.startsWith("/*")) {
      // ブロックコメントは入れ子になる
      let depth = 0;
      let j = i;
      while (j < src.length) {
        if (src.startsWith("/*", j)) {
          depth++;
          j += 2;
        } else if (src.startsWith("*/", j)) {
          depth--;
          j += 2;
          if (depth === 0) break;
        } else j++;
      }
      out += blank(src.slice(i, j));
      i = j;
    } else if (raw && !/\w/.test(src[i - 1] ?? "")) {
      // 生の文字列（r"..."・r#"..."#・br"..."）
      const close = `"${raw[2]}`;
      const end = src.indexOf(close, i + raw[0].length);
      const stop = end < 0 ? src.length : end + close.length;
      out += blank(src.slice(i, stop));
      i = stop;
    } else if (c === '"') {
      // b"..." の b はそのまま残る（識別子の一部と見なされても害はない）
      let j = i + 1;
      while (j < src.length && src[j] !== '"') j += src[j] === "\\" ? 2 : 1;
      out += blank(src.slice(i, j + 1));
      i = j + 1;
    } else if (c === "'") {
      // 文字のリテラル（'x'・'\n'・'\u{..}'）なら飛ばす。ライフタイムはそのまま残す
      const m = /^'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^\\'\n])'/u.exec(head);
      if (m) {
        out += blank(m[0]);
        i += m[0].length;
      } else {
        out += c;
        i++;
      }
    } else {
      out += c;
      i++;
    }
  }
  return out;
}

// i の位置の `{` に対応する `}` の次の位置を返す（コメントと文字列を除いたソースで使う）
function closingBrace(code, i) {
  let depth = 0;
  for (let j = i; j < code.length; j++) {
    if (code[j] === "{") depth++;
    else if (code[j] === "}" && --depth === 0) return j + 1;
  }
  return code.length;
}

// #[cfg(test)] を付けた mod の中身を空白に置き換える（改行は残す）
function blankTestModules(code) {
  const re = /#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{/g;
  let out = code;
  for (let m; (m = re.exec(code)); ) {
    const open = m.index + m[0].length - 1;
    const end = closingBrace(code, open);
    out = out.slice(0, open) + out.slice(open, end).replace(/[^\n]/g, " ") + out.slice(end);
    re.lastIndex = end;
  }
  return out;
}

/**
 * `#[cfg(test)] mod name;` で読み込むファイル（テストのときだけ使うファイル）と、その下のファイルの集合を返す。
 * 中の `#[cfg(test)]` の mod と同じく、モジュールの規則と変換の関数の検査では見ない。
 * @param {string} src 本体の crate の src
 * @returns {Set<string>}
 */
function testOnlyFiles(src) {
  const only = new Set();
  for (const file of rustFiles(src)) {
    const code = stripCommentsAndStrings(fs.readFileSync(file, "utf8"));
    const base = path.basename(file);
    // lib.rs・mod.rs の子は同じフォルダー、ほかの a.rs の子は a/ の下
    const dir = base === "lib.rs" || base === "mod.rs" ? path.dirname(file) : file.slice(0, -".rs".length);
    for (const m of code.matchAll(/#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;/g)) {
      const child = path.join(dir, m[1]);
      if (fs.existsSync(`${child}.rs`)) only.add(`${child}.rs`);
      for (const f of rustFiles(child)) only.add(f);
    }
  }
  return only;
}

// ファイルの中の mod（`mod name { ... }`）の範囲（中身の始まりと終わり）を返す（コメントと文字列を除いたソースで使う）
function inlineModules(code) {
  const ranges = [];
  for (const m of code.matchAll(/\bmod\s+\w+\s*\{/g)) {
    const open = m.index + m[0].length - 1;
    ranges.push([open, closingBrace(code, open)]);
  }
  return ranges;
}

// index の位置を囲むファイルの中の mod の数
function nestingAt(ranges, index) {
  return ranges.filter(([open, end]) => open < index && index < end).length;
}

function lineOf(code, index) {
  let n = 1;
  for (let i = 0; i < index; i++) if (code[i] === "\n") n++;
  return n;
}

function rustFiles(dir) {
  if (!fs.existsSync(dir)) return [];
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...rustFiles(p));
    else if (entry.name.endsWith(".rs")) out.push(p);
  }
  return out.sort();
}

/**
 * src の直下のモジュールの名前を返す。lib.rs が宣言する mod（#[cfg(test)] の mod を除く）と、src の直下の
 * <name>.rs・<name>/mod.rs（宣言を忘れたファイルも数える）。
 * @param {string} src 本体の crate の src
 * @returns {string[]}
 */
function topModules(src) {
  const names = new Set();
  const lib = path.join(src, "lib.rs");
  if (fs.existsSync(lib)) {
    const code = blankTestModules(stripCommentsAndStrings(fs.readFileSync(lib, "utf8")));
    for (const m of code.matchAll(/(#\[cfg\(test\)\]\s*)?(?:pub(?:\([^)]*\))?\s+)?\bmod\s+(\w+)\s*[;{]/g)) {
      if (!m[1]) names.add(m[2]);
    }
  }
  if (fs.existsSync(src)) {
    for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
      if (entry.isFile() && entry.name.endsWith(".rs") && entry.name !== "lib.rs") names.add(entry.name.slice(0, -".rs".length));
      if (entry.isDirectory() && fs.existsSync(path.join(src, entry.name, "mod.rs"))) names.add(entry.name);
    }
  }
  return [...names].sort();
}

// src からの相対のパス（例: protocols/editing/cursor.rs）から、モジュールの深さ（3）を出す
function moduleDepth(rel) {
  const parts = rel.replace(/\.rs$/, "").split("/");
  if (parts[parts.length - 1] === "mod") parts.pop();
  return parts.length;
}

/**
 * 本体の crate のソースを MODULE_RULES・STATE_TYPES と突き合わせ、結合テストが外部規格の定義を使っていないかも見て、違反を説明する文字列の配列を返す。
 * 違反が無ければ空の配列。規則に出てくるモジュールが無いときも、1 件の違反として返す。
 * src の直下のモジュールに規則が無いときも違反として返す。
 * 各文字列は場所と理由（例: `crates/coneko-term/src/vt/osc.rs:12: crate::terminal を使っている（vt は support・vt だけを使う）`）。
 * @param {string} root ワークスペースのルート
 * @returns {string[]}
 */
export function checkModules(root) {
  const errors = [];
  const src = path.join(root, CORE, "src");
  const slash = (p) => p.split(path.sep).join("/");
  const where = (file, code, index) => `${slash(path.relative(root, file))}:${lineOf(code, index)}`;
  const testOnly = testOnlyFiles(src);

  const ruled = new Set(MODULE_RULES.map((rule) => rule.module));
  for (const module of topModules(src)) {
    if (!ruled.has(module)) {
      errors.push(
        `${CORE}/src/${module}: src の直下のモジュールに規則が無い（src の直下に置けるのは support・vt・screen・protocols・terminal だけ）`,
      );
    }
  }

  for (const rule of MODULE_RULES) {
    const top = path.join(src, `${rule.module}.rs`);
    const files = [...(fs.existsSync(top) ? [top] : []), ...rustFiles(path.join(src, rule.module))];
    if (files.length === 0) {
      // モジュールの名前を変えたときに、検査が黙って空振りしないようにする
      errors.push(`${CORE}/src/${rule.module}: 無い（scripts/check-crate-deps.mjs の規則を直す）`);
      continue;
    }
    if (rule.mayUse === "any") continue;
    const allowed = rule.allowed;
    for (const file of rule.tests ? files : files.filter((f) => !testOnly.has(f))) {
      const stripped = stripCommentsAndStrings(fs.readFileSync(file, "utf8"));
      const outside = blankTestModules(stripped);
      const code = rule.tests ? stripped : outside;
      // index の位置がテストの中か（#[cfg(test)] の mod の中か、#[cfg(test)] の mod で読み込むファイル）
      const inTest = (index) => testOnly.has(file) || outside[index] !== code[index];
      const depth = moduleDepth(slash(path.relative(src, file)));
      const inline = inlineModules(code);
      for (const m of code.matchAll(/\bcrate::(\{|\w+)/g)) {
        if (m[1] === "{") {
          errors.push(
            `${where(file, code, m.index)}: crate::{...} でまとめて使っている（${rule.module} は ${allowed}を使う。crate::<モジュール>:: と書く）`,
          );
        } else if (!rule.mayUse.includes(m[1]) && !(inTest(m.index) && (rule.testsMayUse ?? []).includes(m[1]))) {
          errors.push(`${where(file, code, m.index)}: crate::${m[1]} を使っている（${rule.module} は ${allowed}を使う）`);
        }
      }
      // super:: を depth 回たどると crate の根に着く（ファイルの中の mod の中では、その数だけ深くなる）
      for (const m of code.matchAll(/\b(?:super::)+/g)) {
        if (m[0].length / "super::".length >= depth + nestingAt(inline, m.index)) {
          errors.push(`${where(file, code, m.index)}: super:: で ${rule.module} の外へ出ている（crate::<モジュール>:: と書く）`);
        }
      }
    }
  }

  for (const file of rustFiles(path.join(src, "protocols"))) {
    const rel = slash(path.relative(src, file));
    // src/protocols/<名前>.rs か src/protocols/<名前>/... の <名前>
    const own = rel.split("/")[1].replace(/\.rs$/, "");
    const depth = moduleDepth(rel);
    const code = stripCommentsAndStrings(fs.readFileSync(file, "utf8"));
    const inline = inlineModules(code);
    const uses = [];
    for (const m of code.matchAll(/\bcrate::protocols::(\{|\w+)/g)) uses.push({ index: m.index, target: m[1] });
    // super:: を depth - 1 回たどると src/protocols に着く（ファイルの中の mod の中では、その数だけ深くなる）
    for (const m of code.matchAll(/\b((?:super::)+)(\{|\w+)/g)) {
      if (m[1].length / "super::".length === depth - 1 + nestingAt(inline, m.index)) {
        uses.push({ index: m.index, target: m[2] });
      }
    }
    for (const { index, target } of uses) {
      if (target === "{") {
        errors.push(`${where(file, code, index)}: protocols の {...} でまとめて使っている（どのプロトコルを使うかが読めない。プロトコルごとに書く）`);
      } else if (target !== own) {
        errors.push(`${where(file, code, index)}: ほかのプロトコル（${target}）を使っている（${own} は自分の出力を返し、組み合わせは terminal がする）`);
      }
    }
  }

  for (const file of rustFiles(src).filter((f) => !testOnly.has(f))) {
    const code = blankTestModules(stripCommentsAndStrings(fs.readFileSync(file, "utf8")));
    for (const m of code.matchAll(/\bfn\s+((?:from|write)_\w*)\s*(?:<[^{(]*?>)?\s*\(/g)) {
      const open = m.index + m[0].length - 1;
      let depth = 0;
      let end = open;
      for (; end < code.length; end++) {
        if (code[end] === "(") depth++;
        else if (code[end] === ")" && --depth === 0) break;
      }
      const params = code.slice(open + 1, end);
      const found = STATE_TYPES.filter((t) => new RegExp(`\\b${t}\\b`).test(params));
      if (found.length > 0) {
        errors.push(`${where(file, code, m.index)}: 変換の関数 ${m[1]} が端末の状態（${found.join("・")}）を引数に取っている`);
      }
    }
  }

  const tests = path.join(root, CORE, "tests");
  for (const file of rustFiles(tests)) {
    const code = stripCommentsAndStrings(fs.readFileSync(file, "utf8"));
    for (const m of code.matchAll(/\bterminal_control_functions\b/g)) {
      errors.push(`${where(file, code, m.index)}: 結合テストが外部規格の定義を使っている（規格の値は固定のバイト列で書く）`);
    }
  }
  return errors;
}

// ファイルの置き方の決まり（Issue #318 で所有者と決めたもの）。ワークスペースの全部の crate の src を見る。
// - ファイルが 1 つだけのフォルダーは作らない（分けるのは、中に関心ごとが 2 つ以上あるときだけ）。
// - 層の名前のファイルは作らない。1 つの機能は、状態と変換を 1 つのファイルに並べ、関数で分ける。
//   子のファイルは中身の関心ごとで名付ける。
// - テストだけのファイルは作らない。単体テストは実装の横（#[cfg(test)] の mod）に置く。
// terminal/state.rs は端末全体の状態の型（State）の名前なので、層の名前には数えない。
const LAYER_NAMES = ["model", "types", "codec", "util", "utils", "helper", "helpers", "common", "mod"];

/**
 * ワークスペースの各 crate の src のファイルの置き方を調べ、違反を説明する文字列の配列を返す。違反が無ければ空の配列。
 * @param {string} root ワークスペースのルート
 * @returns {string[]}
 */
export function checkLayout(root) {
  const errors = [];
  const crates = path.join(root, "crates");
  if (!fs.existsSync(crates)) return errors;
  const slash = (p) => p.split(path.sep).join("/");
  const walk = (dir, top) => {
    const entries = fs.readdirSync(dir, { withFileTypes: true });
    const files = entries.filter((e) => e.isFile() && e.name.endsWith(".rs"));
    const dirs = entries.filter((e) => e.isDirectory());
    const rel = slash(path.relative(root, dir));
    // crate の根（src）は lib.rs だけでもよい
    if (!top && files.length === 1 && dirs.length === 0) {
      errors.push(`${rel}/: ファイルが 1 つだけのフォルダー（${files[0].name} を親のファイルにまとめる）`);
    }
    for (const f of files) {
      const stem = f.name.replace(/\.rs$/, "");
      if (stem === "tests" || stem.endsWith("_tests")) {
        errors.push(`${rel}/${f.name}: テストだけのファイル（実装の横の #[cfg(test)] の mod に置く）`);
      } else if (LAYER_NAMES.includes(stem)) {
        errors.push(`${rel}/${f.name}: 層の名前のファイル（中身の関心ごとで名付けるか、親のファイルにまとめる）`);
      }
    }
    for (const d of dirs) walk(path.join(dir, d.name), false);
  };
  for (const c of fs.readdirSync(crates, { withFileTypes: true })) {
    const src = path.join(crates, c.name, "src");
    if (c.isDirectory() && fs.existsSync(src)) walk(src, true);
  }
  return errors;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = path.resolve(process.argv[2] ?? path.join(path.dirname(fileURLToPath(import.meta.url)), ".."));
  const errors = [...check(metadata(root)), ...checkModules(root), ...checkLayout(root)];
  for (const e of errors) console.error(`error: ${e}`);
  if (errors.length > 0) process.exit(1);
  console.log("依存の向きとファイルの置き方: 違反なし");
}
