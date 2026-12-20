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
# Each edition's Sparkle directory is this path with -<edition> appended.
sparkle_updates_dir="${SPARKLE_UPDATES_DIR:-$release_root/sparkle-updates}"
work_dir="$release_root/work/$tag"
# The server proxies downloads, so they work while the repository is private.
download_url_prefix="${OPENARC_UPDATE_DOWNLOAD_URL_PREFIX:-https://api.openarcbrowser.app/downloads/}"
# A prefix without a trailing slash loses its last path component.
download_url_prefix="${download_url_prefix%/}/"
maximum_versions="${SPARKLE_MAXIMUM_VERSIONS:-1}"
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
  "--maximum-versions" "$maximum_versions"
  "--maximum-deltas" "$maximum_deltas"
)

if [[ -n "$sparkle_key_account" ]]; then
  generate_appcast_args+=("--account" "$sparkle_key_account")
fi

if [[ -n "${SPARKLE_ED_KEY_FILE:-}" ]]; then
  generate_appcast_args+=("--ed-key-file" "$SPARKLE_ED_KEY_FILE")
fi

generate_appcast() {
  if [[ -n "${SPARKLE_ED_PRIVATE_KEY:-}" ]]; then
    printf '%s\n' "$SPARKLE_ED_PRIVATE_KEY" \
      | "$SPARKLE_TOOLS_DIR/bin/generate_appcast" "${generate_appcast_args[@]}" --ed-key-file - "$1"
  else
    "$SPARKLE_TOOLS_DIR/bin/generate_appcast" "${generate_appcast_args[@]}" "$1"
  fi
}

assets=()
summary=()

# Each edition has its own Sparkle directory, sparkle-updates-<edition>, so its appcast and deltas come from its own
# earlier archives and its users keep updating within it; its appcast goes up as appcast-<edition>.xml, which the
# app's feed names with edition=<edition>. Every edition's archive is OpenArc-<Title>-<version>-<build>.zip.
#
# The default edition's appcast also goes up as the main appcast.xml, without deltas: a feed without an edition is
# what apps from before the Chrome engine replaced CEF read (the cef edition and builds from before editions), and the
# chrome edition's deltas patch chrome builds, not theirs. The cef edition's old directory, sparkle-updates, is no
# longer read.
build_edition() {
  local edition="$1" title updates_dir archive_base appcast_asset
  title="$(openarc_edition_title "$edition")"
  archive_base="OpenArc-$title-$short_version-$build_version"
  updates_dir="$sparkle_updates_dir-$edition"
  appcast_asset="appcast-$edition.xml"
  local archive_path="$updates_dir/$archive_base.zip"
  # generate_appcast pairs release notes by the archive's name without .zip.
  local generated_notes_path="$updates_dir/$archive_base.md"
  # The disk image is for first installs from the release page. It stays out of
  # $updates_dir: generate_appcast would list it next to the zip.
  local dmg_path="$work_dir/$archive_base.dmg"
  local edition_dir="$work_dir/$edition"
  local edition_app="$edition_dir/OpenArc.app"

  echo "==> $edition edition"
  mkdir -p "$updates_dir" "$edition_dir"
  rm -f "$archive_path" "$generated_notes_path"

  # Editions, signing and notarization act on a copy, so the build output keeps its development signature. A clone
  # on APFS: the full bundle is over a gigabyte.
  cp -cR "$app_bundle" "$edition_app" 2>/dev/null || ditto "$app_bundle" "$edition_app"
  if [[ "$notarize" == true ]]; then
    "$ROOT_DIR/script/release_edition.sh" "$edition_app" "$edition" --no-sign
    "$ROOT_DIR/script/sign_release_app.sh" "$edition_app" --notarize
  else
    "$ROOT_DIR/script/release_edition.sh" "$edition_app" "$edition"
  fi

  ditto -c -k --sequesterRsrc --keepParent "$edition_app" "$archive_path"

  local dmg_args=()
  if [[ "$notarize" == true ]]; then
    dmg_args+=(--notarize)
  fi
  "$ROOT_DIR/script/make_dmg.sh" "$edition_app" "$dmg_path" ${dmg_args[@]+"${dmg_args[@]}"}

  cp "$release_notes_for_github" "$generated_notes_path"

  generate_appcast "$updates_dir"

  local appcast_path="$updates_dir/appcast.xml"
  if [[ ! -f "$appcast_path" ]]; then
    echo "error: Sparkle did not generate $appcast_path" >&2
    exit 1
  fi

  # Sparkle names deltas <app name><build>-<old build>.delta, the same in every edition, and a release holds one
  # asset per name. They go up as OpenArc-<Title>-<build>-<old build>.delta, and the uploaded appcast links those
  # names. The files in $updates_dir keep Sparkle's names, which generate_appcast looks for next time; EdDSA signs a
  # delta's bytes, not its name. The appcast embeds the release notes; their file goes up once, with the default
  # edition.
  local upload_dir="$edition_dir/upload"
  local uploaded_appcast="$upload_dir/$appcast_asset"
  mkdir -p "$upload_dir"
  cp "$appcast_path" "$uploaded_appcast"
  assets+=("$archive_path" "$dmg_path" "$uploaded_appcast")
  if [[ "$edition" == "$OPENARC_DEFAULT_EDITION" ]]; then
    assets+=("$generated_notes_path")
    # Sparkle signs each archive, not the appcast, so the copy without deltas needs no new signature.
    /usr/bin/perl -0pe 's{[ \t]*<sparkle:deltas>.*?</sparkle:deltas>[ \t]*\r?\n?}{}gs' "$appcast_path" \
      >"$upload_dir/appcast.xml"
    assets+=("$upload_dir/appcast.xml")
  fi
  local delta_asset delta_name uploaded_name
  # macOS ships bash 3.2, which has no mapfile.
  while IFS= read -r delta_asset; do
    delta_name="$(basename "$delta_asset")"
    uploaded_name="OpenArc-$title-${delta_name#OpenArc}"
    cp -c "$delta_asset" "$upload_dir/$uploaded_name" 2>/dev/null || cp "$delta_asset" "$upload_dir/$uploaded_name"
    OLD_URL="$download_url_prefix$delta_name\"" NEW_URL="$download_url_prefix$uploaded_name\"" \
      /usr/bin/perl -pi -e 's/\Q$ENV{OLD_URL}\E/$ENV{NEW_URL}/g' "$uploaded_appcast"
    assets+=("$upload_dir/$uploaded_name")
  done < <(find "$updates_dir" -maxdepth 1 -type f -name '*.delta' -print)

  summary+=("$edition: $archive_path ($(du -h "$archive_path" | cut -f1)), $dmg_path ($(du -h "$dmg_path" | cut -f1))")
}

for edition in "${editions[@]}"; do
  build_edition "$edition"
done

if [[ "$publish" == true ]]; then
  if ! command -v gh >/dev/null 2>&1; then
    echo "error: GitHub CLI 'gh' is required for publishing" >&2
    exit 1
  fi

  if gh release view "$tag" --repo "$repo" >/dev/null 2>&1; then
    gh release upload "$tag" "${assets[@]}" --repo "$repo" --clobber
    if [[ "$prerelease" == true ]]; then
      gh release edit "$tag" --repo "$repo" --prerelease
    fi
  else
    release_create_args=("$tag" "${assets[@]}" --repo "$repo" --title "$release_title" --notes-file "$release_notes_for_github")
    if [[ "$prerelease" == true ]]; then
      release_create_args+=(--prerelease)
    fi

    gh release create "${release_create_args[@]}"
  fi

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
