#!/usr/bin/env bash
# Check the desktop against a local porthmos-common instead of the tag it pins. Rewrites the desktop's Cargo.lock.
#   scripts/downstream.sh <porthmos-common dir> <desktop dir>
set -euo pipefail
url=https://github.com/Tolmon/porthmos-common
common=$(cd "$1" && pwd)
cd "$2"

patches=()
for dir in "$common"/porthmos-*/; do
  dir=${dir%/}
  patches+=(--config "patch.\"$url\".$(basename "$dir").path=\"$dir\"")
done

# The lockfile holds the tagged versions, and cargo ignores a patch until they are unlocked.
locked=()
while read -r name; do locked+=(-p "$name"); done < <(grep -B2 "^source = \"git+$url" Cargo.lock | sed -n 's/^name = "\(.*\)"$/\1/p')
[ ${#locked[@]} -gt 0 ] || { echo "the desktop locks no crate from $url" >&2; exit 1; }
cargo "${patches[@]}" update "${locked[@]}"

# An unused patch is only a warning, so a check of the old tag would pass without this.
if grep -q "git+$url" Cargo.lock; then
  echo "the desktop still resolves a crate from the tag, not from $common" >&2
  exit 1
fi

cargo "${patches[@]}" check --workspace --all-targets
