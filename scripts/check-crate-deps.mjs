// 依存の向きを検査する。外部規格の定義の crate（terminal-specs）が何にも依存しないことと、
// 本体の crate（coneko-term）の中のモジュールどうしの向きを見る。
// あわせて、各 crate の src のファイルの置き方（1 つだけのフォルダー・層の名前・テストだけのファイル）も見る。
// nix flake check の crate-deps で回す（flake-packages.nix）。
//
// 使い方: node scripts/check-crate-deps.mjs [ワークスペースのルート]
// ルートを省くとこのリポジトリを見る。違反をすべて標準エラーに 1 行ずつ出して 1 で終わる。違反が無ければ 0 で終わる。
//
// 外部規格の定義の crate の依存は `cargo metadata --no-deps` の出力だけで見る。依存を解決しないので、ネットワークも vendoring も要らない。
// 依存の種類は区別しない。通常・開発用（dev）・ビルド用（build）・条件付き（[target.'cfg(...)'.dependencies]）・
// feature で入るもの（optional）は、どれも禁止の対象にする（その crate の dependencies が空であることを見る）。
//   - 開発用: cargo は開発用の依存の循環を許すので、逆向きの依存がビルドを通ったまま入り込める。
//   - ビルド用: build.rs を通して、依存先から生成したコードが入る。
//   - 条件付き・optional: どれかの target や feature ではビルドに入る。
//
// モジュールどうしの向きは、本体の crate のソースを読んで見る（Issue #318）。crate を分けていたころは crate の境界が守っていた
// 「VT の構文は端末を知らない」「変換は端末の状態を知らない」を、ここで守る。コメントと文字列の中は見ない。
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// 外部規格の定義: no_std で、ほかの crate に依存しない（ワークスペースの crate にも外部の crate にも）
const LEAF = "terminal-specs";

// 本体の crate の場所（ワークスペースのルートから）
const CORE = "crates/coneko-term";

// src の直下のモジュール（Issue #332 と、その後の apply の形の計画）。
// - support: 端末に限らず使える道具（base64・仕事量の数え方と計器）。
// - vt: 端末の線の上の形（VT の構文: パーサー・OSC と CSI の共通処理）。
// - terminal: 端末の状態。子のモジュール（画面 terminal::screen など）は、それぞれ 1 つの状態と、その状態への純粋な操作を持つ。
//   親（terminal.rs）は子を組み合わせた状態を持つ。
// - semantics: プロトコルごとの部品（公開しない。使う側に見せる型は driver が選んで出す）。
// - driver: 入出力の係（バイト列を受け取って命令を振り分け、副作用を受け持つ）。公開の Terminal はここにある。
// 本体の中のモジュールの規則。module は src の直下のモジュールの名前。
// そのモジュール（src/<module>.rs と src/<module>/ の下）が `crate::` で使ってよいのは、mayUse に挙げた直下のモジュールだけにする
// （mayUse が "any" ならどれでもよい）。
// `super::` で src の直下まで上がる書き方と、`crate::{...}` のまとめた書き方も違反にする（どのモジュールを使うかが読めないため）。
// #[cfg(test)] の mod の中と、#[cfg(test)] の mod で読み込むファイルは、tests: true の規則のときだけ見る
// （driver は何を使ってもよいので、テストも見ない）。
// src の直下のモジュールは、どれもここに規則が要る。規則の無いモジュールは違反にする（src の直下に置けるのは、下の 5 つだけ）。
// 依存の向きは support ← vt・terminal ← semantics ← driver。
// semantics の中のプロトコルどうしは使い合わない（例外なし。同じ組の中でも）。terminal の子のモジュールどうしも使い合わない。
const MODULE_RULES = [
  // 道具（base64・仕事量の数え方と計器）: 端末に限らず使えるもの。ほかのモジュールを使わない。外部規格の定義は使ってよい。
  // テストの中でも使わない（Terminal の振る舞いを確かめるテストは driver の側に置く）
  { module: "support", mayUse: ["support"], allowed: "support だけ", tests: true },
  // VT の構文（パーサー・OSC と CSI の共通処理）: 線の上の形だけを扱い、端末の状態・プロトコル・入出力の係（driver）を使わない。
  // テストの中でも使わない
  { module: "vt", mayUse: ["support", "vt"], allowed: "support・vt だけ", tests: true },
  // 端末の状態: 純粋な計算だけのモジュール。親（terminal.rs）は子を組み合わせた状態を持つ。子の規則は下の
  // TERMINAL_CHILD_RULE。VT の構文・プロトコル・入出力の係（driver）は使わない（根が公開する crate::Terminal・
  // crate::Event も使わない）。テストの中も見る（テストは状態の操作を直接呼ぶ）
  { module: "terminal", mayUse: ["support", "terminal"], allowed: "support・terminal だけ", tests: true },
  // プロトコル: 命令を読み書きし、端末の状態（terminal の子のモジュール）に当てて組み合わせ、自分の出力を返す。
  // 入出力の係（driver: Terminal・Event・出口・State）は使わない。
  // crate::semantics は自分のプロトコルを指すときだけ使える（ほかのプロトコルを使わないことは、下の検査で見る）。
  // テストの中も見る。テストは自分の読み取りの関数（from_*）・書き出しの関数（write_*）・apply を直接呼び、
  // 命令をまとめる所（crate::driver::decode）などの入出力の係の中身も、根が公開する端末（crate::Terminal・crate::Event）も
  // 使わない（端末を書き込みから動かすテストは、結合テスト（tests/）か、公開しないものを使うなら driver の側に置く）
  {
    module: "semantics",
    mayUse: ["support", "vt", "terminal", "semantics"],
    allowed: "support・vt・terminal・semantics だけ",
    tests: true,
  },
  // 入出力の係: 機能を組み合わせ、副作用（出口への書き込み・Event への変換）を受け持つ。端末の状態の変え方は、下の
  // DRIVER_MAY_CHANGE で見る
  { module: "driver", mayUse: "any" },
];

// terminal の子のモジュール（src/terminal/<名前>.rs と src/terminal/<名前>/ の下）の規則。
// 子は純粋な計算だけのモジュールで、support と自分だけを使う（crate::terminal は自分の子を指すときだけ）。
// ほかの子も親（terminal.rs の組み合わせた状態）も使わない。`super::` で src/terminal まで上がってほかの子を指す書き方と、
// そこで `{...}` でまとめる書き方も違反にする。テストの中も見る。例外は置かない。
const TERMINAL_CHILD_RULE = {
  parent: "terminal",
  mayUse: ["support", "terminal"],
  allowed: "support と自分だけ",
};

// 入出力の係（driver）が、端末の状態（terminal::State の項目）に直に呼んでよい、状態を変える操作。
// driver が端末の状態にしてよいことは、持つ・semantics に貸す・読むことと、アプリの操作で 1 つの状態だけを変えることだけ。
// 2 つ以上の状態を組み合わせて変える処理と、命令の続き（次の書き込みに持ち越した残り）を進める処理は、semantics に置く。
// 組み合わせているかどうかは読み取れないので、直に呼んでよい操作を並べ、ほかを違反にする。足すときは、上の決まりに合うかを確かめる。
const DRIVER_MAY_CHANGE = {
  // 今の画面の分を semantics に貸す
  keyboard_flags: ["get_mut"],
  pointer_shapes: ["get_mut"],
  // 大きさとカーソルの点滅の既定の変更（アプリの操作）、変わった行の印の取り出し、使った仕事量の回収
  screen: ["resize", "set_default_cursor_blinking", "take_dirty_rows", "take_work"],
  // テーマの変更（アプリの操作）と、「色が変わった」印の取り出し
  colours: ["set_theme", "take_changed"],
  // セルの画素の大きさの変更と、アニメーションを進めること（アプリの操作）
  images: ["set_cell_size", "step_animation"],
  // プロセスの終わり・キー入力・新しいプロンプトで、記録を消すこと
  program_status: ["drop_running", "drop_finished"],
};

// プロトコル（src/semantics/<組>/<名前>.rs と src/semantics/<組>/<名前>/ の下。組に入らないものは
// src/semantics/<名前>.rs と src/semantics/<名前>/ の下）は、ほかのプロトコルを使わない。同じ組の中のプロトコルも使わない。
// あるプロトコルの出力をほかのプロトコルの命令に変えるのは、入出力の係（driver）だけがする（Elm で親が子の Msg を包む形）。
// `crate::semantics::<組>::<名前>` と、`super::` で src/semantics か組のフォルダーまで上がってほかのプロトコルを
// 指す書き方を見る。そこまで上がって `{...}` でまとめる書き方も違反にする（どのプロトコルを使うかが読めないため）。
// #[cfg(test)] の mod の中と、#[cfg(test)] の mod で読み込むファイルも見る（テストもほかのプロトコルを使わない）。
// 例外は置かない。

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

/**
 * `cargo metadata --format-version 1`（--no-deps でよい）の出力から外部規格の定義の crate を引き、その依存を違反として返す。
 * 依存が無ければ空の配列。その crate がワークスペースに無いときも、1 件の違反として返す。
 * 各文字列は依存と、その種類（例: `terminal-specs -> memchr (dev): 禁止した依存`）。
 * @param {{ packages: Array<{ name: string, dependencies: Array<{ name: string, kind: string | null }> }> }} meta
 *   JSON を読んだもの。dependencies の各要素は cargo metadata の依存の項目
 * @returns {string[]}
 */
export function check(meta) {
  const leaf = meta.packages.find((p) => p.name === LEAF);
  // crate の名前を変えたときに、検査が黙って空振りしないようにする
  if (!leaf) return [`${LEAF}: ワークスペースに無い（scripts/check-crate-deps.mjs の規則を直す）`];
  return leaf.dependencies.map((dep) => `${LEAF} -> ${dep.name}${dep.kind ? ` (${dep.kind})` : ""}: 禁止した依存`);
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
 * 中の `#[cfg(test)]` の mod と同じく、モジュールの規則（tests: true の規則を除く）では見ない。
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

// src からの相対のパス（例: semantics/display/editing/cursor.rs）から、モジュールの深さ（4）を出す
function moduleDepth(rel) {
  const parts = rel.replace(/\.rs$/, "").split("/");
  if (parts[parts.length - 1] === "mod") parts.pop();
  return parts.length;
}

// プロトコルの組（src/semantics/<組>.rs と src/semantics/<組>/ の下）。組のファイルは子の宣言と説明だけを持つ。
const PROTOCOL_GROUPS = ["input", "display", "external"];

// src/semantics からのモジュールのパス（例: ["input", "keyboard", "kitty"]）から、どのプロトコルかを出す
// （例: "input/keyboard"。組に入らないプロトコルは "modes" のように名前だけ。組そのものは "input"）。
// `{...}` でまとめた所に着いたときは、末尾が "{" になる
function protocolOf(segments) {
  const [first, second] = segments;
  if (first === "{" || !PROTOCOL_GROUPS.includes(first) || second === undefined) return first;
  return `${first}/${second}`;
}

/**
 * src/<base> の下のファイルが、`crate::<base>::...` と `super::` で、base の下のどのモジュールを指しているかを集める。
 * ownerOf は src/<base> からのモジュールのパス（例: ["input", "keyboard", "kitty"]）から、どのまとまりかを出す
 * （プロトコルなら "input/keyboard"、terminal の子なら "screen"。base そのものを指すなら undefined）。
 * 各要素は { file, code, index, own（そのファイルのまとまり）, target（指した先のまとまり。`{...}` なら末尾が "{"）}。
 * base の直下のファイル（src/<base>.rs）は親なので見ない。
 * @param {string} src 本体の crate の src
 * @param {string} base src の直下のモジュールの名前
 * @param {(segments: string[]) => string | undefined} ownerOf
 */
function siblingUses(src, base, ownerOf) {
  const slash = (p) => p.split(path.sep).join("/");
  const out = [];
  for (const file of rustFiles(path.join(src, base))) {
    const rel = slash(path.relative(src, file));
    // src からのモジュールのパス（例: ["semantics", "input", "keyboard", "kitty"]）
    const parts = rel.replace(/\.rs$/, "").split("/");
    if (parts[parts.length - 1] === "mod") parts.pop();
    const own = ownerOf(parts.slice(1));
    const depth = moduleDepth(rel);
    const code = stripCommentsAndStrings(fs.readFileSync(file, "utf8"));
    const inline = inlineModules(code);
    const re = new RegExp(`\\bcrate::${base}::(\\{|\\w+)(?:::(\\{|\\w+))?`, "g");
    for (const m of code.matchAll(re)) {
      out.push({ file, code, index: m.index, own, target: ownerOf([m[1], m[2]].filter(Boolean)) });
    }
    // super:: を k 回たどった先のモジュールのパスを出し、その先の名前を足してどのまとまりを指すかを見る
    // （ファイルの中の mod の中では、その数だけ深くなる。自分のファイルの中の mod に着くなら自分のまとまり）
    for (const m of code.matchAll(/\b((?:super::)+)(\{|\w+)(?:::(\{|\w+))?/g)) {
      const level = depth + nestingAt(inline, m.index) - m[1].length / "super::".length;
      if (level < 1 || level > parts.length) continue;
      const full = [...parts.slice(0, level), m[2], m[3]].filter(Boolean);
      out.push({ file, code, index: m.index, own, target: ownerOf(full.slice(1)) });
    }
  }
  return out;
}

/**
 * 入出力の係（driver）が、端末の状態を直に変えている所を集める。テストのコードは見ない。
 * 見るのは、`terminal.<項目>` からたどって、状態を変える操作（terminal の下で `&mut self` を取る関数と同じ名前のもの）を
 * 呼ぶ所と、項目に代入する所。`let t = &mut self.terminal;` や `let s = &mut self.terminal.screen;` で付けた名前からもたどる。
 * 各要素は { file, code, index, child（項目の名前）, method（操作の名前。代入なら undefined）}。
 * @param {string} src 本体の crate の src
 */
function driverChanges(src) {
  const read = (file) => blankTestModules(stripCommentsAndStrings(fs.readFileSync(file, "utf8")));
  const under = (name) => [path.join(src, `${name}.rs`), ...rustFiles(path.join(src, name))].filter((f) => fs.existsSync(f));
  const changing = new Set(
    under("terminal").flatMap((file) =>
      [...read(file).matchAll(/\bfn\s+(\w+)\s*(?:<[^>]*>)?\s*\(\s*&(?:'\w+\s+)?mut\s+self\b/g)].map((m) => m[1]),
    ),
  );
  const testOnly = testOnlyFiles(src);
  const out = [];
  for (const file of under("driver").filter((f) => !testOnly.has(f))) {
    const code = read(file);
    // 名前 → たどり始める項目（terminal そのものなら undefined）
    const names = new Map([["terminal", undefined]]);
    for (const m of code.matchAll(/\blet\s+(\w+)\s*=\s*&mut\s+(?:\w+\s*\.\s*)*terminal\s*(?:\.\s*(\w+)\s*)?;/g)) names.set(m[1], m[2]);
    for (const [name, start] of names) {
      const child = start === undefined ? "\\s*\\.\\s*(\\w+)" : "()";
      const re = new RegExp(`\\b${name}\\b${child}((?:\\s*\\.\\s*\\w+)*)\\s*(\\(|[-+|&^]?=(?![=>]))`, "g");
      for (const m of code.matchAll(re)) {
        const call = m[3] === "(";
        const method = call ? m[2].split(".").pop().trim() : undefined;
        // `let screen = …`（名前を付ける所）と、項目をたどらない呼び出し（`terminal.full_reset()`）は数えない
        if (m[2] === "" && (call || start !== undefined)) continue;
        if (!call || changing.has(method)) out.push({ file, code, index: m.index, child: start ?? m[1], method });
      }
    }
  }
  return out;
}

/**
 * 本体の crate のソースを MODULE_RULES と突き合わせ、結合テストが外部規格の定義を使っていないかも見て、違反を説明する文字列の配列を返す。
 * 違反が無ければ空の配列。規則に出てくるモジュールが無いときも、1 件の違反として返す。
 * src の直下のモジュールに規則が無いときも違反として返す。
 * 各文字列は場所と理由（例: `crates/coneko-term/src/vt/osc.rs:12: crate::driver を使っている（vt は support・vt だけを使う）`）。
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
        `${CORE}/src/${module}: src の直下のモジュールに規則が無い（src の直下に置けるのは support・vt・terminal・semantics・driver だけ）`,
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
      const code = rule.tests ? stripped : blankTestModules(stripped);
      const depth = moduleDepth(slash(path.relative(src, file)));
      const inline = inlineModules(code);
      for (const m of code.matchAll(/\bcrate::(\{|\w+)/g)) {
        if (m[1] === "{") {
          errors.push(
            `${where(file, code, m.index)}: crate::{...} でまとめて使っている（${rule.module} は ${allowed}を使う。crate::<モジュール>:: と書く）`,
          );
        } else if (!rule.mayUse.includes(m[1])) {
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

  // プロトコルどうし
  for (const { file, code, index, own, target } of siblingUses(src, "semantics", protocolOf)) {
    if (target.endsWith("{")) {
      errors.push(`${where(file, code, index)}: semantics の {...} でまとめて使っている（どのプロトコルを使うかが読めない。プロトコルごとに書く）`);
    } else if (target !== own) {
      errors.push(`${where(file, code, index)}: ほかのプロトコル（${target}）を使っている（${own} は自分の出力を返し、組み合わせは driver がする）`);
    }
  }

  // terminal の子のモジュール: support と自分だけを使う
  const child = TERMINAL_CHILD_RULE;
  // 親の規則が許さないものは、親の規則の検査がもう違反にしている
  const parentMayUse = MODULE_RULES.find((rule) => rule.module === child.parent).mayUse;
  const children = new Set(
    fs.existsSync(path.join(src, child.parent))
      ? fs.readdirSync(path.join(src, child.parent)).map((name) => name.replace(/\.rs$/, ""))
      : [],
  );
  for (const file of rustFiles(path.join(src, child.parent))) {
    const code = stripCommentsAndStrings(fs.readFileSync(file, "utf8"));
    const own = slash(path.relative(path.join(src, child.parent), file)).replace(/\.rs$/, "").split("/")[0];
    for (const m of code.matchAll(/\bcrate::(\{|\w+)/g)) {
      if (m[1] !== "{" && parentMayUse.includes(m[1]) && !child.mayUse.includes(m[1])) {
        errors.push(`${where(file, code, m.index)}: crate::${m[1]} を使っている（${child.parent} の子 ${own} は ${child.allowed}を使う）`);
      }
    }
  }
  for (const { file, code, index, own, target } of siblingUses(src, child.parent, ([first]) => (first === "{" || children.has(first) ? first : undefined))) {
    if (target === undefined) {
      errors.push(`${where(file, code, index)}: ${child.parent} の親を使っている（${child.parent} の子 ${own} は ${child.allowed}を使う）`);
    } else if (target === "{") {
      errors.push(`${where(file, code, index)}: ${child.parent} の {...} でまとめて使っている（どの子を使うかが読めない）`);
    } else if (target !== own) {
      errors.push(`${where(file, code, index)}: ${child.parent} のほかの子（${target}）を使っている（${child.parent} の子 ${own} は ${child.allowed}を使う。組み合わせは親か semantics がする）`);
    }
  }

  // 入出力の係が端末の状態を直に変えるのは、決めた操作だけ
  for (const { file, code, index, child, method } of driverChanges(src)) {
    if (method !== undefined && DRIVER_MAY_CHANGE[child]?.includes(method)) continue;
    const what = method === undefined ? `terminal.${child} に代入している` : `terminal.${child} の ${method} を直に呼んでいる`;
    errors.push(
      `${where(file, code, index)}: ${what}（driver が端末の状態を変えてよいのは、アプリの操作で 1 つの状態だけを変えるとき。組み合わせと命令の続きは semantics に置く）`,
    );
  }

  const tests = path.join(root, CORE, "tests");
  for (const file of rustFiles(tests)) {
    const code = stripCommentsAndStrings(fs.readFileSync(file, "utf8"));
    for (const m of code.matchAll(/\bterminal_specs\b/g)) {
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
// driver/state.rs は入出力の係の状態の型（State）の名前なので、層の名前には数えない。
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
