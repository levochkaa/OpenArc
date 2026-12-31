#!/usr/bin/env bash
# Builds openarc-core, the Rust core of every OpenArc app (docs/rust-core.md), as a static library for one
# Apple platform, and keeps its checked-in Swift bindings in Sources/Core/Generated current. On macOS it also
# builds the standalone `openarc` CLI and `openarc-plugin-host` executables.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CORE_DIR="$ROOT_DIR/Core"
OUTPUT_DIR="$ROOT_DIR/.build/rust-core"
BINDINGS_DIR="$ROOT_DIR/Sources/Core/Generated"
LIBRARY_NAME="libopenarc_core.a"
# What Cargo names it (Core/openarc-core-static).
BUILT_LIBRARY_NAME="libopenarc_core_static.a"

# shellcheck source=script/rust_env.sh
source "$ROOT_DIR/script/rust_env.sh"
# shellcheck source=script/build_slot.sh
source "$ROOT_DIR/script/build_slot.sh"

usage() {
  cat <<'EOF'
Usage: script/rust_core.sh ACTION [--platform NAME] [--debug]

Actions:
  xcode       Build for Xcode's PLATFORM_NAME and CONFIGURATION and refresh the bindings. Xcode's "Build Rust Core"
              phase runs it.
  build       Build the library for --platform (macosx, iphoneos, iphonesimulator; default macosx), for the Release
              app, or with --debug for the Debug one.
  bindings    Build for macOS and rewrite the Swift bindings.
  check       Fail when the checked-in bindings differ from the Rust sources.
  test        Run the Rust tests of the core and the sync protocol.
  credits     Rewrite the Rust crates section of Sources/Browser/Resources/Credits.html.
  agent-cli DEST [IDENTITY]
              Build the `openarc` CLI executable for macOS, copy it to DEST and sign it with IDENTITY
              (ad hoc when none). The Mac app's "Stage Agent Command Line Tool" phase runs it.
  plugin-host DEST [IDENTITY]
              Build openarc-plugin-host (docs/plugins.md) for macOS, copy it to DEST and sign it with IDENTITY
              (ad hoc when none). The Mac app's "Stage Plugin Host" phase runs it.

The library lands in .build/rust-core/PLATFORM/CONFIGURATION/libopenarc_core.a. On macOS the library, the
`openarc` tool and the plugin host are built for every architecture in ARCHS (Xcode's; the host architecture
when unset) and merged with lipo. A Debug build (CONFIGURATION=Debug) uses Cargo's dev profile, which rebuilds
incrementally; every other one the release profile.
EOF
}

if ! command -v cargo >/dev/null 2>&1 && [[ -x /opt/homebrew/opt/rustup/bin/cargo ]]; then
  export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
fi
if ! command -v cargo >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "error: openarc-core needs Rust; install it with rustup (https://rustup.rs)." >&2
  exit 1
fi

# Cargo's profile and its folder in the target directory, by the app's configuration.
use_configuration() {
  configuration="$1"
  if [[ "$configuration" == Debug ]]; then
    profile_flags=()
    profile_dir=debug
  else
    profile_flags=(--release)
    profile_dir=release
  fi
}
use_configuration "${CONFIGURATION:-Release}"

rust_target() {
  case "$1" in
    iphoneos) echo aarch64-apple-ios ;;
    iphonesimulator) echo aarch64-apple-ios-sim ;;
    *)
      echo "error: unsupported platform '$1'" >&2
      exit 2
      ;;
  esac
}

# Cargo runs without Xcode's environment: SDKROOT for an iOS SDK would link the host's build scripts against it.
run_cargo() {
  # Cargo can reuse Darwin objects built for a newer OS when only the deployment
  # environment changes. Include the minimum in the target's compiler fingerprint.
  # The app and its tests share the same archives. Keep the app's minimum even
  # when Xcode builds the test bundle (Testing itself requires macOS 14).
  local mac_min="13.0"
  local environment=(
    "HOME=$HOME"
    "PATH=$PATH"
    "TMPDIR=${TMPDIR:-/tmp}"
    "CARGO_TARGET_DIR=$OUTPUT_DIR/target"
    "MACOSX_DEPLOYMENT_TARGET=$mac_min"
    "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS=-C link-arg=-mmacosx-version-min=$mac_min"
    "CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS=-C link-arg=-mmacosx-version-min=$mac_min"
    "IPHONEOS_DEPLOYMENT_TARGET=15.0"
    "CARGO_TARGET_AARCH64_APPLE_IOS_RUSTFLAGS=-C link-arg=-miphoneos-version-min=15.0"
    "CARGO_TARGET_AARCH64_APPLE_IOS_SIM_RUSTFLAGS=-C link-arg=-mios-simulator-version-min=15.0"
  )
  local name
  for name in DEVELOPER_DIR CARGO_BUILD_JOBS CARGO_HOME RUSTUP_HOME RUSTUP_TOOLCHAIN USER; do
    if [[ -n "${!name:-}" ]]; then
      environment+=("$name=${!name}")
    fi
  done
  # Only a macOS build of C code asks for the SDK, by HOST_SDKROOT; Xcode's own SDKROOT may be an iOS one.
  if [[ -n "${HOST_SDKROOT:-}" ]]; then
    environment+=("SDKROOT=$HOST_SDKROOT")
  fi
  local RUST_CACHE_ENV=()
  openarc_rust_cache_env "$ROOT_DIR"
  environment+=(${RUST_CACHE_ENV[@]+"${RUST_CACHE_ENV[@]}"})
  (cd "$CORE_DIR" && env -i "${environment[@]}" nice cargo "$@")
}

# Replaces a file only when its contents change, so Xcode relinks or recompiles only for real changes.
install_if_changed() {
  local source="$1" destination="$2"
  if cmp -s "$source" "$destination"; then
    return
  fi
  mkdir -p "$(dirname "$destination")"
  local staged
  staged="$(mktemp "$destination.XXXXXX")"
  cp "$source" "$staged"
  chmod 644 "$staged"
  mv -f "$staged" "$destination"
}

# The Rust targets for a platform: on macOS one per architecture in ARCHS (Xcode's), arm64 first.
rust_targets() {
  if [[ "$1" != macosx ]]; then
    rust_target "$1"
    return
  fi
  local arch archs="${ARCHS:-$(uname -m)}"
  for arch in $archs; do
    case "$arch" in
      arm64) echo aarch64-apple-darwin ;;
    esac
  done
  for arch in $archs; do
    case "$arch" in
      arm64) ;;
      x86_64) echo x86_64-apple-darwin ;;
      *)
        echo "error: unsupported macOS architecture '$arch'" >&2
        exit 2
        ;;
    esac
  done
}

ensure_targets() {
  local target
  for target in "$@"; do
    if ! rustup target list --installed 2>/dev/null | grep -qx "$target"; then
      rustup target add "$target" >&2
    fi
  done
}

# Installs file $1 of every target's profile folder to $2, merged into one universal file when there are several.
install_built() {
  local name="$1" destination="$2" target
  shift 2
  if [[ $# -eq 1 ]]; then
    install_if_changed "$OUTPUT_DIR/target/$1/$profile_dir/$name" "$destination"
    return
  fi
  local merged slices=()
  merged="$(mktemp -d)"
  for target in "$@"; do
    slices+=("$OUTPUT_DIR/target/$target/$profile_dir/$name")
  done
  xcrun lipo -create "${slices[@]}" -output "$merged/$name"
  install_if_changed "$merged/$name" "$destination"
  rm -rf "$merged"
}

# Builds package $2 for platform $1 and leaves the Rust targets in `targets`. The Mac app's three packages always build
# together: one Cargo run compiles them side by side, and one set of features keeps the phases that stage the tools from
# compiling shared crates again.
build_package() {
  local platform="$1" packages=(-p "$2") target selected target_flags=()
  targets=()
  selected="$(rust_targets "$platform")"
  while IFS= read -r target; do targets+=("$target"); done <<< "$selected"
  ensure_targets "${targets[@]}"
  for target in "${targets[@]}"; do target_flags+=(--target "$target"); done
  if [[ "$platform" == macosx ]]; then
    packages=(-p openarc-core-static -p openarc-agent-cli -p openarc-plugin-host)
  fi
  if [[ " ${packages[*]} " == *" openarc-plugin-host "* ]]; then
    # QuickJS is C: its build script compiles against the macOS SDK, which Xcode's environment doesn't reach.
    HOST_SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"
    export HOST_SDKROOT
  fi
  run_cargo build --quiet --locked ${profile_flags[@]+"${profile_flags[@]}"} "${packages[@]}" "${target_flags[@]}" >&2
}

build_library() {
  local platform="$1" targets
  build_package "$platform" openarc-core-static
  install_built "$BUILT_LIBRARY_NAME" "$OUTPUT_DIR/$platform/$configuration/$LIBRARY_NAME" "${targets[@]}"
}

# Builds executable $2 of package $1 for macOS, copies it to $3 and signs it with $4 (ad hoc when empty).
stage_tool() {
  local package="$1" name="$2" destination="$3" identity="${4:--}" targets
  build_package macosx "$package"
  mkdir -p "$(dirname "$destination")"
  install_built "$name" "$destination" "${targets[@]}"
  chmod 755 "$destination"
  /usr/bin/codesign --force --sign "$identity" --timestamp=none --options runtime "$destination"
}

# Writes the bindings of the library for platform $1 to $2. Every platform has the same core bindings.
generate_bindings() {
  local platform="$1" destination="$2" built selected
  # One architecture's library: the bindings are the same for all, and uniffi reads no universal archive.
  selected="$(rust_targets "$platform")"
  built="$OUTPUT_DIR/target/${selected%%$'\n'*}/$profile_dir"
  generate_library_bindings "$built/$BUILT_LIBRARY_NAME" openarc_core "$destination"
}

generate_library_bindings() {
  local library="$1" name="$2" destination="$3"
  run_cargo run --quiet --locked -p uniffi-bindgen -- generate \
    --library "$library" --language swift --out-dir "$destination" >&2
  mv "$destination/${name}FFI.modulemap" "$destination/module.modulemap"
  python3 "$ROOT_DIR/script/rust_core_bindings.py" "$destination/$name.swift"
}

# What the bindings come from and what they are: the core's sources, the generator and the checked-in files.
bindings_fingerprint() {
  {
    (cd "$CORE_DIR" && find . -path ./target -prune -o -type f \( -name '*.rs' -o -name '*.toml' -o -name Cargo.lock \) \
      -print0 | LC_ALL=C sort -z | xargs -0 shasum -a 256)
    (cd "$ROOT_DIR" && shasum -a 256 script/rust_core_bindings.py script/rust_core.sh Sources/Core/Generated/*)
  } | shasum -a 256 | cut -d' ' -f1
}

# Building and running the generator takes seconds, so sources whose bindings were found current are not checked again,
# in any checkout: an empty file named by their fingerprint says so.
refresh_bindings() {
  local platform="$1" generated file stamps="$HOME/Library/Caches/OpenArcBuild/rust-bindings"
  if [[ -f "$stamps/$(bindings_fingerprint)" ]]; then
    return
  fi
  generated="$(mktemp -d)"
  generate_bindings "$platform" "$generated"
  for file in "$generated"/*; do
    [[ -f "$file" ]] || continue
    install_if_changed "$file" "$BINDINGS_DIR/${file#"$generated"/}"
  done
  rm -rf "$generated"
  mkdir -p "$stamps"
  find "$stamps" -type f -mtime +30 -delete
  : >"$stamps/$(bindings_fingerprint)"
}

action="${1:-}"
case "$action" in
  # Xcode's build phases run these, and its build has a slot already.
  xcode | agent-cli | plugin-host) ;;
  build | bindings | check | test | credits) openarc_take_build_slot "$ROOT_DIR/script/rust_core.sh" "$@" ;;
esac
shift || true
case "$action" in
  agent-cli)
    stage_tool openarc-agent-cli openarc "${1:?agent-cli needs a destination}" "${2:-}"
    exit 0
    ;;
  plugin-host)
    stage_tool openarc-plugin-host openarc-plugin-host "${1:?plugin-host needs a destination}" "${2:-}"
    exit 0
    ;;
esac
platform="macosx"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --platform)
      platform="$2"
      shift 2
      ;;
    --debug)
      use_configuration Debug
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown option $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done


case "$action" in
  xcode)
    platform="${PLATFORM_NAME:?Xcode sets PLATFORM_NAME}"
    build_library "$platform"
    refresh_bindings "$platform"
    ;;
  build)
    build_library "$platform"
    ;;
  bindings)
    use_configuration Debug
    build_library macosx
    refresh_bindings macosx
    ;;
  check)
    use_configuration Debug
    build_library macosx
    generated="$(mktemp -d)"
    generate_bindings macosx "$generated"
    if ! diff -r "$generated" "$BINDINGS_DIR" >/dev/null; then
      rm -rf "$generated"
      echo "error: Sources/Core/Generated is stale; run script/rust_core.sh bindings" >&2
      exit 1
    fi
    rm -rf "$generated"
    # Objective-C++ and the C++ apps include the C header too: a parameter named like a C++ keyword breaks them.
    for header in "$BINDINGS_DIR"/openarc_coreFFI.h; do
      if ! printf '#include "%s"\n' "$header" | xcrun clang++ -x c++ -std=c++20 -fsyntax-only -Werror -; then
        echo "error: $(basename "$header") does not compile as C++; rename the parameter in the Rust core" >&2
        exit 1
      fi
    done
    echo "Rust core bindings are current"
    ;;
  test)
    # openarc-core-android turns on a feature of openarc-core that would change it for every crate of one build.
    run_cargo test --quiet --locked --workspace --exclude openarc-core-android
    ;;
  credits)
    python3 "$ROOT_DIR/script/rust_core_credits.py"
    ;;
  -h|--help|"")
    usage
    [[ -n "$action" ]] || exit 2
    ;;
  *)
    echo "error: unknown action $action" >&2
    usage >&2
    exit 2
    ;;
esac
