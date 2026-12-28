# ブラウザー API

[README](../README.ja.md) · [English](browser.md)

## 対応するブラウザー

主に確かめているのは、[kisui-terminal](https://github.com/mm1995tk/kisui-terminal) が使う WebKit の WebView（macOS の WKWebView と、Linux の WebKitGTK）です。Chrome と Firefox は、見つかった不具合を直します。ほかのブラウザーは対象にしていません。

## 入出力をつなぐ

[最初の使用例](../README.ja.md)で `await init()` を実行して作った端末を使います。次の `pty` はアプリが用意する通信経路です。`write` と `onData` は実際の通信 API に置き換えてください。

```ts
term.onData((bytes) => pty.write(bytes));
pty.onData((bytes) => term.write(bytes));
```

`Terminal` は `open(host)` を呼ぶまで DOM に依存しません。`write` は小分けにして処理し、そのデータを処理し終えたら `done` を呼びます。区切りは、バイト数ではなく仕事量（動かしたセルや行の数など）で決めるので、短いシーケンスで長くかかるデータ（1 字を何万回も繰り返す REP など）でも、間に描画と入力が動きます。`takeDirtyRows()` と `readRow(y)` で、変わった行を WASM のメモリ上のセルとして読めます。

## 自動応答の上限

ターミナルが自分で返す答え（DSR や DA などの問い合わせへの返事と、OSC 72・OSC 5522・OSC 52・kitty graphics の答え）の量は、入力の量で決まります。入力 1 バイトにつき 16 バイトまでで、使わなかった分は 64 KiB まで持ち越します。入らない答えは、丸ごと送りません（途中で切りません）。

キー入力と貼り付け（`input()`、crate の `Terminal::queue_output`）、マウスとフォーカスの報告、アプリケーションが答えるデータ（クリップボード・drag and drop・ファイル転送・通知。聞き手がいないときに coneko-term が返す答えを含む）は、この量に含みません。

crate の出口（`Terminal::take_output`）には、それとは別の上限はありません。書き込みのたびに取り出してください。取り出さない分は、入力の量に比例して溜まります。

## 描画

新しい端末を作る例です。`await init()` の後、`pane` に表示先の DOM 要素を指定します。

```ts
const term = createTerminal({ fontFamily: "'JetBrains Mono', monospace", fontSize: 15, lineHeight: 1 });
await document.fonts.load("15px 'JetBrains Mono'"); // 省いてもよい: フォントを読み終えたときにセルの大きさを測り直す
term.open(pane); // canvas・スクロールバー・見えない textarea（フォーカスを受ける）を入れた要素を作る
term.fit(); // `pane` の大きさから列と行の数を出す（xterm.js の FitAddon と同じく、スクロールバーの幅を引く）
term.onCellSizeChange(() => term.fit()); // フォントを読み終えた、devicePixelRatio が変わった
```

スクロールバーの幅は既定で 14 CSS ピクセルです。`createTerminal({ ... })` に `scrollbarWidth` を渡すと変えられます（例: `scrollbarWidth: 8`）。`fit()` はその幅を引きます。`scrollbarWidth: 0` ならスクロールバーを出さず、何も引きません。負の数や数でない値は 14 に戻ります。

描画は Canvas 2D で、字はブラウザーのフォントで描きます（日本語は fallback で描けます）。`devicePixelRatio` が高くてもにじまず、`requestAnimationFrame` でまとめて、変わった行だけを描き直します。行の高さからはみ出す字（結合文字を重ねた字など）は、行の中だけに描きます。`viewportY()`、`scrollLines(n)`、`scrollToTop()`、`scrollToBottom()`、`scrollToLine(n)`、`onScroll` でスクロールバックを見る位置を動かせます。一番下を見ているときは新しい出力に付いていきます。`npm run build && node demo/serve.mjs` のあと `/demo/` を開くと試せます。

256 色の表（テーマの 16 色、6x6x6 の立方体、24 段階の灰色）は、`theme` の設定から Rust の本体が計算します。`Terminal` はプログラムが表を変えたとき（OSC 4・OSC 104 など）だけ読み直します。

## URL とシェル入力行

画面の URL: `http://` と `https://` の URL（複数の行に折り返したものも）に、マウスを乗せている間だけ波線を引きます（乗せていない URL には引きません。kitty と同じ）。折り返した URL は、どの行に乗せても URL 全体に引きます。URL は最初の空白・ASCII 以外の字・URL に使わない記号までで、末尾の `.,;:!?*` と対応する開きの無い閉じ括弧は外します。`underlineUrls: false`（あとからは `term.setUnderlineUrls(false)`）で波線を消せます。既定の `true` は「マウスを乗せたときだけ」の意味です。

`term.onUrlClick(({ url, shiftKey, altKey, ctrlKey, metaKey }) => ...)` は、URL の同じセルで左ボタンを押して離したとき（ドラッグしたときは除く）に呼ばれます。開く処理は聞き手がします。マウスの報告が有効なときは Shift を押します（範囲選択と同じ）。`handleMouse` を自分で呼ぶときは `metaKey: e.metaKey` も渡してください。

`term.getVisibleUrls()` は、見えている URL を `{ url, segments: [{ row, startCol, endCol }] }` の並びで返します（`endCol` は含まない。折り返した URL は行ごとに 1 つの区間）。

シェルが入力を受けている行（プロンプトと打っている途中のコマンド。OSC 133 の `A`・`B` から `C`・`D` まで。`RowView.input`）には、マウスを乗せても（実行し終えたあとも）波線を引かず、クリックでも開かず、一覧にも出しません。OSC 133 を送らないシェルでは、すべての行を出力の行として扱います。`A` と `D` だけを送って `C` を送らないシェルは、出力の始まりが分からないので、出力の行も入力中の行として扱い（波線なし）ます。避けるには `C`（出力の始まり）も送ってください。

cmd（`metaKey`）を押しながらクリックで開ける URL の上にマウスがあるあいだ、`term.hoveringUrl()` が true になり、`open` した要素の `cursor` が `pointer` になります（OSC 22 より優先）。`open` を使わないときは、`handleMouse` のあとで `hoveringUrl()` を呼んでください。OSC 8 のリンクには対応していません。

URL の検出（字の並べ方・末尾の扱い・入力行の除外）は Rust の `coneko_term::screen::urls` が行い、ネイティブのアプリと同じ結果になります。波線・クリック・ポインターの扱いは TypeScript 側に残っています。

## マウスと選択

`open()` がマウスを受けます。アプリがマウスの報告（モード 9、1000、1002、1003。書き方は既定・SGR 1006・ピクセル単位の SGR 1016）を頼むと、押した・離した・動かした・ホイールを `onData` から出します（ホイールは動かした行の数だけ報告し、1 行に満たない動きは報告せず次に回します。xterm.js 6.0.0 と同じ。画面の外の位置は、列・行もピクセルも、端に寄せます。既定の書き方では、列か行が 223 を超える位置は送りません。1005 と 1015 は xterm.js が対応しないので既定の書き方として扱います）。

xterm.js と違い、トラックパッドの横の動きは横のホイール（SGR の 66 と 67。セルの幅ごとに 1 つ）として報告し、一続きの動きの間は、最初のイベントで決めた軸を保って、反対の軸を 150ms イベントが途切れるまで捨てます（ただし、反対の軸が今の軸の 2 倍より大きいイベントが 3 回続けて来たら、軸を切り替えます）。

Shift を押していれば、報告せずに選択します。報告が無効なら、ホイールは表示位置を動かし、代替画面では上下の矢印キーを送ります（DECCKM に従う従来の形式で、kitty keyboard protocol のフラグがあっても変わりません）。報告するか矢印キーにするかとバイト列は端末の本体（Rust）が決めるので、ネイティブのアプリでも同じです（crate の `Terminal::report_wheel` と `Terminal::wheel_action`。動かした行の数はホストが数えて渡します）。

ドラッグで範囲、ダブルクリックで単語（`wordSeparator` で区切りを変えられます）、トリプルクリックで行を選び、折り返した行は改行を入れずにつなぎます。選択の状態（起点・範囲・スクロールバックから行が捨てられたときの補正）は Rust の `coneko_term::screen::selection::Selection` が持ち、ネイティブのアプリと同じ範囲になります。1 つの `Terminal` が選択を 1 つ持ちます。画面全体を消すと（`clear` や Ctrl+L）、画面にかかる選択は消え、スクロールバックだけの選択は残ります。クリック回数の判定・ドラッグ・コピー・ハイライトは TypeScript 側に残っています。`SelectionModel` と `SelectionHost` は公開をやめました。`Terminal` の `getSelectionRange`・`getSelection`・`selectAll`・`clearSelection`・`onSelectionChange` を使ってください。

ドラッグの範囲の端は、マウスが字の左右どちらの半分にあるかで、字と字の間に決めます（xterm や Terminal.app と同じ）。字の左半分から右半分へドラッグすれば、その 1 字を選びます。全角の字は 1 字として扱います。`handleMouse` を自分で呼ぶときは、`rightHalf`（マウスがセルの右半分にあるか）を渡すとこうなります。渡さなければ、押したセルから今のセルまでを両端を含めて選びます。

`getSelection()`、`hasSelection()`、`getSelectionRange()`、`selectAll()`、`clearSelection()`、`onSelectionChange` が使え、要素は `copy` イベントに選択の字を渡します（xterm.js と同じ）。選択の色は `theme.selectionBackground` です。DOM が無いときは `handleMouse()` と `handleWheel()` を自分で呼びます。

## キーボード・IME・貼り付け

`open(host)` は、要素の中に見えない `textarea` を置きます。`focus()` はこれにフォーカスします（カーソルが表示範囲の外にあっても、ページはスクロールしません）。キー・IME の字・貼り付けは、問い合わせへの返事と同じ出口（`onData`）から出ます。キーのバイト列は、端末の本体（Rust）がいまのモードから決めるので、ネイティブのアプリでも同じバイト列になります。`keyEventFromDom(event, kind, platform)` が DOM のキーボードイベントをキー入力（`KeyEvent`）に直し、`term.encodeKey(keyEvent)` が、DECCKM と、いまの画面の kitty keyboard protocol のフラグに応じたバイト列を返します（crate の `Terminal::encode_key` と `Terminal::report_key`）。バイト列は kitty の仕様に合わせています（わざと違えているキーは[プロトコルの対応状況と制限](protocol-support.ja.md#kitty-と違うまま残しているキー)にあります）。

- Enter、Backspace、Tab、Shift+Tab、Esc、矢印（DECCKM で `CSI` と `SS3` を切り替える）、Home、End、PageUp、PageDown、Insert、Delete、F1〜F12、Menu、修飾キー付き（`CSI 1;m X`）、Ctrl+字、Alt を ESC の前置きにする。Shift+PageUp・Shift+PageDown は表示位置を動かします。
- Ctrl・Alt を付けた字のキーは、`keyCode` ではなく、いまの配列でそのキーが打つ字で決めます。ドイツ語配列の Alt+# は `ESC #` です。その字が ASCII でなければ、kitty と同じく、US 配列で同じ位置にあるキーの字で決めます（ロシア語配列の Ctrl+с は `^C`、ドイツ語配列の Alt+ü は `ESC [`）。Caps Lock・Num Lock は、プログラムが kitty keyboard protocol を使うときだけ、修飾キーとして報告します（フラグ 8 ならどのキーでも、フラグ 1 なら字を作らないキーでだけ）。
- macOS の Option は字を打つキーとして扱います（`macOptionIsMeta: false`。xterm.js と同じ）。`true` にすると ESC の前置きにします。Cmd を押したキーは送りません（アプリのショートカットに任せる）。
- IME: 変換している間は送らず、確定した字を送ります。変換中の字はカーソルの位置に見せます。変換の途中でフォーカスを失ったら、ブラウザーが確定した字を送ります。
- `paste` イベントを受けます。`term.paste(text)` でも同じことができます。改行は `\r` にそろえ、bracketed paste（2004）が有効なら `ESC [200~` と `ESC [201~` で囲み、中身からはこの印（U+009B で始まる 8 ビットの形も）を除きます。変換は Rust（crate の `Terminal::paste`）がするので、ネイティブのアプリでも同じバイト列になります。`term.input(data)` は、渡したものをそのまま送ります。
- フォーカスの報告（1004）が有効なら、`textarea` がフォーカスを得たときと失ったときに `CSI I` と `CSI O` を送ります（`CSI O` は、失ったときに確定した字のあと）。
- kitty keyboard protocol が有効なとき（アプリがフラグを立てたとき）は、仕様どおり `CSI ... u` で送ります。フラグ 2 のため、`open` で作った要素は `keyup` も受けますが、離すを送るのは、押したのを送ったキーだけです（IME の変換を確定する Enter が、押していないのに離すだけ送られることはありません）。変換中の動きは変わらず、エスケープコードにせず、確定した字はそのままの文字で送ります。ベースのレイアウトのキー（フラグ 4）は `KeyboardEvent.code` から決めます（PC-101 の US 配列を基準にします）。
- `attachCustomKeyEventHandler(fn)` はキーのイベントを先に見ます。`false` を返したキーは処理しません。従来の形式に書き方が無い組み合わせ（Ctrl+Shift+英字、Super と字）は、プログラムが kitty keyboard protocol を有効にしていなくても `CSI u` で送り、ブラウザーの既定の動きを止めます。アプリが Ctrl+Shift+C でコピー、Ctrl+Shift+V で貼り付けをするなら、ここで処理してください。`scrollOnUserInput`（既定は true）は、入力したら一番下へ戻します。

[プロトコルの対応状況と制限](protocol-support.ja.md) · [Rust の構成](architecture.ja.md) · [v0.2.5 からの移行](migration.ja.md)
