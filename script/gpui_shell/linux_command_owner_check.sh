#!/bin/bash
# On an isolated, 1600×1000 1× desktop without a window manager, start a fresh English
# parity session on Green. Opening Profiles must not reroute the next tab's native child.
set -euo pipefail
unset WAYLAND_DISPLAY WAYLAND_SOCKET
export DISPLAY="${1:?private display required}"
out=${2:?screenshot directory required}
site=${3:-http://openarc-parity.localhost:47731}
mkdir -p "$out"
browser=$(xdotool search --onlyvisible --maxdepth 1 --name '^OpenArc$')
[[ $browser =~ ^[0-9]+$ ]] || { echo "Expected one browser window" >&2; exit 1; }
xdotool getwindowgeometry "$browser" | grep -q '1360x860'
open_bar() {
    xdotool windowraise "$browser" windowfocus "$browser" mousemove 210 710 click 1 sleep .4 key ctrl+t sleep .8
    xdotool type --delay 60 "$1"
    sleep .65
}
open_bar 'Open Settings'
import -window root "$out/query.png"
xdotool mousemove 570 539 click 1 sleep 1.2
profiles=$(xdotool search --onlyvisible --maxdepth 1 --name '^Profiles$')
xdotool windowfocus "$profiles" mousemove 733 650 click --repeat 18 --delay 60 5 sleep .55
import -window root "$out/profiles.png"
open_bar "$site/blue.html"
xdotool key Return sleep 2
import -window root "$out/tab.png"
xwininfo -id "$browser" -tree > "$out/browser.txt"
xwininfo -id "$profiles" -tree > "$out/profiles.txt"
# The center is white text. Sample the solid blue page well to its right.
pixel=$(convert "$out/tab.png" -crop 1x1+1080+625 -format '%[hex:p{0,0}]' info:)
if grep -Eq '1122x[0-9]+' "$out/profiles.txt" || [[ "$pixel" != 2F6FDE* ]]; then
    echo "Expected Blue inside the browser and no page holder in Profiles (pixel $pixel)" >&2
    exit 1
fi
echo "Blue is visible in the browser with Profiles still open"
