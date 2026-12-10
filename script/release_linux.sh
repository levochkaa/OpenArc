#!/usr/bin/env bash
# Builds OpenArc for Linux as shipped (docs/releasing.md, "Linux"): the GPUI shell with CEF, the Chrome engine and
# Ladybird, packed as an AppImage (with its update information and .zsync), a .deb and an .rpm, plus the update
# feed `desktop-linux.json`. On a Mac it copies the checkout's files to the Linux build host and runs there.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

usage() {
  cat <<'EOF'
Usage: script/release_linux.sh [STEP ...] [options]

Steps (default: all of them, in this order):
  build      Build the shell (release profile) and the library the Chrome engine loads.
  stage      Lay out the app in stage/openarc: the shell, CEF, the Chrome engine, Ladybird, icons, the desktop
             file, stripped.
  package    Pack the staged app as an AppImage (+ .zsync), a .deb and an .rpm.
  feed       Sign the packages and write desktop-linux.json, the update feed (openarc-update-tool).

Options:
  --channel stable|beta      The channel the AppImage's update information follows (stable).
  --version VERSION          Override MARKETING_VERSION from project.yml (test builds).
  --build NUMBER             Override CURRENT_PROJECT_VERSION from project.yml (test builds).
  --without-chrome-engine    Leave the Chrome engine out.
  --without-ladybird         Leave Ladybird out.
  --formats LIST             Packages to make, comma-separated: appimage,deb,rpm (all).
  --notes FILE               Release notes (Markdown) for the feed.
  --download-base URL        Where the feed's assets are downloaded from (https://api.openarc.su/downloads).
  --key-file FILE            The update signing key's file (openarc-update-tool keygen); a test build's own key.
  --public-key KEY           The key updates are checked with, for a test build signed with its own key
                             (default: OPENARC_SPARKLE_PUBLIC_KEY in project.yml).
  --publish TAG              Upload the packages and the feed to the GitHub release TAG of levochkaa/OpenArc (from
                             the Mac, with gh). Nothing is uploaded without it.

Environment: OPENARC_DESKTOP_HOST (wsl) is the build host; OPENARC_RELEASE_ROOT (~/openarc-release on the host)
holds its own sources, Cargo target, stage and output, apart from script/gpui_shell.sh's ~/openarc-desktop.
Output: $OPENARC_RELEASE_ROOT/out/<version>-<build>/.
EOF
}

steps=()
channel="stable"
version=""
build=""
with_chrome=1
with_ladybird=1
formats="appimage,deb,rpm"
notes=""
download_base="https://api.openarc.su/downloads"
key_file=""
public_key=""
publish=""
forwarded=()
while [[ $# -gt 0 ]]; do
  value="${2:-}"
  case "$1" in
    build | stage | package | feed) steps+=("$1") ;;
    all) steps+=(build stage package feed) ;;
    --without-chrome-engine) with_chrome=0 ;;
    --without-ladybird) with_ladybird=0 ;;
    --channel) channel="$value" ;;
    --version) version="$value" ;;
    --build) build="$value" ;;
    --formats) formats="$value" ;;
    --notes) notes="$value" ;;
    --download-base) download_base="$value" ;;
    --key-file) key_file="$value" ;;
    --public-key) public_key="$value" ;;
    --publish) publish="$value" ;;
    -h | --help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
  case "$1" in
    # The steps go to the build host on their own; the Mac sends the notes and the key itself, and publishes.
    build | stage | package | feed | all) ;;
    --notes | --key-file | --publish) shift ;;
    --channel | --version | --build | --formats | --download-base | --public-key) forwarded+=("$1" "$value"); shift ;;
    *) forwarded+=("$1") ;;
  esac
  shift
done
[[ ${#steps[@]} -gt 0 ]] || steps=(build stage package feed)
[[ "$channel" == stable || "$channel" == beta ]] || { echo "error: --channel is stable or beta" >&2; exit 2; }

project_value() {
  sed -n "s/^ *$1: *//p" "$ROOT_DIR/project.yml" | head -1 | tr -d '"'
}
version="${version:-$(project_value MARKETING_VERSION)}"
build="${build:-$(project_value CURRENT_PROJECT_VERSION)}"

# The checkout's files the build reads, as script/gpui_shell.sh syncs them, and this script's own.
SYNC_PATHS=(Desktop ThirdParty/gpui Core Sources/Shared Sources/Browser/ChromeEngine/BrowserChromeEngine.h
  Support/ChatAgent/extensions/openarc-chat.ts
  Sources/Browser/LadybirdEngine/BrowserLadybirdEngine.h
  Sources/Browser/Resources/OpenArcPageTools.js Sources/Browser/Resources/en.lproj/Localizable.strings
  Sources/BrowseriOS/Resources/Reader/Readability.js Sources/BrowseriOS/Resources/Reader/Readability-readerable.js
  Sources/Browser/Resources/filter-list-easylist.txt Sources/Browser/Resources/filter-list-easyprivacy.txt
  Sources/Browser/Resources/filter-list-easylist-cookie.txt Sources/Browser/Resources/Credits.html
  Sources/Browser/Assets.xcassets/AppIcon.appiconset project.yml LICENSE script/release_linux.sh script/release_linux)

if [[ "$(uname)" == Darwin ]]; then
  host="${OPENARC_DESKTOP_HOST:-wsl}"
  remote_root="${OPENARC_RELEASE_ROOT:-openarc-release}"
  # Notes and a key file are the Mac's: they go along.
  extra=()
  ssh "$host" "mkdir -p $remote_root/src $remote_root/input"
  if [[ -n "$notes" ]]; then
    scp -q "$notes" "$host:$remote_root/input/notes.md"
    extra+=(--notes "\$HOME/$remote_root/input/notes.md")
  fi
  if [[ -n "$key_file" ]]; then
    scp -q "$key_file" "$host:$remote_root/input/update-key"
    ssh "$host" "chmod 600 $remote_root/input/update-key"
    extra+=(--key-file "\$HOME/$remote_root/input/update-key")
  fi
  (cd "$ROOT_DIR" && rsync -az --delete --exclude target --exclude .git --exclude __pycache__ -R \
    "${SYNC_PATHS[@]}" "$host:$remote_root/src/")
  ssh "$host" "cd $remote_root/src && OPENARC_RELEASE_ROOT=\$HOME/$remote_root script/release_linux.sh \
    ${steps[*]} ${forwarded[*]:-} ${extra[*]:-}"
  if [[ -n "$publish" ]]; then
    out="$ROOT_DIR/.build/releases/linux/$version-$build"
    mkdir -p "$out"
    rsync -a "$host:$remote_root/out/$version-$build/" "$out/"
    # The feed is uploaded last, once everything it points to is there.
    gh release upload "$publish" --repo levochkaa/OpenArc --clobber \
      $(find "$out" -maxdepth 1 -type f ! -name desktop-linux.json | sort)
    gh release upload "$publish" --repo levochkaa/OpenArc --clobber "$out/desktop-linux.json"
  fi
  exit 0
fi

# ---- On the Linux build host ----
[[ -z "$publish" ]] || { echo "error: --publish runs from the Mac" >&2; exit 2; }
export PATH="$HOME/.cargo/bin:$PATH"
RELEASE_ROOT="${OPENARC_RELEASE_ROOT:-$HOME/openarc-release}"
SRC="$ROOT_DIR"
# Cargo's target folder is script/gpui_shell.sh's, so the release profile's builds share its space and dependencies.
TARGET="${OPENARC_RELEASE_TARGET_DIR:-$HOME/openarc-desktop/src/Desktop/target}"
STAGE="$RELEASE_ROOT/stage"
APP="$STAGE/openarc"
TOOLS="$RELEASE_ROOT/tools"
OUT="$RELEASE_ROOT/out/$version-$build"
ASSETS="$SRC/script/release_linux"
CEF_DIR="${OPENARC_CEF_DIR:-$HOME/cef-linux/artifacts/dist}"
CHROME_DIR="${OPENARC_CHROME_ENGINE_DIR:-$HOME/chrome-engine-linux/artifacts/dist}"
LADYBIRD_DIR="${OPENARC_LADYBIRD_DIR:-$HOME/ladybird-linux/dist}"
# AppImage's runtime (the 20251108 release of AppImage/type2-runtime) and nfpm, pinned.
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
RUNTIME_SHA256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"
NFPM_URL="https://github.com/goreleaser/nfpm/releases/download/v2.49.1/nfpm_2.49.1_Linux_x86_64.tar.gz"
NFPM_SHA256="381db5efc5b65219f14b91aae0493577191ac399d1108abd5d1387a6ff900dd6"
# The packages' version: dpkg and rpm compare it, so the build number goes last.
package_version="$version.$build"
# "Linux" in place of an edition title keeps the release index from counting it among the Mac editions.
appimage_name="OpenArc-Linux-$version-$build-x86_64.AppImage"
update_information="zsync|https://api.openarc.su/v1/desktop/linux/$channel/OpenArc-x86_64.AppImage.zsync"

log() { printf '\n== %s\n' "$*"; }

fetch_tool() {
  local name="$1" url="$2" sha="$3"
  mkdir -p "$TOOLS"
  [[ -f "$TOOLS/$name.download" ]] && echo "$sha  $TOOLS/$name.download" | sha256sum -c --quiet - 2>/dev/null && return
  curl -fsSLo "$TOOLS/$name.download" "$url"
  echo "$sha  $TOOLS/$name.download" | sha256sum -c --quiet - ||
    { echo "error: $url changed; check it and update its hash in $0" >&2; exit 1; }
}

tools() {
  fetch_tool runtime "$RUNTIME_URL" "$RUNTIME_SHA256"
  fetch_tool nfpm "$NFPM_URL" "$NFPM_SHA256"
  [[ -x "$TOOLS/nfpm" ]] || tar -xzf "$TOOLS/nfpm.download" -C "$TOOLS" nfpm
  # zsyncmake from Ubuntu's zsync package, unpacked without installing it.
  if [[ ! -x "$TOOLS/zsyncmake" ]] && ! command -v zsyncmake >/dev/null; then
    (cd "$TOOLS" && apt-get download zsync >/dev/null && dpkg-deb -x zsync_*.deb zsync && cp zsync/usr/bin/zsyncmake . &&
      rm -rf zsync zsync_*.deb)
  fi
}

do_build() {
  log "build $version ($build)"
  [[ -f "$CEF_DIR/Release/libcef.so" ]] || { echo "error: no CEF distribution in $CEF_DIR" >&2; exit 1; }
  cd "$SRC/Desktop"
  export OPENARC_CEF_DIR="$CEF_DIR" OPENARC_MARKETING_VERSION="$version" OPENARC_BUILD_NUMBER="$build"
  export OPENARC_UPDATE_PUBLIC_KEY="$public_key"
  # No debug information: the stage strips it anyway, and the target folder stays small.
  export CARGO_PROFILE_RELEASE_DEBUG=0
  nice cargo build --release --locked -p openarc-desktop --bin openarc --target-dir "$TARGET"
  if [[ "$with_chrome" == 1 ]]; then
    [[ -x "$CHROME_DIR/chrome" ]] || { echo "error: no Chrome engine in $CHROME_DIR (--without-chrome-engine)" >&2; exit 1; }
    nice cargo build --release --locked -p openarc-desktop --lib --no-default-features --target-dir "$TARGET/chrome-shell"
  fi
}

do_stage() {
  log "stage $APP"
  rm -rf "$STAGE"
  mkdir -p "$APP"
  # The shell and CEF's files beside it; the executable finds libcef.so through its $ORIGIN run path. CEF runs
  # unsandboxed on Linux (openarc_cef_linux.cc), so its chrome-sandbox stays out.
  install -m 755 "$TARGET/release/openarc" "$APP/openarc"
  cp -a "$CEF_DIR"/Release/*.so* "$CEF_DIR"/Release/*.bin "$CEF_DIR"/Release/*.json "$APP/"
  cp -a "$CEF_DIR"/Resources/* "$APP/"
  cp "$SRC"/Sources/Browser/Resources/filter-list-*.txt "$SRC/Sources/Browser/Resources/Credits.html" "$APP/"
  if [[ "$with_chrome" == 1 ]]; then
    mkdir -p "$APP/chrome-engine"
    cp -a "$CHROME_DIR"/. "$APP/chrome-engine/"
    install -m 755 "$TARGET/chrome-shell/release/libopenarc_desktop.so" "$APP/chrome-engine/libopenarc_chrome_shell.so"
    # The blocker's lists and the credits, beside the program that loads the shell there.
    cp "$SRC"/Sources/Browser/Resources/filter-list-*.txt "$SRC/Sources/Browser/Resources/Credits.html" \
      "$APP/chrome-engine/"
  fi
  if [[ "$with_ladybird" == 1 ]]; then
    [[ -x "$LADYBIRD_DIR/bin/openarc-ladybird" ]] || { echo "error: no Ladybird in $LADYBIRD_DIR (--without-ladybird)" >&2; exit 1; }
    mkdir -p "$APP/ladybird"
    cp -a "$LADYBIRD_DIR"/. "$APP/ladybird/"
  fi
  # Debug information and symbol tables are not shipped.
  find "$APP" -type f \( -name '*.so' -o -name '*.so.*' -o -perm -u+x \) -print0 |
    while IFS= read -r -d '' file; do
      if [[ "$(head -c4 "$file" | od -An -c | tr -d ' ')" == 177ELF ]]; then
        chmod u+w "$file"
        strip --strip-unneeded "$file" 2>/dev/null || true
      fi
    done
  # Icons in the sizes desktops look for, the desktop file, the AppArmor profile Ubuntu 23.10+ needs for Chrome's
  # sandbox, and what kind of install this is (the updater reads it).
  local icons="$SRC/Sources/Browser/Assets.xcassets/AppIcon.appiconset"
  for size in 16 32 48 64 128 256 512; do
    mkdir -p "$APP/share/icons/hicolor/${size}x${size}/apps"
    if [[ -f "$icons/icon_$size.png" ]]; then
      cp "$icons/icon_$size.png" "$APP/share/icons/hicolor/${size}x${size}/apps/openarc.png"
    else
      convert "$icons/icon_1024.png" -resize "${size}x${size}" "$APP/share/icons/hicolor/${size}x${size}/apps/openarc.png"
    fi
  done
  mkdir -p "$APP/share/applications" "$APP/share/metainfo"
  sed "s/@VERSION@/$version/" "$ASSETS/openarc.desktop" > "$APP/share/applications/openarc.desktop"
  sed -e "s/@VERSION@/$version/" -e "s/@DATE@/$(date -u +%Y-%m-%d)/" "$ASSETS/openarc.metainfo.xml" \
    > "$APP/share/metainfo/su.openarc.OpenArc.metainfo.xml"
  cp "$SRC/LICENSE" "$APP/LICENSE"
  printf '%s\n%s\n' "$version" "$build" > "$APP/version"
  # Chromium's version, which About names (the Mac reads it from its framework).
  sed -n 's/^#define CHROME_VERSION_\(MAJOR\|MINOR\|BUILD\|PATCH\) //p' "$CEF_DIR/include/cef_version.h" | paste -sd. \
    > "$APP/chromium-version"
  # Packages take the files' modes as they are: nothing writable but by the owner.
  chmod -R go-w "$APP"
  du -sh "$APP"
}

do_package() {
  tools
  mkdir -p "$OUT"
  local format
  for format in ${formats//,/ }; do
    case "$format" in
      appimage) package_appimage ;;
      deb | rpm) package_nfpm "$format" ;;
      *) echo "error: unknown format $format" >&2; exit 2 ;;
    esac
  done
  # Named for Linux: the release holds other platforms' files beside these.
  local sums="OpenArc-Linux-$version-$build-SHA256SUMS"
  (cd "$OUT" && sha256sum $(ls | grep -vE -e '-SHA256SUMS$' -e '^desktop-linux\.json$') > "$sums")
  ls -la "$OUT"
}

package_appimage() {
  log "AppImage"
  local appdir="$RELEASE_ROOT/appdir"
  rm -rf "$appdir"
  mkdir -p "$appdir"
  # Hard links: the AppDir costs no space beside the stage.
  cp -al "$APP"/. "$appdir/"
  # Inside an AppImage nothing can be setuid (its mount is nosuid): the Chrome engine's sandbox takes user
  # namespaces, and AppRun says when they are not allowed.
  rm -f "$appdir/chrome-engine/chrome-sandbox"
  echo appimage > "$appdir/install-kind"
  install -m 755 "$ASSETS/AppRun" "$appdir/AppRun"
  cp "$APP/share/applications/openarc.desktop" "$appdir/openarc.desktop"
  cp "$APP/share/icons/hicolor/256x256/apps/openarc.png" "$appdir/openarc.png"
  ln -sf openarc.png "$appdir/.DirIcon"
  python3 -I "$ASSETS/pack_appimage.py" --runtime "$TOOLS/runtime.download" --appdir "$appdir" \
    --update-information "$update_information" --output "$OUT/$appimage_name"
  local zsyncmake="$TOOLS/zsyncmake"
  [[ -x "$zsyncmake" ]] || zsyncmake="$(command -v zsyncmake)"
  # The .zsync names the AppImage relative to itself, so both are served from one folder.
  (cd "$OUT" && "$zsyncmake" -u "$appimage_name" -o "$appimage_name.zsync" "$appimage_name" >/dev/null)
  rm -rf "$appdir"
}

package_nfpm() {
  local format="$1"
  log "$format"
  local root="$RELEASE_ROOT/pkgroot"
  rm -rf "$root"
  mkdir -p "$root"
  cp -al "$APP" "$root/openarc"
  echo "$format" > "$root/openarc/install-kind"
  # The sandbox helper goes in on its own, setuid root (nfpm_config.py).
  [[ ! -f "$root/openarc/chrome-engine/chrome-sandbox" ]] || mv "$root/openarc/chrome-engine/chrome-sandbox" "$root/"
  local depends
  depends="$(python3 -I "$ASSETS/depends.py" --format "$format" "$root/openarc")"
  local config="$RELEASE_ROOT/nfpm-$format.yaml"
  python3 -I "$ASSETS/nfpm_config.py" --root "$root" --version "$package_version" --assets "$ASSETS" \
    --depends "$depends" --format "$format" > "$config"
  "$TOOLS/nfpm" package --config "$config" --packager "$format" --target "$OUT/" >/dev/null
  rm -rf "$root"
}

do_feed() {
  log "feed"
  local tool="$TARGET/release/openarc-update-tool"
  (cd "$SRC/Desktop" && nice cargo build --release --locked -p openarc-update --bin openarc-update-tool \
    --target-dir "$TARGET")
  # The release key: Sparkle's EdDSA key (`generate_keys -x FILE` exports it), whose public half is in project.yml.
  local key_arguments=()
  if [[ -n "$key_file" ]]; then
    key_arguments=(--key-file "$key_file")
  elif [[ -n "${OPENARC_UPDATE_KEY_FILE:-}" ]]; then
    key_arguments=(--key-file "$OPENARC_UPDATE_KEY_FILE")
  elif [[ -z "${OPENARC_UPDATE_PRIVATE_KEY:-}" ]]; then
    echo "error: --key-file, OPENARC_UPDATE_KEY_FILE or OPENARC_UPDATE_PRIVATE_KEY gives the signing key" >&2
    exit 1
  fi
  local assets=() file
  for file in "$OUT"/*.AppImage "$OUT"/*.deb "$OUT"/*.rpm; do
    [[ -f "$file" ]] || continue
    local kind="${file##*.}"
    kind="$(tr '[:upper:]' '[:lower:]' <<<"$kind")"
    assets+=(--asset "$kind:x86_64:$file:$download_base/$(basename "$file")")
  done
  local notes_arguments=()
  [[ -z "$notes" ]] || notes_arguments=(--notes "$notes")
  "$tool" feed --os linux --version "$version" --build "$build" ${key_arguments[@]+"${key_arguments[@]}"} \
    --page "https://openarc.su/download" ${notes_arguments[@]+"${notes_arguments[@]}"} "${assets[@]}" \
    > "$OUT/desktop-linux.json"
  echo "$OUT/desktop-linux.json"
}

for step in "${steps[@]}"; do
  case "$step" in
    build) do_build ;;
    stage) do_stage ;;
    package) do_package ;;
    feed) do_feed ;;
  esac
done
