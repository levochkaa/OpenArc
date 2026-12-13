#!/usr/bin/env bash
# Stages the page engines into OpenArc.app after Xcode built it, then signs the bundle: the Chrome engine (Chrome's
# framework with OpenArc's layer, Chromium/engine) and Chromium's credits, the Ladybird engine and the GPUI shell's
# library, each when its export exists. WebKit is the system's. Usage: stage_engines.sh [APP_BUNDLE].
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
  rm -rf "$CHROME_ENGINE_DEST"
  rm -f "$CHROMIUM_CREDITS_DEST"
  local export_dir source
  export_dir="$(chrome_engine_export)"
  source="$export_dir/$CHROME_ENGINE_NAME"
  if [[ ! -d "$source" ]]; then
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
  openarc_check_chrome_security "$source"
  mkdir -p "$APP_FRAMEWORKS_DIR" "$APP_RESOURCES_DIR"
  # A clone on APFS: the framework is several hundred megabytes.
  cp -cR "$source" "$CHROME_ENGINE_DEST" 2>/dev/null || ditto "$source" "$CHROME_ENGINE_DEST"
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
  rm -rf "$LADYBIRD_ENGINE_DEST"
  if [[ "${OPENARC_STAGE_LADYBIRD_ENGINE:-1}" == "0" ]]; then
    return
  fi
  local source
  source="$(ladybird_engine_export)/$LADYBIRD_ENGINE_NAME"
  if [[ ! -d "$source" ]]; then
    echo "note: no Ladybird engine at $source; Settings shows it as missing"
    return
  fi
  mkdir -p "$APP_FRAMEWORKS_DIR"
  cp -cR "$source" "$LADYBIRD_ENGINE_DEST" 2>/dev/null || ditto "$source" "$LADYBIRD_ENGINE_DEST"
}

# The GPUI shell's library (docs/gpui-shell.md), which ./build.sh build builds first with script/gpui_shell.sh: the
# debug profile's for a Debug app, the release profile's, stripped, for a Release one. OPENARC_GPUI_SHELL_LIBRARY
# names another; OPENARC_STAGE_GPUI_SHELL=0 leaves it out. A build without it draws with AppKit only, and Settings
# shows the interface as missing.
stage_gpui_shell() {
  rm -f "$GPUI_SHELL_DEST"
  if [[ "${OPENARC_STAGE_GPUI_SHELL:-1}" == "0" ]]; then
    return
  fi
  local source="${OPENARC_GPUI_SHELL_LIBRARY:-}" profile=()
  [[ "$APP_CONFIGURATION" != "Release" ]] || profile=(--release)
  if [[ -z "$source" ]]; then
    source="$("$ROOT_DIR/script/gpui_shell.sh" library ${profile[@]+"${profile[@]}"})"
  fi
  if [[ ! -f "$source" ]]; then
    echo "note: no GPUI shell at $source; this build draws with AppKit only (script/gpui_shell.sh build" \
      "${profile[*]:-} builds it)" | tr -s ' '
    return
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
  local file
  for file in "$LADYBIRD_ENGINE_DEST/Versions/A/Libraries/"*.dylib; do
    [[ -e "$file" ]] || continue
    /usr/bin/codesign --force --sign "$identity" --timestamp=none "$file"
  done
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
  if [[ -d "$CHROME_ENGINE_DEST" ]]; then
    /usr/bin/codesign --force --deep --sign "$identity" --timestamp=none "$CHROME_ENGINE_DEST"
  fi
  sign_ladybird_engine "$identity"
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
# Ladybird only (docs/webkit-engine.md), as a Mac App Store build must.
if [[ "${OPENARC_STAGE_CHROMIUM:-${OPENARC_STAGE_CEF:-1}}" == "0" ]]; then
  openarc_remove_chromium "$APP_BUNDLE"
  rm -f "$CHROMIUM_CREDITS_DEST"
  # Nor the GPUI shell: such a build is the Mac App Store's, with AppKit only.
  rm -f "$GPUI_SHELL_DEST"
  echo "note: OPENARC_STAGE_CHROMIUM=0; this build carries no Chromium and runs on WebKit or Ladybird only"
  stage_ladybird_engine
  sign_app_bundle
  exit 0
fi

stage_chrome_engine
stage_ladybird_engine
stage_gpui_shell
sign_app_bundle
