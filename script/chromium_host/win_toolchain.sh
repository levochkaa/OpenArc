#!/usr/bin/env bash
# The Windows toolchain for the cross build of OpenArc's Windows Chrome engine, with no Windows machine. Downloads Visual
# Studio 2026's C++ build tools and the Windows SDK this Chromium asks for from Microsoft (msvc-wine's vsdownload.py,
# accepting Microsoft's licence, as the owner decided), packs them as depot_tools' package_from_installed.py would
# (win_package_toolchain.py) into $ROOT/win-toolchain/zips/<hash>.zip, and writes $ROOT/win-toolchain/env.sh with
# DEPOT_TOOLS_WIN_TOOLCHAIN_BASE_URL and GYP_MSVS_HASH_<Chromium's toolchain hash>=<ours>, which engine_build.sh
# sources for every Windows step and for the Windows checkout's hooks. The SDK inside Visual Studio's packages has no Debuggers: Microsoft's debugger engine
# package (NuGet Microsoft.Debugging.Platform.DbgEng) gives Debuggers/<cpu>/dbghelp.dll and dbgcore.dll.
#
# The recipe is Ardia's (https://github.com/ardia-browser/ardia, scripts/windows/engine/toolchain.sh, Apache-2.0).
#
# Usage: win_toolchain.sh TOOLS_ROOT SRC: TOOLS_ROOT holds depot_tools/ and gets win-toolchain/; SRC is the Chromium
# checkout whose build/vs_toolchain.py names the toolchain and SDK.
set -euo pipefail
ROOT="${1:?usage: win_toolchain.sh TOOLS_ROOT SRC}"
SRC="${2:?usage: win_toolchain.sh TOOLS_ROOT SRC}"
TOOLS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WIN_TOOLCHAIN_DIR="$ROOT/win-toolchain"
VS_MAJOR=18
VS_YEAR=2026
MSVC_WINE_COMMIT=fe512cf4083e9124ebc3e0d0950ce96e621985d1
DBGENG_VERSION=20260319.1511.0
DBGENG_DIR="$WIN_TOOLCHAIN_DIR/dbgeng/pkg-$DBGENG_VERSION"

chromium_hash=$(python3 -c 'import re,sys; print(re.search(r"^TOOLCHAIN_HASH = .(\w+).", open(sys.argv[1]).read(), re.M).group(1))' "$SRC/build/vs_toolchain.py")
sdk_version=$(python3 -c 'import re,sys; print(re.search(r"^SDK_VERSION = .([\d.]+).", open(sys.argv[1]).read(), re.M).group(1))' "$SRC/build/vs_toolchain.py")
command -v msiextract >/dev/null || { echo "win_toolchain.sh: install msitools (sudo apt-get install msitools)" >&2; exit 1; }

mkdir -p "$WIN_TOOLCHAIN_DIR"
if [[ ! -d "$WIN_TOOLCHAIN_DIR/msvc-wine/.git" ]]; then
  git clone -q https://github.com/mstorsjo/msvc-wine.git "$WIN_TOOLCHAIN_DIR/msvc-wine"
fi
git -C "$WIN_TOOLCHAIN_DIR/msvc-wine" -c advice.detachedHead=false switch -q --detach "$MSVC_WINE_COMMIT"
if [[ ! -d "$WIN_TOOLCHAIN_DIR/msvc/VC/Tools/MSVC" ]]; then
  python3 "$WIN_TOOLCHAIN_DIR/msvc-wine/vsdownload.py" --accept-license --major "$VS_MAJOR" \
    --sdk-version "${sdk_version%.0}" --with-atl yes --with-mfc no --with-dia yes --with-msbuild no \
    --with-devcmd no --with-llvm no --with-asan no --architecture x64 x86 arm64 --skip-patch \
    --cache "$WIN_TOOLCHAIN_DIR/cache" --dest "$WIN_TOOLCHAIN_DIR/msvc"
fi
if [[ ! -f "$DBGENG_DIR/content/arm64/dbghelp.dll" ]]; then
  mkdir -p "$DBGENG_DIR"
  curl -fsSL -o "$DBGENG_DIR.nupkg" \
    "https://api.nuget.org/v3-flatcontainer/microsoft.debugging.platform.dbgeng/$DBGENG_VERSION/microsoft.debugging.platform.dbgeng.$DBGENG_VERSION.nupkg"
  unzip -q -o "$DBGENG_DIR.nupkg" -d "$DBGENG_DIR"
fi
python3 "$TOOLS_DIR/win_package_toolchain.py" --msvc "$WIN_TOOLCHAIN_DIR/msvc" --winver "$sdk_version" \
  --vs-version "$VS_YEAR" --depot-tools "$ROOT/depot_tools" --out "$WIN_TOOLCHAIN_DIR/zips" --stored \
  --debuggers-from "$DBGENG_DIR" | tee "$WIN_TOOLCHAIN_DIR/package.log"
ours=$(awk '/^hash /{print $2}' "$WIN_TOOLCHAIN_DIR/package.log")
[[ -n "$ours" ]] || { echo "win_toolchain.sh: packaging gave no hash" >&2; exit 1; }
cat > "$WIN_TOOLCHAIN_DIR/env.sh" <<ENV
export DEPOT_TOOLS_WIN_TOOLCHAIN_BASE_URL="$WIN_TOOLCHAIN_DIR/zips"
export GYP_MSVS_HASH_$chromium_hash=$ours
ENV
echo "toolchain $ours for Chromium's $chromium_hash (SDK $sdk_version): $WIN_TOOLCHAIN_DIR/zips/$ours.zip"
