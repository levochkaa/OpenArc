#!/usr/bin/env bash
# Vendors GPUI, Zed's UI framework, into ThirdParty/gpui for the GPUI desktop shell (docs/gpui-shell.md).
#
# Zed's crates come from one pinned Zed commit through `cargo vendor`, which writes each crate's manifest with
# Zed's workspace settings filled in; the crates then name each other by path. Their own git dependencies
# (wgpu, font-kit and the like) stay git dependencies at the revisions Zed pins. OpenArc's changes are the
# patches in ThirdParty/gpui/patches, applied in name order on top.
#
#   script/gpui_vendor.sh            vendor ZED_REV (default: the commit in ThirdParty/gpui/ZED_COMMIT), apply patches
#   script/gpui_vendor.sh --pristine vendor without OpenArc's patches, to write a new patch against
#   script/gpui_vendor.sh --diff     print OpenArc's changes: a pristine copy diffed against ThirdParty/gpui
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GPUI_DIR="$ROOT_DIR/ThirdParty/gpui"
PATCH_DIR="$GPUI_DIR/patches"
ZED_REV="${ZED_REV:-$(tr -d '[:space:]' < "$GPUI_DIR/ZED_COMMIT" 2>/dev/null || true)}"
MODE="apply"

case "${1:-}" in
  --pristine) MODE="pristine" ;;
  --diff) MODE="diff" ;;
  "") ;;
  *)
    sed -n '2,12p' "$0" >&2
    exit 2
    ;;
esac

if [[ -z "$ZED_REV" ]]; then
  echo "error: set ZED_REV or write the commit to ThirdParty/gpui/ZED_COMMIT" >&2
  exit 2
fi
if ! command -v cargo >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi

# The crates the shell uses and everything of Zed's they pull in, for every platform.
CRATES=(
  derive_refineable gpui gpui_apple gpui_ios gpui_linux gpui_macos gpui_macros gpui_platform
  gpui_shared_string gpui_util gpui_web gpui_wgpu gpui_windows http_client refineable scheduler sum_tree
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
gpui = { git = "https://github.com/zed-industries/zed", rev = "$ZED_REV" }
gpui_platform = { git = "https://github.com/zed-industries/zed", rev = "$ZED_REV" }
EOF
echo 'fn main() {}' > "$WORK_DIR/probe/src/main.rs"

echo "Vendoring Zed $ZED_REV" >&2
(
  cd "$WORK_DIR/probe"
  CARGO_NET_GIT_FETCH_WITH_CLI=true cargo vendor --versioned-dirs "$WORK_DIR/vendor" > /dev/null
)

OUT_DIR="$WORK_DIR/gpui"
mkdir -p "$OUT_DIR"
for crate in "${CRATES[@]}"; do
  source_dir="$(find "$WORK_DIR/vendor" -maxdepth 1 -type d -name "$crate-[0-9]*" | head -1)"
  if [[ -z "$source_dir" ]]; then
    echo "error: Zed $ZED_REV has no crate $crate" >&2
    exit 1
  fi
  cp -R "$source_dir" "$OUT_DIR/$crate"
  rm -f "$OUT_DIR/$crate/.cargo-checksum.json" "$OUT_DIR/$crate/Cargo.toml.orig" "$OUT_DIR/$crate/.cargo_vcs_info.json"
  # Examples, benchmarks and tests stay upstream: the shell builds none of them, and they hold most of the size.
  rm -rf "$OUT_DIR/$crate/examples" "$OUT_DIR/$crate/benches" "$OUT_DIR/$crate/tests"
  python3 - "$OUT_DIR/$crate/Cargo.toml" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path).read()
# Drop the [[example]], [[bench]] and [[test]] targets whose files were left out.
text = re.sub(r'\n\[\[(example|bench|test)\]\]\n(?:(?!\n\[).*\n?)*', '\n', text)
# Benchmark helpers are Zed's own tooling: drop the optional dependency and the features that name it.
for name in ("bench_metrics",):
    text = re.sub(r'\n\[(?:target\.[^\]]*\.)?(?:dev-)?dependencies\.' + name + r'\]\n(?:(?!\n\[).*\n?)*', '\n', text)
    text = re.sub(r'\n\s*"(?:dep:)?' + name + r'\??(?:/[^"]*)?",', '', text)
open(path, 'w').write(text)
PY
done

# Zed keeps derive_refineable inside refineable, where refineable's manifest names it.
mv "$OUT_DIR/derive_refineable" "$OUT_DIR/refineable/derive_refineable"

# Every crate Zed's crates name by path must be one of ours.
missing="$(grep -ho 'path = "\.\./[^"]*"' "$OUT_DIR"/*/Cargo.toml | sed -E 's/path = "\.\.\/([^"]*)"/\1/' | sort -u |
  while read -r name; do [[ -d "$OUT_DIR/$name" ]] || echo "$name"; done)"
if [[ -n "$missing" ]]; then
  echo "error: add these crates to CRATES: $missing" >&2
  exit 1
fi

if [[ "$MODE" == "diff" ]]; then
  for crate in "${CRATES[@]}"; do
    [[ "$crate" != derive_refineable ]] || continue
    (cd "$WORK_DIR" && diff -ruN -x patches "gpui/$crate" "$GPUI_DIR/$crate" |
      sed -E -e "s#^--- gpui/([^	]*).*#--- a/\1#" -e "s#^\+\+\+ $GPUI_DIR/([^	]*).*#+++ b/\1#" -e "s#^diff -ruN.*##") || true
  done
  exit 0
fi

if [[ "$MODE" == "apply" && -d "$PATCH_DIR" ]]; then
  for patch in "$PATCH_DIR"/*.patch; do
    [[ -e "$patch" ]] || continue
    echo "Applying $(basename "$patch")" >&2
    patch -d "$OUT_DIR" -p1 --quiet --no-backup-if-mismatch < "$patch"
  done
fi

for crate in "${CRATES[@]}"; do
  [[ "$crate" != derive_refineable ]] || continue
  rm -rf "$GPUI_DIR/$crate"
  mv "$OUT_DIR/$crate" "$GPUI_DIR/$crate"
done
echo "$ZED_REV" > "$GPUI_DIR/ZED_COMMIT"
echo "GPUI from Zed $ZED_REV is in ThirdParty/gpui"
