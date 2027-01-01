#!/usr/bin/env bash
# Builds, tests and runs the Android app's Gradle project (docs/android-app.md): the UI and its model on WebView.
# The app with OpenArc's own Chromium comes from script/chrome_engine.sh (docs/android-engine.md).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID_DIR="$ROOT_DIR/Android"
APK="$ANDROID_DIR/app/build/outputs/apk/debug/app-debug.apk"
# One Gradle build at a time in this checkout, whoever starts it.
LOCK="$ANDROID_DIR/.gradle/openarc.lock"

# shellcheck source=script/build_slot.sh
source "$ROOT_DIR/script/build_slot.sh"
arguments=("$@")

usage() {
  cat <<'EOF'
Usage: script/android.sh COMMAND [ARGUMENTS]

  core                 Build openarc-core for arm64-v8a, its Kotlin bindings, and the host library unit tests load,
                       and replace all of them at once.
  gallery INSTANCE [ARGS]  Build and run the gallery of screens on made-up data in apksim; it needs no engine.
  strings              Write Android/data's string resources from the iOS tables.
  build                Build the debug app.
  test [ARGS]          Run the unit tests (ARGS go to Gradle, such as :data:testDebugUnitTest --tests '*Sync*').
  gradle ARGS          Run Gradle under the checkout's lock.
  run INSTANCE [ARGS]  Run the debug app in apksim, headless and silent. ARGS go to apksim, such as --profile tablet.
  sim ARGS             Run an apksim command, such as `sim screenshot INSTANCE out.png` or `sim input INSTANCE tap 10 20`.

On a Mac the core, the builds and the unit tests run on the Linux build host when it answers, and the APK, reports and
test results come back (script/build_host.sh). OPENARC_ANDROID_BUILD_HOST=local builds here, and names another host.
What needs a device always builds here. A build here waits for a slot (docs/build-slots.md).
EOF
}

android_sdk() {
  echo "${ANDROID_HOME:-$([[ -d "$HOME/Library/Android/sdk" ]] && echo "$HOME/Library/Android/sdk" || echo "$HOME/Android/Sdk")}"
}

# The daemon outlives the lock's holder, so the lock is a folder with the holder's pid, not an open file.
lock() {
  mkdir -p "$(dirname "$LOCK")"
  until mkdir "$LOCK" 2>/dev/null; do
    local owner
    owner="$(cat "$LOCK/pid" 2>/dev/null || true)"
    if [[ -n "$owner" ]] && ! kill -0 "$owner" 2>/dev/null; then
      rm -rf "$LOCK"
      continue
    fi
    sleep 2
  done
  echo $$ > "$LOCK/pid"
  trap 'rm -rf "$LOCK"' EXIT
}

# Whether the build host does this: Gradle's arguments follow, and some need what is only here.
on_host() {
  [[ "$(uname)" == Darwin && "${OPENARC_ANDROID_BUILD_HOST:-}" != local ]] || return 1
  case " $* " in
    *connected* | *install* | *" --stop "*) return 1 ;;
  esac
  OPENARC_PART_HOST="${OPENARC_ANDROID_BUILD_HOST:-}" "$ROOT_DIR/script/build_host.sh" answers
}

# Runs a command there. The lock keeps this checkout's other runs from taking its results away.
run_on_host() {
  lock
  OPENARC_PART_HOST="${OPENARC_ANDROID_BUILD_HOST:-}" "$ROOT_DIR/script/build_host.sh" run android "$@"
}

build_core() {
  "$ROOT_DIR/script/rust_core_android.sh" build --abi arm64-v8a
}

gradle() {
  if on_host "$@"; then
    run_on_host gradle "$@"
    return
  fi
  openarc_take_build_slot "$ROOT_DIR/script/android.sh" "${arguments[@]}"
  lock
  # Another system's library, or one from before an edit, would test something else.
  "$ROOT_DIR/script/rust_core_android.sh" is-current || build_core
  local java="${JAVA_HOME:-}"
  [[ -n "$java" ]] || java="$(/usr/libexec/java_home -v 21 2>/dev/null || true)"
  (cd "$ANDROID_DIR" && env ${java:+JAVA_HOME="$java"} ANDROID_HOME="$(android_sdk)" nice -n 15 ./gradlew --console=plain "$@")
}

# apksim gives the app its own environment: no keys from the shell.
apksim() {
  env -i HOME="$HOME" PATH="$PATH" TMPDIR="${TMPDIR:-/tmp}" ANDROID_CLI_APKSIM=1 android --no-metrics apksim -- "$@"
}

command="${1:-}"
[[ $# -gt 0 ]] && shift
case "$command" in
  core)
    if on_host; then
      run_on_host core
      exit
    fi
    openarc_take_build_slot "$ROOT_DIR/script/android.sh" "${arguments[@]}"
    # No Gradle build may read the core while it is replaced.
    lock
    build_core
    ;;
  strings) python3 "$ROOT_DIR/script/android_strings.py" "$@" ;;
  build) gradle :app:assembleDebug "$@" ;;
  test)
    if [[ $# -eq 0 ]]; then
      set -- testDebugUnitTest
    fi
    gradle "$@"
    ;;
  gradle) gradle "$@" ;;
  run)
    instance="${1:?an instance name}"
    shift
    apksim "$APK" --instance "$instance" --headless --renderer gpu --audio null "$@"
    ;;
  gallery)
    instance="${1:?an instance name}"
    shift
    # A run of its own: it has a slot for the build, not for as long as the gallery is open.
    "$ROOT_DIR/script/android.sh" gradle :gallery:assembleDebug
    apksim "$ROOT_DIR/Android/gallery/build/outputs/apk/debug/gallery-debug.apk" --instance "$instance" --headless \
      --renderer gpu --audio null "$@"
    ;;
  sim) apksim "$@" ;;
  -h | --help | "") usage ;;
  *)
    echo "error: unknown command $command" >&2
    usage >&2
    exit 2
    ;;
esac
