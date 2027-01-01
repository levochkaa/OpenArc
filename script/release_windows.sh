#!/usr/bin/env bash
# Builds OpenArc for Windows as a release: for x64 and arm64 (Windows on ARM), the optimized shell with that processor's
# engines and a per-user installer for each edition (script/windows/installer.nsi, NSIS on the Linux build host),
# Authenticode signatures when a certificate is given, the Microsoft Store's package (script/windows/msix.sh), and the
# update feed `desktop-windows.json` with every installer, signed with the release key (docs/releasing.md).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source "$ROOT_DIR/script/sparkle_tools.sh"
# shellcheck source=script/build_slot.sh
source "$ROOT_DIR/script/build_slot.sh"
if ! command -v cargo >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi

usage() {
  cat >&2 <<'EOF'
Usage: script/release_windows.sh [--version V] [--build N] [--notes FILE] [--out DIR] [--arch x64|arm64]...
         [--edition chrome|full|ladybird|webkit]... [--formats exe,msix] [--certum]
         [--upload TAG --repo OWNER/REPO]

  --version, --build  Default to MARKETING_VERSION and CURRENT_PROJECT_VERSION in project.yml.
  --notes FILE        Release notes (Markdown) for the feed.
  --out DIR           Where the installers and the feed go (default .build/releases/windows/<version>-<build>).
  --arch ARCH         Build only that processor's installer (repeatable); by default x64 and arm64, each with its
                      own Chrome engine (OPENARC_CHROME_ENGINE_TARGET=win and win-arm64). The feed lists what was built.
  --edition EDITION   Build only that edition's installers (repeatable): chrome, the default one, holds the Chrome
                      engine; full Ladybird too; ladybird Ladybird alone; webkit WebView2 alone. By default all four
                      for x64, and chrome and webkit for arm64, which has no Ladybird.
  --formats LIST      What to make: exe, the installers and their feed, and msix, the Microsoft Store's package of the
                      chrome edition, one bundle for the processors built (both). The package is not uploaded: it is
                      for Partner Center, and Windows installs it only once the Store has signed it.
  --base-url URL      The server the feed's downloads point at (default https://api.openarcbrowser.app).
  --certum            Require a Certum code signing certificate in SimplySign Desktop on the WSL host's Windows account.
  --app-id ID         Another app id and name (a test install beside a real one: its own folder, profile and
                      registry entries); --app-name NAME names it in Start and Installed apps.
  --upload TAG        Upload the installers and the feed to that release (script/release_files.py).

The release key signs the installer for the updater: SPARKLE_ED_KEY_FILE or SPARKLE_ED_PRIVATE_KEY, as for the Mac,
else the key Sparkle keeps in the keychain (account OPENARC_SPARKLE_KEY_ACCOUNT, default OpenArc). Test builds give
OPENARC_UPDATE_PUBLIC_KEY with a throwaway key's public half, which the build then trusts instead of project.yml's.

Authenticode (optional; unsigned builds otherwise): OPENARC_WINDOWS_SIGN_PKCS12 (a .pfx on this machine) with
OPENARC_WINDOWS_SIGN_PASSWORD, signed with osslsigncode on the build host; or OPENARC_WINDOWS_SIGN_COMMAND, run on the
build host for each file with the file's path as its last argument (a cloud or hardware key: jsign for Azure Trusted
Signing, osslsigncode with a PKCS#11 module). OPENARC_WINDOWS_TIMESTAMP_URL picks the timestamp server.
EOF
  exit 2
}

project_setting() {
  sed -nE "s/^[[:space:]]*$1:[[:space:]]*\"?([^\"]*)\"?[[:space:]]*$/\\1/p" "$ROOT_DIR/project.yml" | head -1
}

version="$(project_setting MARKETING_VERSION)"
build="$(project_setting CURRENT_PROJECT_VERSION)"
notes=""
out=""
base_url="https://api.openarcbrowser.app"
app_id="OpenArc"
app_name=""
upload_tag=""
repo="${GITHUB_RELEASE_REPOSITORY:-}"
certum=0
arches=()
editions=()
formats="exe,msix"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) version="${2:?}"; shift 2 ;;
    --build) build="${2:?}"; shift 2 ;;
    --notes) notes="${2:?}"; shift 2 ;;
    --out) out="${2:?}"; shift 2 ;;
    --arch)
      [[ "${2:-}" == x64 || "${2:-}" == arm64 ]] || { echo "error: --arch is x64 or arm64" >&2; exit 2; }
      arches+=("$2"); shift 2 ;;
    --edition)
      [[ "${2:-}" =~ ^(chrome|full|ladybird|webkit)$ ]] ||
        { echo "error: --edition is chrome, full, ladybird or webkit" >&2; exit 2; }
      editions+=("$2"); shift 2 ;;
    --formats)
      [[ "${2:-}" =~ ^(exe|msix|exe,msix|msix,exe)$ ]] || { echo "error: --formats takes exe and msix" >&2; exit 2; }
      formats="$2"; shift 2 ;;
    --base-url) base_url="${2:?}"; shift 2 ;;
    --certum) certum=1; shift ;;
    --app-id) app_id="${2:?}"; shift 2 ;;
    --app-name) app_name="${2:?}"; shift 2 ;;
    --upload) upload_tag="${2:?}"; shift 2 ;;
    --repo) repo="${2:?}"; shift 2 ;;
    -h | --help) usage ;;
    *) usage ;;
  esac
done
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "error: version '$version' is not X.Y.Z" >&2; exit 2; }
[[ "$build" =~ ^[0-9]+$ ]] || { echo "error: build '$build' is not a number" >&2; exit 2; }
[[ "$app_id" =~ ^[A-Za-z][A-Za-z0-9]*$ ]] || { echo "error: app id '$app_id' must be letters and digits" >&2; exit 2; }
[[ -n "$app_name" ]] || app_name="$app_id"
[[ -z "$notes" || -f "$notes" ]] || { echo "error: no notes file $notes" >&2; exit 2; }
[[ -z "$upload_tag" || -n "$repo" ]] || { echo "error: --upload needs --repo" >&2; exit 2; }
has_format() { [[ ",$formats," == *",$1,"* ]]; }
[[ -z "$upload_tag" ]] || has_format exe || { echo "error: --upload publishes the installers (--formats exe)" >&2; exit 2; }
[[ ${#arches[@]} -gt 0 ]] || arches=(x64 arm64)
[[ ${#editions[@]} -gt 0 ]] || editions=(chrome full ladybird webkit)
out="${out:-$ROOT_DIR/.build/releases/windows/$version-$build}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"

HOST="${OPENARC_DESKTOP_HOST:-wsl}"

certum_thumbprint=""
if (( certum )); then
  if [[ -n "${OPENARC_WINDOWS_SIGN_PKCS12:-}" || -n "${OPENARC_WINDOWS_SIGN_COMMAND:-}" ]]; then
    echo "error: --certum cannot be combined with another signer" >&2
    exit 2
  fi
  certum_thumbprint="$(ssh "$HOST" 'bash -s -- --check' < "$ROOT_DIR/script/windows/sign_certum.sh")"
  [[ "$certum_thumbprint" =~ ^[a-fA-F0-9]{40}$ ]] || { echo "error: invalid Certum thumbprint" >&2; exit 1; }
fi

echo "OpenArc for Windows $version ($build) as $app_id (${arches[*]}) → $out"

host_home="$(ssh "$HOST" 'printf %s "$HOME"')"

# 0. GPUI's Direct3D shaders: an optimized Windows build embeds them compiled, and fxc.exe runs only on Windows. They
# are compiled on a Windows machine with the Windows SDK (OPENARC_WINDOWS_HOST, default win) once per version of the
# shaders and kept on the build host, with the digest GPUI's build checks them against; GPUI_SHADERS_DIR (a folder
# there) gives them instead.
if [[ -z "${GPUI_SHADERS_DIR:-}" ]]; then
  shader="$ROOT_DIR/ThirdParty/gpui/gpui_renderer_d3d11/src/shaders.hlsl"
  # As gpui_renderer_d3d11/build.rs computes it: the source without carriage returns.
  digest="$(tr -d '\r' < "$shader" | shasum -a 256 | cut -d' ' -f1)"
  cached="openarc-desktop/tools/gpui-shaders/${digest:0:16}"
  if ! ssh "$HOST" "test -s \$HOME/$cached/shaders.sha256"; then
    windows="${OPENARC_WINDOWS_HOST:-win}"
    compiled="$(mktemp -d)"
    ssh "$windows" 'powershell -NoProfile -Command "Remove-Item -Recurse -Force -ErrorAction SilentlyContinue openarc-gpui-shaders; New-Item -ItemType Directory -Force openarc-gpui-shaders | Out-Null"'
    scp -q "$shader" "$ROOT_DIR/script/windows/gpui_shaders.ps1" "$windows:openarc-gpui-shaders/"
    ssh "$windows" 'powershell -NoProfile -ExecutionPolicy Bypass -File openarc-gpui-shaders\gpui_shaders.ps1 openarc-gpui-shaders\shaders.hlsl openarc-gpui-shaders\cso'
    scp -q "$windows:openarc-gpui-shaders/cso/*.cso" "$compiled/"
    ssh "$windows" 'powershell -NoProfile -Command "Remove-Item -Recurse -Force openarc-gpui-shaders"'
    [[ "$(find "$compiled" -name '*.cso' -size +0 | wc -l | tr -d ' ')" == 16 ]] ||
      { echo "error: expected 16 compiled shaders from $windows" >&2; exit 1; }
    printf '%s\n' "$digest" > "$compiled/shaders.sha256"
    ssh "$HOST" "rm -rf \$HOME/$cached && mkdir -p \$HOME/$cached"
    scp -q "$compiled"/*.cso "$compiled/shaders.sha256" "$HOST:$cached/"
    rm -rf "$compiled"
  fi
  export GPUI_SHADERS_DIR="$host_home/$cached"
fi

# An edition's name in its files: the system's web view goes by its own name.
edition_title() {
  case "$1" in
    chrome) echo Chrome ;;
    full) echo Full ;;
    ladybird) echo Ladybird ;;
    webkit) echo WebView2 ;;
  esac
}

# The asked editions this processor has, in the feed's order: apps from before editions read no edition and install
# the first installer for their processor, so the one with every engine they came with leads.
arch_editions() {
  local edition
  has_format exe || return 0
  for edition in full chrome ladybird webkit; do
    [[ " ${editions[*]} " == *" $edition "* ]] || continue
    [[ "$1" == x64 || "$edition" == chrome || "$edition" == webkit ]] || continue
    echo "$edition"
  done
}

# What packs on the build host beside the rest: an installer is one core's work for up to ten minutes. The output
# comes once all of them are done.
packing=()
packing_logs="$(mktemp -d)"
cleanup_key=""
clean_up() {
  [[ -z "$cleanup_key" ]] || rm -f "$cleanup_key"
  local pid
  for pid in ${packing[@]+"${packing[@]}"}; do kill "$pid" 2>/dev/null || true; done
  rm -rf "$packing_logs"
}
trap clean_up EXIT
start_packing() {
  local name="$1"
  shift
  "$@" > "$packing_logs/$name" 2>&1 &
  packing+=("$!")
}
wait_for_packing() {
  local pid failed=0
  for pid in ${packing[@]+"${packing[@]}"}; do wait "$pid" || failed=1; done
  packing=()
  find "$packing_logs" -type f -exec cat {} +
  [[ "$failed" == 0 ]] || { echo "error: an installer or package was not made" >&2; exit 1; }
}

# One processor's installers, x64 or arm64: steps 1 to 3, whose packing goes on beside the next processor's build.
build_installers() {
  local arch="$1" engine_target=win feed_arch=x86_64
  if [[ "$arch" == arm64 ]]; then
    engine_target=win-arm64
    feed_arch=aarch64
  fi
  local HOST_ROOT="openarc-desktop/release/windows/$app_id-$version-$build-$arch"
  local LAYOUT="\$HOME/$HOST_ROOT/$app_id"
  local sign_setup="" tools sign_script signer sign_line timestamp chromium edition setup_name edition_layout with_ladybird=0
  local arch_edition_list=()
  while read -r edition; do arch_edition_list+=("$edition"); done < <(arch_editions "$arch")
  [[ ${#arch_edition_list[@]} -gt 0 ]] || has_format msix || return 0
  echo "== $arch: ${arch_edition_list[*]:-} (${formats//,/, })"

  # 1. The optimized program, the Chrome engine with the shell's library, and Ladybird when an edition holds it, laid out
  #    on the build host.
  [[ ! " ${arch_edition_list[*]:-} " =~ \ (full|ladybird)\  ]] || with_ladybird=1
  OPENARC_WINDOWS_LADYBIRD="$with_ladybird" OPENARC_WINDOWS_ARCH="$arch" "$ROOT_DIR/script/gpui_shell.sh" windows-package "$host_home/$HOST_ROOT/$app_id"
  ssh "$HOST" "test -f $LAYOUT/chrome-engine/chrome.exe" ||
    { echo "error: no Chrome engine in the $arch layout (script/chrome_engine.sh with OPENARC_CHROME_ENGINE_TARGET=$engine_target)" >&2; exit 1; }
  # Without Ladybird its editions would be the others under a wrong name.
  if [[ "$with_ladybird" == 1 ]]; then
    ssh "$HOST" "test -f $LAYOUT/ladybird/bin/openarc-ladybird.exe" ||
      { echo "error: no Ladybird in the $arch layout (script/ladybird_windows.sh)" >&2; exit 1; }
  fi

  # The update feed names this processor. Check the launchers and their DLLs before signing the payload:
  # a stale engine from the other output tree has the same file names. NSIS itself runs as x64 on either CPU.
  ssh "$HOST" "python3 - verify $arch $LAYOUT" < "$ROOT_DIR/script/windows/runtime.py"

  # 2. Authenticode signatures on every program and library without one (Microsoft's redistributables keep theirs),
  # then the installer and its uninstaller as NSIS writes them.
  # The first signed build needs osslsigncode before visiting the layout, even with a custom signer: it checks
  # existing signatures. A host may already have NSIS alone. Prepare the tools before transferring any certificate.
  tools="\$HOME/openarc-desktop/tools/root/usr"
  local signing=0
  if [[ -n "${certum_thumbprint:-}" || -n "${OPENARC_WINDOWS_SIGN_PKCS12:-}" || -n "${OPENARC_WINDOWS_SIGN_COMMAND:-}" ]]; then
    signing=1
  fi
  ssh "$HOST" "set -e
    if [ ! -x $tools/bin/makensis ] || { [ $signing = 1 ] && [ ! -x $tools/bin/osslsigncode ]; }; then
      mkdir -p \$HOME/openarc-desktop/tools/debs && cd \$HOME/openarc-desktop/tools/debs
      apt-get download nsis nsis-common osslsigncode >/dev/null
      for deb in *.deb; do dpkg -x \"\$deb\" ../root; done
    fi
    test -x $tools/bin/makensis
    [ $signing = 0 ] || test -x $tools/bin/osslsigncode"
  if [[ "$signing" == 1 ]]; then
    timestamp="${OPENARC_WINDOWS_TIMESTAMP_URL:-http://timestamp.digicert.com}"
    sign_script="\$HOME/$HOST_ROOT/sign.sh"
    if [[ -n "${certum_thumbprint:-}" ]]; then
      scp -q "$ROOT_DIR/script/windows/sign_certum.sh" "$HOST:$HOST_ROOT/sign_certum.sh"
      # shellcheck disable=SC2016 # HOME and the filename are expanded on the build host.
      printf -v sign_line 'bash "$HOME/%s/sign_certum.sh" %s %q "$1"' "$HOST_ROOT" "$certum_thumbprint" "$timestamp"
    elif [[ -n "${OPENARC_WINDOWS_SIGN_PKCS12:-}" ]]; then
      [[ -n "${OPENARC_WINDOWS_SIGN_PASSWORD:-}" ]] || { echo "error: OPENARC_WINDOWS_SIGN_PASSWORD is not set" >&2; exit 2; }
      scp -q "$OPENARC_WINDOWS_SIGN_PKCS12" "$HOST:$HOST_ROOT/certificate.pfx"
      # The password goes to the host on standard input, never on a command line.
      printf '%s' "$OPENARC_WINDOWS_SIGN_PASSWORD" | ssh "$HOST" "umask 077; cat > \$HOME/$HOST_ROOT/certificate.pass"
      signer="$tools/bin/osslsigncode sign -pkcs12 \$HOME/$HOST_ROOT/certificate.pfx -readpass \$HOME/$HOST_ROOT/certificate.pass -h sha256 -n '$app_name' -i https://openarcbrowser.app -t $timestamp"
      sign_line="$signer -in \"\$1\" -out \"\$1.signed\" && mv \"\$1.signed\" \"\$1\""
    else
      sign_line="$OPENARC_WINDOWS_SIGN_COMMAND \"\$1\""
    fi
    ssh "$HOST" "cat > $sign_script <<'SIGN'
#!/usr/bin/env bash
set -euo pipefail
# One at a time: installers are packed side by side, and a hardware key takes one request.
exec 9> \"\${0%/*}/../sign.lock\"
flock 9
$sign_line
SIGN
chmod +x $sign_script"
    ssh "$HOST" "set -eo pipefail; cd $LAYOUT
      find . -type f \\( -iname '*.exe' -o -iname '*.dll' \\) -print0 | while IFS= read -r -d '' file; do
        $tools/bin/osslsigncode verify -in \"\$file\" </dev/null >/dev/null 2>&1 || $sign_script \"\$file\" </dev/null
      done"
    sign_setup="$sign_script"
  fi

  # About's version, Chromium version and icon read files beside the program, as on Linux (ui/about.rs): the Chromium
  # the engine was built from, else the checkout's pin.
  chromium="$(tr -d '[:space:]' < "$ROOT_DIR/Chromium/VERSION")"
  ssh "$HOST" "set -e; cd $LAYOUT; mkdir -p share/icons/hicolor/256x256/apps
    chromium='$chromium'
    [ ! -f chrome-engine/.chromium-version ] || chromium=\$(tr -d '[:space:]' < chrome-engine/.chromium-version)
    printf '%s\\n%s\\n' '$version' '$build' > version; printf '%s\\n' \"\$chromium\" > chromium-version"
  scp -q "$ROOT_DIR/Sources/Browser/Assets.xcassets/AppIcon.appiconset/icon_256.png" \
    "$HOST:$HOST_ROOT/$app_id/share/icons/hicolor/256x256/apps/openarc.png"

  # 3. An installer for each edition: the layout without the engines the edition leaves out, which is how the app
  # knows its edition (Desktop/openarc-update/src/edition.rs). installed-files.txt lists what the installer puts in
  # place, for the next version's installer and the uninstaller.
  scp -q "$ROOT_DIR/script/windows/installer.nsi" "$ROOT_DIR/script/windows/wizard.bmp" \
    "$ROOT_DIR/Desktop/openarc-desktop/windows/openarc.ico" \
    "$HOST:$HOST_ROOT/"
  for edition in ${arch_edition_list[@]+"${arch_edition_list[@]}"}; do
    setup_name="$app_id-Windows-$(edition_title "$edition")-$version-$build-$arch-setup.exe"
    edition_layout="\$HOME/$HOST_ROOT/$edition"
    ssh "$HOST" "set -e; cd \$HOME/$HOST_ROOT
      cp -al $LAYOUT $edition_layout
      case $edition in
        chrome) rm -rf $edition_layout/ladybird ;;
        ladybird) rm -rf $edition_layout/chrome-engine ;;
        webkit) rm -rf $edition_layout/ladybird $edition_layout/chrome-engine ;;
      esac
      cd $edition_layout
      { find . -mindepth 1 -type f | sed 's|^\\./|F |'; find . -mindepth 1 -type d | sort -r | sed 's|^\\./|D |'; } |
        sed 's|/|\\\\|g' > ../$edition-files.txt
      echo 'F installed-files.txt' >> ../$edition-files.txt
      mv ../$edition-files.txt installed-files.txt
      du -sh $edition_layout"
    start_packing "$arch-$edition" ssh "$HOST" "set -e; cd \$HOME/$HOST_ROOT
      NSISDIR=$tools/share/nsis nice $tools/bin/makensis -V2 -DAPP_ID=$app_id '-DAPP_NAME=$app_name' -DVERSION=$version \
        -DBUILD=$build -DARCH=$arch -DSOURCE=$edition_layout -DOUTPUT=\$HOME/$HOST_ROOT/$setup_name \
        -DICON=\$HOME/$HOST_ROOT/openarc.ico ${sign_setup:+-DSIGN_COMMAND=$sign_setup} installer.nsi
      rm -rf $edition_layout
      ls -la \$HOME/$HOST_ROOT/$setup_name"
    packed+=("$HOST_ROOT/$setup_name")
    feed_args+=(--asset "exe/$edition:$feed_arch:$out/$setup_name")
    setup_files+=("$out/$setup_name")
  done
  # The Microsoft Store's package, of the default edition; the bundle comes once every processor has its own.
  if has_format msix; then
    ssh "$HOST" "rm -rf $LAYOUT/ladybird && mkdir -p \$HOME/$MSIX_ROOT"
    scp -q "$ROOT_DIR/script/windows/msix.sh" "$ROOT_DIR/script/windows/AppxManifest.xml" \
      "$ROOT_DIR/Sources/Browser/Assets.xcassets/AppIcon.appiconset/icon_1024.png" "$HOST:$MSIX_ROOT/"
    start_packing "$arch-store" ssh "$HOST" "$(msix_environment) nice bash \$HOME/$MSIX_ROOT/msix.sh pack $LAYOUT $arch $msix_version \
      \$HOME/$MSIX_ROOT/$app_id-$arch.msix"
    msix_files+=("\$HOME/$MSIX_ROOT/$app_id-$arch.msix")
  fi
  layouts+=("\$HOME/$HOST_ROOT")
}

# The Store's package. Its version cannot start with 0 and must end with .0 (the Store's own part): 0.6.0 (40) is
# 1.6.40.0. The build number stands in for the patch, so every build is newer than the last.
IFS=. read -r major minor _ <<<"$version"
msix_version="$((major + 1)).$minor.$build.0"
MSIX_ROOT="openarc-desktop/release/windows/$app_id-$version-$build-msix"
msix_files=()
# The product's identity in Partner Center; a test build beside it has a name of its own.
msix_environment() {
  (
    # shellcheck source=script/windows/msstore.env
    source "$ROOT_DIR/script/windows/msstore.env"
    [[ "$app_id" == OpenArc ]] || MSSTORE_IDENTITY_NAME+=".$app_id"
    # The interface's languages, English first.
    languages="en-US $(cd "$ROOT_DIR/Sources/Browser/Resources" && printf '%s\n' *.lproj | sed 's/\.lproj$//' |
      grep -vx en | tr '\n' ' ')"
    printf '%s=%q ' IDENTITY_NAME "$MSSTORE_IDENTITY_NAME" IDENTITY_PUBLISHER "$MSSTORE_IDENTITY_PUBLISHER" \
      PUBLISHER_DISPLAY_NAME "$MSSTORE_PUBLISHER_DISPLAY_NAME" DISPLAY_NAME "$app_name" LANGUAGES "${languages% }"
  )
}

export OPENARC_MARKETING_VERSION="$version" OPENARC_BUILD_NUMBER="$build" CARGO_PROFILE_RELEASE_DEBUG=0
if [[ "$app_id" != "OpenArc" ]]; then
  export OPENARC_APP_ID="$app_id"
fi
feed_args=()
setup_files=()
packed=()
layouts=()
for arch in "${arches[@]}"; do
  build_installers "$arch"
done
wait_for_packing
for file in ${packed[@]+"${packed[@]}"}; do
  scp -q "$HOST:$file" "$out/"
done
# The certificate goes with the layouts.
[[ ${#layouts[@]} -eq 0 ]] || ssh "$HOST" "rm -rf ${layouts[*]}"
if has_format msix; then
  msix_bundle="$app_id-Windows-Store-$version-$build.msixbundle"
  ssh "$HOST" "bash \$HOME/$MSIX_ROOT/msix.sh bundle $msix_version \$HOME/$MSIX_ROOT/$msix_bundle ${msix_files[*]}"
  scp -q "$HOST:$MSIX_ROOT/$msix_bundle" "$out/$msix_bundle"
  ssh "$HOST" "rm -rf \$HOME/$MSIX_ROOT"
  echo "Wrote $out/$msix_bundle ($msix_version) for Partner Center"
fi
has_format exe || exit 0
[[ ${#setup_files[@]} -gt 0 ]] || { echo "error: no asked edition is built for ${arches[*]}" >&2; exit 1; }

# 4. The feed, signed here with the release key.
(cd "$ROOT_DIR/Desktop" && openarc_with_build_slot env -u SDKROOT cargo build -q --release -p openarc-update --bin openarc-update-tool)
tool="$ROOT_DIR/Desktop/target/release/openarc-update-tool"
key_file="${SPARKLE_ED_KEY_FILE:-}"
if [[ -z "$key_file" && -z "${SPARKLE_ED_PRIVATE_KEY:-}" ]]; then
  ensure_sparkle_tools
  key_file="$(mktemp)"
  cleanup_key="$key_file"
  rm -f "$key_file"
  "$SPARKLE_TOOLS_DIR/bin/generate_keys" --account "${OPENARC_SPARKLE_KEY_ACCOUNT:-OpenArc}" -x "$key_file" >/dev/null
fi
feed_args=(feed --os windows --version "$version" --build "$build" --base-url "$base_url"
  --published "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --page "https://openarcbrowser.app/download" "${feed_args[@]}")
[[ -z "$notes" ]] || feed_args+=(--notes "$notes")
if [[ -n "$key_file" ]]; then
  feed_args+=(--key-file "$key_file")
fi
OPENARC_UPDATE_PRIVATE_KEY="${SPARKLE_ED_PRIVATE_KEY:-}" "$tool" "${feed_args[@]}" > "$out/desktop-windows.json"
# The public half the build trusts must match the key that signed it.
expected="${OPENARC_UPDATE_PUBLIC_KEY:-$(project_setting OPENARC_SPARKLE_PUBLIC_KEY)}"
signed_with="$(OPENARC_UPDATE_PRIVATE_KEY="${SPARKLE_ED_PRIVATE_KEY:-}" "$tool" public-key ${key_file:+--key-file "$key_file"})"
if [[ "$signed_with" != "$expected" ]]; then
  echo "error: the release key ($signed_with) is not the one the build trusts ($expected)" >&2
  exit 1
fi
echo "Wrote ${setup_files[*]} and $out/desktop-windows.json"

# 5. Publish: beside the Mac's archives, where the server serves them.
if [[ -n "$upload_tag" ]]; then
  "$ROOT_DIR/script/release_files.py" upload "$upload_tag" --repo "$repo" "${setup_files[@]}" "$out/desktop-windows.json"
fi
