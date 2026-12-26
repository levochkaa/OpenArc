#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source "$ROOT_DIR/script/sparkle_tools.sh"
# shellcheck source=script/bundle_engines.sh
source "$ROOT_DIR/script/bundle_engines.sh"

usage() {
  printf 'Usage: %s --repo OWNER/REPO [--tag TAG] [--notes FILE] [--app PATH] [--editions LIST] [--prerelease] [--no-build] [--no-publish] [--no-notarize]\n' "$0" >&2
  printf 'Editions: %s; every release publishes all of them unless --editions names some.\n' "${OPENARC_EDITIONS[*]}" >&2
  exit 2
}

repo="${GITHUB_RELEASE_REPOSITORY:-}"
tag="${TAG:-}"
notes_file="${RELEASE_NOTES_FILE:-}"
app_bundle="${APP_BUNDLE:-}"
build_app=true
publish=true
prerelease="${PRERELEASE:-false}"
notarize=true
editions_list="${RELEASE_EDITIONS:-}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --repo)
      repo="${2:-}"
      shift 2
      ;;
    --tag)
      tag="${2:-}"
      shift 2
      ;;
    --notes)
      notes_file="${2:-}"
      shift 2
      ;;
    --app)
      app_bundle="${2:-}"
      build_app=false
      shift 2
      ;;
    --editions)
      editions_list="${2:-}"
      [[ -n "$editions_list" ]] || usage
      shift 2
      ;;
    --no-build)
      build_app=false
      shift
      ;;
    --no-publish)
      publish=false
      shift
      ;;
    --prerelease)
      prerelease=true
      shift
      ;;
    --no-notarize)
      notarize=false
      shift
      ;;
    -h|--help)
      usage
      ;;
    *)
      usage
      ;;
  esac
done

if [[ -z "$repo" && "$publish" == true ]]; then
  echo "error: --repo OWNER/REPO is required when publishing to GitHub" >&2
  exit 2
fi

if [[ -n "${SPARKLE_ED_KEY_FILE:-}" && -n "${SPARKLE_ED_PRIVATE_KEY:-}" ]]; then
  echo "error: set either SPARKLE_ED_KEY_FILE or SPARKLE_ED_PRIVATE_KEY, not both" >&2
  exit 2
fi

# Every release publishes every edition: each updates within itself on either channel, and the default one also feeds
# the apps that name no edition.
if [[ -z "$editions_list" ]]; then
  editions_list="${OPENARC_EDITIONS[*]}"
fi
editions=()
for edition in $(printf '%s' "$editions_list" | tr ',' ' '); do
  if ! openarc_is_edition "$edition"; then
    echo "error: unknown edition '$edition' (expected one of: ${OPENARC_EDITIONS[*]})" >&2
    exit 2
  fi
  editions+=("$edition")
done
if [[ ${#editions[@]} -eq 0 ]]; then
  usage
fi
# The server answers a feed without an edition from the newest release's appcast.xml, which only the default edition
# writes, and the notes go up with it.
if [[ "$publish" == true && " ${editions[*]} " != *" $OPENARC_DEFAULT_EDITION "* ]]; then
  echo "error: a published release carries the $OPENARC_DEFAULT_EDITION edition; add it to --editions" >&2
  exit 2
fi

for arch in $OPENARC_RELEASE_ARCHS; do
  if ! openarc_arch_title "$arch" >/dev/null; then
    echo "error: unknown architecture '$arch' in OPENARC_RELEASE_ARCHS (expected arm64 or x86_64)" >&2
    exit 2
  fi
done
# The appcasts name every architecture's build; one left out would keep its Macs on the release before.
if [[ "$publish" == true && "$OPENARC_RELEASE_ARCHS" != "arm64 x86_64" ]]; then
  echo "error: a published release carries both architectures; unset OPENARC_RELEASE_ARCHS" >&2
  exit 2
fi

ensure_sparkle_tools

if [[ "$build_app" == true ]]; then
  CONFIGURATION=Release "$ROOT_DIR/build.sh" build
fi

if [[ -z "$app_bundle" ]]; then
  app_bundle="$ROOT_DIR/.build/xcode/Build/Products/Release/OpenArc.app"
fi

if [[ ! -d "$app_bundle" ]]; then
  echo "error: app bundle not found at $app_bundle" >&2
  exit 1
fi

# Every edition comes from this full bundle, so it must carry each engine an edition ships.
for edition in "${editions[@]}"; do
  openarc_check_edition_parts "$app_bundle" "$edition"
done
openarc_check_gpui_shell "$app_bundle"
openarc_check_architectures "$app_bundle"

info_plist="$app_bundle/Contents/Info.plist"
short_version="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$info_plist")"
build_version="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$info_plist")"
tag="${tag:-v$short_version-$build_version}"

release_root="${RELEASE_OUTPUT_DIR:-$ROOT_DIR/.build/releases}"
# The Sparkle directories are this path with -<edition>-<architecture> appended.
sparkle_updates_dir="${SPARKLE_UPDATES_DIR:-$release_root/sparkle-updates}"
work_dir="$release_root/work/$tag"
# The server proxies downloads, so they work while the repository is private.
download_url_prefix="${OPENARC_UPDATE_DOWNLOAD_URL_PREFIX:-https://api.openarcbrowser.app/downloads/}"
# A prefix without a trailing slash loses its last path component.
download_url_prefix="${download_url_prefix%/}/"
maximum_deltas="${SPARKLE_MAXIMUM_DELTAS:-5}"
sparkle_key_account="${SPARKLE_KEY_ACCOUNT:-OpenArc}"
release_title="${RELEASE_TITLE:-OpenArc $short_version ($build_version)}"
release_notes_for_github="$work_dir/release-notes.md"

app_bundle="$(cd "$app_bundle" && pwd -P)"
mkdir -p "$release_root/work"
work_dir="$(cd "$release_root/work" && pwd -P)/$tag"
# The work directory is cleared first; an earlier release's copy there would go with it.
if [[ "$app_bundle/" == "$work_dir/"* ]]; then
  echo "error: $app_bundle is inside $work_dir, which this release clears; copy it elsewhere first" >&2
  exit 1
fi
rm -rf "$work_dir"
mkdir -p "$work_dir"

if [[ -n "$notes_file" ]]; then
  cp "$notes_file" "$release_notes_for_github"
else
  printf 'OpenArc %s (%s)\n' "$short_version" "$build_version" >"$release_notes_for_github"
fi

generate_appcast_args=(
  "--download-url-prefix" "$download_url_prefix"
  # GitHub serves .md assets as downloads, which Sparkle cannot show.
  "--embed-release-notes"
  # Only this release goes into the appcast. The earlier archives beside it are there for deltas.
  "--versions" "$build_version"
  "--maximum-deltas" "$maximum_deltas"
)

if [[ -n "$sparkle_key_account" ]]; then
  generate_appcast_args+=("--account" "$sparkle_key_account")
fi

if [[ -n "${SPARKLE_ED_KEY_FILE:-}" ]]; then
  generate_appcast_args+=("--ed-key-file" "$SPARKLE_ED_KEY_FILE")
fi

# One at a time for this user: Sparkle unpacks the earlier archives into one cache folder named by their contents, so two
# architectures that start from the same universal archives would clear each other's half-unpacked copies and leave
# deltas out. The deltas themselves are there by then (script/make_deltas.py): it signs the ones it finds.
generate_appcast() {
  local tool=(/usr/bin/lockf -k "$HOME/Library/Caches/Sparkle_generate_appcast.lock"
    "$SPARKLE_TOOLS_DIR/bin/generate_appcast" "${generate_appcast_args[@]}")
  if [[ -n "${SPARKLE_ED_PRIVATE_KEY:-}" ]]; then
    printf '%s\n' "$SPARKLE_ED_PRIVATE_KEY" | "${tool[@]}" --ed-key-file - "$1"
  else
    "${tool[@]}" "$1"
  fi
}

assets=()
summary=()

# The build number an archive's name carries: OpenArc-<Title>-<version>-<build>[-<architecture>].zip.
archive_build() {
  basename "$1" .zip | sed -E 's/-(arm64|x64)$//; s/.*-//'
}

# The archives in $1 of builds before this one, newest first.
earlier_archives() {
  local archive number
  for archive in "$1"/*.zip; do
    [[ -f "$archive" ]] || continue
    number="$(archive_build "$archive")"
    if [[ "$number" =~ ^[0-9]+$ && "$number" -lt "$build_version" ]]; then
      printf '%s\t%s\n' "$number" "$archive"
    fi
  done | sort -rn | cut -f2-
}

# Leaves in $1 the archives this release makes deltas from, the newest $maximum_deltas, and moves older files to
# old_updates, where generate_appcast does not look.
prune_updates() {
  local archive kept=0
  mkdir -p "$1/old_updates"
  while IFS= read -r archive; do
    kept=$((kept + 1))
    if [[ $kept -gt $maximum_deltas ]]; then
      mv -f "$archive" "$1/old_updates/"
      if [[ -f "${archive%.zip}.md" ]]; then
        mv -f "${archive%.zip}.md" "$1/old_updates/"
      fi
    fi
  done < <(earlier_archives "$1")
  find "$1" -maxdepth 1 -type f -name '*.delta' -exec mv -f {} "$1/old_updates/" \;
}

# Makes $2 the signed app of edition $1. Further arguments go to release_edition.sh: --arch, or none for a universal app.
build_app() {
  local edition="$1" app="$2"
  shift 2
  # Editions, signing and notarization act on a copy, so the build output keeps its development signature. A clone
  # on APFS: the full bundle is over a gigabyte.
  cp -cR "$app_bundle" "$app" 2>/dev/null || ditto "$app_bundle" "$app"
  if [[ "$notarize" == true ]]; then
    "$ROOT_DIR/script/release_edition.sh" "$app" "$edition" "$@" --no-sign
    "$ROOT_DIR/script/sign_release_app.sh" "$app" --notarize
  else
    "$ROOT_DIR/script/release_edition.sh" "$app" "$edition" "$@"
  fi
}

# Packs the app $1 into the disk image $2.
build_dmg() {
  local dmg_args=()
  if [[ "$notarize" == true ]]; then
    dmg_args+=(--notarize)
  fi
  "$ROOT_DIR/script/make_dmg.sh" "$1" "$2" ${dmg_args[@]+"${dmg_args[@]}"}
}

# Builds an edition's disk image for either processor, which the website offers beside the two smaller ones. It is for
# first installs only: no archive and no appcast item, so the app's first update moves it to its Mac's own build.
# Lists what build_arch lists, in $work_dir/<edition>/universal.
build_universal_dmg() {
  local edition="$1" title
  local universal_dir="$work_dir/$edition/universal"
  title="$(openarc_edition_title "$edition")"
  local dmg_path="$work_dir/OpenArc-$title-$short_version-$build_version.dmg"
  mkdir -p "$universal_dir"
  build_app "$edition" "$universal_dir/OpenArc.app"
  build_dmg "$universal_dir/OpenArc.app" "$dmg_path"
  printf '%s\n' "$dmg_path" >"$universal_dir/assets"
  printf '%s universal: %s (%s)\n' "$edition" "$dmg_path" "$(du -h "$dmg_path" | cut -f1)" >"$universal_dir/summary"
}

# Builds one edition for one architecture: the signed app, its archive and its disk image.
#
# Each has its own Sparkle directory, sparkle-updates-<edition>-<architecture>, so its deltas come from its own earlier
# archives. Its first release starts from the edition's universal archives, the last before the Mac app was split, which
# is what the people updating to it run.
build_arch() {
  local edition="$1" arch="$2" title arch_title updates_dir archive_base archive
  title="$(openarc_edition_title "$edition")"
  arch_title="$(openarc_arch_title "$arch")"
  archive_base="OpenArc-$title-$short_version-$build_version-$arch_title"
  updates_dir="$sparkle_updates_dir-$edition-$arch_title"
  local archive_path="$updates_dir/$archive_base.zip"
  # generate_appcast pairs release notes by the archive's name without .zip.
  local generated_notes_path="$updates_dir/$archive_base.md"
  # The disk image is for first installs from the release page. It stays out of
  # $updates_dir: generate_appcast would list it next to the zip.
  local dmg_path="$work_dir/$archive_base.dmg"
  local arch_dir="$work_dir/$edition/$arch_title"
  local arch_app="$arch_dir/OpenArc.app"

  mkdir -p "$arch_dir"
  if [[ ! -d "$updates_dir" ]]; then
    mkdir -p "$updates_dir"
    while IFS= read -r archive; do
      cp -c "$archive" "$updates_dir/" 2>/dev/null || cp "$archive" "$updates_dir/"
    done < <(earlier_archives "$sparkle_updates_dir-$edition" | sed -n "1,${maximum_deltas}p")
  fi
  # Whatever an earlier run of this release left is made anew: its deltas lead to that run's build.
  rm -f "$archive_path" "$generated_notes_path" "$updates_dir/appcast.xml" "$updates_dir/OpenArc$build_version-"*.delta
  prune_updates "$updates_dir"

  build_app "$edition" "$arch_app" --arch "$arch"

  ditto -c -k --sequesterRsrc --keepParent "$arch_app" "$archive_path"

  build_dmg "$arch_app" "$dmg_path"

  cp "$release_notes_for_github" "$generated_notes_path"
}

# Writes the appcast of what build_arch made, once its deltas are there, and lists the files to upload in
# $work_dir/<edition>/<architecture>/assets.
finish_arch() {
  local edition="$1" title arch_title updates_dir archive_base
  title="$(openarc_edition_title "$edition")"
  arch_title="$(openarc_arch_title "$2")"
  archive_base="OpenArc-$title-$short_version-$build_version-$arch_title"
  updates_dir="$sparkle_updates_dir-$edition-$arch_title"
  local archive_path="$updates_dir/$archive_base.zip" dmg_path="$work_dir/$archive_base.dmg"
  local arch_dir="$work_dir/$edition/$arch_title"

  generate_appcast "$updates_dir"

  if [[ ! -f "$updates_dir/appcast.xml" ]]; then
    echo "error: Sparkle did not generate $updates_dir/appcast.xml" >&2
    exit 1
  fi
  # generate_appcast leaves out a delta it cannot use and still succeeds; a delta that saves too little is left out too.
  local made listed
  made="$(find "$updates_dir" -maxdepth 1 -type f -name '*.delta' | wc -l | tr -d ' ')"
  listed="$(grep -c 'sparkle:deltaFrom=' "$updates_dir/appcast.xml" || true)"
  if [[ "$made" != "$listed" ]]; then
    echo "warning: $updates_dir/appcast.xml lists $listed of $made deltas" >&2
  fi

  # Sparkle names deltas <app name><build>-<old build>.delta, the same in every edition and architecture, and a release
  # holds one asset per name. They go up as OpenArc-<Title>-<architecture>-<build>-<old build>.delta, and the uploaded
  # appcast links those names. The files in $updates_dir keep Sparkle's names; EdDSA signs a delta's bytes, not its
  # name.
  cp "$updates_dir/appcast.xml" "$arch_dir/appcast.xml"
  printf '%s\n' "$archive_path" "$dmg_path" >"$arch_dir/assets"
  local delta_asset delta_name uploaded_name
  while IFS= read -r delta_asset; do
    delta_name="$(basename "$delta_asset")"
    uploaded_name="OpenArc-$title-$arch_title-${delta_name#OpenArc}"
    cp -c "$delta_asset" "$arch_dir/$uploaded_name" 2>/dev/null || cp "$delta_asset" "$arch_dir/$uploaded_name"
    OLD_URL="$download_url_prefix$delta_name\"" NEW_URL="$download_url_prefix$uploaded_name\"" \
      /usr/bin/perl -pi -e 's/\Q$ENV{OLD_URL}\E/$ENV{NEW_URL}/g' "$arch_dir/appcast.xml"
    printf '%s\n' "$arch_dir/$uploaded_name" >>"$arch_dir/assets"
  done < <(find "$updates_dir" -maxdepth 1 -type f -name '*.delta' -print | sort)
  printf '%s %s: %s (%s), %s (%s)\n' "$edition" "$arch_title" \
    "$archive_path" "$(du -h "$archive_path" | cut -f1)" "$dmg_path" "$(du -h "$dmg_path" | cut -f1)" \
    >"$arch_dir/summary"
}

# Joins the appcasts of an edition's architectures into appcast-<edition>.xml, which the app's feed names with
# edition=<edition>, and adds the edition's files to the release.
#
# The default edition's appcast also goes up as the main appcast.xml, without deltas: a feed without an edition is
# what apps from before the Chrome engine replaced CEF read (the cef edition and builds from before editions), and the
# chrome edition's deltas patch chrome builds, not theirs. The cef edition's old directory, sparkle-updates, is no
# longer read.
finish_edition() {
  local edition="$1" arch arch_title build line
  local edition_dir="$work_dir/$edition"
  local appcasts=() builds=()

  for arch in $OPENARC_RELEASE_ARCHS; do
    arch_title="$(openarc_arch_title "$arch")"
    builds+=("$arch_title")
    appcasts+=("$edition_dir/$arch_title/appcast.xml")
    finish_arch "$edition" "$arch"
  done
  if has_universal_dmg "$edition"; then
    builds+=(universal)
  fi

  for build in "${builds[@]}"; do
    # macOS ships bash 3.2, which has no mapfile.
    while IFS= read -r line; do
      assets+=("$line")
    done <"$edition_dir/$build/assets"
    summary+=("$(cat "$edition_dir/$build/summary")")
  done

  local uploaded_appcast="$edition_dir/appcast-$edition.xml"
  python3 -I "$ROOT_DIR/script/merge_appcasts.py" "${appcasts[@]}" >"$uploaded_appcast"
  assets+=("$uploaded_appcast")
  if [[ "$edition" == "$OPENARC_DEFAULT_EDITION" ]]; then
    # The appcast embeds the release notes; their file goes up once.
    local notes_asset
    notes_asset="$edition_dir/OpenArc-$(openarc_edition_title "$edition")-$short_version-$build_version.md"
    cp "$release_notes_for_github" "$notes_asset"
    assets+=("$notes_asset")
    # Sparkle signs each archive, not the appcast, so the copy without deltas needs no new signature.
    /usr/bin/perl -0pe 's{[ \t]*<sparkle:deltas>.*?</sparkle:deltas>[ \t]*\r?\n?}{}gs' "$uploaded_appcast" \
      >"$edition_dir/appcast.xml"
    assets+=("$edition_dir/appcast.xml")
  fi
}

# The default edition also gets a universal disk image.
has_universal_dmg() {
  [[ "$1" == "$OPENARC_DEFAULT_EDITION" && "$OPENARC_RELEASE_ARCHS" == "arm64 x86_64" ]]
}

# Starts a build beside the others, its output under its name, once fewer than $build_jobs run: most of a build is
# waiting for Apple's timestamps and notarization, and the rest packs the app on one core.
build_jobs="${OPENARC_RELEASE_JOBS:-5}"
build_pids=()
start_build() {
  local name="$1"
  shift
  while [[ "$(jobs -pr | wc -l)" -ge "$build_jobs" ]]; do
    sleep 1
  done
  ("$@") > >(sed "s/^/[$name] /") 2>&1 &
  build_pids+=($!)
}

updates_dirs=()
for edition in "${editions[@]}"; do
  for arch in $OPENARC_RELEASE_ARCHS; do
    updates_dirs+=("$sparkle_updates_dir-$edition-$(openarc_arch_title "$arch")")
    start_build "$edition $(openarc_arch_title "$arch")" build_arch "$edition" "$arch"
  done
  if has_universal_dmg "$edition"; then
    start_build "$edition universal" build_universal_dmg "$edition"
  fi
done
failed=false
for pid in "${build_pids[@]}"; do
  wait "$pid" || failed=true
done
if [[ "$failed" == true ]]; then
  echo "error: a build of the release failed" >&2
  exit 1
fi

if [[ "$maximum_deltas" -gt 0 ]]; then
  "$ROOT_DIR/script/make_deltas.py" --tool "$SPARKLE_TOOLS_DIR/bin/BinaryDelta" --build "$build_version" \
    --maximum "$maximum_deltas" "${updates_dirs[@]}"
fi

for edition in "${editions[@]}"; do
  finish_edition "$edition"
done

if [[ "$publish" == true ]]; then
  if ! command -v gh >/dev/null 2>&1; then
    echo "error: GitHub CLI 'gh' is required for publishing" >&2
    exit 1
  fi

  # A new release stays a draft until its files are in place: the server offers a published one at once.
  created=false
  if ! gh release view "$tag" --repo "$repo" >/dev/null 2>&1; then
    gh release create "$tag" --repo "$repo" --draft --title "$release_title" --notes-file "$release_notes_for_github"
    created=true
  fi
  "$ROOT_DIR/script/release_files.py" upload "$tag" "${assets[@]}" --repo "$repo"
  release_edit_args=()
  [[ "$created" != true ]] || release_edit_args+=(--draft=false)
  [[ "$prerelease" != true ]] || release_edit_args+=(--prerelease)
  [[ ${#release_edit_args[@]} -eq 0 ]] || gh release edit "$tag" --repo "$repo" "${release_edit_args[@]}"

  # The release notes page (https://openarcbrowser.app/releases) with this release built in; the page also reads the API.
  if [[ -n "${OPENARC_WEBSITE_HOST:-}" ]]; then
    "$ROOT_DIR/script/website.sh" releases --repo "$repo"
  else
    echo "note: OPENARC_WEBSITE_HOST is not set; the release notes page shows this release from the API only" >&2
  fi
fi

for line in "${summary[@]}"; do
  printf 'Edition %s\n' "$line"
done
printf 'Assets:\n'
printf '  %s\n' "${assets[@]}"
printf 'Tag: %s\n' "$tag"
