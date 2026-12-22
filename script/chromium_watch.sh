#!/usr/bin/env bash
# The Chromium update automation from the Mac: runs script/chromium_host/chromium_watch.py
# here or on the Linux build host. See docs/chromium-updates.md.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WATCH="$ROOT_DIR/script/chromium_host/chromium_watch.py"
REMOTE_HOST="${OPENARC_BUILD_HOST:-wsl}"
REMOTE_ROOT="${OPENARC_ENGINE_UPDATE_ROOT:-chrome-engine}"

COMMAND="${1:-help}"
[[ $# -gt 0 ]] && shift

remote_root_expr() {
  if [[ "$REMOTE_ROOT" == /* ]]; then printf '%s' "$REMOTE_ROOT"; else printf '$HOME/%s' "$REMOTE_ROOT"; fi
}

# Runs chromium_watch.py on the host from its copy of main (pushed by sync).
remote_watch() {
  local root args=""
  root="$(remote_root_expr)"
  [[ $# -gt 0 ]] && args="$(printf ' %q' "$@")"
  # The command goes in on stdin, so arguments need one level of quoting; a
  # login shell loads the host's ~/.env and PATH.
  printf 'OPENARC_ENGINE_UPDATE_ROOT="%s" exec python3 -I "%s/openarc/main/repo/script/chromium_host/chromium_watch.py"%s\n' "$root" "$root" "$args" |
    ssh -o ConnectTimeout=15 "$REMOTE_HOST" 'bash -l -s'
}

remote_status_field() {
  remote_watch status --json | python3 -I -c 'import json, sys; print(json.load(sys.stdin).get(sys.argv[1]) or "")' "$1"
}

case "$COMMAND" in
  mac-tick|sync|notify)
    exec python3 -I "$WATCH" "$COMMAND" "$@"
    ;;
  status|check|done|retry|merge)
    remote_watch "$COMMAND" "$@"
    ;;
  log)
    log="$(remote_status_field log)"
    [[ -n "$log" ]] || { echo "error: no update log yet" >&2; exit 1; }
    ssh "$REMOTE_HOST" "tail -n ${LINES_SHOWN:-40} $(printf '%q' "$log")"
    ;;
  merged)
    # The host's merged overrides and rebased patches into this checkout's Chromium/.
    merged="$(remote_status_field merged_dir)"
    patches="$(remote_status_field patches_dir)"
    work="$(remote_status_field work_dir)"
    [[ -n "$merged" && -n "$patches" ]] || { echo "error: the host has no merged overrides" >&2; exit 1; }
    rsync -a --delete --exclude .gitkeep "$REMOTE_HOST:$merged/" "$ROOT_DIR/Chromium/chromium_src/"
    rsync -a --delete "$REMOTE_HOST:$patches/" "$ROOT_DIR/Chromium/engine/patches/"
    if ssh "$REMOTE_HOST" "test -d $(printf '%q' "$work/android-patches")"; then
      rsync -a --delete "$REMOTE_HOST:$work/android-patches/" "$ROOT_DIR/Chromium/engine/android/patches/"
    fi
    git -C "$ROOT_DIR" status --short -- Chromium/chromium_src Chromium/engine
    if grep -rlE '^(<<<<<<<|>>>>>>>) ' "$ROOT_DIR/Chromium/chromium_src"; then
      echo "These overrides have conflict markers to resolve."
    fi
    for conflicts in "$work/patch-conflicts" "$work/android-patch-conflicts"; do
      if ssh "$REMOTE_HOST" "test -d $(printf '%q' "$conflicts")"; then
        echo "Conflicting patches kept their old text; their merged files with markers are in $REMOTE_HOST:$conflicts"
      fi
    done
    ;;
  help|-h|--help)
    cat <<'EOF'
Usage: ./script/chromium_watch.sh <command> [args]

On the Linux build host (over ssh):
  status [--json]     the last update: version, phase, result, conflicts, timings
  check [--dry-run] [--baseline VERSION] [--target VERSION] [--force]
                      look for a newer Chrome stable now (the timer does it every
                      30 min); --dry-run stops after the merge and changes no
                      checkout
  merge --base VERSION --new VERSION --out DIR
                      the merge alone between two Chromium tags
  done --result released|abandoned|failed [--note TEXT]
                      the update is finished; lets the next one start
  retry [--key KEY]   build the last attempted version again on the next check
  log                 the end of the update's log (LINES_SHOWN=40)

On this Mac:
  merged              copy the host's merged overrides and rebased patches into
                      Chromium/chromium_src and Chromium/engine/patches
  sync [--dry-run]    push main's Chromium/, script/chromium_host and the
                      engine's headers to the host
  mac-tick [--dry-run]
                      what the LaunchAgent runs: sync, read the status, start
                      the agent thread and pass it the pipeline's milestones
  notify [--test] TEXT
                      Telegram message (KODYA_BOT_TOKEN, KODYA_CHAT_ID)

Environment: OPENARC_BUILD_HOST (default wsl), OPENARC_ENGINE_UPDATE_ROOT
(default ~/chrome-engine on the host, the Mac engine's root).
EOF
    ;;
  *)
    echo "error: unknown command '$COMMAND'; see --help" >&2
    exit 2
    ;;
esac
