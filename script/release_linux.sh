#!/usr/bin/env bash
# Builds OpenArc for Linux as shipped (docs/releasing.md, "Linux"): the GPUI shell with its engines, each edition packed
# as an AppImage (with its update information and .zsync), a .deb and an .rpm, plus the update
# feed `desktop-linux.json` and the apt and dnf repositories' signed metadata. On a Mac it copies the checkout's files
# to the Linux build host and runs there.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

usage() {
  cat <<'EOF'
Usage: script/release_linux.sh [STEP ...] [options]

Steps (default: build, stage, package and feed, plus repo with --publish; in this order):
  build      Build the program and the shell's library the Chrome engine loads (release profile).
  stage      Lay out the app in stage/openarc: the program, the Chrome engine with the shell's library, Ladybird,
             icons, the desktop file, stripped.
  package    Pack each edition of the staged app as an AppImage (+ .zsync), a .deb and an .rpm.
  feed       Sign the packages and write desktop-linux.json, the update feed (openarc-update-tool).
  repo       Write the apt and dnf repositories' metadata for the .deb and .rpm, sign it with the repository key
             (script/release_linux/openarc-packages.asc; its secret half in ~/.config/openarc-release/gnupg on the
             build host), and upload it to the server, which sends the packages on to the release's assets.

Options:
  --channel stable|beta      The channel the AppImage's update information follows (stable).
  --version VERSION          Override MARKETING_VERSION from project.yml (test builds).
  --build NUMBER             Override CURRENT_PROJECT_VERSION from project.yml (test builds).
  --editions LIST            Editions to make, comma-separated (all): chrome, the default one, holds the Chrome engine;
                             full Ladybird too; ladybird Ladybird alone; webkit WebKitGTK alone.
  --formats LIST             Packages to make, comma-separated: appimage,deb,rpm (all).
  --notes FILE               Release notes (Markdown) for the feed.
  --download-base URL        Where the feed's assets are downloaded from (https://api.openarcbrowser.app/downloads).
  --key-file FILE            The update signing key's file (openarc-update-tool keygen); a test build's own key.
  --public-key KEY           The key updates are checked with, for a test build signed with its own key
                             (default: OPENARC_SPARKLE_PUBLIC_KEY in project.yml).
  --publish TAG              Upload the packages and the feed to the GitHub release TAG of levochkaa/OpenArc (from
                             the Mac, with gh), then the repositories' metadata. Nothing goes to GitHub without it.
  --repo-suites LIST         The repositories' channels to write, comma-separated (stable,beta for a stable release,
                             beta for a beta one; another name for a test).
  --no-upload                Keep the repositories' metadata in the output.

Environment: OPENARC_DESKTOP_HOST (wsl) is the build host; OPENARC_RELEASE_ROOT (~/openarc-release on the host)
holds its own sources, Cargo target, stage and output, apart from script/gpui_shell.sh's ~/openarc-desktop.
OPENARC_REPO_HOST is the server's SSH destination for the repositories (OPENARC_REPO_SSH_KEY its key, if any;
OPENARC_REPO_PATH the folder Caddy serves as /linux, /var/www/openarc-packages); OPENARC_REPO_GNUPGHOME holds the
repository key on the build host; OPENARC_REPO_EMPTY=1 lets repo write repositories without packages.
Output: $OPENARC_RELEASE_ROOT/out/<version>-<build>/, the repositories in its repo/.
EOF
}

steps=()
channel="stable"
version=""
build=""
editions="chrome,full,ladybird,webkit"
formats="appimage,deb,rpm"
notes=""
download_base="https://api.openarcbrowser.app/downloads"
key_file=""
public_key=""
publish=""
repo_suites=""
upload=1
forwarded=()
while [[ $# -gt 0 ]]; do
  value="${2:-}"
  case "$1" in
    build | stage | package | feed | repo) steps+=("$1") ;;
    all) steps+=(build stage package feed) ;;
    --editions) editions="$value" ;;
    --channel) channel="$value" ;;
    --version) version="$value" ;;
    --build) build="$value" ;;
    --formats) formats="$value" ;;
    --notes) notes="$value" ;;
    --download-base) download_base="$value" ;;
    --key-file) key_file="$value" ;;
    --public-key) public_key="$value" ;;
    --publish) publish="$value" ;;
    --repo-suites) repo_suites="$value" ;;
    --no-upload) upload=0 ;;
    -h | --help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
  case "$1" in
    # The steps go to the build host on their own; the Mac sends the notes and the key itself, publishes and uploads.
    build | stage | package | feed | repo | all | --no-upload) ;;
    --notes | --key-file | --publish) shift ;;
    --channel | --version | --build | --editions | --formats | --download-base | --public-key | --repo-suites)
      forwarded+=("$1" "$value"); shift ;;
    *) forwarded+=("$1") ;;
  esac
  shift
done
if [[ ${#steps[@]} -eq 0 ]]; then
  steps=(build stage package feed)
  [[ -z "$publish" ]] || steps+=(repo)
fi
[[ "$channel" == stable || "$channel" == beta ]] || { echo "error: --channel is stable or beta" >&2; exit 2; }
# A stable release is also the newest build in the beta channel.
[[ -n "$repo_suites" ]] || { [[ "$channel" == stable ]] && repo_suites="stable,beta" || repo_suites="beta"; }
[[ "$repo_suites" =~ ^[a-z]+(,[a-z]+)*$ ]] || { echo "error: --repo-suites takes lowercase names" >&2; exit 2; }
has_step() { [[ " ${steps[*]} " == *" $1 "* ]]; }
[[ "$editions" =~ ^(chrome|full|ladybird|webkit)(,(chrome|full|ladybird|webkit))*$ ]] ||
  { echo "error: --editions takes chrome, full, ladybird and webkit" >&2; exit 2; }
has_edition() { [[ ",$editions," == *",$1,"* ]]; }
with_chrome=0 with_ladybird=0
if has_edition chrome || has_edition full; then with_chrome=1; fi
if has_edition ladybird || has_edition full; then with_ladybird=1; fi

# The repositories' metadata, to the folder the server serves as https://api.openarcbrowser.app/linux. Each channel's folder is
# replaced whole, the files moved into place together at the end; the others stay as they are.
upload_repo() {
  local repo="$1"
  local host="${OPENARC_REPO_HOST:-}" path="${OPENARC_REPO_PATH:-/var/www/openarc-packages}"
  [[ -n "$host" ]] || { echo "error: OPENARC_REPO_HOST is the server's SSH destination (or --no-upload)" >&2; exit 1; }
  local ssh_command="ssh"
  [[ -z "${OPENARC_REPO_SSH_KEY:-}" ]] || ssh_command="ssh -i ${OPENARC_REPO_SSH_KEY}"
  local sync=(rsync -rlt --chmod=D755,F644 --delete-delay --delay-updates -e "$ssh_command")
  $ssh_command "$host" "mkdir -p '$path/apt/dists' '$path/rpm'"
  local dir
  for dir in "$repo"/apt/dists/* "$repo"/rpm/*; do
    [[ -d "$dir" ]] || continue
    "${sync[@]}" "$dir/" "$host:$path/${dir#"$repo"/}/"
  done
  "${sync[@]}" "$repo/openarc.asc" "$host:$path/openarc.asc"
  echo "uploaded the repositories ($repo_suites) to $host:$path"
}

project_value() {
  sed -n "s/^ *$1: *//p" "$ROOT_DIR/project.yml" | head -1 | tr -d '"'
}
version="${version:-$(project_value MARKETING_VERSION)}"
build="${build:-$(project_value CURRENT_PROJECT_VERSION)}"

# The checkout's files the build reads, as script/gpui_shell.sh syncs them, and this script's own.
SYNC_PATHS=(Desktop ThirdParty/gpui Core Sources/Shared Sources/Browser/ChromeEngine/BrowserChromeEngine.h
  Support/ChatAgent/extensions/openarc-chat.ts
  Sources/Browser/LadybirdEngine/BrowserLadybirdEngine.h
  Sources/Browser/Resources
  Sources/BrowseriOS/Resources/Reader/Readability.js Sources/BrowseriOS/Resources/Reader/Readability-readerable.js
  Sources/Browser/Assets.xcassets/AppIcon.appiconset project.yml LICENSE Chromium/VERSION script/release_linux.sh
  script/release_linux)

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
  # The build host signs the repositories' metadata; the Mac uploads it, after the packages it points to.
  ssh "$host" "cd $remote_root/src && OPENARC_RELEASE_ROOT=\$HOME/$remote_root OPENARC_REPO_EMPTY=${OPENARC_REPO_EMPTY:-} \
    script/release_linux.sh \
    ${steps[*]} ${forwarded[*]:-} ${extra[*]:-} --no-upload"
  if [[ -n "$publish" ]]; then
    out="$ROOT_DIR/.build/releases/linux/$version-$build"
    mkdir -p "$out"
    rsync -a "$host:$remote_root/out/$version-$build/" "$out/"
    # The feed is uploaded last, once everything it points to is there.
    gh release upload "$publish" --repo levochkaa/OpenArc --clobber \
      $(find "$out" -maxdepth 1 -type f ! -name desktop-linux.json | sort)
    gh release upload "$publish" --repo levochkaa/OpenArc --clobber "$out/desktop-linux.json"
  fi
  if has_step repo && [[ "$upload" == 1 ]]; then
    out="$ROOT_DIR/.build/releases/linux/$version-$build"
    mkdir -p "$out/repo"
    rsync -a --delete "$host:$remote_root/out/$version-$build/repo/" "$out/repo/"
    upload_repo "$out/repo"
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
CHROME_DIR="${OPENARC_CHROME_ENGINE_DIR:-$HOME/chrome-engine-linux/artifacts/dist}"
LADYBIRD_DIR="${OPENARC_LADYBIRD_DIR:-$HOME/ladybird-linux/dist}"
# AppImage's runtime (the 20251108 release of AppImage/type2-runtime) and nfpm, pinned.
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
RUNTIME_SHA256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"
NFPM_URL="https://github.com/goreleaser/nfpm/releases/download/v2.49.1/nfpm_2.49.1_Linux_x86_64.tar.gz"
NFPM_SHA256="381db5efc5b65219f14b91aae0493577191ac399d1108abd5d1387a6ff900dd6"
# The packages' version: dpkg and rpm compare it, so the build number goes last.
package_version="$version.$build"
# An edition's name in its files and its package's (`openarc-full`; the default edition's is `openarc`): the system's
# web view goes by its own name.
edition_title() {
  case "$1" in
    chrome) echo Chrome ;;
    full) echo Full ;;
    ladybird) echo Ladybird ;;
    webkit) echo WebKitGTK ;;
  esac
}
edition_package() {
  [[ "$1" == chrome ]] && echo openarc || echo "openarc-$(edition_title "$1" | tr '[:upper:]' '[:lower:]')"
}
# "Linux" before the edition keeps the release index from counting it among the Mac editions.
appimage_name() { echo "OpenArc-Linux-$(edition_title "$1")-$version-$build-x86_64.AppImage"; }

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
  if [[ "$with_chrome" == 1 ]]; then
    [[ -x "$CHROME_DIR/chrome" ]] || { echo "error: no Chrome engine in $CHROME_DIR (or --editions ladybird,webkit)" >&2; exit 1; }
  fi
  cd "$SRC/Desktop"
  export OPENARC_MARKETING_VERSION="$version" OPENARC_BUILD_NUMBER="$build"
  export OPENARC_UPDATE_PUBLIC_KEY="$public_key"
  # No debug information: the stage strips it anyway, and the target folder stays small.
  export CARGO_PROFILE_RELEASE_DEBUG=0
  # The program and the shell's library, which the Chrome engine loads.
  nice python3 linux_cargo.py build --release --locked -p openarc-desktop --target-dir "$TARGET"
  nice cargo build --release --locked --manifest-path ../Core/Cargo.toml -p openarc-plugin-host --target-dir "$TARGET"
}

do_stage() {
  log "stage $APP"
  rm -rf "$STAGE"
  mkdir -p "$APP"
  # The program, which starts the Chrome engine (or runs the shell on WebKitGTK without it), and the blocker's lists
  # and the credits beside it.
  install -m 755 "$TARGET/release/openarc" "$APP/openarc"
  install -m 755 "$TARGET/release/openarc-plugin-host" "$APP/openarc-plugin-host"
  cp "$SRC"/Sources/Browser/Resources/filter-list-*.txt "$SRC/Sources/Browser/Resources/Credits.html" "$APP/"
  if [[ "$with_chrome" == 1 ]]; then
    mkdir -p "$APP/chrome-engine"
    cp -a "$CHROME_DIR"/. "$APP/chrome-engine/"
    install -m 755 "$TARGET/release/libopenarc_desktop.so" "$APP/chrome-engine/libopenarc_chrome_shell.so"
    # The blocker's lists and the credits, beside the program that loads the shell there.
    cp "$SRC"/Sources/Browser/Resources/filter-list-*.txt "$SRC/Sources/Browser/Resources/Credits.html" \
      "$APP/chrome-engine/"
  fi
  if [[ "$with_ladybird" == 1 ]]; then
    [[ -x "$LADYBIRD_DIR/bin/openarc-ladybird" ]] || { echo "error: no Ladybird in $LADYBIRD_DIR (or --editions chrome,webkit)" >&2; exit 1; }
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
  # Chromium's version, which About names (the Mac reads it from its framework): the one the engine was built from,
  # else the checkout's pin.
  if [[ -f "$APP/chrome-engine/.chromium-version" ]]; then
    tr -d '[:space:]' < "$APP/chrome-engine/.chromium-version" > "$APP/chromium-version"
  else
    tr -d '[:space:]' < "$SRC/Chromium/VERSION" > "$APP/chromium-version"
  fi
  echo >> "$APP/chromium-version"
  # Packages take the files' modes as they are: anyone reads them, only the owner writes.
  chmod -R go+rX,go-w "$APP"
  du -sh "$APP"
}

do_package() {
  tools
  mkdir -p "$OUT"
  local format edition
  for edition in ${editions//,/ }; do
    for format in ${formats//,/ }; do
      case "$format" in
        appimage) package_appimage "$edition" ;;
        deb | rpm) package_nfpm "$format" "$edition" ;;
        *) echo "error: unknown format $format" >&2; exit 2 ;;
      esac
    done
  done
  # Named for Linux: the release holds other platforms' files beside these.
  local sums="OpenArc-Linux-$version-$build-SHA256SUMS"
  (cd "$OUT" && find . -maxdepth 1 -type f ! -name '*-SHA256SUMS' ! -name desktop-linux.json -printf '%P\n' |
    sort | xargs sha256sum > "$sums")
  ls -la "$OUT"
}

# An edition of the staged app in $2: without the engines it leaves out, which is how the app knows its edition
# (Desktop/openarc-update/src/edition.rs). Hard links: the copy costs no space beside the stage.
lay_out_edition() {
  local edition="$1" folder="$2"
  cp -al "$APP" "$folder"
  case "$edition" in
    chrome) rm -rf "$folder/ladybird" ;;
    ladybird) rm -rf "$folder/chrome-engine" ;;
    webkit) rm -rf "$folder/ladybird" "$folder/chrome-engine" ;;
  esac
}

package_appimage() {
  local edition="$1" name update_information
  name="$(appimage_name "$edition")"
  update_information="zsync|https://api.openarcbrowser.app/v1/desktop/linux/$channel/OpenArc-$(edition_title "$edition")-x86_64.AppImage.zsync"
  log "$name"
  local appdir="$RELEASE_ROOT/appdir"
  rm -rf "$appdir"
  lay_out_edition "$edition" "$appdir"
  # Inside an AppImage nothing can be setuid (its mount is nosuid): the Chrome engine's sandbox takes user
  # namespaces, and AppRun says when they are not allowed.
  rm -f "$appdir/chrome-engine/chrome-sandbox"
  echo appimage > "$appdir/install-kind"
  install -m 755 "$ASSETS/AppRun" "$appdir/AppRun"
  cp "$APP/share/applications/openarc.desktop" "$appdir/openarc.desktop"
  cp "$APP/share/icons/hicolor/256x256/apps/openarc.png" "$appdir/openarc.png"
  ln -sf openarc.png "$appdir/.DirIcon"
  python3 -I "$ASSETS/pack_appimage.py" --runtime "$TOOLS/runtime.download" --appdir "$appdir" \
    --update-information "$update_information" --output "$OUT/$name"
  local zsyncmake="$TOOLS/zsyncmake"
  [[ -x "$zsyncmake" ]] || zsyncmake="$(command -v zsyncmake)"
  # The .zsync names the AppImage relative to itself, so both are served from one folder.
  (cd "$OUT" && "$zsyncmake" -u "$name" -o "$name.zsync" "$name" >/dev/null)
  rm -rf "$appdir"
}

package_nfpm() {
  local format="$1" edition="$2"
  log "$(edition_package "$edition") ($format)"
  local root="$RELEASE_ROOT/pkgroot"
  rm -rf "$root"
  mkdir -p "$root"
  lay_out_edition "$edition" "$root/openarc"
  echo "$format" > "$root/openarc/install-kind"
  # The sandbox helper goes in on its own, setuid root (nfpm_config.py).
  [[ ! -f "$root/openarc/chrome-engine/chrome-sandbox" ]] || mv "$root/openarc/chrome-engine/chrome-sandbox" "$root/"
  local depends
  depends="$(python3 -I "$ASSETS/depends.py" --format "$format" "$root/openarc")"
  # The repository's key: apt takes a binary keyring, dnf the armored key.
  if [[ "$format" == deb ]]; then
    gpg --batch --yes --dearmor -o "$root/repository-key" "$ASSETS/openarc-packages.asc"
  else
    cp "$ASSETS/openarc-packages.asc" "$root/repository-key"
  fi
  local config="$RELEASE_ROOT/nfpm-$format.yaml"
  python3 -I "$ASSETS/nfpm_config.py" --root "$root" --version "$package_version" --assets "$ASSETS" \
    --depends "$depends" --format "$format" --name "$(edition_package "$edition")" --repository-key "$root/repository-key" > "$config"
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
  # Apps from before editions read no edition and install the first AppImage: the one with every engine they came with.
  local assets=() file edition package
  for edition in full chrome ladybird webkit; do
    package="$(edition_package "$edition")"
    for file in "$OUT/$(appimage_name "$edition")" "$OUT/${package}_"*.deb "$OUT/$package-"[0-9]*.rpm; do
      [[ -f "$file" ]] || continue
      local kind="${file##*.}"
      kind="$(tr '[:upper:]' '[:lower:]' <<<"$kind")"
      assets+=(--asset "$kind/$edition:x86_64:$file:$download_base/$(basename "$file")")
    done
  done
  local notes_arguments=()
  [[ -z "$notes" ]] || notes_arguments=(--notes "$notes")
  "$tool" feed --os linux --version "$version" --build "$build" ${key_arguments[@]+"${key_arguments[@]}"} \
    --page "https://openarcbrowser.app/download" ${notes_arguments[@]+"${notes_arguments[@]}"} "${assets[@]}" \
    > "$OUT/desktop-linux.json"
  echo "$OUT/desktop-linux.json"
}

# The repositories hold the release's .deb and .rpm, one channel per folder: `apt/dists/<channel>` with InRelease,
# Release and Packages, and `rpm/<channel>/repodata` with repomd.xml.asc. Only the metadata goes to the server; it names
# the packages `apt/pool/<file>` and `rpm/<channel>/packages/<file>`, which Caddy redirects to /downloads/<file>.
do_repo() {
  log "repo ($repo_suites)"
  local gnupg="${OPENARC_REPO_GNUPGHOME:-$HOME/.config/openarc-release/gnupg}"
  local key="$ASSETS/openarc-packages.asc" fingerprint
  fingerprint="$(gpg --homedir "$gnupg" --batch --with-colons --show-keys "$key" | awk -F: '$1 == "fpr" { print $10; exit }')"
  gpg --homedir "$gnupg" --batch --list-secret-keys "$fingerprint" >/dev/null 2>&1 ||
    { echo "error: no secret key for $fingerprint (openarc-packages.asc) in $gnupg" >&2; exit 1; }
  sign() { gpg --homedir "$gnupg" --batch --yes --pinentry-mode loopback --passphrase "" -u "$fingerprint!" "$@"; }
  command -v apt-ftparchive >/dev/null || { echo "error: apt-ftparchive (apt-utils) writes the apt metadata" >&2; exit 1; }
  # createrepo_c from the host, else from Fedora's package in a container of its own.
  local createrepo=(createrepo_c)
  if ! command -v createrepo_c >/dev/null; then
    docker image inspect openarc-createrepo >/dev/null 2>&1 ||
      printf 'FROM fedora:latest\nRUN dnf -y install createrepo_c && dnf clean all\n' |
        docker build -q -t openarc-createrepo - >/dev/null
    createrepo=(docker run --rm --user "$(id -u):$(id -g)" -v "$OUT/repo:$OUT/repo" openarc-createrepo createrepo_c)
  fi
  # Empty repositories would take every update away from those who installed a package.
  if ! compgen -G "$OUT/*.deb" >/dev/null && ! compgen -G "$OUT/*.rpm" >/dev/null &&
    [[ "${OPENARC_REPO_EMPTY:-}" != 1 ]]; then
    echo "error: no .deb or .rpm in $OUT (OPENARC_REPO_EMPTY=1 writes empty repositories)" >&2
    exit 1
  fi
  local repo="$OUT/repo" work="$OUT/repo/.work"
  rm -rf "$repo"
  mkdir -p "$work/pool"
  cp "$key" "$repo/openarc.asc"
  local file suite
  for file in "$OUT"/*.deb; do [[ ! -f "$file" ]] || ln "$file" "$work/pool/"; done
  for suite in ${repo_suites//,/ }; do
    local dists="$repo/apt/dists/$suite"
    mkdir -p "$dists/main/binary-amd64"
    (cd "$work" && apt-ftparchive packages pool) > "$dists/main/binary-amd64/Packages"
    gzip -9nk "$dists/main/binary-amd64/Packages"
    xz -k "$dists/main/binary-amd64/Packages"
    (cd "$dists" && apt-ftparchive -o APT::FTPArchive::Release::Origin=OpenArc \
      -o APT::FTPArchive::Release::Label=OpenArc -o "APT::FTPArchive::Release::Suite=$suite" \
      -o "APT::FTPArchive::Release::Codename=$suite" -o APT::FTPArchive::Release::Architectures=amd64 \
      -o APT::FTPArchive::Release::Components=main -o APT::FTPArchive::Release::Description=OpenArc \
      release .) > "$work/Release"
    mv "$work/Release" "$dists/Release"
    sign --clearsign -o "$dists/InRelease" "$dists/Release"
    sign --armor --detach-sign -o "$dists/Release.gpg" "$dists/Release"

    local rpms="$repo/rpm/$suite"
    mkdir -p "$rpms/packages"
    for file in "$OUT"/*.rpm; do [[ ! -f "$file" ]] || ln "$file" "$rpms/packages/"; done
    # gzip, which dnf and zypper of every age read.
    "${createrepo[@]}" -q --no-database --general-compress-type gz "$rpms"
    rm -rf "$rpms/packages"
    sign --armor --detach-sign -o "$rpms/repodata/repomd.xml.asc" "$rpms/repodata/repomd.xml"
  done
  rm -rf "$work"
  find "$repo" -type f | sort
  if [[ "$upload" == 1 ]]; then
    upload_repo "$repo"
  fi
}

for step in "${steps[@]}"; do
  case "$step" in
    build) do_build ;;
    stage) do_stage ;;
    package) do_package ;;
    feed) do_feed ;;
    repo) do_repo ;;
  esac
done
