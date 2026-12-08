#!/usr/bin/env bash
# The chat's agent: a pinned release of pi (https://github.com/earendil-works/pi), fetched once into the
# build cache every checkout shares, and copied into the app as Contents/Resources/ChatAgent.
#
#   script/chat_agent.sh fetch                 download and check the pinned release
#   script/chat_agent.sh stage <app> [identity] copy it into an app bundle and sign it
#
# See docs/chat.md.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PI_VERSION="1.8.0"
PI_ARCHIVE="pi-darwin-arm64.tar.gz"
PI_SHA256="d5e34f47eea56ec0aad6ef1a3bebb7256dc33392cae5b642f51a35a8443604c4"
PI_URL="https://github.com/earendil-works/pi/releases/download/v$PI_VERSION/$PI_ARCHIVE"
CACHE_ROOT="${OPENARC_CHAT_AGENT_CACHE:-$HOME/Library/Caches/OpenArcBuild/chat-agent}"
PI_DIR="$CACHE_ROOT/pi-$PI_VERSION"

fetch() {
  if [[ -x "$PI_DIR/pi/pi" ]]; then
    return
  fi
  mkdir -p "$CACHE_ROOT"
  local work
  work="$(mktemp -d "$CACHE_ROOT/.fetch.XXXXXX")"
  trap 'rm -rf "$work"' RETURN
  echo "Fetching pi $PI_VERSION" >&2
  /usr/bin/curl --fail --location --silent --show-error --output "$work/$PI_ARCHIVE" "$PI_URL"
  local sum
  sum="$(/usr/bin/shasum -a 256 "$work/$PI_ARCHIVE" | cut -d' ' -f1)"
  if [[ "$sum" != "$PI_SHA256" ]]; then
    echo "error: $PI_ARCHIVE has SHA-256 $sum, expected $PI_SHA256" >&2
    exit 1
  fi
  mkdir -p "$work/out"
  /usr/bin/tar -xzf "$work/$PI_ARCHIVE" -C "$work/out"
  if [[ ! -x "$work/out/pi/pi" ]]; then
    echo "error: $PI_ARCHIVE has no pi/pi" >&2
    exit 1
  fi
  rm -rf "$PI_DIR"
  mv "$work/out" "$PI_DIR"
}

stage() {
  local app="${1:?missing app bundle path}"
  local identity="${2:--}"
  fetch
  local destination="$app/Contents/Resources/ChatAgent"
  rm -rf "$destination"
  mkdir -p "$destination"
  # The program and the files it reads next to itself; its docs and examples stay out.
  local item
  for item in pi package.json native photon_rs_bg.wasm theme assets export-html; do
    if [[ -e "$PI_DIR/pi/$item" ]]; then
      /usr/bin/ditto "$PI_DIR/pi/$item" "$destination/$item"
    fi
  done
  /usr/bin/ditto "$ROOT_DIR/Support/ChatAgent/extensions" "$destination/extensions"
  if [[ "${CODE_SIGNING_ALLOWED:-YES}" == "NO" ]]; then
    return
  fi
  local options=()
  if [[ "$identity" != "-" ]]; then
    options=(--timestamp=none --options runtime)
  fi
  while IFS= read -r -d '' addon; do
    /usr/bin/codesign --force --sign "$identity" "${options[@]}" "$addon"
  done < <(find "$destination/native" -name '*.node' -print0)
  /usr/bin/codesign --force --sign "$identity" "${options[@]}" \
    --entitlements "$ROOT_DIR/Support/OpenArcChatAgent.entitlements" "$destination/pi"
}

case "${1:-}" in
  fetch) fetch ;;
  stage) shift; stage "$@" ;;
  path) fetch; printf '%s\n' "$PI_DIR/pi" ;;
  *)
    echo "usage: $0 fetch | stage <app> [identity] | path" >&2
    exit 2
    ;;
esac
