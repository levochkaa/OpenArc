#!/usr/bin/env bash
# Builds openarc-core for Linux as a static library with bundled SQLite and a C header that C and C++ compile,
# for the Chromium fork (docs/rust-core.md, Platforms). Runs on Linux.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CORE_DIR="$ROOT_DIR/Core"
OUTPUT_DIR="$ROOT_DIR/.build/rust-core"
LINUX_DIR="$OUTPUT_DIR/linux/$(uname -m)"

usage() {
  cat <<'USAGE'
Usage: script/rust_core_linux.sh ACTION

Actions:
  build   Build libopenarc_core.a with bundled SQLite and write include/openarc_core_ffi.h and openarc_core.hpp
          to .build/rust-core/linux/ARCH.
  check   Build, compile script/rust_core_cabi/check.cpp against the library, and run it.
  test    Run the core's Rust tests with bundled SQLite.
USAGE
}

if ! command -v cargo >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi

# UniFFI's header (Sources/Core/Generated) uses clang's nullability qualifiers and C parameter names that are
# C++ keywords; the copy defines the qualifiers away for other compilers and renames those parameters.
write_header() {
  mkdir -p "$LINUX_DIR/include"
  python3 - "$ROOT_DIR/Sources/Core/Generated/openarc_coreFFI.h" "$LINUX_DIR/include/openarc_core_ffi.h" <<'PY'
import re, sys
source, destination = sys.argv[1:]
text = open(source).read()
keywords = "new|delete|class|template|this|namespace|private|public|protected|operator|typename|virtual|friend|explicit|mutable|using|try|catch|throw|bool|true|false|export|module|import|requires|concept"
text = re.sub(r"(\w[\w\s\*]*?\s\*?)\b(" + keywords + r")\b(\s*[,)])", lambda m: m.group(1) + m.group(2) + "_" + m.group(3), text)
prologue = """#pragma once
#if !defined(__clang__)
#define _Nullable
#define _Nonnull
#endif
#ifdef __cplusplus
extern "C" {
#endif
"""
epilogue = """
#ifdef __cplusplus
}
#endif
"""
open(destination, "w").write(prologue + text + epilogue)
PY
  cp "$ROOT_DIR/script/rust_core_cabi/openarc_core.hpp" "$LINUX_DIR/include/"
}

build() {
  (cd "$CORE_DIR" && CARGO_TARGET_DIR="$OUTPUT_DIR/target" \
    cargo build --quiet --locked --release -p openarc-core-static --features bundled-sqlite)
  mkdir -p "$LINUX_DIR"
  cp "$OUTPUT_DIR/target/release/libopenarc_core_static.a" "$LINUX_DIR/libopenarc_core.a"
  write_header
  echo "$LINUX_DIR"
}

check() {
  build >/dev/null
  local compiler="${CXX:-$(command -v clang++ || command -v g++)}"
  "$compiler" -std=c++20 -Wall -Wextra -Werror -I "$LINUX_DIR/include" "$ROOT_DIR/script/rust_core_cabi/check.cpp" \
    "$LINUX_DIR/libopenarc_core.a" -lpthread -ldl -lm -o "$LINUX_DIR/check"
  "$LINUX_DIR/check"
}

case "${1:-}" in
  build) build ;;
  check) check ;;
  test) (cd "$CORE_DIR" && CARGO_TARGET_DIR="$OUTPUT_DIR/target" \
    cargo test --quiet --locked -p openarc-core --features bundled-sqlite) ;;
  -h|--help|"") usage ;;
  *)
    echo "error: unknown action $1" >&2
    usage >&2
    exit 2
    ;;
esac
