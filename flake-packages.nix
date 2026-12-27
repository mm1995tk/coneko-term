{ pkgs, rustPlatform }:
let
  inherit (pkgs) lib;
  version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;

  # Rust のワークスペース（cargo が読むもの）
  rustFiles = [
    ./Cargo.toml
    ./Cargo.lock
    ./crates
  ];
  rustSrc = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions rustFiles;
  };

  # Rust を WebAssembly にして、wasm-bindgen の出力（.js / .d.ts / .wasm）を $out に置く。
  # wasm-bindgen-cli は nixpkgs のもので、Cargo.lock の wasm-bindgen と同じ版でなければならない
  wasm = rustPlatform.buildRustPackage {
    pname = "coneko-term-wasm";
    inherit version;
    src = rustSrc;
    cargoLock.lockFile = ./Cargo.lock;
    nativeBuildInputs = [
      pkgs.wasm-bindgen-cli
      pkgs.binaryen
    ];
    doCheck = false;
    buildPhase = ''
      runHook preBuild
      # scripts/build-wasm.sh と同じ設定で作る。配布用ではデバッグ用の関数名も取り除き、wasm-opt で縮める。
      CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="-Cllvm-args=-inline-threshold=150" \
        cargo build --frozen --profile wasm --target wasm32-unknown-unknown -p coneko-term-wasm
      wasm-bindgen --target web --remove-name-section --out-dir out \
        target/wasm32-unknown-unknown/wasm/coneko_term_wasm.wasm
      # rustc が wasm32 で既定で使う機能だけを許す
      wasm-opt -O3 \
        --enable-bulk-memory --enable-multivalue --enable-mutable-globals \
        --enable-nontrapping-float-to-int --enable-reference-types --enable-sign-ext \
        out/coneko_term_wasm_bg.wasm -o out/coneko_term_wasm_bg.wasm
      runHook postBuild
    '';
    installPhase = ''
      runHook preInstall
      cp -r out $out
      runHook postInstall
    '';
  };

  # cargo test（本体と WASM のバインディング。ホストの target で回す）
  cargoTest = rustPlatform.buildRustPackage {
    pname = "coneko-term-cargo-test";
    inherit version;
    src = rustSrc;
    cargoLock.lockFile = ./Cargo.lock;
    doCheck = true;
    installPhase = "touch $out";
    buildPhase = "true";
  };

  # cargo clippy（全 crate・全 target。warn も止める）と cargo doc（doc の警告も止める）。
  # lint の決まりはルートの Cargo.toml の [workspace.lints] に置く
  cargoClippy = rustPlatform.buildRustPackage {
    pname = "coneko-term-cargo-clippy";
    inherit version;
    src = rustSrc;
    cargoLock.lockFile = ./Cargo.lock;
    # 検査だけで出すものが無いので、cargo-auditable（依存の一覧をバイナリーに埋める）を使わない
    auditable = false;
    doCheck = false;
    buildPhase = ''
      runHook preBuild
      cargo clippy --frozen --workspace --all-targets -- -D warnings
      RUSTDOCFLAGS="-D warnings" cargo doc --frozen --no-deps
      runHook postBuild
    '';
    installPhase = "touch $out";
  };

  # scripts/ の node の検査を、Rust のワークスペースと一緒に置いて回す。
  # cargo metadata --no-deps だけを使い依存を解決しないので、依存の取り込み（cargoLock）は要らない
  nodeCheck =
    name: scripts: command:
    pkgs.runCommand "coneko-term-${name}"
      {
        src = lib.fileset.toSource {
          root = ./.;
          fileset = lib.fileset.unions (rustFiles ++ scripts);
        };
        nativeBuildInputs = [
          rustPlatform.rust.cargo
          pkgs.nodejs_26
        ];
      }
      ''
        export CARGO_HOME=$TMPDIR/cargo-home
        cp -r $src source
        chmod -R u+w source
        cd source
        ${command}
        touch $out
      '';

  # crate どうしの依存の向きの検査（scripts/check-crate-deps.mjs）と、そのテスト
  crateDeps =
    nodeCheck "crate-deps"
      [
        ./scripts/check-crate-deps.mjs
        ./scripts/check-crate-deps.test.mjs
      ]
      ''
        node scripts/check-crate-deps.mjs
        node --test scripts/check-crate-deps.test.mjs
      '';

  # 公開する crate の決め方（scripts/publish-crates.mjs）のテスト。crates.io を見る部分はネットワークが要るので、
  # ここでは回さない（CI の公開の予行で回る）
  publishCrates =
    nodeCheck "publish-crates"
      [
        ./scripts/publish-crates.mjs
        ./scripts/publish-crates.test.mjs
      ]
      ''
        node --test scripts/publish-crates.test.mjs
      '';

  # npm パッケージ（tarball）。ビルド済みの .wasm を dist/wasm に入れる。
  # インストール時のスクリプトに頼らないので、npm --ignore-scripts で入れても動く。
  # 作る途中で npm test（TypeScript のテスト）も回す
  npm = pkgs.buildNpmPackage {
    pname = "coneko-term";
    inherit version;
    src = lib.fileset.toSource {
      root = ./.;
      fileset = lib.fileset.unions [
        ./package.json
        ./package-lock.json
        ./tsconfig.json
        ./tsconfig.test.json
        # 手書きの TypeScript。src/wasm は git が追わない（.gitignore）ので flake の元に入らず、postPatch で置く
        ./src
        ./test
        # Rust の結合テストと同じ表を、TypeScript のテスト（test/key-report.test.ts）も読む
        ./crates/coneko-term/tests/key_report_cases.tsv
        ./README.md
        ./LICENSE
      ];
    };
    # 依存は package-lock.json の integrity から取る。ハッシュを別に持たないので、
    # release.yml が版を上げて package-lock.json が変わっても、ここを直さなくてよい
    npmDeps = pkgs.importNpmLock {
      npmRoot = lib.fileset.toSource {
        root = ./.;
        fileset = lib.fileset.unions [
          ./package.json
          ./package-lock.json
        ];
      };
    };
    npmConfigHook = pkgs.importNpmLock.npmConfigHook;
    npmFlags = [ "--ignore-scripts" ];
    postPatch = ''
      mkdir -p src/wasm
      cp ${wasm}/* src/wasm/
      chmod -R u+w src/wasm
    '';
    npmBuildScript = "build:ts";
    doCheck = true;
    checkPhase = ''
      runHook preCheck
      npm test
      runHook postCheck
    '';
    installPhase = ''
      runHook preInstall
      mkdir -p $out
      npm_config_cache=$TMPDIR/npm-cache npm pack --ignore-scripts --pack-destination $out
      # 配る tarball に README と .wasm と .d.ts が入っていること（prepack は --ignore-scripts では走らない）
      # （`grep -q` が先に終わって tar が SIGPIPE で落ちないよう、一覧をいったんファイルに置く）
      tar tzf $out/*.tgz > $TMPDIR/tarball-files
      for f in README.md dist/index.d.ts dist/wasm/coneko_term_wasm_bg.wasm dist/wasm/coneko_term_wasm.d.ts; do
        grep -qx "package/$f" $TMPDIR/tarball-files
      done
      runHook postInstall
    '';
    dontNpmInstall = true;
  };
in
{
  inherit
    wasm
    cargoTest
    cargoClippy
    crateDeps
    publishCrates
    npm
    ;
}
