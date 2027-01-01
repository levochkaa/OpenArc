#!/usr/bin/env bash
# Builds OpenArc's Chrome engine (Chrome's own framework or executable with Chromium/engine) from a plain Chromium
# checkout on the Linux build host, and brings the Mac framework to this checkout. See docs/chromium-build.md.
set -euo pipefail

COMMAND="${1:-help}"
[[ $# -gt 0 ]] && shift

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REMOTE_HOST="${OPENARC_BUILD_HOST:-wsl}"
# mac (the app's framework for arm64, the default) or mac-x64 (its x86_64 build, which pull merges in), or linux,
# win or win-arm64: the GPUI shell's Chrome engine (docs/gpui-shell.md), kept on the host. android: the Android app's
# engine (docs/android-engine.md).
ENGINE_TARGET="${OPENARC_CHROME_ENGINE_TARGET:-mac}"
case "$ENGINE_TARGET" in
  mac | mac-x64 | linux | win | win-arm64 | android) ;;
  *) echo "error: OPENARC_CHROME_ENGINE_TARGET is mac, mac-x64, linux, win, win-arm64 or android, not $ENGINE_TARGET" >&2; exit 2 ;;
esac
SUFFIX=""
[[ "$ENGINE_TARGET" == mac ]] || SUFFIX="-$ENGINE_TARGET"
# Relative paths are taken from the remote home directory.
REMOTE_ROOT="${OPENARC_CHROME_ENGINE_REMOTE_ROOT:-chrome-engine$SUFFIX}"
LINUX_ROOT="${OPENARC_CHROME_ENGINE_LINUX_ROOT:-chrome-engine-linux}"
# The arm64 root, whose checkout mac-x64 builds in, and the x86_64 root, whose package pull merges in.
MAC_ROOT="${OPENARC_CHROME_ENGINE_MAC_ROOT:-chrome-engine}"
MAC_X64_ROOT="${OPENARC_CHROME_ENGINE_MAC_X64_ROOT:-chrome-engine-mac-x64}"
TOOLS_ROOT="${OPENARC_ENGINE_TOOLS_ROOT:-chrome-engine-tools}"
TMUX_SESSION="${OPENARC_CHROME_ENGINE_REMOTE_SESSION:-openarc-chrome-engine$SUFFIX}"
# chromium_watch.py's pipeline, which builds every target; manual steps wait for it.
UPDATE_SESSION="openarc-chromium-update"
# The Xcode whose macOS SDK the framework builds against, and whose strip the pull uses.
ENGINE_XCODE="${OPENARC_ENGINE_XCODE:-/Applications/Xcode-26.6.0.app}"
FRAMEWORK="OpenArc Framework.framework"
VERSION_FILE="$ROOT_DIR/Chromium/VERSION"
# This checkout's engine; the app build stages it from here (or from the primary checkout's when this one has none).
EXPORT_DIR="${OPENARC_CHROME_ENGINE_EXPORT:-$ROOT_DIR/ThirdParty/chrome-engine/export}"

remote_path_expr() {
  if [[ "$1" == /* ]]; then
    printf '%s' "$1"
  else
    printf '$HOME/%s' "$1"
  fi
}

remote() {
  ssh "$REMOTE_HOST" "$@"
}

pinned_version() {
  [[ -f "$VERSION_FILE" ]] || { echo "error: no $VERSION_FILE" >&2; exit 1; }
  tr -d '[:space:]' < "$VERSION_FILE"
}

resolve_version() {
  CHROMIUM_TAG="${CHROMIUM_TAG:-$(pinned_version)}"
  echo "Chrome engine ($ENGINE_TARGET) at Chromium $CHROMIUM_TAG"
}

# Takes the target's folder on the host until this script ends: what one checkout copies there must still be there when
# its build reads it. Then whatever runs there must end: with WAIT=1 this waits for it. A command without WAIT leaves its
# tmux session behind, which keeps the next one off.
take_turn() {
  local work root line session said=""
  work="$(mktemp -d)"
  root="$(remote_path_expr "$REMOTE_ROOT")"
  mkfifo "$work/alive" "$work/said"
  # The host lets go when this end closes, however this script ends.
  ssh "$REMOTE_HOST" "mkdir -p \"$root\" && exec 9>\"$root/.openarc-turn.lock\" &&
    { flock -n 9 || { echo waits; flock 9; }; } && echo ready && cat >/dev/null" <"$work/alive" >"$work/said" &
  exec 8>"$work/alive" 7<"$work/said"
  rm -rf "$work"
  while IFS= read -r line <&7; do
    [[ "$line" != ready ]] || break
    echo "Waiting for another checkout's $ENGINE_TARGET engine command on $REMOTE_HOST" >&2
  done
  [[ "$line" == ready ]] || { echo "error: $REMOTE_HOST did not let this command have $REMOTE_ROOT" >&2; exit 1; }
  for session in "$TMUX_SESSION" "$UPDATE_SESSION"; do
    while remote "tmux has-session -t =$session 2>/dev/null"; do
      if [[ "${WAIT:-0}" != 1 || "$session" == "$UPDATE_SESSION" ]]; then
        echo "error: tmux session $session is still running on $REMOTE_HOST; see $0 status" >&2
        exit 1
      fi
      [[ -n "$said" ]] || echo "Waiting for the command that runs in $TMUX_SESSION on $REMOTE_HOST" >&2
      said=1
      sleep 10
    done
  done
}

# The host tools, Chromium/ (the layer, patches, overrides, VERSION) and the headers apply.sh copies, at their
# repository paths so apply.sh runs unchanged. chromium_watch.py's sync pushes the same set from main.
push_tools() {
  local repo="$REMOTE_ROOT/openarc/repo"
  remote "mkdir -p \"$(remote_path_expr "$repo")/script\" \"$(remote_path_expr "$repo")/Sources/Browser/ChromeEngine\" \"$(remote_path_expr "$repo")/Sources/Shared\" \"$(remote_path_expr "$repo")/Desktop/openarc-desktop/windows\""
  rsync -a --delete --exclude .gitkeep --exclude .DS_Store "$ROOT_DIR/Chromium/" "$REMOTE_HOST:$repo/Chromium/"
  rsync -a --delete "$ROOT_DIR/script/chromium_host/" "$REMOTE_HOST:$repo/script/chromium_host/"
  rsync -a "$ROOT_DIR/Sources/Browser/ChromeEngine/BrowserChromeEngine.h" "$REMOTE_HOST:$repo/Sources/Browser/ChromeEngine/"
  rsync -a "$ROOT_DIR/Sources/Shared/BrowserFairPlayBridgeScript.h" "$ROOT_DIR/Sources/Shared/BrowserFormObserverScript.h" \
    "$ROOT_DIR/Sources/Shared/BrowserPasskeyBridgeScript.h" \
    "$ROOT_DIR/Sources/Shared/BrowserProtectedMediaObserverScript.h" \
    "$ROOT_DIR/Sources/Shared/BrowserProtectedVideoBridgeScript.h" \
    "$REMOTE_HOST:$repo/Sources/Shared/"
  # The app's icon, which chrome.exe takes (Chromium/engine/apply.sh).
  rsync -a "$ROOT_DIR/Desktop/openarc-desktop/windows/openarc.ico" "$REMOTE_HOST:$repo/Desktop/openarc-desktop/windows/"
  echo "Pushed Chromium/, script/chromium_host and the engine's headers to $REMOTE_HOST:$repo"
}

# Copies the macOS SDK and Xcode's version.plist into the host's hermetic Xcode (the engine tools root).
push_xcode() {
  local sdks="$ENGINE_XCODE/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs"
  local sdk root
  sdk="MacOSX$(DEVELOPER_DIR="$ENGINE_XCODE/Contents/Developer" xcrun --sdk macosx --show-sdk-version).sdk"
  root="$(remote_path_expr "$TOOLS_ROOT")/xcode_binaries"
  local dest="$TOOLS_ROOT/xcode_binaries/Contents"
  remote "mkdir -p \"$root/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs\" \"$root/Contents/Developer/Toolchains/XcodeDefault.xctoolchain/usr/bin\""
  rsync -t "$ENGINE_XCODE/Contents/version.plist" "$REMOTE_HOST:$dest/version.plist"
  # Times but not permissions: Linux cannot set a symlink's mode, and a changed header time would rebuild the
  # whole tree.
  rsync -rlt --delete "$sdks/MacOSX.sdk/" "$REMOTE_HOST:$dest/Developer/Platforms/MacOSX.platform/Developer/SDKs/$sdk/"
  local link="$root/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk"
  remote "[ \"\$(readlink \"$link\")\" = \"$sdk\" ] || ln -sfn \"$sdk\" \"$link\""
  echo "Pushed $sdk from $ENGINE_XCODE"
}

# Runs an engine_build.sh command in a detached tmux session on the host, so a dropped connection does not stop a
# build. The log ends with "exit <status>".
run_remote() {
  local command="$1"
  local root
  root="$(remote_path_expr "$REMOTE_ROOT")"
  local env="CHROME_ENGINE_TARGET=$ENGINE_TARGET CHROME_ENGINE_ROOT=\"$root\" CHROME_ENGINE_LINUX_ROOT=\"$(remote_path_expr "$LINUX_ROOT")\" CHROME_ENGINE_MAC_ROOT=\"$(remote_path_expr "$MAC_ROOT")\" ENGINE_TOOLS_ROOT=\"$(remote_path_expr "$TOOLS_ROOT")\" CHROMIUM_TAG=$CHROMIUM_TAG"
  [[ -n "${EXTRA_GN_ARGS:-}" ]] && env="$env EXTRA_GN_ARGS='$EXTRA_GN_ARGS'"
  [[ -n "${NINJA_JOBS:-}" ]] && env="$env NINJA_JOBS=$NINJA_JOBS"
  [[ -n "${FORCE_FETCH:-}" ]] && env="$env FORCE_FETCH=$FORCE_FETCH"
  local log="$root/logs/$command.log"
  remote "mkdir -p \"$root/logs\" && ln -sfn \"$command.log\" \"$root/logs/latest.log\" && tmux new-session -d -s $TMUX_SESSION \"$env bash \\\"$root/openarc/repo/script/chromium_host/engine_build.sh\\\" $command > \\\"$log\\\" 2>&1; echo exit \\\$? >> \\\"$log\\\"\""
  echo "Started '$command' on $REMOTE_HOST (tmux $TMUX_SESSION), log $REMOTE_ROOT/logs/$command.log"
  if [[ "${WAIT:-0}" == "1" ]]; then
    wait_remote
  else
    echo "Follow with $0 status, or wait with $0 wait"
  fi
}

status_remote() {
  remote "tail -n ${LINES_SHOWN:-5} \"$(remote_path_expr "$REMOTE_ROOT")/logs/latest.log\""
}

wait_remote() {
  local last
  while true; do
    last="$(remote "tail -n 1 \"$(remote_path_expr "$REMOTE_ROOT")/logs/latest.log\"")"
    case "$last" in
      "exit 0") echo "Remote command finished"; return 0 ;;
      exit\ *) LINES_SHOWN=30 status_remote; echo "error: remote command failed ($last)" >&2; return 1 ;;
    esac
    sleep 10
  done
}

# Local symbols off every Mach-O file of the framework.
strip_framework() {
  local file
  while IFS= read -r -d '' file; do
    if file -b "$file" | grep -q '^Mach-O'; then
      xcrun strip -x "$file"
    fi
  done < <(find "$1" -type f \( -perm -u+x -o -name '*.dylib' \) -print0)
}

# Merges the x86_64 framework in $2 into the arm64 one in $1 (script/universal_merge.py), in place of $1.
universalize() {
  local arm64="$1" x64="$2" merged="$1.universal"
  rm -rf "$merged"
  PATH="$ENGINE_XCODE/Contents/Developer/Toolchains/XcodeDefault.xctoolchain/usr/bin:$PATH" \
    python3 -I "$ROOT_DIR/script/universal_merge.py" "$arm64" "$x64" "$merged"
  rm -rf "$arm64"
  mv "$merged" "$arm64"
}

# The host's x86_64 framework (mac-x64) when it is the Chromium and the layer of the arm64 one in $1, so pull makes a
# universal framework; OPENARC_CHROME_ENGINE_ARCHS=arm64 skips it, and =universal fails without it.
pull_x64() {
  local tmp="$1" wanted="${OPENARC_CHROME_ENGINE_ARCHS:-auto}"
  [[ "$wanted" != arm64 ]] || return 1
  local x64="$tmp/x64"
  mkdir -p "$x64"
  if ! rsync -a "$REMOTE_HOST:$MAC_X64_ROOT/artifacts/dist/" "$x64/" 2>/dev/null || [[ ! -d "$x64/$FRAMEWORK" ]]; then
    [[ "$wanted" == universal ]] && { echo "error: the host has no packaged x86_64 framework ($MAC_X64_ROOT)" >&2; exit 1; }
    echo "note: no x86_64 framework on the host; the engine is arm64 only"
    return 1
  fi
  local reason=""
  [[ -s "$x64/.openarc-layer" && -s "$tmp/.openarc-layer" ]] || reason="a package has no layer hash"
  [[ "$(cat "$x64/.chromium-version" 2>/dev/null)" == "$(cat "$tmp/.chromium-version")" ]] ||
    reason="it is Chromium $(cat "$x64/.chromium-version" 2>/dev/null || echo ?)"
  [[ -n "$reason" || "$(cat "$x64/.openarc-layer" 2>/dev/null)" == "$(cat "$tmp/.openarc-layer" 2>/dev/null)" ]] ||
    reason="it was built from another layer ($(cat "$x64/.openarc-layer" 2>/dev/null || echo ?), arm64 $(cat "$tmp/.openarc-layer" 2>/dev/null || echo ?))"
  if [[ -n "$reason" ]]; then
    [[ "$wanted" == universal ]] && { echo "error: the host's x86_64 framework does not match: $reason" >&2; exit 1; }
    echo "note: the engine is arm64 only; the host's x86_64 framework does not match: $reason"
    return 1
  fi
  return 0
}

# Copies the host's framework, its .chromium-version and Chrome's credits page (about_credits.html) into this
# checkout's export, with the x86_64 framework merged in when the host has a matching one (pull_x64). The framework
# must be the Chromium of Chromium/VERSION.
pull() {
  local tmp
  tmp="$(dirname "$EXPORT_DIR")/.export-pull.tmp"
  rm -rf "$tmp"
  mkdir -p "$tmp"
  rsync -a "$REMOTE_HOST:$REMOTE_ROOT/artifacts/dist/" "$tmp/"
  [[ -d "$tmp/$FRAMEWORK" ]] || { echo "error: the host has no packaged $FRAMEWORK" >&2; exit 1; }
  local built pinned
  built="$(cat "$tmp/.chromium-version" 2>/dev/null || true)"
  pinned="${CHROMIUM_TAG:-$(pinned_version)}"
  if [[ "$built" != "$pinned" ]]; then
    echo "error: the host's engine is Chromium ${built:-?}, Chromium/VERSION is $pinned" >&2
    exit 1
  fi
  if pull_x64 "$tmp"; then
    echo "Merging the x86_64 framework into a universal one"
    universalize "$tmp/$FRAMEWORK" "$tmp/x64/$FRAMEWORK"
  fi
  rm -rf "$tmp/x64"
  DEVELOPER_DIR="$ENGINE_XCODE/Contents/Developer" strip_framework "$tmp/$FRAMEWORK"
  # The host's umask leaves group-writable files, which Sparkle's appcast tool flags in a release.
  chmod -R go-w "$tmp"
  mkdir -p "$EXPORT_DIR"
  rm -rf "$EXPORT_DIR/$FRAMEWORK"
  mv "$tmp/$FRAMEWORK" "$EXPORT_DIR/$FRAMEWORK"
  cp "$tmp/.chromium-version" "$EXPORT_DIR/.chromium-version"
  if [[ -f "$tmp/about_credits.html" ]]; then
    cp "$tmp/about_credits.html" "$EXPORT_DIR/about_credits.html"
  fi
  rm -rf "$tmp"
  echo "Pulled the Chrome engine (Chromium $built, $(lipo -archs "$EXPORT_DIR/$FRAMEWORK/Versions/Current/OpenArc Framework")) into $EXPORT_DIR"
  du -sh "$EXPORT_DIR/$FRAMEWORK"
}

# Android: what the app compiles against and Chromium's credits page. The APKs stay on the host.
pull_android() {
  local folder="$ROOT_DIR/ThirdParty/chrome-engine-android"
  local tmp="$folder/.pull.tmp"
  rm -rf "$tmp"
  mkdir -p "$tmp"
  rsync -a --exclude '*.apk' "$REMOTE_HOST:$REMOTE_ROOT/artifacts/dist/" "$tmp/"
  [[ -f "$tmp/api.jar" ]] || { echo "error: the host has no packaged Android engine" >&2; exit 1; }
  local built pinned
  built="$(cat "$tmp/.chromium-version" 2>/dev/null || true)"
  pinned="${CHROMIUM_TAG:-$(pinned_version)}"
  if [[ "$built" != "$pinned" ]]; then
    echo "error: the host's engine is Chromium ${built:-?}, Chromium/VERSION is $pinned" >&2
    exit 1
  fi
  local file
  for file in "$tmp"/* "$tmp"/.[!.]*; do
    [[ -f "$file" ]] && mv "$file" "$folder/"
  done
  rm -rf "$tmp"
  echo "Pulled the Android engine's API (Chromium $built) into $folder"
}

# Android: Gradle builds the app's libraries (script/android.sh, on the host when it answers), the host puts them and the engine into one APK, which comes back to
# Android/app-chromium/build/OpenArc.apk.
build_android_app() {
  [[ "$ENGINE_TARGET" == android ]] || { echo "error: app is for OPENARC_CHROME_ENGINE_TARGET=android" >&2; exit 2; }
  [[ -f "$ROOT_DIR/ThirdParty/chrome-engine-android/api.jar" ]] || pull_android
  "$ROOT_DIR/script/android.sh" gradle :app-chromium:exportApp
  # It waits whether asked to or not: the APK comes back from there.
  local WAIT=1
  take_turn
  push_tools
  remote "mkdir -p \"$(remote_path_expr "$REMOTE_ROOT")/app-libraries\""
  rsync -rc --delete "$ROOT_DIR/Android/app-chromium/build/export/" "$REMOTE_HOST:$REMOTE_ROOT/app-libraries/"
  run_remote app
  rsync -a "$REMOTE_HOST:$REMOTE_ROOT/artifacts/app/" "$ROOT_DIR/Android/app-chromium/build/"
  echo "$ROOT_DIR/Android/app-chromium/build/OpenArc.apk"
}

case "$COMMAND" in
  push)
    take_turn
    push_tools
    ;;
  xcode)
    push_xcode
    ;;
  fetch | win-toolchain | prepare | apply | gen | build | package | all)
    resolve_version
    take_turn
    push_tools
    run_remote "$COMMAND"
    ;;
  status)
    status_remote
    ;;
  wait)
    wait_remote
    ;;
  app)
    resolve_version
    build_android_app
    ;;
  pull)
    if [[ "$ENGINE_TARGET" == android ]]; then
      pull_android
      exit 0
    fi
    [[ "$ENGINE_TARGET" == mac ]] || { echo "error: a $ENGINE_TARGET engine stays on the host: $REMOTE_ROOT/artifacts/dist (pull with the default target merges mac-x64 in)" >&2; exit 1; }
    pull
    ;;
  help | -h | --help)
    cat <<'EOF'
Usage: ./script/chrome_engine.sh <command>

Builds the Chrome engine from a plain Chromium checkout on the Linux build host,
at the Chromium of Chromium/VERSION: the framework for macOS arm64 (default),
with OPENARC_CHROME_ENGINE_TARGET=mac-x64 for macOS x86_64 (in the arm64
checkout, out dir out/OpenArc_x64), with linux, win or win-arm64 the GPUI shell's
engine, or with android the Android app's.

  xcode          copy the macOS SDK of OPENARC_ENGINE_XCODE to the host's
                 engine tools (once per Xcode; mac only)
  fetch          sync the target's checkout to the tag (the first time about an
                 hour; linux, win and win-arm64 share one checkout)
  win-toolchain  download and pack Microsoft's toolchain (fetch does it when
                 Chromium asks for a new one)
  prepare        cross-build fixes, OpenArc's layer, gn gen
  apply          OpenArc's layer, overrides and patches (Chromium/engine/apply.sh)
  gen            gn gen
  build          apply, then build (incremental)
  package        put the engine in the host's artifacts/dist
  all            prepare, build and package
  status         last lines of the running command's log
  wait           wait until the running command ends
  pull           mac: copy the framework to ThirdParty/chrome-engine/export in
                 this checkout, where the app build stages it from; universal
                 when the host has a mac-x64 package of the same Chromium and
                 layer; android: copy the engine's Java API, which the app
                 compiles against, to ThirdParty/chrome-engine-android
  app            android: build the app's libraries and OpenArc.apk with them
                 and the engine on the host, and copy the APK to
                 Android/app-chromium/build

Remote commands push Chromium/, script/chromium_host and the engine's headers
first and run in tmux (openarc-chrome-engine[-mac-x64|-linux|-win|-win-arm64|-android]); set
WAIT=1 to wait.
They refuse to start while the update pipeline (chromium_watch.py) runs.

Environment:
  OPENARC_BUILD_HOST                  ssh host (default wsl)
  OPENARC_CHROME_ENGINE_TARGET        mac (default), mac-x64, linux, win, win-arm64
                                      or android
  OPENARC_CHROME_ENGINE_REMOTE_ROOT   the target's root on the host (default
                                      ~/chrome-engine, ~/chrome-engine-mac-x64,
                                      ~/chrome-engine-linux, ~/chrome-engine-win,
                                      ~/chrome-engine-win-arm64,
                                      ~/chrome-engine-android)
  OPENARC_CHROME_ENGINE_ARCHS         pull: auto (default: universal when the
                                      host's x86_64 build matches), arm64, or
                                      universal (fail without a matching one)
  OPENARC_ENGINE_TOOLS_ROOT           depot_tools, hermetic Xcode, Windows
                                      toolchain (default ~/chrome-engine-tools)
  OPENARC_ENGINE_XCODE                Xcode with the SDK and strip (default
                                      Xcode 26.6)
  OPENARC_CHROME_ENGINE_EXPORT        where pull puts the framework (default
                                      ThirdParty/chrome-engine/export here)
  CHROMIUM_TAG                        build another Chromium than
                                      Chromium/VERSION
  FORCE_FETCH=1                       sync a checkout already at the tag
  EXTRA_GN_ARGS                       extra lines for args.gn
  NINJA_JOBS                          parallel build jobs on the host; by
                                      default autoninja's, one per core
EOF
    ;;
  *)
    echo "error: unknown command '$COMMAND'" >&2
    exit 2
    ;;
esac
