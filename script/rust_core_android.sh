#!/usr/bin/env bash
# Builds openarc-core for Android and writes its Kotlin bindings (docs/rust-core.md). The Android app links
# .build/rust-core/android/ABI/libopenarc_core_android.so and compiles the Kotlin in .build/rust-core/kotlin.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CORE_DIR="$ROOT_DIR/Core"
OUTPUT_DIR="$ROOT_DIR/.build/rust-core"
KOTLIN_DIR="$OUTPUT_DIR/kotlin"
# The oldest Android the core runs on.
ANDROID_API="${OPENARC_ANDROID_API:-29}"

usage() {
  cat <<'EOF'
Usage: script/rust_core_android.sh ACTION [--abi ABI]

Actions:
  build       Build libopenarc_core.so for --abi (arm64-v8a, x86_64; default both) with the Android NDK.
  bindings    Write the Kotlin bindings to .build/rust-core/kotlin.
  host        Build the core for this computer, which unit tests on the JVM load.
  check       Build the core for this Mac, compile the Kotlin bindings with kotlinc, and call the
              core from the JVM.
  test        Run the core's Rust tests on a running device or emulator (ANDROID_SERIAL picks one) for
              --abi (default arm64-v8a), with the fixtures pushed beside them.

The NDK comes from ANDROID_NDK_HOME, else the newest one in ~/Library/Android/sdk/ndk or ~/Android/Sdk/ndk.
EOF
}

if ! command -v cargo >/dev/null 2>&1 && [[ -x /opt/homebrew/opt/rustup/bin/cargo ]]; then
  export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
fi
if ! command -v cargo >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi

ndk_home() {
  if [[ -n "${ANDROID_NDK_HOME:-}" ]]; then
    echo "$ANDROID_NDK_HOME"
    return
  fi
  local root
  for root in "$HOME/Library/Android/sdk/ndk" "$HOME/Android/Sdk/ndk"; do
    if [[ -d "$root" ]]; then
      find "$root" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -1
      return
    fi
  done
  echo "error: no Android NDK; install one with Android Studio's SDK Manager or set ANDROID_NDK_HOME" >&2
  exit 1
}

rust_target() {
  case "$1" in
    arm64-v8a) echo aarch64-linux-android ;;
    x86_64) echo x86_64-linux-android ;;
    *)
      echo "error: unsupported ABI '$1'" >&2
      exit 2
      ;;
  esac
}

# Runs cargo for an Android target with the NDK's compiler and linker. Memory pages are 16 KB on newer devices, and a
# library that is not aligned to them does not load there.
android_cargo() {
  local target="$1" ndk toolchain variable
  shift
  ndk="$(ndk_home)"
  toolchain="$(find "$ndk/toolchains/llvm/prebuilt" -mindepth 1 -maxdepth 1 -type d | head -1)/bin"
  if ! rustup target list --installed 2>/dev/null | grep -qx "$target"; then
    rustup target add "$target" >&2
  fi
  variable="$(echo "$target" | tr '[:lower:]-' '[:upper:]_')"
  (
    cd "$CORE_DIR"
    env "CARGO_TARGET_DIR=$OUTPUT_DIR/target" \
      "CARGO_TARGET_${variable}_LINKER=$toolchain/$target$ANDROID_API-clang" \
      "CARGO_TARGET_${variable}_RUSTFLAGS=-Clink-arg=-Wl,-z,max-page-size=16384" \
      "CC_${target//-/_}=$toolchain/$target$ANDROID_API-clang" \
      "AR_${target//-/_}=$toolchain/llvm-ar" \
      cargo "$@" --target "$target"
  )
}

# Android has no SQLite the NDK links, so the core builds its own (`bundled-sqlite`).
build_abi() {
  local abi="$1" target
  target="$(rust_target "$abi")"
  android_cargo "$target" rustc --quiet --locked --release -p openarc-core-android --lib \
    --features bundled-sqlite >&2
  mkdir -p "$OUTPUT_DIR/android/$abi"
  cp "$OUTPUT_DIR/target/$target/release/libopenarc_core_android.so" "$OUTPUT_DIR/android/$abi/"
  echo "$OUTPUT_DIR/android/$abi/libopenarc_core_android.so"
}

# UniFFI's JNI bindings, which it reads from the sources. Its JNA ones bind every function when the app starts.
write_kotlin() {
  rm -rf "$KOTLIN_DIR"
  (cd "$CORE_DIR" && env "CARGO_TARGET_DIR=$OUTPUT_DIR/target" cargo run --quiet --locked -p uniffi-bindgen-jni -- \
    bindings src:openarc-core-android --config "$CORE_DIR/uniffi-kotlin.toml" "$KOTLIN_DIR" >&2)
  fix_optional_objects
  find "$KOTLIN_DIR" -name '*.kt'
}

# UniFFI 0.33 reads a returned optional object as null unless its handle is above zero. A handle is a pointer, and
# since Android 11 heap pointers carry a tag in the top byte, which makes them negative.
fix_optional_objects() {
  local file="$KOTLIN_DIR/uniffi/openarc_core/uniffi/Uniffi.kt"
  if ! grep -q 'if (handle > 0) {' "$file"; then
    echo "error: the bindings no longer compare handles with '> 0'; check them and drop fix_optional_objects" >&2
    exit 1
  fi
  perl -pi -e 's/if \(handle > 0\) \{/if (handle != 0L) {/' "$file"
}

host_library() {
  (cd "$CORE_DIR" && env "CARGO_TARGET_DIR=$OUTPUT_DIR/target" \
    cargo build --quiet --locked --release -p openarc-core-android >&2)
  local library
  for library in "$OUTPUT_DIR/target/release/libopenarc_core_android.dylib" "$OUTPUT_DIR/target/release/libopenarc_core_android.so"; do
    if [[ -f "$library" ]]; then
      echo "$library"
      return
    fi
  done
  echo "error: no host library was built" >&2
  exit 1
}

check_kotlin() {
  if ! command -v kotlinc >/dev/null 2>&1; then
    echo "error: the check needs kotlinc (brew install kotlin)" >&2
    exit 1
  fi
  local library bindings work
  library="$(host_library)"
  bindings="$(write_kotlin)"
  work="$OUTPUT_DIR/kotlin-check"
  # shellcheck disable=SC2086
  kotlinc -nowarn $bindings "$ROOT_DIR/script/rust_core_android/Check.kt" -include-runtime \
    -d "$work/check.jar" >&2
  java --enable-native-access=ALL-UNNAMED -Djava.library.path="$(dirname "$library")" \
    -cp "$work/check.jar" CheckKt
}

adb_tool() {
  local adb
  for adb in "${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb" "$HOME/Android/Sdk/platform-tools/adb"; do
    if [[ -x "$adb" ]]; then
      echo "$adb"
      return
    fi
  done
  command -v adb || { echo "error: no adb; install Android's platform tools" >&2; exit 1; }
}

test_on_device() {
  local abi="$1" target binary adb remote=/data/local/tmp/openarc-core
  target="$(rust_target "$abi")"
  binary="$(android_cargo "$target" test --locked --release --no-run --message-format=json -p openarc-core --lib \
    --features bundled-sqlite 2>/dev/null | python3 -c '
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    if message.get("reason") == "compiler-artifact" and message.get("executable") and message["profile"]["test"]:
        print(message["executable"])
' | tail -1)"
  [[ -n "$binary" ]] || { echo "error: the test build failed" >&2; exit 1; }
  adb="$(adb_tool)"
  "$adb" shell rm -rf "$remote"
  "$adb" shell mkdir -p "$remote/tests"
  "$adb" push "$binary" "$remote/core-tests" >/dev/null
  "$adb" push "$CORE_DIR/openarc-core/tests/fixtures" "$remote/tests/" >/dev/null
  "$adb" shell "cd $remote && chmod 755 core-tests && OPENARC_CORE_DIR=$remote TMPDIR=$remote ./core-tests -q; status=\$?; cd / && rm -rf $remote; exit \$status"
}

action="${1:-}"
shift || true
abis=(arm64-v8a x86_64)
while [[ $# -gt 0 ]]; do
  case "$1" in
    --abi)
      abis=("$2")
      shift 2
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
  build)
    for abi in "${abis[@]}"; do
      build_abi "$abi"
    done
    ;;
  bindings)
    write_kotlin
    ;;
  host)
    host_library
    ;;
  check)
    check_kotlin
    ;;
  test)
    test_on_device "${abis[0]}"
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
