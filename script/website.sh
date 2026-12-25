#!/usr/bin/env bash
# Builds the website (Website/) and puts its release notes page, https://openarcbrowser.app/releases, on the server
# (docs/releasing.md, "Release notes page"). The page lists every stable GitHub release and App Store version, newest
# first; the lists are built into the page from what `gh` and `ios_releases.py` read, and the page fetches them again from
# https://api.openarcbrowser.app in the browser, so a release published after the last upload shows too.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WEBSITE_DIR="$ROOT_DIR/Website"

usage() {
  cat <<'EOF'
Usage: script/website.sh ACTION [--repo OWNER/REPO]

Actions:
  build      Build Website/dist with the releases of --repo (default levochkaa/OpenArc) built into /releases/.
  releases   Build, then upload /releases/ in every language, its assets and its link preview to OPENARC_WEBSITE_HOST
             (user@host) with OPENARC_WEBSITE_SSH_KEY, into /var/www/openarc.su. The rest of the site stays as it is.
EOF
}

action="${1:-}"
shift || true
repo="levochkaa/OpenArc"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --repo)
      repo="$2"
      shift 2
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      usage >&2
      exit 2
      ;;
  esac
done

build() {
  command -v gh >/dev/null || { echo "error: the GitHub CLI 'gh' is required" >&2; exit 1; }
  local releases
  releases="$(mktemp -t openarc-releases.XXXXXX)"
  local store
  store="$(mktemp -t openarc-store.XXXXXX)"
  trap 'rm -f "$releases" "$store"' RETURN
  python3 "$ROOT_DIR/script/ios_releases.py" >"$store" &
  local store_job=$!
  # The API's release list (Backend/src/updates.rs, `/v1/releases`), from GitHub's: published releases only.
  gh api "repos/$repo/releases?per_page=100" | python3 -c '
import json, re, sys
from urllib.parse import quote

def download(asset):
    name = asset["name"]
    edition = re.match(r"OpenArc-(Chrome|CEF|Full|WebKit|Ladybird)-[0-9]", name, re.I)
    return {
        "id": asset["id"], "name": name, "contentType": asset.get("content_type") or "application/octet-stream",
        "size": asset.get("size"), "downloadCount": asset.get("download_count"),
        "downloadURL": "https://api.openarcbrowser.app/v1/releases/assets/{}/{}".format(asset["id"], quote(name, safe="")),
        "edition": edition[1].lower() if edition else None,
    }

items = [r for r in json.load(sys.stdin) if not r.get("draft")]
json.dump({"releases": [{
    "id": r["id"], "tagName": r["tag_name"], "name": (r.get("name") or "").strip() or r["tag_name"],
    "channel": "beta" if r.get("prerelease") else "stable",
    "publishedAt": r.get("published_at") or r.get("created_at"), "htmlURL": r["html_url"], "notes": r.get("body") or "",
    "assets": [download(asset) for asset in r.get("assets", [])],
} for r in items]}, sys.stdout)
' >"$releases"
  wait "$store_job"
  python3 - "$releases" "$store" <<'EOF'
import json, sys

releases, store = (json.load(open(path)) for path in sys.argv[1:])
json.dump(releases | {"ios": store}, open(sys.argv[1], "w"))
EOF
  (
    cd "$WEBSITE_DIR"
    [[ -d node_modules ]] || npm ci
    OPENARC_RELEASES_JSON="$releases" npm run build
  )
}

upload_releases() {
  local host="${OPENARC_WEBSITE_HOST:?set OPENARC_WEBSITE_HOST to user@host}"
  local key="${OPENARC_WEBSITE_SSH_KEY:-}"
  local ssh_args=(-o BatchMode=yes)
  [[ -n "$key" ]] && ssh_args+=(-i "$key")
  # Only local build outputs. The installer URL also includes /assets/.
  local asset files=(fonts og-image.png)
  while IFS= read -r asset; do
    files+=("$asset")
  done < <(cd "$WEBSITE_DIR/dist" && find . -path '*/releases/index.html' | cut -c3- | sort)
  # Every language's page loads the same assets.
  while IFS= read -r asset; do
    files+=("$asset")
  done < <(grep -Eo '"/assets/[[:alnum:]_.-]+' "$WEBSITE_DIR/dist/releases/index.html" | cut -c3- | sort -u)
  (cd "$WEBSITE_DIR/dist" && COPYFILE_DISABLE=1 tar --no-xattrs -czf - "${files[@]}") |
    ssh "${ssh_args[@]}" "$host" 'tar -xzf - --no-same-owner -C /var/www/openarc.su'
  printf 'Uploaded https://openarcbrowser.app/releases/ (%s files)\n' "${#files[@]}"
}

case "$action" in
  build) build ;;
  releases)
    build
    upload_releases
    ;;
  *)
    usage >&2
    exit 2
    ;;
esac
