#!/bin/bash
# A fresh WebKitGTK profile with Chromium alongside it. The settings dialog must not
# relaunch over an unsaved tab or open the original command-line address twice.
set -euo pipefail
umask 077
browser=$(realpath "${1:?path to openarc}")
mkdir "${2:?new report directory}"
cd "$2"
test -x "$browser"
sha256sum "$browser" "$(dirname "$browser")"/chrome-engine/{chrome,libopenarc_chrome_shell.so} > before.sha256
export BROWSER_BIN="$browser"
export CHECK_KEYRING
CHECK_KEYRING=$(command -v oo7-daemon || echo "$HOME/.cargo/bin/oo7-daemon")
test -x "$CHECK_KEYRING"
export HOME=$PWD/home OPENARC_DATA_DIR=$PWD/home/data OPENARC_SHELL_CONTROL=$PWD/control
export XDG_RUNTIME_DIR=$HOME/run XDG_CONFIG_HOME=$HOME/config XDG_DATA_HOME=$HOME/share
export XDG_CACHE_HOME=$HOME/cache OPENARC_CHAT_ROOT=$HOME/chat TMPDIR=$HOME/tmp
export XDG_SESSION_TYPE=x11 PULSE_SERVER=unix:/nonexistent
unset WAYLAND_DISPLAY
mkdir -p "$HOME"/{run,tmp,config,share,data,chat,cache}
printf 'browser.settings.onboardingCompleted\tflag\t1\nbrowser.settings.appLanguage\ttext\ten\n' > "$OPENARC_DATA_DIR/Preferences"
cat > stored.html <<'PAGE'
<!doctype html><title>Stored tab</title>
<a href="#link" style="position:fixed;inset:0" onmouseenter="document.title='Link hovered'"
   onmouseleave="document.title='Stored tab'">Stored tab</a>
PAGE
echo '<!doctype html><title>Unsaved tab</title><h1>Unsaved tab</h1>' > unsaved.html
touch control
xvfb-run -a -n 384 -s "-screen 0 1600x1000x24 -nolisten tcp -noreset" dbus-run-session -- bash -seu <<'CHECK'
printf 'parity\n' | "$CHECK_KEYRING" --login > keyring.log 2>&1 &
keyring=$!
trap 'kill "$keyring" 2>/dev/null || true' EXIT
sleep 1
# Populate the X resource database before GTK connects. With empty defaults
# older libX11 hides a crash on the first cursor change over a WebKitGTK link.
printf 'Xcursor.size: 24\nXft.dpi: 96\n' | xrdb -merge
xdotool mousemove 10 12
# Desktop associations pass the URL first. A leading switch would mask routing it to the agent CLI.
"$BROWSER_BIN" "file://$PWD/stored.html" --no-activate --openarc-engine=webkit --runtime-suffix=restart-safety \
    --openarc-shell-log=debug --openarc-shell-log-file="$PWD/shell.log" > app.log 2>&1 &
pid=$!
window() { xdotool search --onlyvisible --maxdepth 1 --name "$1"; }
shot() { sleep .8; import -window root "$1.png"; }
wait_window() {
    for _ in {1..150}; do
        window "$1" && return
        sleep .2
    done
    shot timeout
    exit 1
}
state() {
    echo state >> control
    sleep .6
    tail -1 control.out | cut -d' ' -f2- > "$1.json"
    python3 - "$1.json" "$2" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
assert s["session_unsaved"] == (sys.argv[2] == "unsaved")
assert s["shown"] == "Unsaved tab" and sorted(s["tabs"]) == ["Stored tab", "Unsaved tab"], s["tabs"]
PY
}
change_engine() {
    settings=$(window '^(Accounts|General)$')
    xdotool windowraise "$settings" windowfocus "$settings" mousemove 339 143 click 1 sleep .5
    xdotool mousemove 808 286 click 1 sleep .5
    shot "picker-$1"
    xdotool mousemove 777 "$1" click 1
    wait_window '^Relaunch to change the engine' >/dev/null
    shot relaunch
    xdotool mousemove 670 509 click 1
    wait_window '^Close Without Saving' >/dev/null
    shot recovery
    kill -0 "$pid"
}
browser=$(wait_window '^OpenArc$')
sleep 2
xdotool mousemove --window "$browser" 620 320
for _ in {1..30}; do
    kill -0 "$pid"
    echo state >> control
    sleep .2
    if grep -q '"shown":"Link hovered"' control.out; then break; fi
done
grep -m1 '"shown":"Link hovered"' control.out > link-hover.out
shot link-hover
# Restore the fixture title before testing tab persistence.
xdotool mousemove 10 12
sleep .5
printf 'engine webkit\nsave-failure on\n' >> control
sleep .6
xdotool windowfocus "$browser" key ctrl+t sleep .6
xdotool type --delay 15 "file://$PWD/unsaved.html"
xdotool key Return sleep 1
state before unsaved
xdotool windowfocus "$browser" key ctrl+comma
wait_window '^(Accounts|General)$' >/dev/null
sleep .6
change_engine 251
xdotool mousemove 944 542 click 1
sleep 1
shot cancelled
state cancelled unsaved
# The requested engine is still checked, but has not started. Choose that same row again.
change_engine 286
echo 'save-failure off' >> control
sleep .6
# Never replay provisioning commands in the new process.
: > control
prompt=$(window '^Close Without Saving')
xdotool windowfocus "$prompt" mousemove 858 542 click 1
for _ in {1..100}; do kill -0 "$pid" 2>/dev/null || break; sleep .2; done
if kill -0 "$pid" 2>/dev/null; then shot failed-retry; exit 1; fi
browser=$(wait_window '^OpenArc$')
sleep 3
shot restored
state restored saved
echo engines >> control
sleep .5
grep -q 'active=chrome;.*Unsaved tab=chrome' control.out
# A failed xdotool search (e.g. BadWindow during teardown) cannot prove that the app exited.
restored_pid=$(xdotool getwindowpid "$browser")
[[ "$restored_pid" =~ ^[1-9][0-9]*$ ]] || exit 1
kill -0 "$restored_pid"
# There is no window manager. On activation the shell transfers focus to the page.
# An immediate Ctrl+Q can get lost. Give the restored tab a click and wait
# for focus inside the embedded page, past the shell and its direct holders.
xdotool windowfocus "$browser" mousemove --window "$browser" 650 320 click 1
page_has_focus() {
    local focus xid
    focus=$(xdotool getwindowfocus -f) || return 1
    [[ "$focus" =~ ^[1-9][0-9]*$ ]] && [ "$focus" != "$browser" ] || return 1
    LC_ALL=C xwininfo -id "$browser" -tree > before-quit.tree || return 1
    # xwininfo indents each generation three spaces beyond its parent.
    printf -v xid '0x%x' "$focus"
    awk -v id="$xid" '
        $1 ~ /^0x/ {
            depth = index($0, $1)
            if (!holder) holder = depth
            if ($1 == id && depth > holder) found = 1
        }
        END {exit !found}
    ' before-quit.tree
}
for _ in {1..50}; do page_has_focus && break; sleep .1; done
if ! page_has_focus; then shot no-page-focus; exit 1; fi
xdotool getwindowfocus -f > before-quit.txt
xdotool key ctrl+q
quit=$(wait_window '^Quit OpenArc[?]$')
test "$(xdotool getwindowpid "$quit")" = "$restored_pid"
shot quit-prompt
xdotool mousemove --window "$quit" 374 163 click 1
for _ in {1..100}; do kill -0 "$restored_pid" 2>/dev/null || break; sleep .1; done
if kill -0 "$restored_pid" 2>/dev/null; then echo "Still running: $restored_pid" >&2; exit 1; fi
LC_ALL=C xwininfo -root -children > after-quit.tree
grep -q 'root window' after-quit.tree
if grep -q '"OpenArc":' after-quit.tree; then echo 'Browser window remains' >&2; exit 1; fi
CHECK
sha256sum -c before.sha256 > after.txt
