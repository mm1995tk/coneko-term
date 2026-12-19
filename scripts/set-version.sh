#!/bin/sh
# ワークスペースの全部の crate と npm パッケージの版を、指定の版にする。
#   usage: sh scripts/set-version.sh <X.Y.Z[-pre]>
# scripts/bump-version.sh（release.yml）と、check.yml の公開の予行（仮の版にする）が使う。
# Cargo.toml の [workspace.package] の version・[workspace.dependencies] のワークスペースの crate への版の要求・
# Cargo.lock のワークスペースの crate の版・package.json・package-lock.json を書き換える。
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
# sed の正規表現に入れるので、版の中の . をただの文字にする
current_re=$(printf '%s' "$current" | sed 's/\./\\./g')

# Cargo.toml: [workspace.package] の version と、[workspace.dependencies] の path = を持つ行
# （ワークスペースの crate への依存）の version = "=<今の版>"。crate の名前は並べない（crate を足したときに漏れるため）。
# path = の行に限るのは、たまたま同じ版に固定した外部の crate を巻き込まないため
sed -i.bak \
  -e "/^\[workspace\.package\]/,/^\[/s/^version = \"$current_re\"$/version = \"$next\"/" \
  -e "/^\[workspace\.dependencies\]/,/^\[/{/path *=/s/version *= *\"=$current_re\"/version = \"=$next\"/;}" \
  Cargo.toml
rm -f Cargo.toml.bak
# 書き換え漏れ（=<新しい版> になっていない path の依存）があれば止める。
# 漏れても次の cargo のコマンドが版の要求で落ちるが、ここで理由の分かる形で止める
stale=$(sed -n '/^\[workspace\.dependencies\]/,/^\[/{/path *=/p;}' Cargo.toml | grep -vF "version = \"=$next\"" || true)
if [ -n "$stale" ]; then
  echo "error: Cargo.toml の [workspace.dependencies] に、版を =$next にできなかった path の依存がある:" >&2
  echo "$stale" >&2
  exit 1
fi
# Cargo.lock: ワークスペースの crate の版だけを Cargo.toml に合わせる（登録済みの依存は動かさない）。
# crate の名前を並べて書き換えると、crate を足したときに漏れて Cargo.lock がずれるので、cargo に任せる
cargo update --workspace --quiet
# package.json と package-lock.json
npm version "$next" --no-git-tag-version --allow-same-version --ignore-scripts > /dev/null
