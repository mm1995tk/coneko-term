# v0.2.5 からの移行

[README](../README.ja.md) · [English](migration.md)

v0.3 から上げるときは、このページの終わりのほうの [v0.3 から v0.4 への移行](#v03-から-v04-への移行) を、v0.4 から上げるときは [v0.4 から v0.5 への移行](#v04-から-v05-への移行) を、v0.5 から上げるときは [v0.5 から v0.6 への移行](#v05-から-v06-への移行) を、v0.6 から上げるときは [v0.6 から v0.7 への移行](#v06-から-v07-への移行) を、v0.7 から上げるときは [v0.7 から v0.8 への移行](#v07-から-v08-への移行) を、v0.8 から上げるときは最後の [v0.8 から次の版への移行](#v08-から次の版への移行) を見てください。

v0.2.5 から上げるときは、このページを最後まで順に読んでください。「v0.3 から v0.4 への移行」より前の節の「今」は v0.3 を指し、そこにある npm の例の `new Terminal()` は、v0.5 で `createTerminal()` に変わりました。

v0.2.5（コミット `6989d99`）より後の main で、Rust の crate `coneko-term` と npm のパッケージ `coneko-term` の公開 API を変えました。入力（キー・貼り付け・ホイール）、256 色の表、URL、選択、未処理の要求への既定の応答を Rust 本体に移し、ブラウザーとネイティブのアプリが同じ結果を得られるようにしたためです。端末が PTY とやり取りするバイト列と画面の内容は変えていません。

`Terminal` を `open()` でページに置き、`write` と `onData` だけを使っている npm の利用者と、`Terminal::write` と画面の読み出しだけを使っている Rust の利用者は、何も変えなくて構いません。

## 初期化手順

### npm

`await init()` を済ませてから `new Terminal()` を作ります。順番は v0.2.5 と同じですが、`init()` の前に使えるものが減りました。

```ts
import { init, Terminal } from "coneko-term";

await init(); // WebAssembly を読み込む。Node.js では .wasm のバイト列を渡す
const term = new Terminal({ cols: 80, rows: 24 });
term.onData((bytes) => pty.write(bytes)); // キー・貼り付け・マウスの報告・問い合わせへの返事
pty.onData((bytes) => term.write(bytes)); // PTY の出力を画面へ
term.open(document.getElementById("terminal"));
```

`pty` はアプリが用意する通信経路です。DOM を使わずに同じ流れを通す例は [`test/quick-start.test.ts`](../test/quick-start.test.ts) にあり、`npm test` で実行されます。

v0.2.5 では `init()` の前でも使えて、今は `init()` の後でしか使えないものは次のとおりです。計算が TypeScript から Rust（WASM）に移ったためで、`init()` の前に動かすための TypeScript の実装は残していません。

| v0.2.5 で `init()` の前に使えたもの | 今の書き方（`await init()` の後） |
| --- | --- |
| `new Palette(16 色, …)`（残りの 240 色は TypeScript が計算） | `new Palette(themePalette(16 色), …)`。`Palette` は 256 色だけを受け、`themePalette()` は `init()` の後でしか呼べません |
| `evaluateKeyboardEvent(…)` | `term.encodeKey(keyEventFromDom(…))` |
| `bracketTextForPaste(…)`・`prepareTextForTerminal(…)` | `term.paste(text)` |
| `new SelectionModel(host)` | `Terminal` の `getSelectionRange()`・`getSelection()` など |

モジュールの読み込み時（トップレベル）に `Palette` を作っている場合は、表を `themePalette()` に通すだけでなく、作る場所を `await init()` の後へ移してください。`keyEventFromDom` と、定数・型は、今も `init()` の前に使えます。

### Rust

初期化は要りません。`Terminal::new(rows, cols)` をそのまま呼べます。入力を渡して PTY へ送るバイト列を取り出す流れは次のとおりです。

```rust
use coneko_term::keyboard::{Key, KeyEvent};
use coneko_term::Terminal;

let mut terminal = Terminal::new(24, 80);
terminal.write(b"\x1b[?1h"); // PTY から読んだバイト列（ここでは DECCKM を有効にする命令）
terminal.report_key(&KeyEvent::press(Key::Up));
assert_eq!(terminal.take_output(), b"\x1bOA"); // PTY に書くバイト列
```

貼り付け・ホイール・イベントへの返事まで通す例は [`crates/coneko-term/examples/pty_input.rs`](../crates/coneko-term/examples/pty_input.rs) にあります（`cargo run -p coneko-term --example pty_input`）。DOM・WASM・GUI の部品には依存しません。

## npm の変更

### 廃止したもの

| v0.2.5 | 今 | 理由 |
| --- | --- | --- |
| `new Palette(ansi16, fg, bg, cursor)` | `new Palette(themePalette(ansi16), fg, bg, cursor)` | 256 色の既定の色の計算を Rust に集めました。16 色を渡すと、表示が黙って変わる代わりに例外になります |
| `evaluateKeyboardEvent(ev, applicationCursorMode, isMac, macOptionIsMeta, kittyFlags, eventType)` | `term.encodeKey(keyEventFromDom(ev, kind, { isMac, macOptionIsMeta }))` | どの形で送るかを Rust 本体が決めます。モードとフラグは端末が読みます |
| 型 `KeyResult`・`KeyResultType`・`KeyEventType` | 型 `KeyEncoding`（`form` と `data`）、`KeyEvent["kind"]` | 上と同じ |
| `KeyHandlerHost.applicationCursorKeys()` | `KeyHandlerHost.encodeKey(event)` を実装する（`(event) => term.encodeKey(event)`） | 上と同じ |
| `KeyHandlerHost.send(data: string)` | `send(data: string \| Uint8Array)` | キーのバイト列は `Uint8Array` で渡ります。`term.input` はどちらも受けます |
| `bracketTextForPaste`・`prepareTextForTerminal` | `term.paste(text)` | 改行の変換と囲みを Rust に移しました |
| `SelectionModel`・`SelectionHost` | `Terminal` の `getSelectionRange`・`getSelection`・`hasSelection`・`selectAll`・`clearSelection`・`copySelection`・`onSelectionChange` | 選択の状態を Rust に移しました。この 7 つの形と挙動は変えていません |
| `Terminal.bracketedPaste` | `term.paste(text)` | 囲むかどうかは端末が決めるので、外から読む必要がありません |
| `Terminal.applicationCursorKeys` | `term.encodeKey(event)` | 形は端末が決めるので、外から読む必要がありません |

端末を持たずにキーや貼り付けのバイト列だけを作る関数は、npm にはありません。要る場合は Rust の `coneko_term::keyboard::encode` と `coneko_term_codec::command::input::paste::write` を使います。

### 足したもの・変えていないもの

- 足したもの: `themePalette`、`keyEventFromDom`、`Terminal.encodeKey`、型 `KeyEvent`・`Key`・`KeypadKey`・`ModifierKey`・`KeyEncoding`・`KeyPlatform`、修飾キーのビットの定数 `KEY_MODIFIER_SHIFT` など 8 つ。
- 変えていないもの: `init`、`version`、`Terminal` のそのほかのメソッドとイベント（`write`・`input`・`onData`・`handleMouse`・`handleWheel`・`getVisibleUrls`・`onUrlClick`・`keyboardFlags` など）、`CanvasRenderer`、`ImageCache`、`KeyHandler`・`CompositionHelper`、`KITTY_*` の定数、型 `BufferPosition`・`SelectionRange`・`SelectionKind`。
- WASM バインディング（`WasmTerminal` など）は、今までどおり npm の公開 API ではありません。

### 例: キー入力を自分で送る

```ts
// v0.2.5
const r = evaluateKeyboardEvent(ev, term.applicationCursorKeys, isMac, macOptionIsMeta, term.keyboardFlags, 1);
if (r.key) term.input(r.key);

// 今
const event = keyEventFromDom(ev, "press", { isMac, macOptionIsMeta });
if (event) {
  const { form, data } = term.encodeKey(event);
  if (form !== "none") term.input(data);
}
```

修飾キーが無いか Shift だけの字は、`form` が `"text"` で `data` にその字が入ります。keydown で送るか、keypress・input に任せるかは呼ぶ側が決めます（`KeyHandler` を使えば、この判断は要りません）。

### 例: 貼り付け

```ts
// v0.2.5
term.input(bracketTextForPaste(prepareTextForTerminal(text), term.bracketedPaste));

// 今
term.paste(text);
```

## Rust の変更

### 廃止したもの

| v0.2.5 | 今 | 理由 |
| --- | --- | --- |
| `coneko_term::parser::{Parser, Perform, Params, …}` | `coneko_term_codec::support::parser::{…}`（`coneko-term-codec` を依存に足す。版は `coneko-term` と同じ） | 再公開だけのモジュールでした。端末本体はこのパーサーを使っていません。名前と振る舞いは同じです |
| `Terminal::take_colors_changed()` | `Terminal::take_color_changes().any()` | 256 色の表とそれ以外を分けて返す新しいメソッドへの、1 行の転送でした |
| `Terminal::application_keypad()` | `Terminal::modes().application_keypad` | 同じ値を読む道が 2 本ありました |
| `terminal::KeyboardFlagStack`・`terminal::DISAMBIGUATE`・`terminal::KEYBOARD_STACK_DEPTH` | いまのフラグは `Terminal::keyboard_flags()`。フラグの値は `coneko_term_codec::command::input::keyboard::DISAMBIGUATE_ESCAPE_CODES` など | 端末の内部の状態の型で、外から操作する入口がありませんでした |

このほかの公開のパスと名前（`coneko_term::{Terminal, Event, version}`、`screen`・`mouse`・`selection`・`graphics`・`terminal` の型と関数）は動かしていません。`selection` の関数（`total_rows`・`line_range`・`word_at`・`char_span`・`text`）と `Pos` も今までどおり使えます。

### 足したもの

| 目的 | API |
| --- | --- |
| キー入力を送る | `keyboard::{KeyEvent, Key, Modifiers, …}`、`Terminal::report_key`（出口に入れる）、`Terminal::encode_key`（バイト列を見てから決める）、`keyboard::encode`（端末を持たずに使う） |
| 貼り付ける | `Terminal::paste` |
| ホイールを送る | `Terminal::report_wheel`、`Terminal::wheel_action`、`mouse::WheelAction`、`MouseButton::is_wheel` |
| 256 色の表を作る・色の変化を分けて知る | `Theme::palette_table`、`Terminal::take_color_changes`、`terminal::ColorChanges` |
| 画面の URL を探す | `urls::{url_at, urls_around, urls_in_rows, FoundUrl, UrlSegment}` |
| 選択の状態を持つ | `selection::{Selection, SelectionKind, CellSide, SelectionRange}`。ビューごとに 1 つ持てます |
| 扱わない要求に既定の返事を送る | `Terminal::decline`、`Event::unhandled_reply`、`Terminal::send_unhandled_reply`、`terminal::UnhandledReply` |

IME で確定した字など、アプリが作ったバイト列は、今までどおり `Terminal::queue_output` で同じ出口に入れます。URL を開く・クリップボードを読むなどの OS の操作と、許すかどうかの判断は、アプリの側に残ります。

## kisui-terminal の移行

kisui-terminal は、GUI が npm のパッケージを、端末のエミュレーターが Rust の crate を使います。移行は [kisui-terminal #724](https://github.com/mm1995tk/kisui-terminal/issues/724) で行います。

### 使っている所の探し方

廃止した名前を使っているかは、kisui-terminal のリポジトリで次を実行すると分かります。何も出なければ、書き換えは要りません。

```sh
# GUI（npm）
grep -rnE "evaluateKeyboardEvent|bracketTextForPaste|prepareTextForTerminal|SelectionModel|SelectionHost|KeyResult|KeyEventType|applicationCursorKeys|bracketedPaste|new Palette\(" --include='*.ts' --include='*.tsx' --include='*.vue' .
# エミュレーター（Rust）
grep -rnE "coneko_term::parser|take_colors_changed|application_keypad\(\)|KeyboardFlagStack|KEYBOARD_STACK_DEPTH|terminal::DISAMBIGUATE" --include='*.rs' .
```

### GUI（npm）

- 出た名前を、上の「npm の変更」の表のとおりに書き換えます。
- `new Palette(` が出た場合は、256 色を渡しているか、`await init()` の後で作っているかを確かめます（「初期化手順」の節）。
- `KeyHandlerHost` を自分で実装している場合は、`applicationCursorKeys()` を消して `encodeKey(event)` を足し、`send` が `Uint8Array` も受けるようにします。

### エミュレーター（Rust）

- `Terminal`（`new`・`write`・`resize`・`serialize`・`take_output`・`take_events`・`modes`）、画面（`Terminal::screen`、`screen::{Screen, Line, Cell, Cursor}`）、`selection` の関数と `Pos` は、書き換えなしで使えます。
- 出た名前を、上の「Rust の変更」の表のとおりに書き換えます。
- `Terminal::serialize` が書き出すバイト列と、それを書き戻した画面は、v0.2.5 と同じです（`crates/coneko-term/tests/public_api_compat.rs` が確かめています）。サーバーと GUI の版が一時的に違っても、画面の再現には影響しません。
- 新しい API（`Selection`・`urls`・`Terminal::paste` など）へ移るかどうかは任意です。

### 公開のタイミングと自動更新の注意

- 次のリリースは破壊的変更を含みます。`release.yml` の入力 `bump` は `minor`（0.3.0）にしてください。`patch`（0.2.6）で出すと、`^0.2.5` や `0.2` と書いている利用側が、`npm update`・`cargo update` や lock ファイルの作り直しで、移行の前に新しい版を取り込みます。
- crates.io と npm には同じ版が同じワークフローで出ますが、ジョブは別なので、載る時刻はずれます。片方のジョブだけが落ちて、もう片方だけが先に出ていることもあります。
- kisui-terminal の依存の自動更新（Dependabot など）は、npm と crates.io で別々の PR になります。GUI とエミュレーターの書き換えはそれぞれの PR に閉じているので、片方ずつでもビルドはできますが、画面の再現と再接続の確認（kisui-terminal #724）は両方をそろえてから行ってください。自動マージを有効にしている場合は、0.3.0 への更新が自動で入らないことを確かめておきます。
- 移行が済むまで v0.2.5 に留める場合は、`package.json` と `Cargo.toml` の版の範囲を `0.2` のままにします。

## v0.3 から v0.4 への移行

v0.4 で変わるのは Rust の crate だけです。npm パッケージ `coneko-term` の API は v0.3 と同じです。

crate `coneko-term-codec`（端末のバイト列と型付きの命令の変換）は `coneko-term` にまとめたので、もう公開しません。crates.io には 0.3.0 のまま残ります。`Cargo.toml` から外し、次の表のとおりに書き換えてください。

`coneko-term` の公開のパスも一部変わりました。各機能（クリップボード・drag and drop・ファイル転送・通知・色・プログラムの状態）は、`screen`・`keyboard`・`mouse`・`graphics` と並ぶそれぞれのモジュールになり、モジュール `terminal` は公開しなくなりました。型は同じで、変わるのはパスだけです。次の表の `coneko_term::` で始まる行がそれです。

| v0.3 | v0.4 |
| --- | --- |
| `coneko_term_codec::support::parser::{Parser, Perform, Params, ParamsIter, MAX_PARAMS, MAX_INTERMEDIATES, DEFAULT_MAX_STRING_LEN}` | 公開しなくなりました。バイト列は `Terminal::write` に渡します。低水準の構文だけが要るときは `vte` などの VT のパーサーの crate を使います |
| `coneko_term_codec::support::base64::{encode, decode, decode_unpadded, decode_chunked, Base64Decoder}` | 公開しなくなりました。`base64` などの Base64 の crate を使ってください（標準の文字の並び。`encode` は詰め物を付けます） |
| `coneko_term_codec::command::input::keyboard::{DISAMBIGUATE_ESCAPE_CODES, REPORT_EVENT_TYPES, REPORT_ALTERNATE_KEYS, REPORT_ALL_KEYS_AS_ESCAPE_CODES, REPORT_ASSOCIATED_TEXT, SetMode}` | `terminal_control_functions::kitty::keyboard::{…}`（依存に `terminal-control-functions` を足す）。`coneko-term-codec` はこの値を再公開していただけです。端末のいまのフラグは `Terminal::keyboard_flags()` で読みます |
| `coneko_term_codec::command::input::paste::write(out, text, bracketed)` | `Terminal::paste(text)`。囲むかどうかは端末が自分のモード（`CSI ? 2004 h`）で決め、バイト列は `Terminal::take_output` の出口に入れます |
| `coneko_term::terminal::{Terminal, Event}` | `coneko_term::{Terminal, Event}`（v0.3 でも使えたパス） |
| `coneko_term::terminal::Modes` | `coneko_term::Modes` |
| `coneko_term::terminal::UnhandledReply` | `coneko_term::UnhandledReply` |
| `coneko_term::terminal::{MouseEncoding, MouseProtocol}` | `coneko_term::mouse::{MouseEncoding, MouseProtocol}`。定義は `terminal_control_functions::xterm` に移り、ここから再公開します（値の種類は同じ）。`#[non_exhaustive]` ではなくなりました |
| `coneko_term::terminal::{ClipboardItem, ClipboardLocation, ClipboardReadError, ClipboardReadRequest, ClipboardWrite, ClipboardWriteError}` | `coneko_term::clipboard::{…}` |
| `coneko_term::terminal::{DndError, DndEvent, DndLocation, DndOperation, DndOperations, DragEntryForm, DragEntryKey, DragImage, DragImageFormat, DragOffer, DropForm, DropRequest}` | `coneko_term::dnd::{…}` |
| `coneko_term::terminal::{FileTransferData, FileTransferError, FileTransferEvent, FileTransferFile, FileTransferListing, FileTransferStart, FileType, FileCompression, FileTransmission}` | `coneko_term::file_transfer::{…}` |
| `coneko_term::terminal::{Notification, Actions, When, NotificationSupport}` | `coneko_term::notification::{…}` |
| `coneko_term::terminal::{Colors, ColorChanges, Rgb, Theme}` | `coneko_term::color::{…}` |
| `coneko_term::terminal::{ProgramStatus, ProgramKind, ProgramState, ProgramStatusChange}` | `coneko_term::shell::{…}` |
| `coneko_term::selection::*` | `coneko_term::screen::selection::*` |
| `coneko_term::urls::*` | `coneko_term::screen::urls::*` |
| `coneko_term::graphics::Placement` | `coneko_term::screen::Placement`（項目は同じ）。`Terminal::placements()` は今までどおり `graphics::PlacedImage` を返し、その `placement` の型がこれ |
| `coneko_term::screen::cell::{Cell, Color, Content, Attrs, AttrFlags, Underline, UnderlineStyle, Align, SizedBlock}` | `coneko_term::screen::{…}`（モジュール `screen::cell` は公開しなくなりました） |
| モジュール `coneko_term::terminal` | 公開しなくなりました。中の公開のものは、上の行のとおりに移っています |

`coneko-term-codec` の型付きの命令の API のうち、ほかのもの（`Command`・`Raw`・`Handler`・`Decoder` と、各機能の命令の型・読み取り（`from_*`）・書き出し（`write_*`））は公開しなくなりました。`coneko-term` の内部の型になり、どの版でも変わることがあります。入口は `coneko_term::Terminal` です。PTY の出力は `Terminal::write` に渡し、入力は `report_key`・`paste`・`report_mouse`・`report_wheel` で渡し、PTY へ送るバイト列は `take_output`、プログラムからの頼みは `take_events` で取り出します。低水準の構文だけが要るときは `vte` などの VT のパーサーの crate を使います。

`coneko-term` v0.3 のほかの公開のパス（`Terminal`・`Event`・`version` と、モジュール `screen`・`mouse`・`keyboard`・`graphics`。ただし上の `graphics::Placement` を除く）は変わりません。PTY とやり取りするバイト列と、`Terminal::serialize` が書くバイト列も変わりません。何を公開しているかは、`crates/coneko-term/src/lib.rs` の `pub mod` と `pub use` の行を見れば分かります。

kisui-terminal は `coneko-term` だけに依存しているので、版を上げ（`coneko-term = "0.4"`）、使っているもののパスを上の表のとおりに直します（たとえば `coneko_term::selection` を `coneko_term::screen::selection` に）。

## v0.4 から v0.5 への移行

v0.5 で変わるのは npm パッケージだけです。ターミナルは `new Terminal(options)` ではなく `createTerminal(options)` で作り、ターミナルから読むものは関数になりました（[ターミナルの作り方](#ターミナルの作り方)）。描画と入力の部品として公開するのはターミナルだけになり、ターミナルを作っている部品（canvas の描画・色の表・画像の入れ物・キーと IME の受け取り）は内部のものになりました。内部のものは、どの版でも変わることがあります。ターミナル・`init`・`version`・`proposeDimensions`・`keyEventFromDom` と、その設定・戻り値・イベントの型だけを使っているなら、変えるところは [ターミナルの作り方](#ターミナルの作り方) のものだけです。

| v0.4 | v0.5 |
| --- | --- |
| `CanvasRenderer`・`RenderSource`・`RenderOptions`・`RenderEnv`・`browserEnv` | `term.open(host)`。ターミナルが canvas を作って描きます |
| `Palette`・`themePalette` | 色は `createTerminal({ ... })` の `theme` に渡します。ターミナルは 256 色の表を Rust の本体から受け取り、OSC 4・OSC 104 にも従います |
| `SCROLLBAR_WIDTH`・`resolveScrollbarWidth` | 設定の `scrollbarWidth`（既定は 14。`scrollback` が 0 なら 0）。`term.fit()` と `term.proposeDimensions()` がその幅を引きます |
| `pixelSnapOffset` | ターミナルが canvas を画面の点の境目に自分でそろえます |
| `ImageCache`・`ImageLimits`・`DEFAULT_IMAGE_LIMITS`・`ImageDecoder`・`ImageSource`・`DrawableImage`・`browserImageDecoder`・`parsePlacements`・`Z_UNDER_BACKGROUND` | ターミナルが画像を読み解いて描きます。上限は [復号後の画素数とメモリ](protocol-support.ja.md#復号後の画素数とメモリ) のとおりで、変えられなくなりました |
| `KeyHandler`・`KeyHandlerHost`・`CompositionHelper`・`CompositionAnchor`・`CompositionViewLike`・`TextareaLike`・`HostMoveWatcher` | `term.open(host)` が要素の中に見えない `textarea` を置き、キー・IME・貼り付けを受けます。キーを自分で送るときは、DOM のイベントを `keyEventFromDom` で `KeyEvent` にし、`term.encodeKey` に渡します（どちらも変わっていません） |

`PLACEMENT_STRIDE` と型 `ImagePlacement` は、`term.readPlacements()` の戻り値を読むために残します。ほかの公開のものと、PTY とやり取りするバイト列は変わりません。

kisui-terminal は、外したもののどれも使っていません。[ターミナルの作り方](#ターミナルの作り方) の変更は要ります。

### ターミナルの作り方

`Terminal` はクラスではなくなりました。ターミナルは `createTerminal(options)` で作ります。返すのは関数を並べたただのオブジェクトで、`Terminal` はそのオブジェクトの型として残るので、`import type { Terminal }` はそのまま使えます。設定（`TerminalOptions`）、メソッドの名前と引数、イベント、PTY とやり取りするバイト列は変わりません。メソッドは `this` を使わないので、取り出して渡しても動きます（たとえば `const { onData } = term; onData(listener)`）。クラスが無いので、`instanceof` では確かめられません。

```js
import { init, createTerminal } from "coneko-term";

await init();
const term = createTerminal({ cols: 80, rows: 24 });
console.log(term.cols(), term.cursor().x);
```

| v0.4 | v0.5 |
| --- | --- |
| `new Terminal(options)` | `createTerminal(options)` |
| `term.cols`・`term.rows`・`term.scrollbackLength` | `term.cols()`・`term.rows()`・`term.scrollbackLength()` |
| `term.cursor`・`term.extraCursors` | `term.cursor()`・`term.extraCursors()` |
| `term.isAlternateScreen`・`term.keyboardFlags`・`term.mouseReporting` | `term.isAlternateScreen()`・`term.keyboardFlags()`・`term.mouseReporting()` |
| `term.programStatus` | `term.programStatus()` |
| `term.dropAccepting`・`term.dropAcceptedMimes`・`term.dropMachineId` | `term.dropAccepting()`・`term.dropAcceptedMimes()`・`term.dropMachineId()` |
| `term.dragOffersEnabled`・`term.dragMachineId` | `term.dragOffersEnabled()`・`term.dragMachineId()` |
| `term.isFocused`・`term.cellSize`・`term.hostElement` | `term.isFocused()`・`term.cellSize()`・`term.hostElement()` |
| `term.viewportOffset`・`term.viewportY`・`term.isAtBottom` | `term.viewportOffset()`・`term.viewportY()`・`term.isAtBottom()` |
| `term.pointerShape`・`term.hoveringUrl` | `term.pointerShape()`・`term.hoveringUrl()` |
| `term.underlineUrls`（読む） | `term.underlineUrls()` |
| `term.underlineUrls = on` | `term.setUnderlineUrls(on)` |

`term.options` はプロパティのままです。ほかのメンバーは、名前も引数も変わりません。

## v0.5 から v0.6 への移行

v0.6 で変わるのは、npm パッケージの読み出しの一部と、Rust の crate のメソッド 1 つと構造体 1 つ（下の [Rust の crate](#rust-の-crate)）、不具合を直したことによる動き（下の [動きの変わるもの](#動きの変わるもの)）です。ターミナルの描画だけが読むメンバーを、ターミナルから外しました。描画はパッケージの中でそれを読むので、代わりのものはありません。

| `Terminal` から外したもの | 何に使っていたか |
| --- | --- |
| `readViewportRow(y)` | 表示位置を考えた、見えている行のセル |
| `selectionSpan(y)`・`urlSpans(y)` | 選択と、マウスを乗せている URL の、塗る列 |
| `readExtraCursors()`・`readExtraCursorColors()` | 本体が渡す形のままの、追加のカーソル |
| `imageSerials()`・`imageInfo(id)`・`imageData(id)` | 描画が読み解く画像 |
| `animationInfo(id)`・`animationStep(id)`・`frameOp(id, index)`・`frameOpData(id, index)` | 描画が作るアニメーションのコマ |

描かずに画面を読むときは、`term.takeDirtyRows()`・`term.readRow(y)`・`term.readScrollbackRow(i)`・`term.getRowText(y)`・`term.readPlacements()` を使います（どれも今までどおり使えます）。追加のカーソルは `term.extraCursors()`（主のカーソルに従う形は、いまの主の形にしてあります）、選択と URL は `term.getSelectionRange()` と `term.getVisibleUrls()` で読めます。

`SizedInfo`（OSC 66 で大きさを決めた字について `row.sized(i)` が返すもの）は、寄せ方を数でなく語で返します。

| フィールド | 前 | いま |
| --- | --- | --- |
| `vertical` | `0`・`1`・`2` | `"top"`・`"bottom"`・`"center"` |
| `horizontal` | `0`・`1`・`2` | `"left"`・`"right"`・`"center"` |

kisui-terminal は、外したもののどれも使っておらず、`SizedInfo` も読みません。

### Rust の crate

`Screen::backspace()` を消しました。crate の中で使っているところはありませんでした。BS（`\x08`）のカーソルの移動はターミナルが自分でしていて、その移動は逆方向の折り返し（モード 45）にも従います（`backspace()` は従いませんでした）。

| v0.5 | v0.6 |
| --- | --- |
| `term.screen_mut().backspace()` | ターミナルと同じに動かすなら `term.write(b"\x08")`、1 列だけ左へ動かして左端で止めるなら、カーソルの `x`・`y` で `screen.set_cursor(x.saturating_sub(1), y)` |

kisui-terminal は `backspace()` を使っていません。

`screen::Placement` に非公開のフィールドを足しました。フィールドを読むコードはそのままで構いません。`Placement { … }` と全部のフィールドを並べて値を作るコードと、`..` を付けずに全部のフィールドを取り出すコードは、コンパイルできなくなります。配置は `Terminal::placements()` から受け取ってください。

### 動きの変わるもの

直すことがあるのは、次の 3 つのどれかに当たるときだけです。

- **`term.handleMouse()` を自分で呼んでいる**: `up` のイベントに、離したボタンを `button` で渡してください（DOM の `MouseEvent.button` のまま）。前は `up` の `button` を読まず、どのボタンを離しても、押していたボタンを離したことにしていました。いまは、押したボタンごとに押した・離したを PTY へ報告し、押していないボタンの `up` は無視します。選択のドラッグの途中で右ボタンを押して離しても、選択は続きます。`open()` で置いたターミナルは、何もしなくて構いません。
- **`term.input()`・`term.paste()`・`term.reset()` などの呼び出しを `try` で囲んで、`onData` などの聞き手の例外を捕まえている**: 聞き手の例外は、呼んだ所へは届かず、後から捕まえられていない例外として報告されます（ブラウザーでは `window` の `error` イベント）。1 つの聞き手が例外を投げても、残りの聞き手とイベントと返事は届きます。例外は聞き手の中で捕まえてください。
- **画像を自分で描いている**: `c`（列の数）か `r`（行の数）の片方だけを書いて置いた画像の配置に、縦横比を保った大きさが画素で付くようになりました（Rust は `placement.dest_size`、npm は `term.readPlacements()` の 1 件 16 個の数のうち、0 から数えて 14・15 番目）。前は `None`（npm は 0）で、`cols` x `rows` のセルいっぱいに引き伸ばすと、縦横比が崩れました。セルの大きさを変えると、この大きさも変わります。npm の描画は、この大きさで描きます。

次のものは、プログラムから見た動きを kitty・xterm に合わせた変更です。アプリのコードを直す必要はありません。

- kitty keyboard protocol のフラグ 1（disambiguate）だけのときも、テンキーの Enter・矢印・Home・End・Page Up・Page Down・Insert・Delete・真ん中のキーと、Ctrl・Alt などを押したときのテンキーの数字と記号を、本体側とは別のキーとして送ります（テンキーの Enter は `\r` ではなく `CSI 57414 u`）。F13 以降・Print Screen・Pause・メニューのキーも送ります。前は、フラグ 8 があるときだけでした。kitty と同じです。
- フラグ 8 のとき、デッドキー（アクセント記号のキー）と組み合わせた字を送ります（`á` は `CSI 225 u`）。前は、何も送りませんでした。
- 画像を分割して送っている途中に来た削除（`a=d`）は、途中の送信を捨てて、削除をします。配置（`a=p`）とアニメーションの命令は、送信を続けたまま実行します。前は、どちらも画像のデータの続きとして読んでいました。断られた分割送信の後に来た新しい画像も、受け取ります。
- 大文字の削除（`d=A` など）は、仮の配置（`U=1`）が残っている画像を捨てません。配置の番号を指した `d=I`・`d=N` は、その番号の配置が無ければ、画像を捨てません。
- DECSC（`ESC 7`）で保存する文字集合は、主画面と代替画面で別々です。
- スクロールバックが上限まで埋まった後も、さかのぼって見ている間は、新しい出力が来ても同じ行を見続けます。
- `term.reset()` は、プログラムが変えた色をテーマの色にすぐ戻します。前は、次の書き込みまで残りました。聞き手の中で `reset()` を呼んだとき、書いている途中だったデータの `done` は呼びません。

## v0.6 から v0.7 への移行

v0.7 は、不具合を直しただけです。型が変わるのは、OSC 72 のドロップの頼み（`DropRequest`）、ドラッグを始める側（`drag_*`、`DragOffer`、`UnhandledReply::DragStart`）、画像（`Image`）、`terminal-control-functions` の `ControlSequence` だけです。直すことがあるのは、次のどれかに当たるときだけです。

- **OSC 72 のドロップの頼みに答えている**（Rust の `Terminal::drop_data_reply()`・`drop_error_reply()`、npm の `replyDropData()`・`replyDropError()`）: 答えは、1 つの頼みに 1 度だけ送ります。終わったドロップの頼みへの答えと、答え終わった頼みへの 2 度目の答えは、送りません。
  - `DropRequest` に、どのドロップの頼みかを表す番号 `drop` を足しました。遅れた答えを、次のドロップの同じ頼みへの答えと取り違えないためです。受け取った頼みをそのまま渡していれば、答えるところは変えなくて済みます。頼みを自分で組み立てているなら、受け取った `drop` を入れてください。
  - npm では、項目が 1 つ増えるだけです。頼みの中身を読むコードは変わりません。
  - Rust では、`DropRequest` が構造体になり、頼まれたものは `kind`（`DropRequestKind`）に入ります。`match request { DropRequest::Data { index } => … }` は、`match request.kind { DropRequestKind::Data { index } => … }` に直してください。
  - ディレクトリの handle は、2 から 2147483647 までの数にしてください。大きすぎる handle はプログラムが頼みに書けないので、0 や 1 と同じく、`EIO` で答えます。
- **OSC 72 のドラッグを始めている**（`dragStart` のイベントに答えている）: ドラッグに番号 `drag` を付けました。終わったドラッグへの遅れた知らせを、次のドラッグのものと取り違えないためです。番号がいまのドラッグのものでなければ、何も送らず、偽を返します。
  - npm では、`dragStart` のイベントに `drag` が増え、`dragStarted()`・`dragError()`・`dragAccepted()`・`dragAction()`・`dragDropped()`・`dragFinished()`・`requestDragData()`・`requestDragEntry()` の最後の引数に渡せます（`dragFinished(false, drag)` など）。省くと、今までどおり、いまのドラッグの知らせになります。
  - Rust では、`drag_started()` から `drag_entry_request()` までの 8 つのメソッドの最初の引数に、`DragOffer` の `drag` を渡してください（`drag_finished(drag, false)` など）。いまのドラッグの番号は、足した `Terminal::current_drag()` でも読めます。`UnhandledReply::DragStart` は、`UnhandledReply::DragStart { drag }` になります。
- **OSC 72 のドロップを、空白か制御文字を含む MIME の種類で渡している**（Rust の `Terminal::drop_move()`・`drop_drop()`、npm の `dropMove()`・`dropDrop()`）: 空白を含む種類も、制御文字を含む種類と同じく、プログラムに伝えません（`text/plain; charset=utf-8` は、空白を取って渡してください）。頼みの `index` は、いつも、渡した一覧の中の番号になりました。前は、伝えなかった種類を除いて数えていました。
- **OSC 5522 のクリップボードの頼みに答えている**（Rust の `Terminal::clipboard_write_reply()`・`clipboard_read_reply_types()`・`clipboard_read_reply_data()`・`clipboard_read_reply_error()`、npm の `replyClipboardWrite()`・`replyClipboardReadTypes()`・`replyClipboardReadData()`・`replyClipboardReadError()`）: 答えは、OSC 52 の読み取りと同じく、1 つの頼みに 1 度だけ送ります。頼まれていない `id`、答え終わった頼み、リセット（RIS）の前の頼みへの答えは、送りません。答えていない読み取りが 64 個あるときに来た読み取りは、イベントにせず、`EBUSY` を返します。読ませないときも、必ず答えてください。
- **OSC 5113 のファイル転送に答えている**（Rust の `Terminal::file_transfer_*()`、npm の `replyFileTransferOk()` など）: 答えは、開いているセッションのものだけを送ります。始まっていない `id`、リセット（RIS や `reset()`）の前のセッション、取り消しに答え終わったセッションの答えは、送りません。`finish` のあとの答えは、今までどおり送ります。`register_osc(5113)` で命令を自分で読んでいるときは、セッションが開かないので、これらのメソッドは何も送りません。
- **画像を自分で描いている**（Rust）: 描くたびに `Terminal::placements()` を呼んでいるなら、足した `Terminal::visible_placements(offset)` に替えてください。いま見えている範囲の配置だけを返します。同じ ID で送り直された画像を読み解く間も前の画像を見せたいときは、`Image` に足した `first_serial` を見てください。送り直しても変わらず、消してから送ると変わります。`Image` を自分で組み立てているなら、この項目を足してください。
- **`Screen::scrollback_trimmed()` を読んでいる**: 代替画面と、スクロールバックを 0 行にした主画面では、行送りで画面の上端から出た行を数えます。前は、いつも 0 でした。スクロールバックのある主画面では変わりません。
- **`Terminal::write_budgeted()` を使っている**（Rust）: アプリが答える要求（クリップボードの読み取りや、通知の `p=?` など）が来たら、`budget` が残っていても、そこで戻ります。返った数だけ進めて呼び直していれば、変えるところはありません。呼び出しのたびに `take_events()` で取り出して答えると、答えが、続く DA1 などへの返事より先に並びます。`write()` は、前と同じく全部を処理してから戻ります。
- **カーソルの点滅の設定を `Terminal::screen_mut()` の `cursor_blinking` に書いている**（Rust）: `Screen::set_default_cursor_blinking(blinking)` に替えてください。`cursor_blinking` は今の点滅を変えるだけで、プログラムがカーソルを既定に戻す（`CSI 0 SP q`・DECSTR・RIS）と消えます。
- **crate `terminal-control-functions` の `ecma48::ControlSequence`・`dec::ControlSequence` を、全部の variant を並べて `match` している**: 下の 8 つのシーケンスの variant を足したので、その腕を足してください。

次のものは、直した動きです。アプリのコードを直す必要はありません。

- 折り返した行の続きを消したり、間に行が入ったりしたら、行のつながりを切ります。シェルで長いコマンドを短いものに替えて実行したとき、コマンドと出力が、コピーした字の中や、幅を広げた画面で 1 行につながることがなくなります。
- 全角の字が行末に入りきらずに折り返した行をコピーしても、空白が入りません。ダブルクリックの単語も、そこで切れません。
- プログラムがターミナルを初期状態に戻したら（RIS）、選択を消します。`Selection::sync()` を呼んでいる Rust のアプリも同じです。
- 代替画面と、スクロールバックを 0 行にした主画面でも、選択は、行送りで動いた字についていき、画面から出たら消えます。
- 書き出した画面（`Terminal::serialize()`）を戻したあとに幅を変えても、プロンプトは二重に残りません。
- 2 MiB を超える OSC は、途中までを読まずに、全部捨てます。長い OSC 52 のコピーが、途中で切れてクリップボードに入ることがなくなります。
- macOS で、変換した字を確定したあとに Cmd を押したキーを使っても、次に確定した字を正しく送ります。
- AltGr だけを押して離したあとの、矢印・Esc・Tab などを送ります。
- 全角の字の右半分にあるブロックのカーソルを、字の全体に塗ります。
- 字の幅が後から広がったときと、全角の字が折り返したときに、OSC 66 の大きな字が一部だけ残ったり、消えたりしません。
- OSC 99 の通知は、最後の塊がアイコンでも出します。
- `term.write()` は、Node の `Buffer` もコピーします。
- 同じ ID で送り直された画像は、新しい画像を読み解き終えるまで、前の画像を見せます。画像を続けて送り直しても、間で消えてちらつきません。
- Shadow DOM の中で開いたターミナルでも、選択した字をコピーできます。macOS の入力の表示（あ / A）の位置も、端末の動きに合わせて直します。
- Firefox で dead key を使って字を打ったあとと、dead key や修飾キーを押したままほかの窓へ移って戻ったあとの、最初のキーを送ります。戻ったあとに絵文字の一覧などから入れた字も送ります。
- 聞き手の中で答えたものと、聞き手がいないときの既定の答えは、同じ `term.write()` の中で後ろにある DA1 などへの返事より先に `onData` に出ます。OSC 99 に対応しているかを、DA1 と組み合わせて確かめるプログラムが、正しく判断できます。
- xterm.js 6.0.0 が対応していて読み捨てていた 8 つのシーケンスに対応しました: DECSTR（`CSI ! p`）、DECSCA（`CSI Ps " q`）と DECSED（`CSI ? Ps J`）・DECSEL（`CSI ? Ps K`）、SL（`CSI Ps SP @`）・SR（`CSI Ps SP A`）、DECIC（`CSI Ps ' }`）・DECDC（`CSI Ps ' ~`）。DECSTR が何を戻すかは[プロトコルの対応状況](protocol-support.ja.md)にあります。Rust では、DECSCA で守った文字の `Attrs::flags` に `AttrFlags::PROTECTED` が立ちます（見た目は変わりません）。
- `CSI 0 SP q`（と `CSI SP q`）・DECSTR・RIS・`reset()` は、カーソルの点滅を、アプリの決めた既定（npm は `cursorBlink`、Rust は `Screen::set_default_cursor_blinking`）に戻します。決めていなければ点滅しません。前は、`CSI 0 SP q` はいつも点滅させ、RIS と `reset()` はいつも点滅をやめていました。
- 改行の無い出力のすぐ右にプロンプトが出ているとき、幅を変えると、プロンプトは次の行へ分かれます。シェルがプロンプトを描き直しても、出力は消えません。プロンプトの印を描き直しのたびに送らないシェルでも、前のコマンドの出力は、新しい幅に組み直します。
- 画面の下に動かない行を残して行が送られたとき（`apt` の進み具合の行など）も、選択は、動いた字と動かない行のそれぞれに付いたままになります。スクロールバックの行を画面に戻したとき（kitty の unscrolling）、動かない行があれば、選択を消します。
- タブや字の消去で空けた行の右端の空白は、次の行の頭が全角の字でも、コピーと幅の変更で消えません。
- 右端まで書いたあとのタブは何もせず、次の字は次の行に出ます（xterm と同じ）。
- 代替画面の列の数を変えると、カーソルと、保存したカーソル（DECSC）の折り返し待ちが解けます。
- 書き出した画面（`Terminal::serialize()`）は、折り返した行の背景色、scrollback と画面をまたぐ行のつながり、OSC 66 の字のあとの折り返し待ち、代替画面のキーボードのフラグ、末尾が ZWJ の字も、元どおりに戻します。戻したあとの REP（`CSI n b`）も、元と同じ字を繰り返します。
- 行の右端までちょうど書いたあとの、右を消す命令（EL・DECSEL の 0、ED・DECSED の 0）は、最後の字を消しません（xterm.js・kitty と同じ）。`grep --color` の結果で、右端の字が欠けることがなくなります。ED・DECSED の 0 は、下の行を今までどおり消します。
- 挿入モード（IRM）で、前の字に付く字（結合文字、ZWJ でつなぐ絵文字、異体字選択子）を書いても、余計な空きができません。前の字が 2 セルに広がるときは、右の字を 1 つ押し出します。行末で折り返した先の行でも、そこにある字を上書きせず、押し出します。
- OSC 99 の通知は、塊ごとの `e`（base64 か）に従って読みます。そのままの字の塊と base64 の塊を混ぜた通知が、読めないまま消えたり、base64 のまま出たりしません。
- OSC 72 で、ドラッグが窓の上にあるままプログラムがドロップを受け付け直したら（`t=a`）、次の移動で MIME の種類の一覧を送り直します。
- 変換の途中でほかの窓や要素へ移っても、ブラウザーが確定した字を送ります。フォーカスを失った報告（`CSI O`）は、その字のあとに送ります。変換の途中や確定の直後に `term.paste()` を呼んでも、その字を失いません。
- dead key のすぐあとに Enter・Esc・Backspace・Ctrl+C を押すと、dead key だけの字と、そのキーを、この順に送ります（Windows の US-International 配列など）。Tab・矢印などのキーも送ります。
- macOS の Firefox で dead key を使っても、組み合わせた字（Option+E → E の `é`）を 1 回だけ送ります。前は、`´é` を送っていました。
- WebKit で、変換の途中に Cmd+Tab で離れて戻っても、同じ字を 2 回送りません。変換の途中で Cmd だけを押しても、変換は続きます。
- 行の高さからはみ出す字（絵文字や、結合文字を重ねた字）は、行の中だけに描きます。その行を消したあと、上下の行に字の一部が残りません。
- `term.focus()` と、端末を押したときのフォーカスは、カーソルが表示範囲の外にあっても、ページをスクロールしません。
- ピクセル単位のマウスの報告（1016）は、列と行と同じく、右と下も画面の最後のピクセルに寄せます。`term.handleMouse()`・`term.handleWheel()` に渡した `x`・`y` も、`term.open()` をしていれば同じです。
- OSC 66 の長い字がある行でも、画面が途中まで描かれたままになりません。
- npm の `scrollback` に `Infinity` や大きな数を渡すと、メモリの許すかぎり残します。負の数や `NaN` は、既定の 1000 行にします（`scrollbarWidth` と同じ）。前は、どれもスクロールバックが 0 行になりました。0 行にするには、`0` を渡してください。Rust でも、`Screen::with_scrollback()` に `usize::MAX` を渡せます。

## v0.7 から v0.8 への移行

v0.8 は、プログラムとやり取りするバイト列を、仕様と kitty の動きに合わせました。規格の値の crate は、名前を `terminal-control-functions` から `terminal-specs` に変えました。直すことがあるのは、次のどれかに当たるときだけです。

### キー

- **Ctrl+Shift+C でコピー、Ctrl+Shift+V で貼り付けなど、Ctrl+Shift+英字や Super+字のキーをアプリで使っている**（npm）: `attachCustomKeyEventHandler` で先に処理し、`false` を返してください。これらのキーは、プログラムが kitty keyboard protocol を有効にしていなくても `CSI u` の形で送り、ブラウザーの既定の動きを止めます。前は、何も送りませんでした。Rust のアプリも、自分で使うキーは `encode_key`・`report_key` を呼ぶ前に処理してください。
- **Menu キーで右クリックのメニューを開いている**（npm）: `attachCustomKeyEventHandler` で `ContextMenu` のキーに `false` を返してください。Menu キーは `CSI 29~` で送ります。前は、何も送りませんでした。
- **修飾キー付きのキーのバイト列を、自分で読んでいる・テストで比べている**: 次のように変わりました。

| キー（kitty keyboard protocol のフラグが無いとき） | v0.7 | v0.8 |
| --- | --- | --- |
| 修飾キー付きの F3（Shift+F3） | `CSI 1;2R` | `CSI 13;2~` |
| Alt か Super だけを付けた Page Up・Page Down・Insert（Alt+Page Up） | `CSI 5~` | `CSI 5;3~` |
| Alt+Tab・Alt+Shift+Tab | `\t`・`CSI Z` | `ESC \t`・`ESC CSI Z` |
| Num Lock が切れているときのテンキーの 5 | 送らない | `CSI E`（DECCKM では `SS3 E`） |
| Ctrl・Alt などを付けたテンキーの数字と記号 | 送らない | 本体側の同じ字のキーと同じ |
| Hyper・Meta を付けた矢印・Home・F1 など | Hyper・Meta を落とす | 修飾キーの値に 16・32 を足す |
| ドイツ語配列の Alt+ü | `ESC ü` | `ESC [`（US 配列で同じ位置の字） |
| フランス語配列の Alt+& | `ESC 1` | `ESC &` |

- **`KeyEvent` を自分で組み立てている**: Caps Lock・Num Lock を押した状態なら、`modifiers` に入れてください。kitty keyboard protocol のフラグ 8 ならどのキーでも、フラグ 1 なら字を作らないキーでだけ報告します（Num Lock が入っているときの ↑ は、フラグ 1 で `CSI 1;129A`）。npm の `keyEventFromDom()` は、自分で読みます。
- **npm の型 `Key` を、全部の `type` を並べて `switch` している**: 足した `media`（再生・音量など 13 個のメディアキー）の分を足してください。Rust では `Key::Media(MediaKey)` です。フラグ 1 か 8 のときだけ送ります。

kitty とわざと違えているキーは、[プロトコルの対応状況と制限](protocol-support.ja.md#kitty-と違うまま残しているキー)にあります。

### 画像

- **画像を自分で描いている**（Rust）: 配置の列は、`placed.placement.col` ではなく、`PlacedImage` に足した `placed.col` を読んでください。ほかの配置を基準に置いた画像では `placement.col` はいつも 0 で、`placed.col` は画面の左の外（負の数）にもなります。
- **アニメーションのコマを自分で作っている**: `FrameOp` に `Delete { target }` を足しました。`target` のコマを消し、後ろのコマの番号を 1 つずつ減らしてください。WASM の `frame_op()` を直に読んでいるなら、`[2, コマの番号]` です。

### 通知・クリップボード・ファイル転送・ドロップ

- **OSC 72 のドロップの頼みに、エラーで答えている**（Rust の `drop_error_reply()`、npm の `replyDropError()`）: ドロップは、そこで終わります。`DropFinished`（`operation` は `None`、npm では `null`）が来たら、OS に取り消しを伝えてください。答えを待っていたほかの頼みには、もう答えられません。
- **OSC 72 のドラッグのディレクトリを扱っている**（Rust）: プログラムが決めるディレクトリの番号は負にもなるので、`DragEntryForm::Directory` と `DragEntryKey::parent` を `i64` にしました。`from_code` の引数も `i64` です。`DragEntryForm::from_code` は、`Option` ではなく値を返します。npm の型は変わりません。
- **OSC 5522 の読み取りに答えている**: 種類の一覧が空の頼みも届きます（Rust は `ClipboardReadRequest::Mimes` の空の一覧、npm は空の `mimes`）。答えないと、頼みが残り続けます。
- **OSC 5113 のファイル転送に答えている**: `id` か `file_id` が空か、使えない字を含むときは、何も送りません。イベントで受け取った値をそのまま渡していれば、直すところはありません。
- **OSC 99 の通知を出している**: 題名の無い通知は、本文を題名に入れて渡します。題名が空のときに代わりの題名を付ける処理は、要らなくなりました。

### crate `terminal-control-functions`（今は `terminal-specs`）

`Cargo.toml` の名前を `terminal-specs` に、`use terminal_control_functions::…` を `use terminal_specs::spec::…` に直してください。古い名前の crate は、もう新しい版を出しません。

| v0.7（`terminal_control_functions::`） | v0.8（`terminal_specs::`） |
| --- | --- |
| `ecma48`・`dec`・`xterm`・`kitty` など | `spec::ecma48`・`spec::dec`・`spec::xterm`・`spec::kitty` など |
| `charset::Charset94` | ASCII とイギリスの版は `registry` と `spec::iso646`、DEC の線画は `spec::dec::SPECIAL_GRAPHICS` |
| `ecma35::GraphicSet::designator_94`・`from_designator_94` | `spec::ecma35::Designator94` |
| `kitty::keyboard::FunctionalKey::KeypadBegin` | `spec::kitty::keyboard::LegacyFinalKey::KeypadBegin` |

`xterm::CursorKey`・`xterm::TildeKey`・`xterm::Report`・`kitty::keyboard::FunctionalKey` に variant を足したので、全部を並べて `match` しているなら、その腕を足してください。

### 動きの変わるもの

次のものは、プログラムから見た動きを仕様と kitty に合わせた変更です。アプリのコードを直す必要はありません。

- 画像を、ほかの配置を基準に置けます（`P=`・`Q=`・`H=`・`V=`）。ID の範囲で画像を消すこと（`d=r`・`d=R`）、アニメーションのコマを消すこと（`d=f`・`d=F`）、機能の問い合わせ（`a=q` の `e=`）にも対応しました。
- 数として読めない ID や、削除（`a=d`）の数として読めない値は、`EINVAL` で断ります。前は、書いていないのと同じに扱い、違う画像を消すことがありました。幅か高さが 0 の PNG も断ります。
- 色の名前は、X11 の 753 個を全部読みます。`oklch()`・`lab()` と、前後の空白、`#` からの注釈も読みます。
- `:` で区切った値は、数だけを取る CSI では `;` で区切った値と同じに数えます。`4:n` の下線の種類は、5 を超えたら破線にします。
- OSC の番号は、先頭に 0 が付いていても読みます（`OSC 02 ; 題名` は `OSC 2` と同じ）。
- OSC 66 の範囲の外の値は、範囲に収めます。前は、字ごと捨てていました。
- OSC 5522・5113・72・99 の値は、kitty と同じ範囲で受けます（知らないクリップボードの場所は主のクリップボード、`id` の使えない字は取り除く、など）。
- OSC 72 のドラッグで、申し出た種類の数の外の番号が来たら、ドラッグを終わらせて `DragCanceled` を出します。ドロップの前のデータの頼みは `EPERM`、知らないディレクトリの番号は `EINVAL` で断ります。
- プログラムの状態の報告（OSC 7501）に UTF-8 でない項目があっても、捨てるのはその項目だけです。

## v0.8 から次の版への移行

npm のパッケージでは、直すところはありません。Rust で `Terminal::screen_mut()` を使っているときだけ、直すところがあります。

### Rust の crate

`Terminal::screen_mut()` を消しました。画面だけを直に変えると、端末が画面のほかに覚えているもの（REP が繰り返す直前の字など）と食い違うためです。画面を読む `Terminal::screen()` と、`Screen` を単体で使うときのメソッドは変わりません。

| v0.8 | 次の版 |
| --- | --- |
| `term.screen_mut().take_dirty_rows()` | `term.take_dirty_rows()` |
| `term.screen_mut().set_default_cursor_blinking(blinking)` | `term.set_default_cursor_blinking(blinking)` |
| `term.screen_mut().resize(rows, cols)` | `term.resize(rows, cols)` |
| `term.screen_mut()` のほかのメソッドで、字を書く・カーソルを動かす・消す | 同じことをする命令を `term.write()` に渡す（字は `term.write("字".as_bytes())`、カーソルの移動は `CSI 行 ; 列 H`） |

kisui-terminal は `screen_mut()` を使っていません。

### 動きの変わるところ

- 肌の色つきの絵文字（👍🏽）と国旗（🇯🇵）は、1 つの字として 2 セルに置きます。前は、肌の色が別の四角の絵文字（2 セル）に、国旗が 1 セルの字 2 つに分かれていました。肌の色つきの絵文字が使うセルは、4 つ（1 セルの絵文字では 3 つ）から 2 つに減ります。
