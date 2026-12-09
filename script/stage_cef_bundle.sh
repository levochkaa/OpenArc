#!/usr/bin/env bash
set -euo pipefail

CEF_CONFIGURATION="${1:-Release}"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CEF_ROOT="$ROOT_DIR/ThirdParty/cef/current"
CHROMIUM_FORK_MARKER="$CEF_ROOT/.openarc-chromium-fork"
APP_CONFIGURATION="${CONFIGURATION:-Debug}"
DEFAULT_PRODUCTS_DIR="$ROOT_DIR/.build/xcode/Build/Products/$APP_CONFIGURATION"
APP_BUNDLE="${2:-$DEFAULT_PRODUCTS_DIR/OpenArc.app}"
HELPER_BUNDLE="${3:-$DEFAULT_PRODUCTS_DIR/OpenArc Helper.app}"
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
CEF_FRAMEWORK_SOURCE="$CEF_ROOT/$CEF_CONFIGURATION/Chromium Embedded Framework.framework"
# shellcheck source=script/bundle_engines.sh
source "$ROOT_DIR/script/bundle_engines.sh"
CEF_FRAMEWORK_DEST="$APP_BUNDLE/$OPENARC_CEF_FRAMEWORK_PATH"
SPARKLE_FRAMEWORK_DEST="$APP_FRAMEWORKS_DIR/Sparkle.framework"
SENTRY_FRAMEWORK_DEST="$APP_FRAMEWORKS_DIR/Sentry.framework"
HELPER_DEST="$APP_BUNDLE/$OPENARC_CEF_HELPER_PATH"
CHROME_ENGINE_NAME="$(basename "$OPENARC_CHROME_ENGINE_PATH")"
CHROME_ENGINE_DEST="$APP_BUNDLE/$OPENARC_CHROME_ENGINE_PATH"
LADYBIRD_ENGINE_NAME="$(basename "$OPENARC_LADYBIRD_ENGINE_PATH")"
LADYBIRD_ENGINE_DEST="$APP_BUNDLE/$OPENARC_LADYBIRD_ENGINE_PATH"
RESOURCE_HELPER_DEST="$APP_BUNDLE/$OPENARC_CEF_RESOURCE_HELPER_PATH"
GPUI_SHELL_DEST="$APP_BUNDLE/$OPENARC_GPUI_SHELL_PATH"
HELPER_VARIANTS=()
for helper_variant in "${OPENARC_CEF_HELPER_VARIANT_PATHS[@]}"; do
  HELPER_VARIANTS+=("$APP_BUNDLE/$helper_variant")
done

validate_cef_configuration() {
  case "$CEF_CONFIGURATION" in
    Debug|Release)
      ;;
    *)
      echo "error: unsupported CEF runtime configuration '$CEF_CONFIGURATION' (expected Debug or Release)" >&2
      exit 2
      ;;
  esac
}

move_root_dylibs_to_version() {
  local framework_root="$1"
  local version_root="$2"
  local dylib

  while IFS= read -r -d '' dylib; do
    local destination="$version_root/$(basename "$dylib")"
    if [[ ! -e "$dylib" ]]; then
      continue
    fi

    if ! mv "$dylib" "$destination"; then
      if [[ -e "$destination" && ! -e "$dylib" ]]; then
        continue
      fi

      return 1
    fi
  done < <(find "$framework_root" -maxdepth 1 -type f -name "*.dylib" -print0)
}

create_versioned_cef_framework() {
  local framework_root="$1"
  local versions_dir="$framework_root/Versions"
  local version_root="$versions_dir/A"

  if [[ -d "$version_root" ]]; then
    move_root_dylibs_to_version "$framework_root" "$version_root"
    return
  fi

  mkdir -p "$version_root"
  mv "$framework_root/Chromium Embedded Framework" "$version_root/Chromium Embedded Framework"
  mv "$framework_root/Libraries" "$version_root/Libraries"
  mv "$framework_root/Resources" "$version_root/Resources"

  ln -sfn A "$versions_dir/Current"
  ln -sfn "Versions/Current/Chromium Embedded Framework" "$framework_root/Chromium Embedded Framework"
  ln -sfn "Versions/Current/Libraries" "$framework_root/Libraries"
  ln -sfn "Versions/Current/Resources" "$framework_root/Resources"

  move_root_dylibs_to_version "$framework_root" "$version_root"
}

create_helper_variant() {
  local name_suffix="$1"
  local bundle_suffix="$2"
  local app_name="OpenArc Helper${name_suffix}"
  local variant_bundle="$APP_FRAMEWORKS_DIR/${app_name}.app"
  local variant_binary_dir="$variant_bundle/Contents/MacOS"
  local variant_binary="$variant_binary_dir/${app_name}"
  local base_binary="$variant_binary_dir/OpenArc Helper"
  local plist="$variant_bundle/Contents/Info.plist"

  rm -rf "$variant_bundle"
  ditto "$HELPER_BUNDLE" "$variant_bundle"
  mv "$base_binary" "$variant_binary"

  /usr/libexec/PlistBuddy -c "Set :CFBundleDisplayName $app_name" "$plist"
  /usr/libexec/PlistBuddy -c "Set :CFBundleExecutable $app_name" "$plist"
  /usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier com.levochkaa.OpenArc.helper${bundle_suffix}" "$plist"
  /usr/libexec/PlistBuddy -c "Set :CFBundleName $app_name" "$plist"

  # macOS sets one default notification style per bundle. As in Chromium, the
  # main app shows banners and this helper shows notifications that stay until
  # dismissed, under the app's own name.
  if [[ "$name_suffix" == " (Alerts)" ]]; then
    /usr/libexec/PlistBuddy -c "Set :CFBundleDisplayName OpenArc" "$plist"
    /usr/libexec/PlistBuddy -c "Add :NSUserNotificationAlertStyle string alert" "$plist"
  fi
}

# The Chrome engine's framework (script/chrome_engine.sh export), from this checkout or the primary one.
# A build without it runs on CEF only, and Settings shows the engine as missing.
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

stage_chrome_engine() {
  rm -rf "$CHROME_ENGINE_DEST"
  if [[ "${OPENARC_STAGE_CHROME_ENGINE:-1}" == "0" ]]; then
    return
  fi
  local source
  source="$(chrome_engine_export)/$CHROME_ENGINE_NAME"
  if [[ ! -d "$source" ]]; then
    echo "note: no Chrome engine at $source; this build runs on CEF only"
    return
  fi
  # Both engines open one profile, so the engine never runs a Chromium other than CEF's: an older one would
  # open a profile a newer Chromium wrote. script/chrome_engine.sh pull records the version it built.
  local engine_version cef_version header="$CEF_ROOT/include/cef_version.h"
  engine_version="$(cat "$(dirname "$source")/.chromium-version" 2>/dev/null || true)"
  cef_version="$(for part in MAJOR MINOR BUILD PATCH; do
    sed -n "s/^#define CHROME_VERSION_$part \([0-9]*\).*/\1/p" "$header" | head -n 1
  done | paste -sd. -)"
  if [[ -z "$engine_version" || "$engine_version" != "$cef_version" ]]; then
    echo "note: the Chrome engine is Chromium ${engine_version:-unknown}, CEF is $cef_version; this build runs on" \
      "CEF only until ./script/chrome_engine.sh rebuilds it"
    return
  fi
  # A clone on APFS: the framework is several hundred megabytes.
  cp -cR "$source" "$CHROME_ENGINE_DEST" 2>/dev/null || ditto "$source" "$CHROME_ENGINE_DEST"
}

# The Ladybird engine's framework (script/ladybird_engine.sh pull), from this checkout or the primary one. It needs
# no Chromium, so a build without CEF carries it too. A build without it shows the engine as missing in Settings.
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

  # The CEF runtime is copied after Xcode's normal dependency processing, so
  # seal nested code here using the active Xcode identity when available.
  # A WebKit-only bundle carries none of the Chromium parts.
  local chromium_part
  for chromium_part in "$CEF_FRAMEWORK_DEST" "$CHROME_ENGINE_DEST" "$HELPER_DEST" "${HELPER_VARIANTS[@]}"; do
    if [[ -d "$chromium_part" ]]; then
      /usr/bin/codesign --force --deep --sign "$identity" --timestamp=none "$chromium_part"
    fi
  done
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

validate_cef_configuration

if [[ ! -d "$APP_BUNDLE" ]]; then
  echo "error: app bundle not found at $APP_BUNDLE" >&2
  exit 1
fi

if [[ ! -d "$HELPER_BUNDLE" ]]; then
  echo "error: helper bundle not found at $HELPER_BUNDLE" >&2
  exit 1
fi

# OPENARC_STAGE_CEF=0 stages no Chromium at all: the app then runs on WebKit only (docs/webkit-engine.md), as a
# Mac App Store build must.
if [[ "${OPENARC_STAGE_CEF:-1}" == "0" ]]; then
  openarc_remove_chromium "$APP_BUNDLE"
  # Nor the GPUI shell: such a build is the Mac App Store's, with AppKit only.
  rm -f "$GPUI_SHELL_DEST"
  echo "note: OPENARC_STAGE_CEF=0; this build carries no Chromium and runs on WebKit or Ladybird only"
  stage_ladybird_engine
  sign_app_bundle
  exit 0
fi

if [[ ! -f "$CHROMIUM_FORK_MARKER" ]]; then
  echo "error: OpenArc Chromium fork marker not found at $CHROMIUM_FORK_MARKER" >&2
  echo "Run ./script/chromium_source.sh package $CEF_CONFIGURATION first, then ./script/chromium.sh root $CEF_CONFIGURATION." >&2
  exit 1
fi

if [[ ! -d "$CEF_FRAMEWORK_SOURCE" ]]; then
  echo "error: CEF framework not found at $CEF_FRAMEWORK_SOURCE" >&2
  echo "Run ./script/chromium_source.sh package $CEF_CONFIGURATION first, then ./script/chromium.sh root $CEF_CONFIGURATION." >&2
  exit 1
fi

if [[ ! -f "$CEF_ROOT/CREDITS.html" ]]; then
  echo "error: CEF credits not found at $CEF_ROOT/CREDITS.html" >&2
  echo "Run ./script/chromium_source.sh package $CONFIGURATION first, then ./script/chromium.sh root $CONFIGURATION." >&2
  exit 1
fi

mkdir -p "$APP_FRAMEWORKS_DIR"
mkdir -p "$APP_RESOURCES_DIR"
rm -rf "$CEF_FRAMEWORK_DEST" "$HELPER_DEST"
rm -rf "$RESOURCE_HELPER_DEST"
rm -rf "${HELPER_VARIANTS[@]}"

ditto "$CEF_FRAMEWORK_SOURCE" "$CEF_FRAMEWORK_DEST"
create_versioned_cef_framework "$CEF_FRAMEWORK_DEST"
/usr/bin/python3 "$(dirname "$0")/brand_cef_resources.py" "$CEF_FRAMEWORK_DEST" OpenArc
ditto "$HELPER_BUNDLE" "$HELPER_DEST"
ditto "$CEF_ROOT/CREDITS.html" "$APP_BUNDLE/$OPENARC_CEF_CREDITS_PATH"
# The export comes from the build host with group write; Sparkle warns on irregular modes.
chmod 644 "$APP_BUNDLE/$OPENARC_CEF_CREDITS_PATH"

create_helper_variant " (Alerts)" ".alerts"
create_helper_variant " (GPU)" ".gpu"
create_helper_variant " (Plugin)" ".plugin"
create_helper_variant " (Renderer)" ".renderer"

stage_chrome_engine
stage_ladybird_engine
stage_gpui_shell
sign_app_bundle
