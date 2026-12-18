#!/usr/bin/env bash
# Vendors GPUI, Zed's UI framework, into ThirdParty/gpui for the GPUI desktop shell (docs/gpui-shell.md).
#
# The crates come from one pinned commit of GPUI's repository (github.com/zed-industries/gpui) through
# `cargo vendor`, which writes each crate's manifest with the workspace settings filled in; the crates then name
# each other by path. Their own git dependencies stay git dependencies at the revisions GPUI pins. OpenArc's
# changes are the patches in ThirdParty/gpui/patches, applied in name order on top.
#
#   script/gpui_vendor.sh            vendor GPUI_REV (default: the commit in ThirdParty/gpui/GPUI_COMMIT), apply patches
#   script/gpui_vendor.sh --pristine vendor without OpenArc's patches, to write a new patch against
#   script/gpui_vendor.sh --diff     print OpenArc's changes: a pristine copy diffed against ThirdParty/gpui
#   script/gpui_vendor.sh --check    apply the patches to a pristine copy and say which fail; ThirdParty/gpui stays
#
# GPUI_VENDOR_OUT=<dir> writes the crates there instead of ThirdParty/gpui (with --pristine or no option).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GPUI_DIR="$ROOT_DIR/ThirdParty/gpui"
PATCH_DIR="$GPUI_DIR/patches"
GPUI_REPOSITORY="${GPUI_REPOSITORY:-https://github.com/zed-industries/gpui}"
GPUI_REV="${GPUI_REV:-$(tr -d '[:space:]' < "$GPUI_DIR/GPUI_COMMIT" 2>/dev/null || true)}"
DEST_DIR="${GPUI_VENDOR_OUT:-$GPUI_DIR}"
MODE="apply"

case "${1:-}" in
  --pristine) MODE="pristine" ;;
  --diff) MODE="diff" ;;
  --check) MODE="check" ;;
  "") ;;
  *)
    sed -n '2,15p' "$0" >&2
    exit 2
    ;;
esac

if [[ -z "$GPUI_REV" ]]; then
  echo "error: set GPUI_REV or write the commit to ThirdParty/gpui/GPUI_COMMIT" >&2
  exit 2
fi
if ! command -v cargo >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi

# The crates the shell uses and everything of GPUI's they pull in, for every platform: `package` as cargo
# names it, or `package:directory` where GPUI keeps the crate in a directory of another name.
CRATES=(
  gpui gpui-macros:gpui_macros gpui_platform gpui_platform_apple gpui_platform_ios gpui_platform_linux
  gpui_platform_macos gpui_platform_web gpui_platform_windows gpui_renderer_d3d11 gpui_renderer_metal
  gpui_renderer_wgpu gpui_scheduler gpui_shared_string gpui_util gpui_http_client:http_client
  gpui_refineable:refineable gpui_derive_refineable:refineable/derive_refineable gpui_sum_tree:sum_tree
)

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/gpui-vendor.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

mkdir -p "$WORK_DIR/probe/src"
cat > "$WORK_DIR/probe/Cargo.toml" <<EOF
[package]
name = "gpui-vendor-probe"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
gpui = { git = "$GPUI_REPOSITORY", rev = "$GPUI_REV" }
gpui_platform = { git = "$GPUI_REPOSITORY", rev = "$GPUI_REV" }
EOF
echo 'fn main() {}' > "$WORK_DIR/probe/src/main.rs"

echo "Vendoring GPUI $GPUI_REV" >&2
(
  cd "$WORK_DIR/probe"
  CARGO_NET_GIT_FETCH_WITH_CLI=true cargo vendor --versioned-dirs "$WORK_DIR/vendor" > /dev/null
)

OUT_DIR="$WORK_DIR/gpui"
mkdir -p "$OUT_DIR"
DIRECTORIES=()
for entry in "${CRATES[@]}"; do
  crate="${entry%%:*}"
  directory="${entry#*:}"
  DIRECTORIES+=("$directory")
  source_dir="$(find "$WORK_DIR/vendor" -maxdepth 1 -type d -name "$crate-[0-9]*" | head -1)"
  if [[ -z "$source_dir" ]]; then
    echo "error: GPUI $GPUI_REV has no crate $crate" >&2
    exit 1
  fi
  mkdir -p "$(dirname "$OUT_DIR/$directory")"
  cp -R "$source_dir" "$OUT_DIR/$directory"
  rm -f "$OUT_DIR/$directory/.cargo-checksum.json" "$OUT_DIR/$directory/Cargo.toml.orig" \
    "$OUT_DIR/$directory/.cargo_vcs_info.json"
  # Examples, benchmarks and tests stay upstream: the shell builds none of them, and they hold most of the size.
  rm -rf "$OUT_DIR/$directory/examples" "$OUT_DIR/$directory/benches" "$OUT_DIR/$directory/tests"
  python3 - "$OUT_DIR/$directory/Cargo.toml" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path).read()
# Drop the [[example]], [[bench]] and [[test]] targets whose files were left out.
text = re.sub(r'\n\[\[(example|bench|test)\]\]\n(?:(?!\n\[).*\n?)*', '\n', text)
# Benchmark helpers are GPUI's own tooling: drop the optional dependency and the features that name it.
for name in ("bench_metrics",):
    text = re.sub(r'\n\[(?:target\.[^\]]*\.)?(?:dev-)?dependencies\.' + name + r'\]\n(?:(?!\n\[).*\n?)*', '\n', text)
    text = re.sub(r'\n\s*"(?:dep:)?' + name + r'\??(?:/[^"]*)?",', '', text)
open(path, 'w').write(text)
PY
done

# Every crate GPUI's crates name by path must be one of ours.
missing="$(find "$OUT_DIR" -name Cargo.toml -exec grep -ho 'path = "\.\./[^"]*"' {} + |
  sed -E 's/path = "\.\.\/([^"]*)"/\1/' | sort -u |
  while read -r name; do [[ -d "$OUT_DIR/$name" || -d "$OUT_DIR/refineable/$name" ]] || echo "$name"; done)"
if [[ -n "$missing" ]]; then
  echo "error: add these crates to CRATES: $missing" >&2
  exit 1
fi

# The top-level directories of the vendored crates: a crate inside another's directory goes with it.
TOP_DIRECTORIES=()
for directory in "${DIRECTORIES[@]}"; do
  [[ "$directory" == */* ]] || TOP_DIRECTORIES+=("$directory")
done

if [[ "$MODE" == "diff" ]]; then
  for directory in "${TOP_DIRECTORIES[@]}"; do
    (cd "$WORK_DIR" && diff -ruN -x patches "gpui/$directory" "$GPUI_DIR/$directory" |
      sed -E -e "s#^--- gpui/([^	]*).*#--- a/\1#" -e "s#^\+\+\+ $GPUI_DIR/([^	]*).*#+++ b/\1#" -e "s#^diff -ruN.*##") || true
  done
  exit 0
fi

if [[ "$MODE" == "check" ]]; then
  # Each patch goes on what the ones before it left, as in a real run. A patch that fails is left out, so a
  # later one that builds on it may fail for that reason alone.
  failed=0
  total=0
  for patch in "$PATCH_DIR"/*.patch; do
    [[ -e "$patch" ]] || continue
    total=$((total + 1))
    name="$(basename "$patch")"
    if patch -d "$OUT_DIR" -p1 --no-backup-if-mismatch --dry-run --force < "$patch" > "$WORK_DIR/patch.log" 2>&1; then
      patch -d "$OUT_DIR" -p1 --quiet --no-backup-if-mismatch --force < "$patch" > /dev/null
      if grep -q 'fuzz' "$WORK_DIR/patch.log"; then
        echo "applies with fuzz  $name"
      else
        echo "applies            $name"
      fi
    else
      failed=$((failed + 1))
      echo "FAILS              $name"
      grep -E 'FAILED|No file to patch|can.t find file' "$WORK_DIR/patch.log" | sed 's/^/    /' || true
    fi
  done
  echo "$failed of $total patches fail on GPUI $GPUI_REV"
  [[ "$failed" == 0 ]]
  exit
fi

if [[ "$MODE" == "apply" && -d "$PATCH_DIR" ]]; then
  for patch in "$PATCH_DIR"/*.patch; do
    [[ -e "$patch" ]] || continue
    echo "Applying $(basename "$patch")" >&2
    patch -d "$OUT_DIR" -p1 --quiet --no-backup-if-mismatch < "$patch"
  done
fi

# Crates of an earlier GPUI that this one renamed or dropped go too: every directory but the patches.
mkdir -p "$DEST_DIR"
find "$DEST_DIR" -mindepth 1 -maxdepth 1 -type d ! -name patches -exec rm -rf {} +
for directory in "${TOP_DIRECTORIES[@]}"; do
  mv "$OUT_DIR/$directory" "$DEST_DIR/$directory"
done
if [[ "$DEST_DIR" == "$GPUI_DIR" ]]; then
  echo "$GPUI_REV" > "$GPUI_DIR/GPUI_COMMIT"
fi
echo "GPUI $GPUI_REV is in $DEST_DIR"
