#!/usr/bin/env bash
# Installs the update automation: the Chromium update's Mac LaunchAgent and
# Linux build host timer, and the Ladybird, pi and GPUI updates' Mac LaunchAgents.
# See docs/chromium-updates.md, docs/ladybird-updates.md, docs/pi-updates.md and
# docs/gpui-updates.md.
set -euo pipefail

usage() {
  cat >&2 <<'EOF'
Usage: ./script/automation_install.sh install|uninstall|status [--dry-run]
         [--mac-only|--host-only]
         [--chromium-only|--ladybird-only|--pi-only|--gpui-only]

  install    Chromium: render and load its LaunchAgent (every
             OPENARC_AUTOMATION_INTERVAL seconds, default 300), push main's tools
             to the host and enable its timer (every 30 minutes).
             Ladybird: render and load its LaunchAgent (every
             OPENARC_LADYBIRD_INTERVAL seconds, default 1800); Mac only.
             pi: render and load its LaunchAgent (every OPENARC_PI_INTERVAL
             seconds, default 1800); Mac only.
             GPUI: render and load its LaunchAgent (every
             OPENARC_GPUI_INTERVAL seconds, default 21600); Mac only.
  uninstall  unload and remove them; state and logs stay
  status     whether they run, their last lines of log, the updates' status

--dry-run prints the rendered files and the commands instead of running them.
The installed LaunchAgents run the primary checkout's main, so land the
automation on main before installing it.
EOF
  exit 2
}

COMMAND="${1:-}"
[[ -n "$COMMAND" ]] || usage
shift
DRY_RUN=0
DO_MAC=1
DO_HOST=1
DO_CHROMIUM=1
DO_LADYBIRD=1
DO_PI=1
DO_GPUI=1
for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY_RUN=1 ;;
    --mac-only) DO_HOST=0 ;;
    --host-only) DO_MAC=0 ;;
    --chromium-only) DO_LADYBIRD=0; DO_PI=0; DO_GPUI=0 ;;
    --ladybird-only) DO_CHROMIUM=0; DO_PI=0; DO_GPUI=0 ;;
    --pi-only) DO_CHROMIUM=0; DO_LADYBIRD=0; DO_GPUI=0 ;;
    --gpui-only) DO_CHROMIUM=0; DO_LADYBIRD=0; DO_PI=0 ;;
    *) usage ;;
  esac
done
# Ladybird, pi and GPUI have no host part.
[[ "$DO_CHROMIUM" == 1 ]] || DO_HOST=0

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CHECKOUT="$(dirname "$(git -C "$ROOT_DIR" rev-parse --path-format=absolute --git-common-dir)")"
TEMPLATES="$ROOT_DIR/script/automation"
LABEL="com.levochkaa.OpenArc.chromium-update"
LADYBIRD_LABEL="com.levochkaa.OpenArc.ladybird-update"
PI_LABEL="com.levochkaa.OpenArc.pi-update"
GPUI_LABEL="com.levochkaa.OpenArc.gpui-update"
LOG_DIR="$HOME/Library/Logs/OpenArc-Automation"
INTERVAL="${OPENARC_AUTOMATION_INTERVAL:-300}"
LADYBIRD_INTERVAL="${OPENARC_LADYBIRD_INTERVAL:-1800}"
PI_INTERVAL="${OPENARC_PI_INTERVAL:-1800}"
GPUI_INTERVAL="${OPENARC_GPUI_INTERVAL:-21600}"
REMOTE_HOST="${OPENARC_BUILD_HOST:-wsl}"
REMOTE_ROOT="${OPENARC_ENGINE_UPDATE_ROOT:-chrome-engine}"
UNIT="openarc-chromium-watch"

say() { printf '%s\n' "$*"; }

# Runs a command, or prints it in a dry run.
act() {
  if [[ "$DRY_RUN" == 1 ]]; then
    printf 'would run:'
    printf ' %q' "$@"
    printf '\n'
  else
    "$@"
  fi
}

# Writes stdin to a local file, or prints it in a dry run.
write_file() {
  local path="$1"
  if [[ "$DRY_RUN" == 1 ]]; then
    say "--- would write $path"
    cat
    say "---"
  else
    mkdir -p "$(dirname "$path")"
    cat >"$path"
  fi
}

# Writes stdin to a file on the host, or prints it in a dry run.
write_remote_file() {
  local path="$1"
  if [[ "$DRY_RUN" == 1 ]]; then
    say "--- would write $REMOTE_HOST:$path"
    cat
    say "---"
  else
    ssh "$REMOTE_HOST" "mkdir -p \"\$(dirname $path)\" && cat > $path"
  fi
}

tool_path() {
  local dirs="" tool dir
  for tool in t3 git rsync ssh; do
    dir="$(dirname "$(command -v "$tool" 2>/dev/null || echo /usr/bin/true)")"
    case ":$dirs:" in *":$dir:"*) ;; *) dirs="${dirs:+$dirs:}$dir" ;; esac
  done
  for dir in /usr/bin /bin /usr/sbin /sbin; do
    case ":$dirs:" in *":$dir:"*) ;; *) dirs="$dirs:$dir" ;; esac
  done
  printf '%s' "$dirs"
}

# A stable path, not the versioned one a Homebrew python3 resolves to.
python_path() {
  local candidate
  for candidate in /opt/homebrew/bin/python3 /usr/local/bin/python3 /usr/bin/python3; do
    [[ -x "$candidate" ]] && { printf '%s' "$candidate"; return; }
  done
  command -v python3
}

plist_path() { printf '%s' "$HOME/Library/LaunchAgents/$1.plist"; }

# render_plist <label> <script in the checkout> <command> <interval> <log name>
render_plist() {
  local content
  content="$(<"$TEMPLATES/launch-agent.plist.template")"
  content="${content//@LABEL@/$1}"
  content="${content//@PYTHON@/$(python_path)}"
  content="${content//@CHECKOUT@/$CHECKOUT}"
  content="${content//@SCRIPT@/$2}"
  content="${content//@COMMAND@/$3}"
  content="${content//@PATH@/$(tool_path)}"
  content="${content//@REMOTE_HOST@/$REMOTE_HOST}"
  content="${content//@REMOTE_ROOT@/$REMOTE_ROOT}"
  content="${content//@INTERVAL@/$4}"
  content="${content//@LOG@/$LOG_DIR/$5}"
  printf '%s\n' "$content"
}

# load_agent <label>: (re)loads the rendered plist.
load_agent() {
  act launchctl bootout "gui/$(id -u)/$1" 2>/dev/null || true
  act launchctl bootstrap "gui/$(id -u)" "$(plist_path "$1")"
}

render_unit() {
  local root content
  if [[ "$REMOTE_ROOT" == /* ]]; then root="$REMOTE_ROOT"; else root="%h/$REMOTE_ROOT"; fi
  content="$(<"$TEMPLATES/$1")"
  printf '%s\n' "${content//@ROOT@/$root}"
}

# require_on_main <path>: the LaunchAgents run main's copy of their script.
require_on_main() {
  git -C "$CHECKOUT" cat-file -e "main:$1" 2>/dev/null && return
  if [[ "$DRY_RUN" == 1 ]]; then
    say "warning: main in $CHECKOUT has no $1 yet; land the automation first"
  else
    say "error: main in $CHECKOUT has no $1; land the automation on main first" >&2
    exit 1
  fi
}

install_mac() {
  command -v t3 >/dev/null || say "warning: no t3 on PATH; the LaunchAgents cannot start agent threads"
  act mkdir -p "$LOG_DIR"
  if [[ "$DO_CHROMIUM" == 1 ]]; then
    require_on_main script/chromium_host/chromium_watch.py
    render_plist "$LABEL" script/chromium_host/chromium_watch.py mac-tick "$INTERVAL" chromium-update.log |
      write_file "$(plist_path "$LABEL")"
    load_agent "$LABEL"
    say "Mac: $LABEL runs every ${INTERVAL}s, log $LOG_DIR/chromium-update.log"
  fi
  if [[ "$DO_LADYBIRD" == 1 ]]; then
    require_on_main script/ladybird_watch.py
    render_plist "$LADYBIRD_LABEL" script/ladybird_watch.py tick "$LADYBIRD_INTERVAL" ladybird-update.log |
      write_file "$(plist_path "$LADYBIRD_LABEL")"
    load_agent "$LADYBIRD_LABEL"
    say "Mac: $LADYBIRD_LABEL runs every ${LADYBIRD_INTERVAL}s, log $LOG_DIR/ladybird-update.log"
  fi
  if [[ "$DO_PI" == 1 ]]; then
    require_on_main script/pi_watch.py
    render_plist "$PI_LABEL" script/pi_watch.py tick "$PI_INTERVAL" pi-update.log |
      write_file "$(plist_path "$PI_LABEL")"
    load_agent "$PI_LABEL"
    say "Mac: $PI_LABEL runs every ${PI_INTERVAL}s, log $LOG_DIR/pi-update.log"
  fi
  if [[ "$DO_GPUI" == 1 ]]; then
    require_on_main script/gpui_watch.py
    render_plist "$GPUI_LABEL" script/gpui_watch.py tick "$GPUI_INTERVAL" gpui-update.log |
      write_file "$(plist_path "$GPUI_LABEL")"
    load_agent "$GPUI_LABEL"
    say "Mac: $GPUI_LABEL runs every ${GPUI_INTERVAL}s, log $LOG_DIR/gpui-update.log"
  fi
}

install_host() {
  local sync_args=(sync)
  [[ "$DRY_RUN" == 1 ]] && sync_args+=(--dry-run)
  python3 -I "$ROOT_DIR/script/chromium_host/chromium_watch.py" "${sync_args[@]}"
  render_unit "$UNIT.service" | write_remote_file ".config/systemd/user/$UNIT.service"
  render_unit "$UNIT.timer" | write_remote_file ".config/systemd/user/$UNIT.timer"
  act ssh "$REMOTE_HOST" "systemctl --user daemon-reload && systemctl --user enable --now $UNIT.timer"
  if [[ "$(ssh "$REMOTE_HOST" 'loginctl show-user "$USER" -p Linger --value' 2>/dev/null)" != "yes" ]]; then
    say "warning: lingering is off on $REMOTE_HOST; the timer runs only while someone is logged in (loginctl enable-linger)"
  fi
  say "Host: $UNIT.timer on $REMOTE_HOST checks every 30 minutes"
  # The CEF build's watcher ran from ~/cef-mac and kept its state in openarc-automation; neither is used any more.
  say "Host: the old CEF watcher's ~/cef-mac and ~/.local/state/openarc-automation stay; delete them by hand when no checkout builds CEF"
}

uninstall_mac() {
  local label labels=()
  [[ "$DO_CHROMIUM" == 1 ]] && labels+=("$LABEL")
  [[ "$DO_LADYBIRD" == 1 ]] && labels+=("$LADYBIRD_LABEL")
  [[ "$DO_PI" == 1 ]] && labels+=("$PI_LABEL")
  [[ "$DO_GPUI" == 1 ]] && labels+=("$GPUI_LABEL")
  for label in "${labels[@]}"; do
    act launchctl bootout "gui/$(id -u)/$label" 2>/dev/null || true
    act rm -f "$(plist_path "$label")"
    say "Mac: removed $label"
  done
}

uninstall_host() {
  act ssh "$REMOTE_HOST" "systemctl --user disable --now $UNIT.timer 2>/dev/null; rm -f ~/.config/systemd/user/$UNIT.service ~/.config/systemd/user/$UNIT.timer; systemctl --user daemon-reload"
  say "Host: removed $UNIT.timer"
}

show_status() {
  if [[ "$DO_MAC" == 1 && "$DO_CHROMIUM" == 1 ]]; then
    say "== Mac LaunchAgent $LABEL"
    launchctl print "gui/$(id -u)/$LABEL" 2>/dev/null | grep -E '^\s+(state|last exit code|run interval) ' || say "not loaded"
    tail -n 5 "$LOG_DIR/chromium-update.log" 2>/dev/null || true
  fi
  if [[ "$DO_MAC" == 1 && "$DO_LADYBIRD" == 1 ]]; then
    say "== Mac LaunchAgent $LADYBIRD_LABEL"
    launchctl print "gui/$(id -u)/$LADYBIRD_LABEL" 2>/dev/null | grep -E '^\s+(state|last exit code|run interval) ' || say "not loaded"
    tail -n 5 "$LOG_DIR/ladybird-update.log" 2>/dev/null || true
    say "== Ladybird update status"
    python3 -I "$ROOT_DIR/script/ladybird_watch.py" status || true
  fi
  if [[ "$DO_MAC" == 1 && "$DO_PI" == 1 ]]; then
    say "== Mac LaunchAgent $PI_LABEL"
    launchctl print "gui/$(id -u)/$PI_LABEL" 2>/dev/null | grep -E '^\s+(state|last exit code|run interval) ' || say "not loaded"
    tail -n 5 "$LOG_DIR/pi-update.log" 2>/dev/null || true
    say "== pi update status"
    python3 -I "$ROOT_DIR/script/pi_watch.py" status || true
  fi
  if [[ "$DO_MAC" == 1 && "$DO_GPUI" == 1 ]]; then
    say "== Mac LaunchAgent $GPUI_LABEL"
    launchctl print "gui/$(id -u)/$GPUI_LABEL" 2>/dev/null | grep -E '^\s+(state|last exit code|run interval) ' || say "not loaded"
    tail -n 5 "$LOG_DIR/gpui-update.log" 2>/dev/null || true
    say "== GPUI update status"
    python3 -I "$ROOT_DIR/script/gpui_watch.py" status || true
  fi
  if [[ "$DO_HOST" == 1 ]]; then
    say "== $REMOTE_HOST $UNIT.timer"
    ssh "$REMOTE_HOST" "systemctl --user list-timers $UNIT.timer --no-pager; journalctl --user -u $UNIT.service -n 5 --no-pager -o cat" || true
    say "== update status"
    "$ROOT_DIR/script/chromium_watch.sh" status || true
  fi
}

case "$COMMAND" in
  install)
    if [[ "$DO_HOST" == 1 ]]; then install_host; fi
    if [[ "$DO_MAC" == 1 ]]; then install_mac; fi
    ;;
  uninstall)
    if [[ "$DO_MAC" == 1 ]]; then uninstall_mac; fi
    if [[ "$DO_HOST" == 1 ]]; then uninstall_host; fi
    ;;
  status)
    show_status
    ;;
  *)
    usage
    ;;
esac
