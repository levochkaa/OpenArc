#!/usr/bin/env bash
# Builds the GPUI desktop shell (Desktop/, docs/gpui-shell.md), the app's interface on every system. ./build.sh build
# runs `build` and the app's build stages the library; `stage` puts it into a built OpenArc.app in place.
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
               the engine smoke test does (docs/smoke-test.md): its own bundle id, name, defaults and
               profile (--runtime-suffix=gpui-shell), --no-activate, the mock keychain, and a virtual display of
               its own (script/own_display.py), so nothing of it shows on the person's screens. Prints the copy's
               main process id. Other checks with such a display wait until `stop`. --show opens the copy on the
               person's screen, for a copy they want to look at. Arguments after -- go to the app. --fresh starts
               from an empty profile.
               --arch x86_64 starts the universal app's Intel slice (under Rosetta on Apple silicon); with
               --release, whose library is universal.
  stop         Stop the copy `run` started; its display goes with it.
  windows-build  Cross-build the Windows shell on the Linux build host (OPENARC_DESKTOP_HOST, default wsl) with
               cargo-xwin and lay it out with the Chrome engine and Ladybird on the Windows disk (OPENARC_WINDOWS_DIR,
               default /mnt/c/Users/lev/OpenArcGPUI as the build host sees it). OPENARC_WINDOWS_ARCH=arm64 builds
               for Windows on ARM instead of x64 and only compiles: the laptop cannot run it.
  windows-package DIR  The same, optimized, as a fresh layout in DIR on the build host, for
               script/release_windows.sh; OPENARC_MARKETING_VERSION, OPENARC_BUILD_NUMBER, OPENARC_UPDATE_PUBLIC_KEY
               and OPENARC_APP_ID reach the build there. OPENARC_WINDOWS_ARCH (x64, the default, or arm64) picks
               the processor, with that processor's Chrome engine and, on x64 only, Ladybird.
  linux-build  Build the Linux shell on the Linux build host and lay it out with the Chrome engine and Ladybird
               in ~/openarc-desktop/linux there.
  linux-run    Start it there on a virtual X display (Xvfb :91, or DISPLAY=:0 with --wslg for WSLg's real
               window), logging to openarc-shell.log beside it; linux-shot PNG and linux-stop follow.
  windows-run  Start that build in the Windows user's desktop session over `ssh win`, in the background
               (--no-activate), logging to openarc-shell.log beside it; windows-shot PNG, windows-close (as
               its close button) and windows-stop (ends the process) follow.
  test         Run the shell's Rust tests.
  check        Build with warnings as errors and run the tests.
  ui-check     Build the windowless check of the interface (Desktop/openarc-shell/src/ui_check.rs) and print its
               program's path; script/ui_journeys.py --windowless builds and runs it.
  library      Print the path of the library the last macOS `build` made.

On a Mac, a dev build compiles here, at a low priority: an edit costs seconds, and a new checkout takes GPUI and the
crates from the compile cache all checkouts share (script/rust_env.sh). A --release build compiles on the Linux build
host when it answers (cross to aarch64-apple-darwin with Chromium's clang and the Mac SDK of the Chrome engine's tree),
in a tree at the same path as this checkout, so the Mac's cores stay free; the library comes back to
Desktop/target/remote. OPENARC_GPUI_BUILD_HOST=local or HOST builds both kinds here or there; tests built there come
back and run here.
  credits      Rewrite the shell's Rust crates section of Sources/Browser/Resources/Credits.html (after a crate
               update or a new GPUI).

--release builds optimized; the default is Cargo's dev profile, which optimizes GPUI anyway. On macOS a --release
build is universal (arm64 and x86_64, merged with lipo), a dev one for this Mac; OPENARC_MAC_ARCHS ("arm64",
"arm64 x86_64") picks the architectures.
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
show=0
run_arch=""
app_arguments=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --fresh) fresh=1 ;;
    --show) show=1 ;;
    --arch)
      run_arch="${2:-}"
      shift
      ;;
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
      if [[ ("$action" == "stage" || "$action" == "run" || "$action" == *-shot || "$action" == windows-package) &&
        -z "$app" ]]; then
        app="$1"
      else
        usage >&2
        exit 2
      fi
      ;;
  esac
  shift
done

# The oldest macOS the library runs on.
MACOS_MINIMUM="13.0"

# shellcheck source=script/rust_env.sh
source "$ROOT_DIR/script/rust_env.sh"
# shellcheck source=script/build_slot.sh
source "$ROOT_DIR/script/build_slot.sh"

# Cargo runs without Xcode's environment, as script/rust_core.sh does. Warnings fail a Mac build, as they do on the build
# host; Cargo's own setting, unlike RUSTFLAGS, does not compile every crate again.
run_cargo() {
  local RUST_CACHE_ENV=()
  if [[ "$(uname)" == Darwin ]]; then
    openarc_rust_cache_env "$ROOT_DIR"
    RUST_CACHE_ENV+=("CARGO_BUILD_WARNINGS=${CARGO_BUILD_WARNINGS:-deny}")
  fi
  (cd "$DESKTOP_DIR" && openarc_with_build_slot \
    env -u SDKROOT -u IPHONEOS_DEPLOYMENT_TARGET MACOSX_DEPLOYMENT_TARGET=$MACOS_MINIMUM \
    ${RUST_CACHE_ENV[@]+"${RUST_CACHE_ENV[@]}"} nice cargo "$@")
}

DESKTOP_HOST="${OPENARC_DESKTOP_HOST:-wsl}"
# Where a Mac build compiles: a release's link-time optimization takes minutes of every core.
MAC_BUILD_HOST="${OPENARC_GPUI_BUILD_HOST:-}"
if [[ -z "$MAC_BUILD_HOST" ]]; then
  if [[ "$profile" == release ]]; then MAC_BUILD_HOST="$DESKTOP_HOST"; else MAC_BUILD_HOST=local; fi
fi
MAC_TARGET="aarch64-apple-darwin"
if [[ "$(uname -m)" == "x86_64" ]]; then MAC_TARGET="x86_64-apple-darwin"; fi
# The Mac architectures a build makes: a release's is universal, as the app's (project.yml ARCHS); a dev build is
# for this Mac only.
mac_targets() {
  case "${OPENARC_MAC_ARCHS:-}" in
    "")
      if [[ "$profile" != release ]]; then echo "$MAC_TARGET"; return; fi
      echo "aarch64-apple-darwin x86_64-apple-darwin"
      ;;
    "arm64 x86_64" | "x86_64 arm64") echo "aarch64-apple-darwin x86_64-apple-darwin" ;;
    arm64) echo aarch64-apple-darwin ;;
    x86_64) echo x86_64-apple-darwin ;;
    *) echo "error: OPENARC_MAC_ARCHS takes arm64 and x86_64, not $OPENARC_MAC_ARCHS" >&2; return 2 ;;
  esac
}
REMOTE_LIBRARY_DIR="$DESKTOP_DIR/target/remote"
UNIVERSAL_LIBRARY_DIR="$DESKTOP_DIR/target/universal"
# Holds "remote" or "local": where the last single-architecture build of this kind was made.
LAST_BUILD_RECORD="$DESKTOP_DIR/target/.openarc-last-build-$profile"

# The checkout's files the shell's build reads, for the build hosts. `project.yml` gives the version and build number
# (Desktop/openarc-update/build.rs, the Windows program's resources); without it a build there reports 0.0.0.
SYNC_PATHS=(project.yml Desktop ThirdParty/gpui Core Sources/Shared Sources/Browser/ChromeEngine/BrowserChromeEngine.h
  Support/ChatAgent/extensions/openarc-chat.ts
  Sources/Browser/BrowserPageHistory.h Sources/Browser/LadybirdEngine/BrowserLadybirdEngine.h
  Sources/Browser/Resources
  Sources/BrowseriOS/Resources/Reader/Readability.js Sources/BrowseriOS/Resources/Reader/Readability-readerable.js)

# Whether this Mac's builds go to the build host: it is set and answers.
remote_mac_build() {
  [[ "$(uname)" == "Darwin" && "$MAC_BUILD_HOST" != "local" ]] &&
    ssh -o ConnectTimeout=5 -o BatchMode=yes "$MAC_BUILD_HOST" true 2>/dev/null
}

# Runs Cargo for the Mac on the build host, in a tree at this checkout's own path: the paths compiled in
# (`CARGO_MANIFEST_DIR`, debug info) stay the Mac's. One build at a time there. MAC_CARGO_TARGETS (native by default)
# names the Rust targets.
remote_mac_cargo() {
  local targets="${MAC_CARGO_TARGETS:-$MAC_TARGET}" target_setup="" target_flags="" target variable lower clang_arch
  for target in $targets; do
    variable="$(printf '%s' "$target" | tr 'a-z-' 'A-Z_')"
    lower="$(printf '%s' "$target" | tr '-' '_')"
    clang_arch="${target%%-*}"
    [[ "$clang_arch" == aarch64 ]] && clang_arch=arm64
    # Each target's C compiler and linker flags: RUSTFLAGS would give every target the same --target.
    target_setup+="
    rustup target list --installed | grep -qx $target || rustup target add $target
    export CC_$lower=clang CXX_$lower=clang++ AR_$lower=llvm-ar
    export CFLAGS_$lower=\"--target=$clang_arch-apple-macos$MACOS_MINIMUM -isysroot \$sdk\"
    export CXXFLAGS_$lower=\"--target=$clang_arch-apple-macos$MACOS_MINIMUM -isysroot \$sdk\"
    export CARGO_TARGET_${variable}_LINKER=clang
    # Warnings fail every build here, so build and check share one set of compiled crates.
    export CARGO_TARGET_${variable}_RUSTFLAGS=\"-D warnings -C link-arg=--target=$clang_arch-apple-macos$MACOS_MINIMUM -C link-arg=-isysroot -C link-arg=\$sdk -C link-arg=-fuse-ld=lld\""
    target_flags+=" --target $target"
  done
  (cd "$ROOT_DIR" && rsync -az --delete --exclude target --exclude .git -R "${SYNC_PATHS[@]}" \
    --rsync-path="mkdir -p '$ROOT_DIR' && rsync" "$MAC_BUILD_HOST:$ROOT_DIR/")
  # shellcheck disable=SC2029 # expanded here on purpose
  ssh "$MAC_BUILD_HOST" "set -e
    # Chromium's clang from the Chrome engine's Mac tree and the macOS SDK of its tools (script/chrome_engine.sh),
    # else the older CEF tree's.
    llvm=third_party/llvm-build/Release+Asserts/bin
    clang=\$HOME/chrome-engine/chromium/src/\$llvm
    [ -x \$clang/clang ] || clang=\$HOME/cef-mac/chromium/src/\$llvm
    export PATH=\$HOME/.cargo/bin:\$clang:\$PATH
    sdks=Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX26.5.sdk
    sdk=\$HOME/chrome-engine-tools/xcode_binaries/\$sdks
    [ -d \$sdk ] || sdk=\$HOME/cef-mac/xcode_binaries/\$sdks
    [ -d \$sdk ] || { echo 'no Mac SDK at '\$sdk' (script/chrome_engine.sh sets it up)' >&2; exit 1; }
    export SDKROOT=\$sdk MACOSX_DEPLOYMENT_TARGET=$MACOS_MINIMUM
    unset RUSTFLAGS
    $target_setup
    cd '$DESKTOP_DIR' && mkdir -p target
    exec 9>target/.openarc-mac-build
    flock 9
    # Every rebuild leaves its old crates behind, and the build host's disk image only grows on the laptop: past
    # 30 GB the Mac target starts over.
    for target in $targets; do
      size=\$(du -sk target/\$target 2>/dev/null | cut -f1)
      [ \"\${size:-0}\" -lt 31457280 ] || rm -rf target/\$target
    done
    exec nice cargo $*$target_flags"
}

# Merges the libraries of several Mac targets (target/<target>/<profile> under $1) into one universal library.
merge_mac_library() {
  local root="$1" target slices=()
  shift
  for target in "$@"; do
    slices+=("$root/$target/$profile/$LIBRARY_NAME")
  done
  mkdir -p "$UNIVERSAL_LIBRARY_DIR/$profile"
  lipo -create "${slices[@]}" -output "$UNIVERSAL_LIBRARY_DIR/$profile/$LIBRARY_NAME.tmp"
  mv -f "$UNIVERSAL_LIBRARY_DIR/$profile/$LIBRARY_NAME.tmp" "$UNIVERSAL_LIBRARY_DIR/$profile/$LIBRARY_NAME"
}

build() {
  local targets=()
  if [[ "$(uname)" == "Darwin" ]]; then
    local selected
    selected="$(mac_targets)"
    read -r -a targets <<< "$selected"
  fi
  if remote_mac_build; then
    echo "Building on $MAC_BUILD_HOST for ${targets[*]} (OPENARC_GPUI_BUILD_HOST=local builds here)" >&2
    MAC_CARGO_TARGETS="${targets[*]}" remote_mac_cargo build -p openarc-desktop --lib \
      ${cargo_profile[@]+"${cargo_profile[@]}"}
    local target
    for target in "${targets[@]}"; do
      mkdir -p "$REMOTE_LIBRARY_DIR/$target/$profile"
      rsync -a "$MAC_BUILD_HOST:$DESKTOP_DIR/target/$target/$profile/$LIBRARY_NAME" "$REMOTE_LIBRARY_DIR/$target/$profile/"
    done
    if [[ ${#targets[@]} -gt 1 ]]; then
      merge_mac_library "$REMOTE_LIBRARY_DIR" "${targets[@]}"
    elif [[ "${targets[0]}" == "$MAC_TARGET" ]]; then
      mkdir -p "$REMOTE_LIBRARY_DIR/$profile"
      cp "$REMOTE_LIBRARY_DIR/${targets[0]}/$profile/$LIBRARY_NAME" "$REMOTE_LIBRARY_DIR/$profile/"
    fi
    echo remote >"$LAST_BUILD_RECORD"
  # A single-architecture Release uses the same Cargo target and cache as its universal slice.
  elif [[ "$(uname)" == "Darwin" && ( "$profile" == release || "${targets[0]}" != "$MAC_TARGET" || ${#targets[@]} -gt 1 ) ]]; then
    local target target_flags=()
    for target in "${targets[@]}"; do
      rustup target list --installed | grep -qx "$target" || rustup target add "$target"
      target_flags+=(--target "$target")
    done
    run_cargo build -p openarc-desktop --lib "${target_flags[@]}" ${cargo_profile[@]+"${cargo_profile[@]}"}
    if [[ ${#targets[@]} -gt 1 ]]; then merge_mac_library "$DESKTOP_DIR/target" "${targets[@]}"; fi
    echo local >"$LAST_BUILD_RECORD"
  elif [[ "$(uname)" == "Darwin" ]]; then
    run_cargo build -p openarc-desktop --lib ${cargo_profile[@]+"${cargo_profile[@]}"}
    echo local >"$LAST_BUILD_RECORD"
  else
    run_cargo build -p openarc-desktop --bin openarc ${cargo_profile[@]+"${cargo_profile[@]}"}
    if [[ "$(uname)" == Linux ]]; then
      run_cargo build --manifest-path ../Core/Cargo.toml --locked -p openarc-plugin-host --target-dir target \
        ${cargo_profile[@]+"${cargo_profile[@]}"}
    fi
  fi
}

# The library the last build made: a universal one when the build was for several architectures, else the build host's
# or the one built here, as the build recorded. Xcode's phases ask without the build's environment, and Cargo leaves an
# unchanged library's date alone, so neither can tell.
library_path() {
  local local_library="$DESKTOP_DIR/target/$profile/$LIBRARY_NAME"
  local remote_library="$REMOTE_LIBRARY_DIR/$profile/$LIBRARY_NAME"
  local universal_library="$UNIVERSAL_LIBRARY_DIR/$profile/$LIBRARY_NAME"
  local selected
  selected="$(mac_targets)"
  if [[ "$profile" == release || "$selected" != "$MAC_TARGET" ]]; then
    local_library="$DESKTOP_DIR/target/$selected/$profile/$LIBRARY_NAME"
    remote_library="$REMOTE_LIBRARY_DIR/$selected/$profile/$LIBRARY_NAME"
  fi
  if [[ "$selected" == *" "* ]]; then
    printf '%s\n' "$universal_library"
  elif [[ "${OPENARC_GPUI_BUILD_HOST:-}" != local && -f "$remote_library" &&
    (! -f "$local_library" || "$(cat "$LAST_BUILD_RECORD" 2>/dev/null)" == remote) ]]; then
    printf '%s\n' "$remote_library"
  else
    printf '%s\n' "$local_library"
  fi
}

# The tests: compiled on the build host and run here, or all of it here.
run_tests() {
  if remote_mac_build; then
    echo "Building the tests on $MAC_BUILD_HOST (OPENARC_GPUI_BUILD_HOST=local builds here)" >&2
    local listing tests executable status=0
    listing="$(remote_mac_cargo test --workspace --no-run --message-format=json \
      ${cargo_profile[@]+"${cargo_profile[@]}"} | python3 -c '
import json, sys
for line in sys.stdin:
    try:
        message = json.loads(line)
    except ValueError:
        continue
    if message.get("reason") == "compiler-artifact" and message.get("executable") and message["profile"]["test"]:
        print(message["executable"])
    elif message.get("reason") == "compiler-message":
        # Errors and warnings of the build, which the JSON format keeps out of sight.
        sys.stderr.write(message["message"].get("rendered") or "")
')"
    # A folder of this run's own: two runs at once must not take each other's tests away.
    mkdir -p "$DESKTOP_DIR/target/remote"
    tests="$(mktemp -d "$DESKTOP_DIR/target/remote/tests.XXXXXX")"
    for executable in $listing; do
      rsync -a "$MAC_BUILD_HOST:$executable" "$tests/"
      echo "Running $(basename "$executable")" >&2
      # shellcheck disable=SC2086
      (cd "$DESKTOP_DIR" && "$tests/$(basename "$executable")" ${OPENARC_GPUI_TEST_ARGS:-}) || status=1
    done
    rm -rf "$tests"
    return "$status"
  fi
  # shellcheck disable=SC2086
  run_cargo test --workspace ${cargo_profile[@]+"${cargo_profile[@]}"} ${OPENARC_GPUI_TEST_ARGS:+-- $OPENARC_GPUI_TEST_ARGS}
}

# The windowless check of the interface (Desktop/openarc-shell/src/ui_check.rs): the path of its program on standard
# output. It has features of its own, which no other build here gets.
build_ui_check() {
  local arguments=(-p openarc-shell --example ui_check --features ui-check)
  if remote_mac_build; then
    remote_mac_cargo build "${arguments[@]}" ${cargo_profile[@]+"${cargo_profile[@]}"} >&2
    mkdir -p "$REMOTE_LIBRARY_DIR/$profile"
    rsync -a "$MAC_BUILD_HOST:$DESKTOP_DIR/target/$MAC_TARGET/$profile/examples/ui_check" "$REMOTE_LIBRARY_DIR/$profile/"
    echo "$REMOTE_LIBRARY_DIR/$profile/ui_check"
  else
    run_cargo build "${arguments[@]}" ${cargo_profile[@]+"${cargo_profile[@]}"} >&2
    echo "$DESKTOP_DIR/target/$profile/examples/ui_check"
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
  local library
  library="$(library_path)"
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
  echo "Staged the GPUI shell in $app"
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
  cp "$(library_path)" "$contents/Frameworks/$LIBRARY_NAME"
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
  local arch=()
  [[ -z "$run_arch" ]] || arch=(--arch "$run_arch")
  # --parity-background puts the windows, menus and panels on that display (Sources/Browser/BrowserMain.mm).
  local display=() background=()
  if [[ "$show" == 0 ]]; then
    local display_id
    display_id="$(python3 "$ROOT_DIR/script/own_display.py" "$COPY_APP" "$$")"
    display=(--env "OPENARC_PARITY_DISPLAY=$display_id")
    background=(--parity-background)
    # A frame kept from an earlier start would open the window on the person's screen first.
    defaults delete "$COPY_BUNDLE_ID" "NSWindow Frame OpenArc Window Default $COPY_SUFFIX" 2>/dev/null || true
  fi
  open -g -n -a "$COPY_APP" ${arch[@]+"${arch[@]}"} ${display[@]+"${display[@]}"} --stdout "$log" --stderr "$log" --args \
    "--runtime-suffix=$COPY_SUFFIX" --no-activate ${background[@]+"${background[@]}"} --use-mock-keychain \
    ${app_arguments[@]+"${app_arguments[@]}"}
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

REMOTE_ROOT="openarc-desktop"
# Chromium's clang (clang-cl, lld-link, llvm-lib) from the Linux Chrome engine's tree compiles the Windows C++ parts.
WINDOWS_LLVM='$HOME/chrome-engine-linux/chromium/src/third_party/llvm-build/Release+Asserts/bin'
WINDOWS_DIR="${OPENARC_WINDOWS_DIR:-/mnt/c/Users/lev/OpenArcGPUI}"
WINDOWS_DIR_NATIVE='C:\Users\lev\OpenArcGPUI'
# Build, controller and capture must target the same development copy. Package and compile-only runs use no controller.
if [[ -n "${OPENARC_WINDOWS_DIR:-}" && "$action" == windows-* && "$action" != windows-package &&
      ( "$action" != windows-build || "${OPENARC_WINDOWS_ARCH:-x64}" == x64 ) ]]; then
  [[ "$WINDOWS_DIR" != *"'"* ]] || { echo 'Invalid Windows layout' >&2; exit 1; }
  WINDOWS_DIR_NATIVE="$(ssh "$DESKTOP_HOST" "wslpath -w '$WINDOWS_DIR'")"
  [[ "$WINDOWS_DIR_NATIVE" =~ ^[A-Za-z]:\\.+ && "$WINDOWS_DIR_NATIVE" != *"'"* ]] ||
    { echo 'Expected the Windows layout on a mounted Windows drive' >&2; exit 1; }
fi
WINDOWS_SCP_DIR="${WINDOWS_DIR_NATIVE//\\//}"
# The Windows processor: x64, or arm64 (Windows on ARM), each with its own Chrome engine
# (OPENARC_CHROME_ENGINE_TARGET=win or win-arm64). Ladybird (script/ladybird_windows.sh) is built for x64 only; on
# arm64 the layout has none and Settings offers no Ladybird.
WINDOWS_ARCH="${OPENARC_WINDOWS_ARCH:-x64}"
case "$WINDOWS_ARCH" in
  x64)
    WINDOWS_TARGET="x86_64-pc-windows-msvc"
    WINDOWS_ENGINE='$HOME/chrome-engine-win/artifacts/dist'
    WINDOWS_LADYBIRD='/mnt/c/lb/dist'
    [[ "${OPENARC_WINDOWS_LADYBIRD:-1}" == 1 ]] || WINDOWS_LADYBIRD=''  # A release of editions without it.
    ;;
  arm64)
    WINDOWS_TARGET="aarch64-pc-windows-msvc"
    WINDOWS_ENGINE='$HOME/chrome-engine-win-arm64/artifacts/dist'
    WINDOWS_LADYBIRD=''
    ;;
  *)
    echo "error: OPENARC_WINDOWS_ARCH is x64 or arm64, not $WINDOWS_ARCH" >&2
    exit 2
    ;;
esac

sync_sources() {
  # By content, not size and time: a crash on the build host can leave a file with its old size and time but other
  # bytes, and several checkouts sync into the same tree. Without -t a file that changes gets the host's current time,
  # so Cargo rebuilds it even when the checkout's copy is older than the last build.
  (cd "$ROOT_DIR" && rsync -rlz --checksum --delete --exclude target --exclude .git -R "${SYNC_PATHS[@]}" \
    "$DESKTOP_HOST:$REMOTE_ROOT/src/")
}

# What a release or a test build compiles in, for the build host's Cargo: the version and build number, the update key
# (Desktop/openarc-update/build.rs), a test install's app id (launch.rs) and GPUI's compiled shaders, which an
# optimized Windows build embeds (a folder on the build host, script/release_windows.sh).
forwarded_build_env() {
  local name
  for name in OPENARC_MARKETING_VERSION OPENARC_BUILD_NUMBER OPENARC_UPDATE_PUBLIC_KEY OPENARC_APP_ID \
    CARGO_BUILD_JOBS CARGO_PROFILE_RELEASE_DEBUG GPUI_SHADERS_DIR; do
    if [[ -n "${!name:-}" ]]; then
      printf 'export %s=%q; ' "$name" "${!name}"
    fi
  done
}

# A first build has no windows_check.ps1 yet. Check the actual destination, including a custom mount.
windows_layout_idle() {
  ssh win "\$folder = '$WINDOWS_DIR_NATIVE'; if (Get-Process -ErrorAction SilentlyContinue | Where-Object {
    \$_.Path -and \$_.Path.StartsWith(\$folder + '\\', [StringComparison]::OrdinalIgnoreCase)
  }) { throw 'Windows layout is in use. Close that copy before windows-build.' }"
}

# windows_build [PACKAGE_DIR]: the development layout on the Windows disk, or (windows-package) a fresh layout in
# PACKAGE_DIR on the build host for script/release_windows.sh, which leaves running copies alone.
windows_build() {
  local package="${1:-}"
  # The laptop runs x64 only: a development arm64 build stops after compiling.
  local compile_only=""
  [[ -n "$package" || "$WINDOWS_ARCH" == x64 ]] || compile_only=1
  if [[ -n "$package" ]]; then
    local WINDOWS_DIR="$package"
    ssh "$DESKTOP_HOST" "rm -rf '$package'"
  elif [[ -z "$compile_only" ]]; then
    windows_layout_idle
  fi
  sync_sources
  ssh "$DESKTOP_HOST" "set -e; $(forwarded_build_env)export PATH=\$HOME/.cargo/bin:$WINDOWS_LLVM:\$PATH
    cd \$HOME/$REMOTE_ROOT/src/Desktop
    # A release's icon and version resource (openarc-desktop/build.rs): its build script runs again even where
    # rsync kept an older time on it than its last run.
    [ -z '$package' ] || touch openarc-desktop/build.rs
    rustup target list --installed | grep -qx $WINDOWS_TARGET || rustup target add $WINDOWS_TARGET
    # The program and the shell's library, which the Chrome engine loads.
    nice cargo xwin build -p openarc-desktop --target $WINDOWS_TARGET ${cargo_profile[*]:-}
    # LPAC stages only the helper image. It cannot rely on the CRT shipped beside openarc.exe.
    # xwin ships the static CRT without Microsoft's private PDB files. Only
    # the isolated helper links this runtime; keep shell debug symbols intact.
    RUSTFLAGS='-C target-feature=+crt-static -C link-arg=/DEBUG:NONE' nice cargo xwin build --manifest-path ../Core/Cargo.toml --locked \
      -p openarc-plugin-host --target-dir target --target $WINDOWS_TARGET ${cargo_profile[*]:-}"
  [[ -z "$compile_only" ]] || return 0
  [[ -n "$package" ]] || windows_layout_idle
  ssh "$DESKTOP_HOST" "set -e
    cd \$HOME/$REMOTE_ROOT/src/Desktop
    mkdir -p '$WINDOWS_DIR'
    # What builds that also carried CEF laid out beside the program.
    (cd '$WINDOWS_DIR' && rm -rf libcef.dll chrome_elf.dll d3dcompiler_47.dll dxcompiler.dll dxil.dll libEGL.dll \
      libGLESv2.dll vk_swiftshader.dll vulkan-1.dll vk_swiftshader_icd.json icudtl.dat ./*.pak ./*.bin locales)
    cp target/$WINDOWS_TARGET/$profile/openarc.exe '$WINDOWS_DIR/'
    cp target/$WINDOWS_TARGET/$profile/openarc-plugin-host.exe '$WINDOWS_DIR/'
    # The built-in blocker's lists, beside the program (content_blocking.rs), for a launch on the system's web view.
    cp -u ../Sources/Browser/Resources/filter-list-*.txt '$WINDOWS_DIR/'
    cp ../Sources/Browser/Resources/Credits.html '$WINDOWS_DIR/'
    # OpenArc's Chrome engine (script/chrome_engine.sh with OPENARC_CHROME_ENGINE_TARGET=win or win-arm64) and the
    # shell library it loads. Without it the program runs the shell on WebView2 alone.
    engine=$WINDOWS_ENGINE
    if [ -f \$engine/chrome.dll ]; then
      mkdir -p '$WINDOWS_DIR/chrome-engine'
      cp -ru \$engine/. '$WINDOWS_DIR/chrome-engine/'
      cp target/$WINDOWS_TARGET/$profile/openarc_desktop.dll '$WINDOWS_DIR/chrome-engine/openarc_chrome_shell.dll'
      # The built-in blocker's lists, beside the program that loads the shell (content_blocking.rs).
      cp -u ../Sources/Browser/Resources/filter-list-*.txt '$WINDOWS_DIR/chrome-engine/'
      cp ../Sources/Browser/Resources/Credits.html '$WINDOWS_DIR/chrome-engine/'
    else
      echo \"no Chrome engine in \$engine: the layout runs on WebView2 alone\" >&2
    fi
    # OpenArc's Ladybird engine (script/ladybird_windows.sh), once it is packaged: ladybird/ beside the program.
    if [ -n '$WINDOWS_LADYBIRD' ] && [ -f '$WINDOWS_LADYBIRD/bin/openarc-ladybird.exe' ]; then
      mkdir -p '$WINDOWS_DIR/ladybird'
      rsync -rt --delete '$WINDOWS_LADYBIRD/' '$WINDOWS_DIR/ladybird/'
    fi"
  # A clean Windows installation may have no Visual C++ Redistributable.
  ssh "$DESKTOP_HOST" "python3 - stage $WINDOWS_ARCH '$WINDOWS_DIR'" < "$ROOT_DIR/script/windows/runtime.py"
  [[ -n "$package" ]] ||
    scp -q "$ROOT_DIR/script/gpui_shell/windows_check.ps1" "win:$WINDOWS_SCP_DIR/windows_check.ps1"
}

LINUX_DIR="\$HOME/$REMOTE_ROOT/linux"
LINUX_DISPLAY="${OPENARC_LINUX_DISPLAY:-:91}"
# Inline the same process guard as linux_check.py on a host without the local script tree.
linux_guard() {
  printf "%s\n" "python3 - $* <<'OPENARC_GUARD'"
  cat "$ROOT_DIR/script/gpui_shell/linux_processes.py"
  printf '\nOPENARC_GUARD\n'
}

linux_build() {
  ssh "$DESKTOP_HOST" "$(linux_guard idle)"
  sync_sources
  ssh "$DESKTOP_HOST" "set -e; export PATH=\$HOME/.cargo/bin:\$PATH
    cd \$HOME/$REMOTE_ROOT/src/Desktop
    # The program and the shell's library, which the Chrome engine loads.
    nice python3 linux_cargo.py build -p openarc-desktop ${cargo_profile[*]:-}
    nice cargo build --manifest-path ../Core/Cargo.toml --locked -p openarc-plugin-host --target-dir target ${cargo_profile[*]:-}
    # A check can start during compilation. Verify again and reserve the layout before the first write.
    $(linux_guard idle)
    lock=\$HOME/$REMOTE_ROOT/.linux-check
    (set -C; echo build > \"\$lock\") || { echo 'Linux layout became busy' >&2; exit 1; }
    trap 'rm -f \"\$lock\"' EXIT
    mkdir -p $LINUX_DIR
    # What builds that also carried CEF laid out beside the program.
    (cd $LINUX_DIR && rm -rf libcef.so libEGL.so libGLESv2.so libvk_swiftshader.so libvulkan.so.1 \
      vk_swiftshader_icd.json icudtl.dat chrome-sandbox ./*.pak ./*.bin locales)
    # Hard links: Cargo replaces its outputs and never writes into them, and a copy of the program and the library is
    # another gigabyte for the host's disk with every build.
    ln -f target/$profile/openarc target/$profile/openarc-plugin-host $LINUX_DIR/
    # The built-in blocker's lists, beside the program (content_blocking.rs), for a launch on the system's web view.
    cp -u ../Sources/Browser/Resources/filter-list-*.txt $LINUX_DIR/
    cp ../Sources/Browser/Resources/Credits.html $LINUX_DIR/
    # OpenArc's Ladybird engine (script/ladybird_linux.sh), once it is packaged: ladybird/ beside the program.
    if [ -x \$HOME/ladybird-linux/dist/bin/openarc-ladybird ]; then
      mkdir -p $LINUX_DIR/ladybird
      rsync -a --delete \$HOME/ladybird-linux/dist/ $LINUX_DIR/ladybird/
    fi
    # OpenArc's Chrome engine (script/chrome_engine.sh with OPENARC_CHROME_ENGINE_TARGET=linux) and the shell library
    # it loads. Without it the program runs the shell on WebKitGTK alone.
    engine=\$HOME/chrome-engine-linux/artifacts/dist
    if [ -f \$engine/chrome ]; then
      mkdir -p $LINUX_DIR/chrome-engine
      cp -ru \$engine/. $LINUX_DIR/chrome-engine/
      ln -f target/$profile/libopenarc_desktop.so $LINUX_DIR/chrome-engine/libopenarc_chrome_shell.so
      # The built-in blocker's lists, beside the program that loads the shell (content_blocking.rs).
      cp -u ../Sources/Browser/Resources/filter-list-*.txt $LINUX_DIR/chrome-engine/
      cp ../Sources/Browser/Resources/Credits.html $LINUX_DIR/chrome-engine/
      # Chrome's sandbox: its own user-namespace one where the kernel allows unprivileged user namespaces, else
      # the setuid helper, which only root can make so.
      helper=$LINUX_DIR/chrome-engine/chrome-sandbox
      if [ -f \$helper ] && ! sudo -n sh -c \"chown root:root \$helper && chmod 4755 \$helper\" 2>/dev/null; then
        echo 'chrome-sandbox is not setuid root (no passwordless sudo): Chrome needs unprivileged user namespaces'
      fi
    else
      echo \"no Chrome engine in \$engine: the layout runs on WebKitGTK alone\" >&2
    fi"
}

linux_run() {
  local display="$LINUX_DISPLAY" forwarded="" argument quoted
  [[ " ${app_arguments[*]:-} " != *" --wslg "* ]] || display=":0"
  # Everything after -- but --wslg goes to the shell, such as --openarc-engine=chrome.
  for argument in ${app_arguments[@]+"${app_arguments[@]}"}; do
    [[ "$argument" != --wslg ]] || continue
    printf -v quoted '%q' "$argument"
    forwarded+=" $quoted"
  done
  [[ "$display" =~ ^:[0-9]+$ ]] || { echo 'Expected a numeric X display' >&2; exit 2; }
  ssh "$DESKTOP_HOST" "set -e
    token=\$(
$(linux_guard smoke run "$display")
    )
    export OPENARC_TEST_RUN=\$token
    cd $LINUX_DIR
    rm -f openarc-shell.log
    bus=\$HOME/$REMOTE_ROOT/.\$token
    # A session bus of its own with no service folders: on the host's own bus Chrome asks the person's gnome-keyring
    # for its key, and its unlock prompt comes up on the laptop's screen through WSLg. Nothing starts on this one.
    printf '%s\\n' \"<busconfig><type>session</type><listen>unix:path=\$bus</listen>\" \
      '<policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/>' \
      '<allow own=\"*\"/></policy></busconfig>' > \$bus.conf
    setsid -f dbus-daemon --config-file=\$bus.conf --nofork >/dev/null 2>&1
    sleep 0.5
    test -S \$bus || { echo 'Private session bus did not start. Run linux-stop.' >&2; exit 1; }
    # Mesa's device-select Vulkan layer waits on WSLg's Wayland socket forever while GPUI picks its GPU for an X
    # display; GPUI needs no device selection.
    env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET DISPLAY=$display NODEVICE_SELECT=1 DBUS_SESSION_BUS_ADDRESS=unix:path=\$bus \
      OPENARC_DATA_DIR=\$HOME/$REMOTE_ROOT/data setsid -f sh -c '$(cat "$ROOT_DIR/script/gpui_shell/linux_session.sh")' \
      sh ./openarc --no-activate \
      --openarc-shell-log=debug --openarc-shell-log-file=$LINUX_DIR/openarc-shell.log $forwarded >/dev/null 2>&1
    echo started"
}

windows_check() {
  local argument parameters=""
  for argument in "$@"; do
    parameters+=" '${argument//\'/\'\'}'"
  done
  ssh win "powershell -NoProfile -ExecutionPolicy Bypass -File '$WINDOWS_DIR_NATIVE\\windows_check.ps1'$parameters"
}

case "$action" in
  linux-build) linux_build ;;
  linux-run) linux_run ;;
  linux-shot)
    # Xvfb: the whole virtual screen. WSLg (--wslg): only the shell's own windows, never the Windows desktop.
    display="$LINUX_DISPLAY"
    [[ " ${app_arguments[*]:-} " != *" --wslg "* ]] || display=":0"
    [[ "$display" =~ ^:[0-9]+$ ]] || { echo 'Expected a numeric X display' >&2; exit 2; }
    ssh "$DESKTOP_HOST" "set -e
      pid=\$(
$(linux_guard smoke shot "$display")
      )
      export DISPLAY=$display
      window=root
      if [ '$display' = ':0' ]; then
        window=\$(xdotool search --onlyvisible --pid \"\$pid\" 2>/dev/null | head -1)
        [ -n \"\$window\" ] || { echo 'no OpenArc window' >&2; exit 1; }
      fi
      import -window \"\$window\" /tmp/openarc-linux-shot.png"
    scp -q "$DESKTOP_HOST:/tmp/openarc-linux-shot.png" "${app:-/tmp/openarc-linux-shot.png}"
    ;;
  linux-stop)
    ssh "$DESKTOP_HOST" "$(linux_guard smoke stop)"
    ;;
  windows-build) windows_build ;;
  windows-package)
    [[ -n "$app" ]] || {
      usage >&2
      exit 2
    }
    profile="release"
    cargo_profile=(--release)
    windows_build "$app"
    ;;
  windows-run)
    # An older launcher would use the installed browser's profile.
    windows_check idle | tr -d '\r' | grep -qx idle || { echo 'Busy layout or old launcher. Run windows-build.' >&2; exit 1; }
    windows_check start "$WINDOWS_DIR_NATIVE\\openarc.exe" ${app_arguments[@]+"arg:${app_arguments[0]}"}
    ;;
  windows-shot)
    windows_check shot "$WINDOWS_DIR_NATIVE\\shot.png"
    scp -q "win:$WINDOWS_SCP_DIR/shot.png" "${app:-/tmp/openarc-windows-shot.png}"
    ;;
  windows-close) windows_check close ;;
  windows-stop) windows_check stop ;;
  build) build ;;
  stage) stage ;;
  run) run_copy ;;
  stop) stop_copy ;;
  credits) python3 "$ROOT_DIR/script/rust_core_credits.py" --gpui-shell ;;
  test) run_tests ;;
  ui-check) build_ui_check ;;
  library) library_path ;;
  check)
    if remote_mac_build; then
      echo "Checking on $MAC_BUILD_HOST (OPENARC_GPUI_BUILD_HOST=local checks here)" >&2
      remote_mac_cargo build --workspace ${cargo_profile[@]+"${cargo_profile[@]}"}
    else
      CARGO_BUILD_WARNINGS=deny run_cargo build --workspace ${cargo_profile[@]+"${cargo_profile[@]}"}
    fi
    run_tests
    ;;
  *)
    usage >&2
    exit 2
    ;;
esac
