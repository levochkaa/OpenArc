#!/usr/bin/env bash
# Builds OpenArc's Chrome engine (Chrome's framework with Chromium/engine) for
# macOS arm64 on a Linux x64 host; with CHROME_ENGINE_TARGET=linux or win, the
# GPUI shell's Chrome (the chrome executable or chrome.exe and chrome.dll with
# OpenArc's embedding layer, Chromium/engine/openarc/openarc_embed.h) for x64
# Linux or Windows, from the CEF tree of that target.
#
# Runs on the Linux build host. script/chrome_engine.sh on the Mac copies this
# directory, Chromium/engine and the engine's contract header to the host and
# calls these commands; see docs/chrome-engine.md.
#
# Layout under CHROME_ENGINE_ROOT (default: two levels above this script):
#   chromium/src/    plain Chromium: a copy of the CEF build root's checkout
#                    without src/cef and src/out, CEF's and OpenArc's CEF
#                    changes reverted; out/OpenArc_arm64 is the engine's out dir
#   openarc/tools/   this directory
#   openarc/repo/    Chromium/engine and Sources/Browser/ChromeEngine/
#                    BrowserChromeEngine.h at their repository paths
#   artifacts/dist/  the last OpenArc Framework.framework
#
# The CEF build root (CEF_CROSS_ROOT) gives the checkout to copy, depot_tools
# and the hermetic Xcode, so the engine builds from the same Chromium tag as
# the exported CEF.
set -euo pipefail

COMMAND="${1:-help}"
[[ $# -gt 0 ]] && shift

TOOLS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${CHROME_ENGINE_ROOT:-$(cd "$TOOLS_DIR/../.." && pwd)}"
CEF_ROOT="${CEF_CROSS_ROOT:-}"
SRC="$ROOT/chromium/src"
REPO="$ROOT/openarc/repo"
ARTIFACTS="$ROOT/artifacts"
TARGET="${CHROME_ENGINE_TARGET:-mac}"
case "$TARGET" in
  mac) OUT="out/OpenArc_arm64" ;;
  linux) OUT="out/OpenArc_x64" ;;
  # Its own name, so the Windows engine can build in the Linux engine's checkout (target_os linux and win).
  win) OUT="out/OpenArc_win_x64" ;;
  *) echo "error: CHROME_ENGINE_TARGET is mac, linux or win, not $TARGET" >&2; exit 1 ;;
esac
FRAMEWORK="OpenArc Framework.framework"
BASE_MARKER="$SRC/.openarc-engine-base"
CHROMIUM_TAG="${CHROMIUM_TAG:-}"

step() { echo; echo "=== $(date '+%F %T') $*"; }
die() { echo "=== $(date '+%F %T') FAILED: $*" >&2; exit 1; }

[[ -n "$CEF_ROOT" ]] || die "set CEF_CROSS_ROOT to the CEF build root"
export PATH="$CEF_ROOT/depot_tools:$PATH" DEPOT_TOOLS_UPDATE=0

# The Chromium tag of the CEF build root's checkout, from its .gclient.
cef_checkout_tag() {
  sed -n "s/.*src\.git@\([^']*\)'.*/\1/p" "$CEF_ROOT/chromium/.gclient" | head -n 1
}

# Every git repository of the tree: src and the dependencies DEPS checks out.
tree_repositories() {
  find "$SRC" -path "$SRC/out" -prune -o -name .git -print | sed 's|/\.git$||' | sort
}

# Undoes CEF's patches, OpenArc's CEF overrides and the CEF cross-build fixes
# in every repository of the tree. Ignored files (hook downloads, toolchains)
# and nested repositories stay.
revert_tree() {
  local repo reverted=0
  while IFS= read -r repo; do
    if [[ -n "$(git -C "$repo" status --porcelain 2>/dev/null)" ]]; then
      git -C "$repo" checkout -q -- .
      # CIPD installs packages (gperf, toolchains) into some dependencies' folders, untracked there.
      git -C "$repo" clean -fdq -e cipd/
      echo "reverted ${repo#"$ROOT/chromium/"}"
      reverted=$((reverted + 1))
    fi
  done < <(tree_repositories)
  echo "reverted $reverted repositories"
}

# A plain Chromium tree at CHROMIUM_TAG, copied from the CEF build root. Runs
# again only when the tag changes, so a later prepare keeps the build cache.
copy_tree() {
  [[ -n "$CHROMIUM_TAG" ]] || die "set CHROMIUM_TAG"
  if [[ -f "$BASE_MARKER" && "$(cat "$BASE_MARKER")" == "$CHROMIUM_TAG" ]]; then
    echo "the engine tree is at Chromium $CHROMIUM_TAG"
    return
  fi
  local cef_tag
  cef_tag="$(cef_checkout_tag)"
  [[ "$cef_tag" == "$CHROMIUM_TAG" ]] ||
    die "the CEF build root's checkout is at Chromium ${cef_tag:-?}, the engine needs $CHROMIUM_TAG; run script/cef_remote_build.sh fetch"
  step "copy Chromium $CHROMIUM_TAG from $CEF_ROOT/chromium"
  mkdir -p "$ROOT/chromium"
  # The engine's out dir is excluded, so --delete keeps it.
  # Windows: the toolchain's case-insensitive view is a mount in the CEF tree; this tree mounts its own.
  rsync -a --delete --exclude /src/out/ --exclude /src/cef/ \
    --exclude /src/third_party/depot_tools/win_toolchain/vs_files/ "$CEF_ROOT/chromium/" "$ROOT/chromium/"
  step "revert CEF's changes"
  revert_tree
  printf '%s\n' "$CHROMIUM_TAG" > "$BASE_MARKER"
}

link_xcode() {
  local xcode="$CEF_ROOT/xcode_binaries"
  [[ -f "$xcode/Contents/version.plist" ]] ||
    die "no hermetic Xcode at $xcode; run script/cef_remote_build.sh xcode on the Mac"
  mkdir -p "$SRC/build/mac_files"
  ln -sfn "$xcode" "$SRC/build/mac_files/xcode_binaries"
}

# Windows: Microsoft's toolchain the CEF build root downloaded (win_toolchain.sh), read through Chromium's
# case-insensitive ciopfs mount of this tree's copy.
win_env() {
  [[ "$TARGET" == win ]] || return 0
  [[ -f "$CEF_ROOT/win-toolchain/env.sh" ]] || die "no Windows toolchain in $CEF_ROOT"
  # shellcheck disable=SC1091
  source "$CEF_ROOT/win-toolchain/env.sh"
  export DEPOT_TOOLS_WIN_TOOLCHAIN=1
  ulimit -n "$(ulimit -Hn)"
  # The copied toolchain data names the CEF tree's view, so both are mounted (a reboot unmounts them).
  local tree toolchain
  for tree in "$SRC" "$CEF_ROOT/chromium/src"; do
    toolchain="$tree/third_party/depot_tools/win_toolchain"
    if [[ -d "$toolchain/vs_files.ciopfs" ]] && ! mountpoint -q "$toolchain/vs_files"; then
      mkdir -p "$toolchain/vs_files"
      "$SRC/build/ciopfs" -o use_ino "$toolchain/vs_files.ciopfs" "$toolchain/vs_files" ||
        die "cannot mount the toolchain in $tree"
    fi
  done
}

# Windows and Linux: CEF's own views_widget patch (BSD), which lets a widget be a child window of a native parent,
# the GPUI shell's page holder; the embedding layer hosts each page that way.
apply_foreign_parent() {
  [[ "$TARGET" != mac ]] || return 0
  local patch="$CEF_ROOT/cef/patch/patches/views_widget.patch"
  [[ -f "$patch" ]] || die "no $patch; run script/cef_remote_build.sh fetch for $TARGET"
  if git -C "$SRC" apply -p0 --reverse --check "$patch" 2>/dev/null; then
    return
  fi
  git -C "$SRC" apply -p0 "$patch" || die "CEF's views_widget.patch doesn't apply"
  echo "patched CEF's views_widget.patch"
}

apply_layer() {
  [[ -f "$BASE_MARKER" ]] || die "no engine tree at $SRC; run prepare"
  step "OpenArc's engine layer"
  bash "$REPO/Chromium/engine/apply.sh" "$SRC"
  apply_foreign_parent
}

# The CEF build's runtime shape (official, PGO, ThinLTO, Chrome's codecs),
# cross-compiled against the hermetic SDK.
gen() {
  local args="$SRC/$OUT/args.gn"
  local platform
  case "$TARGET" in
    mac) platform=$'target_os = "mac"\ntarget_cpu = "arm64"\nuse_system_xcode = false' ;;
    linux) platform=$'target_os = "linux"\ntarget_cpu = "x64"\nuse_sysroot = true' ;;
    win) platform=$'target_os = "win"\ntarget_cpu = "x64"' ;;
  esac
  win_env
  local wanted
  wanted="$(cat <<EOF
$platform
is_official_build = true
is_debug = false
is_component_build = false
symbol_level = 0
blink_symbol_level = 0
v8_symbol_level = 0
$([[ "$TARGET" == mac ]] && echo "enable_dsyms = false" || true)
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
)"
  mkdir -p "$SRC/$OUT"
  # Rewritten only when different: a new args.gn reruns gn for the whole tree.
  if [[ ! -f "$args" || "$(cat "$args")" != "$wanted" ]]; then
    printf '%s\n' "$wanted" > "$args"
  fi
  step "gn gen $OUT"
  (cd "$SRC" && gn gen "$OUT")
  (cd "$SRC" && gn args "$OUT" --list --short) |
    grep -E '^(target_os|target_cpu|host_os|use_system_xcode|is_official_build|use_thin_lto|chrome_pgo_phase|proprietary_codecs|use_lld) =' || true
}

prepare() {
  copy_tree
  if [[ "$TARGET" == mac ]]; then
    link_xcode
  fi
  if [[ "$TARGET" != linux ]]; then
    step "cross-build fixes"
    python3 "$TOOLS_DIR/crossfix.py" "$SRC"
  fi
  apply_layer
  gen
  echo "prepare exit 0"
}

build() {
  [[ -f "$SRC/$OUT/args.gn" ]] || die "no $OUT; run prepare"
  apply_layer
  win_env
  local -a targets=(chrome_framework)
  [[ "$TARGET" == mac ]] || targets=(chrome)
  # Linux: Chrome's setuid sandbox helper, for systems that keep unprivileged user namespaces from Chrome's own
  # sandbox (docs/gpui-shell.md).
  [[ "$TARGET" == linux ]] && targets+=(chrome_sandbox)
  step "build ${targets[*]}"
  # -k 0 builds everything it can past a failure, so a layer error shows up at
  # the end of a first build together with the rest, and the next run only
  # rebuilds what failed.
  # The build yields the host to everything else: idle CPU and disk priority,
  # and NINJA_JOBS, when set, caps the jobs autoninja would run.
  local idle=(nice -n 19) jobs=()
  command -v ionice >/dev/null && idle=(ionice -c3 nice -n 19)
  [[ -n "${NINJA_JOBS:-}" ]] && jobs=(-j "$NINJA_JOBS")
  (cd "$SRC" && "${idle[@]}" autoninja -C "$OUT" -k 0 "${jobs[@]}" "${targets[@]}") || die "build"
  echo "build exit 0"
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
    files=(chrome.exe chrome.dll chrome_elf.dll chrome_proxy.exe chrome_pwa_launcher.exe elevation_service.exe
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
  [[ "$TARGET" == win ]] && cp -L "$out"/*.manifest "$ARTIFACTS/dist/"
  rsync -a --copy-links "$out/locales" "$ARTIFACTS/dist/"
  [[ -d "$out/MEIPreload" ]] && rsync -a --copy-links "$out/MEIPreload" "$ARTIFACTS/dist/"
  printf '%s\n' "$CHROMIUM_TAG" > "$ARTIFACTS/dist/.chromium-version"
  du -sh "$ARTIFACTS/dist"
  echo "package exit 0"
}

package() {
  if [[ "$TARGET" != mac ]]; then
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
  printf '%s\n' "$CHROMIUM_TAG" > "$ARTIFACTS/dist/.chromium-version"
  du -sh "$ARTIFACTS/dist/$FRAMEWORK"
  echo "package exit 0"
}

case "$COMMAND" in
  prepare) prepare ;;
  apply) apply_layer ;;
  gen) gen ;;
  build) build ;;
  package) package ;;
  all) prepare; build; package ;;
  help|-h|--help)
    sed -n '2,20p' "$0"
    echo
    echo "Commands: prepare | apply | gen | build | package | all"
    ;;
  *) die "unknown command $COMMAND" ;;
esac
