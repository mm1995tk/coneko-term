// TypeScript の言語サービスがヒント（suggestion の診断）として出していて、修正（code fix）が付いているものを当てる。
// エディタで、ヒントの出ている所のクイックフィックスを選ぶのと同じ（使われていない宣言・import の削除など）。
// scripts/autofix.sh から呼ぶ。
//
// 使い方: node scripts/ts-hints-fix.mjs [--list] <tsconfig.json>...
// --list を付けると、当てずにヒントの一覧だけを出す。
//
// 当てるのは、ヒント 1 つにつき TypeScript が最初に出す修正。ただし使われていない関数の引数は、消さずに
// 名前の頭に _ を付ける（消すと呼ぶ側の渡し方と合わなくなるため）。型の検査の誤り（error）には当てない。
import fs from "node:fs";
import path from "node:path";
import ts from "typescript";

const args = process.argv.slice(2);
const listOnly = args.includes("--list");
const configs = args.filter((a) => a !== "--list");

function service(configPath) {
  const parsed = ts.getParsedCommandLineOfConfigFile(
    path.resolve(configPath),
    {},
    {
      ...ts.sys,
      onUnRecoverableConfigFileDiagnostic: (d) => {
        throw new Error(ts.flattenDiagnosticMessageText(d.messageText, "\n"));
      },
    },
  );
  const versions = new Map();
  const host = {
    getScriptFileNames: () => parsed.fileNames,
    getScriptVersion: (f) => String(versions.get(f) ?? 0),
    getScriptSnapshot: (f) => (fs.existsSync(f) ? ts.ScriptSnapshot.fromString(fs.readFileSync(f, "utf8")) : undefined),
    getCurrentDirectory: () => path.dirname(path.resolve(configPath)),
    getCompilationSettings: () => parsed.options,
    getDefaultLibFileName: (o) => ts.getDefaultLibFilePath(o),
    fileExists: ts.sys.fileExists,
    readFile: ts.sys.readFile,
    readDirectory: ts.sys.readDirectory,
    directoryExists: ts.sys.directoryExists,
    getDirectories: ts.sys.getDirectories,
  };
  const ls = ts.createLanguageService(host);
  // 設定の files・include に書いたものだけでなく、そこから import で辿れるものも見る（エディタで開けば
  // ヒントが出るもの）。node_modules とリポジトリの外のもの、.d.ts は見ない
  const root = process.cwd() + path.sep;
  const files = ls
    .getProgram()
    .getSourceFiles()
    .map((sf) => path.resolve(sf.fileName))
    .filter((f) => f.startsWith(root) && !f.includes(`${path.sep}node_modules${path.sep}`) && !f.endsWith(".d.ts"));
  return { ls, files, versions };
}

function isParameter(ls, file, d) {
  const sf = ls.getProgram().getSourceFile(file);
  let node = sf && findNode(sf, d.start);
  while (node) {
    if (ts.isParameter(node)) return true;
    if (ts.isFunctionLike(node) || ts.isSourceFile(node)) return false;
    node = node.parent;
  }
  return false;
}

function findNode(sf, pos) {
  let found;
  const visit = (n) => {
    if (pos >= n.getStart(sf) && pos < n.getEnd()) {
      found = n;
      ts.forEachChild(n, visit);
    }
  };
  visit(sf);
  return found;
}

let changed = 0;
for (const config of configs) {
  const { ls, files, versions } = service(config);
  for (const file of files) {
    const done = new Set(); // 修正の無かったヒント（同じものを何度も見ない）
    // 1 つ当てると、新しいヒントが出ることがある。出なくなるまで繰り返す
    for (let round = 0; round < 100; round++) {
      const sf = ls.getProgram().getSourceFile(file);
      const key = (d) => `${d.code}:${sf.text.slice(d.start, d.start + d.length)}`;
      const diags = ls.getSuggestionDiagnostics(file).filter((d) => !done.has(key(d)));
      if (diags.length === 0) break;
      if (listOnly) {
        for (const d of diags) {
          const { line, character } = sf.getLineAndCharacterOfPosition(d.start);
          console.log(`${path.relative(process.cwd(), file)}:${line + 1}:${character + 1}: TS${d.code} ${ts.flattenDiagnosticMessageText(d.messageText, " ")}`);
        }
        break;
      }
      const d = diags[0];
      const actions = ls.getCodeFixesAtPosition(file, d.start, d.start + d.length, [d.code], {}, {});
      const fix = isParameter(ls, file, d) ? actions.find((a) => a.fixId === "unusedIdentifier_prefix") : actions[0];
      if (!fix) {
        done.add(key(d));
        continue;
      }
      for (const change of fix.changes) {
        let text = fs.readFileSync(change.fileName, "utf8");
        for (const tc of [...change.textChanges].sort((a, b) => b.span.start - a.span.start)) {
          text = text.slice(0, tc.span.start) + tc.newText + text.slice(tc.span.start + tc.span.length);
        }
        fs.writeFileSync(change.fileName, text);
        versions.set(change.fileName, (versions.get(change.fileName) ?? 0) + 1);
      }
      changed++;
    }
  }
}
if (!listOnly) console.log(`ts-hints-fix: ${changed} 個当てた`);
