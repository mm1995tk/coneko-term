#!/bin/sh
# ワークスペースの全部の crate と npm パッケージの版を、指定の版にする。
#   usage: sh scripts/set-version.sh <X.Y.Z[-pre]>
# scripts/bump-version.sh（release.yml）と、check.yml の公開の予行（仮の版にする）が使う。
# Cargo.toml の [workspace.package] の version・Cargo.lock のワークスペースの crate の版・
# package.json・package-lock.json を書き換える。
set -eu

cd "$(dirname "$0")/.."

next=${1:-}
if [ -z "$next" ]; then
  echo "error: 版を渡す（例: sh scripts/set-version.sh 0.2.6）" >&2
  exit 1
fi

current=$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version *= *"\(.*\)"$/\1/p;}' Cargo.toml)
if [ -z "$current" ]; then
  echo "error: Cargo.toml の [workspace.package] から version を読めない" >&2
  exit 1
fi

# Cargo.toml: [workspace.package] の version だけ
sed -i.bak "/^\[workspace\.package\]/,/^\[/s/^version = \"$current\"$/version = \"$next\"/" Cargo.toml
rm -f Cargo.toml.bak
# Cargo.lock: ワークスペースの crate の版だけを Cargo.toml に合わせる（登録済みの依存は動かさない）。
# crate の名前を並べて書き換えると、crate を足したときに漏れて Cargo.lock がずれるので、cargo に任せる
cargo update --workspace --quiet
# package.json と package-lock.json
npm version "$next" --no-git-tag-version --allow-same-version --ignore-scripts > /dev/null
