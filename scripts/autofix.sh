#!/usr/bin/env bash
# LSP がヒントとして出していて、自動で直せるもの（クイックフィックス）を当てる。毎日 main で .github/workflows/autofix.yml が動かし、直したものを main に commit する。
# 手元で動かすなら、devShell の中で scripts/autofix.sh。
#
# PR の CI では動かさない（PR の CI を遅くしないため）。
# TypeScript の使われていない宣言（tsconfig.json の noUnusedLocals・noUnusedParameters）と、clippy・rustc の警告
# （flake の clippy の検査。-D warnings）は PR の CI が止めるので、ここでは当てない。
#
#   deadnix       → Nix の使われていない let と引数を消す（nil・nixd が出すヒントと同じもの）。関数の引数の名前（{ pkgs, ... }:）は消さない。
#                   呼ぶ側（callPackage など）が名前で渡すので、消すと呼べなくなることがあるため
#   nix fmt       → 書き換えたものを整える。最後に置く
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

git ls-files -z '*.nix' | xargs -0 deadnix --edit --no-lambda-pattern-names
nix fmt
