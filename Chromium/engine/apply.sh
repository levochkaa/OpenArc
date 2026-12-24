#!/usr/bin/env bash
# apply.sh <chromium src>: puts OpenArc's Chrome engine layer into a plain Chromium checkout. Safe to re-run.
#   - copies Chromium/engine/openarc to <src>/openarc (linked into Chrome's framework as //openarc:core) with
#     the app's contract header (Sources/Browser/ChromeEngine/BrowserChromeEngine.h) and the page scripts of
#     Sources/Shared (openarc/shared)
#   - copies the hooks headers to chrome/browser (openarc_engine_hooks.h, openarc_permission_hooks.h) and
#     components (openarc_password_hooks.h, openarc_autofill_hooks.h)
#   - OpenArc's branding (the framework is "OpenArc Framework", its helpers "OpenArc Helper (…)") and app icon
#   - every file of Chromium/chromium_src (OPENARC_OVERRIDES_DIR overrides it: chromium_watch.py's merged set), full
#     copies of Chromium files with OpenArc's changes; one dropped since the last run gets its upstream file back
#   - OpenArc's changes to Chrome's own code (patches/series); a patch already in is left alone, and a changed one
#     replaces the version applied before (kept in <src>/.openarc-applied). A series line may name the targets it
#     is for (mac, linux, win, matched against CHROME_ENGINE_TARGET); one that names none is for all.
# CHROME_ENGINE_TARGET=android puts in the Android app's layer instead (docs/android-engine.md): Chromium/engine/android
# goes to <src>/openarc and only android/patches are applied, as the desktop layer changes Chrome's desktop UI.
set -euo pipefail

SRC="${1:?usage: apply.sh <chromium src>}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
[[ -f "$SRC/chrome/app/chrome_main.cc" ]] || { echo "apply.sh: not a Chromium src: $SRC" >&2; exit 1; }

TARGET="${CHROME_ENGINE_TARGET:-mac}"

# Written only when different, so a rerun rebuilds nothing.
copy_if_changed() {
  mkdir -p "$(dirname "$2")"
  cmp -s "$1" "$2" || cp "$1" "$2"
}

apply_desktop_files() {
  mkdir -p "$SRC/openarc"
  for file in "$HERE/openarc/"*; do
    copy_if_changed "$file" "$SRC/openarc/$(basename "$file")"
  done
  copy_if_changed "$ROOT/Sources/Browser/ChromeEngine/BrowserChromeEngine.h" "$SRC/openarc/BrowserChromeEngine.h"
  # The page scripts CEF's renderer installs, which the engine's renderer installs too (openarc/page_bridge_renderer.cc).
  for script in BrowserFairPlayBridgeScript.h BrowserFormObserverScript.h BrowserPasskeyBridgeScript.h \
    BrowserProtectedMediaObserverScript.h BrowserProtectedVideoBridgeScript.h; do
    copy_if_changed "$ROOT/Sources/Shared/$script" "$SRC/openarc/shared/$script"
  done
  copy_if_changed "$HERE/hooks/openarc_engine_hooks.h" "$SRC/chrome/browser/openarc_engine_hooks.h"
  copy_if_changed "$HERE/hooks/openarc_permission_hooks.h" "$SRC/chrome/browser/openarc_permission_hooks.h"
  copy_if_changed "$HERE/hooks/openarc_password_hooks.h" \
    "$SRC/components/password_manager/content/browser/openarc_password_hooks.h"
  copy_if_changed "$HERE/hooks/openarc_autofill_hooks.h" \
    "$SRC/components/autofill/core/browser/openarc_autofill_hooks.h"
  copy_if_changed "$HERE/branding/BRANDING" "$SRC/chrome/app/theme/chromium/BRANDING"
  # Windows lists the browser under its engine's program: chrome.exe takes the app's icon.
  copy_if_changed "$ROOT/Desktop/openarc-desktop/windows/openarc.ico" "$SRC/chrome/app/theme/chromium/win/chromium.ico"
}

# What the Android layer takes from the desktop one as it is.
ANDROID_SHARED_FILES=(embed_content_blocking.cc embed_content_blocking.h)

# Every file of the Android layer but its patches, at the same path under <src>/openarc; a file dropped since the last
# run goes away there too, but for the app's libraries, which script/chrome_engine.sh puts in app/prebuilt.
apply_android_files() {
  local file
  mkdir -p "$SRC/openarc"
  for file in "${ANDROID_SHARED_FILES[@]}"; do
    copy_if_changed "$HERE/openarc/$file" "$SRC/openarc/$file"
  done
  (cd "$HERE/android" && find . -type f ! -path './patches/*' ! -name .DS_Store | sed 's|^\./||' | sort) |
    while read -r file; do
      copy_if_changed "$HERE/android/$file" "$SRC/openarc/$file"
    done
  (cd "$SRC/openarc" && find . -type f ! -path './app/prebuilt/*' | sed 's|^\./||' | sort) | while read -r file; do
    [[ -f "$HERE/android/$file" || " ${ANDROID_SHARED_FILES[*]} " == *" $file "* ]] || rm -f "$SRC/openarc/$file"
  done
}

if [[ "$TARGET" == android ]]; then
  apply_android_files
else
  apply_desktop_files
fi

APPLIED="$SRC/.openarc-applied"
mkdir -p "$APPLIED"

OVERRIDES="${OPENARC_OVERRIDES_DIR:-$ROOT/Chromium/chromium_src}"
if [[ "$TARGET" == android ]]; then
  OVERRIDES="$APPLIED/no-overrides"
  mkdir -p "$OVERRIDES"
fi
(cd "$OVERRIDES" && find . -type f ! -name .gitkeep ! -name .DS_Store | sed 's|^\./||' | sort) > "$APPLIED/overrides.new"
while read -r override; do
  copy_if_changed "$OVERRIDES/$override" "$SRC/$override"
done < "$APPLIED/overrides.new"
if [[ -f "$APPLIED/overrides" ]]; then
  comm -23 "$APPLIED/overrides" "$APPLIED/overrides.new" | while read -r dropped; do
    git -C "$SRC" checkout -q -- "$dropped" 2>/dev/null || rm -f "$SRC/$dropped"
    echo "restored upstream $dropped"
  done
fi
mv "$APPLIED/overrides.new" "$APPLIED/overrides"

# Each patch as applied, so a changed one replaces the version in the tree: the old one comes out first.
# OPENARC_ENGINE_PATCHES_DIR overrides the patches (chromium_watch.py's rebased set).
PATCHES="${OPENARC_ENGINE_PATCHES_DIR:-$HERE/patches}"
[[ "$TARGET" == android ]] && PATCHES="${OPENARC_ENGINE_ANDROID_PATCHES_DIR:-$HERE/android/patches}"
sed '/^#/d' "$PATCHES/series" | while read -r patch targets; do
  [[ -n "$patch" ]] || continue
  if [[ -n "$targets" && " $targets " != *" $TARGET "* ]]; then
    continue
  fi
  if git -C "$SRC" apply --reverse --check "$PATCHES/$patch" 2>/dev/null; then
    copy_if_changed "$PATCHES/$patch" "$APPLIED/$patch"
    continue
  fi
  if [[ -f "$APPLIED/$patch" ]] && git -C "$SRC" apply --reverse --check "$APPLIED/$patch" 2>/dev/null; then
    git -C "$SRC" apply --reverse "$APPLIED/$patch"
    echo "took out the previous $patch"
  fi
  git -C "$SRC" apply "$PATCHES/$patch" || { echo "apply.sh: $patch doesn't apply" >&2; exit 1; }
  cp "$PATCHES/$patch" "$APPLIED/$patch"
  echo "patched $patch"
done
