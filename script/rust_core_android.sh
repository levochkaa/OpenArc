#!/usr/bin/env bash
# Builds openarc-core for Android with its Kotlin bindings (docs/rust-core.md) into .build/rust-core/android:
#   jni/ABI/libopenarc_core_android.so  what the app loads
#   kotlin                              the bindings the app compiles
#   host                                the same library for this computer, which unit tests on the JVM load
# The bindings call the library by numbers UniFFI gives the types in order, so all of it is built and replaced at once,
# and both sides carry the hash of the interface they were made for.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CORE_DIR="$ROOT_DIR/Core"
OUTPUT_DIR="$ROOT_DIR/.build/rust-core"
APP_DIR="$OUTPUT_DIR/android"
# The oldest Android the core runs on.
ANDROID_API="${OPENARC_ANDROID_API:-29}"

# shellcheck source=script/rust_env.sh
source "$ROOT_DIR/script/rust_env.sh"

usage() {
  cat <<'EOF'
Usage: script/rust_core_android.sh ACTION [--abi ABI]

Actions:
  build       Build the library for --abi (arm64-v8a, x86_64; default both) with the Android NDK, its
              Kotlin bindings and the library for this computer, and replace .build/rust-core/android.
              Use `script/android.sh core`, which keeps Gradle out meanwhile.
  is-current  Whether the last build was made on this system from the sources as they are.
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

# Cargo with the compile cache all checkouts share, in the core's folder; NAME=value words may come first.
core_cargo() {
  local RUST_CACHE_ENV=()
  openarc_rust_cache_env "$ROOT_DIR"
  (cd "$CORE_DIR" && env "CARGO_TARGET_DIR=$OUTPUT_DIR/target" ${RUST_CACHE_ENV[@]+"${RUST_CACHE_ENV[@]}"} "$@")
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
  core_cargo \
      "CARGO_TARGET_${variable}_LINKER=$toolchain/$target$ANDROID_API-clang" \
      "CARGO_TARGET_${variable}_RUSTFLAGS=-Clink-arg=-Wl,-z,max-page-size=16384" \
      "CC_${target//-/_}=$toolchain/$target$ANDROID_API-clang" \
      "AR_${target//-/_}=$toolchain/llvm-ar" \
      nice cargo "$@" --target "$target"
}

# Android has no SQLite the NDK links, so the core builds its own (`bundled-sqlite`).
build_abi() {
  local abi="$1" folder="$2" target
  target="$(rust_target "$abi")"
  android_cargo "$target" rustc --quiet --locked --release -p openarc-core-android --lib \
    --features bundled-sqlite >&2
  mkdir -p "$folder"
  cp "$OUTPUT_DIR/target/$target/release/libopenarc_core_android.so" "$folder/"
}

build_host() {
  local folder="$1" library
  core_cargo nice cargo build --quiet --locked --release -p openarc-core-android >&2
  for library in "$OUTPUT_DIR/target/release/libopenarc_core_android.dylib" "$OUTPUT_DIR/target/release/libopenarc_core_android.so"; do
    if [[ -f "$library" ]]; then
      mkdir -p "$folder"
      cp "$library" "$folder/"
      return
    fi
  done
  echo "error: no host library was built" >&2
  exit 1
}

# UniFFI's JNI bindings, which it reads from the sources. Its JNA ones bind every function when the app starts.
write_kotlin() {
  local folder="$1"
  rm -rf "$folder"
  core_cargo nice cargo run --quiet --locked -p uniffi-bindgen-jni -- \
    bindings src:openarc-core-android --config "$CORE_DIR/uniffi-kotlin.toml" "$folder" >&2
}

# The generated bindings hold the numbers of the types, so equal ones fit the same library.
interface_of() {
  python3 -I -c '
import hashlib, pathlib, sys
root = pathlib.Path(sys.argv[1])
digest = hashlib.sha256()
for file in sorted(root.rglob("*.kt")):
    digest.update(f"{file.relative_to(root)}\n".encode() + file.read_bytes())
print(digest.hexdigest()[:16])
' "$1"
}

# UniFFI 0.33 reads a returned optional object as null unless its handle is above zero. A handle is a pointer, and
# since Android 11 heap pointers carry a tag in the top byte, which makes them negative.
fix_optional_objects() {
  local file="$1/uniffi/openarc_core/uniffi/Uniffi.kt"
  if ! grep -q 'if (handle > 0) {' "$file"; then
    echo "error: the bindings no longer compare handles with '> 0'; check them and drop fix_optional_objects" >&2
    exit 1
  fi
  perl -pi -e 's/if \(handle > 0\) \{/if (handle != 0L) {/' "$file"
}

# UniFFI's JNI generator checks nothing when the library loads (its JNA one compares checksums), so the bindings ask the
# library for its hash first (Core/openarc-core-android/src/interface.rs). Gradle reads HASH too (Android/core).
add_interface_check() {
  local folder="$1" interface="$2" file="$1/uniffi/Uniffi.kt"
  if [[ "$(grep -cF 'System.loadLibrary("openarc_core_android")' "$file")" != 1 ]]; then
    echo "error: the bindings no longer load the library in one place; check them and add_interface_check" >&2
    exit 1
  fi
  perl -pi -e 's/^(\s*)(System\.loadLibrary\("openarc_core_android"\))$/$1$2\n$1uniffi.openarc_core.CoreInterface.check()/' "$file"
  cat > "$folder/uniffi/openarc_core/CoreInterface.kt" <<EOF
package uniffi.openarc_core

/** The interface these bindings call the library by. Written by script/rust_core_android.sh. */
internal object CoreInterface {
    private const val HASH = "$interface"

    /** The one the library was built for. */
    @JvmStatic
    private external fun library(): Long

    /** With another build's library, objects would be read and freed as other types. */
    fun check() {
        val library = try {
            library()
        } catch (_: UnsatisfiedLinkError) {
            null
        }
        check(library == java.lang.Long.parseUnsignedLong(HASH, 16)) {
            "openarc-core's library and its Kotlin bindings are from different builds; run script/android.sh core"
        }
    }
}
EOF
}

# Writes the bindings, this computer's library and those of the ABIs given into a new folder.
assemble() {
  local folder="$1" interface again abi
  shift
  rm -rf "$folder"
  write_kotlin "$folder/kotlin"
  interface="$(interface_of "$folder/kotlin")"
  export OPENARC_CORE_INTERFACE="$interface"
  for abi in "$@"; do
    build_abi "$abi" "$folder/jni/$abi"
  done
  build_host "$folder/host"
  # Somebody may have edited the core while it was compiled.
  write_kotlin "$folder/again"
  again="$(interface_of "$folder/again")"
  if [[ "$again" != "$interface" ]]; then
    echo "error: the core's interface changed during the build; run it again" >&2
    exit 1
  fi
  rm -rf "$folder/again"
  fix_optional_objects "$folder/kotlin"
  add_interface_check "$folder/kotlin" "$interface"
}

# What a build is made from: the core's sources, this script and the system, whose library unit tests load.
sources_fingerprint() {
  {
    uname
    (cd "$ROOT_DIR" && find Core script/rust_core_android.sh -name target -prune -o -type f \( -name '*.rs' \
      -o -name '*.toml' -o -name Cargo.lock -o -name '*.sh' \) -print0 | LC_ALL=C sort -z | xargs -0 cksum)
  } | cksum
}

is_current() {
  [[ "$(cat "$APP_DIR/sources" 2>/dev/null)" == "$(sources_fingerprint)" ]]
}

build_app() {
  local sources
  sources="$(sources_fingerprint)"
  assemble "$APP_DIR.new" "$@"
  echo "$sources" >"$APP_DIR.new/sources"
  rm -rf "$APP_DIR.old"
  if [[ -d "$APP_DIR" ]]; then
    mv "$APP_DIR" "$APP_DIR.old"
  fi
  mv "$APP_DIR.new" "$APP_DIR"
  rm -rf "$APP_DIR.old"
  echo "$APP_DIR"
}

check_kotlin() {
  if ! command -v kotlinc >/dev/null 2>&1; then
    echo "error: the check needs kotlinc (brew install kotlin)" >&2
    exit 1
  fi
  local work="$OUTPUT_DIR/kotlin-check"
  assemble "$work"
  kotlinc -nowarn "$work/kotlin" "$ROOT_DIR/script/rust_core_android/Check.kt" -include-runtime \
    -d "$work/check.jar" >&2
  java --enable-native-access=ALL-UNNAMED -Djava.library.path="$work/host" \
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
    build_app "${abis[@]}"
    ;;
  is-current)
    is_current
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
