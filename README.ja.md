# coneko-term

[English](https://github.com/mm1995tk/coneko-term/blob/main/README.md) · [npm](https://www.npmjs.com/package/coneko-term)

coneko-term は Web ページに端末を組み込むためのライブラリです。プログラムの出力を渡すと、制御シーケンスを読み取り、画面の状態を更新して Canvas に描きます。実行中のプログラムとの接続はアプリ側が担当します。

- Canvas 2D で文字、色、画像、アニメーションを描画します。
- キーボード、IME、貼り付け、マウス操作、範囲選択を扱えます。
- 過去の出力をさかのぼったり、主画面と代替画面を切り替えたりできます。

coneko-term は kitty とは独立したプロジェクトです。[kitty のプロトコル拡張の一部](https://github.com/mm1995tk/coneko-term/blob/main/docs/protocol-support.ja.md)に対応しています。

## 最初の文字を表示する

Node.js と npm が使える環境で、デモ用の空のディレクトリを新しく作ります。この例では、シェルを起動したり擬似端末（PTY）を用意したりせずに文字を表示できます。

```sh
mkdir coneko-demo
cd coneko-demo
npm init -y
npm install coneko-term
```

`coneko-demo` の中に `index.html` を作り、次の内容を保存します。npm パッケージにはビルド済みの WebAssembly（WASM）が含まれているため、`npm install --ignore-scripts` でも使えます。

```html
<!doctype html>
<meta charset="utf-8">
<title>coneko-term</title>
<div id="terminal" style="height: 180px"></div>
<script type="module">
  import { init, createTerminal } from "./node_modules/coneko-term/dist/index.js";

  await init();
  const term = createTerminal({ cols: 40, rows: 6 });
  term.open(document.getElementById("terminal"));
  term.write("Hello, \x1b[32mconeko-term\x1b[0m!\r\n");
</script>
```

作ったばかりのデモ専用ディレクトリで、localhost に限定してサーバーを起動します。ディレクトリ全体を配信するので、個人のファイルは入れないでください。npm が `http-server` のインストールを確認してきたら、`y` を入力します。

```sh
npx http-server . -a 127.0.0.1 -p 8080 -c-1
```

[http://127.0.0.1:8080/](http://127.0.0.1:8080/) を開きます。**Hello, coneko-term!** のうち「coneko-term」だけが緑色になれば成功です。終了するときはサーバーを起動した端末で Ctrl+C を押します。

`init()` が HTTP 経由で WASM を読み込み、`open()` がページに Canvas を追加します。`write()` に渡すのは文字と制御シーケンスです。`node_modules` のパスを直接指定するのはこのローカルデモ用です。バンドラーを使うアプリでは `"coneko-term"` から `{ init, createTerminal }` をインポートし、WASM ファイルも配信するよう設定してください。

## シェルとつなぐ

対話型のシェルを使う場合は、アプリが PTY を用意してシェルを起動し、WebSocket などでブラウザーとつなぎます。先ほどの例にはキー入力を受け取って画面に送り返すプログラムがないので、キーを押しても文字は増えません。

| 向き | アプリがすること |
| --- | --- |
| プログラム → 画面 | PTY から読み取ったバイト列を `term.write(bytes)` に渡します。 |
| 端末 → プログラム | `term.onData((bytes) => …)` で、キー入力、貼り付け、マウス報告、問い合わせへの返答を受け取り、PTY に書き込みます。 |

## パッケージとガイド

以下の Rust クレートとガイドは `main` ブランチの構成を説明しています。公開済みのバージョンとは異なる場合があります。

| パッケージ | 役割 |
| --- | --- |
| [npm の coneko-term](https://www.npmjs.com/package/coneko-term) | ブラウザー API、TypeScript の型、Canvas 描画、WASM。 |
| [coneko-term-wasm](https://github.com/mm1995tk/coneko-term/blob/main/crates/coneko-term-wasm/README.md) | JavaScript と Rust をつなぐ内部バインディング。npm パッケージに含めて配布します。 |
| [coneko-term](https://github.com/mm1995tk/coneko-term/blob/main/crates/coneko-term/README.md) | ブラウザーに依存しない Rust の端末本体。画面とスクロールバックを管理します。 |
| [terminal-control-functions](https://github.com/mm1995tk/coneko-term/blob/main/crates/terminal-control-functions/README.md) | ECMA-48、DEC、xterm、kitty などの識別子と値を定義します。`no_std` で依存先はありません。 |

- [ブラウザー API](https://github.com/mm1995tk/coneko-term/blob/main/docs/browser.ja.md) では描画、URL、選択、入力とアプリとの接続を説明します。
- [アーキテクチャ](https://github.com/mm1995tk/coneko-term/blob/main/docs/architecture.ja.md) ではデータの流れ、本体の層と 1 回の書き込みの流れの図、処理の分割、画面の保存を追います。
- [プロトコルの対応状況](https://github.com/mm1995tk/coneko-term/blob/main/docs/protocol-support.ja.md) では機能、上限、未対応の項目、アプリの責務を確認できます。
- [v0.2.5 からの移行](https://github.com/mm1995tk/coneko-term/blob/main/docs/migration.ja.md) では、廃止した Rust と npm の API の代わり、初期化手順、移行の例を確認できます。
- [v0.3 から v0.4 への移行](https://github.com/mm1995tk/coneko-term/blob/main/docs/migration.ja.md#v03-から-v04-への移行) では、v0.4 で置き場所が変わった Rust のパスと、その代わりを確認できます。npm パッケージは変わりません。
- [v0.4 から v0.5 への移行](https://github.com/mm1995tk/coneko-term/blob/main/docs/migration.ja.md#v04-から-v05-への移行) では、npm の `new Terminal(options)` を `createTerminal(options)` に書き換える方法と、公開をやめた描画と入力の部品の代わりを確認できます。Rust のクレートは変わりません。

## 開発

すべて Nix の devShell（Rust と `wasm32-unknown-unknown` の target、wasm-bindgen、Node.js）の中で動かします。

```sh
nix develop          # または direnv allow
cargo test           # Rust のテスト
npm ci --ignore-scripts && npm run build && npm test   # WASM、パッケージ、TypeScript のテスト
nix fmt              # 整形
nix flake check      # 整形、cargo test、npm パッケージのビルドとテスト（CI が回すもの）
nix build .#npm      # .wasm と .d.ts を入れた npm の tarball
```

決まりは [AGENTS.md](https://github.com/mm1995tk/coneko-term/blob/main/AGENTS.md) にあります。crates.io と npm への公開は [RELEASING.md](https://github.com/mm1995tk/coneko-term/blob/main/RELEASING.md) を見てください。

## ライセンス

[MIT](https://github.com/mm1995tk/coneko-term/blob/main/LICENSE)
