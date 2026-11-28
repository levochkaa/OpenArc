#!/usr/bin/env bash
# Turns a copy of a full Release OpenArc.app into one release edition (docs/releasing.md): removes the engines the
# edition leaves out and writes OpenArcEdition into Info.plist, which the app sends with its update checks so it keeps
# updating within its edition. It changes APP in place; give it a copy.
#
# The bundle is then signed again: by default only the app itself, with the identity of its current signature (ad
# hoc when it has none), which keeps the nested code's signatures; --sign IDENTITY names another one, and --no-sign
# leaves signing to the caller, as script/sign_release_app.sh does for a release.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=script/bundle_engines.sh
source "$ROOT_DIR/script/bundle_engines.sh"

usage() {
  printf 'Usage: %s APP_BUNDLE EDITION [--sign IDENTITY | --no-sign]\n' "$0" >&2
  printf 'Editions: %s\n' "${OPENARC_EDITIONS[*]}" >&2
  exit 2
}

[[ $# -ge 2 ]] || usage
app="$1"
edition="$2"
shift 2
sign=current
identity=""
while [[ $# -gt 0 ]]; do
  case "$1" in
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

if ! openarc_edition_has "$edition" cef; then
  openarc_remove_chromium "$app"
elif ! openarc_edition_has "$edition" chrome; then
  rm -rf "${app:?}/$OPENARC_CHROME_ENGINE_PATH"
fi
if ! openarc_edition_has "$edition" ladybird; then
  rm -rf "${app:?}/$OPENARC_LADYBIRD_ENGINE_PATH"
fi

info_plist="$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :OpenArcEdition $edition" "$info_plist" 2>/dev/null ||
  /usr/libexec/PlistBuddy -c "Add :OpenArcEdition string $edition" "$info_plist"
# A stapled notarization ticket names the old signature; script/sign_release_app.sh --notarize staples a new one.
rm -f "$app/Contents/CodeResources"

if [[ "$sign" != none ]]; then
  /usr/bin/codesign --force --sign "$identity" --timestamp=none --preserve-metadata=entitlements,flags,runtime "$app"
  /usr/bin/codesign --verify --deep --strict "$app"
  if [[ "$identity" == "-" ]]; then
    echo "Signed $app ad hoc"
  else
    echo "Signed $app with $identity"
  fi
fi

printf 'Edition %s: %s\n' "$edition" "$app"
