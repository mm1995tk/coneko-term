#!/bin/sh
# Rust を WebAssembly にして、wasm-bindgen の出力を src/wasm に置く（nix develop の中で回す）。
set -eu
cd "$(dirname "$0")/.."
# 配布用（flake-packages.nix）と同じ設定で作る。手元ではデバッグ用の関数名を残し、wasm-opt を通さない。
# inline-threshold は、関数をどこまで埋め込むか。既定（225）より下げてサイズを抑え、速さの要る小さな関数には #[inline] を付ける。
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="-Cllvm-args=-inline-threshold=150" \
  cargo build --locked --profile wasm --target wasm32-unknown-unknown -p coneko-term-wasm
rm -rf src/wasm
wasm-bindgen --target web --out-dir src/wasm \
  target/wasm32-unknown-unknown/wasm/coneko_term_wasm.wasm
