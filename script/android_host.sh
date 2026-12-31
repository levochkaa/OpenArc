#!/usr/bin/env bash
# Runs the Android app's builds and unit tests on the Linux build host, so the Mac's cores stay free
# (docs/android-app.md). script/android.sh calls it.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HOST="${OPENARC_ANDROID_BUILD_HOST:-${OPENARC_DESKTOP_HOST:-wsl}}"
SSH=(ssh -o ConnectTimeout=5 -o BatchMode=yes)
# Every checkout has a tree of its own there. One nobody built in for this many days goes: each takes gigabytes.
TREES="OpenArcAndroid"
KEEP_DAYS=4
TREE="$TREES/$(basename "$ROOT_DIR")-$(printf '%s' "$ROOT_DIR" | cksum | cut -d' ' -f1)"
# What the build reads (the strings, filter lists and symbols are the Mac's and iOS's).
SOURCES=(Android Core Sources script Desktop/openarc-shell)

JDK_URL="https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_x64_linux_hotspot_21.0.13.1_2.tar.gz"
JDK_SHA256="bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e"
# 0.23.0, as script/rust_env.sh asks.
SCCACHE_URL="https://github.com/mozilla/sccache/releases/download/v0.23.0/sccache-v0.23.0-x86_64-unknown-linux-musl.tar.gz"
SCCACHE_SHA256="14a7dbbc66390341a5107c442d01e2c79b384d9730eaa5e480c7fbb75133fecb"
# Google publishes SHA-1 sums only.
SDK_TOOLS_URL="https://dl.google.com/android/repository/commandlinetools-linux-17093898_latest.zip"
SDK_TOOLS_SHA1="004febf4fc1c08a429c3a8bb9811ce5b48c69652"
SDK_PACKAGES="platform-tools platforms;android-37.2 build-tools;37.0.0 build-tools;36.0.0 ndk;27.2.12479018"

usage() {
  cat <<'USAGE'
Usage: script/android_host.sh COMMAND

  answers              Whether the build host is there and set up.
  setup                Put Java, the Android SDK and NDK and sccache into the home folder there. The SDK's licenses are
                       the ones accepted on this Mac.
  run COMMAND [ARGS]   Copy the sources there, run script/android.sh COMMAND, and bring back what it made.

OPENARC_ANDROID_BUILD_HOST names the host (OPENARC_DESKTOP_HOST, then wsl); it needs Rust from rustup, python3 and unzip.
USAGE
}

setup() {
  local licenses="${ANDROID_HOME:-$HOME/Library/Android/sdk}/licenses"
  [[ -f "$licenses/android-sdk-license" ]] || {
    echo "error: accept the Android SDK's licenses on this Mac first ($licenses)" >&2
    exit 1
  }
  "${SSH[@]}" "$HOST" "mkdir -p Android/Sdk"
  rsync -a "$licenses" "$HOST:Android/Sdk/"
  "${SSH[@]}" "$HOST" bash -s -- "$JDK_URL" "$JDK_SHA256" "$SCCACHE_URL" "$SCCACHE_SHA256" "$SDK_TOOLS_URL" \
    "$SDK_TOOLS_SHA1" "'$SDK_PACKAGES'" <<'REMOTE'
set -euo pipefail
new="$(mktemp -d)"
trap 'rm -rf "$new"' EXIT
tools="$HOME/.local/share/openarc-android"
mkdir -p "$tools" "$HOME/.local/bin"
fetch() { curl -fsSL --retry 3 -o "$new/$3" "$1" && echo "$2  $new/$3" | "$4" --check --quiet; }
if [[ ! -x "$tools/jdk/bin/java" ]]; then
  fetch "$1" "$2" jdk.tar.gz sha256sum
  mkdir "$new/jdk"
  tar -xzf "$new/jdk.tar.gz" -C "$new/jdk" --strip-components 1
  mv "$new/jdk" "$tools/jdk"
fi
if [[ ! -x "$HOME/.local/bin/sccache" ]]; then
  fetch "$3" "$4" sccache.tar.gz sha256sum
  mkdir "$new/sccache"
  tar -xzf "$new/sccache.tar.gz" -C "$new/sccache" --strip-components 1
  install -m 755 "$new/sccache/sccache" "$HOME/.local/bin/sccache"
fi
sdk="$HOME/Android/Sdk"
if [[ ! -x "$sdk/cmdline-tools/latest/bin/sdkmanager" ]]; then
  fetch "$5" "$6" tools.zip sha1sum
  unzip -q "$new/tools.zip" -d "$new"
  mkdir -p "$sdk/cmdline-tools"
  mv "$new/cmdline-tools" "$sdk/cmdline-tools/latest"
fi
read -r -a packages <<< "$7"
JAVA_HOME="$tools/jdk" "$sdk/cmdline-tools/latest/bin/sdkmanager" --sdk_root="$sdk" "${packages[@]}" </dev/null |
  tr '\r' '\n' | grep -vE '^\[|^$' || true
for package in "${packages[@]}"; do
  [[ -d "$sdk/${package//;//}" ]] || { echo "error: $package was not installed" >&2; exit 1; }
done
"$HOME/.cargo/bin/rustup" target add aarch64-linux-android x86_64-linux-android
"$tools/jdk/bin/java" -version 2>&1 | head -1
"$HOME/.local/bin/sccache" --version
REMOTE
}

answers() {
  "${SSH[@]}" "$HOST" 'test -x ~/.local/share/openarc-android/jdk/bin/java' 2>/dev/null
}

run() {
  local words work status=0
  work="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$work'" EXIT
  touch "$work/started"
  echo "android: on $HOST (OPENARC_ANDROID_BUILD_HOST=local builds here)" >&2
  # By content: a changed file gets the host's time, so Cargo and Gradle see it whatever its date here is.
  (cd "$ROOT_DIR" && rsync -rlpz --checksum --delete -R --exclude target --exclude __pycache__ --exclude .git \
    --exclude '/Android/*/build/' --exclude '/Android/build/' --exclude .gradle --exclude .kotlin \
    --exclude local.properties --rsync-path="mkdir -p '$TREE' && rsync" "${SOURCES[@]}" "$HOST:$TREE/")
  words="$(printf ' %q' "$@")"
  # Its other end stays open as long as this script lives, so the host ends the build when somebody kills it here.
  mkfifo "$work/alive"
  exec 8<>"$work/alive"
  # shellcheck disable=SC2029 # expanded here on purpose
  "${SSH[@]}" "$HOST" "cd '$TREE' && touch .used &&
    find .. -mindepth 2 -maxdepth 2 -name .used -mtime +$KEEP_DAYS -printf '%h\\0' | xargs -0 -r rm -rf
    export JAVA_HOME=\$HOME/.local/share/openarc-android/jdk ANDROID_HOME=\$HOME/Android/Sdk
    export PATH=\$HOME/.cargo/bin:\$HOME/.local/bin:\$JAVA_HOME/bin:\$PATH
    export OPENARC_ANDROID_BUILD_HOST=local OPENARC_BUILD_SLOT=1
    { cat >/dev/null; kill -- -\$\$; } <&0 >/dev/null 2>&1 &
    script/android.sh$words </dev/null
    status=\$?
    kill \$! 2>/dev/null
    exit \$status" <&8 || status=$?
  # Tests that failed have reports too; 255 is ssh's own failure.
  if [[ "$status" == 0 || ( "$1" != core && "$status" != 255 ) ]]; then
    bring_back "$1" "$work"
  fi
  # An app that was up to date is as new as this run; script/mobile_ui.sh compares it with the sources' dates.
  if [[ "$status" == 0 && " $* " == *[\ :]assemble* ]]; then
    find "$ROOT_DIR/Android" -path '*/build/outputs/apk/debug/*.apk' -not -path '*chromium*' \
      -exec touch -r "$work/started" {} +
  fi
  return "$status"
}

# What the runs made there. Chromium's modules are built here only, and theirs stay.
bring_back() {
  local command="$1" started="$2/started" list="$2/list" apk
  if [[ "$command" == core ]]; then
    mkdir -p "$ROOT_DIR/.build/rust-core"
    rsync -az --delete "$HOST:$TREE/.build/rust-core/android" "$ROOT_DIR/.build/rust-core/"
    touch -r "$started" "$ROOT_DIR/.build/rust-core/android"
  else
    rsync -az --delete --prune-empty-dirs --out-format=%n --exclude '/*chromium*/' --include '/*/' --include '/*/build/' \
      --include '/*/build/outputs/***' --include '/*/build/reports/***' --include '/*/build/test-results/***' \
      --exclude '*' "$HOST:$TREE/Android/" "$ROOT_DIR/Android/" >"$list"
    while IFS= read -r apk; do
      sign "$ROOT_DIR/Android/$apk"
    done < <(grep '/outputs/apk/debug/[^/]*\.apk$' "$list" || true)
  fi
}

# With this Mac's debug key, which stays here: a device that has the app from this Mac takes the update.
sign() {
  local sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}" java="${JAVA_HOME:-}" key="$HOME/.android/debug.keystore" tools
  [[ -f "$key" ]] || return 0
  tools="$(find "$sdk/build-tools" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -1)"
  [[ -n "$java" ]] || java="$(/usr/libexec/java_home -v 21 2>/dev/null || true)"
  env ${java:+JAVA_HOME="$java"} "$tools/apksigner" -J-enable-native-access=ALL-UNNAMED sign --ks "$key" \
    --ks-pass pass:android --ks-key-alias androiddebugkey --key-pass pass:android "$1"
  rm -f "$1.idsig"
}

command="${1:-}"
[[ $# -gt 0 ]] && shift
case "$command" in
  answers) answers ;;
  setup) setup ;;
  run) run "$@" ;;
  -h | --help) usage ;;
  *)
    usage >&2
    exit 2
    ;;
esac
