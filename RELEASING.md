# 公開の手順

coneko-term は crate（crates.io）と npm パッケージ（npm）を、同じ版で一緒に公開する。
ワークスペースの crate は全部同じ版で、crate どうしの依存は同じ版に固定する（ルートの `Cargo.toml` の `[workspace.dependencies]` に `version = "=X.Y.Z"`）。
公開するのは `publish = false` でない crate で、WASM バインディング（`coneko-term-wasm`）は crate としては出さない（npm のパッケージに入れて配る）。
GitHub Actions の「リリース」（[`release.yml`](.github/workflows/release.yml)）を main で起動すると、版を上げて両方に公開する。
仕組みは shijimi-editor の `release.yml` とそろえてある。
長く使えるトークンは置かない。どちらも trusted publishing（GitHub Actions の OIDC）で認証する。

## 新しい版を出す

1. Actions の「リリース」を main で起動し、上げる桁（`patch`・`minor`・`major`）と、出す commit（`ref`）を選ぶ。

   ```sh
   gh workflow run release.yml -f bump=patch -f ref=<commit>
   ```

2. Actions の「リリース」が全部通ったことを確かめる。

ふだんは、リリースの前の診断（skill `release-gate`。`AGENTS.md` の「リリース」の節）が、診断を終えた commit を入力 `ref` に渡して週に 1 回起動する。
`ref` は必須で、`diagnosed` ブランチ（診断を終えた位置）の祖先でなければ止まる。診断の前の commit を急いで出したいときは、release-gate の朝を回す（診断してから出る）。

版を手で書き換える PR は要らない。

## release.yml がすること

1. `release`: `ref` が main と `diagnosed` の祖先であることを確かめ、その上で、`scripts/bump-version.sh` で版を上げる（`Cargo.toml` の `[workspace.package]` と `[workspace.dependencies]`・`Cargo.lock`・`package.json`・`package-lock.json`。書き換えるのは `scripts/set-version.sh`）。上げた版で `nix flake check` を回す。通ったらコミットし、タグ `vX.Y.Z` を打ち、main と `release` ブランチと一緒に push する。`ref` の後に main が進んでいれば、版のコミットはマージのコミットで main に入る（次の版を main の版から上げるため）。GitHub Release を作る（リリースノートは自動生成）。
2. `crates-io`: タグから `node scripts/publish-crates.mjs publish`。公開できる crate のうち、その版が crates.io にまだ無いものを `cargo publish --workspace` で出す。依存の順（外部規格の定義 `terminal-control-functions` → コーデック `coneko-term-codec` → 本体 `coneko-term`）と、前の crate が index に載るまでの待ちは cargo に任せる。
3. `npm`: タグから `nix build .#npm` で作った tarball を `npm publish`（provenance 付き）。`nix flake check` でテスト済みの tarball をそのまま配る。

`nix flake check` が落ちたら、コミットもタグも push しない。
`crates-io` は crate ごとに、`npm` はパッケージについて、その版が公開済みなら飛ばす。途中で落ちたら、Actions の画面で失敗したジョブだけ再実行できる（`crates-io` は、公開済みの crate を除いて続きから出る）。
crates.io の API が 200 でも 404 でもない応答を返したとき（ネットワークの失敗・429・5xx など）は、公開済みとみなさずにジョブを失敗させる。
`release` ブランチは最新のリリースを指す。Nix の利用者は `github:mm1995tk/coneko-term/release` で、main の未リリースの変更を取らずに済む。

`release` ジョブは github-actions[bot] として main に直接 push する。そのため、main のルールには、PR と検査を求めるものを入れない（shijimi-editor と同じく、ブランチの削除の禁止と強制 push の禁止だけにする）。

CI（`check.yml`）の `publish-dry-run` ジョブは、PR ごとに `node scripts/publish-crates.mjs dry-run`（`cargo publish --workspace --dry-run`）と `npm publish --dry-run` を回す。
リリースを起動する前に、受け取れる形かどうかが分かる。
いまの版は公開済みなので、試す前に CI の中だけで仮の版（`0.0.0-ci`）に替える（コミットしない）。

- `cargo publish --workspace --dry-run` は、まとめて出す crate を一時的なローカルの registry に置いて検証する。依存先の crate が crates.io にまだ無くても検証できる。
- 公開できる crate が `publish = false` の crate に依存していると、crates.io の index に無いので予行が落ちる。本当のリリースでも落ちる構成なので、マージの前に気づける。
- 最後に「公開する状態の予行」として、`publish = false` の crate（WASM バインディングを除く）の `publish = false` を CI の作業ツリーの中だけで外し（`node scripts/publish-crates.mjs unlock`）、同じ予行を回す。まだ公開していない crate がそのまま出せる形かを、外す前から確かめる。

手元で確かめるときは、次を使う。

```sh
sh scripts/check-release-version.sh            # Cargo.toml と package.json の版がそろっているか
# crate の予行。今の版は公開済みなので、仮の版にしてから回し、終わったら戻す
sh scripts/set-version.sh 0.0.0-ci && node scripts/publish-crates.mjs dry-run
git checkout -- Cargo.toml Cargo.lock package.json package-lock.json
nix build .#npm --out-link npm-package && npm publish ./npm-package/*.tgz --access public --dry-run
```

## crate を足したとき（初回公開と trusted publisher）

crates.io の trusted publisher は crate ごとに登録する。新しい crate は、最初の版を手で公開してからでないと登録できない（2024 年の RFC 3691 の時点。公開の前に登録しておく仕組みは将来の作業とされている。段取りを始める前に、crates.io の Trusted Publishing の説明で、公開の前に登録できるようになっていないか確かめる。できるなら、登録してから `publish = false` を外すだけでよい）。

1. 名前を決める。crates.io に一度出した名前は取り消せない。変えるなら、crate のディレクトリ・ルートの `Cargo.toml`（`members` と `[workspace.dependencies]`）・`scripts/check-crate-deps.mjs` と `scripts/publish-crates.mjs` の規則・`AGENTS.md`・`RELEASING.md`・`README.md` と `README.ja.md` の「Packages」の節を直す。
2. 初回公開の段取りを、次のどちらかに決める。週 1 回のリリースは自動で起動するので、`publish = false` を外す前に決めておく。
   - (a) 外した後の最初のリリースで手で公開する: そのリリースの `crates-io` ジョブは、新しい crate に trusted publisher が無いので落ちる。タグ・GitHub Release・npm のパッケージは出るが、新しい crate に依存する crate（本体を含む）は、手で公開してジョブを再実行するまで crates.io に出ない。
   - (b) 外す前に手で公開しておく: 外した後のリリースは落ちない。出す版は、その時点の main の版（タグの無い中身になる）か、その次の版かを決める。
3. `publish = false` を外す（(b) では、外した作業コピーから手で公開する）。CI の `publish-dry-run` が通ることを確かめる。
4. 新しい crate だけを手で公開する。crates.io で `publish-new` の権限を持つ短命のトークンを作り、出す版の commit（(a) ではタグ）で次を回す。依存の順は cargo が決める。

   ```sh
   nix develop -c cargo publish --locked -p <新しい crate> [-p <新しい crate> ...] --token <作ったトークン>
   ```

5. 公開できたら、トークンを revoke（失効）する。
6. 新しい crate のページごとに、Settings → Trusted Publishing → Add で、下の「2. crates.io」の 4 と同じ設定（`mm1995tk`・`coneko-term`・`release.yml`・Environment は空）を登録する。
7. (a) では、Actions の画面で `crates-io` ジョブを再実行する。公開済みの新しい crate を飛ばして、残り（本体など）が出る。

## ユーザーがやること（最初の 1 回）

どちらのレジストリも、trusted publisher を登録するには、そのパッケージが先に存在している必要がある。
そのため、最初の版だけは手で公開する。2 回目からは「リリース」の起動だけで公開できる。

### 1. 最初の版のタグを打つ

Actions の「リリース」を `minor` で起動する（0.0.0 → 0.1.0）。
タグ `v0.1.0` と GitHub Release ができる。`crates-io` と `npm` のジョブは、trusted publisher がまだ無いので落ちる。これは想定どおり。

### 2. crates.io

1. crates.io にログインし、Account Settings → API Tokens で、`publish-new` と `publish-update` の権限を持つ短命のトークンを作る。
2. タグ `v0.1.0` を取り出して、手元で公開する。

   ```sh
   git fetch --tags && git switch --detach v0.1.0
   nix develop -c cargo publish -p coneko-term --locked --token <作ったトークン>
   ```

3. 公開できたら、そのトークンは revoke（失効）する。
4. crates.io の `coneko-term` のページ → Settings → Trusted Publishing → Add で、GitHub の設定を次のように登録する。
   - Repository owner: `mm1995tk`
   - Repository name: `coneko-term`
   - Workflow filename: `release.yml`
   - Environment: 空のまま
5. 余裕があれば「Enforce trusted publishing」を有効にして、トークンでの公開を止める。

### 3. npm

1. 同じくタグ `v0.1.0` で、手元で公開する（`npm login` 済みで、2FA を使える状態で）。

   ```sh
   nix build .#npm --out-link npm-package
   nix develop -c npm publish ./npm-package/*.tgz --access public
   ```

2. npmjs.com の `coneko-term` のページ → Settings → Trusted Publisher で GitHub Actions を選び、次を登録する。
   - Organization or user: `mm1995tk`
   - Repository: `coneko-term`
   - Workflow filename: `release.yml`
   - Environment name: 空のまま
3. 余裕があれば、同じ Settings の Publishing access で「Require two-factor authentication and disallow tokens」にする。

npm の trusted publishing は npm CLI 11.5.1 以上が要る。`nix develop` の Node.js 24 に付いてくる npm はこれを満たす。
npm は、登録した内容をその場では検査しない。間違いは、公開したときの `ENEEDAUTH` で分かる。ワークフローのファイル名（大文字と小文字を区別する）と、`id-token: write` の権限を見直す。

手で出した 0.1.0 には provenance が付かない。次の版（0.1.1 など）から、「リリース」の起動だけで provenance 付きで公開される。

## 補足

- 登録の画面や条件は、レジストリ側で変わることがある。[crates.io の Trusted Publishing](https://crates.io/docs/trusted-publishing) と [npm の Trusted publishing](https://docs.npmjs.com/trusted-publishers/) の最新の説明を見て確かめる。
- `src/wasm/` は git に入れない生成物で、npm パッケージの `.wasm` は `nix build .#npm` が作る。install 時のスクリプトには頼らない（shijimi-editor が `npm --ignore-scripts` で入れるため）。
- `nix build .#npm` は、npm の依存を `package-lock.json` の integrity から取る（`importNpmLock`）。`package-lock.json` が変わっても、Nix の側に直すハッシュは無い。
