#!/usr/bin/env bash
# Builds openarc-core for Android and writes its Kotlin bindings (docs/rust-core.md). The Android app links
# .build/rust-core/android/ABI/libopenarc_core.so through JNA and compiles the Kotlin in .build/rust-core/kotlin.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CORE_DIR="$ROOT_DIR/Core"
OUTPUT_DIR="$ROOT_DIR/.build/rust-core"
KOTLIN_DIR="$OUTPUT_DIR/kotlin"
# The oldest Android the core runs on.
ANDROID_API="${OPENARC_ANDROID_API:-26}"
JNA_VERSION="5.17.0"
JNA_SHA1="33d12735bef894440780fce64f9758d420c7bae2"

usage() {
  cat <<'EOF'
Usage: script/rust_core_android.sh ACTION [--abi ABI]

Actions:
  build       Build libopenarc_core.so for --abi (arm64-v8a, x86_64; default both) with the Android NDK.
  bindings    Write the Kotlin bindings to .build/rust-core/kotlin.
  check       Build the core for this Mac, compile the Kotlin bindings with kotlinc and JNA, and call the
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

# Runs cargo for an Android target with the NDK's compiler and linker.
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
      "CC_${target//-/_}=$toolchain/$target$ANDROID_API-clang" \
      "AR_${target//-/_}=$toolchain/llvm-ar" \
      cargo "$@" --target "$target"
  )
}

# Android has no SQLite the NDK links, so the core builds its own (`bundled-sqlite`).
build_abi() {
  local abi="$1" target
  target="$(rust_target "$abi")"
  android_cargo "$target" rustc --quiet --locked --release -p openarc-core --lib --crate-type cdylib \
    --features bundled-sqlite >&2
  mkdir -p "$OUTPUT_DIR/android/$abi"
  cp "$OUTPUT_DIR/target/$target/release/libopenarc_core.so" "$OUTPUT_DIR/android/$abi/libopenarc_core.so"
  echo "$OUTPUT_DIR/android/$abi/libopenarc_core.so"
}

# Every platform has the same bindings; they come from the library's metadata.
write_kotlin() {
  local library="$1"
  rm -rf "$KOTLIN_DIR"
  (cd "$CORE_DIR" && env "CARGO_TARGET_DIR=$OUTPUT_DIR/target" cargo run --quiet --locked -p uniffi-bindgen -- \
    generate --library "$library" --language kotlin --no-format --out-dir "$KOTLIN_DIR" >&2)
  find "$KOTLIN_DIR" -name '*.kt'
}

host_library() {
  (cd "$CORE_DIR" && env "CARGO_TARGET_DIR=$OUTPUT_DIR/target" \
    cargo rustc --quiet --locked --release -p openarc-core --lib --crate-type cdylib >&2)
  local library
  for library in "$OUTPUT_DIR/target/release/libopenarc_core.dylib" "$OUTPUT_DIR/target/release/libopenarc_core.so"; do
    if [[ -f "$library" ]]; then
      echo "$library"
      return
    fi
  done
  echo "error: no host library was built" >&2
  exit 1
}

jna_jar() {
  local jar="$OUTPUT_DIR/kotlin-check/jna-$JNA_VERSION.jar"
  if [[ ! -f "$jar" ]]; then
    mkdir -p "$(dirname "$jar")"
    curl -fsSL -o "$jar.part" "https://repo1.maven.org/maven2/net/java/dev/jna/jna/$JNA_VERSION/jna-$JNA_VERSION.jar"
    if [[ "$(shasum -a 1 "$jar.part" | cut -d' ' -f1)" != "$JNA_SHA1" ]]; then
      rm -f "$jar.part"
      echo "error: jna-$JNA_VERSION.jar does not match its checksum" >&2
      exit 1
    fi
    mv "$jar.part" "$jar"
  fi
  echo "$jar"
}

check_kotlin() {
  if ! command -v kotlinc >/dev/null 2>&1; then
    echo "error: the check needs kotlinc (brew install kotlin)" >&2
    exit 1
  fi
  local library bindings jar work
  library="$(host_library)"
  bindings="$(write_kotlin "$library")"
  jar="$(jna_jar)"
  work="$OUTPUT_DIR/kotlin-check"
  # shellcheck disable=SC2086
  kotlinc -nowarn -cp "$jar" $bindings "$ROOT_DIR/script/rust_core_android/Check.kt" -include-runtime \
    -d "$work/check.jar" >&2
  java --enable-native-access=ALL-UNNAMED -Djna.library.path="$(dirname "$library")" \
    -cp "$work/check.jar:$jar" CheckKt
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
    write_kotlin "$(build_abi "${abis[0]}")"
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
