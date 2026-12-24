// scripts/check-crate-deps.mjs のテスト。nix flake check の crate-deps で回す（node --test）。
//
// 一時ディレクトリに、このリポジトリのルートと各 crate の Cargo.toml を写し、空の src/lib.rs を置いたワークスペースを作る。
// 本体の crate（coneko-term）だけは、モジュールの向きを見るために src と tests を丸ごと写す。
// 写しただけのもの（正常な構成）で検査が通ること、禁止した依存を足したもので検査が失敗し、その依存が違反として出ることを確かめる。
// 実物の Cargo.toml を写すので、cargo が開発用の依存を実際にどう表すかも一緒に確かめられる。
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
const CORE = "crates/coneko-term";

function workspace() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "crate-deps-"));
  fs.copyFileSync(path.join(repo, "Cargo.toml"), path.join(dir, "Cargo.toml"));
  for (const name of fs.readdirSync(path.join(repo, "crates"))) {
    const manifest = path.join(repo, "crates", name, "Cargo.toml");
    if (!fs.existsSync(manifest)) continue;
    fs.mkdirSync(path.join(dir, "crates", name, "src"), { recursive: true });
    fs.copyFileSync(manifest, path.join(dir, "crates", name, "Cargo.toml"));
    if (`crates/${name}` === CORE) {
      for (const sub of ["src", "tests"]) {
        fs.cpSync(path.join(repo, CORE, sub), path.join(dir, CORE, sub), { recursive: true });
      }
    } else {
      fs.writeFileSync(path.join(dir, "crates", name, "src", "lib.rs"), "");
    }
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

// 本体の crate のファイルを書く（無ければ作る）。rel は crates/coneko-term からの相対のパス
function writeCore(dir, rel, text) {
  const file = path.join(dir, CORE, rel);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
}

// 本体の crate のファイルの末尾に足す
function appendCore(dir, rel, text) {
  fs.appendFileSync(path.join(dir, CORE, rel), text);
}

// 失敗し、出る違反が 1 件で、その場所が where で始まり、理由に reason を含むこと
function assertModuleFails(dir, where, reason) {
  const r = run(dir);
  assert.equal(r.status, 1, `通ってしまった:\n${r.stdout}${r.stderr}`);
  const errors = r.stderr.split("\n").filter((l) => l.startsWith("error: "));
  assert.equal(errors.length, 1, r.stderr);
  assert.ok(errors[0].startsWith(`error: ${where}`), r.stderr);
  assert.ok(errors[0].includes(reason), r.stderr);
}

test("正常な構成（このリポジトリの Cargo.toml を写しただけ）は通る", () => {
  assertPasses(workspace());
});

test("このリポジトリそのものも通る", () => {
  const r = spawnSync("node", [script, repo], { encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
});

// 規格定義: どの crate にも、どの種類でも依存しない（dependencies が空であることを見る）
test("規格定義 → 依存が空なら通る（crate が無ければ失敗する）", () => {
  assert.deepEqual(check({ packages: [{ name: "terminal-control-functions", dependencies: [] }] }), []);
  assert.equal(check({ packages: [] }).length, 1);
});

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

// 本体の中のモジュール（依存の向きは support ← vt・terminal ← protocols ← driver。terminal の子（画面 terminal::screen など）は使い合わない）
// 試しのファイルは src/<モジュール>/probe/extra.rs に足して調べる（3 段目: <モジュール>::probe::extra）
const probeFile = (module) => `src/${module}/probe/extra.rs`;
const probeAt = (module) => `${CORE}/${probeFile(module)}:`;

// 試しのファイルを書く。ファイルが 1 つだけのフォルダーは置き方の検査で別に落ちるので、隣に空のファイルも置く
function writeProbe(dir, module, text) {
  writeCore(dir, probeFile(module), text);
  writeCore(dir, `src/${module}/probe/other.rs`, "");
}

// 道具（support）は support だけを使う。テストの中でも同じ
test("support → 入出力の係（crate::driver、今あるファイル）", () => {
  const dir = workspace();
  appendCore(dir, "src/support/work.rs", "\nuse crate::driver::Terminal;\n");
  assertModuleFails(dir, `${CORE}/src/support/work.rs:`, "crate::driver を使っている");
});

test("support → VT の構文（crate::vt）", () => {
  const dir = workspace();
  writeProbe(dir, "support", "\nuse crate::vt::parser::Params;\n");
  assertModuleFails(dir, probeAt("support"), "crate::vt を使っている（support は support だけを使う）");
});

test("support → キー入力（crate::keyboard）", () => {
  const dir = workspace();
  writeProbe(dir, "support", "\nuse crate::keyboard::KeyEvent;\n");
  assertModuleFails(dir, probeAt("support"), "crate::keyboard を使っている");
});

test("support → 画面（crate::screen、関数の中）", () => {
  const dir = workspace();
  writeProbe(dir, "support", "\nfn f() -> usize { crate::screen::Screen::new(1, 1).rows() }\n");
  assertModuleFails(dir, probeAt("support"), "crate::screen を使っている");
});

test("support → crate::{...} のまとめた書き方", () => {
  const dir = workspace();
  writeProbe(dir, "support", "\nuse crate::{support, keyboard};\n");
  assertModuleFails(dir, probeAt("support"), "crate::{...}");
});

test("support → 端末（super:: で上がる、今あるファイル）", () => {
  const dir = workspace();
  appendCore(dir, "src/support/base64.rs", "\nuse super::super::driver;\n");
  assertModuleFails(dir, `${CORE}/src/support/base64.rs:`, "super:: で support の外へ出ている");
});

test("support → super:: で support の外へ（深いファイルから）", () => {
  const dir = workspace();
  // support/probe/extra.rs は 3 段目なので、super:: を 3 回たどると crate の根に着く
  writeProbe(dir, "support", "\nuse super::super::super::vt;\n");
  assertModuleFails(dir, probeAt("support"), "super:: で support の外へ出ている");
});

test("support → support の中・コメント・文字列 は通る", () => {
  const dir = workspace();
  writeProbe(
    dir,
    "support",
    '\n// crate::driver\n/* crate::screen /* 入れ子 */ crate::vt */\nconst _S: &str = "crate::driver";\nconst _R: &str = r#"crate::screen "x""#;\nconst _C: char = \'"\';\nuse super::super::work as _work;\nuse crate::support::base64 as _base64;\n',
  );
  assertPasses(dir);
});

// support はテストの中でも support だけを使う
test("support → #[cfg(test)] の mod の中の端末 は失敗する", () => {
  const dir = workspace();
  writeProbe(
    dir,
    "support",
    "\nuse crate::support::base64;\n#[cfg(test)]\nmod more_tests {\n    use crate::driver::decode::Decoder;\n}\n",
  );
  assertModuleFails(dir, probeAt("support"), "crate::driver を使っている（support は support だけを使う）");
});

test("support → #[cfg(test)] の mod で読み込むファイルの中の端末 は失敗する", () => {
  const dir = workspace();
  appendCore(dir, "src/support.rs", "\n#[cfg(test)]\nmod probe;\n");
  writeProbe(dir, "support", "\nuse crate::driver::Terminal;\n");
  assertModuleFails(dir, probeAt("support"), "crate::driver を使っている");
});

test("support → #[cfg(test)] の mod の中の画面（今あるファイル） は失敗する", () => {
  const dir = workspace();
  appendCore(dir, "src/support/work.rs", "\n#[cfg(test)]\nmod more_tests {\n    use crate::screen::Screen;\n}\n");
  assertModuleFails(dir, `${CORE}/src/support/work.rs:`, "crate::screen を使っている");
});

test("support → #[cfg(test)] の mod の中の support・super:: は通る", () => {
  const dir = workspace();
  // mod の中では 1 段深くなるので、super:: を 3 回たどっても support に着くだけ
  writeProbe(
    dir,
    "support",
    "\nuse crate::support::base64;\n#[cfg(test)]\nmod more_tests {\n    use super::*;\n    use super::super::super::work as _work;\n    use crate::support::work::WorkMeter;\n}\n",
  );
  assertPasses(dir);
});

test("support → #[cfg(test)] の mod の中でも super:: で support の外へ出ると失敗する", () => {
  const dir = workspace();
  writeProbe(dir, "support", "\n#[cfg(test)]\nmod more_tests {\n    use super::super::super::super::driver;\n}\n");
  assertModuleFails(dir, probeAt("support"), "super:: で support の外へ出ている");
});

test("規則に出てくるモジュール（support）が無ければ失敗する", () => {
  const dir = workspace();
  fs.rmSync(path.join(dir, CORE, "src", "support"), { recursive: true });
  fs.rmSync(path.join(dir, CORE, "src", "support.rs"));
  assertModuleFails(dir, `${CORE}/src/support:`, "無い");
});

// VT の構文（vt）は support と vt だけを使う。画面とは使い合わない。テストの中でも同じ
test("vt → 画面（crate::screen）", () => {
  const dir = workspace();
  writeProbe(dir, "vt", "\nuse crate::screen::Screen;\n");
  assertModuleFails(dir, probeAt("vt"), "crate::screen を使っている（vt は support・vt だけを使う）");
});

test("vt → 入出力の係（crate::driver、今あるファイル）", () => {
  const dir = workspace();
  appendCore(dir, "src/vt/sequence.rs", "\nuse crate::driver::Terminal;\n");
  assertModuleFails(dir, `${CORE}/src/vt/sequence.rs:`, "crate::driver を使っている");
});

test("vt → プロトコル（crate::protocols）", () => {
  const dir = workspace();
  writeProbe(dir, "vt", "\nuse crate::protocols::input::keyboard::KeyEvent;\n");
  assertModuleFails(dir, probeAt("vt"), "crate::protocols を使っている");
});

test("vt → 端末（super:: で上がる、今あるファイル）", () => {
  const dir = workspace();
  appendCore(dir, "src/vt/sequence.rs", "\nuse super::super::driver;\n");
  assertModuleFails(dir, `${CORE}/src/vt/sequence.rs:`, "super:: で vt の外へ出ている");
});

test("vt → support・vt の中 は通る", () => {
  const dir = workspace();
  writeProbe(
    dir,
    "vt",
    "\nuse crate::support::base64 as _base64;\nuse crate::vt::parser as _parser;\nuse super::super::sequence as _sequence;\n",
  );
  assertPasses(dir);
});

test("vt → #[cfg(test)] の mod の中の画面 は失敗する", () => {
  const dir = workspace();
  writeProbe(dir, "vt", "\n#[cfg(test)]\nmod more_tests {\n    use crate::screen::Screen;\n}\n");
  assertModuleFails(dir, probeAt("vt"), "crate::screen を使っている（vt は support・vt だけを使う）");
});

test("規則に出てくるモジュール（vt）が無ければ失敗する", () => {
  const dir = workspace();
  fs.rmSync(path.join(dir, CORE, "src", "vt"), { recursive: true });
  fs.rmSync(path.join(dir, CORE, "src", "vt.rs"));
  assertModuleFails(dir, `${CORE}/src/vt:`, "無い");
});

test("画面 → VT の構文（crate::vt）", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal/screen/buffer.rs", "\nuse crate::vt::parser::Params as _Params;\n");
  assertModuleFails(dir, `${CORE}/src/terminal/screen/buffer.rs:`, "crate::vt を使っている（terminal は support・terminal だけを使う）");
});

// プロトコル（src/protocols の下）は、support・VT の構文・画面・自分のプロトコルだけを使い、入出力の係（driver）を使わない
test("プロトコル → 入出力の係（crate::driver）", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/external/clipboard.rs", "\nuse crate::driver::Event;\n");
  assertModuleFails(dir, `${CORE}/src/protocols/external/clipboard.rs:`, "crate::driver を使っている（protocols は support・vt・terminal・protocols だけを使う）");
});

test("プロトコル → 端末の状態（crate::terminal）は通る", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/display/prompt.rs", "\nuse crate::terminal::screen::Screen as _Screen;\n");
  appendCore(dir, "src/protocols/input/paste.rs", "\n#[cfg(test)]\nmod more_tests {\n    use crate::terminal::screen::Cell as _Cell;\n}\n");
  assertPasses(dir);
});

// 端末の状態の親（src/terminal.rs）は、support と自分の子だけを使う（VT の構文・プロトコル・入出力の係（driver）を使わない）。
// テストの中でも同じ
test("端末の状態 → 自分の子と support は通る", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal.rs", "\nuse crate::terminal::screen::Cell as _Cell;\nuse crate::terminal::modes::Modes as _Modes;\nuse crate::support::base64 as _base64;\n");
  assertPasses(dir);
});

test("端末の状態 → プロトコル（crate::protocols）", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal.rs", "\nuse crate::protocols::input::paste as _paste;\n");
  assertModuleFails(dir, `${CORE}/src/terminal.rs:`, "crate::protocols を使っている（terminal は support・terminal だけを使う）");
});

test("端末の状態 → VT の構文（crate::vt、テストの中）", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal/charsets.rs", "\n#[cfg(test)]\nmod more_tests {\n    use crate::vt::parser::read_each as _read_each;\n}\n");
  assertModuleFails(dir, `${CORE}/src/terminal/charsets.rs:`, "crate::vt を使っている（terminal は support・terminal だけを使う）");
});

test("端末の状態 → 入出力の係（crate::driver）", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal.rs", "\nuse crate::driver::Event as _Event;\n");
  assertModuleFails(dir, `${CORE}/src/terminal.rs:`, "crate::driver を使っている（terminal は support・terminal だけを使う）");
});

test("端末の状態 → 根の再公開（crate::Terminal）", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal.rs", "\nfn f(t: &crate::Terminal) {}\n");
  assertModuleFails(dir, `${CORE}/src/terminal.rs:`, "crate::Terminal を使っている");
});

test("端末の状態 → #[cfg(test)] の mod の中の入出力の係（crate::driver）は失敗する", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal.rs", "\n#[cfg(test)]\nmod more_tests {\n    use crate::driver::decode::Decoder;\n}\n");
  assertModuleFails(dir, `${CORE}/src/terminal.rs:`, "crate::driver を使っている");
});

test("端末の状態 → super:: で crate の根へ上がって入出力の係を使う", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal.rs", "\nuse super::driver as _driver;\n");
  assertModuleFails(dir, `${CORE}/src/terminal.rs:`, "super:: で terminal の外へ出ている");
});

test("画面 → 端末（crate::Terminal、根の再公開）", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal/screen/selection.rs", "\nfn f(t: &crate::Terminal) {}\n");
  assertModuleFails(dir, `${CORE}/src/terminal/screen/selection.rs:`, "crate::Terminal を使っている");
});

test("画面 → プロトコル（crate::protocols）", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal/screen/buffer.rs", "\nuse crate::protocols::display::graphics::Image as _Image;\n");
  assertModuleFails(dir, `${CORE}/src/terminal/screen/buffer.rs:`, "crate::protocols を使っている（terminal は support・terminal だけを使う）");
});

// 画面はテストの中でも support・screen だけを使う（テストは画面の公開メソッドで字を書く）
test("画面 → #[cfg(test)] の mod の中の端末（crate::Terminal）は失敗する", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal/screen.rs", "\n#[cfg(test)]\nmod more_tests {\n    use crate::Terminal as _Terminal;\n}\n");
  assertModuleFails(dir, `${CORE}/src/terminal/screen.rs:`, "crate::Terminal を使っている（terminal は support・terminal だけを使う）");
});

test("画面 → #[cfg(test)] の mod の中の端末の中身（crate::driver）は失敗する", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal/screen/urls.rs", "\n#[cfg(test)]\nmod more_tests {\n    use crate::driver::decode::Decoder;\n}\n");
  assertModuleFails(dir, `${CORE}/src/terminal/screen/urls.rs:`, "crate::driver を使っている（terminal は support・terminal だけを使う）");
});

test("画面 → #[cfg(test)] の mod の中のプロトコル・VT の構文は失敗する", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal/screen.rs", "\n#[cfg(test)]\nmod more_tests {\n    use crate::protocols::display::graphics::Image as _Image;\n}\n");
  assertModuleFails(dir, `${CORE}/src/terminal/screen.rs:`, "crate::protocols を使っている（terminal は support・terminal だけを使う）");
  const vt = workspace();
  appendCore(vt, "src/terminal/screen/selection.rs", "\n#[cfg(test)]\nmod more_tests {\n    use crate::vt::parser::Params as _Params;\n}\n");
  assertModuleFails(vt, `${CORE}/src/terminal/screen/selection.rs:`, "crate::vt を使っている（terminal は support・terminal だけを使う）");
});

test("画面 → #[cfg(test)] の mod で読み込むファイルの中の端末 は失敗する", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal/screen.rs", "\n#[cfg(test)]\nmod probe;\n");
  writeProbe(dir, "terminal/screen", "\nuse crate::Terminal as _Terminal;\n");
  assertModuleFails(dir, probeAt("terminal/screen"), "crate::Terminal を使っている");
});

test("画面 → #[cfg(test)] の mod の中の画面・support は通る", () => {
  const dir = workspace();
  appendCore(
    dir,
    "src/terminal/screen.rs",
    "\n#[cfg(test)]\nmod more_tests {\n    use super::*;\n    use crate::terminal::screen::Screen as _Screen;\n    use crate::support::work as _work;\n}\n",
  );
  assertPasses(dir);
});

// terminal の子のモジュール（src/terminal/<名前>.rs と src/terminal/<名前>/ の下）は、support と自分だけを使う。
// ほかの子も親（組み合わせた状態）も使わない。テストの中でも同じ
test("terminal の子 → 親（crate::terminal::State）", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal/screen/buffer.rs", "\nuse crate::terminal::State as _State;\n");
  assertModuleFails(dir, `${CORE}/src/terminal/screen/buffer.rs:`, "terminal の親を使っている");
});

test("terminal の子 → 親（super:: で src/terminal まで上がる）", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal/screen.rs", "\n#[cfg(test)]\nmod more_tests {\n    use super::super::State as _State;\n}\n");
  assertModuleFails(dir, `${CORE}/src/terminal/screen.rs:`, "terminal の親を使っている");
});

test("terminal の子 → ほかの子（crate::terminal と super::）", () => {
  const dir = workspace();
  writeCore(dir, "src/terminal/probe.rs", "\nuse crate::terminal::screen::Screen as _Screen;\n");
  assertModuleFails(dir, `${CORE}/src/terminal/probe.rs:`, "terminal のほかの子（screen）を使っている");
  const up = workspace();
  writeCore(up, "src/terminal/probe.rs", "");
  appendCore(up, "src/terminal/screen/cell.rs", "\nuse super::super::probe as _probe;\n");
  assertModuleFails(up, `${CORE}/src/terminal/screen/cell.rs:`, "terminal のほかの子（probe）を使っている");
});

test("terminal の子 → 画像の表 images も画面 screen を使わない（例外なし）", () => {
  const dir = workspace();
  appendCore(dir, "src/terminal/images.rs", "\nuse crate::terminal::screen::Cell as _Cell;\n");
  assertModuleFails(dir, `${CORE}/src/terminal/images.rs:`, "terminal のほかの子（screen）を使っている");
  const other = workspace();
  appendCore(other, "src/terminal/images.rs", "\nuse crate::terminal::colors::Theme as _Theme;\n");
  assertModuleFails(other, `${CORE}/src/terminal/images.rs:`, "terminal のほかの子（colors）を使っている");
  const back = workspace();
  appendCore(back, "src/terminal/screen/cell.rs", "\nuse crate::terminal::images::Images as _Images;\n");
  assertModuleFails(back, `${CORE}/src/terminal/screen/cell.rs:`, "terminal のほかの子（images）を使っている");
});

test("terminal の子 → {...} でまとめて子を使う", () => {
  const dir = workspace();
  writeCore(dir, "src/terminal/probe.rs", "\nuse crate::terminal::{screen as _s, probe as _p};\n");
  assertModuleFails(dir, `${CORE}/src/terminal/probe.rs:`, "terminal の {...} でまとめて使っている");
});

test("terminal の子 → 自分と support は通る", () => {
  const dir = workspace();
  writeCore(dir, "src/terminal/probe.rs", "\nuse crate::terminal::probe as _p;\nuse crate::support::base64 as _b;\n#[cfg(test)]\nmod tests {\n    use super::*;\n    use super::super::probe as _q;\n}\n");
  assertPasses(dir);
});

test("プロトコル → 画面・自分のプロトコル・support は通る", () => {
  const dir = workspace();
  appendCore(
    dir,
    "src/protocols/external/notification.rs",
    "\nuse crate::terminal::screen::Screen as _Screen;\nuse crate::protocols::external::notification as _notification;\nuse crate::support::base64 as _base64;\n",
  );
  assertPasses(dir);
});

test("プロトコル → VT の構文（crate::vt）は通る", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/input/mouse.rs", "\nuse crate::vt::parser::Params as _Params;\nuse crate::vt::osc as _osc;\n");
  assertPasses(dir);
});

// プロトコルどうしは使い合わない。組み合わせは入出力の係（driver）がする
test("プロトコル → ほかのプロトコル（crate::protocols）", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/external/notification.rs", "\nuse crate::protocols::input::keyboard::KeyEvent as _KeyEvent;\n");
  assertModuleFails(dir, `${CORE}/src/protocols/external/notification.rs:`, "ほかのプロトコル（input/keyboard）を使っている");
});

test("プロトコル → 同じ組のほかのプロトコル（crate::protocols）", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/external/notification.rs", "\nuse crate::protocols::external::clipboard as _clipboard;\n");
  assertModuleFails(dir, `${CORE}/src/protocols/external/notification.rs:`, "ほかのプロトコル（external/clipboard）を使っている");
});

test("プロトコル → 同じ組のほかのプロトコル（super:: で組のフォルダーまで上がる）", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/external/notification.rs", "\nuse super::clipboard as _clipboard;\n");
  assertModuleFails(dir, `${CORE}/src/protocols/external/notification.rs:`, "ほかのプロトコル（external/clipboard）を使っている");
});

test("プロトコル → ほかの組のプロトコル（super:: で src/protocols まで上がる）", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/external/notification.rs", "\nuse super::super::input::keyboard::KeyEvent as _KeyEvent;\n");
  assertModuleFails(dir, `${CORE}/src/protocols/external/notification.rs:`, "ほかのプロトコル（input/keyboard）を使っている");
});

test("プロトコル → 組に入らないプロトコル（super:: で src/protocols まで上がる）", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/input/mouse.rs", "\nuse super::super::modes::Modes as _Modes;\n");
  assertModuleFails(dir, `${CORE}/src/protocols/input/mouse.rs:`, "ほかのプロトコル（modes）を使っている");
});

test("プロトコル → ほかのプロトコル（深いファイルから super:: で上がる）", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/external/clipboard/osc52.rs", "\nuse super::super::notification as _notification;\n");
  assertModuleFails(dir, `${CORE}/src/protocols/external/clipboard/osc52.rs:`, "ほかのプロトコル（external/notification）を使っている");
});

test("プロトコル → 組の {...} のまとめた書き方（super:: で組のフォルダーまで上がる）", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/external/notification.rs", "\nuse super::{clipboard as _c, notification as _n};\n");
  assertModuleFails(dir, `${CORE}/src/protocols/external/notification.rs:`, "protocols の {...} でまとめて使っている");
});

test("プロトコル → protocols の {...} のまとめた書き方", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/external/notification.rs", "\nuse crate::protocols::external::{clipboard as _c, notification as _n};\n");
  assertModuleFails(dir, `${CORE}/src/protocols/external/notification.rs:`, "protocols の {...} でまとめて使っている");
});

test("プロトコル → 自分の子（super:: で自分の中）は通る", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/external/clipboard/osc52.rs", "\nuse super::osc5522 as _osc5522;\n");
  assertPasses(dir);
});

test("プロトコル → modes が mouse を使うのも違反（例外なし）", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/modes.rs", "\nuse crate::protocols::input::mouse::MouseEvent as _MouseEvent;\n");
  assertModuleFails(dir, `${CORE}/src/protocols/modes.rs:`, "ほかのプロトコル（input/mouse）を使っている");
});

test("プロトコル → mouse が modes を使うのも違反", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/input/mouse.rs", "\nuse crate::protocols::modes::Modes as _Modes;\n");
  assertModuleFails(dir, `${CORE}/src/protocols/input/mouse.rs:`, "ほかのプロトコル（modes）を使っている");
});

// プロトコルのテストも、ほかのプロトコルと端末の中身を使わない（自分の from_*・write_*・apply を直接呼ぶ）
test("プロトコル → #[cfg(test)] の mod の中のほかのプロトコル は失敗する", () => {
  const dir = workspace();
  appendCore(
    dir,
    "src/protocols/external/notification.rs",
    "\n#[cfg(test)]\nmod more_tests {\n    use crate::protocols::input::keyboard::KeyEvent as _KeyEvent;\n}\n",
  );
  assertModuleFails(dir, `${CORE}/src/protocols/external/notification.rs:`, "ほかのプロトコル（input/keyboard）を使っている");
});

test("プロトコル → #[cfg(test)] の mod の中から super:: でほかのプロトコル は失敗する", () => {
  const dir = workspace();
  // src/protocols/external/clipboard/osc52.rs の mod の中では、super:: を 4 回たどると src/protocols に着く
  appendCore(
    dir,
    "src/protocols/external/clipboard/osc52.rs",
    "\n#[cfg(test)]\nmod more_tests {\n    use super::super::super::super::input::mouse as _mouse;\n}\n",
  );
  assertModuleFails(dir, `${CORE}/src/protocols/external/clipboard/osc52.rs:`, "ほかのプロトコル（input/mouse）を使っている");
});

test("プロトコル → #[cfg(test)] の mod の中から super:: で自分の中 は通る", () => {
  const dir = workspace();
  appendCore(
    dir,
    "src/protocols/external/clipboard/osc52.rs",
    "\n#[cfg(test)]\nmod more_tests {\n    use super::super::osc5522 as _osc5522;\n    use super::super::super::clipboard as _clipboard;\n}\n",
  );
  assertPasses(dir);
});

test("プロトコル → #[cfg(test)] の mod の中の端末 は失敗する", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/input/mouse.rs", "\n#[cfg(test)]\nmod more_tests {\n    use crate::driver::decode::Decoder;\n}\n");
  assertModuleFails(dir, `${CORE}/src/protocols/input/mouse.rs:`, "crate::driver を使っている（protocols は support・vt・terminal・protocols だけを使う）");
});

test("プロトコル → #[cfg(test)] の mod で読み込むファイルの中の端末 は失敗する", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/input/mouse.rs", "\n#[cfg(test)]\nmod probe;\n");
  writeCore(dir, "src/protocols/input/mouse/probe.rs", "\nuse crate::driver::Terminal;\n");
  writeCore(dir, "src/protocols/input/mouse/other.rs", "");
  assertModuleFails(dir, `${CORE}/src/protocols/input/mouse/probe.rs:`, "crate::driver を使っている");
});

// 根が公開する端末（crate::Terminal・crate::Event）を書き込みから動かすテストは、プロトコルのテストに置かない
// （結合テスト（tests/）に置く）
test("プロトコル → #[cfg(test)] の mod の中の crate::Terminal は失敗する", () => {
  const dir = workspace();
  appendCore(
    dir,
    "src/protocols/input/mouse.rs",
    "\n#[cfg(test)]\nmod more_tests {\n    fn f() {\n        let _ = crate::Terminal::new(1, 1);\n    }\n}\n",
  );
  assertModuleFails(dir, `${CORE}/src/protocols/input/mouse.rs:`, "crate::Terminal を使っている（protocols は support・vt・terminal・protocols だけを使う）");
});

test("プロトコル → #[cfg(test)] の mod の中の crate::Event は失敗する", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/input/mouse.rs", "\n#[cfg(test)]\nmod more_tests {\n    use crate::Event as _Event;\n}\n");
  assertModuleFails(dir, `${CORE}/src/protocols/input/mouse.rs:`, "crate::Event を使っている");
});

test("プロトコル → テストの外の crate::Terminal は失敗する", () => {
  const dir = workspace();
  appendCore(dir, "src/protocols/input/mouse.rs", "\nfn f(t: &crate::Terminal) {}\n");
  assertModuleFails(dir, `${CORE}/src/protocols/input/mouse.rs:`, "crate::Terminal を使っている");
});

test("src の直下の、規則の無いモジュール", () => {
  const dir = workspace();
  appendCore(dir, "src/lib.rs", "\npub mod extra;\n");
  writeCore(dir, "src/extra.rs", "");
  assertModuleFails(
    dir,
    `${CORE}/src/extra:`,
    "src の直下のモジュールに規則が無い（src の直下に置けるのは support・vt・terminal・protocols・driver だけ）",
  );
});

test("src の直下の、宣言を忘れたファイルも規則が要る", () => {
  const dir = workspace();
  writeCore(dir, "src/extra.rs", "");
  assertModuleFails(dir, `${CORE}/src/extra:`, "src の直下のモジュールに規則が無い");
});

test("規則に出てくるモジュール（protocols）が無ければ失敗する", () => {
  const dir = workspace();
  fs.rmSync(path.join(dir, CORE, "src", "protocols"), { recursive: true });
  fs.rmSync(path.join(dir, CORE, "src", "protocols.rs"));
  assertModuleFails(dir, `${CORE}/src/protocols:`, "無い");
});

// 入出力の係が端末の状態を直に変えるのは、決めた操作だけ
for (const [name, body] of [
  ["項目から呼ぶ", "self.terminal.screen.print('a');"],
  ["項目の中の項目から呼ぶ", "self.terminal.drag_and_drop.drops.stop();"],
  ["改行をはさんで呼ぶ", "self\n.terminal\n.last_char\n.forget();"],
  ["terminal に付けた名前から呼ぶ", "let t = &mut self.terminal;\nt.last_char.forget();"],
  ["項目に付けた名前から呼ぶ", "let s = &mut self.terminal.screen;\ns.print('a');"],
  ["項目に代入する", "self.terminal.modes.origin = true;"],
]) {
  test(`driver → 端末の状態を直に変える（${name}）`, () => {
    const dir = workspace();
    writeCore(dir, "src/driver/extra.rs", `fn f() {\n${body}\n}\n`);
    assertModuleFails(dir, `${CORE}/src/driver/extra.rs:`, "driver が端末の状態を変えてよいのは");
  });
}

test("driver → 決めた操作・読むこと・貸すこと・テストの中は通る", () => {
  const dir = workspace();
  writeCore(
    dir,
    "src/driver/extra.rs",
    [
      "fn f() {",
      "self.terminal.screen.resize(1, 2);",
      "let same = self.terminal.modes.origin == true;",
      "let t = &mut self.terminal;",
      "print::put(&mut t.last_char, &t.shell_input, &mut t.screen, 'a');",
      "}",
      "#[cfg(test)]",
      "mod tests {",
      "fn g() { self.terminal.screen.print('a'); }",
      "}",
    ].join("\n"),
  );
  assertPasses(dir);
});

// 結合テストは規格定義を使わない
test("結合テスト → 規格定義", () => {
  const dir = workspace();
  writeCore(dir, "tests/extra.rs", "use terminal_control_functions::ecma48::C0;\n");
  assertModuleFails(dir, `${CORE}/tests/extra.rs:1:`, "結合テストが外部規格の定義を使っている");
});

test("結合テスト → 規格定義（コメントの中）は通る", () => {
  const dir = workspace();
  writeCore(dir, "tests/extra.rs", "// terminal_control_functions の値を固定のバイト列で確かめる\n");
  assertPasses(dir);
});

// ファイルの置き方: 1 つだけのフォルダー・層の名前・テストだけのファイル
test("置き方 → ファイルが 1 つだけのフォルダー", () => {
  const dir = workspace();
  writeCore(dir, "src/terminal/screen/selection/extra.rs", "");
  assertModuleFails(dir, `${CORE}/src/terminal/screen/selection/:`, "ファイルが 1 つだけのフォルダー");
});

test("置き方 → 層の名前のファイル", () => {
  const dir = workspace();
  writeCore(dir, "src/driver/model.rs", "");
  assertModuleFails(dir, `${CORE}/src/driver/model.rs:`, "層の名前のファイル");
});

test("置き方 → テストだけのファイル", () => {
  const dir = workspace();
  writeCore(dir, "src/protocols/display/editing/cursor_tests.rs", "");
  assertModuleFails(dir, `${CORE}/src/protocols/display/editing/cursor_tests.rs:`, "テストだけのファイル");
});

test("置き方 → ファイルが 2 つのフォルダーと、中身で名付けた子は通る", () => {
  const dir = workspace();
  writeCore(dir, "src/terminal/screen/selection/words.rs", "");
  writeCore(dir, "src/terminal/screen/selection/lines.rs", "");
  assertPasses(dir);
});
