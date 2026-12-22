#!/usr/bin/env bash
# Builds OpenArc's Flatpak repository from Packaging/flatpak, signed with the package repositories' key
# (docs/releasing.md, "Flatpak"): OUTPUT/repo, which Flatpak reads, and OUTPUT/openarc.flatpakref, which a person
# installs from. Run by `script/package_managers.py flatpak` on the Linux build host.
#
#   flatpak_repo.sh OUTPUT
#
# OPENARC_REPO_GNUPGHOME holds the key (~/.config/openarc-release/gnupg). OPENARC_FLATPAK_KEY is another public key
# file, for a test. Without flatpak-builder on the host the build runs in a container (docker or podman) and keeps
# the runtime in OPENARC_FLATPAK_CACHE (~/.cache/openarc-flatpak, about 1.5 GB).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
APP_ID="su.openarc.OpenArc"
BASE_URL="https://api.openarcbrowser.app/linux/flatpak"
output="${1:?usage: flatpak_repo.sh OUTPUT}"
gnupg="${OPENARC_REPO_GNUPGHOME:-$HOME/.config/openarc-release/gnupg}"
key="${OPENARC_FLATPAK_KEY:-$ROOT_DIR/script/release_linux/openarc-packages.asc}"
cache="${OPENARC_FLATPAK_CACHE:-$HOME/.cache/openarc-flatpak}"
image="openarc-flatpak-builder"

rm -rf "$output/repo" "$output/openarc.flatpakref"
mkdir -p "$output" "$cache"
output="$(cd "$output" && pwd)"
cache="$(cd "$cache" && pwd)"

if [[ -z "${OPENARC_FLATPAK_IN_CONTAINER:-}" ]] && ! command -v flatpak-builder >/dev/null; then
  engine="$(command -v docker || command -v podman)" ||
    { echo "error: install flatpak-builder, docker or podman" >&2; exit 1; }
  "$engine" image inspect "$image" >/dev/null 2>&1 ||
    printf 'FROM fedora:latest\nRUN dnf -y install --setopt=install_weak_deps=False %s && dnf clean all\n' \
      'flatpak flatpak-builder appstream-compose gnupg2 dbus-daemon' | "$engine" build -q -t "$image" - >/dev/null
  # As this user, so the output is theirs. Flatpak sandboxes the build, which needs namespaces of its own.
  user=(--user "$(id -u):$(id -g)")
  [[ "$(basename "$engine")" != podman ]] || user=(--userns=keep-id --network pasta)
  exec "$engine" run --rm --privileged "${user[@]}" ${OPENARC_FLATPAK_RUN_ARGS:-} \
    -e HOME=/tmp/home -e OPENARC_FLATPAK_IN_CONTAINER=1 -e OPENARC_FLATPAK_CACHE=/cache \
    -e OPENARC_REPO_GNUPGHOME=/gnupg -e OPENARC_FLATPAK_KEY=/key.asc \
    -v "$ROOT_DIR:/src:ro" -v "$output:/output" -v "$cache:/cache" -v "$gnupg:/gnupg:ro" -v "$key:/key.asc:ro" \
    "$image" bash /src/script/release_linux/flatpak_repo.sh /output
fi

work="$(mktemp -d)"
trap 'gpgconf --homedir "$work/gnupg" --kill all 2>/dev/null || true; rm -rf "$work"' EXIT
mkdir -p "$HOME"
# Flatpak's GPG writes locks beside the key: it gets a copy.
install -d -m 700 "$work/gnupg"
(cd "$gnupg" && tar -cf - --exclude='S.*' .) | tar -xf - -C "$work/gnupg"
chmod 700 "$work/gnupg"
fingerprint="$(gpg --homedir "$work/gnupg" --batch --with-colons --show-keys "$key" |
  awk -F: '$1 == "fpr" { print $10; exit }')"
gpg --homedir "$work/gnupg" --batch --list-secret-keys "$fingerprint" >/dev/null 2>&1 ||
  { echo "error: no secret key for $fingerprint in $gnupg" >&2; exit 1; }

export XDG_DATA_HOME="$cache/data"
mkdir -p "$XDG_DATA_HOME"
flatpak --user remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
# The build folder has to share a file system with the state folder.
# Every build is a fresh repository: Flatpak updates from any older commit, and nobody installs an old build.
flatpak-builder --user --install-deps-from=flathub --disable-rofiles-fuse --force-clean --default-branch=stable \
  --state-dir="$cache/state" --repo="$work/repo" --gpg-homedir="$work/gnupg" --gpg-sign="$fingerprint" \
  "$cache/build" "$ROOT_DIR/Packaging/flatpak/$APP_ID.yml"
flatpak build-update-repo --title=OpenArc --homepage=https://openarcbrowser.app --default-branch=stable \
  --gpg-homedir="$work/gnupg" --gpg-sign="$fingerprint" "$work/repo"
cp -r "$work/repo" "$output/repo"

cat > "$output/openarc.flatpakref" <<REF
[Flatpak Ref]
Title=OpenArc
Name=$APP_ID
Branch=stable
Url=$BASE_URL/repo/
SuggestRemoteName=openarc
Homepage=https://openarcbrowser.app
RuntimeRepo=https://dl.flathub.org/repo/flathub.flatpakrepo
IsRuntime=false
GPGKey=$(gpg --homedir "$work/gnupg" --batch --export "$fingerprint" | base64 -w0)
REF
du -sh "$output/repo"
