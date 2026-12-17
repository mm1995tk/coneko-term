#!/usr/bin/env bash
# LSP がヒントとして出していて、自動で直せるもの（クイックフィックス）を当てる。毎日 main で .github/workflows/autofix.yml が動かし、直したものを main に commit する。
# 手元で動かすなら、devShell の中で scripts/autofix.sh（node_modules が要るので、先に npm ci）。
#
# PR の CI では動かさない（PR の CI を遅くしないため）。
#
#   ts-hints-fix  → TypeScript のヒントの修正を当てる（使われていない宣言・import の削除など。scripts/ts-hints-fix.mjs）
#   cargo clippy  → rust-analyzer が出す clippy と rustc の警告のうち、機械で当てられる提案（machine-applicable）を当てる
#   deadnix       → Nix の使われていない let と引数を消す（nil・nixd が出すヒントと同じもの）。関数の引数の名前（{ pkgs, ... }:）は消さない。
#                   呼ぶ側（callPackage など）が名前で渡すので、消すと呼べなくなることがあるため
#   nix fmt       → 書き換えたものを整える。最後に置く
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

node scripts/ts-hints-fix.mjs tsconfig.json tsconfig.test.json
cargo clippy --fix --allow-dirty --allow-staged --workspace --all-targets
git ls-files -z '*.nix' | xargs -0 deadnix --edit --no-lambda-pattern-names
nix fmt
