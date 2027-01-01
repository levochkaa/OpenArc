#!/usr/bin/env bash
# Builds OpenArc's Ladybird engine (Ladybird's libraries and helpers with Ladybird/engine) and brings it to this
# checkout. See docs/ladybird-engine.md.
#
#   fetch    clone Ladybird into the build root and check out Ladybird/engine/LADYBIRD_COMMIT
#   prepare  apply OpenArc's layer and patches (Ladybird/engine/apply.sh)
#   build    prepare, then build the layer and Ladybird's helpers (Meta/ladybird.py, Release)
#   package  put "OpenArc Ladybird.framework" together in the build root's dist/
#   pull     copy the framework to ThirdParty/ladybird-engine/export of the primary checkout, universal when the
#            x86_64 build is of the same commit and layer
#   all      fetch, build, package and pull
#   status   the build root's commit and the exported framework's version
#
# Ladybird builds natively on macOS only (its vcpkg ports and Metal code), so this runs on the Mac, at low
# priority and in a slot (docs/build-slots.md): OPENARC_LADYBIRD_JOBS caps the compile jobs (default: half the cores). OPENARC_LADYBIRD_ARCH=x86_64
# builds and packages the Intel one in its own tree (ladybird-x86_64, a worktree of the arm64 clone, and dist-x86_64),
# with an x86_64 Python, so Ladybird's build picks the x64-osx triplet; its build tools run under Rosetta.
set -euo pipefail

COMMAND="${1:-help}"
[[ $# -gt 0 ]] && shift

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENGINE_DIR="$ROOT_DIR/Ladybird/engine"
BUILD_ROOT="${OPENARC_LADYBIRD_ROOT:-$HOME/ladybird-engine}"
ARCH="${OPENARC_LADYBIRD_ARCH:-arm64}"
CLONE="$BUILD_ROOT/ladybird"
case "$ARCH" in
  arm64) SOURCE="$CLONE" DIST="$BUILD_ROOT/dist" TRIPLET=arm64-osx-dynamic ;;
  x86_64) SOURCE="$BUILD_ROOT/ladybird-x86_64" DIST="$BUILD_ROOT/dist-x86_64" TRIPLET=x64-osx-dynamic ;;
  *) echo "error: OPENARC_LADYBIRD_ARCH is arm64 or x86_64, not $ARCH" >&2; exit 2 ;;
esac
X86_64_DIST="$BUILD_ROOT/dist-x86_64"
BUILD_DIR="$SOURCE/Build/release"
FRAMEWORK_NAME="OpenArc Ladybird"
FRAMEWORK="$FRAMEWORK_NAME.framework"
COMMIT="$(tr -d '[:space:]' < "$ENGINE_DIR/LADYBIRD_COMMIT")"
JOBS="${OPENARC_LADYBIRD_JOBS:-$(( $(sysctl -n hw.ncpu) / 2 ))}"
# The build's copy of the framework's helpers and resources, and the list of helpers with their entitlements
# (Ladybird/engine/CMakeLists.txt).
STAGE="$BUILD_DIR/openarc-ladybird"

primary_checkout_root() {
  local common
  common="$(git -C "$ROOT_DIR" rev-parse --path-format=absolute --git-common-dir)"
  dirname "$common"
}
EXPORT_DIR="${OPENARC_LADYBIRD_ENGINE_EXPORT:-$(primary_checkout_root)/ThirdParty/ladybird-engine/export}"

# shellcheck source=script/build_slot.sh
source "$ROOT_DIR/script/build_slot.sh"

log() { printf '==> %s\n' "$*"; }

fetch() {
  mkdir -p "$BUILD_ROOT"
  if [[ ! -d "$CLONE/.git" ]]; then
    log "cloning Ladybird into $CLONE"
    git clone --filter=blob:none https://github.com/LadybirdBrowser/ladybird.git "$CLONE"
  fi
  if ! git -C "$CLONE" cat-file -e "$COMMIT^{commit}" 2>/dev/null; then
    git -C "$CLONE" fetch origin
  fi
  if [[ ! -e "$SOURCE/.git" ]]; then
    log "adding the $ARCH tree $SOURCE"
    git -C "$CLONE" worktree add --detach "$SOURCE" "$COMMIT"
  fi
  if [[ "$(git -C "$SOURCE" rev-parse HEAD)" != "$COMMIT" ]]; then
    log "checking out $COMMIT"
    # The layer's own files and patches go again on top.
    git -C "$SOURCE" checkout -- .
    rm -rf "$SOURCE/.openarc-applied"
    git -C "$SOURCE" checkout --quiet "$COMMIT"
  fi
}

prepare() {
  [[ -e "$SOURCE/.git" ]] || fetch
  if [[ "$(git -C "$SOURCE" rev-parse HEAD)" != "$COMMIT" ]]; then
    echo "error: $SOURCE is at $(git -C "$SOURCE" rev-parse --short HEAD), not $COMMIT; run fetch" >&2
    exit 1
  fi
  "$ENGINE_DIR/apply.sh" "$SOURCE"
}

# What the layer is built from (Ladybird/engine): pull merges an arm64 and an x86_64 build only of the same.
layer_hash() {
  (cd "$ROOT_DIR" && find Ladybird/engine -type f ! -name .DS_Store -print0 | sort -z | xargs -0 shasum -a 256) |
    shasum -a 256 | cut -c1-16
}

build() {
  prepare
  log "building Ladybird and OpenArc's layer for $ARCH ($JOBS jobs)"
  local layer
  layer="$(layer_hash)"
  # GNU make for vcpkg's autotools ports and rustup's cargo for LibJS's Rust parts (rust-toolchain.toml picks the
  # version); the build runs at low priority so the Mac stays usable.
  (
    cd "$SOURCE"
    export PATH="/opt/homebrew/opt/make/libexec/gnubin:/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
    rustup install >/dev/null
    local python=(python3)
    if [[ "$ARCH" == x86_64 ]]; then
      rustup target add x86_64-apple-darwin >/dev/null
      # Ladybird's build takes the vcpkg triplet from Python's architecture and CMake the one it compiles for from
      # CMAKE_OSX_ARCHITECTURES; the tools it builds and runs are x86_64 too, under Rosetta. vcpkg then takes the
      # x64 triplet for the host's, so it passes no architecture to the ports it builds with Meson or autotools:
      # Meson takes the machine from its Python, and autotools leave it to the compiler. An x86_64 python3 and
      # compilers that add -arch x86_64, first in PATH, give both the Intel one.
      python=(arch -x86_64 /usr/bin/python3)
      export CMAKE_OSX_ARCHITECTURES=x86_64
      local wrappers="$BUILD_ROOT/x86_64-bin" tool
      mkdir -p "$wrappers"
      printf '#!/bin/sh\nexec /usr/bin/arch -x86_64 /usr/bin/python3 "$@"\n' > "$wrappers/python3"
      for tool in cc c++ clang clang++ gcc g++; do
        # rustc names the architecture itself when it links a tool that runs during the build on this Mac.
        printf '#!/bin/sh\ncase " $* " in *" -arch arm64 "*) exec /usr/bin/%s "$@" ;; esac\nexec /usr/bin/%s -arch x86_64 "$@"\n' \
          "$tool" "$tool" > "$wrappers/$tool"
      done
      chmod 755 "$wrappers"/*
      export PATH="$wrappers:$PATH"
      # Let Ladybird configure the dependency triplets and toolchain, without compiling a target yet. rustc reports
      # its host triple even under Rosetta, and Ladybird asks it again unless the cache entry is a STRING.
      nice -n 10 "${python[@]}" ./Meta/ladybird.py build --preset Release -j "$JOBS" help >/dev/null
      # This tree is a worktree and Ladybird keeps vcpkg in the clone's; without it CMake looks for vcpkg here.
      LADYBIRD_MAIN_SOURCE_DIR="$CLONE" nice -n 10 cmake -S "$SOURCE" -B "$BUILD_DIR" -DLADYBIRD_BASELINE_CPU_TARGET=ON \
        -DRUST_TARGET_TRIPLE:STRING=x86_64-apple-darwin
      # Cargo builds its build scripts and proc macros for the host. Keep those off the x86_64 cc wrapper.
      export CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER=/usr/bin/cc
      LADYBIRD_MAIN_SOURCE_DIR="$CLONE" nice -n 10 ninja -C "$BUILD_DIR" -j "$JOBS" openarc_ladybird
    else
      # The Release preset compiles for this Mac's own processor, and an older one stops at an instruction it lacks.
      nice -n 10 "${python[@]}" ./Meta/ladybird.py build --preset Release -j "$JOBS" help >/dev/null
      nice -n 10 cmake -S "$SOURCE" -B "$BUILD_DIR" -DLADYBIRD_BASELINE_CPU_TARGET=ON
      nice -n 10 ninja -C "$BUILD_DIR" -j "$JOBS" openarc_ladybird
    fi
  )
  printf '%s\n' "$layer" > "$BUILD_DIR/.openarc-layer"
}

# The loader also enforces each dependency's minimum. A helper or dylib can pick up the build host's
# macOS version even when the framework itself targets 14.4.
check_deployment_target() {
  local version="$1"
  local binaries=("$version/$FRAMEWORK_NAME" "$version/Helpers/"* "$version/Libraries/"*.dylib)
  xcrun otool -arch "$ARCH" -l "${binaries[@]}" | awk -v expected="${#binaries[@]}" -v arch="$ARCH" '
    /:$/ { file = $0 }
    $1 == "cmd" { command = $2 }
    (command == "LC_BUILD_VERSION" && $1 == "minos") ||
    (command == "LC_VERSION_MIN_MACOSX" && $1 == "version") {
      count++
      split($2, v, /[.]/)
      if (v[1] > 14 || (v[1] == 14 && (v[2] > 4 || (v[2] == 4 && v[3] > 0)))) {
        print file, arch, "requires macOS", $2, "(expected 14.4 or earlier)" > "/dev/stderr"
        failed = 1
      }
    }
    END {
      if (count != expected) {
        print "missing macOS deployment target for", arch, "(" count "/" expected " binaries)" > "/dev/stderr"
        failed = 1
      }
      exit failed
    }'
}

package() {
  local layer="$BUILD_DIR/lib/$FRAMEWORK_NAME"
  [[ -f "$STAGE/helpers.tsv" ]] || { echo "error: no helpers at $STAGE; run build" >&2; exit 1; }
  [[ -f "$layer" ]] || { echo "error: the layer did not build ($layer); run build" >&2; exit 1; }
  grep -qx 'LADYBIRD_BASELINE_CPU_TARGET:BOOL=ON' "$BUILD_DIR/CMakeCache.txt" ||
    { echo "error: $BUILD_DIR is compiled for this Mac's processor alone; run build" >&2; exit 1; }

  local out="$DIST/$FRAMEWORK"
  local version="$out/Versions/A"
  log "packaging $out"
  rm -rf "$out"
  mkdir -p "$version/Helpers" "$version/Libraries" "$version/Resources"

  cp "$layer" "$version/$FRAMEWORK_NAME"
  local helper entitlements
  while IFS=$'\t' read -r helper entitlements; do
    [[ -n "$helper" ]] || continue
    cp "$STAGE/Helpers/$helper" "$version/Helpers/$helper"
  done < "$STAGE/helpers.tsv"

  # The build's binaries find their libraries through absolute rpaths into the build tree; the framework carries the
  # whole closure of @rpath libraries under the names they are loaded by.
  local search=("$BUILD_DIR/lib" "$BUILD_DIR/vcpkg_installed/$TRIPLET/lib")
  local queue=("$version/$FRAMEWORK_NAME" "$version/Helpers/"*)
  local seen=" "
  while ((${#queue[@]})); do
    local binary="${queue[0]}"
    queue=("${queue[@]:1}")
    local name
    while read -r name; do
      [[ "$seen" == *" $name "* ]] && continue
      seen+="$name "
      local dir found=""
      for dir in "${search[@]}"; do
        if [[ -e "$dir/$name" ]]; then found="$dir/$name"; break; fi
      done
      [[ -n "$found" ]] || { echo "error: $name (needed by $(basename "$binary")) is not in the build" >&2; exit 1; }
      cp -L "$found" "$version/Libraries/$name"
      chmod 755 "$version/Libraries/$name"
      queue+=("$version/Libraries/$name")
    done < <(otool -L "$binary" | sed -n 's|^[[:space:]]*@rpath/\(.*\) (compatibility .*|\1|p' | grep -v '\.framework/')
  done

  ditto "$STAGE/Resources" "$version/Resources"
  # Each helper runs with the hardened runtime and the entitlements Ladybird signs it with, which the app build and the
  # release signing sign it with again; library validation stays off, as the helpers load Ladybird's libraries from the
  # framework and a development build signs those ad hoc.
  mkdir -p "$version/Resources/Entitlements"
  while IFS=$'\t' read -r helper entitlements; do
    [[ -n "$helper" ]] || continue
    cp "$entitlements" "$version/Resources/Entitlements/$helper.entitlements"
    /usr/libexec/PlistBuddy -c 'Add :com.apple.security.cs.disable-library-validation bool true' \
      "$version/Resources/Entitlements/$helper.entitlements" >/dev/null
  done < "$STAGE/helpers.tsv"
  # Ladybird's license and those of the vcpkg libraries it carries (Credits.html points here).
  mkdir -p "$version/Resources/Licenses"
  cp "$SOURCE/LICENSE" "$version/Resources/Licenses/Ladybird.txt"
  local copyright
  for copyright in "$BUILD_DIR"/vcpkg_installed/$TRIPLET/share/*/copyright; do
    [[ -f "$copyright" ]] || continue
    cp "$copyright" "$version/Resources/Licenses/$(basename "$(dirname "$copyright")").txt"
  done
  cat > "$version/Resources/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>$FRAMEWORK_NAME</string>
  <key>CFBundleIdentifier</key>
  <string>com.levochkaa.OpenArc.Ladybird</string>
  <key>CFBundleName</key>
  <string>$FRAMEWORK_NAME</string>
  <key>CFBundlePackageType</key>
  <string>FMWK</string>
  <key>CFBundleShortVersionString</key>
  <string>${COMMIT:0:10}</string>
  <key>CFBundleVersion</key>
  <string>${COMMIT:0:10}</string>
</dict>
</plist>
PLIST

  # The framework's binary loads its libraries from Libraries/, the helpers from ../Libraries, the libraries from
  # beside themselves.
  local file
  fix_rpaths() {
    local target="$1" wanted="$2" existing
    while read -r existing; do
      if [[ -n "$existing" ]]; then install_name_tool -delete_rpath "$existing" "$target" 2>/dev/null || true; fi
    done < <(otool -l "$target" | awk '/cmd LC_RPATH/ { getline; getline; print $2 }')
    install_name_tool -add_rpath "$wanted" "$target" 2>/dev/null
  }
  fix_rpaths "$version/$FRAMEWORK_NAME" "@loader_path/Libraries"
  install_name_tool -id "@rpath/$FRAMEWORK/Versions/A/$FRAMEWORK_NAME" "$version/$FRAMEWORK_NAME" 2>/dev/null
  for file in "$version/Helpers/"*; do
    fix_rpaths "$file" "@executable_path/../Libraries"
  done
  for file in "$version/Libraries/"*.dylib; do
    fix_rpaths "$file" "@loader_path"
  done

  ln -sfn A "$out/Versions/Current"
  ln -sfn "Versions/Current/$FRAMEWORK_NAME" "$out/$FRAMEWORK_NAME"
  ln -sfn Versions/Current/Resources "$out/Resources"
  ln -sfn Versions/Current/Helpers "$out/Helpers"
  ln -sfn Versions/Current/Libraries "$out/Libraries"
  printf '%s\n' "$COMMIT" > "$DIST/.ladybird-commit"
  cp "$BUILD_DIR/.openarc-layer" "$DIST/.openarc-layer" 2>/dev/null || rm -f "$DIST/.openarc-layer"

  check_deployment_target "$version"
  sign_ad_hoc "$out"
  du -sh "$out"
}

# Ad hoc signatures, as the app build re-signs the framework with its own identity.
sign_ad_hoc() {
  local out="$1" version="$1/Versions/A" file
  for file in "$version/Libraries/"*.dylib; do
    codesign --force --sign - "$file" 2>/dev/null
  done
  for file in "$version/Helpers/"*; do
    codesign --force --sign - --options runtime --entitlements "$version/Resources/Entitlements/$(basename "$file").entitlements" "$file" 2>/dev/null
  done
  codesign --force --sign - "$out" 2>/dev/null
}

# Whether the x86_64 package is of the arm64 one's commit and layer, so pull merges it in. OPENARC_LADYBIRD_ARCHS=arm64
# skips it; =universal fails without it.
x86_64_matches() {
  local wanted="${OPENARC_LADYBIRD_ARCHS:-auto}" reason=""
  [[ "$wanted" != arm64 ]] || return 1
  if [[ ! -d "$X86_64_DIST/$FRAMEWORK" ]]; then
    reason="there is none at $X86_64_DIST"
  elif [[ "$(cat "$X86_64_DIST/.ladybird-commit" 2>/dev/null)" != "$(cat "$DIST/.ladybird-commit")" ]]; then
    reason="it is of another Ladybird commit"
  elif [[ ! -s "$X86_64_DIST/.openarc-layer" || ! -s "$DIST/.openarc-layer" ]]; then
    reason="a package has no layer hash"
  elif [[ "$(cat "$X86_64_DIST/.openarc-layer" 2>/dev/null)" != "$(cat "$DIST/.openarc-layer" 2>/dev/null)" ]]; then
    reason="it was built from another layer"
  fi
  [[ -n "$reason" ]] || return 0
  if [[ "$wanted" == universal ]]; then
    echo "error: no matching x86_64 Ladybird: $reason" >&2
    exit 1
  fi
  log "the export is arm64 only: no matching x86_64 Ladybird ($reason)"
  return 1
}

pull() {
  [[ "$ARCH" == arm64 ]] || { echo "error: pull takes the arm64 package and merges the x86_64 one in" >&2; exit 2; }
  local source="$DIST/$FRAMEWORK"
  [[ -d "$source" ]] || { echo "error: no framework at $source; run package" >&2; exit 1; }
  log "copying to $EXPORT_DIR"
  mkdir -p "$EXPORT_DIR"
  rm -rf "${EXPORT_DIR:?}/$FRAMEWORK"
  if x86_64_matches; then
    log "merging the x86_64 framework in (universal)"
    python3 -I "$ROOT_DIR/script/universal_merge.py" "$source" "$X86_64_DIST/$FRAMEWORK" "$EXPORT_DIR/$FRAMEWORK"
    sign_ad_hoc "$EXPORT_DIR/$FRAMEWORK"
  else
    ditto "$source" "$EXPORT_DIR/$FRAMEWORK"
  fi
  cp "$DIST/.ladybird-commit" "$EXPORT_DIR/.ladybird-commit"
  lipo -archs "$EXPORT_DIR/$FRAMEWORK/Versions/A/$FRAMEWORK_NAME"
}

status() {
  if [[ -e "$SOURCE/.git" ]]; then
    echo "build root: $SOURCE at $(git -C "$SOURCE" rev-parse --short=10 HEAD) (wanted ${COMMIT:0:10})"
  else
    echo "build root: none at $SOURCE"
  fi
  if [[ -f "$EXPORT_DIR/.ladybird-commit" ]]; then
    echo "export: $EXPORT_DIR/$FRAMEWORK from $(cut -c1-10 "$EXPORT_DIR/.ladybird-commit")"
  else
    echo "export: none at $EXPORT_DIR"
  fi
}

case "$COMMAND" in
  fetch) fetch ;;
  prepare) prepare ;;
  build)
    openarc_take_build_slot "$ROOT_DIR/script/ladybird_engine.sh" build
    build
    ;;
  package) package ;;
  pull) pull ;;
  # The build as a run of its own: the slot is for the compiling alone.
  all) fetch; "$ROOT_DIR/script/ladybird_engine.sh" build; package; if [[ "$ARCH" == arm64 ]]; then pull; fi ;;
  status) status ;;
  *)
    sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'
    [[ "$COMMAND" == "help" ]] || exit 2
    ;;
esac
