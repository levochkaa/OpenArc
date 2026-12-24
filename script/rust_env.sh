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
  RUST_CACHE_ENV=(
    "RUSTC_WRAPPER=$sccache"
    "SCCACHE_BASEDIRS=$1"
    SCCACHE_CACHE_PROC_MACROS=1
    # A server of its own: another project's keeps its folder and size.
    "SCCACHE_DIR=$HOME/Library/Caches/OpenArcBuild/sccache"
    SCCACHE_CACHE_SIZE=20G
    SCCACHE_SERVER_PORT=4236
  )
}
