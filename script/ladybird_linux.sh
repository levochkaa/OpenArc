#!/usr/bin/env bash
# Builds OpenArc's Ladybird engine for Linux (docs/ladybird-engine.md, "Linux"): Ladybird at Ladybird/engine/
# LADYBIRD_COMMIT with OpenArc's patches and its Linux layer (Ladybird/engine/linux), as the process `openarc-ladybird`
# with Ladybird's helpers, libraries and resources. Runs on the Linux build host (`wsl`), in a tree of its own
# (~/ladybird-linux), inside a container of Ubuntu 22.04 with gcc 14 and CMake 3.30+ (Ladybird needs both; the host's
# own are older), so the result runs on the host's glibc (script/ladybird_linux/Dockerfile).
#
#   fetch    clone Ladybird into the build root and check out LADYBIRD_COMMIT
#   image    build the container image (once)
#   build    apply OpenArc's layer and patches (Ladybird/engine/apply.sh), then build the host and Ladybird's helpers
#   package  lay the engine out in ~/ladybird-linux/dist: bin/openarc-ladybird, libexec/, lib/, share/Lagom
#   all      fetch, image, build and package
#   status   the build root's commit and the packaged engine's
#
# script/gpui_shell.sh linux-build copies the packaged engine beside the shell (ladybird/ in its folder).
# OPENARC_LADYBIRD_LINUX_JOBS caps the compile jobs (8 by default; the host builds Chromium too).
set -euo pipefail

COMMAND="${1:-help}"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HOST="${OPENARC_LADYBIRD_LINUX_HOST:-wsl}"
BUILD_ROOT='$HOME/ladybird-linux'
COMMIT="$(tr -d '[:space:]' < "$ROOT_DIR/Ladybird/engine/LADYBIRD_COMMIT")"
JOBS="${OPENARC_LADYBIRD_LINUX_JOBS:-8}"
IMAGE="openarc-ladybird-build:jammy"

log() { printf '==> %s\n' "$*"; }

remote() { ssh "$HOST" "set -euo pipefail; $*"; }

# The container runs as the host's user, with the build root at the same path, so the build's paths are the host's.
in_container() {
  remote "docker run --rm --init -u \$(id -u):\$(id -g) -v $BUILD_ROOT:$BUILD_ROOT -w $BUILD_ROOT/ladybird \
    $IMAGE nice -n 15 $*"
}

fetch() {
  log "fetching Ladybird $COMMIT into $HOST:~/ladybird-linux/ladybird"
  remote "mkdir -p $BUILD_ROOT && cd $BUILD_ROOT
    if [ ! -d ladybird/.git ]; then git init -q ladybird && git -C ladybird remote add origin https://github.com/LadybirdBrowser/ladybird.git; fi
    cd ladybird
    if [ \"\$(git rev-parse HEAD 2>/dev/null)\" != $COMMIT ]; then
      git checkout -q -- . 2>/dev/null || true
      rm -rf .openarc-applied
      git fetch -q --depth 1 origin $COMMIT
      git checkout -q FETCH_HEAD
    fi"
}

image() {
  log "building the container image $IMAGE"
  prepare_files
  remote "cd $BUILD_ROOT/openarc/script/ladybird_linux && nice -n 10 docker build -q -t $IMAGE ."
}

# The layer, its patches, the contract headers apply.sh copies and this script's container files, at their paths in
# the repository.
prepare_files() {
  remote "mkdir -p $BUILD_ROOT/openarc"
  (cd "$ROOT_DIR" && rsync -a --delete --relative Ladybird/engine Sources/Browser/LadybirdEngine/BrowserLadybirdEngine.h \
    Sources/Browser/ChromeEngine/BrowserChromeEngine.h script/ladybird_linux "$HOST:ladybird-linux/openarc/")
}

prepare() {
  prepare_files
  remote "$BUILD_ROOT/openarc/Ladybird/engine/apply.sh $BUILD_ROOT/ladybird"
}

build() {
  prepare
  log "building Ladybird and OpenArc's host ($JOBS jobs)"
  # vcpkg's ports build with gcc 14 (Ladybird's own dependency build), Ladybird itself with clang 22: gcc 14 leaves
  # LibWeb's consteval constructors out (an undefined std::construct_at<Utf16View> at link).
  in_container ./Meta/ladybird.py deps --preset Release --cc gcc-14 --cxx g++-14 -j "$JOBS"
  # Reconfigure existing trees too. Ladybird otherwise targets the build machine's CPU in both C++ and Rust.
  in_container cmake --preset Release -S . -B Build/release -DLADYBIRD_BASELINE_CPU_TARGET=ON \
    -DCMAKE_C_COMPILER=clang-22 -DCMAKE_CXX_COMPILER=clang++-22 -DVCPKG_MANIFEST_INSTALL=OFF \
    -DVCPKG_TARGET_TRIPLET=x64-linux-dynamic -DVCPKG_HOST_TRIPLET=x64-linux-dynamic
  in_container ninja -C Build/release -j "$JOBS" openarc_ladybird_host
}

package() {
  prepare
  log "packaging $HOST:~/ladybird-linux/dist"
  in_container bash "$BUILD_ROOT/openarc/script/ladybird_linux/package.sh" "$BUILD_ROOT"
}

status() {
  remote "cd $BUILD_ROOT; echo \"tree: \$(git -C ladybird rev-parse HEAD 2>/dev/null || echo none)\"
    echo \"dist: \$(cat dist/.ladybird-commit 2>/dev/null || echo none)\"; echo \"wanted: $COMMIT\""
}

case "$COMMAND" in
  fetch) fetch ;;
  image) image ;;
  build) build ;;
  package) package ;;
  all) fetch; image; build; package ;;
  status) status ;;
  *) sed -n '2,17p' "$0"; exit 1 ;;
esac
