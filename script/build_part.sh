#!/usr/bin/env bash
# The parts of the repository `./build.sh` builds beside the Mac and iOS apps, and where they build: `./build.sh PART
# COMMAND` comes here. Each part has a script or a tool of its own, which waits for a slot by itself (docs/build-slots.md).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=script/build_slot.sh
source "$ROOT_DIR/script/build_slot.sh"

usage() {
  cat <<'EOF2'
Usage: ./build.sh [--on HOST|mac] PART COMMAND [ARGS]

  android   build | test | core | app | ...   script/android.sh; `app` is the APK people install, on OpenArc's Chromium
  core      build | test | bindings | ...     script/rust_core.sh: the Rust core of the Apple apps
  shell     build | test | windows-build | linux-build | ...   script/gpui_shell.sh: the desktop interface
  backend   build | test | sync-test          the sync server, its Rust tests, and its HTTP tests on a PostgreSQL in Docker
  website   build | test                     the site
  ladybird  build | package | pull | ...      script/ladybird_engine.sh: the Ladybird engine, on the Mac only
  chrome    build | package | pull | ...      script/chrome_engine.sh: the Chrome engine, on the build host only
  testflight [OPTIONS]                        script/ios_testflight.sh: the iOS app for TestFlight
  queue                                       who builds on this Mac and who waits

`build`, `test`, `run`, `ios-build`, `ios-test` and the other actions of ./build.sh are the Mac and iOS apps'.

--on wsl builds on the Linux build host all that can build there: android, core, shell, backend and website whole, the
Debug iOS app of ios-build but for its asset catalogs and icons, and of the other builds of the Mac and iOS apps the Rust
(core, tools, interface). Xcode compiles their Swift and Objective-C++ here, Ladybird's Mac engine builds here only. --on mac builds everything here. Without it each part picks for itself: android and the
Rust of Release apps go to the host when it answers, the rest builds here.
EOF2
}

fail() {
  echo "error: $*" >&2
  exit 2
}

on="${OPENARC_BUILD_ON:-}"
if [[ "${1:-}" == --on ]]; then
  on="${2:?--on takes a host, or mac}"
  shift 2
fi
if [[ -n "$on" ]]; then
  [[ "$on" != mac ]] || on=local
  export OPENARC_BUILD_ON="$on" OPENARC_ANDROID_BUILD_HOST="$on" OPENARC_CORE_BUILD_HOST="$on" OPENARC_GPUI_BUILD_HOST="$on"
  # Asked for by name, it must be there: building here instead would be what the person wanted to avoid.
  [[ "$on" == local ]] || OPENARC_PART_HOST="$on" "$ROOT_DIR/script/build_host.sh" answers ||
    fail "$on does not answer or is not set up (script/build_host.sh setup)"
fi

part="${1:-}"
[[ $# -gt 0 ]] && shift

# Whether the host does this part, which has no choice of its own.
on_host() {
  [[ "$(uname)" == Darwin && -n "$on" && "$on" != local ]]
}

# npm's packages, as the lock file has them now.
node_packages() {
  local stamp=node_modules/.openarc-lock
  cmp -s package-lock.json "$stamp" && return
  npm ci --prefer-offline --no-audit --no-fund >&2
  cp package-lock.json "$stamp"
}

backend() {
  cd "$ROOT_DIR/Backend"
  local command="${1:-}"
  [[ $# -gt 0 ]] && shift
  case "$command" in
    build | test) openarc_with_build_slot nice cargo "$command" --locked --quiet "$@" ;;
    sync-test)
      node_packages
      "$ROOT_DIR/script/test_local_sync.sh" "$@"
      ;;
    *) fail "backend takes build, test or sync-test" ;;
  esac
}

website() {
  cd "$ROOT_DIR/Website"
  local command="${1:-}"
  [[ $# -gt 0 ]] && shift
  case "$command" in
    build | test)
      node_packages
      openarc_with_build_slot nice npm run --silent "$command" -- "$@"
      ;;
    *) fail "website takes build or test" ;;
  esac
}

case "$part" in
  android)
    if [[ "${1:-}" == app ]]; then
      OPENARC_CHROME_ENGINE_TARGET=android WAIT=1 exec "$ROOT_DIR/script/chrome_engine.sh" app
    fi
    exec "$ROOT_DIR/script/android.sh" "$@"
    ;;
  core) exec "$ROOT_DIR/script/rust_core.sh" "$@" ;;
  shell) exec "$ROOT_DIR/script/gpui_shell.sh" "$@" ;;
  ladybird) exec "$ROOT_DIR/script/ladybird_engine.sh" "$@" ;;
  chrome) exec "$ROOT_DIR/script/chrome_engine.sh" "$@" ;;
  testflight) exec "$ROOT_DIR/script/ios_testflight.sh" "$@" ;;
  queue) exec python3 "$ROOT_DIR/script/build_slot.py" --status ;;
  backend | website)
    if on_host; then
      OPENARC_PART_HOST="$on" exec "$ROOT_DIR/script/build_host.sh" run "$part" "$@"
    fi
    "$part" "$@"
    ;;
  # On the build host alone, for ios-build there: the core and the app's Swift, in one slot.
  ios)
    [[ "$*" == compile ]] || fail "the iOS app's actions are ios-build, ios-test and testflight"
    openarc_take_build_slot "$ROOT_DIR/script/build_part.sh" ios compile
    "$ROOT_DIR/script/rust_core.sh" compile --platform iphonesimulator --debug
    exec python3 "$ROOT_DIR/script/ios_package.py" compile
    ;;
  parts | "") usage ;;
  # The Mac and iOS apps' actions: the choice above goes with them.
  *) exec "$ROOT_DIR/build.sh" "$part" "$@" ;;
esac
