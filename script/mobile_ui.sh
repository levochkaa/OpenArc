#!/usr/bin/env bash
# Reads and touches the iOS and Android apps for agents and checks (docs/mobile-ui-checks.md): --help lists the
# commands. Builds the tool, Core/openarc-mobile-ui, when it changed.
set -euo pipefail

export OPENARC_ROOT
OPENARC_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode-27.2.0.app/Contents/Developer}"
# shellcheck source=script/rust_env.sh
source "$OPENARC_ROOT/script/rust_env.sh"
ROOT_DIR="$OPENARC_ROOT"
# shellcheck source=script/build_slot.sh
source "$OPENARC_ROOT/script/build_slot.sh"

if ! command -v cargo >/dev/null 2>&1; then
  export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
fi

target="$OPENARC_ROOT/.build/mobile-ui/cargo"
tool="$target/debug/openarc-mobile-ui"
# Cargo takes a while to see that nothing changed, and a check runs this for every command.
if [[ ! -x "$tool" ]] || [[ -n "$(find "$OPENARC_ROOT"/Core/{openarc-mobile-ui,openarc-agent-cli,openarc-core} \
  \( -name '*.rs' -o -name '*.toml' -o -name '*.txt' \) -newer "$tool" -print -quit)" ]]; then
  openarc_rust_cache_env "$OPENARC_ROOT"
  openarc_with_build_slot env ${RUST_CACHE_ENV[@]+"${RUST_CACHE_ENV[@]}"} cargo build --quiet --manifest-path "$OPENARC_ROOT/Core/Cargo.toml" \
    --target-dir "$target" -p openarc-mobile-ui >&2
  # Cargo leaves an unchanged program's date as it was.
  touch "$tool"
fi
exec "$tool" "$@"
