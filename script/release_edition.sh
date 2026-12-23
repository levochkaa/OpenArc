#!/usr/bin/env bash
# Turns a copy of a full Release OpenArc.app into one release edition (docs/releasing.md): removes the engines the
# edition leaves out and writes OpenArcEdition into Info.plist, which the app sends with its update checks so it keeps
# updating within its edition. It changes APP in place; give it a copy. --arch arm64 or x86_64 also cuts a universal
# bundle down to that architecture.
#
# The bundle is then signed again with the identity of its current signature (ad hoc when it has none): only the app
# itself, which keeps the nested code's signatures, or with --arch, which breaks those, the nested code too.
# --sign IDENTITY names another identity, and --no-sign leaves signing to the caller, as script/sign_release_app.sh does
# for a release.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=script/bundle_engines.sh
source "$ROOT_DIR/script/bundle_engines.sh"

usage() {
  printf 'Usage: %s APP_BUNDLE EDITION [--arch ARCH] [--sign IDENTITY | --no-sign]\n' "$0" >&2
  printf 'Editions: %s\n' "${OPENARC_EDITIONS[*]}" >&2
  exit 2
}

[[ $# -ge 2 ]] || usage
app="$1"
edition="$2"
shift 2
sign=current
identity=""
arch=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch)
      arch="${2:-}"
      openarc_arch_title "$arch" >/dev/null || usage
      shift 2
      ;;
    --sign)
      sign=identity
      identity="${2:-}"
      [[ -n "$identity" ]] || usage
      shift 2
      ;;
    --no-sign)
      sign=none
      shift
      ;;
    *)
      usage
      ;;
  esac
done

if ! openarc_is_edition "$edition"; then
  echo "error: unknown edition '$edition' (expected one of: ${OPENARC_EDITIONS[*]})" >&2
  exit 2
fi
if [[ ! -d "$app" ]]; then
  echo "error: app bundle not found at $app" >&2
  exit 1
fi

openarc_check_edition_parts "$app" "$edition"

if [[ "$sign" == current ]]; then
  identity="$(/usr/bin/codesign -dvv "$app" 2>&1 | sed -n 's/^Authority=//p' | head -n 1)"
  identity="${identity:--}"
fi

if ! openarc_edition_has "$edition" chrome; then
  openarc_remove_chromium "$app"
fi
if ! openarc_edition_has "$edition" ladybird; then
  rm -rf "${app:?}/$OPENARC_LADYBIRD_ENGINE_PATH"
fi

# After the engines the edition leaves out are gone, so they are not cut for nothing.
if [[ -n "$arch" ]]; then
  openarc_thin_bundle "$app" "$arch"
fi

info_plist="$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :OpenArcEdition $edition" "$info_plist" 2>/dev/null ||
  /usr/libexec/PlistBuddy -c "Add :OpenArcEdition string $edition" "$info_plist"
# The Ladybird edition needs the macOS Ladybird needs (14.4, above the app's 13.0): on an older Mac it would run only
# WebKit, the WebKit edition's whole. Sparkle's generate_appcast copies LSMinimumSystemVersion into the appcast, so
# updates there skip the edition too; Settings leaves it out there (core_edition_minimum_system_version).
if [[ "$edition" == ladybird ]]; then
  engine_minimum="$(xcrun vtool -show-build "$app/$OPENARC_LADYBIRD_ENGINE_PATH/OpenArc Ladybird" |
    awk '/minos/ { print $2; exit }')"
  app_minimum="$(/usr/libexec/PlistBuddy -c "Print :LSMinimumSystemVersion" "$info_plist")"
  if [[ -n "$engine_minimum" && "$(printf '%s\n' "$app_minimum" "$engine_minimum" | sort -V | tail -n 1)" != "$app_minimum" ]]; then
    /usr/libexec/PlistBuddy -c "Set :LSMinimumSystemVersion $engine_minimum" "$info_plist"
  fi
fi
# A stapled notarization ticket names the old signature; script/sign_release_app.sh --notarize staples a new one.
rm -f "$app/Contents/CodeResources"

if [[ "$sign" != none ]]; then
  sign_args=(--force --sign "$identity" --timestamp=none "--preserve-metadata=entitlements,flags,runtime")
  if [[ -n "$arch" ]]; then
    sign_args+=(--deep)
  fi
  /usr/bin/codesign "${sign_args[@]}" "$app"
  /usr/bin/codesign --verify --deep --strict "$app"
  if [[ "$identity" == "-" ]]; then
    echo "Signed $app ad hoc"
  else
    echo "Signed $app with $identity"
  fi
fi

printf 'Edition %s%s: %s\n' "$edition" "${arch:+ for $arch}" "$app"
