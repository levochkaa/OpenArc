#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# One command for everything the repository builds: another part's name, or where to build, leads to its own script.
case "${1:-}" in
  --on | parts | android | core | shell | backend | website | ladybird | chrome | testflight | queue)
    exec "$ROOT_DIR/script/build_part.sh" "$@"
    ;;
esac
source "$ROOT_DIR/script/sparkle_tools.sh"
source "$ROOT_DIR/script/build_slot.sh"
PROJECT_NAME="OpenArc"
SCHEME="OpenArc"
APP_NAME="OpenArc"
CONFIGURATION="${CONFIGURATION:-Debug}"
DERIVED_DATA_PATH="$ROOT_DIR/.build/xcode"
IOS_SCHEME="OpenArciOS"
IOS_DERIVED_DATA_PATH="$ROOT_DIR/.build/xcode-ios"
OPENARC_BUILD_CACHE_ROOT="$HOME/Library/Caches/OpenArcBuild"
source_packages_dir=""
ios_destination="${OPENARC_IOS_DESTINATION:-}"
APP_BUNDLE="$DERIVED_DATA_PATH/Build/Products/$CONFIGURATION/$APP_NAME.app"
APP_BINARY="$APP_BUNDLE/Contents/MacOS/$APP_NAME"
CODE_SIGNING_ALLOWED="${CODE_SIGNING_ALLOWED:-YES}"
CODE_SIGNING_REQUIRED="${CODE_SIGNING_REQUIRED:-YES}"
CODE_SIGN_STYLE="${CODE_SIGN_STYLE:-Automatic}"
DEVELOPMENT_TEAM="${DEVELOPMENT_TEAM:-7Z2WHPKU8W}"
ALLOW_PROVISIONING_UPDATES="${ALLOW_PROVISIONING_UPDATES:-YES}"
ALLOW_PROVISIONING_DEVICE_REGISTRATION="${ALLOW_PROVISIONING_DEVICE_REGISTRATION:-YES}"

action="build"
full_output=0
skip_build=0
refresh_chromium_artifacts=0
chromium_artifact_source="${OPENARC_CHROMIUM_ARTIFACT_SOURCE:-}"
runtime_suffix="${OPENARC_RUNTIME_SUFFIX:-}"
passthrough_args=()
passthrough_arg_count=0
test_all=0

usage() {
  cat <<'EOF'
Usage: ./build.sh [action] [options] [-- extra-xcodebuild-args...]
       ./build.sh [--on HOST|mac] PART COMMAND   the Android app, the core, the site and the rest: ./build.sh parts

Actions:
  build                 Build OpenArc. This is the default action.
  test                  Build and run the test suite.
  local-release         Prepare a Developer ID-signed Full app for Apple silicon alongside Debug build and test.
                        Writes .build/local-release/OpenArc.app without installing or publishing it.
  ios-build             Build the UIKit app for iOS Simulator without launching it.
  ios-test              Run iOS tests in a dedicated UIKit test host on the specified simulator.
  run                   Stop, build, and launch this worktree's app instance.
  debug                 Stop, build, and launch this worktree under LLDB.
  logs, run-logs        Run this worktree and stream its main-process logs.
  telemetry             Run this worktree and stream its main-process telemetry.
  verify                Run this worktree and verify that its process starts.
  prepare-worktree      Link reusable Sparkle tools from the main checkout.
  status                Show this worktree's build, runtime, and Chromium artifact state.

Options:
  --configuration NAME  Build Debug or Release. Default: Debug.
  --debug               Build the Debug configuration.
  --release             Build the Release configuration.
  --full-output         Print complete xcodebuild output instead of warnings/errors only.
  --skip-build          For run/debug/logs/telemetry/verify, launch the existing app bundle.
  --all                 For test, also run the tests that need the active app (key windows, focus),
                        marked OpenArcTestEnvironment.focusTrait; none exist yet. The test process may
                        then become active and take the keyboard. Without it, it never can.
  --runtime-suffix ID   Override the stable per-worktree Chromium data/session identity.
                        Such an instance syncs only when OPENARC_SYNC_BASE_URL is set.
  --ios-destination DEST
                        Simulator destination, e.g. 'platform=iOS Simulator,id=UUID'.
                        Required for ios-test; ios-build defaults to a generic simulator.
  --chromium-artifact-source PATH
                        Stage the Chrome engine exported in the checkout at PATH
                        (PATH/ThirdParty/chrome-engine/export) instead of this or the main checkout's.
  --refresh             For prepare-worktree, replace existing local Sparkle tools or links.
  --no-code-signing     Disable code signing for build or test.
  -h, --help            Show this help.

Worktree behavior:
  Build and test automatically prepare reusable worktree artifacts when needed.
  Codex worktree setup also runs prepare-worktree. Linked worktrees reuse the primary
  checkout's Sparkle tools, and stage the Chrome engine exported in this checkout or else the
  primary one (script/stage_engines.sh), while keeping app output local. All checkouts share resolved Swift package graphs and one compilation cache under
  ~/Library/Caches/OpenArcBuild, and with sccache installed one cache of compiled Rust crates, so
  a new worktree skips package resolution and reuses compiled modules.
  Each worktree uses its own .build directory, runtime cache, session storage, and scoped
  process shutdown, so running one checkout does not stop another checkout's browser.

Examples:
  ./build.sh
  ./build.sh test
  ./build.sh test -- -only-testing:OpenArcTests/BrowserNotesStoreTests
  ./build.sh ios-build
  ./build.sh ios-test --ios-destination 'platform=iOS Simulator,id=SIMULATOR-UUID'
  ./build.sh run
  ./build.sh run --skip-build
  ./build.sh build --release
  ./build.sh prepare-worktree
  ./build.sh prepare-worktree --refresh
  ./build.sh status
EOF
}

case "${1:-build}" in
  build|test|local-release|ios-build|ios-test|run|debug|logs|run-logs|telemetry|verify|prepare-worktree|status)
    action="$1"
    shift
    ;;
  --logs)
    action="logs"
    shift
    ;;
  --telemetry)
    action="telemetry"
    shift
    ;;
  --verify)
    action="verify"
    shift
    ;;
  -h|--help)
    usage
    exit 0
    ;;
esac

options=("$@")
while [[ $# -gt 0 ]]; do
  case "$1" in
    --configuration)
      [[ $# -ge 2 ]] || { echo "error: --configuration requires a value" >&2; exit 2; }
      CONFIGURATION="$2"
      shift 2
      ;;
    --debug)
      CONFIGURATION="Debug"
      shift
      ;;
    --release)
      CONFIGURATION="Release"
      shift
      ;;
    --full-output|--verbose)
      full_output=1
      shift
      ;;
    --skip-build)
      skip_build=1
      shift
      ;;
    --all)
      test_all=1
      shift
      ;;
    --runtime-suffix)
      [[ $# -ge 2 ]] || { echo "error: --runtime-suffix requires a value" >&2; exit 2; }
      runtime_suffix="$2"
      shift 2
      ;;
    --ios-destination)
      [[ $# -ge 2 ]] || { echo "error: --ios-destination requires a value" >&2; exit 2; }
      ios_destination="$2"
      shift 2
      ;;
    --chromium-artifact-source)
      [[ $# -ge 2 ]] || { echo "error: --chromium-artifact-source requires a value" >&2; exit 2; }
      chromium_artifact_source="$2"
      shift 2
      ;;
    --refresh)
      refresh_chromium_artifacts=1
      shift
      ;;
    --no-code-signing)
      CODE_SIGNING_ALLOWED="NO"
      CODE_SIGNING_REQUIRED="NO"
      CODE_SIGN_STYLE="Manual"
      DEVELOPMENT_TEAM=""
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    --)
      shift
      passthrough_arg_count=$#
      passthrough_args+=("$@")
      break
      ;;
    *)
      echo "error: unknown argument '$1'" >&2
      usage >&2
      exit 2
      ;;
  esac
done

case "$CONFIGURATION" in
  Debug|Release)
    ;;
  *)
    echo "error: unsupported configuration '$CONFIGURATION' (expected Debug or Release)" >&2
    exit 2
    ;;
esac

# The architectures the Rust core is built for with the Mac app.
rust_core_archs() {
  if [[ "$1" == Release ]]; then echo "${OPENARC_MAC_ARCHS:-arm64 x86_64}"; else uname -m; fi
}

# The Rust core for the Mac app's build of configuration $1, compiled on the build host when it goes there. Before the
# slot: a build that waits for its turn on the host would keep the slot from those who have work for this Mac.
prepare_rust_core() {
  local status=0
  openarc_build_slots_on && ! openarc_in_build_slot || return 0
  CONFIGURATION="$1" ARCHS="$(rust_core_archs "$1")" "$ROOT_DIR/script/rust_core.sh" prepare || status=$?
  # Cargo's own failure would come again here; a host that went away leaves the core to this Mac.
  [[ "$status" != 101 ]] || exit "$status"
  [[ "$status" == 0 ]] || echo "note: the build host did not compile the Rust core; it builds here" >&2
}

# Heavy work waits for its turn among all checkouts on this Mac (docs/build-slots.md): the script starts again in a slot.
case "$action" in
  local-release)
    # Two builds side by side, each on a quarter of the cores: other work on this Mac keeps the rest.
    local_release_jobs=$(($(/usr/sbin/sysctl -n hw.ncpu) / 4))
    [[ "$local_release_jobs" -ge 2 ]] || local_release_jobs=2
    openarc_in_build_slot || export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-$local_release_jobs}"
    prepare_rust_core Debug
    OPENARC_MAC_ARCHS=arm64 prepare_rust_core Release
    openarc_take_build_slot "$ROOT_DIR/build.sh" "$action" ${options[@]+"${options[@]}"}
    ;;
  ios-build)
    # On the build host everything but the catalogs, the icons and Info.plist: no slot for those seconds.
    if [[ -n "${OPENARC_BUILD_ON:-}" && "$OPENARC_BUILD_ON" != local && "$CONFIGURATION" == Debug && "$passthrough_arg_count" == 0 ]]; then
      source "$ROOT_DIR/script/xcode_env.sh"
      OPENARC_PART_HOST="$OPENARC_BUILD_ON" "$ROOT_DIR/script/build_host.sh" run ios compile
      python3 "$ROOT_DIR/script/ios_package.py" assemble "$IOS_DERIVED_DATA_PATH/Build/Products/Debug-iphonesimulator/$APP_NAME.app"
      echo "$APP_NAME iOS Debug build succeeded on $OPENARC_BUILD_ON"
      exit
    fi
    openarc_take_build_slot "$ROOT_DIR/build.sh" "$action" ${options[@]+"${options[@]}"}
    ;;
  build|test)
    [[ "$action" != build ]] || prepare_rust_core "$CONFIGURATION"
    openarc_take_build_slot "$ROOT_DIR/build.sh" "$action" ${options[@]+"${options[@]}"}
    ;;
  ios-test)
    # The simulator first: a run that waits for one keeps no build from those who have them.
    if openarc_build_slots_on && ! openarc_in_build_slot && [[ "$ios_destination" =~ [,=]id=([0-9A-Fa-f-]+) ]]; then
      simulator="${BASH_REMATCH[1]}"
      python3 "$ROOT_DIR/script/build_slot.py" --sim "$simulator"
      exec python3 "$ROOT_DIR/script/build_slot.py" --using "$simulator" -- "$ROOT_DIR/build.sh" ios-test "${options[@]}"
    fi
    openarc_take_build_slot "$ROOT_DIR/build.sh" ios-test ${options[@]+"${options[@]}"}
    ;;
esac

DERIVED_DATA_PATH="$ROOT_DIR/.build/xcode"
APP_BUNDLE="$DERIVED_DATA_PATH/Build/Products/$CONFIGURATION/$APP_NAME.app"
APP_BINARY="$APP_BUNDLE/Contents/MacOS/$APP_NAME"

primary_checkout_root() {
  local common_git_dir
  common_git_dir="$(git -C "$ROOT_DIR" rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)"
  if [[ -n "$common_git_dir" && "$(basename "$common_git_dir")" == ".git" ]]; then
    dirname "$common_git_dir"
    return
  fi

  printf '%s\n' "$ROOT_DIR"
}

# The Chrome engine's export the build stages (script/stage_engines.sh): the one --chromium-artifact-source names,
# else this checkout's, else the primary checkout's.
chrome_engine_export_dir() {
  if [[ -n "$chromium_artifact_source" ]]; then
    printf '%s\n' "$(cd "$chromium_artifact_source" && pwd -P)/ThirdParty/chrome-engine/export"
    return
  fi
  if [[ -n "${OPENARC_CHROME_ENGINE_EXPORT:-}" ]]; then
    printf '%s\n' "$OPENARC_CHROME_ENGINE_EXPORT"
    return
  fi
  local candidate="$ROOT_DIR/ThirdParty/chrome-engine/export"
  if [[ ! -d "$candidate/OpenArc Framework.framework" ]]; then
    candidate="$(primary_checkout_root)/ThirdParty/chrome-engine/export"
  fi
  printf '%s\n' "$candidate"
}

# The app builds without any Chromium checkout: the Chrome engine comes as a finished framework
# (./script/chrome_engine.sh pull, docs/chromium-build.md), and a build without it runs on WebKit or Ladybird.
prepare_worktree() {
  if sparkle_tools_ready && [[ "$refresh_chromium_artifacts" != "1" ]]; then
    echo "Sparkle tools are ready in $SPARKLE_TOOLS_DIR"
  elif prepare_sparkle_tools_from_primary "$refresh_chromium_artifacts"; then
    :
  elif sparkle_tools_ready; then
    echo "Sparkle tools are ready in $SPARKLE_TOOLS_DIR"
  else
    echo "Sparkle tools are not cached in the primary checkout; Build will download them"
  fi
}

default_runtime_suffix() {
  local checkout_label
  local checkout_hash
  checkout_label="$(basename "$(dirname "$ROOT_DIR")" | tr -cs '[:alnum:]_.-' '-')"
  checkout_label="${checkout_label#-}"
  checkout_label="${checkout_label%-}"
  checkout_hash="$(printf '%s' "$ROOT_DIR" | /usr/bin/shasum -a 256 | /usr/bin/cut -c1-12)"
  printf 'worktree-%s-%s\n' "${checkout_label:-checkout}" "$checkout_hash"
}

if [[ -z "$runtime_suffix" ]]; then
  runtime_suffix="$(default_runtime_suffix)"
fi

filter_xcode_output() {
  if [[ "$full_output" == "1" ]]; then
    cat
    return
  fi

  sed '/warning: Metadata extraction disabled by --disable/d' | grep -En "error:|warning:" || true
}

run_with_xcode_output() {
  if [[ "$full_output" == "1" ]]; then
    "$@"
    return
  fi

  set +e
  "$@" 2>&1 | filter_xcode_output
  local command_status=${PIPESTATUS[0]}
  set -e

  if [[ "$command_status" -ne 0 ]]; then
    echo "error: command failed: $*" >&2
  fi

  return "$command_status"
}

resolve_swift_packages() {
  local scheme="$1"
  local derived_data_path="$2"
  source_packages_dir="$("$ROOT_DIR/script/package_graph_cache.sh" path)"
  run_with_xcode_output "$ROOT_DIR/script/package_graph_cache.sh" prepare "$scheme" "$derived_data_path"
}

# Builds use the shared package graph prepared by resolve_swift_packages, so xcodebuild must not
# resolve again. They also share one compilation cache across checkouts: in Debug, prefix mapping
# records the checkout path, which also holds DerivedData, as /^root in Swift and /^src in
# Objective-C++ debug info, so a new worktree reuses modules compiled in another one. LLDB needs
# `settings set target.source-map /^root <checkout> /^src <checkout>` for full-path breakpoints;
# the debug action sets it.
shared_cache_arguments() {
  SHARED_CACHE_ARGS=(
    -clonedSourcePackagesDirPath "$source_packages_dir"
    -disableAutomaticPackageResolution
  )

  # Xcode splits list settings on whitespace, so such a checkout path cannot be mapped.
  [[ "$ROOT_DIR" != *[[:space:]]* ]] || return 0
  SHARED_CACHE_ARGS+=(
    COMPILATION_CACHE_ENABLE_CACHING=YES
    "COMPILATION_CACHE_CAS_PATH=$OPENARC_BUILD_CACHE_ROOT/CompilationCache/$(xcode_build_version)"
    COMPILATION_CACHE_LIMIT_SIZE=20G
  )
  # Release keeps real paths in its debug info: dsymutil copies the Swift
  # interfaces of binary frameworks such as Sentry into the dSYM only from paths
  # that exist, and crash reports symbolicate against the checkout's sources.
  [[ "$CONFIGURATION" != "Release" ]] || return 0
  SHARED_CACHE_ARGS+=(
    SWIFT_ENABLE_PREFIX_MAPPING=YES
    SWIFT_ENABLE_PROJECT_PREFIX_MAPPING=YES
    CLANG_ENABLE_PREFIX_MAPPING=YES
    CLANG_ENABLE_PROJECT_PREFIX_MAPPING=YES
    "SWIFT_OTHER_PREFIX_MAPPINGS=$ROOT_DIR=/^root"
    "CLANG_OTHER_PREFIX_MAPPINGS=$ROOT_DIR=/^root"
  )
}

xcode_build_version() {
  xcodebuild -version | awk '/^Build version / { print $3 }'
}

prepare_build_environment() {
  prepare_worktree
  source "$ROOT_DIR/script/xcode_env.sh"
  run_with_xcode_output ensure_sparkle_tools
  run_with_xcode_output "$ROOT_DIR/script/generate_xcodeproj.sh"
  resolve_swift_packages "$SCHEME" "$DERIVED_DATA_PATH"
  export OPENARC_CHROME_ENGINE_EXPORT
  OPENARC_CHROME_ENGINE_EXPORT="$(chrome_engine_export_dir)"
}

xcodebuild_arguments() {
  XCODEBUILD_ARGS=(
    -project "$ROOT_DIR/$PROJECT_NAME.xcodeproj"
    -scheme "$SCHEME"
    -configuration "$CONFIGURATION"
    -derivedDataPath "$DERIVED_DATA_PATH"
    -destination "platform=macOS,arch=arm64"
    -packageAuthorizationProvider netrc
    -scmProvider system
    -skipPackagePluginValidation
    -skipMacroValidation
  )
  shared_cache_arguments
  XCODEBUILD_ARGS+=("${SHARED_CACHE_ARGS[@]}")
  # The destination names one architecture, and Xcode builds only that one unless the settings say otherwise.
  if [[ "$CONFIGURATION" == "Release" ]]; then
    XCODEBUILD_ARGS+=("ARCHS=${OPENARC_MAC_ARCHS:-arm64 x86_64}" ONLY_ACTIVE_ARCH=NO)
  fi

  if [[ "$CODE_SIGNING_ALLOWED" == "YES" && "$CODE_SIGN_STYLE" == "Automatic" ]]; then
    if [[ "$ALLOW_PROVISIONING_UPDATES" == "YES" ]]; then
      XCODEBUILD_ARGS+=(-allowProvisioningUpdates)
    fi
    if [[ "$ALLOW_PROVISIONING_DEVICE_REGISTRATION" == "YES" ]]; then
      XCODEBUILD_ARGS+=(-allowProvisioningDeviceRegistration)
    fi
  fi

  XCODEBUILD_ARGS+=(
    "CODE_SIGNING_ALLOWED=$CODE_SIGNING_ALLOWED"
    "CODE_SIGNING_REQUIRED=$CODE_SIGNING_REQUIRED"
    "CODE_SIGN_STYLE=$CODE_SIGN_STYLE"
  )

  if [[ -n "$DEVELOPMENT_TEAM" ]]; then
    XCODEBUILD_ARGS+=("DEVELOPMENT_TEAM=$DEVELOPMENT_TEAM")
  fi

  if [[ "$passthrough_arg_count" -gt 0 ]]; then
    XCODEBUILD_ARGS+=("${passthrough_args[@]}")
  fi
}

# The GPUI shell's library (docs/gpui-shell.md), the app's interface, which the app's build stages into
# Contents/Frameworks. Cargo builds it: Debug here, Release on the Linux build host when it answers
# (OPENARC_GPUI_BUILD_HOST=local builds here). It compiles beside the app: script/stage_engines.sh, the build's last
# phase, waits while the file below names a running process. A failed build stops the app's; OPENARC_BUILD_GPUI_SHELL=0
# skips it, and the app then stages the library built last, failing when there is none.
start_gpui_shell() {
  gpui_shell_pid=""
  gpui_shell_state="$ROOT_DIR/.build/gpui-shell-$CONFIGURATION.building"
  rm -f "$gpui_shell_state"
  if [[ "${OPENARC_BUILD_GPUI_SHELL:-1}" == "0" ]]; then
    echo "note: OPENARC_BUILD_GPUI_SHELL=0; the app takes the GPUI shell built last"
    return
  fi
  local arguments=(build) build_shell
  [[ "$CONFIGURATION" != "Release" ]] || arguments+=(--release)
  # This shell's process, xcodebuild's parent: $$ stays build.sh's in local_release's subshells.
  build_shell="$(exec /bin/sh -c 'echo $PPID')"
  mkdir -p "$ROOT_DIR/.build"
  {
    if "$ROOT_DIR/script/gpui_shell.sh" "${arguments[@]}"; then
      rm -f "$gpui_shell_state"
    else
      echo failed >"$gpui_shell_state"
      pkill -TERM -P "$build_shell" -x xcodebuild || true
      exit 1
    fi
  } &
  gpui_shell_pid=$!
  # A build that already ended has removed the file or left its failure in it.
  if kill -0 "$gpui_shell_pid" 2>/dev/null; then
    (set -o noclobber && echo "$gpui_shell_pid" >"$gpui_shell_state") 2>/dev/null || true
  fi
}

finish_gpui_shell() {
  [[ -n "$gpui_shell_pid" ]] || return 0
  local status=0
  wait "$gpui_shell_pid" || status=1
  rm -f "$gpui_shell_state"
  [[ "$status" == 0 ]] ||
    echo "error: the GPUI shell did not build (script/gpui_shell.sh build); OPENARC_BUILD_GPUI_SHELL=0 builds the app" \
      "without building it" >&2
  return "$status"
}

# The Rust core, the `openarc` tool and the plugin host (script/rust_core.sh), which the app's build phases take from
# there: a head start, beside the shell, while Xcode plans its build. A failure is reported by the "Build Rust Core"
# phase, which runs the same build.
start_rust_core() {
  CONFIGURATION="$CONFIGURATION" ARCHS="$(rust_core_archs "$CONFIGURATION")" "$ROOT_DIR/script/rust_core.sh" build >/dev/null 2>&1 &
  rust_core_pid=$!
}

build_app() {
  prepare_build_environment
  build_prepared_app
}

build_prepared_app() {
  local CONFIGURATION="${1:-$CONFIGURATION}"
  local DERIVED_DATA_PATH="${2:-$DERIVED_DATA_PATH}"
  local APP_BUNDLE="$DERIVED_DATA_PATH/Build/Products/$CONFIGURATION/$APP_NAME.app"
  local rust_core_pid gpui_shell_pid gpui_shell_state status=0
  start_gpui_shell
  start_rust_core
  xcodebuild_arguments
  run_with_xcode_output xcodebuild "${XCODEBUILD_ARGS[@]}" build || status=$?
  finish_gpui_shell || status=1
  wait "$rust_core_pid" || true
  [[ "$status" == 0 ]] || exit "$status"
  echo "$APP_NAME $CONFIGURATION build succeeded"
}

test_prepared_app() {
  xcodebuild_arguments
  # xcodebuild hands TEST_RUNNER_-prefixed variables to the test process without the prefix.
  if [[ "$test_all" -eq 1 ]]; then
    export TEST_RUNNER_OPENARC_TESTS_FOCUS=1
  else
    unset TEST_RUNNER_OPENARC_TESTS_FOCUS
  fi
  run_with_xcode_output xcodebuild "${XCODEBUILD_ARGS[@]}" test
  echo "$APP_NAME $CONFIGURATION tests succeeded"
}

# Generate the project and resolve packages once. Regenerating removes the project while the
# other xcodebuild is reading it. Each Xcode build needs its own build database and products.
local_release() {
  local output="$ROOT_DIR/.build/local-release" debug_pid release_pid failed=0
  if [[ "$(uname -m)" != arm64 || "$CONFIGURATION" != Debug || "$passthrough_arg_count" != 0 ]]; then
    echo "error: run ./build.sh local-release on Apple silicon without configuration or Xcode overrides" >&2
    return 2
  fi
  mkdir -p "$output"
  exec 9>"$output/build.lock"
  /usr/bin/lockf -s -t 0 9 || { echo "error: local release already running in this checkout" >&2; return 1; }
  rm -rf "$output/OpenArc.app"
  export OPENARC_MAC_ARCHS=arm64 OPENARC_GPUI_BUILD_HOST=local OPENARC_BUILD_GPUI_SHELL=1
  passthrough_args=(-jobs "$local_release_jobs" ARCHS=arm64 ONLY_ACTIVE_ARCH=YES OPENARC_MAC_ARCHS=arm64 OPENARC_GPUI_BUILD_HOST=local)
  passthrough_arg_count=${#passthrough_args[@]}
  prepare_build_environment
  (
    build_prepared_app
    test_prepared_app
  ) &
  debug_pid=$!
  build_prepared_app Release "$output/xcode" &
  release_pid=$!
  wait "$debug_pid" || failed=1
  wait "$release_pid" || failed=1
  if [[ "$failed" != 0 ]]; then
    echo "error: local release requires both builds and the Debug tests to pass" >&2
    return 1
  fi
  "$ROOT_DIR/script/prepare_local_release.sh" "$output"
}

prepare_ios_build_environment() {
  source "$ROOT_DIR/script/xcode_env.sh"
  run_with_xcode_output "$ROOT_DIR/script/generate_xcodeproj.sh"
  resolve_swift_packages "$IOS_SCHEME" "$IOS_DERIVED_DATA_PATH"
}

ios_xcodebuild_arguments() {
  IOS_XCODEBUILD_ARGS=(
    -project "$ROOT_DIR/$PROJECT_NAME.xcodeproj"
    -scheme "$IOS_SCHEME"
    -configuration "$CONFIGURATION"
    -derivedDataPath "$IOS_DERIVED_DATA_PATH"
    -destination "$ios_destination"
    -packageAuthorizationProvider netrc
    -scmProvider system
    -skipPackagePluginValidation
    -skipMacroValidation
    CODE_SIGNING_ALLOWED=NO
    CODE_SIGNING_REQUIRED=NO
  )
  shared_cache_arguments
  IOS_XCODEBUILD_ARGS+=("${SHARED_CACHE_ARGS[@]}")
  if [[ "$passthrough_arg_count" -gt 0 ]]; then
    IOS_XCODEBUILD_ARGS+=("${passthrough_args[@]}")
  fi
}

run_ios_action() {
  local build_action="$1"
  if [[ -z "$ios_destination" ]]; then
    if [[ "$build_action" == "test" ]]; then
      echo "error: ios-test requires --ios-destination 'platform=iOS Simulator,id=UUID'" >&2
      exit 2
    fi
    ios_destination="generic/platform=iOS Simulator"
  fi
  if [[ "$ios_destination" != "platform=iOS Simulator,"* &&
        ! ( "$build_action" == "build" && "$ios_destination" == "generic/platform=iOS Simulator" ) ]]; then
    echo "error: iOS actions require an iOS Simulator destination" >&2
    exit 2
  fi
  prepare_ios_build_environment
  ios_xcodebuild_arguments
  if [[ "$build_action" == "test" ]]; then
    IOS_XCODEBUILD_ARGS+=(-parallel-testing-enabled NO)
  fi
  run_with_xcode_output xcodebuild "${IOS_XCODEBUILD_ARGS[@]}" "$build_action"
  echo "$APP_NAME iOS $CONFIGURATION $build_action succeeded ($ios_destination)"
}

bundle_process_ids() {
  local process_snapshot
  process_snapshot="$(/bin/ps -axo pid=,command= 2>/dev/null)" || return 1

  while read -r pid command; do
    case "$command" in
      "$APP_BINARY"*|"$APP_BUNDLE/Contents/Frameworks/"*)
        printf '%s\n' "$pid"
        ;;
    esac
  done <<< "$process_snapshot"
}

main_process_ids() {
  local process_snapshot
  process_snapshot="$(/bin/ps -axo pid=,command= 2>/dev/null)" || return 1

  while read -r pid command; do
    case "$command" in
      "$APP_BINARY"*)
        printf '%s\n' "$pid"
        ;;
    esac
  done <<< "$process_snapshot"
}

stop_current_worktree_app() {
  local pids
  local pid
  local attempt=0
  if ! pids="$(bundle_process_ids)"; then
    echo "error: cannot inspect running processes for this worktree" >&2
    exit 1
  fi

  if [[ -n "$pids" ]]; then
    echo "Stopping $APP_NAME processes from $APP_BUNDLE"
    for pid in $pids; do
      /bin/kill -KILL "$pid" >/dev/null 2>&1 || true
    done
  fi

  while [[ $attempt -lt 50 ]]; do
    if ! pids="$(bundle_process_ids)"; then
      echo "error: cannot inspect running processes for this worktree" >&2
      exit 1
    fi
    if [[ -z "$pids" ]]; then
      return
    fi
    sleep 0.1
    attempt=$((attempt + 1))
  done

  echo "error: failed to stop $APP_NAME processes for this worktree" >&2
  exit 1
}

require_app_bundle() {
  if [[ ! -d "$APP_BUNDLE" ]]; then
    echo "error: app bundle not found at $APP_BUNDLE" >&2
    echo "Run ./build.sh build first or omit --skip-build." >&2
    exit 1
  fi
}

launch_app() {
  require_app_bundle
  echo "Launching $APP_BUNDLE with runtime suffix $runtime_suffix"
  /usr/bin/open -n "$APP_BUNDLE" --args "--runtime-suffix=$runtime_suffix"
}

wait_for_main_process() {
  local pid
  local attempt=0
  while [[ $attempt -lt 100 ]]; do
    if ! pid="$(main_process_ids | /usr/bin/head -n 1)"; then
      echo "error: cannot inspect running processes for this worktree" >&2
      return 1
    fi
    if [[ -n "$pid" ]]; then
      printf '%s\n' "$pid"
      return
    fi
    sleep 0.1
    attempt=$((attempt + 1))
  done

  return 1
}

prepare_run() {
  stop_current_worktree_app
  if [[ "$skip_build" != "1" ]]; then
    # A run of its own: it has a slot for the build, not for as long as the app is open.
    "$ROOT_DIR/build.sh" build ${options[@]+"${options[@]}"}
  fi
  require_app_bundle
}

run_and_stream_logs() {
  local mode="$1"
  local pid
  prepare_run
  launch_app
  if ! pid="$(wait_for_main_process)"; then
    echo "error: $APP_NAME did not start for this worktree" >&2
    exit 1
  fi

  echo "Streaming $mode for $APP_NAME pid $pid"
  /usr/bin/log stream --info --style compact --predicate "processIdentifier == $pid"
}

show_status() {
  local engine_export
  local pids
  local process_status_available=1
  engine_export="$(chrome_engine_export_dir)"
  if ! pids="$(bundle_process_ids)"; then
    pids=""
    process_status_available=0
  fi

  echo "Checkout: $ROOT_DIR"
  echo "Primary checkout: $(primary_checkout_root)"
  if [[ -d "$engine_export/OpenArc Framework.framework" ]]; then
    echo "Chrome engine: Chromium $(cat "$engine_export/.chromium-version" 2>/dev/null || echo unknown) at $engine_export"
  else
    echo "Chrome engine: missing at $engine_export (./script/chrome_engine.sh pull); builds run on WebKit or Ladybird"
  fi
  if sparkle_tools_ready; then
    if [[ -L "$SPARKLE_TOOLS_DIR" ]]; then
      echo "Sparkle tools: ready (shared from $(readlink "$SPARKLE_TOOLS_DIR"))"
    else
      echo "Sparkle tools: ready (local)"
    fi
  else
    echo "Sparkle tools: missing or incomplete"
  fi
  echo "Configuration: $CONFIGURATION"
  echo "DerivedData: $DERIVED_DATA_PATH"
  echo "App bundle: $APP_BUNDLE"
  echo "Runtime suffix: $runtime_suffix"
  if [[ "$process_status_available" != "1" ]]; then
    echo "Running process IDs: unavailable"
  elif [[ -n "$pids" ]]; then
    echo "Running process IDs: ${pids//$'\n'/, }"
  else
    echo "Running process IDs: none"
  fi
}

case "$action" in
  build)
    build_app
    ;;
  test)
    prepare_build_environment
    test_prepared_app
    ;;
  local-release)
    local_release
    ;;
  ios-build)
    run_ios_action build
    ;;
  ios-test)
    run_ios_action test
    ;;
  run)
    prepare_run
    launch_app
    ;;
  debug)
    prepare_run
    lldb -o "settings set target.source-map /^root '$ROOT_DIR' /^src '$ROOT_DIR'" \
      -- "$APP_BINARY" "--runtime-suffix=$runtime_suffix"
    ;;
  logs|run-logs|telemetry)
    run_and_stream_logs "$action"
    ;;
  verify)
    prepare_run
    launch_app
    if pid="$(wait_for_main_process)"; then
      echo "$APP_NAME started successfully for this worktree (pid $pid)"
    else
      echo "error: $APP_NAME did not start for this worktree" >&2
      exit 1
    fi
    ;;
  prepare-worktree)
    prepare_worktree
    ;;
  status)
    show_status
    ;;
esac
