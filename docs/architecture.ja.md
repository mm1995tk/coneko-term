# 文字が画面に表示されるまで

[README](../README.ja.md) · [English](architecture.md)

空の行の先頭で `term.write("A\x1b[2CB")` を呼ぶと、`A` を書いてからカーソルがさらに右に 2 列進み、`B` が表示されます。間の 2 マスは空白のままです。

| 順序 | 担当する処理 |
| --- | --- |
| 1. [TypeScript](../src/terminal.ts) | 入力をキューに入れ、[WASM バインディング](../crates/coneko-term-wasm/README.md)に少しずつ渡します。 |
| 2. [Rust の入出力の係（driver）](../crates/coneko-term/src/driver.rs) | `Terminal::run` がバイト列をデコーダーに渡し、命令の受け手として端末の状態を渡します。 |
| 3. [VT のパーサー](../crates/coneko-term/src/vt/parser.rs) | VT のパーサー（`vt::parser`、公開しない）が文字と制御シーケンスを読み分けます。 |
| 4. [命令の読み取り](../crates/coneko-term/src/driver/decode.rs) | `Decoder` が、各機能のファイルが状態と並べて持つ読み取りの関数（`from_*`）で、シーケンスを型付きの命令 `Command` にして受け手に渡します。 |
| 5. [命令の実行](../crates/coneko-term/src/driver/dispatch.rs) | `dispatch.rs` が命令を機能に渡します。機能は自分の状態（ここでは画面とカーソル）を更新し、自分の出力（「何が起きたか」の値。自分を書き出せる型付きの返事や、ホストへの知らせなど）を返します。端末は返事を PTY への出口に書くか、出力を `Event` にします。カーソルの移動によって、次の文字が入る位置が変わります。 |
| 6. [Canvas](../src/renderer.ts) | ブラウザーのフォントを使って、変化のあった行を描きます。 |

Rust の依存方向は `coneko-term-wasm → coneko-term → terminal-specs` です。末端のクレートは、規格の定数や型、規格の形の読み書き、規格だけで答えが決まる計算を提供し、端末の状態を持ちません（仕様は `spec`、文字集合の登録簿は `registry`）。規格が端末に任せていることと、kitty が規格より緩く受ける値は、本体の `semantics` が決めます。規格の計算に端末の選択が要るときは、本体が値か関数で渡します。Rust の本体はブラウザーに依存しないので、wgpu などを使ったネイティブの描画処理からも利用できます。

## 本体の中

`crates/coneko-term/src/` の直下に 5 つのモジュールが並びます。矢印は、使う側から使われる側へ向きます。

```mermaid
flowchart TB
  wasm["coneko-term-wasm"]
  subgraph core["coneko-term"]
    lib["lib.rs<br/>公開の目次"]
    driver["driver<br/>読み取り・振り分け・副作用"]
    semantics["semantics<br/>input・display・external<br/>互いに使わない"]
    subgraph terminal["terminal<br/>純粋な状態・子は互いに使わない"]
      screen["screen<br/>セル・カーソル・スクロールバック"]
      states["charsets・modes・colors・images など<br/>それぞれ 1 つの状態とその操作"]
    end
    vt["vt<br/>VT の構文"]
    support["support<br/>base64・塊・UTF-8・仕事量"]
  end
  tcf["terminal-specs<br/>規格の値"]

  wasm --> lib
  lib --> driver
  lib --> terminal
  driver --> semantics
  driver --> terminal
  semantics --> terminal
  semantics --> vt
  terminal --> support
  vt --> support
  core -.->|どの層も使う| tcf
```

- `support`: 端末に限らず使える道具（`base64`、バイト列を 64 KiB の塊で溜める `blocks`、分けて届く UTF-8 を確かめる `utf8`、予算つきの書き込みの仕事量を数える `work`）。テストの中でも自分だけを使います。
- `vt`: 端末の線の上の形（VT の構文）。`vt::parser` がバイト列を文字と制御シーケンスに分け、`vt::osc` と `vt::sequence` が OSC と CSI の共通部品です。テストの中でも `support` と自分だけを使います。
- `terminal`: 端末の状態。純粋な計算だけのパッケージです。子のモジュールは、それぞれ 1 つの状態と、その状態への純粋な操作を持ちます。画面 `terminal::screen`（セル・カーソル・スクロールバック・代替画面、`screen::selection`・`screen::urls`。`coneko_term::screen` として公開）、`charsets`・`last_char`・`shell_input`・`modes`・`keyboard_flags`・`colors`・`images`・`pointer_shapes`・`file_transfer`・`program_status`・`drag_and_drop` です。子は `support` と自分だけを使い、ほかの子も親も使いません（テストの中でも。画面のテストは `Screen` の公開メソッドで字を書きます）。例外はありません（`images` は kitty graphics の `U=1` の仮の配置を、画面の配置の型 `screen::Placement` ではなく、自分の型 `images::VirtualPlacement` で持ちます）。親の `terminal.rs` は、子を同じ並びに持つ `State` と、その RIS を持ちます。`terminal` は `support` と自分だけを使い、`vt`・`semantics`・`driver` は使いません。`vt` と `terminal` は互いに使いません。
- `semantics`: プロトコルごとのモジュール。何をするかで 3 つの組に分けます。`input` は呼ぶ側の入力を PTY へ送るバイト列にします（`keyboard`・`mouse`・`paste`）。`display` は画面を書き換えます（`text`・`editing`・`graphics`・`multi_cursor`・`prompt`）。`external` は画面を書き換えず外とやり取りします（`clipboard`・`notification`・`file_transfer`・`window`・`dnd`・`color`・`report`・`program_status`）。`modes` と `device`（BEL・RIS・DECSTR、端末そのものへの命令）は組に入れず `semantics` の直下に置きます。組はフォルダーだけで、同じ組のプロトコルどうしも使いません。それぞれ命令の型・読み取り（`from_*`）・書き出し（`write_*`）・`apply` を持ちます。`apply` は命令を `terminal` のモジュールに当て、1 つの命令がいくつかに触れるときは組み合わせます（文字集合・直前の字・シェルの入力・画面で字を書く、カーソルの保存で文字集合も保存する、モードの切り替えと保存・復元）。プロトコルは `support`・`vt`・`terminal` と自分を使い、`driver` もほかのプロトコルも使いません（2 つのプロトコルが共有する値、たとえばマウスの報告のモード `MouseProtocol`・`MouseEncoding` は `terminal-specs` に置きます）。通知（OSC 99）・クリップボード（OSC 52・5522）・drag and drop（OSC 72）・画像の分割送信の途中は、プロトコルの型のまま `driver` が持ちます。どれも、いくつかのシーケンスに分けて送られる命令の続きか答え待ちで、プロトコルの読み書きと切り離せないためです（drag and drop のうち、取り消すまで続くドロップの受け付けとドラッグの申し出は `terminal::drag_and_drop` に置き、`dnd` はそれと途中の状態を組み合わせます）。プロトコルのテストは、自分の `from_*`・`write_*`・`apply` を直接呼びます。
- `driver`: 入出力の係（殻）。何を使ってもかまいません。PTY からのバイト列とアプリの入力を受け取って命令にし、プロトコルに当て、返事を出口に書き、出力を `Event` にし、プロトコルどうしの変換をします（プロトコルは互いに使わないため）。公開の `Terminal` はここにあります。端末の状態（`terminal::State`）にしてよいことは 3 つに絞ります。
  1. 状態を持つ・プロトコルに貸す・読む: よい。
  2. アプリの操作（大きさやテーマの変更など）で、1 つの状態だけを変える: よい。
  3. 2 つ以上の状態を組み合わせて変える: しない。`semantics` に置きます。命令の続き（次の書き込みに持ち越した残り）を進める処理も、型といっしょにプロトコルに置き、`driver` は残りの値を持って渡すだけにします（例: REP の `print::Repeat` と `print::repeat_step`）。

[`lib.rs`](../crates/coneko-term/src/lib.rs) は公開の目次です。`driver`・`semantics`・`support`・`terminal`・`vt` は非公開で、`screen` は `terminal` から再公開し、公開するプロトコルのモジュールと `Terminal`・`Event`・`Modes`・`UnhandledReply` は `driver` から再公開します。そのため `coneko_term::clipboard` のような公開のパスは変わりません。向きは `scripts/check-crate-deps.mjs` が検査します。`driver` が端末の状態を直に変える操作も、同じスクリプトの一覧（`DRIVER_MAY_CHANGE`）にあるものだけに絞ります（組み合わせているかどうかまでは読み取れません）。

PTY からのバイト列とアプリからの入力は、同じ道を通ります。何かを変える `Terminal` の公開のメソッドは命令を作り、振り分けがそれをプロトコルに当てます。

```mermaid
flowchart LR
  pty(["PTY"])
  app(["アプリ"])
  parser["vt::parser"]
  subgraph term["driver"]
    decode["decode"]
    input["input"]
    dispatch["dispatch"]
    effects["返事を書く・<br/>Event にする"]
  end
  protocol["プロトコルの<br/>apply"]
  output["出力の値<br/>何が起きたか・<br/>型付きの返事"]
  ptyOut(["PTY"])
  appOut(["アプリ"])

  pty -- "バイト列" --> parser
  parser --> decode
  decode -- "Command" --> dispatch
  app -- "キー・マウス・<br/>ホストの答え" --> input
  input -- "Input" --> dispatch
  dispatch -- "apply(state, …, command)" --> protocol
  protocol --> output
  output --> effects
  effects -- "返事" --> ptyOut
  effects -- "Event" --> appOut
```

`driver/` の下では、`decode` がバイト列を命令にし、`input` がアプリの入力（キー・マウス・貼り付け・フォーカス・ホストの答え）を命令にし、`dispatch` が各プロトコルの `apply` を呼んで出力を出口に入れるか `Event` にし（プロトコルをまたぐ変換もここ）、`state` が端末の状態（`terminal::State`）を 1 つの項目に持ち、その横に出口・拾う OSC の番号・仕事量・書きかけと、プロトコルのやり取りの途中を持ち、`outbox` が返事の残り枠とイベントを持ち、`pending` が書きかけを次の書き込みへ持ち越し、`serialize` が画面を保存・復元し、`budget` が予算つきの書き込みの検査（テストのときだけ）を持ちます。

`Command` は受信した命令を表します。本体の内部の型で、外から使う入口は `Terminal` です。端末が返答やマウスの報告、画面の保存用の命令を書き出すときは、本体から各機能の書き出し関数（`write_*`）を呼びます。PTY と通信経路の管理はアプリ側の担当です。[ブラウザーとの接続](browser.ja.md)と[プロトコルの対応状況](protocol-support.ja.md)も参照してください。

## 仕事量を区切って書く（Rust の crate）

crate の `Terminal::write(bytes)` は、渡したバイト列を全部処理してから戻ります。出力を、ほかの仕事と同じスレッドで少しずつ処理したいときは、`Terminal::write_budgeted(bytes, budget)` を使うと、1 回の呼び出しの仕事量を区切れます。仕事量は、読んだバイト（1 つで 1）と、動かしたセルや行の数などで数えます。`budget` に届いたら戻り、処理したバイト数を返します。残りは、続きから渡して呼び直します。

```rust
let mut rest: &[u8] = &bytes;
while !rest.is_empty() || term.write_pending() {
    let read = term.write_budgeted(rest, 16 * 1024);
    rest = &rest[read..];
    for event in term.take_events() {
        term.decline(&event); // 扱うものには、ここで答える
    }
    pty.write_all(&term.take_output())?;
    // ここでほかの仕事をする
}
```

アプリが答える要求（クリップボードの読み書き、通知の `p=?` と `p=alive`、ドロップのデータの頼み、ドラッグを始める求め、ファイル転送の命令、`register_osc` で拾った OSC）が来たときも、`budget` が残っていても、そこで戻ります。続きを書く前に答えれば、答えは、その後ろにある DA1 などへの自動の返事より先に並びます。`write` は途中で戻らないので、答えは自動の返事の後ろに並びます。npm の `term.write()` は、この形で書きます。聞き手の中で答えたものと、聞き手がいないときの既定の答えは、要求の順に `onData` に出ます。

1 回の呼び出しは、`budget` が 0 でも 1 歩（1 バイト、または字 1 つ）は進みます。仕事量が `budget` を超える分は 1 歩ぶんまでで、1 歩の重さは画面の大きさとスクロールバックの行数で決まります（溜めた文字列を終えるバイトは、その文字列の長さに比例します）。

REP と OSC 66 は、シーケンスを読み終えたあとに字を 1 つずつ書きます。カーソルを下げる kitty graphics の配置も、行送りを画面 1 つぶんずつします。書く字か送る行が残っている間は `write_pending()` が `true` で、次のバイトを読みません（空のバイト列を渡しても続きをします）。この残りは、`write` が先に済ませ、`reset` と RIS が捨て、`resize` は残します（送る行の残りは、大きさを変えた画面で、その回数の改行として送ります）。scrollback の消去（ED 3、`CSI 3 J`）と RIS も、捨てる古い行を画面のセルの数ほどずつ片付けます。kitty のクリップボードの書き込み（OSC 5522）の終わりも、受けたデータを 1 つにまとめることと別名へ写すことを、塊ずつ進めます。分割して送られた kitty graphics の画像の終わりも、受けたデータを塊ずつ 1 つにまとめます。この残りがある間も `write_pending()` は `true` で、`reset` が捨てます（途中の書き込みは知らせず、途中の画像は入りません）。`serialize` には入りません。区切り方を変えても、`write` で 1 度に書いたのと同じ画面になります。

## 画面の状態の書き出し（Rust の crate）

crate の `Terminal::serialize(max_scrollback)` は、同じ大きさの新しい `Terminal` に書けば同じ画面になるバイト列を返します。xterm.js の `SerializeAddon` と同じ考え方です。サーバーが画面を持たない `Terminal` を動かしておき、あとから繋いだクライアントには、過去の出力を流し直す代わりにこの状態を渡せます（流し直すと、DECRQM などの昔の問い合わせにもう一度返事をしてしまい、その返事がシェルに入力として届きます）。

```rust
let bytes = term.serialize(5000); // scrollback は新しいほうから 5000 行
let mut other = coneko_term::Terminal::new(rows, cols);
other.write(&bytes);
assert!(other.take_output().is_empty()); // 問い合わせは入っていない
```

| 復元するもの | 内容 |
| --- | --- |
| 画面 | 見えている画面と主画面の最新 `max_scrollback` 行。文字、SGR 属性と DECSCA の印、折り返した行のつながり（scrollback の最後の行と画面の一番上の行の間も）を含みます。代替画面を表示中は主画面も保存します。 |
| カーソルと配置 | 位置、折り返し待ち、形、点滅、表示、DECSC で保存したカーソル、スクロール範囲、タブ位置、REP で繰り返す直前の字。 |
| 入力とモード | 両画面の kitty keyboard フラグのスタック、マウス報告・bracketed paste・フォーカス報告・DECCKM・DECOM・自動折り返しなどの DEC モード、IRM、LNM。シェル入力の印とプロンプトの始まりには OSC 133 を使います。 |
| 色 | `Theme` から変わった文字・背景・カーソルの色とパレット。両端末で同じテーマを使ってください。 |
| 画像 | 保存する画面やスクロールバックにある画像と配置。Unicode placeholder の配置も含み、画像の ID と番号を保持します。 |

送る画像は、書き出す配置が使っているものだけで、データの合計は base64 にしたあとの大きさで 32 MiB まで（代替画面と主画面の見えている画面の配置から、次に Unicode placeholder の配置、次に scrollback の新しい行から選びます）。アニメーションは 1 コマ目の止まった画像になります。

含まないもの: 文字集合（G0〜G3）、`CSI ? s` で保存したモード、追加のカーソル、色の積み重ね、OSC 21 だけで変わる色、題名、通知・クリップボード・drag and drop・file transfer の途中の状態。scrollback の中では 1 行より高い OSC 66 の文字は書きません。カーソルが折り返し待ちで、直前の字がカーソルの所に無いときと、代替画面に空いた所も同じ字も無いときは、直前の字も戻らず、REP は何もしません。折り返し待ちのカーソルのすぐ左の字が ZWJ で終わるときは、その ZWJ を書きません。npm 版にはまだ出していません。

## 互換性の目標

最初の目標は [shijimi-editor](https://github.com/mm1995tk/shijimi-editor) の GUI で xterm.js を置き換え、同じように操作できることです。[xterm.js 6.0.0 の対応表](https://xtermjs.org/docs/api/vtfeatures/)とそのソースを基準にします。その先に、[kitty のプロトコル拡張](https://sw.kovidgoyal.net/kitty/protocol-extensions/)の全 14 項目に対応することを目指しています。coneko-term は kitty とは独立したプロジェクトです。
