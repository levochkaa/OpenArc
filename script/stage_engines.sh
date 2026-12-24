#!/usr/bin/env bash
# Stages the page engines into OpenArc.app after Xcode built it, then signs the bundle: the Chrome engine (Chrome's
# framework with OpenArc's layer, Chromium/engine) and Chromium's credits and the Ladybird engine, each when its
# export exists, and the GPUI shell's library, which the app cannot start without. WebKit is the system's.
# Usage: stage_engines.sh [APP_BUNDLE].
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_CONFIGURATION="${CONFIGURATION:-Debug}"
DEFAULT_PRODUCTS_DIR="$ROOT_DIR/.build/xcode/Build/Products/$APP_CONFIGURATION"
APP_BUNDLE="${1:-$DEFAULT_PRODUCTS_DIR/OpenArc.app}"
APP_FRAMEWORKS_DIR="$APP_BUNDLE/Contents/Frameworks"
APP_RESOURCES_DIR="$APP_BUNDLE/Contents/Resources"
DEFAULT_APP_ENTITLEMENTS="Support/OpenArc.entitlements"
if [[ "$APP_CONFIGURATION" == "Debug" ]]; then
  DEFAULT_APP_ENTITLEMENTS="Support/OpenArc-Debug.entitlements"
fi
APP_ENTITLEMENTS="${CODE_SIGN_ENTITLEMENTS:-$DEFAULT_APP_ENTITLEMENTS}"
if [[ "$APP_ENTITLEMENTS" != /* ]]; then
  APP_ENTITLEMENTS="$ROOT_DIR/$APP_ENTITLEMENTS"
fi
# shellcheck source=script/bundle_engines.sh
source "$ROOT_DIR/script/bundle_engines.sh"
SPARKLE_FRAMEWORK_DEST="$APP_FRAMEWORKS_DIR/Sparkle.framework"
SENTRY_FRAMEWORK_DEST="$APP_FRAMEWORKS_DIR/Sentry.framework"
CHROME_ENGINE_NAME="$(basename "$OPENARC_CHROME_ENGINE_PATH")"
CHROME_ENGINE_DEST="$APP_BUNDLE/$OPENARC_CHROME_ENGINE_PATH"
CHROMIUM_CREDITS_DEST="$APP_BUNDLE/${OPENARC_CHROMIUM_CREDITS_PATH:-Contents/Resources/ChromiumCredits.html}"
LADYBIRD_ENGINE_NAME="$(basename "$OPENARC_LADYBIRD_ENGINE_PATH")"
LADYBIRD_ENGINE_DEST="$APP_BUNDLE/$OPENARC_LADYBIRD_ENGINE_PATH"
GPUI_SHELL_DEST="$APP_BUNDLE/$OPENARC_GPUI_SHELL_PATH"

# What builds from before the Chrome engine became the only Chromium engine staged; an incremental build's bundle may
# still hold them.
remove_legacy_chromium_parts() {
  rm -rf "$APP_FRAMEWORKS_DIR/Chromium Embedded Framework.framework" \
    "$APP_FRAMEWORKS_DIR/OpenArc Helper.app" \
    "$APP_FRAMEWORKS_DIR/OpenArc Helper (Alerts).app" \
    "$APP_FRAMEWORKS_DIR/OpenArc Helper (GPU).app" \
    "$APP_FRAMEWORKS_DIR/OpenArc Helper (Plugin).app" \
    "$APP_FRAMEWORKS_DIR/OpenArc Helper (Renderer).app" \
    "$APP_RESOURCES_DIR/OpenArc Helper.app" \
    "$APP_RESOURCES_DIR/CEFCredits.html"
}

# Where each staged engine's fingerprint is kept, beside the build and not in the bundle.
ENGINE_STAMPS_DIR="${TARGET_TEMP_DIR:-$(dirname "$APP_BUNDLE")}/openarc-engine-stamps"

# What a staged engine was made from and what it is now: every file's path, size, times and inode in the export and in
# the bundle, the signing identity and this script. Reads no contents, so a gigabyte of engines takes milliseconds.
engine_fingerprint() {
  local source="$1" staged="$2"
  {
    signing_identity
    cat "$ROOT_DIR/script/stage_engines.sh"
    find "$source" "$staged" \( -type f -o -type l \) -print0 | xargs -0 stat -f '%N %z %Fm %Fc %i' | LC_ALL=C sort
  } | shasum -a 256
}

# Whether the bundle already holds engine $1, signed, as an earlier build staged it from $2 to $3.
engine_is_staged() {
  local stamp="$ENGINE_STAMPS_DIR/$1"
  [[ -d "$3" && -f "$stamp" && "$(engine_fingerprint "$2" "$3")" == "$(cat "$stamp")" ]]
}

record_staged_engine() {
  mkdir -p "$ENGINE_STAMPS_DIR"
  engine_fingerprint "$2" "$3" >"$ENGINE_STAMPS_DIR/$1"
}

# The exports to sign and record once they are staged; empty for an engine that is absent or unchanged.
chrome_engine_to_sign=""
chrome_engine_warned=0
ladybird_engine_to_sign=""

# The Chrome engine's framework (script/chrome_engine.sh pull), from this checkout or the primary one.
# OPENARC_CHROME_ENGINE_EXPORT names another export folder.
chrome_engine_export() {
  if [[ -n "${OPENARC_CHROME_ENGINE_EXPORT:-}" ]]; then
    printf '%s\n' "$OPENARC_CHROME_ENGINE_EXPORT"
    return
  fi
  local candidate="$ROOT_DIR/ThirdParty/chrome-engine/export"
  if [[ ! -d "$candidate/$CHROME_ENGINE_NAME" ]]; then
    local common_git_dir
    common_git_dir="$(git -C "$ROOT_DIR" rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)"
    if [[ -n "$common_git_dir" && "$(basename "$common_git_dir")" == ".git" ]]; then
      candidate="$(dirname "$common_git_dir")/ThirdParty/chrome-engine/export"
    fi
  fi
  printf '%s\n' "$candidate"
}

# A build without the export runs on WebKit or Ladybird, and Settings shows the Chrome engine as missing.
stage_chrome_engine() {
  rm -f "$CHROMIUM_CREDITS_DEST"
  local export_dir source
  export_dir="$(chrome_engine_export)"
  source="$export_dir/$CHROME_ENGINE_NAME"
  if [[ ! -d "$source" ]]; then
    rm -rf "$CHROME_ENGINE_DEST"
    echo "note: no Chrome engine at $source; this build runs on WebKit or Ladybird (./script/chrome_engine.sh pull" \
      "brings the engine)"
    return
  fi
  # The engine names the Chromium it was built from (script/chrome_engine.sh pull); the repository pins one.
  local engine_version pinned_version
  engine_version="$(cat "$export_dir/.chromium-version" 2>/dev/null || true)"
  pinned_version="$(cat "$ROOT_DIR/Chromium/VERSION" 2>/dev/null || true)"
  if [[ -n "$pinned_version" && "$engine_version" != "$pinned_version" ]]; then
    echo "warning: the Chrome engine at $source is Chromium ${engine_version:-unknown}, the repository pins" \
      "$pinned_version; ./script/chrome_engine.sh builds the pinned one"
  fi
  mkdir -p "$APP_FRAMEWORKS_DIR" "$APP_RESOURCES_DIR"
  if ! engine_is_staged chrome "$source" "$CHROME_ENGINE_DEST"; then
    local security
    security="$(openarc_check_chrome_security "$source")"
    rm -rf "$CHROME_ENGINE_DEST"
    # A clone on APFS: the framework is several hundred megabytes.
    cp -cR "$source" "$CHROME_ENGINE_DEST" 2>/dev/null || ditto "$source" "$CHROME_ENGINE_DEST"
    chrome_engine_to_sign="$source"
    if [[ -n "$security" ]]; then
      printf '%s\n' "$security"
      # Staged again by the next build, which so repeats the warning.
      chrome_engine_warned=1
    fi
  fi
  # Chromium's credits, which openarc://credits shows on WebKit and Ladybird pages (Chrome's pages show its own).
  if [[ -f "$export_dir/about_credits.html" ]]; then
    cp "$export_dir/about_credits.html" "$CHROMIUM_CREDITS_DEST"
    # The export comes from the build host with group write; Sparkle warns on irregular modes.
    chmod 644 "$CHROMIUM_CREDITS_DEST"
  fi
}

# The Ladybird engine's framework (script/ladybird_engine.sh pull), from this checkout or the primary one. It needs
# no Chromium, so a build without the Chrome engine carries it too. A build without it shows the engine as missing in
# Settings.
ladybird_engine_export() {
  if [[ -n "${OPENARC_LADYBIRD_ENGINE_EXPORT:-}" ]]; then
    printf '%s\n' "$OPENARC_LADYBIRD_ENGINE_EXPORT"
    return
  fi
  local candidate="$ROOT_DIR/ThirdParty/ladybird-engine/export"
  if [[ ! -d "$candidate/$LADYBIRD_ENGINE_NAME" ]]; then
    local common_git_dir
    common_git_dir="$(git -C "$ROOT_DIR" rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)"
    if [[ -n "$common_git_dir" && "$(basename "$common_git_dir")" == ".git" ]]; then
      candidate="$(dirname "$common_git_dir")/ThirdParty/ladybird-engine/export"
    fi
  fi
  printf '%s\n' "$candidate"
}

stage_ladybird_engine() {
  if [[ "${OPENARC_STAGE_LADYBIRD_ENGINE:-1}" == "0" ]]; then
    rm -rf "$LADYBIRD_ENGINE_DEST"
    return
  fi
  local source
  source="$(ladybird_engine_export)/$LADYBIRD_ENGINE_NAME"
  if [[ ! -d "$source" ]]; then
    rm -rf "$LADYBIRD_ENGINE_DEST"
    echo "note: no Ladybird engine at $source; Settings shows it as missing"
    return
  fi
  if engine_is_staged ladybird "$source" "$LADYBIRD_ENGINE_DEST"; then return; fi
  ladybird_engine_to_sign="$source"
  rm -rf "$LADYBIRD_ENGINE_DEST"
  mkdir -p "$APP_FRAMEWORKS_DIR"
  cp -cR "$source" "$LADYBIRD_ENGINE_DEST" 2>/dev/null || ditto "$source" "$LADYBIRD_ENGINE_DEST"
}

# ./build.sh compiles the shell beside this build: the file holds its process while it runs and "failed" after it failed.
wait_for_gpui_shell() {
  local state="$ROOT_DIR/.build/gpui-shell-${CONFIGURATION:-Debug}.building" pid
  while pid="$(cat "$state" 2>/dev/null)"; do
    if [[ "$pid" == failed ]]; then
      echo "error: the GPUI shell did not build" >&2
      exit 1
    fi
    # A leftover of a build that was killed.
    [[ -z "$pid" ]] || kill -0 "$pid" 2>/dev/null || return 0
    sleep 0.1
  done
}

# The GPUI shell's library (docs/gpui-shell.md), which ./build.sh build builds beside Xcode's own build with script/gpui_shell.sh: the
# debug profile's for a Debug app, the release profile's, stripped, for a Release one. OPENARC_GPUI_SHELL_LIBRARY
# names another. The shell is the app's only interface, so a build without it fails here: the app would not start.
stage_gpui_shell() {
  wait_for_gpui_shell
  rm -f "$GPUI_SHELL_DEST"
  local source="${OPENARC_GPUI_SHELL_LIBRARY:-}" profile=()
  [[ "$APP_CONFIGURATION" != "Release" ]] || profile=(--release)
  if [[ -z "$source" ]]; then
    source="$("$ROOT_DIR/script/gpui_shell.sh" library ${profile[@]+"${profile[@]}"})"
  fi
  if [[ ! -f "$source" ]]; then
    echo "error: no GPUI shell at $source, without which the app does not start; ./build.sh build builds it" \
      "(script/gpui_shell.sh build ${profile[*]:-})" | tr -s ' ' >&2
    exit 1
  fi
  mkdir -p "$APP_FRAMEWORKS_DIR"
  cp "$source" "$GPUI_SHELL_DEST"
  chmod 755 "$GPUI_SHELL_DEST"
  # The build path the linker recorded is no use inside the app.
  /usr/bin/install_name_tool -id "@rpath/$(basename "$GPUI_SHELL_DEST")" "$GPUI_SHELL_DEST"
  if [[ "$APP_CONFIGURATION" == "Release" ]]; then
    # Local symbols and debug information go: about a quarter of the library. Its entry point is global and stays.
    /usr/bin/xcrun strip -x "$GPUI_SHELL_DEST"
  fi
}

# Ladybird's helpers run as their own processes; each is signed before the framework that holds them.
sign_ladybird_engine() {
  local identity="$1"
  [[ -d "$LADYBIRD_ENGINE_DEST" ]] || return 0
  local file libraries=()
  for file in "$LADYBIRD_ENGINE_DEST/Versions/A/Libraries/"*.dylib; do
    [[ -e "$file" ]] && libraries+=("$file")
  done
  # One call for all: each codesign asks for the identity anew, which takes longer than the signing.
  [[ ${#libraries[@]} -eq 0 ]] ||
    /usr/bin/codesign --force --sign "$identity" --timestamp=none "${libraries[@]}"
  for file in "$LADYBIRD_ENGINE_DEST/Versions/A/Helpers/"*; do
    [[ -f "$file" && -x "$file" ]] || continue
    # With the entitlements Ladybird signs each helper with (script/ladybird_engine.sh package).
    /usr/bin/codesign --force --sign "$identity" --timestamp=none --options runtime \
      --entitlements "$LADYBIRD_ENGINE_DEST/Versions/A/Resources/Entitlements/$(basename "$file").entitlements" "$file"
  done
  /usr/bin/codesign --force --sign "$identity" --timestamp=none "$LADYBIRD_ENGINE_DEST"
}

signing_identity() {
  if [[ "${CODE_SIGNING_ALLOWED:-NO}" == "YES" ]]; then
    if [[ -n "${EXPANDED_CODE_SIGN_IDENTITY:-}" && "${EXPANDED_CODE_SIGN_IDENTITY:-}" != "-" ]]; then
      printf '%s\n' "$EXPANDED_CODE_SIGN_IDENTITY"
      return
    fi

    if [[ -n "${CODE_SIGN_IDENTITY:-}" && "${CODE_SIGN_IDENTITY:-}" != "-" ]]; then
      printf '%s\n' "$CODE_SIGN_IDENTITY"
      return
    fi
  fi

  printf '%s\n' "-"
}

sign_app_bundle() {
  local identity
  identity="$(signing_identity)"

  if [[ ! -f "$APP_ENTITLEMENTS" ]]; then
    echo "error: app entitlements not found at $APP_ENTITLEMENTS" >&2
    exit 1
  fi

  # The engines are copied after Xcode's normal dependency processing, so seal nested code here using the active
  # Xcode identity when available. A WebKit-only bundle carries no Chromium.
  if [[ -n "$chrome_engine_to_sign" ]]; then
    /usr/bin/codesign --force --deep --sign "$identity" --timestamp=none "$CHROME_ENGINE_DEST"
    [[ "$chrome_engine_warned" == 1 ]] || record_staged_engine chrome "$chrome_engine_to_sign" "$CHROME_ENGINE_DEST"
  fi
  if [[ -n "$ladybird_engine_to_sign" ]]; then
    sign_ladybird_engine "$identity"
    record_staged_engine ladybird "$ladybird_engine_to_sign" "$LADYBIRD_ENGINE_DEST"
  fi
  if [[ -f "$GPUI_SHELL_DEST" ]]; then
    /usr/bin/codesign --force --sign "$identity" --timestamp=none "$GPUI_SHELL_DEST"
  fi
  if [[ -d "$SPARKLE_FRAMEWORK_DEST" ]]; then
    /usr/bin/codesign --force --deep --sign "$identity" --timestamp=none "$SPARKLE_FRAMEWORK_DEST"
  fi
  if [[ -d "$SENTRY_FRAMEWORK_DEST" ]]; then
    /usr/bin/codesign --force --sign "$identity" --timestamp=none "$SENTRY_FRAMEWORK_DEST"
  fi
  # The Dock tile plug-in, which Xcode embeds and signs, is sealed again with this identity.
  local plugin
  for plugin in "$APP_BUNDLE/Contents/PlugIns/"*; do
    [[ -e "$plugin" ]] || continue
    /usr/bin/codesign --force --sign "$identity" --timestamp=none "$plugin"
  done
  # Xcode has expanded its build settings in the .xcent file and added the identifiers
  # a profile needs. macOS kills an app signed with the raw file's keychain group.
  signing_entitlements="$APP_ENTITLEMENTS"
  processed_entitlements="${TARGET_TEMP_DIR:-}/${FULL_PRODUCT_NAME:-}.xcent"
  if [[ -f "$processed_entitlements" ]]; then
    signing_entitlements="$processed_entitlements"
  elif /usr/libexec/PlistBuddy -c 'Print :keychain-access-groups' "$APP_ENTITLEMENTS" >/dev/null 2>&1; then
    signing_entitlements="$(mktemp -t openarc-entitlements)"
    cp "$APP_ENTITLEMENTS" "$signing_entitlements"
    /usr/libexec/PlistBuddy -c 'Delete :keychain-access-groups' "$signing_entitlements"
  fi
  /usr/bin/codesign --force --sign "$identity" --timestamp=none --entitlements "$signing_entitlements" "$APP_BUNDLE"
}

if [[ ! -d "$APP_BUNDLE" ]]; then
  echo "error: app bundle not found at $APP_BUNDLE" >&2
  exit 1
fi

remove_legacy_chromium_parts

# OPENARC_STAGE_CHROMIUM=0 (OPENARC_STAGE_CEF=0 before) stages no Chromium at all: the app then runs on WebKit or
# Ladybird only (docs/webkit-engine.md), the shell on its own loop.
if [[ "${OPENARC_STAGE_CHROMIUM:-${OPENARC_STAGE_CEF:-1}}" == "0" ]]; then
  openarc_remove_chromium "$APP_BUNDLE"
  rm -f "$CHROMIUM_CREDITS_DEST"
  echo "note: OPENARC_STAGE_CHROMIUM=0; this build carries no Chromium and runs on WebKit or Ladybird only"
else
  stage_chrome_engine
fi
stage_ladybird_engine
stage_gpui_shell
sign_app_bundle
