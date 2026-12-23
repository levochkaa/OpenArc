#!/usr/bin/env bash
# Builds OpenArc's Chrome engine from a plain Chromium checkout on the Linux x64 build host: Chrome's framework with
# Chromium/engine for macOS arm64 (CHROME_ENGINE_TARGET=mac, the default) or macOS x86_64 (mac-x64, merged with the
# arm64 one into a universal framework by the Mac's pull), or for the GPUI shell the chrome executable
# (Linux x64) or chrome.exe and chrome.dll (Windows x64 or arm64) with OpenArc's embedding layer
# (Chromium/engine/openarc/openarc_embed.h), or for the Android app Chromium's Android browser for arm64-v8a
# (docs/android-engine.md).
#
# Runs on the build host. script/chrome_engine.sh on the Mac copies this directory, Chromium/ and the headers
# apply.sh takes to the host and calls these commands in tmux; chromium_watch.py calls them for a new stable. See
# docs/chromium-build.md.
#
# Layout:
#   ENGINE_TOOLS_ROOT (~/chrome-engine-tools): depot_tools/, xcode_binaries/ (the macOS SDK, from the Mac's
#     `chrome_engine.sh xcode`), win-toolchain/ (Microsoft's toolchain packed for depot_tools, win_toolchain.sh)
#   CHROME_ENGINE_ROOT (one per target: ~/chrome-engine, ~/chrome-engine-mac-x64, ~/chrome-engine-linux,
#     ~/chrome-engine-win, ~/chrome-engine-win-arm64, ~/chrome-engine-android):
#     chromium/        the gclient checkout (.gclient, src/). Linux and Windows share one checkout
#                      (target_os linux and win): the Windows roots' chromium/ links to the Linux root's. The two
#                      macOS targets share the mac root's the same way, each with its own out dir. Android has a
#                      checkout of its own, without the desktop targets' dependencies.
#     openarc/tools/   this directory; openarc/repo/ Chromium/ and the headers apply.sh copies, at their
#                      repository paths
#     artifacts/dist/  the last packaged engine; logs/ one log per step
#     app-libraries/   Android: the app's libraries from the Mac; artifacts/app/ its APK
#
# Commands: tools | fetch | win-toolchain | prepare | apply | gen | build | package | all | app (Android)
set -euo pipefail

COMMAND="${1:-help}"
[[ $# -gt 0 ]] && shift

TOOLS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${CHROME_ENGINE_ROOT:-$(cd "$TOOLS_DIR/../.." && pwd)}"
ENGINE_TOOLS="${ENGINE_TOOLS_ROOT:-$HOME/chrome-engine-tools}"
DEPOT_TOOLS="$ENGINE_TOOLS/depot_tools"
XCODE_DIR="$ENGINE_TOOLS/xcode_binaries"
WIN_TOOLCHAIN_DIR="$ENGINE_TOOLS/win-toolchain"
# Linux and Windows build in one checkout, the Linux root's; macOS arm64 and x86_64 in the mac root's.
LINUX_ROOT="${CHROME_ENGINE_LINUX_ROOT:-$HOME/chrome-engine-linux}"
MAC_ROOT="${CHROME_ENGINE_MAC_ROOT:-$HOME/chrome-engine}"
REPO="${OPENARC_ENGINE_REPO:-$ROOT/openarc/repo}"
ARTIFACTS="$ROOT/artifacts"
TARGET="${CHROME_ENGINE_TARGET:-mac}"
# LAYER_TARGET picks the patches of Chromium/engine/patches/series: both CPUs take the same patches for their OS.
case "$TARGET" in
  mac) OUT="out/OpenArc_arm64" TARGET_OS="'mac'" LAYER_TARGET=mac ;;
  mac-x64) OUT="out/OpenArc_x64" TARGET_OS="'mac'" LAYER_TARGET=mac ;;
  linux) OUT="out/OpenArc_x64" TARGET_OS="'linux', 'win'" LAYER_TARGET=linux ;;
  win) OUT="out/OpenArc_win_x64" TARGET_OS="'linux', 'win'" LAYER_TARGET=win ;;
  win-arm64) OUT="out/OpenArc_win_arm64" TARGET_OS="'linux', 'win'" LAYER_TARGET=win ;;
  android) OUT="out/OpenArc_android_arm64" TARGET_OS="'android'" LAYER_TARGET=android ;;
  *) echo "error: CHROME_ENGINE_TARGET is mac, mac-x64, linux, win, win-arm64 or android, not $TARGET" >&2; exit 1 ;;
esac
is_mac() { [[ "$LAYER_TARGET" == mac ]]; }
is_android() { [[ "$LAYER_TARGET" == android ]]; }
CHECKOUT="$ROOT/chromium"
SRC="$CHECKOUT/src"
FRAMEWORK="OpenArc Framework.framework"
BASE_MARKER="$SRC/.openarc-engine-base"
CHROMIUM_TAG="${CHROMIUM_TAG:-}"
# What the Android target builds before the app's own APK (`app`): all of Chromium's browser, and the Java half of
# OpenArc's bridges, which the app compiles against.
read -r -a ANDROID_TARGETS <<< "${ENGINE_ANDROID_TARGETS:-chrome_public_apk openarc:bridges_java}"
# chromium.googlesource.com answers 429 (anonymous short-term quota) when many DEPS repositories fetch at once; fewer
# jobs and a retry with a pause get past it.
GCLIENT_JOBS="${GCLIENT_JOBS:-8}"
GCLIENT_ATTEMPTS="${GCLIENT_ATTEMPTS:-6}"

step() { echo; echo "=== $(date '+%F %T') $*"; }
die() { echo "=== $(date '+%F %T') FAILED: $*" >&2; exit 1; }

export PATH="$DEPOT_TOOLS:$PATH" DEPOT_TOOLS_UPDATE=0

require_tag() {
  [[ -n "$CHROMIUM_TAG" ]] || die "set CHROMIUM_TAG (Chromium/VERSION)"
}

# The Windows and macOS x86_64 roots have no checkout of their own.
link_shared_checkout() {
  local owner
  case "$TARGET" in
    win | win-arm64) owner="$LINUX_ROOT" ;;
    mac-x64) owner="$MAC_ROOT" ;;
    *) return 0 ;;
  esac
  [[ "$ROOT" != "$owner" ]] || return 0
  mkdir -p "$owner/chromium" "$ROOT"
  if [[ ! -e "$CHECKOUT" ]]; then
    ln -s "$owner/chromium" "$CHECKOUT"
  fi
  [[ "$(readlink -f "$CHECKOUT")" == "$(readlink -f "$owner/chromium")" ]] ||
    die "$CHECKOUT is not the shared checkout $owner/chromium"
}

# One command at a time per checkout: Linux and Windows share theirs, and apply.sh, fetch and gn write into it.
lock_checkout() {
  mkdir -p "$CHECKOUT"
  exec 9>"$CHECKOUT/.openarc-engine.lock"
  if ! flock -n 9; then
    echo "=== $(date '+%F %T') waiting for another engine command in $CHECKOUT"
    flock 9
  fi
}

ensure_tools() {
  mkdir -p "$ENGINE_TOOLS"
  if [[ ! -d "$DEPOT_TOOLS/.git" ]]; then
    step "depot_tools"
    git clone -q https://chromium.googlesource.com/chromium/tools/depot_tools.git "$DEPOT_TOOLS"
  fi
  (cd "$DEPOT_TOOLS" && ./ensure_bootstrap >/dev/null)
}

# Windows: Microsoft's toolchain (win_toolchain.sh) for depot_tools, read through Chromium's case-insensitive ciopfs
# mount, which a reboot loses (after Ardia's toolchain-mount.sh, Apache-2.0).
win_env() {
  [[ -f "$WIN_TOOLCHAIN_DIR/env.sh" ]] || die "no Windows toolchain in $WIN_TOOLCHAIN_DIR; run win-toolchain"
  # shellcheck disable=SC1091
  source "$WIN_TOOLCHAIN_DIR/env.sh"
  export DEPOT_TOOLS_WIN_TOOLCHAIN=1
  ulimit -n "$(ulimit -Hn)"
  local toolchain="$SRC/third_party/depot_tools/win_toolchain"
  if [[ -d "$toolchain/vs_files.ciopfs" ]] && ! mountpoint -q "$toolchain/vs_files"; then
    mkdir -p "$toolchain/vs_files"
    # The mount's daemon outlives this step: it must not inherit the checkout's lock.
    "$SRC/build/ciopfs" -o use_ino "$toolchain/vs_files.ciopfs" "$toolchain/vs_files" 9>&- ||
      die "cannot mount the toolchain"
  fi
}

# Chromium's toolchain hash (build/vs_toolchain.py), which env.sh must map to a package of ours.
win_toolchain_current() {
  local hash
  hash="$(sed -n "s/^TOOLCHAIN_HASH = '\([0-9a-f]*\)'.*/\1/p" "$SRC/build/vs_toolchain.py")"
  [[ -n "$hash" ]] && grep -q "GYP_MSVS_HASH_$hash=" "$WIN_TOOLCHAIN_DIR/env.sh" 2>/dev/null
}

win_toolchain() {
  [[ -f "$SRC/build/vs_toolchain.py" ]] || die "no checkout at $SRC; run fetch"
  step "Windows toolchain"
  bash "$TOOLS_DIR/win_toolchain.sh" "$ENGINE_TOOLS" "$SRC"
}

# Every git repository of the tree: src and the dependencies DEPS checks out.
tree_repositories() {
  find "$SRC" -path "$SRC/out" -prune -o -name .git -print | sed 's|/\.git$||' | sort
}

# Undoes OpenArc's layer, overrides, patches and the cross-build fixes in every repository of the tree. Ignored files
# (hook downloads, toolchains, out/) and nested repositories stay.
revert_tree() {
  local repo reverted=0
  while IFS= read -r repo; do
    if [[ -n "$(git -C "$repo" status --porcelain 2>/dev/null)" ]]; then
      git -C "$repo" checkout -q -- .
      # CIPD installs packages (gperf, toolchains) into some dependencies' folders, untracked there.
      git -C "$repo" clean -fdq -e cipd/
      reverted=$((reverted + 1))
    fi
  done < <(tree_repositories)
  echo "reverted $reverted repositories"
}

# gclient sync resumes where it stopped, so a failed run is retried with a growing pause (1, 2, 4, 8, 15 min) and half
# the jobs each time, down to 2.
gclient_sync() {
  local attempt=1 jobs="$GCLIENT_JOBS" pause=60
  until (cd "$CHECKOUT" && gclient sync --reset --nohooks --no-history --jobs="$jobs"); do
    ((attempt < GCLIENT_ATTEMPTS)) || die "gclient sync failed $attempt times"
    echo "=== $(date '+%F %T') gclient sync failed (attempt $attempt of $GCLIENT_ATTEMPTS); retrying in ${pause}s"
    sleep "$pause"
    attempt=$((attempt + 1))
    jobs=$((jobs > 3 ? jobs / 2 : 2))
    pause=$((pause * 2 > 900 ? 900 : pause * 2))
  done
}

# The checkout at CHROMIUM_TAG, straight from Chromium's repository: a first checkout takes about an hour, a moved
# tag syncs only what changed and keeps out/, so the next build is incremental where it can be. A checkout already at
# the tag is left alone (FORCE_FETCH=1 syncs it again).
fetch() {
  require_tag
  ensure_tools
  if [[ -f "$BASE_MARKER" && "$(cat "$BASE_MARKER")" == "$CHROMIUM_TAG" && "${FORCE_FETCH:-0}" != 1 ]]; then
    echo "the checkout is at Chromium $CHROMIUM_TAG"
    echo "fetch exit 0"
    return
  fi
  step "Chromium $CHROMIUM_TAG in $CHECKOUT (target_os $TARGET_OS)"
  # Benchmarks and test corpora no build reads, 3 GB of the Android checkout.
  local custom_deps=""
  is_android && custom_deps="'src/third_party/jetstream/main': None, 'src/third_party/jetstream/v2.2': None, 'src/third_party/jetstream/v3.0': None, 'src/third_party/speedometer/main': None, 'src/third_party/speedometer/v2.0': None, 'src/third_party/speedometer/v2.1': None, 'src/third_party/speedometer/v3.0': None, 'src/third_party/speedometer/v3.1': None, "
  cat > "$CHECKOUT/.gclient" <<GCLIENT
solutions = [{'managed': False, 'name': 'src', 'url': 'https://chromium.googlesource.com/chromium/src.git@$CHROMIUM_TAG', 'custom_vars': {'checkout_pgo_profiles': True, 'source_tarball': False, 'siso_version': 'latest', }, 'custom_deps': {$custom_deps}, 'deps_file': 'DEPS', 'safesync_url': ''}]
target_os = [$TARGET_OS]
GCLIENT
  if [[ -d "$SRC/.git" ]]; then
    step "revert OpenArc's changes"
    revert_tree
    rm -rf "$SRC/.openarc-applied" "$BASE_MARKER"
    git -C "$SRC" fetch -q --depth=1 --no-tags origin "+refs/tags/$CHROMIUM_TAG:refs/tags/$CHROMIUM_TAG"
    git -C "$SRC" checkout -q --force "refs/tags/$CHROMIUM_TAG"
  fi
  step "gclient sync"
  gclient_sync
  if ! is_mac && ! is_android; then
    win_toolchain_current || win_toolchain
    win_env
  fi
  step "gclient runhooks"
  (cd "$CHECKOUT" && gclient runhooks)
  printf '%s\n' "$CHROMIUM_TAG" > "$BASE_MARKER"
  echo "fetch exit 0"
}

require_checkout() {
  require_tag
  [[ -f "$BASE_MARKER" ]] || die "no engine checkout at $SRC; run fetch"
  local base
  base="$(cat "$BASE_MARKER")"
  [[ "$base" == "$CHROMIUM_TAG" ]] || die "the checkout is at Chromium $base, not $CHROMIUM_TAG; run fetch"
}

link_xcode() {
  [[ -f "$XCODE_DIR/Contents/version.plist" ]] ||
    die "no hermetic Xcode at $XCODE_DIR; run script/chrome_engine.sh xcode on the Mac"
  mkdir -p "$SRC/build/mac_files"
  ln -sfn "$XCODE_DIR" "$SRC/build/mac_files/xcode_binaries"
}

apply_layer() {
  require_checkout
  step "OpenArc's engine layer"
  CHROME_ENGINE_TARGET="$LAYER_TARGET" bash "$REPO/Chromium/engine/apply.sh" "$SRC"
}

# What the layer was built from: Chromium/, the headers apply.sh copies and the cross-build fixes. pull on the Mac
# merges an arm64 and an x86_64 framework only when both were built from the same.
layer_hash() {
  (cd "$REPO" && find Chromium Sources -type f ! -name .DS_Store ! -name .gitkeep -print0 | sort -z | xargs -0 sha256sum
    sha256sum "$TOOLS_DIR/crossfix.py" | cut -d' ' -f1) | sha256sum | cut -c1-16
}

# The shape of a shipped Chrome (official, PGO, ThinLTO, Chrome's codecs), cross-compiled for mac and win.
gen() {
  local args="$SRC/$OUT/args.gn"
  local platform
  case "$TARGET" in
    mac) platform=$'target_os = "mac"\ntarget_cpu = "arm64"\nuse_system_xcode = false' ;;
    mac-x64) platform=$'target_os = "mac"\ntarget_cpu = "x64"\nuse_system_xcode = false' ;;
    linux) platform=$'target_os = "linux"\ntarget_cpu = "x64"\nuse_sysroot = true' ;;
    win) platform=$'target_os = "win"\ntarget_cpu = "x64"' ;;
    win-arm64) platform=$'target_os = "win"\ntarget_cpu = "arm64"' ;;
    # Desktop-class Android brings the extension system. 64-bit only, and without lint and Error Prone, which check
    # Chromium's own code.
    android) platform=$'target_os = "android"\ntarget_cpu = "arm64"\nis_desktop_android = true\nenable_android_secondary_abi = false\nandroid_static_analysis = "off"' ;;
  esac
  [[ "$LAYER_TARGET" == win ]] && win_env
  mkdir -p "$SRC/$OUT"
  python3 "$TOOLS_DIR/engine_args.py" "$args" gen <<EOF
$platform
is_official_build = true
is_debug = false
is_component_build = false
symbol_level = 0
blink_symbol_level = 0
v8_symbol_level = 0
$(is_mac && echo "enable_dsyms = false" || true)
dcheck_always_on = false
enable_expensive_dchecks = false
proprietary_codecs = true
ffmpeg_branding = "Chrome"
enable_widevine = true
disable_fieldtrial_testing_config = true
clang_use_chrome_plugins = false
enable_precompiled_headers = false
enable_resource_allowlist_generation = false
${EXTRA_GN_ARGS:-}
EOF
  step "gn gen $OUT"
  (cd "$SRC" && gn gen "$OUT")
  (cd "$SRC" && gn args "$OUT" --list --short) |
    grep -E '^(target_os|target_cpu|host_os|use_system_xcode|is_official_build|use_thin_lto|chrome_pgo_phase|proprietary_codecs|use_lld) =' || true
}

# An incremental build can reuse GN files from an older crossfix. Verify both toolchains
# after Ninja regenerates them, before marking the build current or packaging it.
check_snapshot_abi() {
  [[ "$TARGET" == mac || "$TARGET" == win-arm64 ]] || return 0
  if [[ "$TARGET" == win-arm64 ]]; then
    # Stale ninja files for both host toolchains can survive a switch.
    grep -Eq 'command = .*/clang_x64_v8_arm64/mksnapshot .*snapshot_blob[.]bin' "$SRC/$OUT/toolchain.ninja" ||
      die "V8 snapshot_blob.bin needs the ARM64 generator; run prepare and build"
  fi
  local dir file flags=()
  for dir in clang_x64_v8_arm64/obj obj; do
    file="$SRC/$OUT/$dir/v8/v8_base_without_compiler.ninja"
    grep -qw -- -DV8_TARGET_ARCH_ARM64 "$file" || die "missing V8 arm64 defines in $file; run prepare"
    if grep -qw -- -DV8_ENABLE_CONTROL_FLOW_INTEGRITY "$file"; then
      flags+=(signed)
    else
      flags+=(plain)
    fi
  done
  [[ "${flags[0]}" == "${flags[1]}" ]] || die "V8 snapshot and target disagree on return addresses; run prepare and build"
}

prepare() {
  require_checkout
  if is_mac; then
    link_xcode
  fi
  if [[ "$TARGET" != linux ]] && ! is_android; then
    step "cross-build fixes"
    python3 "$TOOLS_DIR/crossfix.py" "$SRC" "${TARGET%-x64}"
  fi
  apply_layer
  gen
  echo "prepare exit 0"
}

build() {
  [[ -f "$SRC/$OUT/args.gn" ]] || die "no $OUT; run prepare"
  # Pick up a key added, rotated or removed since prepare, keeping the other GN settings.
  python3 "$TOOLS_DIR/engine_args.py" "$SRC/$OUT/args.gn" build
  if [[ "$TARGET" == mac || "$TARGET" == win-arm64 ]]; then
    python3 "$TOOLS_DIR/crossfix.py" "$SRC" "${TARGET%-x64}"
  fi
  apply_layer
  [[ "$LAYER_TARGET" == win ]] && win_env
  is_mac && link_xcode
  local -a targets=(chrome_framework)
  is_mac || targets=(chrome)
  is_android && targets=("${ANDROID_TARGETS[@]}")
  # Linux: Chrome's setuid sandbox helper, for systems that keep unprivileged user namespaces from Chrome's own
  # sandbox (docs/gpui-shell.md).
  [[ "$TARGET" == linux ]] && targets+=(chrome_sandbox)
  step "build ${targets[*]}"
  # -k 0 builds everything it can past a failure, so a layer error shows up at the end of a first build together
  # with the rest, and the next run only rebuilds what failed. The build yields the host to everything else: idle
  # CPU and disk priority, and NINJA_JOBS, when set, caps the jobs autoninja would run.
  local idle=(nice -n 19) jobs=()
  command -v ionice >/dev/null && idle=(ionice -c3 nice -n 19)
  [[ -n "${NINJA_JOBS:-}" ]] && jobs=(-j "$NINJA_JOBS")
  local layer
  layer="$(layer_hash)"
  (cd "$SRC" && "${idle[@]}" autoninja -C "$OUT" -k 0 "${jobs[@]}" "${targets[@]}") || die "build"
  check_snapshot_abi
  printf '%s\n' "$layer" > "$SRC/$OUT/.openarc-layer"
  echo "build exit 0"
}

# Chrome's credits page (chrome://credits), which the app shows for the engine's open-source licences.
package_credits() {
  local credits="$SRC/$OUT/gen/components/resources/about_credits.html"
  [[ -f "$credits" ]] || die "no $credits"
  cp "$credits" "$ARTIFACTS/dist/about_credits.html"
}

# Windows and Linux: the files Chrome runs from, flat in artifacts/dist, where the GPUI shell's builds take them.
package_files() {
  local out="$SRC/$OUT"
  local -a files
  if [[ "$TARGET" == linux ]]; then
    [[ -f "$out/chrome" ]] || die "no built chrome in $out"
    files=(chrome chrome_crashpad_handler chrome_sandbox icudtl.dat snapshot_blob.bin v8_context_snapshot.bin
      libEGL.so libGLESv2.so libvk_swiftshader.so libvulkan.so.1 vk_swiftshader_icd.json)
  else
    [[ -f "$out/chrome.dll" ]] || die "no built chrome.dll in $out"
    [[ -f "$out/$CHROMIUM_TAG.manifest" && -s "$out/$CHROMIUM_TAG.manifest" ]] ||
      die "missing or empty $out/$CHROMIUM_TAG.manifest"
    # Both Windows builds enable the separate renderer. Chromium chooses its DLL per machine.
    [[ -f "$out/chrome_renderer.dll" && -s "$out/chrome_renderer.dll" ]] ||
      die "missing or empty $out/chrome_renderer.dll"
    files=(chrome.exe chrome.dll chrome_renderer.dll chrome_elf.dll chrome_proxy.exe chrome_pwa_launcher.exe elevation_service.exe
      notification_helper.exe icudtl.dat snapshot_blob.bin v8_context_snapshot.bin d3dcompiler_47.dll
      dxcompiler.dll dxil.dll libEGL.dll libGLESv2.dll vk_swiftshader.dll vulkan-1.dll vk_swiftshader_icd.json
      chrome.VisualElementsManifest.xml)
  fi
  step "package the engine's files"
  rm -rf "$ARTIFACTS/dist"
  mkdir -p "$ARTIFACTS/dist"
  local file
  for file in "${files[@]}"; do
    [[ -e "$out/$file" ]] && cp -L "$out/$file" "$ARTIFACTS/dist/"
  done
  # Chrome looks for its sandbox helper as chrome-sandbox beside its executable.
  [[ -f "$ARTIFACTS/dist/chrome_sandbox" ]] && mv "$ARTIFACTS/dist/chrome_sandbox" "$ARTIFACTS/dist/chrome-sandbox"
  cp -L "$out"/*.pak "$ARTIFACTS/dist/"
  # Windows: chrome.exe's side-by-side manifest names the version's assembly (<version>.manifest).
  [[ "$LAYER_TARGET" == win ]] && cp -L "$out/$CHROMIUM_TAG.manifest" "$ARTIFACTS/dist/"
  rsync -a --copy-links "$out/locales" "$ARTIFACTS/dist/"
  [[ -d "$out/MEIPreload" ]] && rsync -a --copy-links "$out/MEIPreload" "$ARTIFACTS/dist/"
  package_credits
  printf '%s\n' "$CHROMIUM_TAG" > "$ARTIFACTS/dist/.chromium-version"
  cp "$SRC/$OUT/.openarc-layer" "$ARTIFACTS/dist/.openarc-layer" 2>/dev/null || true
  du -sh "$ARTIFACTS/dist"
  echo "package exit 0"
}

# Android: the APKs, Chromium's credits page and what the app compiles against (api.jar, libraries.txt).
package_android() {
  local out="$SRC/$OUT" apk
  step "package the Android APKs"
  rm -rf "$ARTIFACTS/dist"
  mkdir -p "$ARTIFACTS/dist"
  for apk in "$out"/apks/*.apk; do
    [[ -f "$apk" ]] || die "no built APK in $out/apks"
    cp "$apk" "$ARTIFACTS/dist/"
  done
  [[ -f "$out/gen/components/resources/about_credits.html" ]] && package_credits
  python3 "$TOOLS_DIR/android_api.py" "$SRC" "$out" "$ARTIFACTS/dist" || die "android_api.py"
  printf '%s\n' "$CHROMIUM_TAG" > "$ARTIFACTS/dist/.chromium-version"
  cp "$out/.openarc-layer" "$ARTIFACTS/dist/.openarc-layer" 2>/dev/null || true
  du -sh "$ARTIFACTS/dist"
  echo "package exit 0"
}

# Android: OpenArc's own APK from the libraries script/chrome_engine.sh put in app-libraries.
app() {
  is_android || die "app is for the android target"
  require_checkout
  apply_layer
  local prebuilt="$SRC/openarc/app/prebuilt"
  mkdir -p "$prebuilt"
  # Only what changed is written, so the rest is not built again.
  rsync -rc --delete --exclude '*.info' --exclude AndroidManifest.xml --exclude /lib "$ROOT/app-libraries/" "$prebuilt/"
  python3 "$SRC/openarc/app/prepare.py" "$SRC" || die "prepare.py"
  step "build OpenArc.apk"
  local jobs=()
  [[ -n "${NINJA_JOBS:-}" ]] && jobs=(-j "$NINJA_JOBS")
  # The APK's targets first appear with app/prebuilt.
  (cd "$SRC" && gn gen "$OUT" && nice -n 19 autoninja -C "$OUT" "${jobs[@]}" openarc_apk) || die "build OpenArc.apk"
  rm -rf "$ARTIFACTS/app"
  mkdir -p "$ARTIFACTS/app"
  cp "$SRC/$OUT/apks/OpenArc.apk" "$ARTIFACTS/app/"
  [[ -f "$SRC/$OUT/apks/OpenArc.apk.mapping" ]] && cp "$SRC/$OUT/apks/OpenArc.apk.mapping" "$ARTIFACTS/app/"
  du -sh "$ARTIFACTS/app/OpenArc.apk"
  echo "app exit 0"
}

package() {
  require_checkout
  check_snapshot_abi
  if is_android; then
    package_android
    return
  fi
  if ! is_mac; then
    package_files
    return
  fi
  local framework="$SRC/$OUT/$FRAMEWORK"
  [[ -d "$framework" ]] || die "no built framework at $framework"
  step "package $FRAMEWORK"
  rm -rf "$ARTIFACTS/dist"
  mkdir -p "$ARTIFACTS/dist"
  # The framework's own Versions links stay; links out of it are copied.
  rsync -a --copy-unsafe-links "$framework" "$ARTIFACTS/dist/"
  package_credits
  printf '%s\n' "$CHROMIUM_TAG" > "$ARTIFACTS/dist/.chromium-version"
  cp "$SRC/$OUT/.openarc-layer" "$ARTIFACTS/dist/.openarc-layer" 2>/dev/null || true
  du -sh "$ARTIFACTS/dist/$FRAMEWORK"
  echo "package exit 0"
}

case "$COMMAND" in
  tools) ensure_tools ;;
  fetch | win-toolchain | prepare | apply | gen | build | package | all | app)
    link_shared_checkout
    lock_checkout
    case "$COMMAND" in
      fetch) fetch ;;
      win-toolchain) win_toolchain ;;
      prepare) prepare ;;
      apply) apply_layer ;;
      gen) require_checkout; gen ;;
      build) build ;;
      package) package ;;
      all) prepare; build; package ;;
      app) app ;;
    esac
    ;;
  help | -h | --help)
    sed -n '2,26p' "$0"
    ;;
  *) die "unknown command $COMMAND" ;;
esac
