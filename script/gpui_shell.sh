#!/usr/bin/env bash
# Builds the GPUI desktop shell (Desktop/, docs/gpui-shell.md) and puts it into a built OpenArc.app, where
# `--openarc-ui=gpui` starts it. The AppKit interface stays the app's default.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DESKTOP_DIR="$ROOT_DIR/Desktop"
LIBRARY_NAME="libopenarc_desktop.dylib"

usage() {
  cat <<'EOF'
Usage: script/gpui_shell.sh ACTION [--release]

Actions:
  build        Build the shell: the library the Mac app loads (macOS), the `openarc` executable elsewhere.
  stage APP    Build, copy the library into APP/Contents/Frameworks and sign it and APP again with
               APP's own identity.
  run APP      macOS: make an isolated copy of APP with the shell in it and start it in the background, as
               the engine smoke test does (docs/cef-smoke-test.md): its own bundle id, name, defaults and
               profile (--runtime-suffix=gpui-shell), --no-activate, the mock keychain. Prints the copy's
               main process id. Arguments after -- go to the app. --fresh starts from an empty profile.
  stop         Stop the copy `run` started.
  test         Run the shell's Rust tests.
  check        Build with warnings as errors and run the tests.

--release builds optimized; the default is Cargo's dev profile, which optimizes GPUI anyway.
EOF
}

if ! command -v cargo >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi

action="${1:-}"
shift || true
app=""
profile="debug"
cargo_profile=()
fresh=0
app_arguments=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --fresh) fresh=1 ;;
    --)
      shift
      app_arguments=("$@")
      break
      ;;
    --release)
      profile="release"
      cargo_profile=(--release)
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      if [[ ("$action" == "stage" || "$action" == "run") && -z "$app" ]]; then
        app="$1"
      else
        usage >&2
        exit 2
      fi
      ;;
  esac
  shift
done

# Cargo runs without Xcode's environment, as script/rust_core.sh does.
run_cargo() {
  (cd "$DESKTOP_DIR" && env -u SDKROOT -u IPHONEOS_DEPLOYMENT_TARGET MACOSX_DEPLOYMENT_TARGET=14.0 cargo "$@")
}

build() {
  if [[ "$(uname)" == "Darwin" ]]; then
    run_cargo build -p openarc-desktop --lib ${cargo_profile[@]+"${cargo_profile[@]}"}
  else
    run_cargo build -p openarc-desktop --bin openarc ${cargo_profile[@]+"${cargo_profile[@]}"}
  fi
}

signing_identity() {
  local authority
  authority="$(codesign -dvv "$1" 2>&1 | sed -n 's/^Authority=//p' | head -1)"
  if [[ -n "$authority" ]]; then
    printf '%s\n' "$authority"
  else
    printf '%s\n' "-"
  fi
}

stage() {
  if [[ -z "$app" || ! -d "$app/Contents" ]]; then
    echo "error: stage needs a built OpenArc.app" >&2
    exit 2
  fi
  build
  local library="$DESKTOP_DIR/target/$profile/$LIBRARY_NAME"
  local destination="$app/Contents/Frameworks/$LIBRARY_NAME"
  local identity
  identity="$(signing_identity "$app")"
  mkdir -p "$app/Contents/Frameworks"
  cp "$library" "$destination"
  install_name_tool -id "@rpath/$LIBRARY_NAME" "$destination"
  codesign --force --sign "$identity" --timestamp=none "$destination"
  # The library is part of the app's sealed resources now.
  codesign --force --sign "$identity" --timestamp=none \
    --preserve-metadata=identifier,entitlements,requirements,flags,runtime "$app"
  echo "Staged the GPUI shell in $app; start it with --openarc-ui=gpui"
}

COPY_DIR="$HOME/Library/Caches/OpenArcGPUIShell"
COPY_APP="$COPY_DIR/OpenArcGPUI.app"
COPY_BUNDLE_ID="com.levochkaa.OpenArc.gpuishell"
COPY_NAME="OpenArc GPUI"
COPY_SUFFIX="gpui-shell"

stop_copy() {
  pkill -9 -f "$COPY_APP/Contents/" 2>/dev/null || true
}

run_copy() {
  if [[ -z "$app" || ! -d "$app/Contents" ]]; then
    echo "error: run needs a built OpenArc.app" >&2
    exit 2
  fi
  build
  stop_copy
  rm -rf "$COPY_APP"
  mkdir -p "$COPY_DIR"
  cp -cR "$app" "$COPY_APP"
  local contents="$COPY_APP/Contents"
  rm -f "$contents/embedded.provisionprofile"
  local original_id
  original_id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$contents/Info.plist")"
  plutil -replace CFBundleIdentifier -string "$COPY_BUNDLE_ID" "$contents/Info.plist"
  plutil -replace CFBundleDisplayName -string "$COPY_NAME" "$contents/Info.plist"
  local helper helper_id
  for helper in "$contents"/Frameworks/*Helper*.app; do
    [[ -d "$helper" ]] || continue
    helper_id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$helper/Contents/Info.plist")"
    if [[ "$helper_id" == "$original_id"* ]]; then
      plutil -replace CFBundleIdentifier -string "$COPY_BUNDLE_ID${helper_id#"$original_id"}" "$helper/Contents/Info.plist"
    fi
  done
  cp "$DESKTOP_DIR/target/$profile/$LIBRARY_NAME" "$contents/Frameworks/$LIBRARY_NAME"
  install_name_tool -id "@rpath/$LIBRARY_NAME" "$contents/Frameworks/$LIBRARY_NAME"

  local identity entitlements="$COPY_DIR/entitlements.plist"
  identity="$(security find-identity -v -p codesigning | sed -n 's/.*"\(Apple Development: [^"]*\)".*/\1/p' | head -1)"
  identity="${identity:--}"
  cat > "$entitlements" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>com.apple.security.get-task-allow</key><true/></dict></plist>
PLIST
  for helper in "$contents"/Frameworks/*Helper*.app; do
    [[ -d "$helper" ]] || continue
    codesign --force --sign "$identity" --entitlements "$entitlements" --timestamp=none "$helper"
  done
  codesign --force --sign "$identity" --timestamp=none "$contents/Frameworks/$LIBRARY_NAME"
  codesign --force --sign "$identity" --entitlements "$entitlements" --timestamp=none "$COPY_APP"

  if [[ "$fresh" == 1 ]]; then
    rm -rf "$HOME/Library/Application Support/OpenArc/CEF-$COPY_SUFFIX" \
      "$HOME/Library/Application Support/OpenArc/Session-$COPY_SUFFIX"
  fi
  defaults write "$COPY_BUNDLE_ID" ApplePersistenceIgnoreState -bool YES
  local log="$COPY_DIR/app.log"
  : > "$log"
  # LaunchServices with -g keeps the copy in the background; started from a shell it would come to the front.
  open -g -n -a "$COPY_APP" --stdout "$log" --stderr "$log" --args --openarc-ui=gpui \
    "--runtime-suffix=$COPY_SUFFIX" --no-activate --use-mock-keychain ${app_arguments[@]+"${app_arguments[@]}"}
  local pid=""
  for _ in $(seq 1 100); do
    pid="$(pgrep -f "^$COPY_APP/Contents/MacOS/OpenArc( |$)" | head -1 || true)"
    [[ -n "$pid" ]] && break
    sleep 0.1
  done
  if [[ -z "$pid" ]]; then
    echo "error: the copy did not start; see $log" >&2
    exit 1
  fi
  echo "$pid"
}

case "$action" in
  build) build ;;
  stage) stage ;;
  run) run_copy ;;
  stop) stop_copy ;;
  test) run_cargo test --workspace ${cargo_profile[@]+"${cargo_profile[@]}"} ;;
  check)
    RUSTFLAGS="${RUSTFLAGS:-} -D warnings" run_cargo build --workspace ${cargo_profile[@]+"${cargo_profile[@]}"}
    run_cargo test --workspace ${cargo_profile[@]+"${cargo_profile[@]}"}
    ;;
  *)
    usage >&2
    exit 2
    ;;
esac
