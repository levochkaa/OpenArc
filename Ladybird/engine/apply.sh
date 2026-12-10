#!/usr/bin/env bash
# apply.sh <ladybird src>: puts OpenArc's Ladybird engine layer into a plain Ladybird checkout. Safe to re-run.
#   - copies Ladybird/engine/openarc and appkit (the web view of Ladybird's former AppKit port), linux (the host
#     process of Linux), windows (its Win32 side for Windows) and CMakeLists.txt to <src>/UI/OpenArc, with the
#     app's contract headers (Sources/Browser/LadybirdEngine/BrowserLadybirdEngine.h and the Chrome engine's
#     BrowserChromeEngine.h it builds on) at the paths the app includes them by
#   - OpenArc's changes to Ladybird's own code (patches/series); a patch already in is left alone
set -euo pipefail

SRC="${1:?usage: apply.sh <ladybird src>}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
[[ -f "$SRC/Libraries/LibWebView/ViewImplementation.h" ]] || { echo "apply.sh: not a Ladybird checkout: $SRC" >&2; exit 1; }

# Written only when different, so a rerun rebuilds nothing.
copy_if_changed() {
  mkdir -p "$(dirname "$2")"
  cmp -s "$1" "$2" || cp "$1" "$2"
}

LAYER="$SRC/UI/OpenArc"
mkdir -p "$LAYER/openarc"
for file in "$HERE/openarc/"*; do
  copy_if_changed "$file" "$LAYER/openarc/$(basename "$file")"
done
(cd "$HERE" && find appkit linux windows -type f) | while read -r file; do
  copy_if_changed "$HERE/$file" "$LAYER/$file"
done
copy_if_changed "$HERE/CMakeLists.txt" "$LAYER/CMakeLists.txt"
copy_if_changed "$ROOT/Sources/Browser/LadybirdEngine/BrowserLadybirdEngine.h" \
  "$LAYER/Browser/LadybirdEngine/BrowserLadybirdEngine.h"
copy_if_changed "$ROOT/Sources/Browser/ChromeEngine/BrowserChromeEngine.h" \
  "$LAYER/Browser/ChromeEngine/BrowserChromeEngine.h"

# Each patch applied is kept in <src>/.openarc-applied, so a later patch may change what an earlier one added (the
# earlier one no longer reverses cleanly then), and a changed patch replaces its previous version: the patches from the
# first changed one on go out in reverse order and come back in. A tree from before the record keeps a patch whose
# reverse still applies.
APPLIED="$SRC/.openarc-applied"
mkdir -p "$APPLIED"
PATCHES=()
while read -r patch; do
  [[ -n "$patch" ]] && PATCHES+=("$patch")
done < <(grep -v '^#' "$HERE/patches/series")
first_changed=${#PATCHES[@]}
for index in "${!PATCHES[@]}"; do
  patch="${PATCHES[$index]}"
  if [[ -f "$APPLIED/$patch" ]]; then
    cmp -s "$APPLIED/$patch" "$HERE/patches/$patch" && continue
  elif git -C "$SRC" apply --reverse --check "$HERE/patches/$patch" 2>/dev/null; then
    cp "$HERE/patches/$patch" "$APPLIED/$patch"
    continue
  fi
  first_changed=$index
  break
done
for ((index = ${#PATCHES[@]} - 1; index >= first_changed; index--)); do
  patch="${PATCHES[$index]}"
  [[ -f "$APPLIED/$patch" ]] || continue
  git -C "$SRC" apply --reverse "$APPLIED/$patch" || { echo "apply.sh: the applied $patch doesn't reverse" >&2; exit 1; }
  rm "$APPLIED/$patch"
done
for ((index = first_changed; index < ${#PATCHES[@]}; index++)); do
  patch="${PATCHES[$index]}"
  git -C "$SRC" apply "$HERE/patches/$patch" || { echo "apply.sh: $patch doesn't apply" >&2; exit 1; }
  cp "$HERE/patches/$patch" "$APPLIED/$patch"
  echo "patched $patch"
done
