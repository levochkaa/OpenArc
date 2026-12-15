#!/usr/bin/env bash
# Called by build.sh local-release after both builds and the Debug tests have passed.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source "$ROOT_DIR/script/bundle_engines.sh"
output="${1:?missing local release directory}"
stage="$(mktemp -d "$output/stage.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
app="$stage/OpenArc.app"
cp -cR "$output/xcode/Build/Products/Release/OpenArc.app" "$app"
OPENARC_RELEASE_WITHOUT_LADYBIRD_ENGINE=0 "$ROOT_DIR/script/release_edition.sh" "$app" full --no-sign
OPENARC_RELEASE_WITHOUT_GPUI_SHELL=0 openarc_check_gpui_shell "$app"
OPENARC_RELEASE_ARCHS=arm64 openarc_check_architectures "$app"

# Prebuilt engines can contain Intel slices. The binaries we just built must be arm64 only.
for binary in Contents/MacOS/OpenArc "$OPENARC_GPUI_SHELL_PATH" Contents/Resources/bin/{openarc,openarc-plugin-host}; do
  if [[ "$(lipo -archs "$app/$binary")" != arm64 ]]; then
    echo "error: expected an arm64-only build of $binary" >&2
    exit 1
  fi
done
"$ROOT_DIR/script/sign_release_app.sh" "$app"
mv "$app" "$output/OpenArc.app"
echo "Local Full release ready at $output/OpenArc.app"
