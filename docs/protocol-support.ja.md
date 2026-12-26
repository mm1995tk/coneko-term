# プロトコルの対応状況と制限

[README](../README.ja.md) · [English](protocol-support.md)

この一覧は `main` ブランチの内容です。JavaScript の使い方は[ブラウザー API](browser.ja.md)、画面の保存と処理量の制御は[アーキテクチャ](architecture.ja.md)を参照してください。

| 目的 | coneko-term の担当 | アプリの担当 |
| --- | --- | --- |
| コマンドの実行 | バイト列を解釈して画面を更新し、入力や返答を渡す。 | プログラムを起動し、PTY をつなぐ。 |
| 画像とアニメーションの表示 | 配置を記録し、ブラウザーで画像を復号してフレームを描く。 | 描画環境を用意し、必要に応じてリソース上限を設定する。 |
| OS との連携 | 要求を読み取り、応答をバイト列にする。 | 許可を判断し、ファイル、クリップボード、ドラッグとドロップ、通知を扱う。 |
| プログラムの状態表示 | シェルから受け取った記録を管理する。 | どの記録をどう表示するかを決める。 |

## 入力と画面

### キーボードのフラグ

kitty keyboard protocol は一部できています。モードのフラグ（`CSI > u`、`CSI < u`、`CSI = u`、`CSI ? u`）と、エンコードのフラグ 5 つ（1 disambiguate escape codes、2 report event types、4 report alternate keys、8 report all keys as escape codes、16 report associated text）までできています。

Caps Lock・Num Lock の状態は、仕様のとおりに報告します。フラグ 8 ならどのキーでも、フラグ 1 なら字を作らないキーでだけ報告します。

まだなのは、Hyper と Meta、メディアキーです。

### 追加カーソル

kitty の multiple cursors protocol（`CSI > ... SP q`）に対応しています。追加のカーソルを足す・消す・問い合わせることができ（位置は 1 つずつ、四角、主のカーソルの位置で指定）、形（ブロック・縦棒・下線・主のカーソルに従う）と、追加のカーソルが共有する色の組（カーソルの色と字の色。`CSI > 30`、`CSI > 40`）も決められ、Canvas の描画が描きます。追加のカーソルは主のカーソルとは別に画面のモデルが持ちます（`Screen::extra_cursors`、`Terminal.extraCursors()`）。

`CSI 2 J`、`CSI 3 J`、`CSI 22 J`、RIS、主画面と代替画面の切り替えで消え、スクロールでは動きません。大きさが変わると、新しい画面の外に出たものを捨てます。追加のカーソルは 1024 個までで、それより多くは置きません。点滅は主のカーソルと同じで、主のカーソルが見えなくても出ます。

### ポインターの形 · OSC 22

kitty の mouse pointer shapes（OSC 22）に対応しています。設定・積む・降ろす・問い合わせ（`?`。`__current__`・`__default__`・`__grabbed__` を含む）を仕様どおりに扱い、主画面と代替画面で別々の積み重ねを持ちます。形の名前は CSS の `cursor` の値です。

`Terminal.pointerShape()` が今の形を返し、`open` で作った要素の `cursor` にも反映します。マウスの報告が有効でも無効でも効きます。まだ扱わないもの: xterm の古い形の名前（別名）。

### スクロールバックから行を戻す

kitty の unscrolling（`CSI n + T`）に対応しています。画面を n 行下へずらし、上にできた空きにスクロールバックの最後の行を属性ごと戻します。スクロールバックに無い分は空の行です。

スクロールバックの無い代替画面では `CSI n T` と同じです。スクロール領域があるときは領域の中で動き、行は主画面のスクロールバックから戻ります。

### 文字サイズ · OSC 66

kitty の text sizing protocol（OSC 66）に対応しています。`s`・`w`・`n`/`d`・`v`/`h` を読み、複数のセルにまたがる字（幅 `w * s`、高さ `s`。カーソルの位置から右と下へ広がる）を画面のモデルに持ち、Canvas に大きさと寄せ方のとおり描きます。字の一部を上書き・消去すると、仕様のとおり字全体が消えます。

範囲外の値、4096 バイトを超える字、制御文字を含む字は、シーケンス全体を捨てます。列の数が変わると、この字はふつうの大きさの字に戻ります。

TypeScript へ渡すセルは 1 つ 7 個の値になり（`CELL_STRIDE`）、増えた 1 つがこの字のセルの印です（`RowView.sized`）。置いたあとの字に結合文字を足すことはまだで、捨てます。

### 矩形範囲の文字属性

kitty の矩形への属性の指定（DECCARA・DECRARA）に対応しています。`CSI Pt;Pl;Pb;Pr;Ps$ r` で属性を付け、`CSI Pt;Pl;Pb;Pr;Ps$ t` で反転します。kitty の拡張のとおり、DECCARA には SGR の全部（256 色・RGB の色、下線の形と色を含む）を指定できます。DECRARA は太字・薄字・斜体・下線・点滅・反転・不可視・取り消し線を反転し、色は反転しません（`0` と省略は DEC の決まりの太字・下線・点滅・反転）。

DECSACE（`CSI Ps * x`）で範囲を選びます。`2` が矩形、`0`・`1` と省略が行の流れに沿った範囲（既定）です。原点モード（DECOM）ではスクロール範囲の左上から数え、範囲の外に出る下端は範囲の最後の行に収めます。左右の余白（DECLRMM）にはまだ対応していません。

### 色 · OSC 21 と xterm

kitty の color control（OSC 21）に対応しています。仕様のキー（`foreground`・`background`・`selection_background`・`selection_foreground`・`cursor`・`cursor_text`・`visual_bell`・`transparent_background_color1` から `7`・色の表の 0 から 255）すべてについて、読む（`key=?`）・書く（`key=色`）・動的にする（`key=`）・既定に戻す（キーだけ）ができ、答えは仕様の形です（`rgb:rr/gg/bb`。決まっていない色は空、知らないキーは `unknown=` と = なしの base64）。

色の書き方は `rgb:`・`#`・`rgbi:`・名前で、`@` の後ろの不透明度は読んで捨て、名前は X11 の色の一部（red・green・blue など少数）だけ知っています。読めない値は捨てます。OSC 4・10・11・12 でも色を書けるようになり（戻すのは OSC 104・110・111・112）、OSC 21 と同じ色の表を使うので、どちらで書いてもどちらからも読めます。

描画は、変わった文字・背景・カーソルの色、カーソルの下の字の色、選択範囲の背景、色の表に効き、`Terminal` は `write` のたびに変化を確かめます。コアは `Terminal::colors` で渡します。描かないもの: `selection_foreground`・`visual_bell`・透明な背景色（持っていて読めます）。選択範囲の背景は、字が見えるように `theme.selectionBackground` と同じ透明度で描きます（OSC 21 で決めた色は `4d`）。

### 色のスタック

色の積み重ねにも対応しています。`CSI # P`（XTPUSHCOLORS）・`CSI # Q`（XTPOPCOLORS）・`CSI # R`（XTREPORTCOLORS。`CSI Pi ; Pn # Q` で答える）で 10 段、OSC 30001 と OSC 30101 もあります。RIS で色をテーマに戻し、積み重ねを空にします。

### 消去から守る文字 · DECSCA

DECSCA（`CSI 1 " q`）のあとに書いた文字は、DECSED（`CSI ? Ps J`）と DECSEL（`CSI ? Ps K`）では消えません。`CSI 0 " q`・`CSI 2 " q` で戻ります。ED・EL・ECH は、守った文字も消します。守る印は SGR の属性ではないので、`CSI 0 m` では外れません（xterm と DEC の決まりのとおり。xterm.js 6.0.0 は外します）。DECSC で保存され、DECSTR と RIS で外れます。

DECSED の `Ps` は ED の 0 から 3 と同じで、画像の配置と追加のカーソルも ED と同じに消えます。kitty が ED に足した 22 は使えません。

### 端末の設定を戻す · DECSTR

DECSTR（`CSI ! p`）は、次のものを初期に戻します。文字の属性（DECSCA を含む）、カーソルの形・点滅・表示、文字集合、今の画面のスクロール範囲と DECSC で保存したカーソル、IRM、DECCKM、DECOM、DECAWM（折り返す）、逆方向の折り返し、キーパッド、フォーカスの報告、bracketed paste とクリップボードの貼り付けイベント、同期した出力。

画面とスクロールバックの中身、カーソルの位置、代替画面、タブ位置、マウスの報告、LNM、色、kitty keyboard protocol のフラグ、追加のカーソル、ポインターの形は変えません。プログラムの状態の記録（OSC 7501）も残ります。戻すものは xterm.js 6.0.0 に合わせています（クリップボードの貼り付けイベントは xterm.js に無く、bracketed paste と同じに扱います）。

## 画像とアニメーション

### 転送と描画

コアは kitty graphics protocol で送られた画像（APC の `a=t`・`a=T`・`a=q`、分割送信、直接の送り方だけ）を受け取って持ち、セルに置き（`a=p`、`a=T`）、消し（`a=d`）、置いた配置を描く側へ一覧で渡せます。Canvas には描く側が描きます。`f=24`・`f=32`・`f=100` を、`o=z` ありでもなしでも描けます（PNG と zlib はブラウザーの `createImageBitmap` と `DecompressionStream` で読み解き、読み解けない画像は描きません）。

`z` が 0 より小さいと字の下、-1073741824 より小さいとセルの背景色の下に描きます。Unicode placeholder（`U=1` の仮の配置と U+10EEEE、行と列の結合文字）も、結合文字を省いたときの推し量りを含めて描けます。

機能の問い合わせ（`a=q` に `e=`）には、その動作で対応しているキーと値を並べて返します。`N=`（使い方の手がかり）のように読み飛ばすだけのキーは並べません。

ほかの配置を基準に置くこと（`P=`・`Q=`・`H=`・`V=`）にも対応しています。親が動けば一緒に動き、親が消えれば一緒に消えます。仮の配置も親にできます。親は `P` と `Q` の両方で指します（`P` だけのものには `ENOPARENT` を返します）。連ねられるのは 8 段まで、1 つの画面に 4096 個までです。

### アニメーションのフレーム

アニメーションに対応しています。コアは、コマ（`a=f`。`x`・`y`・`s`・`v`、下地の `c`、編集する `r`、`X`、`Y`、表示時間 `z`）と、再生の状態（`a=a`。`s` で止める・待ちながら回す・回す、`c` で今のコマ、`v` で回数、`r` と `z` で表示時間）と、コマの合成（`a=c`）を持ちます。描画はブラウザーでコマを合成し、コマごとの表示時間のあとに `requestAnimationFrame` で切り替えます。コアは時計を持ちません。

コマのデータも、画像と同じ持つ量の上限に数えます。コアが持つ画像は 4096 個、配置は画面ごとに 4096 個、仮の配置は 4096 個までで、超えたら古いものから捨てます。

コマだけを消すこと（`a=d` の `d=f`・`d=F`）は、kitty と同じく `r` の番号のコマを 1 つ消します（無ければ 1 コマ目）。`d=F` は、コマが 1 つしか無い画像を画像ごと消します。消したコマのデータは、画像を消すまで持つ量の上限に数えます。

### 復号後の画素数とメモリ

読み解いた画素には上限があります。4096 x 4096 画素を超える画像は描かず、画像の合計は 256 MiB までで、超えたら長く使っていない画像から捨てます。アニメーションは、コマと絵に 64 MiB まで使えます（使いうる分を、初めから合計に数えます）。超えるアニメーションは、根の画像だけを描きます。

アニメーションのコマを作る操作が扱う画素は、合計 256 Mi 画素までです（操作 1 つを根の大きさで数えます）。超えたアニメーションも根の画像だけを描きます。操作は数ミリ秒ずつ当て、描画と入力を止めません。

## デスクトップとの連携

### 通知 · OSC 99

デスクトップ通知（kitty の OSC 99）を読んでイベントにします（`onNotification`。`d=0` で分けて送られた通知は 1 つにそろえます。塊ごとに、base64 とそのままの字を混ぜてもかまいません）。返事（押された・閉じられた、`p=?` と `p=alive` への答え）は `Terminal` のメソッドで PTY へ書き戻します。

OS に通知を出すのは使う側の仕事で、アイコンの画像は読みません。

### クリップボード · OSC 5522 と OSC 52

kitty の clipboard protocol（OSC 5522）を読んでイベントにします。書き込みは MIME の種類・分割された base64・別名・主のクリップボードか primary selection を 1 つの `onClipboardWrite` にそろえ、読み取りの頼みは `onClipboardRead` になります。

許すかどうかは使う側が決め、`replyClipboardWrite`・`replyClipboardReadTypes`・`replyClipboardReadData`・`replyClipboardReadError` で答えます。聞き手がいないときは、coneko-term が「許されない」（`EPERM`）で答えます。Rust からは、処理しないイベントを `Terminal::decline` に渡すと同じ答えを返します。イベントを取り出すだけでは答えません。OS のクリップボードにつなぐのは使う側の仕事です。

xterm の OSC 52 も同じイベントにします。書き込み（`OSC 52 ; Pc ; base64`）は `text/plain` の項目 1 つの `onClipboardWrite` になり、返事は送りません。読み取り（`OSC 52 ; Pc ; ?`）は `text/plain` を頼む `onClipboardRead` になり、答えは OSC 52 の形で送ります。断られた・失敗した・テキストが無い読み取りには、中身の無い返事を送ります。

`Pc` の `c`（と空の `Pc`）は主のクリップボード、`p` と `s` は primary selection です。secondary selection（`q`）と cut buffer（`0`〜`7`）には対応しません。貼り付けイベント（`CSI ? 5522 h`）と `name`・`pw` の鍵は扱いません。

### ドラッグとドロップ · OSC 72

kitty の drag and drop protocol（OSC 72）を読んでイベントにします（`onDnd`）。プログラムがドロップを受け付けたこと、ドラッグの途中の答え、落とされたデータの頼み、ドロップの終わり、プログラムが申し出たドラッグ（MIME の種類、先に送られたデータ、ドラッグの画像）が来ます。遠くの機械の形（`text/uri-list` の項目、シンボリックリンク、ディレクトリの handle）も扱います。

OS のドロップは `dropMove`・`dropDrop`・`dropLeave` で渡し、データの頼みには `replyDropData` か `replyDropError` で答えます。ドラッグの身振りは `dragGesture`、始めたドラッグの進み具合は `dragStarted`・`dragError`・`dragAccepted`・`dragAction`・`dragDropped`・`dragFinished`・`requestDragData`・`requestDragEntry` で伝えます。エスケープシーケンス（分割、対応の問い合わせへの答え、ドロップの前や範囲外の頼みの拒否）は coneko-term が作ります。

聞き手がいないときは「許されない」（`EPERM`）で答えます。Rust からは、処理しないイベントを `Terminal::decline` に渡すと同じ答えを返します。イベントを取り出すだけでは答えません。OS のドラッグとドロップにつなぐこと、ファイルを読む・書くこと、機械の ID（HMAC-SHA256）を作って比べることは使う側の仕事です。

### ファイル転送 · OSC 5113

kitty の file transfer protocol（OSC 5113）を読んでイベントにします（`onFileTransfer`）。セッションの始まり（`send`・`receive`）、ファイルの情報とパスの頼み、分割されたデータ、圧縮の印（`zip=zlib`）、終わり、取り消しが来ます。

許すかどうかは使う側が決め、`replyFileTransferOk`・`replyFileTransferStarted`・`replyFileTransferProgress`・`replyFileTransferError`・`refuseFileTransfer`・`replyFileTransferCanceled` で答え、受け取りの一覧とデータは `replyFileTransferListing` と `replyFileTransferData` で送ります。答えのエスケープシーケンス（4096 バイトごとの分割、`q` による省略）は coneko-term が作ります。始まっていないセッション、リセットの前のセッション、取り消しに答え終わったセッションの答えは送りません。

聞き手がいないときは、`send` と `receive` を「許されない」（`EPERM`）で断り、取り消しには `CANCELED` で答えます。Rust からは、処理しないイベントを `Terminal::decline` に渡すと同じ答えを返します。イベントを取り出すだけでは答えません。ファイルを読む・書くこと、パスの検査、圧縮と rsync の署名・差分を作る・読み解くこと、`pw` の照らし合わせは使う側の仕事です。

## シェルとの連携

### プログラムの状態 · OSC 7501

Program Status Protocol（OSC 7501、改訂 0.4）を読んでイベント（`onProgramStatus`）にし、`Terminal.programStatus()` で記録の一覧を返します。状態（idle・working・done・blocked・error）、`kind`、`progress`、`app`（いちばん近い親から引き継ぎ）、`title`、`msg`、id と `state=clear`、上限（超えた報告は丸ごと捨てます）、機能の問い合わせへの返事に対応しています。

記録は、RIS、`state=clear`、新しいシェルのプロンプト（OSC 133 の `A`。working・blocked・idle）、窓がフォーカスを得たときとキーを押したとき（done・error）、アプリケーションが `programStatusProcessExited` を呼んだとき（working・blocked・idle）に消えます。記録は表示を決めません。何を見せるかはアプリケーションの仕事です。

アプリが `term.registerOscHandler(133, handler)` を登録している間も、端末はシェルの入力行を記録します。ただし、新しいプロンプト（OSC 133 の `A`）を受け取っても `working`・`blocked`・`idle` の記録を消しません。ログを取るだけのハンドラーでも同じです。

壊れた `id` の報告は、根の記録を書き換えないよう丸ごと無視します。未対応: OSC 9;4 を記録へ割り当てること。

### プロンプトの折り返し · OSC 133

列の数が変わったとき、カーソルがプロンプトか入力の行（`RowView.input`）にあれば、プロンプトの始まり（OSC 133 の `A`）の行から下は組み直さず、行の数を変えずに新しい幅へ切り詰めるか空白で延ばして前の中身を残し（シェルが描き直すまで見え続ける）、カーソルはプロンプトの始まりから数えて同じ段に置く（シェルは SIGWINCH でプロンプトを描き直し、上へ戻る段数は組み直す前に決まっているため）。

それより上の行は今まで通り組み直す。改行の無い出力のすぐ右にプロンプトが出ているときは、そこで行を分け、出力だけを組み直す。OSC 133 を送らないシェルと、`A` を送っても `C` を送らないシェル（出力と入力の行を区別できない）は今まで通り組み直す。シェルが最初の `C` を送るまでの最初のプロンプトも組み直す。

## その他の kitty 拡張

`CSI ? s` と `CSI ? r` は端末のモードの保存と復元です。モードを並べたとき（XTSAVE と XTRESTORE）はそのモードだけ、並べないとき（kitty の拡張）は副作用の無いすべてのモード（DECOM と、画面を切り替えるモードは入りません）です。`CSI 221 m` と `CSI 222 m` は太字と薄字を別々に消します（`CSI 22 m` は今までどおり両方）。

マウスの報告が `CSI ? 1003 h` とピクセル単位の SGR（`CSI ? 1016 h`）のとき、`open` が作る要素は、マウスが窓から出たことを `CSI < 163 ; 0 ; 0 M` で報告します（`Terminal.handleMouse` の `type: "leave"`。ボタンを押している間は報告しません）。

`CSI 22 J` は画面の字と画像をスクロールバックへ移し、画面を `CSI 2 J` のあとと同じにします。何かある最後の行までを移すので空の行は積まれず、代替画面では消すだけです。

「kitty specific private escape codes」の節は扱いません。
