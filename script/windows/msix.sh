#!/usr/bin/env bash
# Packs OpenArc for the Microsoft Store on the Linux build host (WSL), with the Windows SDK of its Windows machine:
#
#   msix.sh pack LAYOUT x64|arm64 VERSION OUTPUT.msix   the layout, with the package's manifest and icons
#   msix.sh bundle VERSION OUTPUT.msixbundle MSIX...    one upload with every processor's package
#
# IDENTITY_NAME, IDENTITY_PUBLISHER, PUBLISHER_DISPLAY_NAME and DISPLAY_NAME come from the environment
# (script/windows/msstore.env), LANGUAGES is the space-separated languages of the interface, the default first.
# AppxManifest.xml and icon_1024.png lie beside this script. The packages are not signed: the Store signs what it ships.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
sdk="$(find '/mnt/c/Program Files (x86)/Windows Kits/10/bin' -mindepth 3 -maxdepth 3 -path '*/x64/makeappx.exe' -print |
  sort -V | tail -1)"
[[ -x "$sdk" ]] || { echo "error: install the Windows SDK's packaging tools on the Windows host" >&2; exit 1; }
sdk="$(dirname "$sdk")"

# A new folder of Windows' temporary files. The SDK's tools work there: WSL's own files are a network share to them,
# which can be gone while WSL runs, and then no program starts from a folder of it either.
windows_folder() {
  local temporary
  temporary="$(cd "$sdk" && /mnt/c/Windows/System32/cmd.exe /c 'echo %TEMP%' 2> /dev/null < /dev/null | tr -d '\r')"
  mktemp -d -p "$(wslpath -u "$temporary")" OpenArcMSIX.XXXXXXXX
}

# Runs a tool of the SDK, showing what it says only when it fails.
sdk_tool() {
  local tool="$1" log
  shift
  log="$(mktemp)"
  if ! (cd "$sdk" && "./$tool" "$@") > "$log" 2>&1 < /dev/null; then
    tr -d '\r' < "$log" | tail -30 >&2
    rm -f "$log"
    return 1
  fi
  rm -f "$log"
}

# An icon `size` pixels wide with the app's icon `inner` pixels wide in its middle.
icon() {
  local size="$1" inner="$2" output="$3"
  convert "$here/icon_1024.png" -trim +repage -filter Lanczos -resize "${inner}x${inner}" -background none -gravity center \
    -extent "${size}x${size}" -strip "PNG32:$output"
}

icons() {
  local folder="$1" scale size name base share
  mkdir -p "$folder"
  # Name, width at 100 %, the icon's share of it in percent: Start's tile leaves room around, the others none.
  while read -r name base share; do
    for scale in 100 125 150 200 400; do
      size=$(((base * scale + 50) / 100))
      icon "$size" $((size * share / 100)) "$folder/$name.scale-$scale.png"
    done
  done <<'SIZES'
Square44x44Logo 44 100
Square150x150Logo 150 66
StoreLogo 50 100
SIZES
  # The taskbar, Start's list and Explorer take these, and draw them without a plate behind.
  for size in 16 20 24 30 32 36 40 48 60 64 72 80 96 256; do
    icon "$size" "$size" "$folder/Square44x44Logo.targetsize-$size.png"
    for name in altform-unplated altform-lightunplated; do
      cp "$folder/Square44x44Logo.targetsize-$size.png" "$folder/Square44x44Logo.targetsize-${size}_$name.png"
    done
  done
}

pack() {
  local layout="$1" arch="$2" version="$3" output="$4" languages language
  [[ -x "$layout/openarc.exe" || -f "$layout/openarc.exe" ]] || { echo "error: no openarc.exe in $layout" >&2; exit 1; }
  work="$(windows_folder)"
  trap 'rm -rf "$work"' EXIT
  mkdir "$work/resources"
  icons "$work/resources/Assets"
  languages=""
  for language in $LANGUAGES; do languages+="    <Resource Language=\"$language\"/>"$'\n'; done
  # Values go in as they are: none of them holds XML's special characters.
  python3 -I - "$here/AppxManifest.xml" "$work/resources/AppxManifest.xml" "VERSION=$version" "ARCH=$arch" \
    "LANGUAGES=${languages%$'\n'}" "IDENTITY_NAME=$IDENTITY_NAME" "IDENTITY_PUBLISHER=$IDENTITY_PUBLISHER" \
    "PUBLISHER_DISPLAY_NAME=$PUBLISHER_DISPLAY_NAME" "DISPLAY_NAME=$DISPLAY_NAME" <<'PYTHON'
import re, sys
source, target, *values = sys.argv[1:]
text = open(source, encoding="utf-8").read()
for value in values:
    name, _, replacement = value.partition("=")
    text = text.replace(f"@{name}@", replacement)
missing = re.findall(r"@[A-Z_]+@", text)
if missing:
    sys.exit(f"error: AppxManifest.xml keeps {missing}")
open(target, "w", encoding="utf-8").write(text)
PYTHON
  # The index Windows picks an icon's size from. One index for every size: the package is not split by resources.
  cat > "$work/priconfig.xml" <<'PRI'
<?xml version="1.0" encoding="utf-8"?>
<resources targetOsVersion="10.0.0" majorVersion="1">
  <index root="\" startIndexAt="\">
    <default>
      <qualifier name="Language" value="en-US"/>
      <qualifier name="Contrast" value="standard"/>
      <qualifier name="Scale" value="200"/>
      <qualifier name="HomeRegion" value="001"/>
      <qualifier name="TargetSize" value="256"/>
      <qualifier name="LayoutDirection" value="LTR"/>
      <qualifier name="DXFeatureLevel" value="DX9"/>
      <qualifier name="Configuration" value=""/>
      <qualifier name="AlternateForm" value=""/>
      <qualifier name="Platform" value="UAP"/>
    </default>
    <indexer-config type="folder" foldernameAsQualifier="true" filenameAsQualifier="true" qualifierDelimiter="."/>
    <indexer-config type="PRI"/>
  </index>
</resources>
PRI
  sdk_tool makepri.exe new /pr "$(wslpath -w "$work/resources")" /cf "$(wslpath -w "$work/priconfig.xml")" \
    /mn "$(wslpath -w "$work/resources/AppxManifest.xml")" /of "$(wslpath -w "$work")\\resources.pri" /o
  mv "$work/resources.pri" "$work/resources/"
  # makeappx checks the manifest against its schema and hashes every file.
  cp -r "$layout" "$work/package"
  cp -r "$work/resources/." "$work/package/"
  sdk_tool makeappx.exe pack /o /h SHA256 /d "$(wslpath -w "$work/package")" /p "$(wslpath -w "$work")\\package.msix"
  cp "$work/package.msix" "$output"
  ls -la "$output"
}

bundle() {
  local version="$1" output="$2"
  shift 2
  work="$(windows_folder)"
  trap 'rm -rf "$work"' EXIT
  mkdir "$work/packages"
  cp "$@" "$work/packages/"
  sdk_tool makeappx.exe bundle /o /bv "$version" /d "$(wslpath -w "$work/packages")" \
    /p "$(wslpath -w "$work")\\package.msixbundle"
  cp "$work/package.msixbundle" "$output"
  ls -la "$output"
}

action="${1:-}"
shift || true
case "$action" in
  pack) pack "$@" ;;
  bundle) bundle "$@" ;;
  *) echo "usage: msix.sh pack|bundle …" >&2; exit 2 ;;
esac
