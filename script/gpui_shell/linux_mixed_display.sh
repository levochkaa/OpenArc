#!/usr/bin/env bash
# Exercise a packaged OpenArc on X11 with a discoverable but unselected Wayland socket.
# Run in WSLg or a Wayland session. The browser and the pointer stay on a private Xvfb.
set -euo pipefail
appimage=$(realpath "${1:?pass the OpenArc AppImage}")
socket=${2:-${XDG_RUNTIME_DIR:?pass a wayland-0 socket as argument 2}/wayland-0}
[[ -S "$socket" ]] || { echo "missing compositor socket: $socket" >&2; exit 1; }
socket=$(realpath "$socket")
run=$(mktemp -d)
trap 'rm -rf -- "$run"' EXIT
cd "$run"
mkdir -m 700 data runtime config cache
ln -s "$socket" runtime/wayland-0
export HOME="$run" OPENARC_DATA_DIR="$run/data" XDG_DATA_HOME="$run/data" XDG_CONFIG_HOME="$run/config"
export XDG_RUNTIME_DIR="$run/runtime" XDG_CACHE_HOME="$run/cache" NODEVICE_SELECT=1 PULSE_SERVER=unix:/nonexistent
unset WAYLAND_DISPLAY WAYLAND_SOCKET
printf 'browser.settings.onboardingCompleted\tflag\t1\nBrowserChromiumEngine\ttext\tchrome\n' >data/Preferences
"$appimage" --appimage-extract >/dev/null
# Keep dbus-activated services from holding the test runner's output open over SSH.
trap 'rc=$?; if (( rc != 0 )); then tail -60 session.log >&2; fi; rm -rf -- "$run"' EXIT
timeout 90s dbus-run-session -- xvfb-run -a -s '-screen 0 1440x920x24' bash -seu >session.log 2>&1 <<'TEST'
./squashfs-root/AppRun --no-activate --openarc-engine=chrome --runtime-suffix=mixed-display >run.log 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true' EXIT
for i in {1..40}; do
  if xdotool search --onlyvisible --name OpenArc >wins; then break; fi
  sleep 1
done
read -r window <wins
xdotool windowfocus "$window"
sleep 4
# The first press used to panic in transient::dismiss on a missing Panels global.
xdotool mousemove --window "$window" 102 126 click 1
sleep 1
xdotool key Escape ctrl+t
sleep 1
xdotool key Escape
if ! kill -0 "$pid" || ! xdotool getwindowname "$window" || grep -q 'panicked at' run.log; then
  tail -60 run.log >&2
  exit 1
fi
TEST
