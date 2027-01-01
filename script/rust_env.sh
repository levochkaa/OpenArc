# shellcheck shell=bash
# Sourced, not run: a compile cache for the Rust builds, shared by every checkout (sccache, `brew install sccache`).
# A new worktree takes the crates it does not change from it instead of compiling them. Without sccache, or with
# OPENARC_RUST_CACHE=0, Cargo compiles as usual. Incremental crates (the shell and the core) are not cached.

# The sccache settings as NAME=value words in RUST_CACHE_ENV, for the checkout in $1; empty without sccache.
openarc_rust_cache_env() {
  RUST_CACHE_ENV=()
  [[ "${OPENARC_RUST_CACHE:-1}" != 0 ]] || return 0
  # Compiles name the checkout in their arguments; older versions strip it for C only, so nothing would be shared.
  local sccache version
  sccache="$(command -v sccache || true)"
  [[ -n "$sccache" || ! -x /opt/homebrew/bin/sccache ]] || sccache=/opt/homebrew/bin/sccache
  [[ -n "$sccache" ]] || return 0
  version="$("$sccache" --version 2>/dev/null | awk '{ print $2 }')"
  [[ "$(printf '%s\n' 0.23.0 "$version" | sort -V | head -1)" == 0.23.0 ]] || return 0
  local caches="$HOME/Library/Caches" server=SCCACHE_SERVER_PORT=4236
  if [[ "$(uname)" != Darwin ]]; then
    caches="$HOME/.cache"
    # Under WSL's mirrored network a connection to a port nobody listens on hangs, and so would the first compile.
    server="SCCACHE_SERVER_UDS=$caches/OpenArcBuild/sccache.sock"
    mkdir -p "$caches/OpenArcBuild"
  fi
  RUST_CACHE_ENV=(
    "RUSTC_WRAPPER=$sccache"
    # A build for the Mac's checkout on the build host names both.
    "SCCACHE_BASEDIRS=$1${OPENARC_SOURCE_ROOT:+:$OPENARC_SOURCE_ROOT}"
    SCCACHE_CACHE_PROC_MACROS=1
    # A server of its own: another project's keeps its folder and size.
    "SCCACHE_DIR=$caches/OpenArcBuild/sccache"
    SCCACHE_CACHE_SIZE=20G
    "$server"
  )
}
