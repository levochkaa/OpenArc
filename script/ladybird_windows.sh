#!/usr/bin/env bash
# Builds OpenArc's Ladybird engine for Windows (docs/ladybird-engine.md, "Windows"): Ladybird at Ladybird/engine/
# LADYBIRD_COMMIT with OpenArc's patches and its host (Ladybird/engine/linux with the Win32 side in
# Ladybird/engine/windows), as `openarc-ladybird.exe` with Ladybird's helpers, DLLs and resources. Ladybird builds
# on Windows only natively, with clang-cl and vcpkg's ports built at configure time, so this runs on the Windows
# machine (`ssh win`) in C:\lb (OPENARC_LADYBIRD_WINDOWS_ROOT): tools\, src\ (the tree, Build\release inside),
# dist\. The Linux build host, which sees C: at /mnt/c, applies the layer (Ladybird/engine/apply.sh).
#
#   toolchain  install Visual Studio 2022 Build Tools, LLVM 20.1.8, Python, rustup, CMake, Ninja, MinGit (once)
#   fetch      clone Ladybird into src\ and check out LADYBIRD_COMMIT
#   build      apply OpenArc's layer and patches, then build the host and Ladybird's helpers (vcpkg's ports the
#              first time: about an hour)
#   package    lay the engine out in dist\: bin\ (host, helpers, DLLs), share\Lagom, share\licenses
#   all        toolchain, fetch, build and package
#   status     the tree's commit, the packaged engine's and C:'s free space
#
# script/gpui_shell.sh windows-build copies the packaged engine beside the shell (ladybird\ in its folder).
# OPENARC_LADYBIRD_WINDOWS_JOBS caps the compile jobs (16 by default). The tree takes about 12 GB.
set -euo pipefail

COMMAND="${1:-help}"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HOST="${OPENARC_LADYBIRD_WINDOWS_HOST:-win}"
LINUX_HOST="${OPENARC_DESKTOP_HOST:-wsl}"
WIN_ROOT="${OPENARC_LADYBIRD_WINDOWS_ROOT:-C:\\lb}"
# The same folder as the Linux build host sees it.
LINUX_ROOT="/mnt/c/$(printf '%s' "${WIN_ROOT#?:\\}" | tr '\\' /)"
COMMIT="$(tr -d '[:space:]' < "$ROOT_DIR/Ladybird/engine/LADYBIRD_COMMIT")"
JOBS="${OPENARC_LADYBIRD_WINDOWS_JOBS:-16}"

log() { printf '==> %s\n' "$*"; }

# Runs one of script/ladybird_windows/*.ps1 on the Windows machine, copied to <root>\openarc first.
ps() {
  local script="$1"
  shift
  ssh "$HOST" "powershell -NoProfile -ExecutionPolicy Bypass -Command \"[Console]::OutputEncoding=[Text.Encoding]::UTF8; & '$WIN_ROOT\\openarc\\$script' -Root '$WIN_ROOT' $*\""
}

copy_scripts() {
  ssh "$HOST" "powershell -NoProfile -Command \"New-Item -ItemType Directory -Force '$WIN_ROOT\\openarc' | Out-Null\""
  scp -q "$ROOT_DIR"/script/ladybird_windows/*.ps1 "$HOST:$(printf '%s' "$WIN_ROOT" | tr '\\' /)/openarc/"
}

toolchain() {
  log "installing the toolchain on $HOST"
  copy_scripts
  ps toolchain.ps1
}

fetch() {
  log "fetching Ladybird $COMMIT into $HOST:$WIN_ROOT\\src"
  copy_scripts
  ps fetch.ps1 -Commit "$COMMIT"
}

# The layer, its patches and the contract headers apply.sh copies, applied from the Linux build host.
prepare() {
  copy_scripts
  ssh "$LINUX_HOST" "mkdir -p ladybird-windows/openarc"
  (cd "$ROOT_DIR" && rsync -a --delete --relative Ladybird/engine Sources/Browser/LadybirdEngine/BrowserLadybirdEngine.h \
    Sources/Browser/ChromeEngine/BrowserChromeEngine.h "$LINUX_HOST:ladybird-windows/openarc/")
  ssh "$LINUX_HOST" "ladybird-windows/openarc/Ladybird/engine/apply.sh $LINUX_ROOT/src"
}

build() {
  prepare
  log "building Ladybird and OpenArc's host on $HOST ($JOBS jobs); log in $WIN_ROOT\\build.log"
  # A previous build's log would read as this one's end.
  ssh "$HOST" "powershell -NoProfile -Command \"Remove-Item '$WIN_ROOT\\build.log' -ErrorAction SilentlyContinue\""
  ps launch.ps1 -Script build.ps1 -Log "'$WIN_ROOT\\build.log'" -Arguments "'-Root $WIN_ROOT -Jobs $JOBS'"
  local shown=0
  while :; do
    sleep 30
    local text
    text="$(ssh "$HOST" "powershell -NoProfile -Command \"Get-Content '$WIN_ROOT\\build.log' -ErrorAction SilentlyContinue\"" | tr -d '\r')"
    local lines
    lines="$(printf '%s\n' "$text" | wc -l)"
    printf '%s\n' "$text" | tail -n +"$((shown + 1))" | grep -E '^(==|FAILED|.*error)' || true
    shown="$lines"
    if printf '%s\n' "$text" | grep -q '^== done'; then
      printf '%s\n' "$text" | grep -q '^== done 0 ' && return 0
      printf '%s\n' "$text" | tail -40
      return 1
    fi
  done
}

package() {
  log "packaging $HOST:$WIN_ROOT\\dist"
  copy_scripts
  ps package.ps1
}

status() {
  ssh "$HOST" "powershell -NoProfile -Command \"
    'tree: ' + (Get-Content '$WIN_ROOT\\src\\.git\\HEAD' -ErrorAction SilentlyContinue)
    'dist: ' + (Get-Content '$WIN_ROOT\\dist\\.ladybird-commit' -ErrorAction SilentlyContinue)
    'C: free: ' + [math]::Round((Get-PSDrive C).Free / 1GB, 1) + ' GB'\""
  echo "wanted: $COMMIT"
}

case "$COMMAND" in
  toolchain) toolchain ;;
  fetch) fetch ;;
  build) build ;;
  package) package ;;
  all) toolchain; fetch; build; package ;;
  status) status ;;
  *) sed -n '2,23p' "$0"; exit 1 ;;
esac
